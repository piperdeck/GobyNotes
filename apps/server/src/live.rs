//! `/api/live`: presence (who's in a note, on which device, with their cursors and selections) and notices, as small
//! JSON messages (format/SyncFormat.md, "Protocol"). Presence in a note goes only to the other devices in it.

use crate::sockets::Outbox;
use serde_json::{Value as Json, json};
use std::collections::HashMap;

#[derive(Default)]
pub struct Live {
    /// Each device's sockets, numbered.
    sockets: HashMap<String, Vec<(u32, Outbox)>>,
    /// Each device's last presence message in each note it's in.
    presence: HashMap<String, HashMap<String, String>>,
    count: u32,
}

impl Live {
    pub fn open(&mut self, device: &str, outbox: Outbox) -> u32 {
        self.count += 1;
        self.sockets.entry(device.into()).or_default().push((self.count, outbox));
        self.count
    }

    /// A socket closed: when it's the device's last, the device leaves the notes it was in.
    pub fn close(&mut self, device: &str, socket: u32) {
        let Some(sockets) = self.sockets.get_mut(device) else { return };
        sockets.retain(|(id, _)| *id != socket);
        if sockets.is_empty() { self.gone(device); }
    }

    /// Closes every socket of a device's that's been signed out.
    pub fn disconnect(&mut self, device: &str) {
        for (_, outbox) in self.sockets.get(device).into_iter().flatten() { outbox.close(4001, "signed out"); }
        self.gone(device);
    }

    pub fn disconnect_all(&mut self) { self.sockets.clear(); }

    fn gone(&mut self, device: &str) {
        self.sockets.remove(device);
        for note in self.presence.get(device).into_iter().flat_map(|notes| notes.keys().cloned()).collect::<Vec<_>>() { self.leave(device, &note); }
        self.presence.remove(device);
    }

    /// A device is in a note, with its cursors: the others there are told, and it's told of them when it arrives.
    pub fn enter(&mut self, device: &str, note: &str, message: Json) {
        let message = message.to_string();
        let arriving = self.presence.entry(device.into()).or_default().insert(note.into(), message.clone()).is_none();
        for (other, notes) in &self.presence {
            let Some(theirs) = notes.get(note).filter(|_| other != device) else { continue };
            self.send(other, &message);
            if arriving { self.send(device, theirs); }
        }
    }

    /// A device left a note, or can't see it any more: the others see it go.
    pub fn leave(&mut self, device: &str, note: &str) {
        if self.presence.get_mut(device).and_then(|notes| notes.remove(note)).is_none() { return; }
        let left = json!({ "type": "left", "note": note, "device": device }).to_string();
        for (other, notes) in &self.presence { if notes.contains_key(note) { self.send(other, &left); } }
    }

    pub fn tell(&self, device: &str, message: &Json) { self.send(device, &message.to_string()); }

    fn send(&self, device: &str, message: &str) {
        for (_, outbox) in self.sockets.get(device).into_iter().flatten() { outbox.send(message.to_string()); }
    }
}

/// The cursors and selections in a presence message, `[location, length]` each: the first 100 that make sense.
pub fn ranges(message: &Json) -> Vec<[u64; 2]> {
    let range = |r: &Json| Some([r.get(0)?.as_u64()?, r.get(1)?.as_u64()?]);
    message["ranges"].as_array().into_iter().flatten().filter_map(range).take(100).collect()
}

/// The note's version they're measured in: its shared document's heads, in hex.
pub fn version(message: &Json) -> Vec<&str> {
    let is_hash = |h: &&str| h.len() == 64 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    message["version"].as_array().into_iter().flatten().filter_map(Json::as_str).filter(is_hash).take(64).collect()
}
