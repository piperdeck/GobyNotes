# Widgets

Small live objects on lines of their own that work on the text around them: [sum](sum.md), [count](count.md), [math](math.md), [paste](paste-widget.md), [table of contents](table-of-contents.md), and the plain ones here, `:end` and `:hr`. [Numbered lists](numbered-lists.md) and [tables](tables.md) are made the same way.

## Adding one

- `:` at the start of an empty line opens a list of widgets (and tables, numbered lists and date stamps), narrowing as you type; pick one. Or type a widget's whole name and a space, like `:sum `.
- **Aliases:** other names for each widget and for tables, set in [settings](settings.md) (`total, add` for `:sum`), offered in the list beside the real names. A pasted line that spells one makes the widget. An alias can't be a widget's own name, and only the first widget to claim a name gets it.
- While there are several cursors, the list stays out of the way.

### The widget character

The character that starts a widget is `;` (`;sum`, and `;` on an empty line for the list), and a [setting](settings.md) lets the person choose another. Built on the Mac and in the core; not yet on Android, which still uses `:`. Where this spec writes `:sum`, read it with the character chosen.
- **Everything in the list uses it:** `;now`, `;today` and `;table` as well as the widgets. Math's `:=` stays as it is.
- **Markdown:** exports write widgets with the current character; pasted Markdown reads lines with `:` (older exports) or the current character.
- **The setting** takes any single punctuation or symbol character except those other triggers use (`#`, `-`, `*`, `>`, `[`, a backtick, and the auto-pairing brackets and quotes); no letters, digits or spaces.
- **Per device:** the setting doesn't sync.

## Seeing

- A widget sees the text **below** it, **above** it, or **both** (the default for sum, count and math), each way as far as the end of the note or the nearest `:end`. The direction is chosen in the widget's options.
- `:end` blocks the view of every widget that can see it. `:hr` and other widgets are seen past.
- Answers, highlights and list numbers are only shown, never written into the text.

## The plain ones

- **`:end`** blocks the view, as above.
- **`:hr`** is a horizontal rule across the note, with room above and below. `---` (or `***`, `___`) on its own line and Return makes one too.

## Around them

- A widget is a single object: Backspace on the line below selects it, and Delete removes it.
- Copied to another app, a widget is its name (`:sum`, `:sum ↑` when it looks one way only) and a rule is `---`. Pasting a line like that makes the widget again (a Markdown rule of three or more `-`, `*` or `_` makes a rule), except in a code block.
- **Unknown widgets** (from a newer version or another app) are kept exactly as they are and shown as a plain chip reading "Unknown Widget: <kind>"; other widgets see past them, and they can be deleted.

## Data

`widgets` in the note file: `{location, kind, direction, …options}`. See `format/NoteFormat.md`, "Widget".

## Changes

- Before 2026-11-19 — Widgets (`:sum`, `:wc`, `:math`, `:end`), from the start.
- 2026-11-19 — Aliases.
- 2026-11-20 — `:hr`.
- 2026-12-03 — Up & Down, the default for sum, count and math; options opened from anywhere on the chip, with a direction menu. Unknown widgets kept and shown.
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-16 — Planned: `;` as the widget character, with a setting to change it.
- 2026-12-16 — `;` starts a widget, with a setting for another character, on the Mac and Windows (Windows has no Settings window yet).
