//! Spelling (specs/features/editing.md): Windows' own spell checker, on a thread of its own, and the lines under words
//! it doesn't know.
use crate::draw::*;
use crate::pointer::span;
use crate::view::View;
use goby_core::editor::content::OBJECT;
use goby_core::parse::{Span, code_parser::inline_spans};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex, mpsc};
use std::time::Duration;
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::Globalization::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::WM_APP;
use windows::core::*;

/// Some lines have been read.
pub const READY: u32 = WM_APP + 10;
/// The most lines remembered, and the longest that's read.
const KEPT: usize = 4000;
const MOST: usize = 20_000;

type Wrong = Arc<Vec<(usize, usize)>>;
enum Ask { Read(Vec<u16>, u32), Suggest(String, mpsc::Sender<Vec<String>>), Learn(String, u32), Ignore(String, u32) }
#[derive(Default)]
struct Read { done: HashMap<Vec<u16>, Wrong>, asked: HashSet<Vec<u16>> }
static READ: LazyLock<Mutex<Read>> = LazyLock::new(Default::default);
static ASK: LazyLock<Mutex<mpsc::Sender<Ask>>> = LazyLock::new(|| {
    let (send, asked) = mpsc::channel();
    std::thread::spawn(move || {
        let checker = checker();
        if let Err(e) = &checker { eprintln!("Goby: spelling isn't checked: {e}"); }
        let checker = checker.ok();
        for ask in asked {
            // Everything's read again once a word's known.
            let taught = |done: Result<()>, thread: u32| { if done.is_ok() { READ.lock().unwrap().done.clear(); } crate::prefs::tell_windows(thread, READY); };
            match (ask, &checker) {
                (Ask::Read(line, thread), c) => {
                    let wrong = c.as_ref().and_then(|c| wrong(c, &line).ok()).unwrap_or_default();
                    let mut r = READ.lock().unwrap();
                    r.asked.remove(&line);
                    // shortcut: forgets them all at once; keep the newest when a note shows thousands of lines at a time.
                    if r.done.len() >= KEPT { r.done.clear(); }
                    r.done.insert(line, Arc::new(wrong));
                    let more = !r.asked.is_empty();
                    drop(r);
                    if !more { crate::prefs::tell_windows(thread, READY); }
                }
                (Ask::Suggest(word, to), c) => { let _ = to.send(c.as_ref().and_then(|c| suggested(c, &word).ok()).unwrap_or_default()); }
                (Ask::Learn(word, thread), Some(c)) => taught(unsafe { c.Add(&HSTRING::from(word)) }, thread),
                (Ask::Ignore(word, thread), Some(c)) => taught(unsafe { c.Ignore(&HSTRING::from(word)) }, thread),
                _ => {}
            }
        }
    });
    Mutex::new(send)
});
fn ask(what: Ask) { let _ = ASK.lock().unwrap().send(what); }

/// shortcut: one language, the account's (or English); check each keyboard's when people write in several.
fn checker() -> Result<ISpellChecker> {
    unsafe {
        let how = CoInitializeEx(None, COINIT_MULTITHREADED);
        if how.is_err() && how != RPC_E_CHANGED_MODE { return Err(how.into()); }
        let all: ISpellCheckerFactory = CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER)?;
        let mut name = [0u16; 85];
        let n = GetUserDefaultLocaleName(&mut name).max(1) as usize - 1;
        let own = HSTRING::from_wide(&name[..n]);
        let own = if all.IsSupported(&own).is_ok_and(|s| s.as_bool()) { own } else { HSTRING::from("en-US") };
        all.CreateSpellChecker(&own)
    }
}
fn wrong(c: &ISpellChecker, line: &[u16]) -> Result<Vec<(usize, usize)>> {
    let mut out = vec![];
    unsafe {
        let all = c.Check(&HSTRING::from_wide(line))?;
        loop {
            let mut next = None;
            if all.Next(&mut next) != windows::Win32::Foundation::S_OK { break; }
            let Some(e) = next else { break };
            if e.CorrectiveAction()? != CORRECTIVE_ACTION_NONE { out.push((e.StartIndex()? as usize, e.Length()? as usize)); }
        }
    }
    Ok(out)
}
fn suggested(c: &ISpellChecker, word: &str) -> Result<Vec<String>> {
    let mut out = vec![];
    unsafe {
        let all = c.Suggest(&HSTRING::from(word))?;
        while out.len() < 5 {
            let (mut next, mut n) = ([PWSTR::null()], 0);
            if all.Next(&mut next, Some(&mut n)) != windows::Win32::Foundation::S_OK || n == 0 { break; }
            let s = next[0].to_string();
            CoTaskMemFree(Some(next[0].0 as _));
            // (A word it knows is suggested for itself.)
            if let Ok(s) = s && s != word { out.push(s); }
        }
    }
    Ok(out)
}

/// The words a line has that aren't known, or none until it's been read.
pub fn read(line: &[u16]) -> Option<Wrong> {
    if line.len() > MOST { return Some(Wrong::default()); }
    let mut r = READ.lock().unwrap();
    if let Some(d) = r.done.get(line) { return Some(d.clone()); }
    if r.asked.insert(line.to_vec()) { ask(Ask::Read(line.to_vec(), unsafe { GetCurrentThreadId() })); }
    None
}
/// What a word may have been meant as. (It's for a menu, which doesn't wait for long.)
pub fn suggestions(word: &str) -> Vec<String> {
    let (to, from) = mpsc::channel();
    ask(Ask::Suggest(word.into(), to));
    from.recv_timeout(Duration::from_secs(1)).unwrap_or_default()
}
/// Adds a word to the account's dictionary in Windows, or passes over it until Goby quits.
pub fn learn(word: &str) { ask(Ask::Learn(word.into(), unsafe { GetCurrentThreadId() })); }
pub fn ignore(word: &str) { ask(Ask::Ignore(word.into(), unsafe { GetCurrentThreadId() })); }

/// Whether what's around a word is an address, which isn't spelled.
fn in_address(line: &[u16], (from, length): (usize, usize)) -> bool {
    let space = |c: &u16| char::from_u32(*c as u32).is_some_and(char::is_whitespace) || *c == OBJECT;
    let start = line[..from].iter().rposition(space).map_or(0, |n| n + 1);
    let end = line[from + length..].iter().position(space).map_or(line.len(), |n| from + length + n);
    let around = String::from_utf16_lossy(&line[start..end]);
    around.contains("://") || around.contains("www.") || around.contains('@') || around.contains('\\')
}

impl View {
    /// The words on a line that aren't known, but for code, addresses, and the one that's being typed.
    pub fn misspelled(&self, k: usize) -> Vec<Span> {
        let c = &self.ed.content;
        if !self.look.spells || !self.rows.is_empty() || c.is_in_code(k) { return vec![]; }
        let (from, to) = (c.content_start(k), c.end(k));
        if from >= to { return vec![]; }
        let line = &c.text[from..to];
        let plain: Vec<u16> = line.iter().map(|u| if *u == OBJECT { b' ' as u16 } else { *u }).collect();
        let Some(wrong) = read(&plain) else { return vec![] };
        if wrong.is_empty() { return vec![]; }
        let code = inline_spans(line, Span::new(0, line.len()));
        let caret = self.ends();
        wrong.iter().copied().filter(|w| w.0 + w.1 <= line.len() && !in_address(line, *w) && !code.iter().any(|s| w.0 < s.end() && s.location < w.0 + w.1))
            .map(|(at, length)| Span::new(from + at, length))
            .filter(|s| !self.focused || caret.0 != caret.1 || s.end() != caret.1)
            .collect()
    }
    pub(crate) fn draw_misspelled(&self, pen: &Pen, lines: impl Iterator<Item = usize>) {
        for s in lines.flat_map(|k| self.misspelled(k)) {
            for r in self.boxes(s.location, s.end()) {
                let y = r.bottom - 1.5;
                let points: Vec<(f32, f32)> = (0..=((r.right - r.left) / 2.0) as usize).map(|n| (r.left + 2.0 * n as f32, y + if n % 2 == 0 { 0.75 } else { -0.75 })).collect();
                if points.len() > 1 { pen.line(&points, 0xE0443E, 1.0); }
            }
        }
    }
    /// The word a menu can spell: the one the caret's in, or that's selected.
    pub fn misspelled_here(&self) -> Option<(Span, String)> {
        let v = self.inner().unwrap_or(self);
        let (own, c) = (span(v.ends()), &v.ed.content);
        v.misspelled(c.line_of(own.location)).into_iter().find(|s| own.location >= s.location && own.end() <= s.end()).map(|s| (s, String::from_utf16_lossy(&c.text[s.location..s.end()])))
    }
    pub fn respell(&mut self, s: Span, word: &str) -> Result<()> {
        let at = [(s.location, s.end())];
        match self.inner_mut() { Some(v) => v.set_cursors(&at)?, None => self.set_cursors(&at)? }
        self.act(goby_core::editor::Input::Type { text: word.into(), kinds: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses_arent_spelled() {
        let line: Vec<u16> = "see https://exampel.com/pge or teh me@exampel.com".encode_utf16().collect();
        assert!(in_address(&line, (12, 7)) && in_address(&line, (24, 3)) && !in_address(&line, (31, 3)) && in_address(&line, (38, 7)));
    }
}
