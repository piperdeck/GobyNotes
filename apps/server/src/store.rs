//! The queries the server runs, on the tables in `schema.sql`. (Documents are in `documents.rs`.)

use crate::db::{from_now, now};
use crate::{docid, documents, passwords};
use rusqlite::{Connection, OptionalExtension, Params, Result, Row, Transaction, TransactionBehavior, params};
use serde_json::{Map, Value as Json};

pub struct User {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub color: String,
    pub photo: Option<Vec<u8>>,
    pub password: String,
    pub must_change_password: bool,
    pub admin: bool,
    pub locked_until: Option<String>,
    pub quota_bytes: Option<i64>,
    pub created_at: String,
    pub last_seen: Option<String>,
}

#[derive(Clone)]
pub struct Device {
    pub id: String,
    pub user_id: i64,
    pub name: String,
    pub platform: String,
    pub app_version: Option<String>,
    pub protocol: Option<i64>,
    pub last_seen: Option<String>,
}

/// Someone's place in a note.
pub struct Member {
    pub note: String,
    pub user_id: i64,
    pub role: Role,
    /// Their personal document for it.
    pub personal: String,
    pub shared_at: String,
}

pub struct Note {
    pub id: String,
    /// Its shared document.
    pub document: String,
    /// Who had it, if it was a deleted user's.
    pub former_owner: Option<String>,
    pub trashed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role { Owner, Editor, Viewer }

impl Role {
    pub fn name(self) -> &'static str { match self { Role::Owner => "owner", Role::Editor => "editor", Role::Viewer => "viewer" } }
    pub fn named(name: &str) -> Option<Role> { [Role::Owner, Role::Editor, Role::Viewer].into_iter().find(|r| r.name() == name) }
}

pub struct NewUser<'a> {
    pub username: &'a str,
    pub display_name: &'a str,
    pub password_hash: &'a str,
    pub admin: bool,
    pub must_change_password: bool,
}

/// What a device says of itself when it signs in.
pub struct NewDevice {
    pub name: String,
    pub platform: String,
    pub app_version: Option<String>,
    pub protocol: Option<i64>,
}

const COLORS: [&str; 8] = ["#E5484D", "#F76B15", "#FFC53D", "#46A758", "#12A594", "#0090FF", "#6E56CF", "#D6409F"];
const INVITE_DAYS: i64 = 7;

pub struct Store { pub db: Connection }

impl Store {
    fn one<T>(&self, sql: &str, params: impl Params, read: fn(&Row) -> Result<T>) -> Result<Option<T>> {
        self.db.prepare_cached(sql)?.query_row(params, read).optional()
    }
    fn all<T>(&self, sql: &str, params: impl Params, read: fn(&Row) -> Result<T>) -> Result<Vec<T>> {
        self.db.prepare_cached(sql)?.query_map(params, read)?.collect()
    }
    fn number(&self, sql: &str, params: impl Params) -> Result<i64> { self.db.prepare_cached(sql)?.query_row(params, |r| r.get(0)) }
    fn run(&self, sql: &str, params: impl Params) -> Result<()> { self.db.prepare_cached(sql)?.execute(params).map(|_| ()) }

    /// Runs `work` so that all of it's stored, or none. (They don't nest.)
    pub fn all_or_nothing<T, E: From<rusqlite::Error>>(&self, work: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
        let transaction = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let done = work()?;
        transaction.commit()?;
        Ok(done)
    }

    // Users

    pub fn user_count(&self) -> Result<i64> { self.number("SELECT COUNT(*) FROM users", []) }
    pub fn admin_count(&self) -> Result<i64> { self.number("SELECT COUNT(*) FROM users WHERE admin = 1", []) }
    pub fn user(&self, id: i64) -> Result<Option<User>> { self.one("SELECT * FROM users WHERE id = ?", [id], user) }
    pub fn user_named(&self, username: &str) -> Result<Option<User>> { self.one("SELECT * FROM users WHERE username = ?", [username], user) }
    pub fn users(&self) -> Result<Vec<User>> { self.all("SELECT * FROM users ORDER BY username", [], user) }

    pub fn create_user(&self, new: &NewUser) -> Result<i64> {
        let color = COLORS[self.user_count()? as usize % COLORS.len()];
        self.run("INSERT INTO users (username, display_name, color, password, admin, must_change_password, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
            params![new.username, new.display_name, color, new.password_hash, new.admin, new.must_change_password, now()])?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn delete_user(&self, id: i64) -> Result<()> { self.run("DELETE FROM users WHERE id = ?", [id]) }

    /// The first ten people with `query` in either name.
    pub fn search_users(&self, query: &str) -> Result<Vec<User>> {
        let mut like = String::from("%");
        for c in query.chars() { if "\\%_".contains(c) { like.push('\\'); } like.push(c); }
        like.push('%');
        self.all(r"SELECT * FROM users WHERE username LIKE ?1 ESCAPE '\' OR display_name LIKE ?1 ESCAPE '\' ORDER BY username LIMIT 10", [like], user)
    }

    pub fn set_display_name(&self, user: i64, name: &str) -> Result<()> { self.run("UPDATE users SET display_name = ? WHERE id = ?", params![name, user]) }
    pub fn set_color(&self, user: i64, color: &str) -> Result<()> { self.run("UPDATE users SET color = ? WHERE id = ?", params![color, user]) }
    pub fn set_photo(&self, user: i64, photo: Option<&[u8]>) -> Result<()> { self.run("UPDATE users SET photo = ? WHERE id = ?", params![photo, user]) }
    pub fn set_admin(&self, user: i64, admin: bool) -> Result<()> { self.run("UPDATE users SET admin = ? WHERE id = ?", params![admin, user]) }
    pub fn set_quota(&self, user: i64, bytes: Option<i64>) -> Result<()> { self.run("UPDATE users SET quota_bytes = ? WHERE id = ?", params![bytes, user]) }
    pub fn set_locked(&self, user: i64, until: Option<&str>) -> Result<()> { self.run("UPDATE users SET locked_until = ? WHERE id = ?", params![until, user]) }
    pub fn set_password(&self, user: i64, hash: &str, temporary: bool) -> Result<()> {
        self.run("UPDATE users SET password = ?, must_change_password = ? WHERE id = ?", params![hash, temporary, user])
    }

    /// Bytes someone's images, the documents of the notes they own, and their personal documents take.
    pub fn usage(&self, user: i64) -> Result<i64> {
        self.number("SELECT (SELECT COALESCE(SUM(size), 0) FROM images WHERE uploader_id = ?1)
            + (SELECT COALESCE(SUM(length(data)), 0) FROM documents WHERE doc IN
                (SELECT n.doc_id FROM notes n JOIN members m ON m.note_id = n.id WHERE m.user_id = ?1 AND m.role = 'owner'
                 UNION SELECT personal_doc_id FROM members WHERE user_id = ?1))", [user])
    }

    /// Bytes everything takes.
    pub fn total_usage(&self) -> Result<i64> {
        self.number("SELECT (SELECT COALESCE(SUM(size), 0) FROM images) + (SELECT COALESCE(SUM(length(data)), 0) FROM documents)", [])
    }

    // Devices

    /// A new device, and the token it signs its requests with, which only it will have.
    pub fn create_device(&self, user: i64, new: &NewDevice) -> Result<(String, Device)> {
        let (id, token, at) = (passwords::new_device_id(), passwords::new_token(), now());
        self.run("INSERT INTO devices (id, user_id, token_hash, name, platform, app_version, protocol, created_at, last_seen) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![id, user, passwords::token_hash(&token), new.name, new.platform, new.app_version, new.protocol, at, at])?;
        Ok((token, self.device(&id)?.expect("just made")))
    }

    pub fn device(&self, id: &str) -> Result<Option<Device>> { self.one("SELECT * FROM devices WHERE id = ?", [id], device) }
    pub fn devices(&self, user: i64) -> Result<Vec<Device>> { self.all("SELECT * FROM devices WHERE user_id = ? ORDER BY created_at, rowid", [user], device) }
    pub fn device_with_token(&self, token: &str) -> Result<Option<Device>> {
        self.one("SELECT * FROM devices WHERE token_hash = ?", [passwords::token_hash(token)], device)
    }
    pub fn delete_device(&self, id: &str) -> Result<()> { self.run("DELETE FROM devices WHERE id = ?", [id]) }
    pub fn set_device_name(&self, id: &str, name: &str) -> Result<()> { self.run("UPDATE devices SET name = ? WHERE id = ?", [name, id]) }
    pub fn set_app_version(&self, id: &str, version: &str) -> Result<()> { self.run("UPDATE devices SET app_version = ? WHERE id = ?", [version, id]) }
    pub fn set_protocol(&self, id: &str, protocol: Option<i64>) -> Result<()> { self.run("UPDATE devices SET protocol = ? WHERE id = ?", params![protocol, id]) }

    pub fn seen(&self, device: &Device) -> Result<()> {
        let at = now();
        self.run("UPDATE devices SET last_seen = ? WHERE id = ?", [&at, &device.id])?;
        self.run("UPDATE users SET last_seen = ? WHERE id = ?", params![at, device.user_id])
    }

    // Notes, and who's in them

    pub fn note(&self, id: &str) -> Result<Option<Note>> { self.one("SELECT * FROM notes WHERE id = ?", [id], note) }
    pub fn note_of_document(&self, document: &str) -> Result<Option<Note>> { self.one("SELECT * FROM notes WHERE doc_id = ?", [document], note) }
    /// Notes whose owner was deleted, with nobody to pass them to.
    pub fn orphans(&self) -> Result<Vec<Note>> {
        self.all("SELECT * FROM notes WHERE id NOT IN (SELECT note_id FROM members WHERE role = 'owner') ORDER BY created_at", [], note)
    }
    pub fn delete_note(&self, id: &str) -> Result<()> { self.run("DELETE FROM notes WHERE id = ?", [id]) }
    pub fn set_former_owner(&self, id: &str, username: Option<&str>) -> Result<()> { self.run("UPDATE notes SET former_owner = ? WHERE id = ?", params![username, id]) }
    pub fn set_trashed(&self, id: &str, trashed: bool) -> Result<()> { self.run("UPDATE notes SET trashed = ? WHERE id = ?", params![trashed, id]) }

    /// `id` is a UUID, in capitals.
    pub fn create_note(&self, id: &str, owner: i64, personal: &str) -> Result<()> {
        let document = docid::of_note(id).expect("checked to be a UUID");
        self.run("INSERT INTO notes (id, doc_id, created_at) VALUES (?, ?, ?)", params![id, document, now()])?;
        self.add_member(id, owner, Role::Owner, personal)
    }

    pub fn member(&self, note: &str, user: i64) -> Result<Option<Member>> { self.one("SELECT * FROM members WHERE note_id = ? AND user_id = ?", params![note, user], member) }
    /// Everyone in a note, whoever it was shared with first, first.
    pub fn members(&self, note: &str) -> Result<Vec<Member>> { self.all("SELECT * FROM members WHERE note_id = ? ORDER BY shared_at, rowid", [note], member) }
    pub fn member_ids(&self, note: &str) -> Result<Vec<i64>> { Ok(self.members(note)?.into_iter().map(|m| m.user_id).collect()) }
    pub fn owner(&self, note: &str) -> Result<Option<Member>> { self.one("SELECT * FROM members WHERE note_id = ? AND role = 'owner'", [note], member) }
    pub fn member_with_personal(&self, document: &str) -> Result<Option<Member>> { self.one("SELECT * FROM members WHERE personal_doc_id = ?", [document], member) }
    /// Someone's place in each note they can see.
    pub fn memberships(&self, user: i64) -> Result<Vec<Member>> {
        self.all("SELECT m.* FROM members m JOIN notes n ON n.id = m.note_id WHERE m.user_id = ? ORDER BY n.created_at", [user], member)
    }
    /// Notes someone had and doesn't any more: deleted, or they were taken off them.
    pub fn removed_notes(&self, user: i64) -> Result<Vec<String>> { self.all("SELECT note_id FROM removals WHERE user_id = ?", [user], |r| r.get(0)) }
    pub fn add_member(&self, note: &str, user: i64, role: Role, personal: &str) -> Result<()> {
        self.run("INSERT INTO members (note_id, user_id, role, personal_doc_id, shared_at) VALUES (?, ?, ?, ?, ?)", params![note, user, role.name(), personal, now()])
    }
    pub fn set_role(&self, note: &str, user: i64, role: Role) -> Result<()> { self.run("UPDATE members SET role = ? WHERE note_id = ? AND user_id = ?", params![role.name(), note, user]) }
    pub fn delete_member(&self, note: &str, user: i64) -> Result<()> { self.run("DELETE FROM members WHERE note_id = ? AND user_id = ?", params![note, user]) }

    // Images

    pub fn has_image(&self, name: &str) -> Result<bool> { Ok(self.number("SELECT COUNT(*) FROM images WHERE name = ?", [name])? > 0) }
    pub fn add_image(&self, name: &str, uploader: i64, size: usize) -> Result<()> {
        self.run("INSERT OR IGNORE INTO images (name, uploader_id, size, created_at) VALUES (?, ?, ?, ?)", params![name, uploader, size as i64, now()])
    }

    /// Whether someone may have an image: they uploaded it, or a note they can see uses it.
    pub fn can_see_image(&self, user: i64, name: &str) -> Result<bool> {
        Ok(self.number("SELECT EXISTS (SELECT 1 FROM images WHERE name = ?1 AND uploader_id = ?2)
            OR EXISTS (SELECT 1 FROM images i JOIN note_images u ON u.image = i.name JOIN members m ON m.note_id = u.note_id WHERE i.name = ?1 AND m.user_id = ?2)", params![name, user])? != 0)
    }

    /// The images a note uses, as its document last had them.
    pub fn set_note_images(&self, note: &str, mut images: Vec<String>) -> Result<()> {
        images.sort();
        images.dedup();
        if self.all("SELECT image FROM note_images WHERE note_id = ? ORDER BY image", [note], |r| r.get::<_, String>(0))? == images { return Ok(()); }
        self.all_or_nothing(|| {
            self.run("DELETE FROM note_images WHERE note_id = ?", [note])?;
            images.iter().try_for_each(|image| self.run("INSERT INTO note_images (note_id, image) VALUES (?, ?)", [note, image]))
        })
    }

    /// Someone's going: each of their images counts against the owner of a note that uses it, if anyone's.
    pub fn pass_on_images(&self, from: i64) -> Result<()> {
        self.run("UPDATE images SET uploader_id = (SELECT m.user_id FROM note_images i JOIN members m ON m.note_id = i.note_id
            WHERE i.image = images.name AND m.role = 'owner' AND m.user_id != ?1 LIMIT 1) WHERE uploader_id = ?1", [from])
    }

    // Settings

    pub fn settings(&self, user: i64) -> Result<Map<String, Json>> {
        let json = self.one("SELECT json FROM settings WHERE user_id = ?", [user], |r| r.get::<_, String>(0))?;
        Ok(json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default())
    }
    pub fn save_settings(&self, user: i64, settings: &Map<String, Json>) -> Result<()> {
        let json = Json::from(settings.clone()).to_string();
        self.run("INSERT INTO settings (user_id, json) VALUES (?, ?) ON CONFLICT (user_id) DO UPDATE SET json = excluded.json", params![user, json])
    }

    // Invites

    pub fn create_invite(&self) -> Result<String> {
        let code = passwords::new_invite_code();
        self.run("INSERT INTO invites (code, created_at, expires_at) VALUES (?, ?, ?)", [&code, &now(), &from_now(INVITE_DAYS * 86_400)])?;
        Ok(code)
    }
    /// Unused codes, and when each expires.
    pub fn invites(&self) -> Result<Vec<(String, String)>> {
        self.all("SELECT code, expires_at FROM invites WHERE expires_at > ? ORDER BY created_at", [now()], |r| Ok((r.get(0)?, r.get(1)?)))
    }
    pub fn is_invite(&self, code: &str) -> Result<bool> { Ok(self.number("SELECT COUNT(*) FROM invites WHERE code = ? AND expires_at > ?", [code, &now()])? > 0) }
    pub fn delete_invite(&self, code: &str) -> Result<()> { self.run("DELETE FROM invites WHERE code = ?", [code]) }

    // Admins' sessions

    pub fn start_admin_session(&self, user: i64, seconds: i64) -> Result<String> {
        self.run("DELETE FROM admin_sessions WHERE expires_at < ?", [now()])?;
        let token = passwords::new_token();
        self.run("INSERT INTO admin_sessions (token_hash, user_id, expires_at) VALUES (?, ?, ?)", params![passwords::token_hash(&token), user, from_now(seconds)])?;
        Ok(token)
    }
    /// Who a session belongs to, while it lasts and they're still an admin.
    pub fn admin_with_session(&self, token: &str) -> Result<Option<User>> {
        let admin = self.one("SELECT u.* FROM users u JOIN admin_sessions s ON s.user_id = u.id WHERE s.token_hash = ? AND s.expires_at > ? AND u.admin = 1",
            [passwords::token_hash(token), now()], user)?;
        Ok(admin.filter(|u| !u.is_locked()))
    }
    pub fn end_admin_session(&self, token: &str) -> Result<()> { self.run("DELETE FROM admin_sessions WHERE token_hash = ?", [passwords::token_hash(token)]) }

    /// Bytes a document takes.
    pub fn document_size(&self, document: &str) -> Result<i64> { documents::size(&self.db, document) }
}

impl User {
    pub fn is_locked(&self) -> bool { self.locked_until.as_ref().is_some_and(|until| *until > now()) }
}

fn user(r: &Row) -> Result<User> {
    Ok(User {
        id: r.get("id")?, username: r.get("username")?, display_name: r.get("display_name")?, color: r.get("color")?, photo: r.get("photo")?,
        password: r.get("password")?, must_change_password: r.get("must_change_password")?, admin: r.get("admin")?,
        locked_until: r.get("locked_until")?, quota_bytes: r.get("quota_bytes")?, created_at: r.get("created_at")?, last_seen: r.get("last_seen")?,
    })
}

fn device(r: &Row) -> Result<Device> {
    Ok(Device {
        id: r.get("id")?, user_id: r.get("user_id")?, name: r.get("name")?, platform: r.get("platform")?,
        app_version: r.get("app_version")?, protocol: r.get("protocol")?, last_seen: r.get("last_seen")?,
    })
}

fn note(r: &Row) -> Result<Note> {
    Ok(Note { id: r.get("id")?, document: r.get("doc_id")?, former_owner: r.get("former_owner")?, trashed: r.get("trashed")? })
}

fn member(r: &Row) -> Result<Member> {
    // The table's CHECK keeps the role to these three.
    let role = Role::named(&r.get::<_, String>("role")?).unwrap_or(Role::Viewer);
    Ok(Member { note: r.get("note_id")?, user_id: r.get("user_id")?, role, personal: r.get("personal_doc_id")?, shared_at: r.get("shared_at")? })
}
