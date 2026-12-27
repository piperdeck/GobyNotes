//! All Notes, or one note in a window: `Goby [new | quit | note id | goby://note/… | note file | samples] [light|dark]`.
//! `samples` and a note file have a library of their own each, never the real one.
#![windows_subsystem = "windows"]
use goby_core::library::NoteLibrary;
use goby_win32::{app::{self, App}, files::Files, home::Home, places, samples, updates, window};
use std::path::Path;
use std::sync::Arc;

fn main() {
    if let Err(e) = run() { app::tell(&format!("Goby couldn't start.\n\n{e}")); std::process::exit(1); }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let tried = updates::begin();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let theme = args.iter().find_map(|a| match a.as_str() { "dark" => Some(true), "light" => Some(false), _ => None });
    let mut what = args.iter().find(|a| !matches!(a.as_str(), "dark" | "light")).cloned().unwrap_or_default();
    // (Windows starts it so, when the person signs in.)
    let quiet = what == "start";
    if quiet { what.clear(); }
    let trial = |name: &str| std::env::var_os("GOBY_NOTES_DIR").map_or_else(|| std::env::temp_dir().join(name), Into::into);
    let samples = what == "samples";
    let folder = if samples { what.clear(); trial("goby-home-trial") }
        else if Path::new(&what).is_file() { what = Path::new(&what).canonicalize()?.to_string_lossy().into_owned(); trial("goby-richedit-trial") }
        else { app::notes_folder()? };
    std::fs::create_dir_all(&folder)?;
    if !samples && std::env::var_os("GOBY_NOTES_DIR").is_none() { let _ = places::KEY.set("Goby"); }
    let name = app::name(&folder)?;
    if !app::first(&name, if quiet { "start" } else { &what })? { return Ok(()); }
    // (Only while nothing is open; and not again right after one was tried, or one that can't go in would never let Goby start.)
    if !tried && updates::put_in(&args) { return Ok(()); }

    let notes = folder.clone();
    let files = Arc::new(Files::new(folder));
    let library = NoteLibrary::new(files.clone());
    goby_win32::links::know(&library);
    goby_win32::images::know(files.clone(), &notes);
    let unreadable = library.load();
    if !files.unread().is_empty() { return Err("Another program is using some of your notes, so they can't be read. Nothing was changed. Try again in a moment.".into()); }
    // (Not when some notes couldn't be read: their images would seem to be nobody's.)
    if unreadable.is_empty() { goby_win32::images::tidy(&library); }
    if samples && library.ids().is_empty() { for n in samples::notes(60) { library.save(n); } }
    let home = Home::hidden(library.clone(), window::start()?, theme, (980.0, 680.0))?;
    let app = App::start(&name, library.clone(), files, home)?;
    // (The samples are all open, as far as they say.)
    app.begin(if quiet { "start" } else { &what }, !samples);
    if !unreadable.is_empty() { app::tell(&format!("{} of your notes can't be read. They've been left as they are.", unreadable.len())); }
    window::run();
    library.ids(); // Everything's written.
    if updates::GOING_IN.load(std::sync::atomic::Ordering::SeqCst) && !updates::put_in(&[]) { app::tell("The update couldn't be put in. Goby tries again the next time it starts."); }
    Ok(())
}
