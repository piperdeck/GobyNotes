//! The library's storage on the desktop: each key a file under the notes folder, as the Mac's and Android's are.

use goby_core::engine::Stored;
use goby_core::library::LibraryHost;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct Files {
    root: PathBuf,
    /// One write or removal at a time: a folder emptied by one mustn't go while another puts a file in it.
    lock: Mutex<()>,
}

impl Files {
    pub fn new(root: PathBuf) -> Self { Files { root, lock: Mutex::new(()) } }

    fn file(&self, key: &str) -> PathBuf { self.root.join(key) }

    /// Every file under the folder `prefix` is in, as its key, with the key starting with `prefix`.
    fn found(&self, prefix: &str) -> Vec<(String, PathBuf)> {
        let folder = prefix.rsplit_once('/').map_or("", |(f, _)| f);
        let mut out = Vec::new();
        walk(&self.file(folder), &mut |path| {
            let Ok(rel) = path.strip_prefix(&self.root) else { return };
            let key = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            if key.starts_with(prefix) { out.push((key, path.to_path_buf())); }
        });
        out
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
    fn load(&self, key: String) -> Option<Vec<u8>> { fs::read(self.file(&key)).ok() }
    fn load_prefix(&self, prefix: String) -> Vec<Stored> {
        self.found(&prefix).into_iter().filter_map(|(key, path)| Some(Stored { key, data: fs::read(path).ok()? })).collect()
    }
    fn keys(&self, prefix: String) -> Vec<String> { self.found(&prefix).into_iter().map(|(k, _)| k).collect() }
    fn put(&self, key: String, data: Vec<u8>) {
        let _held = self.lock.lock().unwrap();
        let path = self.file(&key);
        // Written beside it, then moved over it (which replaces it, on Windows too), so it's never half written.
        let tmp = path.with_file_name(format!(".{}.tmp", path.file_name().unwrap_or_default().to_string_lossy()));
        let written = path.parent().map_or(Ok(()), fs::create_dir_all).and_then(|_| fs::write(&tmp, &data)).and_then(|_| fs::rename(&tmp, &path));
        if let Err(e) = written { eprintln!("Goby: couldn't write {key}: {e}"); }
    }
    fn remove(&self, key: String) {
        let _held = self.lock.lock().unwrap();
        let path = self.file(&key);
        if fs::remove_file(&path).is_err() { return; }
        // The folders it was in go once they're empty, so deleting a note leaves none behind.
        let mut dir = path.parent();
        while let Some(d) = dir && d != self.root && fs::remove_dir(d).is_ok() { dir = d.parent(); }
    }
    // shortcut: stamps are searched as their ISO dates; give the app's own format once Windows has search.
    fn stamp_text(&self, date: String, _kind: String) -> String { date }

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
    fn links_changed(&self, _ids: Vec<String>) {}
}
