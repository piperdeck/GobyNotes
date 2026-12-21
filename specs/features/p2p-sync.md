# P2P sync

A person's devices sync with each other directly, without a server, for free. They need a network that reaches between them: the same local network, or a VPN they run themselves, such as Tailscale. Goby doesn't provide one.

**State:** aspirational (2026-12-12): set aside until there's a team to build it. This spec is a sketch, not a decision. Nothing is built. The protocol (pairing, the connection, images) goes into `format/` when it's built.

## What it does

- **A peer list in settings** on each device: the other devices it syncs with, each with its name, address and when it last synced. Every app can be a peer, phones included, and so can [Goby Monitor](markdown-folders.md).
- **Pairing:** one device shows a code or QR code and the other enters or scans it. Pairing exchanges the devices' public keys and adds each to the other's list. Devices only connect to the peers in their own list.
- **Only paired devices can connect.** Every connection is encrypted and checked against the peer list's keys, so nobody else on the network or VPN can read or change notes. Removing a device from the list stops it connecting.
- Notes merge as with [Goby Server](sync.md): they're Automerge documents, so edits on two devices merge without losing either, however long they were apart. Synced settings follow too ([settings](settings.md)). Images go across as files, since they aren't Automerge documents.
- **Changes pass along:** what a device gets from one peer, it passes on to its other peers. If the laptop is paired with the phone and the desktop, the phone's changes reach the desktop through the laptop, without the phone and desktop being paired or knowing about each other.
- A device syncs whenever a peer is reachable: on launch, on waking, when a peer appears, and as changes are made.

## What it doesn't do

- Sharing with other people, and [live editing](live-editing.md): they need [Goby Server](sync.md).
- **Catching up when no other peer is online.** Phones sync only while Goby is open on them, so a change made on a phone reaches the others only while one of them is reachable. A desktop running Goby, or Monitor, is the peer that's usually there. Someone who needs a phone's changes to always arrive needs Goby Server.
- Finding devices across the internet: addresses are the person's to arrange.

## Questions to settle

- Whether a device can use P2P and Goby Server at once, or one at a time.
- Finding peers on the local network (Bonjour, as the server's discovery does) in addition to addresses typed in.

## Changes

- 2026-12-12 — Planned: syncing directly between paired devices over a LAN or VPN.
- 2026-12-12 — Pairing is two devices at a time, with no shared peer lists; changes pass from peer to peer instead.
- 2026-12-12 — Set aside as aspirational, until there's a team.
- 2026-12-21 — Stickler is now Goby. See [long/2026-12-21-rename-to-goby.md](../long/2026-12-21-rename-to-goby.md).
