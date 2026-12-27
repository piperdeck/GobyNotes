# Collapsed notes

A note can shrink to a slim strip, the height of its title bar, showing just its title, to keep it on screen without taking room. This is for platforms with note windows; a platform without them doesn't have it.

- The strip keeps its top edge where the note's top edge was.
- **Peeking:** resting the pointer on the strip opens the note to its full size, and it shuts again a moment after the pointer leaves. Once the person clicks or types in it, it stays open until they move to another window. Switching to it from the keyboard opens it too.
- **Opening:** the bottom edge goes down; near the bottom of the screen, once that edge reaches it, the top edge goes up the rest of the way. Shutting is the same in reverse, back to where the strip was put.
- Dragging an open collapsed note shuts it to its strip as soon as it moves, and it stays shut while it's dragged.
- Pinned notes can be collapsed like any other.
- A note remembers whether it's collapsed, and how tall it is open.
- A collapsed note shows that it's collapsed even while its controls are hidden.

## Data

`collapsedToBar` in the note file, and the open size in `frame`. Both stay on each device with [sync](sync.md): they're in no synced document.

## Changes

- 2026-11-20 — Collapsing a note to a strip, with peeking.
- 2026-11-28 — A collapsed note opens and shuts one edge at a time, and shuts as soon as it's dragged.
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-24 — On Windows too, in the new app.
