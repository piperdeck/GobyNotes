//! A device's account on a Goby Server, and its connection (specs/features/sync.md, "On a device"; ported from the
//! Mac's `SyncSession`): the engine on `/api/ws`, `/api/live`'s presence and notices, the synced settings, pausing a
//! note, and signing out. The app keeps the token (the Keychain, Android's encrypted preferences) and hands it in.

use crate::api::{self, Api, ApiError, Info, NoteEntry, Profile};
use crate::engine::{Engine, EngineError, SyncHost};
use crate::live::{LiveEvent, LiveSocket};
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json, json};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

/// The connection, as Settings ▸ Sync shows it.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum SyncStatus {
    Connected,
    Connecting,
    /// Changes are saved on the device, and go up when it's back.
    Offline,
    /// Stopped until the person does something, in words to show (signed out, locked).
    Failed { message: String },
}

/// A UTF-16 range of a note's saved text: a cursor (length 0) or a selection.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct TextRange {
    pub location: u32,
    pub length: u32,
}

/// Another device in a note: someone else's, or another of this person's own.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Peer {
    pub device: String,
    pub device_name: String,
    pub user: Profile,
    pub is_mine: bool,
    pub ranges: Vec<TextRange>,
}

/// Something the app shows changed.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum SyncEvent {
    Status { status: SyncStatus, last_synced: Option<i64>, last_error: Option<String> },
    /// Who else is in a note (none, when they've all left).
    Peers { note: String, peers: Vec<Peer> },
    /// This person's profile, as the server last said.
    Profile { profile: Profile },
    /// The notes on the server, with this person's role in each and its owner, after a catch-up.
    Notes { notes: Vec<NoteEntry> },
}

const SETTINGS_KEY: &str = "sync/settings.json";

/// Settings changed here that haven't gone up yet, and whether this device has ever synced them.
#[derive(Default, Serialize, Deserialize)]
struct SettingsState {
    pending: Map<String, Json>,
    synced: bool,
}

#[derive(Default)]
struct State {
    status: Option<SyncStatus>,
    last_synced: Option<i64>,
    last_error: Option<String>,
    peers: HashMap<String, Vec<Peer>>,
    /// Each peer's cursors as it sent them, by note and device: the version of the note they're measured in (empty
    /// from a device that doesn't say) and the ranges, placed again when the note changes here.
    sent: HashMap<(String, String), (Vec<String>, Vec<TextRange>)>,
    /// The notes open here, with where this device's cursors are in each.
    here: HashMap<String, Vec<TextRange>>,
    presence_to_send: HashSet<String>,
    live: Option<Arc<LiveSocket>>,
    stopped: bool,
}

struct Inner {
    host: Arc<dyn SyncHost>,
    engine: Engine,
    username: String,
    state: Mutex<State>,
    /// Held while presence is sent, taken in or cleared, so that no "here" already on its way comes after a "left".
    presence: tokio::sync::Mutex<()>,
}

#[derive(Clone)]
pub struct Session(Arc<Inner>);

/// What the first sync after signing in would do (spec, "Connecting"), for the person to say yes to.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Plan {
    pub upload: u32,
    pub download: u32,
    /// The account has no notes yet: nothing to ask, just upload.
    pub server_is_empty: bool,
}

/// Looks for a server at a typed address (spec, "Connecting", step 3): its address and what it says about itself.
pub async fn look_up(typed: &str) -> Result<(String, Info), ApiError> {
    let address = api::address(typed).ok_or_else(|| ApiError { status: 0, code: "bad_address".into(), message: "That isn't an address.".into() })?;
    let insecure = address.starts_with("http://");
    let refused = |status, message: &str| ApiError { status, code: "https_required".into(), message: message.into() };
    if insecure && !api::is_private(&address) {
        return Err(refused(0, "Goby only connects without encryption to a server on your own network."));
    }
    let info = Api::new(&address, None).info().await?;
    if insecure && !info.allows_http { return Err(refused(403, "This server doesn't accept unencrypted connections.")); }
    Ok((address, info))
}

/// What the first sync would do with these notes on the device.
pub async fn plan(api: &Api, local: &[String]) -> Result<Plan, ApiError> {
    let remote: HashSet<String> = api.notes().await?.into_iter().map(|e| e.id.to_uppercase()).collect();
    let local: HashSet<String> = local.iter().map(|i| i.to_uppercase()).collect();
    Ok(Plan {
        upload: local.difference(&remote).count() as u32,
        download: remote.difference(&local).count() as u32,
        server_is_empty: remote.is_empty(),
    })
}

impl Session {
    /// Starts syncing as a signed-in device (`api` has its token), and keeps at it until `stop` or `sign_out`.
    pub async fn start(host: Arc<dyn SyncHost>, library: Arc<crate::library::NoteLibrary>, api: Api, username: &str, device: &str) -> Result<Session, EngineError> {
        let engine = Engine::start(host.clone(), library, api.clone(), username, device).await?;
        let session = Session(Arc::new(Inner { host, engine: engine.clone(), username: username.into(), state: Mutex::default(), presence: Default::default() }));
        session.set_status(SyncStatus::Connecting);

        let mut connections = engine.connect()?;
        let weak = Arc::downgrade(&session.0);
        tokio::spawn(async move {
            while let Some(up) = connections.next().await {
                let Some(session) = upgrade(&weak) else { return };
                if up { session.sync_now().await; } else if !matches!(session.status(), SyncStatus::Failed { .. }) { session.set_status(SyncStatus::Offline); }
            }
        });

        let (live, mut events) = LiveSocket::open(api.websocket_url("api/live"));
        session.0.state.lock().unwrap().live = Some(Arc::new(live));
        let weak = Arc::downgrade(&session.0);
        tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                let Some(session) = upgrade(&weak) else { return };
                match event {
                    LiveEvent::Connected(true) => {
                        let here: Vec<_> = session.0.state.lock().unwrap().here.clone().into_iter().collect();
                        for (note, ranges) in here { session.send_presence(&note, &ranges).await; }
                    }
                    LiveEvent::Connected(false) => session.clear_peers().await,
                    LiveEvent::Message(m) => session.received(m).await,
                }
            }
        });
        let mut rendered = engine.rendered();
        let weak = Arc::downgrade(&session.0);
        tokio::spawn(async move {
            while let Ok(note) = rendered.recv().await {
                let Some(session) = upgrade(&weak) else { return };
                session.place_peers(&note).await;
            }
        });
        Ok(session)
    }

    pub fn engine(&self) -> &Engine { &self.0.engine }
    /// The API, signed in as this device: the account, devices and sharing.
    pub fn api(&self) -> &Api { self.0.engine.api() }

    pub fn status(&self) -> SyncStatus { self.0.state.lock().unwrap().status.clone().unwrap_or(SyncStatus::Offline) }

    fn set_status(&self, status: SyncStatus) {
        let event = {
            let mut s = self.0.state.lock().unwrap();
            if s.status.as_ref() == Some(&status) && status != SyncStatus::Connected { return; }
            s.status = Some(status.clone());
            SyncEvent::Status { status, last_synced: s.last_synced, last_error: s.last_error.clone() }
        };
        self.0.host.event(event);
    }

    /// Catches up with the server now (Sync Now, waking, reconnecting, a notice).
    pub async fn sync_now(&self) {
        if self.0.state.lock().unwrap().stopped { return; }
        if self.status() != SyncStatus::Connected { self.set_status(SyncStatus::Connecting); }
        let result = match self.0.engine.catch_up().await {
            Ok(()) => self.sync_settings().await.map_err(EngineError::from),
            e => e,
        };
        match result {
            Ok(()) => {
                {
                    let mut s = self.0.state.lock().unwrap();
                    s.last_synced = Some(crate::engine::now());
                    s.last_error = None;
                }
                self.0.host.event(SyncEvent::Notes { notes: self.0.engine.entries().await });
                self.set_status(SyncStatus::Connected);
            }
            Err(EngineError::Api(e)) if e.code == "signed_out" => self.failed("Signed out. Sign in again to keep syncing.").await,
            Err(e) => {
                self.0.state.lock().unwrap().last_error = Some(e.to_string());
                self.set_status(SyncStatus::Offline);
            }
        }
    }

    // /api/live

    async fn received(&self, m: Json) {
        let note = m["note"].as_str().map(str::to_uppercase);
        match m["type"].as_str() {
            Some("hello") => {
                if let Ok(profile) = serde_json::from_value(m["user"].clone()) { self.0.host.event(SyncEvent::Profile { profile }); }
            }
            Some("presence") => {
                let Some(note) = note else { return };
                let (Ok(user), Some(device)) = (serde_json::from_value::<Profile>(m["user"].clone()), m["device"]["id"].as_str()) else { return };
                let _turn = self.0.presence.lock().await;
                if !self.0.state.lock().unwrap().here.contains_key(&note) || self.0.engine.paused().await.contains(&note) { return; }
                let ranges: Vec<TextRange> = m["ranges"].as_array().into_iter().flatten().filter_map(|r| {
                    Some(TextRange { location: r.get(0)?.as_u64()? as u32, length: r.get(1)?.as_u64()? as u32 })
                }).collect();
                let version: Vec<String> = m["version"].as_array().into_iter().flatten().filter_map(|h| h.as_str().map(String::from)).collect();
                self.0.state.lock().unwrap().sent.insert((note.clone(), device.to_string()), (version.clone(), ranges.clone()));
                // Until the change they're measured in arrives, they stay where they were (or as sent, the first time).
                let ranges = match self.place(&note, &version, &ranges).await {
                    Some(r) => r,
                    None => self.0.state.lock().unwrap().peers.get(&note).and_then(|l| l.iter().find(|p| p.device == device))
                        .map_or(ranges, |p| p.ranges.clone()),
                };
                let peer = Peer { device: device.into(), device_name: m["device"]["name"].as_str().unwrap_or_default().into(),
                                  is_mine: user.username == self.0.username, user, ranges };
                let peers = {
                    let mut s = self.0.state.lock().unwrap();
                    let list = s.peers.entry(note.clone()).or_default();
                    match list.iter_mut().find(|p| p.device == peer.device) { Some(p) => *p = peer, None => list.push(peer) }
                    list.clone()
                };
                self.0.host.event(SyncEvent::Peers { note, peers });
            }
            Some("left") => {
                let (Some(note), Some(device)) = (note, m["device"].as_str()) else { return };
                let _turn = self.0.presence.lock().await;
                let peers = {
                    let mut s = self.0.state.lock().unwrap();
                    s.sent.remove(&(note.clone(), device.to_string()));
                    let Some(list) = s.peers.get_mut(&note) else { return };
                    list.retain(|p| p.device != device);
                    let peers = list.clone();
                    if peers.is_empty() { s.peers.remove(&note); }
                    peers
                };
                self.0.host.event(SyncEvent::Peers { note, peers });
            }
            Some("notice") => match m["kind"].as_str() {
                Some("signedOut") => self.failed("Signed out. Sign in again to keep syncing.").await,
                Some("locked") => self.failed("Your account is locked.").await,
                Some("deleted" | "removed") => if let Some(note) = note { self.0.engine.removed(&note).await },
                Some("settings") => if let Err(e) = self.sync_settings().await { eprintln!("Goby: settings not read: {e}") },
                _ => self.sync_now().await,
            },
            _ => {}
        }
    }

    // Presence

    /// This device is in `note`, with its cursors and selections at `ranges`. Sent at most every 50 ms.
    pub fn present(&self, note: &str, ranges: Vec<TextRange>) {
        let note = note.to_uppercase();
        {
            let mut s = self.0.state.lock().unwrap();
            s.here.insert(note.clone(), ranges);
            if !s.presence_to_send.insert(note.clone()) { return; }
        }
        let weak = Arc::downgrade(&self.0);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            let Some(session) = upgrade(&weak) else { return };
            let ranges = {
                let mut s = session.0.state.lock().unwrap();
                if !s.presence_to_send.remove(&note) { return; }
                s.here.get(&note).cloned()
            };
            if let Some(ranges) = ranges { session.send_presence(&note, &ranges).await; }
        });
    }

    /// This device closed `note`.
    pub async fn leave(&self, note: &str) {
        let note = note.to_uppercase();
        if self.0.state.lock().unwrap().here.remove(&note).is_none() { return; }
        let _turn = self.0.presence.lock().await;
        self.send_leave(&note).await;
        self.forget_peers(&note);
    }

    async fn send_presence(&self, note: &str, ranges: &[TextRange]) {
        let _turn = self.0.presence.lock().await;
        // Closed while this waited its turn.
        if !self.0.state.lock().unwrap().here.contains_key(note) { return; }
        // A note the server doesn't have yet has nobody else in it; a paused one is left.
        if self.0.engine.role(note).await.is_none() || self.0.engine.paused().await.contains(note) { return; }
        let ranges: Vec<_> = ranges.iter().take(100).map(|r| [r.location, r.length]).collect();
        // shortcut: the version is the one last written or read, so a save not yet written in when this goes (it goes
        // 50 ms after the cursor moves) measures it against the version before; send the version from the app if that shows.
        let version = self.0.engine.version(note).await.unwrap_or_default();
        self.send(json!({ "type": "presence", "note": note, "ranges": ranges, "version": version }));
    }

    /// `ranges`, measured in the note as at `version` on another device, where they are in the note as the app has it.
    /// As they are from a device that doesn't say its version; None while this device doesn't have that version.
    async fn place(&self, note: &str, version: &[String], ranges: &[TextRange]) -> Option<Vec<TextRange>> {
        if version.is_empty() { return Some(ranges.to_vec()); }
        let ends: Vec<u32> = ranges.iter().flat_map(|r| [r.location, r.location + r.length]).collect();
        let placed = self.0.engine.place(note, version, &ends).await?;
        Some(placed.chunks(2).map(|e| TextRange { location: e[0], length: e[1].saturating_sub(e[0]) }).collect())
    }

    /// Places others' cursors in `note` again, now that a change from elsewhere is in it here.
    async fn place_peers(&self, note: &str) {
        let _turn = self.0.presence.lock().await;
        let sent: Vec<_> = self.0.state.lock().unwrap().sent.iter().filter(|((n, _), _)| n == note)
            .map(|((_, d), v)| (d.clone(), v.clone())).collect();
        let mut placed = Vec::new();
        for (device, (version, ranges)) in sent {
            if let Some(r) = self.place(note, &version, &ranges).await { placed.push((device, r)); }
        }
        let peers = {
            let mut s = self.0.state.lock().unwrap();
            let Some(list) = s.peers.get_mut(note) else { return };
            let mut changed = false;
            for (device, r) in placed {
                if let Some(p) = list.iter_mut().find(|p| p.device == device) { if p.ranges != r { p.ranges = r; changed = true; } }
            }
            if !changed { return; }
            list.clone()
        };
        self.0.host.event(SyncEvent::Peers { note: note.to_string(), peers });
    }

    async fn send_leave(&self, note: &str) {
        if self.0.engine.role(note).await.is_some() { self.send(json!({ "type": "leave", "note": note })); }
    }

    fn send(&self, message: Json) {
        let live = self.0.state.lock().unwrap().live.clone();
        if let Some(live) = live { live.send(message); }
    }

    /// This device is out of `note`: nobody else shows in it here.
    fn forget_peers(&self, note: &str) {
        let had = {
            let mut s = self.0.state.lock().unwrap();
            s.sent.retain(|(n, _), _| n != note);
            s.peers.remove(note).is_some()
        };
        if had { self.0.host.event(SyncEvent::Peers { note: note.into(), peers: vec![] }); }
    }

    async fn clear_peers(&self) {
        let _turn = self.0.presence.lock().await;
        let notes: Vec<String> = { let mut s = self.0.state.lock().unwrap(); s.sent.clear(); s.peers.drain().map(|(k, _)| k).collect() };
        for note in notes { self.0.host.event(SyncEvent::Peers { note, peers: vec![] }); }
    }

    // Pausing

    /// Pauses or resumes syncing `note` on this device. While it's paused, others just see this device leave it.
    pub async fn set_paused(&self, note: &str, paused: bool) -> Result<(), EngineError> {
        let note = note.to_uppercase();
        if paused == self.0.engine.paused().await.contains(&note) { return Ok(()); }
        if paused {
            // Paused first, so that no presence is sent after the leave.
            self.0.engine.pause(&note).await?;
            let _turn = self.0.presence.lock().await;
            self.send_leave(&note).await;
            self.forget_peers(&note);
        } else {
            self.0.engine.resume(&note).await?;
            self.0.host.event(SyncEvent::Notes { notes: self.0.engine.entries().await });
            let ranges = self.0.state.lock().unwrap().here.get(&note).cloned();
            if let Some(ranges) = ranges { self.send_presence(&note, &ranges).await; }
        }
        Ok(())
    }

    // Synced settings (format/Settings.md, "Reading and writing")

    fn settings_state(&self) -> SettingsState {
        self.0.host.load(SETTINGS_KEY.into()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn save_settings_state(&self, s: &SettingsState) {
        self.0.host.put(SETTINGS_KEY.into(), serde_json::to_vec(s).unwrap_or_default());
    }

    /// The person changed these synced settings here (`null` for one back to its default). They go up now, or when
    /// the device is back online.
    pub async fn settings_changed(&self, changes: &str) -> Result<(), EngineError> {
        let changes: Map<String, Json> = serde_json::from_str(changes).map_err(|e| EngineError::Other(e.to_string()))?;
        let mut s = self.settings_state();
        s.pending.extend(changes);
        self.save_settings_state(&s);
        if self.status() == SyncStatus::Connected { self.send_settings(&mut s).await?; }
        Ok(())
    }

    async fn send_settings(&self, s: &mut SettingsState) -> Result<(), ApiError> {
        if s.pending.is_empty() { return Ok(()); }
        self.api().put_settings(&s.pending).await?;
        s.pending.clear();
        self.save_settings_state(s);
        Ok(())
    }

    /// Sends what changed here, then reads the account's settings into the app. On a device's first connection to an
    /// account with none, its own go up instead.
    async fn sync_settings(&self) -> Result<(), ApiError> {
        let mut s = self.settings_state();
        self.send_settings(&mut s).await?;
        let server = self.api().settings().await?;
        if !s.synced && server.is_empty() {
            let mine: Map<String, Json> = serde_json::from_str(&self.0.host.settings()).unwrap_or_default();
            if !mine.is_empty() { self.api().put_settings(&mine).await?; }
        } else {
            self.0.host.apply_settings(Json::Object(server).to_string());
        }
        s.synced = true;
        self.save_settings_state(&s);
        Ok(())
    }

    // Stopping

    async fn failed(&self, message: &str) {
        self.stop().await;
        self.set_status(SyncStatus::Failed { message: message.into() });
    }

    /// Stops syncing: the connections close. Saves still go into the documents, and go up after the next `start`.
    pub async fn stop(&self) {
        {
            let mut s = self.0.state.lock().unwrap();
            s.stopped = true;
            s.live = None;
        }
        self.clear_peers().await;
        self.0.engine.stop().await;
    }

    /// Keeps every note this person owns as a note on the device, removes the ones shared with them, forgets the
    /// documents, and signs this device out (spec, "Signing out"). The app then forgets the token.
    pub async fn sign_out(&self) {
        let shared: Vec<String> = self.0.engine.entries().await.into_iter().filter(|e| e.role != "owner").map(|e| e.id).collect();
        self.stop().await;
        for id in shared { self.0.engine.library().remove(&id); }
        self.0.engine.forget().await;
        let _ = self.api().sign_out("current").await;
    }
}

fn upgrade(weak: &Weak<Inner>) -> Option<Session> { weak.upgrade().map(Session) }
