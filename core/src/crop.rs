//! The arithmetic of cropping images (specs/features/image-cropping.md). A crop is a rectangle in the unit square,
//! measured from the image's top left; everything else is in points, `y` going down.
use crate::note::Note;
use serde_json::Value as Json;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect { pub x: f64, pub y: f64, pub width: f64, pub height: f64 }

/// The least a crop can be dragged to, in points.
const LEAST: f64 = 12.0;
pub const WHOLE: Rect = Rect { x: 0.0, y: 0.0, width: 1.0, height: 1.0 };

impl Rect {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Rect { Rect { x, y, width, height } }
    pub fn right(&self) -> f64 { self.x + self.width }
    pub fn bottom(&self) -> f64 { self.y + self.height }
}

/// Which edge or corner is dragged: -1 is the left or the top, 1 the right or the bottom, 0 neither.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Edge { pub x: i8, pub y: i8 }

/// An image's crop, kept inside the unit square. None: the whole image shows (all but a hair of it), or the crop is empty.
pub fn of(image: &Note) -> Option<Rect> {
    let c = image.get("crop")?;
    let get = |key: &str| c.get(key).and_then(Json::as_f64).filter(|v| v.is_finite());
    normalized(Rect::new(get("x")?, get("y")?, get("width")?, get("height")?))
}
pub fn normalized(c: Rect) -> Option<Rect> {
    let (l, t, r, b) = (c.x.clamp(0.0, 1.0), c.y.clamp(0.0, 1.0), c.right().clamp(0.0, 1.0), c.bottom().clamp(0.0, 1.0));
    if r - l <= 0.0 || b - t <= 0.0 || (r - l > 0.999 && b - t > 0.999) { return None; }
    // (One that's in the square already stays exactly as it was written.)
    if (l, t) == (c.x, c.y) && c.right() <= 1.0 && c.bottom() <= 1.0 { return Some(c); }
    Some(Rect::new(l, t, r - l, b - t))
}
/// Gives an image a crop, or takes it off. Keys of the crop's that aren't known stay.
pub fn set(image: &mut Note, crop: Option<Rect>) {
    let Some(c) = crop.and_then(normalized) else { image.remove("crop"); return };
    let mut held = image.get("crop").and_then(Json::as_object).cloned().unwrap_or_default();
    for (key, v) in [("x", c.x), ("y", c.y), ("width", c.width), ("height", c.height)] { held.insert(key.into(), v.into()); }
    image.insert("crop".into(), held.into());
}

/// Where the whole image is, when `shown` is the part of it that `crop` keeps.
pub fn full(shown: Rect, crop: Rect) -> Rect {
    let (width, height) = (shown.width / crop.width, shown.height / crop.height);
    Rect::new(shown.x - crop.x * width, shown.y - crop.y * height, width, height)
}
/// Where `crop` of an image that's in `full` is.
pub fn within(crop: Rect, full: Rect) -> Rect { Rect::new(full.x + crop.x * full.width, full.y + crop.y * full.height, crop.width * full.width, crop.height * full.height) }

/// `crop` once its `edge` is dragged by `by`, as a window is resized: `keep_shape`, or `from_center`, the other side going
/// the other way. It stays inside the image.
pub fn dragged(crop: Rect, edge: Edge, by: (f64, f64), full: Rect, keep_shape: bool, from_center: bool) -> Rect {
    if full.width <= 0.0 || full.height <= 0.0 { return crop; }
    let r = within(crop, full);
    let twice = if from_center { 2.0 } else { 1.0 };
    let mut w = r.width + edge.x as f64 * by.0 * twice;
    let mut h = r.height + edge.y as f64 * by.1 * twice;
    let least = (LEAST.min(r.width), LEAST.min(r.height));
    // What stays where it is along an axis (the center, or the side that isn't dragged), as how far along `r` it is.
    let still = |side: i8, sizes: bool| if from_center || (side == 0 && sizes) { 0.5 } else if side < 0 { 1.0 } else { 0.0 };
    let (sx, sy) = (still(edge.x, keep_shape), still(edge.y, keep_shape));
    // How big it can get around that.
    let most = |at: f64, still: f64, low: f64, high: f64| if still == 0.0 { high - at } else if still == 1.0 { at - low } else { 2.0 * (at - low).min(high - at) };
    let (ax, ay) = (r.x + sx * r.width, r.y + sy * r.height);
    let (mw, mh) = (most(ax, sx, full.x, full.right()), most(ay, sy, full.y, full.bottom()));
    if keep_shape {
        let shape = r.width / r.height;
        if edge.x != 0 && (edge.y == 0 || w / r.width > h / r.height) { h = w / shape } else { w = h * shape }
        let grow = f64::max(least.0 / w.max(1e-4), least.1 / h.max(1e-4)).max(1.0);
        (w, h) = (w.max(1e-4) * grow, h.max(1e-4) * grow);
        let shrink = (mw / w).min(mh / h).min(1.0);
        (w, h) = (w * shrink, h * shrink);
    } else {
        w = if edge.x == 0 { r.width } else { w.max(least.0).min(mw) };
        h = if edge.y == 0 { r.height } else { h.max(least.1).min(mh) };
    }
    Rect::new((ax - sx * w - full.x) / full.width, (ay - sy * h - full.y) / full.height, w / full.width, h / full.height)
}
/// `crop` moved over the image, staying inside it.
pub fn moved(crop: Rect, by: (f64, f64), full: Rect) -> Rect {
    if full.width <= 0.0 || full.height <= 0.0 { return crop; }
    Rect { x: (crop.x + by.0 / full.width).min(1.0 - crop.width).max(0.0), y: (crop.y + by.1 / full.height).min(1.0 - crop.height).max(0.0), ..crop }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const FULL: Rect = Rect { x: 10.0, y: 20.0, width: 200.0, height: 100.0 };
    const HALF: Rect = Rect { x: 0.25, y: 0.25, width: 0.5, height: 0.5 };
    fn near(a: Rect, b: [f64; 4]) { for (a, b) in [a.x, a.y, a.width, a.height].into_iter().zip(b) { assert!((a - b).abs() < 1e-9, "{a} isn't {b}"); } }

    #[test]
    fn edges_are_dragged() {
        near(dragged(HALF, Edge { x: 1, y: 0 }, (20.0, 30.0), FULL, false, false), [0.25, 0.25, 0.6, 0.5]);
        near(dragged(HALF, Edge { x: -1, y: -1 }, (-20.0, 10.0), FULL, false, false), [0.15, 0.35, 0.6, 0.4]);
        // Not past the image, nor to nothing.
        near(dragged(HALF, Edge { x: 1, y: 1 }, (900.0, 900.0), FULL, false, false), [0.25, 0.25, 0.75, 0.75]);
        near(dragged(HALF, Edge { x: 1, y: 0 }, (-900.0, 0.0), FULL, false, false), [0.25, 0.25, 0.06, 0.5]);
        // Around its center, and in its shape.
        near(dragged(HALF, Edge { x: 1, y: 0 }, (20.0, 0.0), FULL, false, true), [0.15, 0.25, 0.7, 0.5]);
        near(dragged(HALF, Edge { x: 1, y: 1 }, (20.0, 0.0), FULL, true, false), [0.25, 0.25, 0.6, 0.6]);
        near(dragged(HALF, Edge { x: 1, y: 0 }, (20.0, 0.0), FULL, true, false), [0.25, 0.2, 0.6, 0.6]);
        near(dragged(HALF, Edge { x: -1, y: -1 }, (-900.0, 0.0), FULL, true, true), [0.0, 0.0, 1.0, 1.0]);
    }
    #[test]
    fn moving_and_placing() {
        near(moved(HALF, (20.0, -900.0), FULL), [0.35, 0.0, 0.5, 0.5]);
        let shown = within(HALF, FULL);
        near(shown, [60.0, 45.0, 100.0, 50.0]);
        near(full(shown, HALF), [10.0, 20.0, 200.0, 100.0]);
    }
    #[test]
    fn a_crop_is_read_and_written() {
        let mut i = json!({"file": "a.png", "crop": {"x": 0.1, "y": -0.5, "width": 0.3, "height": 1.0, "by": "someone"}}).as_object().unwrap().clone();
        near(of(&i).unwrap(), [0.1, 0.0, 0.3, 0.5]);
        set(&mut i, Some(HALF));
        assert_eq!(i["crop"], json!({"x": 0.25, "y": 0.25, "width": 0.5, "height": 0.5, "by": "someone"}));
        set(&mut i, Some(WHOLE));
        assert!(!i.contains_key("crop"));
        for bad in [json!({"x": 0.1}), json!({"x": 2.0, "y": 0.0, "width": 1.0, "height": 1.0}), json!("all")] { i.insert("crop".into(), bad); assert_eq!(of(&i), None); }
    }
}
