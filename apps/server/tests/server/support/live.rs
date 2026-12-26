use super::{Account, Server, until};
use futures::{SinkExt, StreamExt};
use serde_json::Value as Json;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::{self, Message, client::IntoClientRequest};

/// A device on `/api/live`: everything the server's told it, in order.
pub struct Live {
    heard: Arc<Mutex<Heard>>,
    out: mpsc::UnboundedSender<Message>,
}

#[derive(Default)]
struct Heard {
    messages: Vec<Json>,
    /// The code the server closed it with.
    closed: Option<u16>,
}

impl Live {
    /// Connected, and greeted.
    pub async fn open(server: &Server, account: &Account) -> Live {
        let live = Live::try_open(server, &account.token).await.expect("the socket opens");
        until("hello", async || live.has(|m| m["type"] == "hello")).await;
        live
    }

    pub async fn try_open(server: &Server, token: &str) -> Result<Live, tungstenite::Error> {
        let mut request = server.socket_url("/api/live").into_client_request().unwrap();
        request.headers_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
        let (socket, _) = tokio_tungstenite::connect_async(request).await?;
        let (mut sink, mut stream) = socket.split();
        let heard = Arc::<Mutex<Heard>>::default();
        let (out, mut outgoing) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Some(m) = outgoing.recv().await {
                let last = matches!(m, Message::Close(_));
                if sink.send(m).await.is_err() || last { break; }
            }
        });
        let hears = heard.clone();
        tokio::spawn(async move {
            while let Some(Ok(message)) = stream.next().await {
                let mut heard = hears.lock().unwrap();
                match message {
                    Message::Text(t) => heard.messages.push(serde_json::from_str(&t).unwrap()),
                    Message::Close(frame) => heard.closed = Some(frame.map_or(1005, |f| f.code.into())),
                    _ => {}
                }
            }
        });
        Ok(Live { heard, out })
    }

    pub fn say(&self, message: Json) { self.out.send(Message::text(message.to_string())).unwrap(); }
    pub fn close(&self) { let _ = self.out.send(Message::Close(None)); }

    pub fn find(&self, matches: impl Fn(&Json) -> bool) -> Option<Json> { self.heard.lock().unwrap().messages.iter().find(|m| matches(m)).cloned() }
    pub fn has(&self, matches: impl Fn(&Json) -> bool) -> bool { self.find(matches).is_some() }

    /// Waits for a notice of a kind, and gives it.
    pub async fn notice(&self, kind: &str) -> Json {
        until(&format!("the {kind} notice"), async || self.has(|m| m["type"] == "notice" && m["kind"] == kind)).await;
        self.find(|m| m["kind"] == kind).unwrap()
    }

    /// Waits for the server to close it, and gives the code.
    pub async fn closed(&self) -> u16 {
        until("the socket to close", async || self.heard.lock().unwrap().closed.is_some()).await;
        self.heard.lock().unwrap().closed.unwrap()
    }
}
