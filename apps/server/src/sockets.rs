//! The two WebSockets, `/api/ws` (`sync.rs`) and `/api/live` (`live.rs`): signing in, and passing messages between a
//! socket and the server. A device's token comes as every request's does, or as `?token=`, since some WebSocket
//! clients can't set headers.

use crate::api::password_change_required;
use crate::http::{HttpError, bearer};
use crate::server::{App, Shared};
use axum::Router;
use axum::extract::ws::{CloseFrame, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::routing::get;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

pub use axum::extract::ws::Message as Frame;

const LARGEST_SYNC_MESSAGE: usize = 64 * 1024 * 1024;
const LARGEST_LIVE_MESSAGE: usize = 64 * 1024;

pub fn routes() -> Router<Shared> {
    Router::new().route("/api/ws", get(sync)).route("/api/live", get(live))
}

/// What's to be sent to one socket, in order. Sending never waits, so it can be done with the server locked.
#[derive(Clone)]
pub struct Outbox(UnboundedSender<Frame>);

impl Outbox {
    pub fn new() -> (Outbox, UnboundedReceiver<Frame>) {
        let (sender, receiver) = unbounded_channel();
        (Outbox(sender), receiver)
    }
    /// A socket that's gone takes nothing, which is fine.
    pub fn send(&self, message: impl Into<Frame>) { let _ = self.0.send(message.into()); }
    /// The last thing it's sent.
    pub fn close(&self, code: u16, reason: &'static str) { let _ = self.0.send(Frame::Close(Some(CloseFrame { code, reason: reason.into() }))); }
}

type Token = Query<HashMap<String, String>>;

async fn sync(State(app): State<Shared>, headers: HeaderMap, Query(query): Token, upgrade: WebSocketUpgrade) -> Result<Response, HttpError> {
    let token = check(&app, &headers, query)?;
    Ok(upgrade.max_message_size(LARGEST_SYNC_MESSAGE).max_frame_size(LARGEST_SYNC_MESSAGE).on_upgrade(async move |socket| {
        let (outbox, outgoing) = Outbox::new();
        // Signed out since it asked to connect.
        let Some(id) = app.server().open_sync(&token, outbox) else { return };
        let heard = |frame| match frame {
            Frame::Binary(bytes) => app.server().receive_sync(id, &bytes),
            // Not a message this protocol has: the server closes it.
            Frame::Text(_) => app.server().receive_sync(id, &[]),
            _ => {}
        };
        run(socket, outgoing, heard).await;
        app.server().sync.close(id);
    }))
}

async fn live(State(app): State<Shared>, headers: HeaderMap, Query(query): Token, upgrade: WebSocketUpgrade) -> Result<Response, HttpError> {
    let token = check(&app, &headers, query)?;
    Ok(upgrade.max_message_size(LARGEST_LIVE_MESSAGE).max_frame_size(LARGEST_LIVE_MESSAGE).on_upgrade(async move |socket| {
        let (outbox, outgoing) = Outbox::new();
        let Some((device, id)) = app.server().open_live(&token, outbox) else { return };
        let heard = |frame: Frame| {
            // What isn't JSON is ignored, as is what this version doesn't know.
            if let Ok(message) = frame.to_text().map_err(|_| ()).and_then(|t| serde_json::from_str(t).map_err(|_| ())) { app.server().receive_live(&device, &message); }
        };
        run(socket, outgoing, heard).await;
        app.server().live.close(&device.id, id);
    }))
}

/// The token of a device that may connect.
fn check(app: &Arc<App>, headers: &HeaderMap, mut query: HashMap<String, String>) -> Result<String, HttpError> {
    let token = bearer(headers).map(String::from).or_else(|| query.remove("token")).unwrap_or_default();
    match app.server().signed_in(&token)? {
        None => Err(HttpError::signed_out()),
        Some(signed) if signed.user.must_change_password => Err(password_change_required()),
        Some(_) => Ok(token),
    }
}

/// Passes messages both ways until either side closes the socket.
async fn run(mut socket: WebSocket, mut outgoing: UnboundedReceiver<Frame>, mut heard: impl FnMut(Frame)) {
    loop {
        tokio::select! {
            frame = outgoing.recv() => {
                // None once the server is stopping.
                let Some(frame) = frame else { return };
                let last = matches!(frame, Frame::Close(_));
                if socket.send(frame).await.is_err() { return; }
                if last {
                    // Until the device says goodbye too, or can't.
                    let _ = tokio::time::timeout(Duration::from_secs(5), async { while let Some(Ok(_)) = socket.recv().await {} }).await;
                    return;
                }
            }
            frame = socket.recv() => match frame { Some(Ok(frame)) => heard(frame), _ => return },
        }
    }
}
