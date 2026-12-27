# Windows: settings, chips, links, find, HTML and images

What was added to the Windows app on 2026-12-25 and 26 (`windows/various/changes-2`), and the choices Claude made that Piper hasn't confirmed. The rest of what the app lacks is listed, in two halves, in `docs/windows-parity.md` on `windows/various/changes-3`.

## Settings

- A window with General, Appearance, Widgets, Lists and Dates, and Export (`settings.rs`). A setting whose feature isn't built is left out until it is.
- Kept in the registry as two JSON strings: the synced ones, by `format/Settings.md`'s keys, and this device's own (`prefs.rs`). A value this version doesn't know means the default, and is kept.
- Settings and the small forms (a widget's options, a date, a link) are lists of rows, laid out, drawn and read out by `form.rs` and `form_access.rs`.
- *Chosen:* smart quotes start off. A tag's color is in the tag's own menu, with dots of the colors.

## Chips and links

- Clicking a date stamp or a widget opens its form; clicking a tag, its colors; clicking a link opens what it goes to, and editing it is in the right-click menu.
- The link form suggests up to eight notes and headings as an address is typed. Pages' titles and icons are looked up once a session.
- `links_changed` is used: links show the names of what they go to as they change.

## Find, windows, highlights

- Ctrl+F opens a box at the top of the note, with a count. *It doesn't look inside tables or checklists.*
- Ctrl+Tab goes through Goby's windows in order of use. The highlighter's color is chosen by right-clicking its button.

## HTML and export

- Writing and reading HTML is the core's (`editor/html.rs`, `editor/html_in.rs`), so other apps can use it. Copies carry HTML; pasting reads it when there's no Goby note there. A web address alone pastes as a link.
- Ctrl+E exports as Markdown, plain text or HTML: one note through a save dialog, several into a folder. The stylesheet is `%USERPROFILE%\.goby\goby-pdf.css`, made if there isn't one. PDF is still to come.

## Images

- `images.rs` has their files, sizes, decoding and drawing; `image_view.rs` clicking, sizing and cropping; `image_clip.rs` the clipboard.
- **Files:** named by their SHA-256, as on the Mac. A format notes don't have (a BMP, a picture on the clipboard) becomes a PNG. Files no note uses are deleted as Goby starts, unless a note couldn't be read, and only those with Goby's kind of name.
- **Decoding:** on a thread of its own, at about the size shown, in steps of 256 pixels, with 128 MB kept. Until one's ready, another size of it shows, or only its place.
- **Room:** RichEdit gives an image its whole line, and Goby draws it in it, at whichever side. RichEdit draws nothing there, so its own resizing handles never show.
- **Cropping:** the arithmetic is the core's (`crop.rs`), written to match the Mac's, which could move onto it. Ctrl and dragging an edge crops in one go, and Ctrl and a double-click removes the crop. Enter or a click elsewhere keeps, Escape or Ctrl+Z cancels.
- **Tables:** an image changes by pasting a one-cell table over it, so undo and the rest work as for any cell.
- **Limits:** animated PNGs and WebPs show their first picture; PDFs show their file's name; dropping images comes with dragging.
