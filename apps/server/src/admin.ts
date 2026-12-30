import { createHmac, timingSafeEqual } from "node:crypto"
import { hashPassword, newToken, passwordProblem, tokenHash, usernameProblem, verifyPassword } from "./auth.ts"
import { PROTOCOLS, VERSION } from "./config.ts"
import { now, transaction } from "./db.ts"
import { HttpError, Router, formBody, type Ctx } from "./http.ts"
import { documentSize } from "./storage.ts"
import type { User } from "./store.ts"
import type { Server } from "./server.ts"

/**
 * `/admin`: the admin panel ("The admin panel" in specs/apps/server.md). Plain HTML forms, a session
 * cookie (HttpOnly, SameSite=Strict) and a CSRF token on every form.
 */
type AdminCtx = Ctx & { admin?: User; session?: string }
const COOKIE = "goby_admin"
const SESSION_HOURS = 12

export function adminRoutes(s: Server): Router<AdminCtx> {
  const r = new Router<AdminCtx>()
  const csrfKey = newToken()
  const csrf = (session: string) => createHmac("sha256", csrfKey).update(session).digest("base64url")

  function session(c: AdminCtx): { user: User; token: string } | null {
    const token = /(?:^|;\s*)goby_admin=([\w-]+)/.exec(c.req.headers.cookie ?? "")?.[1]
    if (!token) return null
    const row = s.db.prepare("SELECT user_id FROM admin_sessions WHERE token_hash = ? AND expires_at > ?").get(tokenHash(token), now()) as { user_id: number } | undefined
    const user = row && s.store.user(row.user_id)
    return user && user.admin && !s.store.isLocked(user) ? { user, token } : null
  }

  /** An admin's POST: signed in, with the form's CSRF token. */
  async function action(c: AdminCtx): Promise<{ form: Record<string, string>; user: User }> {
    const signed = session(c)
    if (!signed) throw redirect("/admin")
    const form = await formBody(c.req)
    const want = Buffer.from(csrf(signed.token))
    const got = Buffer.from(form.csrf ?? "")
    if (got.length !== want.length || !timingSafeEqual(got, want)) throw new HttpError(403, "csrf", "This form has expired. Go back and reload the page.")
    return { form, user: signed.user }
  }

  function startSession(c: AdminCtx, user: User) {
    const token = newToken()
    const expires = new Date(Date.now() + SESSION_HOURS * 3600_000).toISOString()
    s.db.prepare("DELETE FROM admin_sessions WHERE expires_at < ?").run(now())
    s.db.prepare("INSERT INTO admin_sessions (token_hash, user_id, expires_at) VALUES (?, ?, ?)").run(tokenHash(token), user.id, expires)
    c.res.setHeader("set-cookie", `${COOKIE}=${token}; Path=/admin; HttpOnly; SameSite=Strict; Max-Age=${SESSION_HOURS * 3600}${c.https ? "; Secure" : ""}`)
  }

  function page(c: AdminCtx, title: string, content: string, status = 200) {
    c.res.writeHead(status, {
      "content-type": "text/html; charset=utf-8", "cache-control": "no-store",
      "content-security-policy": "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'",
      "x-frame-options": "DENY",
    })
    c.res.end(`<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(title)} · ${esc(s.config.name)}</title><style>${CSS}</style></head><body><main>
<header><h1>${esc(s.config.name)}</h1>${c.admin ? `<form method="post" action="/admin/logout">${hidden(c)}<button class="link">Sign out ${esc(c.admin.username)}</button></form>` : ""}</header>
${content}</main></body></html>`)
  }

  const hidden = (c: AdminCtx) => (c.session ? `<input type="hidden" name="csrf" value="${csrf(c.session)}">` : "")
  const button = (c: AdminCtx, action: string, label: string, fields = "", cls = "") =>
    `<form method="post" action="${action}" class="inline">${hidden(c)}${fields}<button class="${cls}">${esc(label)}</button></form>`

  function signedIn(c: AdminCtx): boolean {
    const signed = session(c)
    if (signed) Object.assign(c, { admin: signed.user, session: signed.token })
    return !!signed
  }

  // Signing in, and the first account

  function loginPage(c: AdminCtx, message = "", status = 200) {
    page(c, "Sign in", `<section class="narrow"><h2>Sign in</h2>${message ? `<p class="error">${esc(message)}</p>` : ""}
<form method="post" action="/admin/login" class="stack">
<label>Username <input name="username" autocomplete="username" required></label>
<label>Password <input name="password" type="password" autocomplete="current-password" required></label>
<button>Sign In</button></form><p class="muted">For admins of this server, with their Goby username and password.</p></section>`, status)
  }

  r.on("POST", "/admin/login", async (c) => {
    const form = await formBody(c.req)
    const username = (form.username ?? "").trim().toLowerCase()
    const limited = () => Math.max(s.userLimit.wait(username), s.ipLimit.wait(c.ip)) > 0
    const tooMany = () => loginPage(c, "Too many attempts. Try again in a few minutes.", 429)
    if (limited()) return tooMany()
    const user = s.store.userNamed(username)
    const ok = user && (await verifyPassword(form.password ?? "", user.password))
    if (limited()) return tooMany()
    if (!user || !ok) {
      s.userLimit.fail(username)
      s.ipLimit.fail(c.ip)
      return loginPage(c, "The username or password is wrong.", 401)
    }
    if (!user.admin) return loginPage(c, "This account isn't an admin.", 403)
    if (s.store.isLocked(user)) return loginPage(c, "This account is locked.", 403)
    s.userLimit.clear(username)
    startSession(c, user)
    throw redirect("/admin")
  })

  r.on("POST", "/admin/logout", async (c) => {
    const signed = session(c)
    if (signed) s.db.prepare("DELETE FROM admin_sessions WHERE token_hash = ?").run(tokenHash(signed.token))
    c.res.setHeader("set-cookie", `${COOKIE}=; Path=/admin; HttpOnly; SameSite=Strict; Max-Age=0`)
    throw redirect("/admin")
  })

  function setupValid(token: string) {
    const want = Buffer.from(s.setupToken ?? ""), got = Buffer.from(token)
    return !!s.setupToken && s.store.userCount() === 0 && got.length === want.length && timingSafeEqual(got, want)
  }

  function setupPage(c: AdminCtx, message = "") {
    page(c, "Set up", `<section class="narrow"><h2>Make the first account</h2>
<p>It's an admin, who can invite everyone else.</p>${message ? `<p class="error">${esc(message)}</p>` : ""}
<form method="post" class="stack">
<label>Username <input name="username" autocomplete="username" required pattern="[A-Za-z0-9._\\-]+"></label>
<label>Display name <input name="displayName" required></label>
<label>Password <input name="password" type="password" autocomplete="new-password" minlength="10" required></label>
<button>Create Account</button></form></section>`)
  }

  r.on("GET", "/admin/setup/:token", (c) => {
    if (!setupValid(c.params.token)) throw new HttpError(404, "not_found", "This setup link has been used, or isn't valid.")
    setupPage(c)
  })

  r.on("POST", "/admin/setup/:token", async (c) => {
    if (!setupValid(c.params.token)) throw new HttpError(404, "not_found", "This setup link has been used, or isn't valid.")
    const form = await formBody(c.req)
    const problem = usernameProblem(form.username) ?? passwordProblem(form.password) ?? (form.displayName?.trim() ? null : "Enter a display name.")
    if (problem) return setupPage(c, problem)
    const passwordHash = await hashPassword(form.password)
    const user = transaction(s.db, () => {
      if (s.store.userCount() > 0) throw new HttpError(409, "done", "The first account has already been made.")
      return s.store.createUser({ username: form.username, displayName: form.displayName.trim(), passwordHash, admin: true })
    })
    s.setupToken = null
    startSession(c, user)
    throw redirect("/admin")
  })

  // The dashboard

  r.on("GET", "/admin", (c) => {
    if (!signedIn(c)) return loginPage(c)
    const users = s.store.users()
    const orphans = s.store.orphans()
    const invites = s.store.invites()
    const created = c.url.searchParams.get("invite")
    page(c, "Admin", `
<section><h2>Users</h2><div class="scroll"><table>
<tr><th>Username</th><th>Display name</th><th>Storage</th><th>Last seen</th><th>Status</th></tr>
${users.map((u) => `<tr><td><a href="/admin/users/${u.id}">${esc(u.username)}</a></td><td>${esc(u.display_name)}</td>
<td>${storage(s.store.usage(u.id), u.quota_bytes ?? s.config.userQuotaBytes)}</td><td>${when(u.last_seen)}</td>
<td>${status(u)}</td></tr>`).join("")}
</table></div></section>

<section><h2>Create user</h2><p class="muted">They'll choose a new password the first time they sign in.</p>
<form method="post" action="/admin/users" class="row">${hidden(c)}
<input name="username" placeholder="Username" required pattern="[A-Za-z0-9._\\-]+">
<input name="displayName" placeholder="Display name" required>
<input name="password" placeholder="Temporary password" minlength="10" required>
<button>Create User</button></form></section>

<section><h2>Invites</h2>
${created ? `<p class="notice">New invite code: <code class="big">${esc(created)}</code><br>It works once, for 7 days.</p>` : ""}
${invites.length ? `<table><tr><th>Code</th><th>Expires</th><th></th></tr>${invites.map((i) => `<tr><td><code>${esc(i.code)}</code></td><td>${when(i.expires_at)}</td>
<td>${button(c, `/admin/invites/${esc(i.code)}/cancel`, "Cancel")}</td></tr>`).join("")}</table>` : `<p class="muted">No unused invite codes.</p>`}
${button(c, "/admin/invites", "Make Invite Code")}</section>

<section><h2>Orphaned notes</h2>
${orphans.length ? `<div class="scroll"><table><tr><th>Title</th><th>Old owner</th><th>Size</th><th></th></tr>
${orphans.map((n) => `<tr><td>${esc(s.noteTitle(n.id))}</td><td>${esc(n.former_owner ?? "")}</td><td>${bytes(documentSize(s.db, n.doc_id))}</td>
<td>${button(c, `/admin/notes/${n.id}/assign`, "Assign", `<select name="username">${users.map((u) => `<option>${esc(u.username)}</option>`).join("")}</select>`)}
${button(c, `/admin/notes/${n.id}/delete`, "Delete", "", "danger")}</td></tr>`).join("")}</table></div>`
      : `<p class="muted">Notes left behind by deleted users, with nobody to pass them to, show here.</p>`}</section>

<section><h2>Server</h2><dl>
<dt>Version</dt><dd>${esc(VERSION)}</dd><dt>Protocol versions</dt><dd>${PROTOCOLS.join(", ")}</dd>
<dt>Storage used</dt><dd>${bytes(totalStorage())}</dd>
<dt>Back up</dt><dd><code>docker exec goby-server goby-server backup /data/backups/goby.tar</code>, or back up the <code>/data</code> volume.</dd>
<dt>Export a user's notes</dt><dd><code>docker exec goby-server goby-server export &lt;username&gt; /data/export</code></dd>
</dl></section>`)
  })

  function totalStorage() {
    const docs = (s.db.prepare("SELECT COALESCE(SUM(length(data)), 0) AS n FROM documents").get() as { n: number }).n
    const images = (s.db.prepare("SELECT COALESCE(SUM(size), 0) AS n FROM images").get() as { n: number }).n
    return docs + images
  }

  function userFrom(c: AdminCtx): User {
    const u = s.store.user(Number(c.params.id))
    if (!u) throw new HttpError(404, "not_found", "There's no such user.")
    return u
  }

  r.on("GET", "/admin/users/:id", (c) => {
    if (!signedIn(c)) return loginPage(c)
    const u = userFrom(c)
    const devices = s.store.devices(u.id)
    const message = c.url.searchParams.get("password")
    const quotaGb = u.quota_bytes === null ? "" : String(+(u.quota_bytes / 1024 ** 3).toFixed(2))
    page(c, u.username, `<p><a href="/admin">← All users</a></p>
<section><h2>${esc(u.display_name)} <span class="muted">${esc(u.username)}</span></h2><p>${status(u)}</p>
${message ? `<p class="notice">Temporary password: <code class="big">${esc(message)}</code><br>They'll choose a new one when they sign in.</p>` : ""}
<dl><dt>Storage</dt><dd>${storage(s.store.usage(u.id), u.quota_bytes ?? s.config.userQuotaBytes)}</dd>
<dt>Joined</dt><dd>${when(u.created_at)}</dd><dt>Last seen</dt><dd>${when(u.last_seen)}</dd></dl></section>

<section><h2>Devices</h2>${devices.length ? `<div class="scroll"><table><tr><th>Name</th><th>Platform</th><th>App</th><th>Protocol</th><th>Last seen</th><th></th></tr>
${devices.map((d) => `<tr><td>${esc(d.name)}</td><td>${esc(d.platform)}</td><td>${esc(d.app_version ?? "")}</td>
<td>${d.protocol ?? ""}${d.protocol !== null && !PROTOCOLS.includes(d.protocol) ? ` <span class="error">too old for this server</span>` : ""}</td>
<td>${when(d.last_seen)}</td><td>${button(c, `/admin/devices/${d.id}/sign-out`, "Sign Out")}</td></tr>`).join("")}</table></div>` : `<p class="muted">No devices signed in.</p>`}</section>

<section><h2>Account</h2><div class="actions">
<form method="post" action="/admin/users/${u.id}/quota" class="row">${hidden(c)}<label>Quota (GB) <input name="gb" value="${quotaGb}" placeholder="${s.config.userQuotaBytes ? "server default" : "none"}" inputmode="decimal" size="6"></label><button>Set Quota</button></form>
${button(c, `/admin/users/${u.id}/reset-password`, "Reset Password")}
${u.admin ? button(c, `/admin/users/${u.id}/admin`, "Remove Admin", `<input type="hidden" name="admin" value="0">`) : button(c, `/admin/users/${u.id}/admin`, "Make Admin", `<input type="hidden" name="admin" value="1">`)}
${s.store.isLocked(u) ? button(c, `/admin/users/${u.id}/unlock`, "Unlock")
      : `<form method="post" action="/admin/users/${u.id}/lock" class="row">${hidden(c)}<label>Lock until <input name="until" type="date"></label><button>Lock</button></form>`}
</div><p class="muted">Locking signs out all their devices and stops them signing in. Leave the date empty to lock until unlocked. Their notes stay, and notes they share stay usable by others.</p></section>

<section><h2>Delete</h2><p>Their shared notes go to whoever each was shared with first. Notes nobody else has are kept as orphaned notes.</p>
<form method="post" action="/admin/users/${u.id}/delete" class="row">${hidden(c)}<label>Type <b>${esc(u.username)}</b> to confirm <input name="confirm" autocomplete="off" required></label><button class="danger">Delete User</button></form></section>`)
  })

  r.on("POST", "/admin/users", async (c) => {
    const { form } = await action(c)
    const problem = usernameProblem(form.username) ?? passwordProblem(form.password) ?? (form.displayName?.trim() ? null : "Enter a display name.")
    if (problem) throw new HttpError(400, "bad_request", problem)
    if (s.store.userNamed(form.username)) throw new HttpError(409, "username_taken", "That username is taken.")
    const u = s.store.createUser({ username: form.username, displayName: form.displayName.trim(), passwordHash: await hashPassword(form.password), mustChangePassword: true })
    throw redirect(`/admin/users/${u.id}`)
  })

  r.on("POST", "/admin/users/:id/quota", async (c) => {
    const { form } = await action(c)
    const gb = form.gb?.trim() ? Number(form.gb) : null
    if (gb !== null && !(gb >= 0)) throw new HttpError(400, "bad_request", "A quota is a number of GB.")
    s.store.run("UPDATE users SET quota_bytes = ? WHERE id = ?", gb === null ? null : Math.round(gb * 1024 ** 3), userFrom(c).id)
    throw redirect(`/admin/users/${c.params.id}`)
  })

  r.on("POST", "/admin/users/:id/reset-password", async (c) => {
    await action(c)
    const u = userFrom(c)
    const password = newToken().slice(0, 14)
    s.store.run("UPDATE users SET password = ?, must_change_password = 1 WHERE id = ?", await hashPassword(password), u.id)
    for (const d of s.store.devices(u.id)) s.signOutDevice(d.id)
    throw redirect(`/admin/users/${u.id}?password=${encodeURIComponent(password)}`)
  })

  r.on("POST", "/admin/users/:id/admin", async (c) => {
    const { form } = await action(c)
    const u = userFrom(c)
    const admin = form.admin === "1"
    if (!admin && u.admin && s.store.adminCount() <= 1) throw new HttpError(409, "last_admin", "There must always be at least one admin.")
    s.store.run("UPDATE users SET admin = ? WHERE id = ?", admin ? 1 : 0, u.id)
    throw redirect(`/admin/users/${u.id}`)
  })

  r.on("POST", "/admin/users/:id/lock", async (c) => {
    const { form, user } = await action(c)
    const u = userFrom(c)
    if (u.id === user.id) throw new HttpError(400, "bad_request", "You can't lock yourself.")
    const until = form.until ? new Date(form.until + "T00:00:00Z").toISOString().replace(/\.\d+Z$/, "Z") : "9999-12-31T00:00:00Z"
    if (until <= now()) throw new HttpError(400, "bad_request", "Choose a date in the future.")
    s.lockUser(u.id, until)
    throw redirect(`/admin/users/${u.id}`)
  })

  r.on("POST", "/admin/users/:id/unlock", async (c) => {
    await action(c)
    s.store.run("UPDATE users SET locked_until = NULL WHERE id = ?", userFrom(c).id)
    throw redirect(`/admin/users/${c.params.id}`)
  })

  r.on("POST", "/admin/users/:id/delete", async (c) => {
    const { form } = await action(c)
    const u = userFrom(c)
    if ((form.confirm ?? "").trim().toLowerCase() !== u.username.toLowerCase()) throw new HttpError(400, "bad_request", "Type their username to confirm.")
    s.deleteUser(u.id)
    throw redirect("/admin")
  })

  r.on("POST", "/admin/devices/:id/sign-out", async (c) => {
    await action(c)
    const d = s.store.device(c.params.id)
    if (d) s.signOutDevice(d.id)
    throw redirect(d ? `/admin/users/${d.user_id}` : "/admin")
  })

  r.on("POST", "/admin/invites", async (c) => {
    await action(c)
    throw redirect(`/admin?invite=${encodeURIComponent(s.store.createInvite().code)}`)
  })

  r.on("POST", "/admin/invites/:code/cancel", async (c) => {
    await action(c)
    s.store.run("DELETE FROM invites WHERE code = ?", c.params.code)
    throw redirect("/admin")
  })

  r.on("POST", "/admin/notes/:id/assign", async (c) => {
    const { form } = await action(c)
    const note = s.store.note(c.params.id)
    const u = s.store.userNamed(form.username ?? "")
    if (!note || s.store.owner(note.id)) throw new HttpError(404, "not_found", "That note isn't orphaned.")
    if (!u) throw new HttpError(404, "no_such_user", "There's no such user.")
    await s.share(note.id, u, "owner")
    s.store.run("UPDATE notes SET former_owner = NULL WHERE id = ?", note.id)
    s.notify([u.id], { kind: "shared", note: note.id, by: null, role: "owner", title: s.noteTitle(note.id) })
    throw redirect("/admin")
  })

  r.on("POST", "/admin/notes/:id/delete", async (c) => {
    await action(c)
    const note = s.store.note(c.params.id)
    if (note && !s.store.owner(note.id)) {
      const others = s.store.userIdsOf(note.id)
      s.deleteNote(note.id)
      s.notify(others, { kind: "deleted", note: note.id, by: null })
    }
    throw redirect("/admin")
  })

  function status(u: User) {
    if (s.store.isLocked(u)) return `<span class="error">Locked${u.locked_until!.startsWith("9999") ? "" : ` until ${when(u.locked_until)}`}</span>`
    return [u.admin ? "Admin" : "", u.must_change_password ? "Must change password" : ""].filter(Boolean).join(" · ") || "Active"
  }

  return r
}

class Redirect extends HttpError {}
function redirect(to: string): never {
  throw Object.assign(new Redirect(303, "redirect", to), { location: to })
}

/** Redirects ride on HttpError, so the server's error handling sends them; see Server.handle. */
export function isRedirect(e: unknown): e is HttpError & { location: string } {
  return e instanceof Redirect
}

function esc(s: string): string {
  return s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!)
}

function when(iso: string | null): string {
  return iso ? `<time datetime="${esc(iso)}">${esc(iso.replace("T", " ").replace(/:\d\dZ$/, " UTC"))}</time>` : "never"
}

function bytes(n: number): string {
  const units = ["bytes", "KB", "MB", "GB", "TB"]
  let i = 0
  while (n >= 1024 && i < units.length - 1) (n /= 1024), i++
  return `${i ? n.toFixed(1) : n} ${units[i]}`
}

function storage(used: number, quota: number | null): string {
  return quota === null ? bytes(used) : `${bytes(used)} of ${bytes(quota)}`
}

const CSS = `
:root{color-scheme:light dark;--bg:#fbfaf7;--fg:#1d1c1a;--muted:#6b6860;--line:#e3e0d8;--accent:#b8860b;--danger:#c0392b;--card:#fff}
@media (prefers-color-scheme:dark){:root{--bg:#1c1b19;--fg:#ecebe6;--muted:#9b978d;--line:#3a3833;--accent:#e0b43c;--danger:#ff6b5a;--card:#252420}}
body{margin:0;background:var(--bg);color:var(--fg);font:15px/1.5 -apple-system,BlinkMacSystemFont,"Segoe UI",system-ui,sans-serif}
main{max-width:960px;margin:0 auto;padding:24px 16px 64px}
header{display:flex;justify-content:space-between;align-items:center;gap:16px;border-bottom:1px solid var(--line);margin-bottom:24px}
h1{font-size:20px}h2{font-size:17px;margin:0 0 12px}
section{background:var(--card);border:1px solid var(--line);border-radius:10px;padding:16px 20px;margin-bottom:20px}
.narrow{max-width:420px;margin:40px auto}
table{border-collapse:collapse;width:100%}th,td{text-align:left;padding:6px 10px 6px 0;border-bottom:1px solid var(--line);vertical-align:middle}
th{font-weight:600;color:var(--muted);font-size:13px}.scroll{overflow-x:auto}
a{color:var(--accent)}.muted{color:var(--muted)}.error{color:var(--danger)}
.notice{background:color-mix(in srgb,var(--accent) 14%,transparent);padding:10px 14px;border-radius:8px}
code{font:13px ui-monospace,Menlo,monospace}.big{font-size:17px;user-select:all}
.stack{display:grid;gap:12px}.stack label{display:grid;gap:4px}
.row{display:flex;flex-wrap:wrap;gap:8px;align-items:center}.inline{display:inline}.actions{display:flex;flex-wrap:wrap;gap:12px;align-items:center}
input,select,button{font:inherit;padding:6px 10px;border-radius:6px;border:1px solid var(--line);background:var(--bg);color:var(--fg)}
button{cursor:pointer;background:var(--fg);color:var(--bg);border-color:var(--fg)}
button.danger{background:var(--danger);border-color:var(--danger);color:#fff}
button.link{background:none;border:none;color:var(--accent);padding:0}
dl{display:grid;grid-template-columns:max-content 1fr;gap:6px 16px}dt{color:var(--muted)}dd{margin:0}
`
