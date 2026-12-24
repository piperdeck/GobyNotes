# Goby for iOS

**Not started.** This is a placeholder, so the plan has a home; give it a real spec (structure, design, and a section per feature) before starting.

## Plan

- SwiftUI around a UIKit `UITextView` editor (TextKit 2), in `apps/ios/`.
- Built on the Rust core (`core/`, its design rules in `core/README.md`), through UniFFI as the Mac is: the model, widgets, the editing rules and undo, the library and sync are all the core's already, so iOS is a front end, the edit API's next user after the Mac, Android and Windows. Was step 8 of the [rust-core](../old/rust-core.md) initiative, which finished without it on 2026-12-23.
- Follows iOS conventions for look and interaction, as Android follows Android's ([apps/android.md](android.md) is the model for how a phone app adapts the features: notes in a grid, opened full screen; pins don't apply as floating windows).
- Syncs through Goby Server like the other apps.

## Features

None built.

## Changes

- 2026-12-02 — Planned in [old/monorepo.md](../old/monorepo.md).
- 2026-12-04 — Placeholder spec written in the specs reorganisation.
- 2026-12-11 — Plan changed: built on the Rust core instead of the Mac's Swift packages ([old/rust-core.md](../old/rust-core.md)).
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
- 2026-12-23 — The rust-core initiative finished without iOS; iOS is now a front end on the finished core.
