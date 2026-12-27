# Pinning

A pinned note stays within reach while the person works in other apps.

- On a desktop, a pinned note floats above other apps' windows, all the time, so leaving Goby changes nothing about it. While the person works in Goby itself, every window they use (and every window Goby opens) stacks with pinned notes as it would in any app, until they leave Goby; windows they haven't used since coming back stay behind pinned notes.
- On a phone, a pinned note has its own floating bubble that opens straight into it.
- Pinning or unpinning doesn't change the note's text or its last-changed date.
- **Pins belong to each platform.** A note pinned on the Mac isn't pinned on Android, and the other way round. Whether two Macs share pins is still open.
- A pinned note shows that it's pinned even while its controls are hidden.

## Data

`pinned` in the note file is the Mac's (`floating` is its old name). Platforms that pin differently keep their pins on the device and never change `pinned`, but always keep it. With [sync](sync.md), `pinned` stays on each device: it isn't in any synced document.

## Changes

- Before 2026-11-19 — Pinned (floating) notes on the Mac, from the start.
- 2026-11-20 — "Discreet floating" removed: pinned notes no longer fade while Stickler is in the background. [Collapsing a note](collapsed-notes.md) does that job.
- 2026-12-02 — Pins are per platform; on Android a pin is a bubble. See [old/android-app.md](../old/android-app.md).
- 2026-12-04 — Spec written, from the Mac app, in the specs reorganisation.
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
- 2026-12-21 — While Goby is in use, pinned notes no longer float: every window stacks normally, so windows such as the update and share windows no longer open behind notes.
- 2026-12-22 — Pinned notes always float on a desktop, and windows used since coming back to Goby stack with them until it's left, rather than nothing floating while Goby is in use (which made pinned notes flicker on leaving it). Mac only so far.
- 2026-12-24 — On Windows too, in the new app, stacking as on the Mac.
