//! `/api/live` (format/SyncFormat.md, "`/api/live`: presence and notices"): small JSON messages both ways, on a
//! WebSocket that reconnects by itself, waiting longer each time (1 s, doubling, up to a minute), until it's dropped.

use futures::{SinkExt, StreamExt};
use serde_json::Value as Json;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};

type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

/// Opens a WebSocket with the device's own trust (`api::tls`).
pub(crate) async fn connect(url: &str) -> Result<(Socket, tungstenite::handshake::client::Response), tungstenite::Error> {
    tokio_tungstenite::connect_async_tls_with_config(url, None, false, Some(Connector::Rustls(crate::api::tls()))).await
}

/// What the socket says.
#[derive(Debug)]
pub enum LiveEvent {
    /// It opened (true) or dropped (false).
    Connected(bool),
    Message(Json),
}

/// The socket, open (or reopening) until dropped.
pub struct LiveSocket {
    out: mpsc::UnboundedSender<Json>,
    task: tokio::task::JoinHandle<()>,
}

impl LiveSocket {
    /// Opens `url`, and reports what happens on the receiver.
    pub fn open(url: String) -> (LiveSocket, mpsc::UnboundedReceiver<LiveEvent>) {
        let (out, mut outgoing) = mpsc::unbounded_channel::<Json>();
        let (events, received) = mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            let mut delay = Duration::from_secs(1);
            loop {
                if let Ok((ws, _)) = connect(&url).await {
                    delay = Duration::from_secs(1);
                    // What was sent while it was down is out of date: the owner sends what's current when it opens.
                    while outgoing.try_recv().is_ok() {}
                    if events.send(LiveEvent::Connected(true)).is_err() { return; }
                    let (mut sink, mut stream) = ws.split();
                    loop {
                        tokio::select! {
                            message = outgoing.recv() => {
                                let Some(message) = message else { return };
                                if sink.send(Message::Text(message.to_string().into())).await.is_err() { break; }
                            }
                            message = stream.next() => match message {
                                Some(Ok(Message::Text(t))) => {
                                    if let Ok(json) = serde_json::from_str(&t) { let _ = events.send(LiveEvent::Message(json)); }
                                }
                                Some(Ok(Message::Binary(b))) => {
                                    if let Ok(json) = serde_json::from_slice(&b) { let _ = events.send(LiveEvent::Message(json)); }
                                }
                                Some(Ok(_)) => {}
                                Some(Err(_)) | None => break,
                            },
                        }
                    }
                    if events.send(LiveEvent::Connected(false)).is_err() { return; }
                }
                tokio::time::sleep(delay).await;
                delay = (delay * 2).min(Duration::from_secs(60));
            }
        });
        (LiveSocket { out, task }, received)
    }

    /// Sends a message, if the socket is open. (One sent while it's down is dropped.)
    pub fn send(&self, message: Json) { let _ = self.out.send(message); }
}

impl Drop for LiveSocket {
    fn drop(&mut self) { self.task.abort(); }
}
