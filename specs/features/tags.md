# Tags

`#words` that label a note, to find and filter it by.

## What's a tag

- A name of letters, digits, `_` or `-`, with at least one letter: `#garden`, `#to-buy`, `#later-` (a dash can go anywhere, the end included).
- A tag is an object in the note, never text: `#garden` typed and left as it is stays text, and so does pasted `#garden` text.
- Tags ignore case.

## In a note

- **Making one.** The only way to make a tag in a note is to type `#` where whatever's right after the caret is whitespace or the end of the line. The `#` must come at the start of a line's text, after whitespace, after one of `( [ { " ' “ ‘ «`, or straight after another tag (`#home#urgent`), and not in code. Typing it brings up the list of tags, which narrows as the tag's name is typed after it. A dash is part of the name.
- **The list.** Its first row is `Create "<what's typed>"`, which makes a new tag of that name. It's left out until something's typed, when what's typed has no letter, and when it's a tag that's already there (ignoring case). The rows after it are the tags used in any note that start with what's typed, this note's first, then the most used. The first of those has the focus when the list appears. Up from it focuses `Create`, which also has the focus whenever no tag matches. The focused row stays focused as more is typed, while it's still there. Return or Tab chooses it.
- **Putting it away.** Escape, or a click anywhere outside the list, puts it away. Typing more of the tag's name brings it back. Moving the caret doesn't. A space, punctuation or anything else that can't be part of a name also puts it away. Put away without choosing, the `#` and what was typed after it stay text.
- **Headings, not tags.** A `#` typed with a word right after the caret is text, so `#`s typed at the start of a line's existing text make it a heading when a space follows ([headings](headings.md)).
- A tag is a single object, like a [link chip](links.md): it can't be edited or formatted, only deleted whole and typed again. Undo straight after choosing one turns it back into the text typed.
- It's drawn as a chip: bold, in a deep shade of the note's color, on a rounded fill in the accent color or the tag's own color, with its `#` fainter.
- **Tag colors:** red, orange, yellow, green, teal, blue, purple, pink or gray, chosen from the tag in a note or in [All Notes](all-notes.md). They're a synced [setting](settings.md).
- Copied to other apps and exported, a tag is the text `#garden`. Copied and pasted within Goby, it stays a tag. Pasted from elsewhere, `#garden` is text.

## Across notes

In [All Notes](all-notes.md): the tag list, filtering by tag, `#` search, renaming or deleting a tag in every note it's in, and adding a tag to a note.

## Data

A U+FFFC in `text` with an entry in `tags`, `{location, name}` (`format/NoteFormat.md`, "Objects in the text"). A note saved before tags were objects had its tags as `#tag` text; it's read with that text made tags, once (`format/NoteFormat.md`, "Reading files without `tags`"). Colors are in the `tagColors` setting (`format/Settings.md`).

## Changes

- 2026-11-20 — Tags: single objects, suggestions as you type, filtering and `#` search.
- 2026-11-28 — Tags back to back; tag colors; renaming and deleting tags across notes.
- 2026-12-03 — Dashes anywhere in a tag, and typing one no longer finishes it.
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-12 — Tags are objects in the note, not text, and only choosing from the list makes one: it opens only when a `#` is typed with whitespace or the end of the line after the caret, its first row makes a new tag, and a `#word` left unchosen, or pasted from elsewhere, stays text ([long/2026-12-12-tags-as-objects.md](../long/2026-12-12-tags-as-objects.md)).
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
- 2026-12-25 — Renaming or deleting a tag everywhere reaches the items in [checklist widgets](checklist-widget.md). An item that was only the tag stays, empty.
