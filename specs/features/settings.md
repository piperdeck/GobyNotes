# Settings

Settings change how Goby behaves everywhere. Changes apply to open notes straight away.

## The settings

| Setting | Default | Synced |
| --- | --- | --- |
| **Theme**: light, dark or matching the system | Match the system | No |
| **Font families** for sans, serif and mono notes, and for code | The system's | No |
| **New notes**: font, text size and color | Sans, 14, yellow | Yes |
| **New notes**: size (width and height, where notes are windows) | The app's | No |
| **Auto-hide title bars** (where notes have them) | On | No |
| **[Auto-pairing](auto-pairing.md)** of quotation marks and brackets, and which pairs | On, every pair | Yes |
| **Spell checking** | On | Yes |
| **Automatically create [checklist widgets](checklist-widget.md)** | On | Yes |
| **[Code](code.md) line numbers** | On | Yes |
| **[Sticky headings](headings.md)** | On | Yes |
| **[Reader layout](reader-layout.md)** (desktop), its maximum line length, and whether its table of contents shows | On, 680 points, shown | No |
| **[Indenting](indentation.md)**: whether Tab indents or types a tab character | Tab indents | No |
| **[Widget](widgets.md) aliases** | None | Yes |
| **[Numbered list](numbered-lists.md) looks** for the first three levels | Numbers, letters, roman numerals | Yes |
| **[Date stamp](date-stamps.md) format** | ISO 8601 | Yes |
| **[Export](export.md) stylesheet** location | `~/.goby/goby-pdf.css` | No |
| **[Sync](sync.md)**: the server, the account and this device's name | Not synced | No |
| **[Tag](tags.md) colors** and the **[highlighter](highlights.md)'s color** (set where they're used) | None, yellow | Yes |

A setting syncs unless it's about the device's screen, platform, files or keyboard.

## Data

The synced settings, their keys and how devices read and write them are in `format/Settings.md`. Per-device settings are stored however the platform stores preferences.

## Changes

- 2026-11-19 — Settings split into sections, and widgets can have aliases.
- 2026-11-20 — The size new notes start at. "Disable spell checking" became "Allow spell checking", on by default.
- 2026-11-28 — Appearance (light, dark, system), with fonts and new notes beside it; date stamp formats; numbered list looks; code line numbers; the export stylesheet; each pair can close itself or not.
- 2026-12-03 — Which settings sync, written down in `format/Settings.md`.
- 2026-12-04 — Indenting: Tab can type a tab character. Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-04 — Sticky headings can be turned off.
- 2026-12-04 — Reader layout and its maximum line length (desktop, not synced).
- 2026-12-04 — The light/dark/system setting is called Theme (it was Appearance, the same as its section).
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
- 2026-12-25 — Automatically create checklist widgets, in place of smart checklists. It has a key of its own (`autoChecklistWidgets`), so everyone starts with it on.
