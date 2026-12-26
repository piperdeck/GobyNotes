//! The library's storage on the desktop: each key a file under the notes folder, as the Mac's and Android's are.

use goby_core::engine::Stored;
use goby_core::library::LibraryHost;
use std::collections::BTreeSet;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::{fs, thread, time::Duration};

pub struct Files {
    root: PathBuf,
    /// What storage hasn't taken yet, in order (a full disk, a file another program has open). A note's older chunks
    /// are only removed once the snapshot in their place is really there. Locked for each write and removal, so there's
    /// one at a time: a folder emptied by one mustn't go while another puts a file in it.
    waiting: Mutex<Vec<(String, Op)>>,
    unread: Mutex<Vec<String>>,
}

enum Op { Put(Vec<u8>), Remove }

/// Tried again for a moment: on Windows, a virus scanner or a backup can hold a file just as it's wanted.
fn patiently<T>(times: u64, f: impl Fn() -> io::Result<T>) -> io::Result<T> {
    let mut n = 1;
    loop {
        match f() {
            Err(e) if n < times && e.kind() != ErrorKind::NotFound => { thread::sleep(Duration::from_millis(20 * n)); n += 1; }
            done => return done,
        }
    }
}

impl Files {
    pub fn new(root: PathBuf) -> Self { Files { root, waiting: Mutex::default(), unread: Mutex::default() } }

    /// Where a note's files are.
    pub fn folder(&self, id: &str) -> PathBuf { self.root.join("docs").join(id.to_uppercase()) }
    /// Whether something isn't saved yet. It's tried again with each write after it, and by `retry`.
    pub fn unsaved(&self) -> bool { self.waiting.lock().unwrap().iter().any(|w| matches!(w.1, Op::Put(_))) }
    pub fn retry(&self) { self.drain(&mut self.waiting.lock().unwrap(), 1); }
    /// The files that are there but couldn't be read: what was read without them mustn't be written over them.
    pub fn unread(&self) -> Vec<String> { self.unread.lock().unwrap().clone() }

    fn act(&self, key: String, op: Op) {
        let mut waiting = self.waiting.lock().unwrap();
        let patience = if waiting.is_empty() { 6 } else { 1 };
        if matches!(op, Op::Put(_)) { waiting.retain(|w| w.0 != key || matches!(w.1, Op::Put(_))); }
        waiting.push((key, op));
        self.drain(&mut waiting, patience);
    }

    /// Does what's waiting, up to a file that can't be written. (One that can't be removed holds nothing up.)
    fn drain(&self, waiting: &mut Vec<(String, Op)>, patience: u64) {
        let mut at = 0;
        while let Some((key, op)) = waiting.get(at) {
            let done = patiently(patience, || match op { Op::Put(data) => self.write(key, data), Op::Remove => self.delete(key) });
            match (done, op) {
                (Ok(()), _) => { waiting.remove(at); }
                (Err(e), Op::Put(_)) => { eprintln!("Goby: couldn't write {key}: {e}"); return; }
                (Err(e), Op::Remove) => { eprintln!("Goby: couldn't remove {key}: {e}"); at += 1; }
            }
        }
    }

    fn write(&self, key: &str, data: &[u8]) -> io::Result<()> {
        let path = self.file(key);
        // Written beside it, then moved over it (which replaces it, on Windows too), so it's never half written.
        let tmp = path.with_file_name(format!(".{}.tmp", path.file_name().unwrap_or_default().to_string_lossy()));
        path.parent().map_or(Ok(()), fs::create_dir_all)?;
        fs::write(&tmp, data)?;
        fs::rename(&tmp, &path)
    }

    fn delete(&self, key: &str) -> io::Result<()> {
        let path = self.file(key);
        match fs::remove_file(&path) { Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()), done => done? }
        // The folders it was in go once they're empty, so deleting a note leaves none behind.
        let mut dir = path.parent();
        while let Some(d) = dir && d != self.root && fs::remove_dir(d).is_ok() { dir = d.parent(); }
        Ok(())
    }

    fn file(&self, key: &str) -> PathBuf { self.root.join(key) }

    /// Every file under the folder `prefix` is in, as its key, with the key starting with `prefix`: as storage will be.
    fn found(&self, prefix: &str) -> Vec<String> {
        let folder = prefix.rsplit_once('/').map_or("", |(f, _)| f);
        let mut out = BTreeSet::new();
        let waiting = self.waiting.lock().unwrap();
        walk(&self.file(folder), &mut |path| {
            let Ok(rel) = path.strip_prefix(&self.root) else { return };
            let key = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            if key.starts_with(prefix) { out.insert(key); }
        });
        for (key, op) in waiting.iter().filter(|w| w.0.starts_with(prefix)) {
            match op { Op::Put(_) => { out.insert(key.clone()); } Op::Remove => { out.remove(key); } }
        }
        out.into_iter().collect()
    }

    fn legacy(&self, id: &str) -> PathBuf { self.root.join(format!("{id}.json")) }
}

fn walk(dir: &Path, f: &mut dyn FnMut(&Path)) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        if e.file_name().to_string_lossy().starts_with('.') { continue; }
        if path.is_dir() { walk(&path, f) } else { f(&path) }
    }
}

impl LibraryHost for Files {
    fn load(&self, key: String) -> Option<Vec<u8>> {
        if let Some((_, op)) = self.waiting.lock().unwrap().iter().rfind(|w| w.0 == key) {
            return match op { Op::Put(data) => Some(data.clone()), Op::Remove => None };
        }
        match patiently(6, || fs::read(self.file(&key))) {
            Ok(data) => Some(data),
            Err(e) => { if e.kind() != ErrorKind::NotFound { eprintln!("Goby: couldn't read {key}: {e}"); self.unread.lock().unwrap().push(key); } None }
        }
    }
    fn load_prefix(&self, prefix: String) -> Vec<Stored> {
        self.found(&prefix).into_iter().filter_map(|key| Some(Stored { data: self.load(key.clone())?, key })).collect()
    }
    fn keys(&self, prefix: String) -> Vec<String> { self.found(&prefix) }
    fn put(&self, key: String, data: Vec<u8>) { self.act(key, Op::Put(data)); }
    fn remove(&self, key: String) { self.act(key, Op::Remove); }
    fn stamp_text(&self, date: String, kind: String) -> String { crate::stamps::stamp(&date, kind == "today").unwrap_or(date) }

    fn legacy_ids(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(&self.root) else { return vec![] };
        entries.flatten().filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            (e.path().is_file() && !name.starts_with('.')).then(|| name.strip_suffix(".json").map(String::from)).flatten()
        }).collect()
    }
    fn read_legacy(&self, id: String) -> Option<String> { fs::read_to_string(self.legacy(&id)).ok() }
    fn backup_legacy(&self, id: String) {
        let backup = self.root.join("json-backup").join(format!("{id}.json"));
        let _ = fs::create_dir_all(self.root.join("json-backup"));
        let _ = fs::remove_file(&backup);
        if let Err(e) = fs::rename(self.legacy(&id), &backup) { eprintln!("Goby: couldn't back up {id}.json: {e}"); }
    }

    // shortcut: Windows has no sync and one window, so nothing changes a note underneath it; tell the app once it syncs.
    fn changed(&self, _id: String, _note: Option<String>) {}
    // shortcut: Windows has no link chips to other notes yet; redraw them here once it does.
    fn links_changed(&self, _ids: Vec<String>) { crate::links::changed(); }
}
