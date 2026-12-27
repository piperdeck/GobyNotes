//! Who else is in a note (specs/features/live-editing.md): their cursors and selections, drawn over the text, and the sync
//! indicator at the note's bottom right, with their badges.
use crate::draw::*;
use crate::sync::{self, State};
use crate::view::View;
use crate::{links, pointer::Ends};
use goby_core::api::Profile;
use goby_core::session::{Peer, SyncStatus, TextRange};
use std::time::Instant;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::*;
use windows::core::*;

/// A device in the note that isn't this one. `ranges` follow what's changed here since its server `said` where they are.
#[derive(Clone)]
pub struct Other { device: String, label: String, color: Rgb, pub ranges: Vec<Ends>, said: Vec<TextRange>, moved: Instant }

/// How long a name shows after its cursor moved, and then takes to go, in seconds.
const NAMED: f32 = 2.0;
const GOES: f32 = 0.4;

fn shade(p: &Profile) -> Rgb { u32::from_str_radix(p.color.trim_start_matches('#'), 16).unwrap_or(0x8E8E93) & 0xFFFFFF }
fn name(p: &Peer) -> String { if p.is_mine { format!("You, on {}", p.device_name) } else { format!("{}, on {}", p.user.display_name, p.device_name) } }

/// Takes in where they are now.
pub fn take(others: &mut Vec<Other>, peers: &[Peer]) {
    let was = std::mem::take(others);
    *others = peers.iter().map(|p| {
        let old = was.iter().find(|o| o.device == p.device);
        let label = if p.is_mine { &p.device_name } else { &p.user.display_name }.clone();
        match old.filter(|o| o.said == p.ranges) {
            Some(o) => Other { label, color: shade(&p.user), ..o.clone() },
            None => Other { device: p.device.clone(), label, color: shade(&p.user), said: p.ranges.clone(), moved: Instant::now(),
                ranges: p.ranges.iter().map(|r| (r.location as usize, r.location.saturating_add(r.length) as usize)).collect() },
        }
    }).collect();
}
/// Whether a name's still showing, so the note's to be drawn again soon.
pub fn named(others: &[Other]) -> bool { others.iter().any(|o| o.moved.elapsed().as_secs_f32() < NAMED + GOES) }

/// Their selections and cursors, over the text.
pub fn draw(view: &View, gfx: &Gfx, to: &ID2D1RenderTarget) -> Result<()> {
    if view.others.is_empty() { return Ok(()); }
    let (pen, area, end) = (Pen::new(to, view.scale)?, view.showing(), view.ed.content.text.len());
    // (Not over the headings that stick.)
    let area = rect(area.left, area.top.max(view.under_stuck()), area.right, area.bottom);
    pen.points(true);
    unsafe { to.PushAxisAlignedClip(&rect(area.left - 2.0, area.top - 16.0, area.right + 2.0, area.bottom), D2D1_ANTIALIAS_MODE_ALIASED); }
    for o in &view.others {
        for (n, (from, at)) in o.ranges.iter().map(|r| (r.0.min(end), r.1.min(end))).enumerate() {
            for r in view.boxes(from, at) { pen.round(r, 0.0, (o.color, 0.28)); }
            // (Folded away, or scrolled out of sight.)
            if view.folds.iter().any(|f| at > f.0 && at < f.1) { continue; }
            let (Some((x, _)), Some(top), Some(bottom)) = (view.point(at), view.top(at), view.bottom(at)) else { continue };
            if bottom <= area.top || top >= area.bottom { continue; }
            pen.fill(rect(x - 1.0, top, x + 1.0, bottom), o.color);
            let much = ((NAMED + GOES - o.moved.elapsed().as_secs_f32()) / GOES).clamp(0.0, 1.0);
            if n > 0 || much == 0.0 { continue; }
            let text = gfx.line(&o.label, w!("Segoe UI"), 10.5, 600, 160.0)?;
            let (w, h, _) = measure(&text);
            let left = (x - 1.0).min(area.right - w - 8.0).max(area.left);
            let y = if top - h - 2.0 < area.top - 14.0 { bottom } else { top - h - 2.0 };
            pen.round(rect(left, y, left + w + 8.0, y + h + 2.0), 3.0, (o.color, much));
            if much > 0.5 { pen.text(&text, left + 4.0, y + 1.0, on(o.color)); }
        }
    }
    unsafe { to.PopAxisAlignedClip(); }
    pen.points(false);
    Ok(())
}
/// Black or white, whichever reads better on a color.
fn on(c: Rgb) -> Rgb { if (c >> 16 & 255) * 299 + (c >> 8 & 255) * 587 + (c & 255) * 114 > 160_000 { 0x1A1A1A } else { 0xFFFFFF } }

// MARK: The indicator

/// What the indicator says of a note: whether it's paused, who else is in it, and that in words.
#[derive(Clone, PartialEq, Debug)]
pub struct Shown { pub paused: bool, pub people: Vec<Peer>, pub words: String, mark: &'static str }

/// None: not signed in.
pub fn shown(s: &State, id: &str) -> Option<Shown> {
    s.account.as_ref()?;
    let paused = s.paused.contains(id);
    let people = if paused { vec![] } else { s.peers.get(id).cloned().unwrap_or_default() };
    let (mark, words) = match &s.status {
        _ if paused => ("\u{E769}", "Syncing paused for this note".to_string()),
        SyncStatus::Connecting => ("\u{E895}", "Syncing".into()),
        SyncStatus::Connected => ("\u{E73E}", "Connected".into()),
        SyncStatus::Offline => ("\u{E711}", "Disconnected".into()),
        SyncStatus::Failed { message } => ("\u{E711}", format!("Disconnected: {message}")),
    };
    Some(Shown { paused, words: if people.is_empty() { words } else { people.iter().map(name).collect::<Vec<_>>().join("; ") }, people, mark })
}
/// Whose badges show: one for each person, and for each other device of this person's own.
fn badges(s: &Shown) -> Vec<&Peer> {
    let mut out: Vec<&Peer> = vec![];
    for p in &s.people { if p.is_mine || !out.iter().any(|o| !o.is_mine && o.user.username == p.user.username) { out.push(p); } }
    out.truncate(6);
    out
}
/// Where it is in a window of this size, in points.
pub fn place(s: &Shown, (width, height): (f32, f32)) -> D2D_RECT_F {
    let n = badges(s).len() as f32;
    rect(width - 6.0 - if n > 0.0 { n * 19.0 + 14.0 } else { 26.0 }, height - 28.0, width - 6.0, height - 4.0)
}
pub fn draw_indicator(gfx: &Gfx, pen: &Pen, s: &Shown, size: (f32, f32), l: Look, hover: bool) -> Result<()> {
    let r = place(s, size);
    let mid = (r.top + r.bottom) / 2.0;
    if hover {
        let text = gfx.line(&s.words, w!("Segoe UI"), 11.5, 400, (r.left - 24.0).max(40.0))?;
        let (w, h, _) = measure(&text);
        let w = w.min(r.left - 24.0);
        pen.round(rect(r.left - w - 16.0, r.top, r.right, r.bottom), 5.0, (mix(l.paper, l.ink(), 22), 1.0));
        pen.text(&text, r.left - w - 8.0, mid - h / 2.0, l.ink());
    }
    if s.people.is_empty() {
        let ink = if hover { l.ink() } else { mix(l.paper, l.ink(), 95) };
        let icon = |shape: &str, size: f32, x: f32, y: f32, c: Rgb| -> Result<()> { let t = gfx.line(shape, w!("Segoe Fluent Icons"), size, 400, 40.0)?; let (w, h, _) = measure(&t); pen.text(&t, x - w / 2.0, y - h / 2.0, c); Ok(()) };
        icon("\u{E753}", 16.0, r.left + 11.0, mid, ink)?;
        // (Its mark is on a little of the paper, so the cloud doesn't show through.)
        pen.dot(r.left + 18.0, mid + 4.5, 5.0, if hover { mix(l.paper, l.ink(), 22) } else { l.paper }, true);
        return icon(s.mark, 8.0, r.left + 18.0, mid + 4.5, ink);
    }
    let all = badges(s);
    for (n, p) in all.iter().enumerate() { badge(gfx, pen, &p.user, (r.left + 9.0 + 19.0 * n as f32, mid), 8.0)?; }
    pen.dot(r.right - 5.0, mid, 3.0, 0x30A46C, true);
    Ok(())
}
/// Someone's photo, or their initials on their color.
fn badge(gfx: &Gfx, pen: &Pen, p: &Profile, (x, y): (f32, f32), radius: f32) -> Result<()> {
    if let Some(photo) = sync::photo(p) && links::round_picture(gfx, pen, (p.photo.as_deref().unwrap_or(""), &photo), (x, y), radius) { return Ok(()); }
    let c = shade(p);
    pen.dot(x, y, radius, c, true);
    let all: Vec<char> = p.display_name.split_whitespace().filter_map(|w| w.chars().next()).collect();
    let initials: String = all.first().into_iter().chain(all.get(1..).and_then(|r| r.last())).flat_map(|c| c.to_uppercase()).collect();
    let t = gfx.line(&initials, w!("Segoe UI"), radius * 0.95, 600, radius * 4.0)?;
    let (w, h, _) = measure(&t);
    pen.text(&t, x - w / 2.0, y - h / 2.0, on(c));
    Ok(())
}
