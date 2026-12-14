//! Every formatVersion 2 note file with tags as objects in a folder (`STICKLER_NOTES`, a copy of a real library's `Notes`) read and written back by the core
//! comes back byte for byte: files Stickler wrote are already as it writes them. Not run by default:
//! `STICKLER_NOTES=<folder> cargo test --test real_notes -- --ignored --nocapture`, with `STICKLER_WRITE_TO=<folder>` to
//! keep what it writes for every file (formatVersion 1's included), to compare two versions of the core.

use stickler_core::note;

#[test]
#[ignore]
fn real_notes_come_back_unchanged() {
    let dir = std::env::var("STICKLER_NOTES").expect("STICKLER_NOTES");
    let (mut same, mut changed, mut older) = (0, vec![], 0);
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") { continue; }
        let file = std::fs::read_to_string(&path).unwrap();
        let Ok(n) = note::load(&file) else { continue };
        let saved = note::save(&n);
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        // To compare two versions of the core: what it writes for each, there.
        if let Ok(to) = std::env::var("STICKLER_WRITE_TO") { std::fs::write(format!("{to}/{name}"), &saved).unwrap(); }
        // formatVersion 1 files are converted, and older 2 ones' tags made objects, so they change.
        if !file.contains("\"formatVersion\" : 2") || !file.contains("\"tags\" :") { older += 1; continue; }
        if saved == file { same += 1 } else { changed.push(name) }
    }
    println!("{same} unchanged, {} changed: {changed:?} ({older} older files skipped)", changed.len());
    assert!(changed.is_empty());
}
