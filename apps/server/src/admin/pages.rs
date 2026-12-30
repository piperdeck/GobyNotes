//! The admin panel's HTML. Everything that isn't written here goes through `esc`.

use super::Admin;
use crate::config::{Config, PROTOCOLS, version};
use crate::server::{App, Server};
use crate::store::{Device, User};
use axum::http::{StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use rusqlite::Result;

const CSS: &str = include_str!("style.css");

fn page(config: &Config, admin: Option<&Admin>, status: StatusCode, title: &str, content: &str) -> Response {
    let (title, name) = (esc(title), esc(&config.name));
    let sign_out = admin.map_or(String::new(), |a| {
        format!(r#"<form method="post" action="/admin/logout">{}<button class="link">Sign out {}</button></form>"#, a.hidden(), esc(&a.user.username))
    });
    let html = format!(r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} · {name}</title><style>{CSS}</style></head><body><main>
<header><h1>{name}</h1>{sign_out}</header>
{content}</main></body></html>"#);
    let headers = [
        (header::CACHE_CONTROL, "no-store"), (header::X_FRAME_OPTIONS, "DENY"),
        (header::CONTENT_SECURITY_POLICY, "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'"),
    ];
    (status, headers, Html(html)).into_response()
}

impl Admin {
    /// The field that says a form came from this session's page.
    fn hidden(&self) -> String { format!(r#"<input type="hidden" name="csrf" value="{}">"#, self.form_token) }

    /// A form that's only a button, with any fields it needs.
    fn button(&self, action: &str, label: &str, fields: &str, class: &str) -> String {
        format!(r#"<form method="post" action="{action}" class="inline">{}{fields}<button class="{class}">{label}</button></form>"#, self.hidden())
    }
}

fn error(message: &str) -> String { if message.is_empty() { String::new() } else { format!(r#"<p class="error">{}</p>"#, esc(message)) } }

pub fn sign_in(config: &Config, status: StatusCode, message: &str) -> Response {
    page(config, None, status, "Sign in", &format!(r#"<section class="narrow"><h2>Sign in</h2>{}
<form method="post" action="/admin/login" class="stack">
<label>Username <input name="username" autocomplete="username" required></label>
<label>Password <input name="password" type="password" autocomplete="current-password" required></label>
<button>Sign In</button></form><p class="muted">For admins of this server, with their Goby username and password.</p></section>"#, error(message)))
}

pub fn setup(config: &Config, message: &str) -> Response {
    page(config, None, StatusCode::OK, "Set up", &format!(r#"<section class="narrow"><h2>Make the first account</h2>
<p>It's an admin, who can invite everyone else.</p>{}
<form method="post" class="stack">
<label>Username <input name="username" autocomplete="username" required pattern="[A-Za-z0-9._\-]+"></label>
<label>Display name <input name="displayName" required></label>
<label>Password <input name="password" type="password" autocomplete="new-password" minlength="10" required></label>
<button>Create Account</button></form></section>"#, error(message)))
}

pub fn dashboard(app: &App, server: &mut Server, admin: &Admin, new_invite: Option<&str>) -> Result<Response> {
    let users = server.store.users()?;
    let content = [users_section(app, server, &users)?, create_user_section(admin), invites_section(server, admin, new_invite)?, orphans_section(server, admin, &users)?, server_section(server)?];
    Ok(page(&app.config, Some(admin), StatusCode::OK, "Admin", &content.join("\n\n")))
}

fn users_section(app: &App, server: &Server, users: &[User]) -> Result<String> {
    let mut rows = String::new();
    for u in users {
        rows += &format!(r#"<tr><td><a href="/admin/users/{}">{}</a></td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
            u.id, esc(&u.username), esc(&u.display_name), storage(server.store.usage(u.id)?, app.quota(u)), when(u.last_seen.as_deref()), status(u));
    }
    Ok(format!(r#"<section><h2>Users</h2><div class="scroll"><table>
<tr><th>Username</th><th>Display name</th><th>Storage</th><th>Last seen</th><th>Status</th></tr>
{rows}</table></div></section>"#))
}

fn create_user_section(admin: &Admin) -> String {
    format!(r#"<section><h2>Create user</h2><p class="muted">They'll choose a new password the first time they sign in.</p>
<form method="post" action="/admin/users" class="row">{}
<input name="username" placeholder="Username" required pattern="[A-Za-z0-9._\-]+">
<input name="displayName" placeholder="Display name" required>
<input name="password" placeholder="Temporary password" minlength="10" required>
<button>Create User</button></form></section>"#, admin.hidden())
}

fn invites_section(server: &Server, admin: &Admin, new: Option<&str>) -> Result<String> {
    let made = new.map_or(String::new(), |code| format!(r#"<p class="notice">New invite code: <code class="big">{}</code><br>It works once, for 7 days.</p>"#, esc(code)));
    let rows: String = server.store.invites()?.iter().map(|(code, expires)| {
        format!("<tr><td><code>{}</code></td><td>{}</td><td>{}</td></tr>", esc(code), when(Some(expires)), admin.button(&format!("/admin/invites/{}/cancel", esc(code)), "Cancel", "", ""))
    }).collect();
    let list = if rows.is_empty() { r#"<p class="muted">No unused invite codes.</p>"#.into() } else { format!("<table><tr><th>Code</th><th>Expires</th><th></th></tr>{rows}</table>") };
    Ok(format!("<section><h2>Invites</h2>\n{made}\n{list}\n{}</section>", admin.button("/admin/invites", "Make Invite Code", "", "")))
}

fn orphans_section(server: &mut Server, admin: &Admin, users: &[User]) -> Result<String> {
    let people: String = users.iter().map(|u| format!("<option>{}</option>", esc(&u.username))).collect();
    let mut rows = String::new();
    for n in server.store.orphans()? {
        let assign = admin.button(&format!("/admin/notes/{}/assign", n.id), "Assign", &format!(r#"<select name="username">{people}</select>"#), "");
        let delete = admin.button(&format!("/admin/notes/{}/delete", n.id), "Delete", "", "danger");
        rows += &format!("<tr><td>{}</td><td>{}</td><td>{}</td><td>{assign}\n{delete}</td></tr>",
            esc(&server.title(&n.id)?), esc(n.former_owner.as_deref().unwrap_or("")), bytes(server.store.document_size(&n.document)?));
    }
    let list = if rows.is_empty() {
        r#"<p class="muted">Notes left behind by deleted users, with nobody to pass them to, show here.</p>"#.into()
    } else {
        format!(r#"<div class="scroll"><table><tr><th>Title</th><th>Old owner</th><th>Size</th><th></th></tr>{rows}</table></div>"#)
    };
    Ok(format!("<section><h2>Orphaned notes</h2>\n{list}</section>"))
}

fn server_section(server: &Server) -> Result<String> {
    Ok(format!(r#"<section><h2>Server</h2><dl>
<dt>Version</dt><dd>{}</dd><dt>Protocol versions</dt><dd>{}</dd>
<dt>Storage used</dt><dd>{}</dd>
<dt>Back up</dt><dd><code>docker exec goby-server goby-server backup /data/backups/goby.tar</code>, or back up the <code>/data</code> volume.</dd>
<dt>Export a user's notes</dt><dd><code>docker exec goby-server goby-server export &lt;username&gt; /data/export</code></dd>
</dl></section>"#, version(), PROTOCOLS.map(|p| p.to_string()).join(", "), bytes(server.store.total_usage()?)))
}

pub fn user(app: &App, server: &Server, admin: &Admin, u: &User, new_password: Option<&str>) -> Result<Response> {
    let (name, id) = (esc(&u.username), u.id);
    let made = new_password.map_or(String::new(), |p| format!(r#"<p class="notice">Temporary password: <code class="big">{}</code><br>They'll choose a new one when they sign in.</p>"#, esc(p)));
    let content = format!(r#"<p><a href="/admin">← All users</a></p>
<section><h2>{} <span class="muted">{name}</span></h2><p>{}</p>
{made}
<dl><dt>Storage</dt><dd>{}</dd>
<dt>Joined</dt><dd>{}</dd><dt>Last seen</dt><dd>{}</dd></dl></section>

{}

{}

<section><h2>Delete</h2><p>Their shared notes go to whoever each was shared with first. Notes nobody else has are kept as orphaned notes.</p>
<form method="post" action="/admin/users/{id}/delete" class="row">{}<label>Type <b>{name}</b> to confirm <input name="confirm" autocomplete="off" required></label><button class="danger">Delete User</button></form></section>"#,
        esc(&u.display_name), status(u), storage(server.store.usage(id)?, app.quota(u)), when(Some(&u.created_at)), when(u.last_seen.as_deref()),
        devices_section(admin, &server.store.devices(id)?), account_section(&app.config, admin, u), admin.hidden());
    Ok(page(&app.config, Some(admin), StatusCode::OK, &u.username, &content))
}

fn devices_section(admin: &Admin, devices: &[Device]) -> String {
    let rows: String = devices.iter().map(|d| {
        let protocol = d.protocol.map_or(String::new(), |p| if PROTOCOLS.contains(&p) { p.to_string() } else { format!(r#"{p} <span class="error">too old for this server</span>"#) });
        format!("<tr><td>{}</td><td>{}</td><td>{}</td><td>{protocol}</td><td>{}</td><td>{}</td></tr>", esc(&d.name), esc(&d.platform),
            esc(d.app_version.as_deref().unwrap_or("")), when(d.last_seen.as_deref()), admin.button(&format!("/admin/devices/{}/sign-out", d.id), "Sign Out", "", ""))
    }).collect();
    if rows.is_empty() { return r#"<section><h2>Devices</h2><p class="muted">No devices signed in.</p></section>"#.into(); }
    format!(r#"<section><h2>Devices</h2><div class="scroll"><table><tr><th>Name</th><th>Platform</th><th>App</th><th>Protocol</th><th>Last seen</th><th></th></tr>
{rows}</table></div></section>"#)
}

fn account_section(config: &Config, admin: &Admin, u: &User) -> String {
    let (id, hidden) = (u.id, admin.hidden());
    let quota = u.quota_bytes.map_or(String::new(), gigabytes);
    let default = if config.user_quota.is_some() { "server default" } else { "none" };
    let reset = admin.button(&format!("/admin/users/{id}/reset-password"), "Reset Password", "", "");
    let (label, value) = if u.admin { ("Remove Admin", 0) } else { ("Make Admin", 1) };
    let make_admin = admin.button(&format!("/admin/users/{id}/admin"), label, &format!(r#"<input type="hidden" name="admin" value="{value}">"#), "");
    let lock = if u.is_locked() {
        admin.button(&format!("/admin/users/{id}/unlock"), "Unlock", "", "")
    } else {
        format!(r#"<form method="post" action="/admin/users/{id}/lock" class="row">{hidden}<label>Lock until <input name="until" type="date"></label><button>Lock</button></form>"#)
    };
    format!(r#"<section><h2>Account</h2><div class="actions">
<form method="post" action="/admin/users/{id}/quota" class="row">{hidden}<label>Quota (GB) <input name="gb" value="{quota}" placeholder="{default}" inputmode="decimal" size="6"></label><button>Set Quota</button></form>
{reset}
{make_admin}
{lock}
</div><p class="muted">Locking signs out all their devices and stops them signing in. Leave the date empty to lock until unlocked. Their notes stay, and notes they share stay usable by others.</p></section>"#)
}

fn status(u: &User) -> String {
    if u.is_locked() {
        let until = u.locked_until.as_deref().filter(|t| *t != super::FOREVER).map_or(String::new(), |t| format!(" until {}", when(Some(t))));
        return format!(r#"<span class="error">Locked{until}</span>"#);
    }
    let parts: Vec<_> = [(u.admin, "Admin"), (u.must_change_password, "Must change password")].into_iter().filter(|(is, _)| *is).map(|(_, what)| what).collect();
    if parts.is_empty() { "Active".into() } else { parts.join(" · ") }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// `2026-12-25T10:30:00Z` as `2026-12-25 10:30 UTC`.
fn when(time: Option<&str>) -> String {
    let Some(time) = time else { return "never".into() };
    let shown = time.rsplit_once(':').map_or(time.into(), |(minutes, _)| format!("{} UTC", minutes.replace('T', " ")));
    format!(r#"<time datetime="{}">{}</time>"#, esc(time), esc(&shown))
}

fn bytes(n: i64) -> String {
    let (mut size, mut unit) = (n as f64, 0);
    while size >= 1024.0 && unit < 4 { size /= 1024.0; unit += 1; }
    if unit == 0 { format!("{n} bytes") } else { format!("{size:.1} {}", ["", "KB", "MB", "GB", "TB"][unit]) }
}

/// Bytes as the quota field has them: at most two decimals.
fn gigabytes(n: i64) -> String { format!("{:.2}", n as f64 / 1024f64.powi(3)).trim_end_matches('0').trim_end_matches('.').into() }

fn storage(used: i64, quota: Option<i64>) -> String { quota.map_or(bytes(used), |q| format!("{} of {}", bytes(used), bytes(q))) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_times_read_well() {
        assert_eq!([bytes(0), bytes(1023), bytes(1536), bytes(5 << 30), bytes(3 << 50)], ["0 bytes", "1023 bytes", "1.5 KB", "5.0 GB", "3072.0 TB"]);
        assert_eq!([gigabytes(1 << 30), gigabytes(10 << 30), gigabytes(3 << 29), gigabytes(11), gigabytes(0)], ["1", "10", "1.5", "0", "0"]);
        assert_eq!(when(Some("2026-12-25T10:30:00Z")), r#"<time datetime="2026-12-25T10:30:00Z">2026-12-25 10:30 UTC</time>"#);
        assert_eq!(when(None), "never");
    }
}
