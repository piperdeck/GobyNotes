# Goby for iOS

**Not started.** This is a placeholder, so the plan has a home; give it a real spec (structure, design, and a section per feature) before starting.

## Plan

- SwiftUI around a UIKit `UITextView` editor (TextKit 2), in `apps/ios/`.
- Built on the Rust core ([initiatives/rust-core.md](../initiatives/rust-core.md)), not the Mac's `GobyCore` and `GobySync`, which the core replaces. Starts once the core covers the model and widgets.
- Follows iOS conventions for look and interaction, as Android follows Android's ([apps/android.md](android.md) is the model for how a phone app adapts the features: notes in a grid, opened full screen; pins don't apply as floating windows).
- Syncs through Goby Server like the other apps.

## Features

None built.

## Changes

- 2026-12-02 — Planned in [old/monorepo.md](../old/monorepo.md).
- 2026-12-04 — Placeholder spec written in the specs reorganisation.
- 2026-12-11 — Plan changed: built on the Rust core instead of the Mac's Swift packages ([initiatives/rust-core.md](../initiatives/rust-core.md)).
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
