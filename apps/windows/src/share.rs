//! Share… (specs/features/sharing.md): who a note's shared with, and, for its owner, sharing it with more people, changing
//! what they can do, and taking them off.
use crate::draw::Gfx;
use crate::form::{self, Form, Next, Row, Source, Value, Where};
use crate::sync;
use goby_core::api::{Profile, Share};
use goby_core::ffi::{Server, SyncFailure};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, MutexGuard};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const ROLES: [(&str, &str); 2] = [("editor", "Can edit"), ("viewer", "Can view")];

#[derive(Default)]
struct Known { shares: Vec<Share>, asked: bool, query: String, found: Vec<Profile>, role: usize, problem: Option<String> }
#[derive(Clone)]
struct Sharing { id: String, name: String, known: Arc<Mutex<Known>> }

/// The note's one window, in front.
pub fn open(gfx: Rc<Gfx>, dark: Option<bool>, id: String, name: String) -> Result<Rc<RefCell<Form>>> {
    thread_local! { static OPEN: RefCell<HashMap<String, Weak<RefCell<Form>>>> = RefCell::default(); }
    if let Some(form) = OPEN.with_borrow(|all| all.get(&id).and_then(Weak::upgrade)) {
        let window = form.borrow().handle;
        unsafe { if IsIconic(window).as_bool() { let _ = ShowWindow(window, SW_RESTORE); } let _ = SetForegroundWindow(window); }
        return Ok(form);
    }
    let form = form::open(source(id.clone(), name), gfx, Where::Window(480.0, 420.0), dark)?;
    OPEN.with_borrow_mut(|all| { all.retain(|_, f| f.strong_count() > 0); all.insert(id, Rc::downgrade(&form)); });
    Ok(form)
}
pub fn source(id: String, name: String) -> Rc<dyn Source> { Rc::new(Sharing { id, name, known: Arc::default() }) }

impl Sharing {
    fn known(&self) -> MutexGuard<'_, Known> { self.known.lock().unwrap_or_else(|e| e.into_inner()) }
    fn role(&self) -> Option<String> { sync::with(|s| s.role(&self.id).map(String::from)) }
    /// Changes who it's shared with, or only asks, and shows who that is now.
    fn ask(&self, work: impl FnOnce(&Server, String) -> std::result::Result<Vec<Share>, SyncFailure> + Send + 'static) {
        let Some(server) = sync::server() else { return };
        self.known().problem = None;
        let it = self.clone();
        std::thread::spawn(move || {
            let r = work(&server, it.id.clone());
            { let mut k = it.known(); match r { Ok(all) => k.shares = all, Err(e) => k.problem = Some(e.to_string()) } }
            sync::tell();
        });
    }
    fn set(&self, username: String, role: &'static str) {
        self.ask(move |s, id| {
            let all = sync::wait(s.share(id, username, role.into()))?;
            // (This person can only edit it now.)
            if role == "owner" { sync::sync_now(); }
            Ok(all)
        });
    }
    fn look(&self) {
        let (query, it) = (self.known().query.trim().to_string(), self.clone());
        let Some(server) = sync::server().filter(|_| !query.is_empty()) else { self.known().found.clear(); return };
        std::thread::spawn(move || {
            let still = || it.known().query.trim() == query;
            std::thread::sleep(std::time::Duration::from_millis(200));
            if !still() { return; }
            let found = sync::wait(server.users(query.clone())).unwrap_or_default();
            if still() { it.known().found = found; sync::tell(); }
        });
    }
    /// Those found who don't have it yet.
    fn listed(&self) -> Vec<Profile> {
        let me = sync::with(|s| s.account.as_ref().map(|a| a.username.clone()));
        let k = self.known();
        k.found.iter().filter(|p| Some(&p.username) != me.as_ref() && !k.shares.iter().any(|s| s.user.username == p.username)).take(6).cloned().collect()
    }
}

impl Source for Sharing {
    fn title(&self, _: usize) -> String { if self.name.is_empty() { "Share".into() } else { format!("Share “{}”", self.name) } }
    fn rows(&self, _: usize) -> Vec<Row> {
        let Some(me) = sync::with(|s| s.account.as_ref().map(|a| a.username.clone())) else { return vec![Row::words("Sign in to Goby Server in Settings ▸ Sync to share notes.")] };
        let Some(role) = self.role() else { return vec![Row::words("This note hasn't reached the server yet. Try again once it's synced.")] };
        if !std::mem::replace(&mut self.known().asked, true) { self.ask(|s, id| sync::wait(s.shares(id))); }
        let (owner, listed) = (role == "owner", self.listed());
        let k = self.known();
        let mut out = vec![];
        if owner {
            out.push(Row::new("").text("query", "Add people", &k.query, "Username or name", 250.0).choice("role", "What they can do", ROLES.map(|r| r.1.into()).into(), k.role));
            out.extend(listed.iter().map(|p| Row::item(&format!("add {}", p.username), &p.display_name, &p.username, 0.0)));
        }
        out.push(Row::heading("Shared with"));
        for s in &k.shares {
            let u = &s.user;
            let row = Row::new(&if u.username == me { format!("{} (you)", u.display_name) } else { u.display_name.clone() }).help(&u.username);
            let at = ROLES.iter().position(|r| r.0 == s.role);
            out.push(match at {
                None => row.said("Owner"),
                Some(at) if owner => row.choice(&format!("who {}", u.username), "", ROLES.iter().map(|r| r.1).chain(["Make Owner", "Remove"]).map(String::from).collect(), at),
                Some(at) => row.said(ROLES[at].1),
            });
        }
        if !owner { out.push(Row::words("Only the owner can change who this note is shared with.")); }
        out.extend(k.problem.as_ref().map(|p| Row::words(p)));
        out
    }
    fn act(&self, id: &str, value: Value, _: HWND) -> Next {
        let (what, who) = id.split_once(' ').unwrap_or((id, ""));
        match (what, value) {
            ("query", Value::Text(t)) => { self.known().query = t; self.look(); }
            ("role", Value::At(n)) => self.known().role = n.min(1),
            ("add", _) => { let role = { let mut k = self.known(); k.query.clear(); k.found.clear(); k.role }; self.set(who.into(), ROLES[role].0); }
            ("who", Value::At(3)) => { let who = who.to_string(); self.ask(move |s, id| { sync::wait(s.unshare(id.clone(), who))?; sync::wait(s.shares(id)) }); }
            ("who", Value::At(n)) => self.set(who.into(), ["editor", "viewer", "owner"][n.min(2)]),
            _ => {}
        }
        Next::Stay
    }
}
