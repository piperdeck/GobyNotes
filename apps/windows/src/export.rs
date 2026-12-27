//! Notes as files other apps read (specs/features/export.md): Markdown, plain text, PDF and HTML, one with a save dialog or
//! several into a folder. And the HTML a copy gives other apps, which is made the same way. A PDF is the HTML, set out in
//! pages by WebView2, the web engine that comes with Windows 11.
use crate::draw::{Gfx, paper};
use crate::{images, links, prefs, stamps};
use goby_core::editor::content::{Content, Placed};
use goby_core::editor::html::{self, HtmlOptions, Picture};
use goby_core::editor::markdown::{self, MarkdownOptions};
use goby_core::editor::Editor;
use goby_core::library::NoteLibrary;
use goby_core::note::Note;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler, NavigationCompletedEventHandler, PrintToPdfCompletedHandler};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Format { Markdown, Text, Pdf, Html }
impl Format {
    pub const ALL: [Format; 4] = [Format::Markdown, Format::Text, Format::Pdf, Format::Html];
    fn is_styled(self) -> bool { matches!(self, Format::Pdf | Format::Html) }
    pub fn ending(self) -> &'static str { match self { Format::Markdown => "md", Format::Text => "txt", Format::Pdf => "pdf", Format::Html => "html" } }
    fn name(self) -> &'static str { match self { Format::Markdown => "Markdown", Format::Text => "Plain Text", Format::Pdf => "PDF", Format::Html => "HTML" } }
}

fn shown(o: &Placed) -> String {
    match o.list.as_str() { "links" => links::text(o), "stamps" => stamps::stamp(o.json.get("date").and_then(|d| d.as_str()).unwrap_or(""), o.json.get("kind").is_some_and(|k| k == "today")).unwrap_or_default(), _ => String::new() }
}

/// An image as a page has it: whole, in its own format, or a PNG if it's cropped or browsers don't read that.
fn picture(gfx: &Gfx, image: &Note) -> Option<Picture> {
    let (bytes, _, kind) = images::given(gfx, image, true)?;
    let (w, h) = images::shown_size(image, goby_core::crop::of(image));
    Some(Picture { kind: kind.into(), data: goby_core::note::to_base64(&bytes), width: w.round() as u32, height: h.round() as u32 })
}

/// What was copied, as other apps take it with its formatting.
pub fn copied_html(gfx: &Gfx, note: &Note) -> String {
    html::fragment(&Content::from_note(note.clone()), &prefs::editor(), &HtmlOptions { note_id: String::new(), shown: &shown, picture: &|i| picture(gfx, i), bare: true })
}

/// A note as a file's text (a PDF's: the HTML it's made of). None: there's no such note.
pub fn written(gfx: &Gfx, library: &NoteLibrary, id: &str, format: Format, styles: &[String]) -> Option<String> {
    let serde_json::Value::Object(note) = serde_json::from_str(&library.note(id.into())?).ok()? else { return None };
    let content = Content::from_note(note.clone());
    if !format.is_styled() {
        let titled = |id: &str| library.summary(id.into()).map(|s| s.title);
        let mark = prefs::text("widgetCharacter").chars().next().unwrap_or(';');
        return Some(markdown::export(&content, &MarkdownOptions { note_id: id.into(), widget_char: mark, stamp_text: &stamps::written, note_title: &titled }));
    }
    let title = library.summary(id.into()).map(|s| s.title).unwrap_or_default();
    let color = format!("#{:06X}", paper(note.get("color").and_then(|c| c.as_str()).unwrap_or("yellow"), false));
    let styles: Vec<&str> = styles.iter().map(String::as_str).collect();
    let o = HtmlOptions { note_id: id.into(), shown: &shown, picture: &|i| picture(gfx, i), bare: false };
    Some(html::document(&Editor::new(content, prefs::editor()), &note, &title, &language(), &color, &styles, &o))
}
fn language() -> String {
    let mut name = [0; 85];
    let n = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut name) } as usize;
    String::from_utf16_lossy(&name[..n.saturating_sub(1)]).split('-').next().filter(|l| !l.is_empty()).unwrap_or("en").into()
}

// MARK: Stylesheets

pub fn default_stylesheet() -> PathBuf { PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".goby").join("goby-pdf.css") }
/// The person's stylesheet, made with the defaults in it if there's none.
pub fn stylesheet() -> std::io::Result<PathBuf> {
    let chosen = prefs::text("exportStylesheet");
    let path = if chosen.is_empty() { default_stylesheet() } else { PathBuf::from(chosen) };
    if !path.exists() {
        if let Some(folder) = path.parent() { std::fs::create_dir_all(folder)?; }
        std::fs::write(&path, html::USER_STYLES)?;
    }
    Ok(path)
}
/// Goby's own stylesheet, with the fonts chosen in Settings, then the person's.
pub fn styles() -> Vec<String> {
    let font = |key: &str, or: &str| { let f = prefs::text(key).replace(['"', '<'], ""); if f.is_empty() { or.to_string() } else { format!("\"{f}\", {or}") } };
    let mono = "\"Cascadia Mono\", Consolas, monospace";
    let fonts = format!("/* Goby's stylesheet. It comes first, so the user's stylesheet overrides any of it. */\n:root {{\n  /* The typefaces chosen in Goby's Settings. */\n  --font-sans: {};\n  --font-serif: {};\n  --font-mono: {};\n  --font-code: {};\n}}\n",
        font("sansFont", "\"Segoe UI\", Arial, sans-serif"), font("serifFont", "Georgia, \"Times New Roman\", serif"), font("monoFont", mono), font("codeFont", mono));
    let own = stylesheet().and_then(std::fs::read_to_string).unwrap_or_else(|e| { eprintln!("Goby: the export stylesheet: {e}"); html::USER_STYLES.into() });
    vec![fonts + html::STYLES, own]
}

// MARK: Files

/// A file name for a note, without its ending: its title, without what Windows can't have in one, or its ID.
pub fn base_name(title: &str, id: &str) -> String {
    let safe: String = title.chars().filter(|c| !c.is_control()).map(|c| if "/\\:*?\"<>|".contains(c) { '-' } else { c }).collect();
    let name: String = safe.trim().trim_start_matches('.').chars().take(100).collect();
    let name = name.trim_end_matches(['.', ' ']).trim_start().to_string();
    // (Names Windows keeps for devices.)
    let first = name.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let device = matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL") || first.len() == 4 && (first.starts_with("COM") || first.starts_with("LPT")) && first.ends_with(|c: char| c.is_ascii_digit());
    if name.is_empty() { id.into() } else if device { format!("{name}_") } else { name }
}
/// A name for each note, with 1, 2, 3… after any that's taken.
pub fn names(all: &[(String, String)], ending: &str, there: &[String]) -> Vec<String> {
    let mut taken: HashSet<String> = there.iter().map(|n| n.to_lowercase()).collect();
    all.iter().map(|(title, id)| {
        let base = base_name(title, id);
        let name = std::iter::once(format!("{base}.{ending}")).chain((1..).map(|n| format!("{base} {n}.{ending}"))).find(|n| !taken.contains(&n.to_lowercase())).unwrap();
        taken.insert(name.to_lowercase());
        name
    }).collect()
}
/// Writes notes into a folder. What was already there stays. PDFs are only named, and come when they're `printed`.
pub fn write_all(gfx: &Gfx, library: &NoteLibrary, ids: &[String], format: Format, folder: &Path) -> std::io::Result<Vec<(PathBuf, String)>> {
    let there: Vec<String> = std::fs::read_dir(folder)?.flatten().map(|f| f.file_name().to_string_lossy().into()).collect();
    let titled: Vec<(String, String)> = ids.iter().map(|id| (library.summary(id.clone()).map(|s| s.title).unwrap_or_default(), id.clone())).collect();
    let styles = if format.is_styled() { styles() } else { vec![] };
    let mut out = vec![];
    for (name, id) in names(&titled, format.ending(), &there).into_iter().zip(ids) {
        let Some(text) = written(gfx, library, id, format, &styles) else { continue };
        let path = folder.join(name);
        if format == Format::Pdf { out.push((path, text)); continue; }
        // (Never over a file that's come since.)
        std::io::Write::write_all(&mut std::fs::File::options().write(true).create_new(true).open(&path)?, text.as_bytes())?;
        out.push((path, text));
    }
    Ok(out)
}

// MARK: PDFs

type Done = std::result::Result<(), Box<dyn std::error::Error>>;
/// Waits for one of WebView2's answers, which come as messages to the thread that asked.
fn answer<T>(from: &Receiver<T>, until: Instant) -> std::result::Result<T, Box<dyn std::error::Error>> {
    loop {
        match from.try_recv() { Ok(v) => return Ok(v), Err(TryRecvError::Disconnected) => return Err("WebView2 stopped.".into()), Err(TryRecvError::Empty) => {} }
        if Instant::now() > until { return Err("Making the PDF took too long.".into()); }
        unsafe {
            MsgWaitForMultipleObjects(None, false, 200, QS_ALLINPUT);
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
        }
    }
}
/// Loads a page in a WebView2 nobody sees, and has it write a PDF. Its files go in `folder`.
fn web_print(page: &Path, made: &Path, folder: &Path) -> Done {
    let until = Instant::now() + Duration::from_secs(60);
    unsafe {
        let (tell, told) = channel();
        let started = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |r, e| { let _ = tell.send(r.map(|_| e)); Ok(()) }));
        let missing = |e: Error| -> Box<dyn std::error::Error> { if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() { "Making a PDF needs Microsoft Edge WebView2, which isn't installed.".into() } else { e.into() } };
        CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &HSTRING::from(folder.join("webview").as_path()), None, &started).map_err(missing)?;
        let web = answer(&told, until)?.map_err(missing)?.ok_or("WebView2 didn't start.")?;

        let (tell, told) = channel();
        web.CreateCoreWebView2Controller(HWND_MESSAGE, &CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |r, c| { let _ = tell.send(r.map(|_| c)); Ok(()) })))?;
        let holds = answer(&told, until)??.ok_or("WebView2 didn't start.")?;
        let done = (|| -> Done {
            let view = holds.CoreWebView2()?;
            let (tell, told) = channel();
            let loaded = NavigationCompletedEventHandler::create(Box::new(move |_, about| {
                let mut well = BOOL(0);
                if let Some(a) = about { a.IsSuccess(&mut well)?; }
                let _ = tell.send(well.as_bool());
                Ok(())
            }));
            view.add_NavigationCompleted(&loaded, &mut 0)?;
            view.Navigate(&HSTRING::from(format!("file:///{}", page.display().to_string().replace('\\', "/").replace('%', "%25").replace('#', "%23").replace(' ', "%20"))))?;
            if !answer(&told, until)? { return Err("WebView2 couldn't open the note.".into()); }

            let how = web.cast::<ICoreWebView2Environment6>()?.CreatePrintSettings()?;
            how.SetShouldPrintBackgrounds(true)?;
            how.SetShouldPrintHeaderAndFooter(false)?;
            let (tell, told) = channel();
            let printed = PrintToPdfCompletedHandler::create(Box::new(move |r, well| { let _ = tell.send(r.map(|_| well)); Ok(()) }));
            view.cast::<ICoreWebView2_7>()?.PrintToPdf(&HSTRING::from(made), &how, &printed)?;
            if answer(&told, until)?? { Ok(()) } else { Err("WebView2 didn't make the PDF.".into()) }
        })();
        let _ = holds.Close();
        done
    }
}
/// Sets HTML out in pages. It takes a second or two. `over`: whatever's there already.
pub fn print(html: &str, to: &Path, over: bool) -> Done {
    let folder = std::env::temp_dir().join(format!("goby-pdf-{:?}", GUID::new()?));
    std::fs::create_dir_all(&folder)?;
    let done = (|| -> Done {
        let (page, made) = (folder.join("note.html"), folder.join("note.pdf"));
        // (Nothing in a note may run.)
        std::fs::write(&page, html.replacen("<head>", "<head>\n<meta http-equiv=\"Content-Security-Policy\" content=\"script-src 'none'\">", 1))?;
        // (A thread of its own: WebView2 answers with messages, and the windows' thread has others waiting.)
        std::thread::scope(|s| s.spawn(|| unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().map_err(|e| e.to_string())?;
            let done = web_print(&page, &made, &folder).map_err(|e| e.to_string());
            CoUninitialize();
            done
        }).join()).map_err(|_| "Making the PDF failed.")??;
        let pdf = std::fs::read(&made).ok().filter(|b| b.starts_with(b"%PDF")).ok_or("WebView2 didn't make the PDF.")?;
        let mut how = std::fs::File::options();
        if over { how.create(true).truncate(true) } else { how.create_new(true) };
        Ok(std::io::Write::write_all(&mut how.write(true).open(to)?, &pdf)?)
    })();
    // (WebView2's last programs can hold its folder a moment longer.)
    for _ in 0..50 { if std::fs::remove_dir_all(&folder).is_ok() { break; } std::thread::sleep(Duration::from_millis(100)); }
    done
}
/// `print`, for each, while Goby goes on.
// shortcut: quitting Goby in those few seconds leaves the rest unmade; have it wait if anyone runs into that.
fn print_all(all: Vec<(PathBuf, String)>, over: bool) {
    std::thread::spawn(move || for (path, html) in all { if let Err(e) = print(&html, &path, over) { return crate::app::tell(&format!("{} couldn't be exported.\n\n{e}", path.display())); } });
}

// MARK: Asking where

const FORMAT: u32 = 100;
/// Asks where the notes go, and as what, then writes them.
pub fn ask(gfx: &Gfx, window: HWND, library: &NoteLibrary, ids: &[String]) {
    let done = match ids { [] => return, [id] => one(gfx, window, library, id), _ => several(gfx, window, library, ids) };
    if let Err(e) = done { unsafe { MessageBoxW(Some(window), &HSTRING::from(format!("That couldn't be exported.\n\n{e}")), w!("Goby"), MB_OK | MB_ICONWARNING); } }
}
fn one(gfx: &Gfx, window: HWND, library: &NoteLibrary, id: &str) -> Done {
    let title = library.summary(id.into()).map(|s| s.title).unwrap_or_default();
    let texts: Vec<(HSTRING, HSTRING)> = Format::ALL.iter().map(|f| (f.name().into(), format!("*.{}", f.ending()).into())).collect();
    let types: Vec<COMDLG_FILTERSPEC> = texts.iter().map(|t| COMDLG_FILTERSPEC { pszName: PCWSTR(t.0.as_ptr()), pszSpec: PCWSTR(t.1.as_ptr()) }).collect();
    let (path, format) = unsafe {
        let ask: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        ask.SetTitle(w!("Export Note"))?;
        ask.SetFileTypes(&types)?;
        ask.SetDefaultExtension(w!("md"))?;
        ask.SetFileName(&HSTRING::from(base_name(&title, id)))?;
        if ask.Show(Some(window)).is_err() { return Ok(()); }
        (chosen(&ask.GetResult()?)?, Format::ALL[(ask.GetFileTypeIndex()? as usize).clamp(1, Format::ALL.len()) - 1])
    };
    let styles = if format.is_styled() { styles() } else { vec![] };
    let text = written(gfx, library, id, format, &styles).ok_or("The note is gone.")?;
    if format == Format::Pdf { print_all(vec![(path, text)], true); } else { std::fs::write(path, text)?; }
    Ok(())
}
fn several(gfx: &Gfx, window: HWND, library: &NoteLibrary, ids: &[String]) -> Done {
    let (folder, format) = unsafe {
        let ask: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        ask.SetTitle(&HSTRING::from(format!("Export {} Notes", ids.len())))?;
        ask.SetOptions(ask.GetOptions()? | FOS_PICKFOLDERS)?;
        ask.SetOkButtonLabel(w!("Export"))?;
        let more: IFileDialogCustomize = ask.cast()?;
        more.StartVisualGroup(FORMAT + 1, w!("Format:"))?;
        more.AddComboBox(FORMAT)?;
        for (n, f) in Format::ALL.iter().enumerate() { more.AddControlItem(FORMAT, n as u32, &HSTRING::from(f.name()))?; }
        more.SetSelectedControlItem(FORMAT, 0)?;
        more.EndVisualGroup()?;
        if ask.Show(Some(window)).is_err() { return Ok(()); }
        (chosen(&ask.GetResult()?)?, Format::ALL[(more.GetSelectedControlItem(FORMAT)? as usize).min(Format::ALL.len() - 1)])
    };
    let all = write_all(gfx, library, ids, format, &folder)?;
    if format == Format::Pdf { print_all(all, false); }
    Ok(())
}
/// Saves an image as a file, exactly as it was added, or only the part that shows if it's cropped.
pub fn save_image(gfx: &Gfx, window: HWND, image: &Note) {
    let done = || -> Done {
        let (bytes, kind, _) = images::given(gfx, image, false).ok_or("Its file isn't here.")?;
        let path = unsafe {
            let ask: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
            let (name, spec) = (HSTRING::from(format!("{} image", kind.to_uppercase())), HSTRING::from(format!("*.{kind}")));
            ask.SetTitle(w!("Save Image"))?;
            ask.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(spec.as_ptr()) }])?;
            ask.SetDefaultExtension(&HSTRING::from(kind))?;
            ask.SetFileName(w!("Image"))?;
            if ask.Show(Some(window)).is_err() { return Ok(()); }
            chosen(&ask.GetResult()?)?
        };
        Ok(std::fs::write(path, bytes)?)
    }();
    if let Err(e) = done { unsafe { MessageBoxW(Some(window), &HSTRING::from(format!("That image couldn't be saved.\n\n{e}")), w!("Goby"), MB_OK | MB_ICONWARNING); } }
}
pub(crate) fn chosen(item: &IShellItem) -> Result<PathBuf> {
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = PathBuf::from(HSTRING::from_wide(name.as_wide()).to_os_string());
        CoTaskMemFree(Some(name.0 as *const _));
        Ok(path)
    }
}
/// Shows a file or a folder in File Explorer, chosen in the one that holds it.
pub fn reveal(path: &Path) -> Result<()> {
    unsafe {
        let item = ILCreateFromPathW(&HSTRING::from(path.as_os_str()));
        if item.is_null() { return Err(Error::from(ERROR_FILE_NOT_FOUND)); }
        let done = SHOpenFolderAndSelectItems(item, None, 0);
        ILFree(Some(item));
        done
    }
}
