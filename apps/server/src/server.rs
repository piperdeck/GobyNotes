//! What the server knows and does, whoever asks: `Server` ties together the database (`store`), the documents
//! (`sync`) and the devices that are connected (`live`). The HTTP API, the admin panel and the sockets call it.
//!
//! One lock is around all of it (`App::server`), so each request sees, and leaves, things as they are together. It's
//! never held while waiting for the network or hashing a password; the compiler refuses that, as its guard can't
//! cross an `await` in a request.

use crate::config::Config;
use crate::live::{self, Live};
use crate::passwords::{self, RateLimit};
use crate::sockets::Outbox;
use crate::store::{Device, Role, Store, User};
use crate::sync::Sync;
use crate::{docid, documents};
use rusqlite::Result;
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub type Shared = Arc<App>;

pub struct App {
    pub config: Config,
    server: Mutex<Server>,
}

pub struct Server {
    pub store: Store,
    pub sync: Sync,
    pub live: Live,
    /// Failed sign-ins in 15 minutes: 5 per username and 30 per address.
    pub failures_by_username: RateLimit,
    pub failures_by_address: RateLimit,
    /// The one-time link that makes the first account ends in this, while there are none.
    pub setup_token: Option<String>,
    /// Makes the admin panel's forms' tokens.
    pub form_key: String,
    /// Notes just registered, by the device that registered them: their owner's other devices are told once the
    /// note's shared document has arrived, so they fetch it whole rather than wait for their next catch-up.
    announcing: HashMap<String, String>,
}

/// A device that's signed in, and whose it is.
pub struct Signed {
    pub device: Device,
    pub user: User,
}

/// Why a username and password weren't let in.
pub enum NotSignedIn {
    Wrong,
    /// Too many attempts: the seconds until another.
    Wait(u64),
    Failed(rusqlite::Error),
}

impl From<rusqlite::Error> for NotSignedIn {
    fn from(e: rusqlite::Error) -> NotSignedIn { NotSignedIn::Failed(e) }
}

impl App {
    pub fn new(config: Config, store: Store) -> Result<App> {
        let setup_token = (store.user_count()? == 0).then(passwords::new_token);
        let server = Server {
            store, setup_token, sync: Sync::default(), live: Live::default(), form_key: passwords::new_token(), announcing: HashMap::new(),
            failures_by_username: RateLimit::new(5), failures_by_address: RateLimit::new(30),
        };
        Ok(App { config, server: Mutex::new(server) })
    }

    /// The server, once nobody else is using it. A request that panicked left the database as it was (its transaction
    /// was undone), so the others go on.
    pub fn server(&self) -> MutexGuard<'_, Server> { self.server.lock().unwrap_or_else(PoisonError::into_inner) }

    /// Checks a username and password, and that neither they nor this address have been wrong too often.
    pub async fn check_password(&self, username: &str, password: &str, address: &str) -> Result<User, NotSignedIn> {
        let key = username.to_lowercase();
        let allowed = |server: &mut Server| match server.failures_by_username.wait(&key).max(server.failures_by_address.wait(address)) {
            0 => Ok(()),
            wait => Err(NotSignedIn::Wait(wait)),
        };
        let stored = {
            let mut server = self.server();
            allowed(&mut server)?;
            server.store.user_named(username)?.map(|u| u.password)
        };
        let right = passwords::verify(password, stored.as_deref()).await;
        let mut server = self.server();
        // Again, or many guesses sent at once would all be answered before the first counted.
        allowed(&mut server)?;
        // As they are now: they may have been deleted, or their password reset, while it was checked.
        let user = server.store.user_named(username)?.filter(|u| right && stored.as_ref() == Some(&u.password));
        let Some(user) = user else {
            server.failures_by_username.fail(&key);
            server.failures_by_address.fail(address);
            return Err(NotSignedIn::Wrong);
        };
        server.failures_by_username.clear(&key);
        Ok(user)
    }

    /// Someone's quota, theirs or the server's.
    pub fn quota(&self, user: &User) -> Option<i64> { user.quota_bytes.or(self.config.user_quota) }
}

impl Server {
    /// The device a token belongs to, and its user, unless they're locked.
    pub fn signed_in(&self, token: &str) -> Result<Option<Signed>> {
        let Some(device) = self.store.device_with_token(token)? else { return Ok(None) };
        let Some(user) = self.store.user(device.user_id)?.filter(|u| !u.is_locked()) else { return Ok(None) };
        self.store.seen(&device)?;
        Ok(Some(Signed { device, user }))
    }

    // Sockets

    /// A device's `/api/ws`, now open: its number, or none if it's been signed out since it asked.
    pub fn open_sync(&mut self, token: &str, outbox: Outbox) -> Option<u32> {
        let device = self.signed_in(token).ok()??.device;
        Some(self.sync.open(&device, outbox))
    }

    /// A device's `/api/live`, now open, and greeted with its user's profile.
    pub fn open_live(&mut self, token: &str, outbox: Outbox) -> Option<(Device, u32)> {
        let device = self.signed_in(token).ok()??.device;
        let mut hello = self.who(&device).ok()??;
        hello["type"] = "hello".into();
        outbox.send(hello.to_string());
        let id = self.live.open(&device.id, outbox);
        Some((device, id))
    }

    pub fn receive_sync(&mut self, connection: u32, bytes: &[u8]) {
        let Some(document) = self.sync.receive(&self.store, connection, bytes) else { return };
        if let Err(e) = self.note_changed(&document) { eprintln!("Couldn't look at what changed in {document}: {e}"); }
    }

    pub fn receive_live(&mut self, device: &Device, message: &Json) {
        let Some(note) = message["note"].as_str().map(str::to_uppercase) else { return };
        match message["type"].as_str() {
            Some("presence") => {
                // Someone who can't see the note is ignored.
                let Ok(Some(_)) = self.store.member(&note, device.user_id) else { return };
                let Ok(Some(mut presence)) = self.who(device) else { return };
                presence["type"] = "presence".into();
                presence["note"] = note.as_str().into();
                presence["ranges"] = json!(live::ranges(message));
                presence["version"] = json!(live::version(message));
                self.live.enter(&device.id, &note, presence);
            }
            Some("leave") => self.live.leave(&device.id, &note),
            _ => {}
        }
    }

    // Who people are, and telling them things

    /// What anyone may know of someone.
    pub fn profile(&self, user: &User) -> Json {
        // Its address changes with it, so it can be cached.
        let photo = user.photo.as_ref().map(|p| format!("/api/users/{}/photo?v={}", user.username, passwords::hex(&Sha256::digest(p)[..4])));
        json!({ "username": user.username, "displayName": user.display_name, "color": user.color, "photo": photo })
    }

    /// `profile`, by ID: null for nobody.
    pub fn profile_of(&self, user: i64) -> Result<Json> { Ok(self.store.user(user)?.map_or(Json::Null, |u| self.profile(&u))) }

    fn who(&self, device: &Device) -> Result<Option<Json>> {
        let Some(user) = self.store.user(device.user_id)? else { return Ok(None) };
        Ok(Some(json!({ "user": self.profile(&user), "device": { "id": device.id, "name": device.name, "platform": device.platform } })))
    }

    /// Tells every device of some users something (`notice` has its `kind`).
    pub fn notify(&self, users: &[i64], notice: Json) -> Result<()> { self.notify_except("", users, notice) }

    /// `notify`, but for the device it came from.
    pub fn notify_except(&self, device: &str, users: &[i64], mut notice: Json) -> Result<()> {
        notice["type"] = "notice".into();
        for user in users {
            for d in self.store.devices(*user)? { if d.id != device { self.live.tell(&d.id, &notice); } }
        }
        Ok(())
    }

    // Notes

    /// Registers someone's new note (`id` a UUID, in capitals), from one of their devices.
    pub fn create_note(&mut self, id: &str, owner: &Signed) -> Result<()> {
        let personal = self.new_personal_document()?;
        if let Err(e) = self.store.all_or_nothing(|| self.store.create_note(id, owner.user.id, &personal)) {
            self.sync.delete(&self.store, &personal)?;
            return Err(e);
        }
        self.announcing.insert(id.into(), owner.device.id.clone());
        Ok(())
    }

    /// An empty personal document, stored under an ID of the server's choosing.
    fn new_personal_document(&mut self) -> Result<String> {
        let id = docid::document_id(passwords::new_document_bytes());
        self.sync.put(&self.store, &id, &documents::new_personal())?;
        Ok(id)
    }

    /// A note's title, for whoever it's shared with and for admins.
    pub fn title(&mut self, id: &str) -> Result<String> {
        let Some(note) = self.store.note(id)? else { return Ok("(empty)".into()) };
        let title = self.sync.read(&self.store, &note.document, |d| Some(documents::note(d, None).map_or("(not a note)".into(), |n| documents::title(&n))))?;
        Ok(title.unwrap_or("(empty)".into()))
    }

    /// A document changed: if it's a note's shared one, its owner's other devices hear of a new note, the images it
    /// uses are noted, and everyone hears when its owner trashes or restores it.
    fn note_changed(&mut self, document: &str) -> Result<()> {
        let Some(note) = self.store.note_of_document(document)? else { return Ok(()) };
        let owner = self.store.owner(&note.id)?;
        if let Some(from) = self.announcing.remove(&note.id) && let Some(owner) = &owner {
            self.notify_except(&from, &[owner.user_id], json!({ "kind": "created", "note": note.id }))?;
        }
        let Some(now) = self.sync.read(&self.store, document, |d| documents::note(d, None))? else { return Ok(()) };
        self.store.set_note_images(&note.id, documents::images(&now))?;
        let trashed = now.get("trashedAt").is_some_and(|t| !t.is_null());
        if trashed == note.trashed { return Ok(()); }
        self.store.set_trashed(&note.id, trashed)?;
        let by = owner.map_or(Ok(Json::Null), |o| self.profile_of(o.user_id))?;
        self.notify(&self.store.member_ids(&note.id)?, json!({ "kind": if trashed { "trashed" } else { "restored" }, "note": note.id, "by": by }))
    }

    /// Changes what someone may do with a note, making their personal document if they're new to it (true).
    pub fn share(&mut self, note: &str, user: i64, role: Role) -> Result<bool> {
        let is_new = self.store.member(note, user)?.is_none();
        if is_new {
            let personal = self.new_personal_document()?;
            self.store.add_member(note, user, role, &personal)?;
        } else {
            self.store.set_role(note, user, role)?;
        }
        self.recheck(note)?;
        Ok(is_new)
    }

    /// Gives a note to someone it's shared with. The old owner becomes an editor.
    pub fn make_owner(&mut self, note: &str, from: i64, to: i64) -> Result<()> {
        self.store.all_or_nothing(|| {
            self.store.set_role(note, from, Role::Editor)?;
            self.store.set_role(note, to, Role::Owner)
        })?;
        self.recheck(note)
    }

    /// Who may see or change a note has changed: devices syncing it go on as they now may.
    fn recheck(&mut self, note: &str) -> Result<()> {
        if let Some(note) = self.store.note(note)? { self.sync.recheck(&self.store, &note.document); }
        Ok(())
    }

    /// Takes someone off a note: they stop syncing it, and their personal document goes.
    pub fn remove_member(&mut self, note: &str, user: i64) -> Result<()> {
        let Some(member) = self.store.member(note, user)? else { return Ok(()) };
        self.store.delete_member(note, user)?;
        self.sync.delete(&self.store, &member.personal)?;
        self.leave(note, user)?;
        self.recheck(note)
    }

    /// Deletes a note for everyone.
    pub fn delete_note(&mut self, id: &str) -> Result<()> {
        let Some(note) = self.store.note(id)? else { return Ok(()) };
        let members = self.store.members(id)?;
        self.store.delete_note(id)?;
        self.announcing.remove(id);
        self.sync.delete(&self.store, &note.document)?;
        for m in members {
            self.sync.delete(&self.store, &m.personal)?;
            self.leave(id, m.user_id)?;
        }
        Ok(())
    }

    /// Someone's devices are no longer in a note.
    fn leave(&mut self, note: &str, user: i64) -> Result<()> {
        for d in self.store.devices(user)? { self.live.leave(&d.id, note); }
        Ok(())
    }

    // Users

    pub fn sign_out(&mut self, device: &str) -> Result<()> {
        self.store.delete_device(device)?;
        self.live.tell(device, &json!({ "type": "notice", "kind": "signedOut" }));
        self.live.disconnect(device);
        self.sync.disconnect(device);
        Ok(())
    }

    pub fn sign_out_everywhere(&mut self, user: i64) -> Result<()> {
        for d in self.store.devices(user)? { self.sign_out(&d.id)?; }
        Ok(())
    }

    /// Locks someone out until a time, signing out all their devices.
    pub fn lock(&mut self, user: i64, until: &str) -> Result<()> {
        self.store.set_locked(user, Some(until))?;
        self.notify(&[user], json!({ "kind": "locked", "until": until }))?;
        self.sign_out_everywhere(user)
    }

    /// Deletes a user ("When a user is deleted" in specs/apps/server.md): each shared note they own goes to whoever it
    /// was shared with first; the rest are orphaned, for an admin; they leave the notes shared with them; and their
    /// images count against the new owner of a note that uses them.
    pub fn delete_user(&mut self, user: &User) -> Result<()> {
        self.sign_out_everywhere(user.id)?;
        let memberships = self.store.memberships(user.id)?;
        let store = &self.store;
        store.all_or_nothing(|| {
            for m in memberships.iter().filter(|m| m.role == Role::Owner) {
                match store.member_ids(&m.note)?.into_iter().find(|id| *id != user.id) {
                    Some(heir) => store.set_role(&m.note, heir, Role::Owner)?,
                    None => store.set_former_owner(&m.note, Some(&user.username))?,
                }
            }
            store.pass_on_images(user.id)?;
            // Their memberships and settings go with them.
            store.delete_user(user.id)
        })?;
        for m in memberships {
            self.sync.delete(&self.store, &m.personal)?;
            let others = self.store.member_ids(&m.note)?;
            let notice = match (m.role, self.store.owner(&m.note)?) {
                (Role::Owner, Some(heir)) => json!({ "kind": "owner", "note": m.note, "owner": self.profile_of(heir.user_id)? }),
                _ => json!({ "kind": "left", "note": m.note, "user": self.profile(user) }),
            };
            self.notify(&others, notice)?;
            // Someone who could only look may be the owner now.
            self.recheck(&m.note)?;
        }
        Ok(())
    }

    /// Everything's stored already: this lets the sockets go.
    pub fn stop(&mut self) {
        self.sync.disconnect_all();
        self.live.disconnect_all();
    }
}

