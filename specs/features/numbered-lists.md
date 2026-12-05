# Numbered lists

Items that number themselves, in many styles.

## Starting and continuing

- Typing a list's first label and a space at the start of a line (`1. `, `a) `, `(i) `, `A. `, `I– `…) starts a numbered list that looks like it, of its own even right under another one. The typed label is thrown away ([formatting](formatting.md), "Markdown characters"). So does `:numlist` and a space, picking it from the `:` list, or the [text style](editing.md) for the selected lines.
- Each item counts on from the item directly above it at the same indentation (lines nested deeper in between don't interrupt it); anything else in between, or nothing above, starts the count again at 1.
- **Return** makes the next item. **Indenting** nests the item and starts a new count; **outdenting** (or Return on an empty item) moves it back out, where it carries on the count of the list it joins, or at the top level stops being numbered.

## Sequence and style

Choosing an item's number opens its options:

- **Sequence:** continue the numbered list above at the same indentation (even one further up the note), or start over at 1. It can only continue when there's a list to continue.
- **Style:** numbers, upper- or lowercase roman numerals, or upper- or lowercase letters (`z` is followed by `aa`, `ab`…); with a dot, `)`, both parentheses, a dash, nothing, or in a circle or a square; with or without a rounded background, in grey or a color. Each choice is shown just as it will look.
- A change of style applies to the whole run of items counting on from one another, and follows the list as it's continued or started over.
- A list's default look comes from [settings](settings.md), for each of the first three levels of indentation; deeper levels take turns with them. A list whose look was changed keeps its own.
- A list with wider labels than usual (`VIII)`) moves its text along to keep it lined up.

## Around it

- Numbered lists never see past an `:end` ([widgets](widgets.md)).
- Copied to other apps and [exported](export.md), items are `1. ` lines, numbered, whatever they look like; pasting lines like `1.` or `1)` makes numbered items again.

## Data

The line's `styles` entry: `{line, style: "numbered", start?, format?}` (the options a `numlist` widget held before formatVersion 2), beside the text, which holds no number or object. See `format/NoteFormat.md`, "Lines".

## Changes

- 2026-11-28 — Numbered lists, with sequence and style options and per-level defaults in settings.
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-05 — A numbered item is a line style, with no object character kept in the text.
- 2026-12-05 — Stored as a line style with its options (formatVersion 2), no longer a widget in the text.
