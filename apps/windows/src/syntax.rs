//! What each part of some code is (specs/features/code.md): highlight.js, the Mac app's copy of it, run in the JavaScript
//! engine that comes with Windows (Chakra), on a thread of its own. Windows are told when some code's been read (`READY`).
//! Without that engine, code has no colors.
use crate::draw::Rgb;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::{Arc, LazyLock, Mutex, mpsc};
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::WM_APP;
use windows::core::*;

/// Sent to Goby's windows when some code has been read.
pub const READY: u32 = WM_APP + 9;
const SCRIPT: &str = include_str!("../../macos/Resources/highlight/highlight.js");
/// Walks highlight.js's tree of scopes into flat runs, in UTF-16 units; an inner one comes after the one it's in.
const WALK: &str = r#"
function goby(code, language) {
    if (!hljs.getLanguage(language)) return "[]";
    var out = [], pos = 0;
    function walk(node) {
        if (typeof node === "string") { pos += node.length; return; }
        var start = pos, index = out.length;
        if (node.scope) out.push([start, 0, node.scope]);
        (node.children || []).forEach(walk);
        if (node.scope) out[index][1] = pos;
    }
    walk(hljs.highlight(code, { language: language, ignoreIllegals: true })._emitter.rootNode);
    return JSON.stringify(out);
}"#;
/// More code than this in one block isn't colored.
const MOST: usize = 100_000;
/// How many blocks' colors are kept.
const KEPT: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind { Keyword, Type, Function, Text, Number, Comment, Meta, Property, Tag, Added, Deleted, Mark }
/// Where some code starts and ends, and what it is.
pub type Part = (usize, usize, Kind);

fn kind(scope: &str) -> Option<Kind> {
    let mut parts = scope.split('.');
    let base = parts.next()?;
    let is = |what: &str| scope.split('.').skip(1).any(|p| p.trim_end_matches('_') == what);
    Some(match base {
        "keyword" | "selector-tag" | "doctag" => Kind::Keyword,
        "built_in" | "type" | "class" => Kind::Type,
        "title" => if is("function") { Kind::Function } else { Kind::Type },
        "string" | "regexp" | "char" | "symbol" | "link" | "selector-attr" | "selector-pseudo" => Kind::Text,
        "number" | "literal" => Kind::Number,
        "comment" | "quote" => Kind::Comment,
        "meta" | "section" => Kind::Meta,
        "attr" | "attribute" | "property" | "variable" | "template-variable" | "params" | "selector-id" | "selector-class" => if is("language") { Kind::Keyword } else { Kind::Property },
        "tag" | "name" => Kind::Tag,
        "addition" => Kind::Added,
        "deletion" => Kind::Deleted,
        "bullet" | "operator" | "punctuation" => Kind::Mark,
        _ => return None,
    })
}
/// The Mac's colors. None: the text's own color, fainter by this much.
pub fn color(kind: Kind, dark: bool) -> std::result::Result<Rgb, u32> {
    let (light, on_dark) = match kind {
        Kind::Keyword => (0x9B2393, 0xFF7AB2), Kind::Type | Kind::Tag => (0x0B4F79, 0x5DD8FF), Kind::Function => (0x326D74, 0x67B7A4), Kind::Text => (0xB8180F, 0xFF8170),
        Kind::Number => (0x1C00CF, 0xD9C97C), Kind::Meta => (0x643820, 0xFD8F3F), Kind::Property => (0x0F5E8F, 0x4EB0CC), Kind::Added => (0x1A7F37, 0x7EE787),
        Kind::Deleted => (0xB31D28, 0xFFA198), Kind::Comment => return Err(115), Kind::Mark => return Err(178),
    };
    Ok(if dark { on_dark } else { light })
}

type Key = (String, Vec<u16>);
#[derive(Default)]
struct Read { done: HashMap<Key, (u64, Arc<Vec<Part>>)>, asked: HashSet<Key>, tick: u64 }
static READ: LazyLock<Mutex<Read>> = LazyLock::new(Default::default);
static ASK: LazyLock<Mutex<mpsc::Sender<(Key, u32)>>> = LazyLock::new(|| {
    let (send, asked) = mpsc::channel::<(Key, u32)>();
    std::thread::spawn(move || {
        let engine = Engine::new();
        if let Err(e) = &engine { eprintln!("Goby: code has no colors: {e}"); }
        for (key, thread) in asked {
            let parts = engine.as_ref().ok().and_then(|e| e.parts(&key.1, &key.0)).unwrap_or_default();
            let mut r = READ.lock().unwrap();
            r.asked.remove(&key);
            r.tick += 1;
            let tick = r.tick;
            r.done.insert(key, (tick, Arc::new(parts)));
            if r.done.len() > KEPT { let old = r.done.iter().min_by_key(|d| d.1.0).map(|d| d.0.clone()).unwrap(); r.done.remove(&old); }
            drop(r);
            crate::prefs::tell_windows(thread, READY);
        }
    });
    Mutex::new(send)
});

/// What the parts of some code are, one after another, or none until it's been read.
pub fn parts(language: &str, code: &[u16]) -> Option<Arc<Vec<Part>>> {
    if code.len() > MOST { return Some(Arc::default()); }
    let key = (language.to_lowercase(), code.to_vec());
    let mut r = READ.lock().unwrap();
    r.tick += 1;
    let tick = r.tick;
    if let Some(d) = r.done.get_mut(&key) { d.0 = tick; return Some(d.1.clone()); }
    if r.asked.insert(key.clone()) { let _ = ASK.lock().unwrap().send((key, unsafe { GetCurrentThreadId() })); }
    None
}

/// Runs inside others cut them up, so that each character is in one: the innermost.
fn flat(runs: &[(usize, usize, Option<Kind>)]) -> Vec<Part> {
    let (mut out, mut open, mut at): (Vec<Part>, Vec<(usize, Option<Kind>)>, usize) = (vec![], vec![], 0);
    fn put(out: &mut Vec<Part>, from: usize, to: usize, kind: Option<Kind>) { if let Some(kind) = kind && to > from { out.push((from, to, kind)); } }
    // (A run Goby has no color for leaves what it's in its own.)
    let of = |open: &[(usize, Option<Kind>)]| open.iter().rev().find_map(|o| o.1);
    for r in runs.iter().chain([&(usize::MAX, usize::MAX, None)]) {
        while let Some(&(end, _)) = open.last() && end <= r.0 { put(&mut out, at, end, of(&open)); at = at.max(end); open.pop(); }
        if r.0 == usize::MAX { break; }
        put(&mut out, at, r.0, of(&open));
        at = at.max(r.0);
        open.push((r.1, r.2));
    }
    out
}

// MARK: The engine

type Ref = *mut c_void;
/// Chakra's own interface, which the `windows` crate doesn't have.
struct Engine { goby: Ref, undefined: Ref, string: unsafe extern "system" fn(*const u16, usize, *mut Ref) -> u32, call: unsafe extern "system" fn(Ref, *const Ref, u16, *mut Ref) -> u32, chars: unsafe extern "system" fn(Ref, *mut *const u16, *mut usize) -> u32, clear: unsafe extern "system" fn(*mut Ref) -> u32 }

impl Engine {
    /// For the thread it's made on.
    fn new() -> Result<Engine> {
        fn ok(code: u32) -> Result<()> { if code == 0 { Ok(()) } else { Err(Error::new(HRESULT(0x80004005u32 as i32), format!("JavaScript error {code:#x}"))) } }
        unsafe {
            let library = LoadLibraryExW(w!("chakra.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
            macro_rules! get { ($name:literal, $t:ty) => { std::mem::transmute::<unsafe extern "system" fn() -> isize, $t>(GetProcAddress(library, s!($name)).ok_or_else(Error::from_thread)?) } }
            type Made = unsafe extern "system" fn(*mut Ref) -> u32;
            let make = get!("JsCreateRuntime", unsafe extern "system" fn(u32, *const c_void, *mut Ref) -> u32);
            let context = get!("JsCreateContext", unsafe extern "system" fn(Ref, *mut Ref) -> u32);
            let enter = get!("JsSetCurrentContext", unsafe extern "system" fn(Ref) -> u32);
            let run = get!("JsRunScript", unsafe extern "system" fn(*const u16, usize, *const u16, *mut Ref) -> u32);
            let (global, undefined) = (get!("JsGetGlobalObject", Made), get!("JsGetUndefinedValue", Made));
            let id = get!("JsGetPropertyIdFromName", unsafe extern "system" fn(*const u16, *mut Ref) -> u32);
            let property = get!("JsGetProperty", unsafe extern "system" fn(Ref, Ref, *mut Ref) -> u32);
            let keep = get!("JsAddRef", unsafe extern "system" fn(Ref, *mut u32) -> u32);
            let mut e = Engine { goby: std::ptr::null_mut(), undefined: std::ptr::null_mut(), string: get!("JsPointerToString", _), call: get!("JsCallFunction", _), chars: get!("JsStringToPointer", _), clear: get!("JsGetAndClearException", _) };
            let (mut runtime, mut at, mut all, mut name, mut out) = (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            // No `eval`.
            ok(make(0x10, std::ptr::null(), &mut runtime))?;
            ok(context(runtime, &mut at))?;
            ok(enter(at))?;
            // (It's from before \p in regular expressions, for kinds of characters: these are near enough.)
            let script = SCRIPT.replace(r"(\\p{S}|\\p{P})", r"[!-\\/:-@\\[-`{-~\\u00A1-\\u00BF\\u2010-\\u2BFF\\u3000-\\u303F]")
                .replace(r"\p{XID_Start}", r"A-Za-z\u00AA-\uFFDC").replace(r"\p{XID_Continue}", r"[0-9A-Za-z_\u00AA-\uFFDC]").replace(r"\p{L}", r"A-Za-z\u00AA-\uFFDC");
            for part in [&script[..], WALK] { ok(run(HSTRING::from(part).as_ptr(), 0, w!("goby").as_ptr(), &mut out))?; }
            ok(global(&mut all))?;
            ok(undefined(&mut e.undefined))?;
            ok(id(w!("goby").as_ptr(), &mut name))?;
            ok(property(all, name, &mut e.goby))?;
            // (They're only looked for on the stack.)
            for held in [e.goby, e.undefined, at] { ok(keep(held, std::ptr::null_mut()))?; }
            Ok(e)
        }
    }
    fn parts(&self, code: &[u16], language: &str) -> Option<Vec<Part>> {
        // shortcut: code that takes a regular expression forever would leave the rest uncolored; stop it after a while (`JsDisableRuntimeExecution`) if it's ever seen.
        let language: Vec<u16> = language.encode_utf16().collect();
        unsafe {
            let mut args = [self.undefined; 3];
            for (n, text) in [code, &language].into_iter().enumerate() { if (self.string)(text.as_ptr(), text.len(), &mut args[n + 1]) != 0 { return None; } }
            let mut out = std::ptr::null_mut();
            if (self.call)(self.goby, args.as_ptr(), 3, &mut out) != 0 { let _ = (self.clear)(&mut out); return None; }
            let (mut p, mut n) = (std::ptr::null(), 0);
            if (self.chars)(out, &mut p, &mut n) != 0 { return None; }
            let runs: Vec<(usize, usize, String)> = serde_json::from_str(&String::from_utf16_lossy(std::slice::from_raw_parts(p, n))).ok()?;
            Some(flat(&runs.into_iter().filter(|r| r.1 > r.0 && r.1 <= code.len()).map(|r| (r.0, r.1, kind(&r.2))).collect::<Vec<_>>()))
        }
    }
}

/// What the checks look at: that runs inside others come out right.
pub fn flattened(runs: &[(usize, usize, &str)]) -> Vec<Part> { flat(&runs.iter().map(|r| (r.0, r.1, kind(r.2))).collect::<Vec<_>>()) }
