# Tags as objects, made only from the list

Branch `cross-platform/tags/changes`, off `cross-platform/formatting/markdown-phase-out`, 2026-12-12.

## Why

Typing `#` in front of a word (to make a line a heading, say) turned the `#word` into a tag. Piper asked for tags to be made only from the list of tags, with the list opening only when a `#` is typed where whitespace or the end of the line is right after the caret. A `#word` left without choosing from the list stays text.

Tags were `#name` text in a note's `text`, and every app read any `#word` there as a tag, so a `#word` left as text would have turned back into a tag the next time the note was loaded, synced or opened elsewhere. Piper chose to make tags objects in the note, like link chips.

## What changed

**Behaviour** ([features/tags.md](../features/tags.md)):

- The list opens only when a `#` is typed with whitespace or the end of the line after the caret. Its first row is `Create "<what's typed>"`. Under it are the tags that match, and the first of those has the focus. Up focuses `Create`, which also has the focus when nothing matches.
- Return or Tab chooses the focused row.
- Escape or a click outside the list puts it away; typing more of the name brings it back. A space or punctuation puts it away and leaves what was typed as text.
- Nothing else makes a tag: not finishing a word, not moving the caret, not pasting `#tag` text. Tags copied within Stickler stay tags.

**Format** (`format/NoteFormat.md`, `SyncFormat.md`, `CHANGELOG.md`):

- A tag is `{location, name}` in a new `tags` list, on a U+FFFC.
- `tags` is written in every file, even when it's empty. A file without it (version 1, or version 2 from before this change) has its `#tag` text read as tags, once.
- No version bump, since formatVersion 2 hasn't been released.
- In sync, `tags` is a placed list like links. Every save writes the shared prop `tagsAreObjects: true`, which tells a document saved this way apart from one saved when tags were text. Mapping version 2 won't need it.

**Mac**:

- `NoteTag` and `Note.tagObjects` hold tags, and `Note.makeTagsFromText` reads old files.
- Tag chips load from and save to objects directly. So the saved-and-shown offset conversions are gone: `storedForm`, `shownLocation`, `expandedLocation`, and the presence offsets that went through them.
- Automatic tag-making is gone: `makeTypedTags`, `scheduleTagMaking`, `tagMakingPaused`, `isTypingHeadingMarks`, and `makeTags` on load and paste.
- HTML export draws a tag chip as an object.
- Checks: `TagTests` rewritten for the new behaviour, including `hashBeforeAWordIsTextOrHeadingMarks`, `makingANewTagFromTheList`, `tagsLoadAndSaveAsObjects` and `pastedHashWordsStayText`. A `Note(taggedVersion1:)` helper builds notes the way an old file is read.

**Android**:

- `FormatV2` turns a file's tag objects into `#name` text in memory and back when saving. `NoteSync` reads `tags` and the prop from the Mac's documents.
- Its editor still makes tags from text, so a `#word` the Mac keeps as text becomes a tag once Android saves the note. That waits for the Rust core.

**Server**: `mapping.ts` reads `tags` and the prop, so the admin panel and export see tags as objects.

## Not done

- A tag object's unknown keys are kept on the Mac (`TagAttachment.extras`), but no fixture tests them, and Android drops them.
- The checks don't click outside the list. That's tested by hand.
