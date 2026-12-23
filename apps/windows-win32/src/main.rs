//! One note in a window: `Goby [note id | note file] [light|dark]`.
#![windows_subsystem = "windows"]
use goby_core::editor::ffi::Bound;
use goby_core::library::NoteLibrary;
use goby_win32::{files::Files, window};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Never the real notes, as it's a trial.
    let folder = std::env::var_os("GOBY_NOTES_DIR").map_or_else(|| std::env::temp_dir().join("goby-richedit-trial"), PathBuf::from);
    std::fs::create_dir_all(&folder)?;
    let library = NoteLibrary::new(Arc::new(Files::new(folder)));
    library.load();
    let theme = args.iter().find_map(|a| match a.as_str() { "dark" => Some(true), "light" => Some(false), _ => None });
    let id = match args.iter().find(|a| *a != "dark" && *a != "light") {
        Some(a) if Path::new(a).is_file() => {
            let file = std::fs::read_to_string(a)?;
            let id = serde_json::from_str::<serde_json::Value>(&file)?["id"].as_str().ok_or("the note has no id")?.to_uppercase();
            if !library.ids().contains(&id) { library.save(file); }
            id
        }
        Some(a) => a.to_uppercase(),
        None => library.ids().into_iter().next().ok_or("no notes: give a note's file")?,
    };
    let (ed, bound) = Bound::open(&library, id, window::settings())?;
    let gfx = window::start()?;
    window::NoteWindow::open(ed, Some(bound), gfx, theme, (460.0, 640.0), true)?;
    window::run();
    library.ids(); // Everything's written.
    Ok(())
}
