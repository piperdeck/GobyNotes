//! The bar along the top of a note's window: its buttons, where each is, and how they look. It shows while the pointer or
//! the keyboard is in it; the text stays where it is either way.
use crate::draw::*;
use crate::window::BAR;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::core::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button { Bold, Italic, Strike, Code, Highlight, Style, Font, Color, Archive, More, Close }
use Button::*;

impl Button {
    pub const ALL: [Button; 11] = [Bold, Italic, Strike, Code, Highlight, Style, Font, Color, Archive, More, Close];
    /// From here on they're at the right.
    const RIGHT: usize = 8;
    pub fn name(self) -> &'static str {
        match self {
            Bold => "Bold", Italic => "Italic", Strike => "Strikethrough", Code => "Code", Highlight => "Highlight", Style => "Text Style", Font => "Font", Color => "Color",
            Archive => "Archive", More => "More", Close => "Close",
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Bold => "\u{E8DD}", Italic => "\u{E8DB}", Strike => "\u{EDE0}", Code => "\u{E943}", Highlight => "\u{E7E6}", Style => "\u{E70D}", Font => "\u{E8D2}", Color => "\u{E790}",
            Archive => "\u{E7B8}", More => "\u{E712}", Close => "\u{E8BB}",
        }
    }
    /// On or off, rather than something done.
    pub fn is_switch(self) -> bool { matches!(self, Bold | Italic | Strike | Code | Highlight | Archive) }
    fn width(self) -> f32 { if self == Style { 88.0 } else { 28.0 } }
}

/// Where each is in a window this wide. Those there's no room for are only in the ⋯ menu, which has everything.
pub fn places(width: f32) -> Vec<(Button, D2D_RECT_F)> {
    let (left, right) = Button::ALL.split_at(Button::RIGHT);
    let mut x = width - 4.0 - right.iter().map(|b| b.width()).sum::<f32>();
    let room = x;
    let place = |b: Button, x: f32| (b, rect(x, 3.0, x + b.width(), BAR - 1.0));
    let ends: Vec<_> = right.iter().map(|b| { let p = place(*b, x); x += b.width(); p }).collect();
    let mut x = 6.0;
    let starts = left.iter().map(|b| { let p = place(*b, x); x += b.width(); p }).take_while(|(_, r)| r.right <= room);
    starts.chain(ends).collect()
}
pub fn at(width: f32, x: f32, y: f32) -> Option<Button> { places(width).into_iter().find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).map(|p| p.0) }

/// The styles a line can have: the core's name, and what it's called.
pub const STYLES: [(&str, &str, &str); 12] = [
    ("body", "Body", "\tCtrl+Shift+N"), ("heading1", "Heading 1", "\tCtrl+1"), ("heading2", "Heading 2", "\tCtrl+2"), ("heading3", "Heading 3", "\tCtrl+3"), ("heading4", "Heading 4", "\tCtrl+4"),
    ("heading5", "Heading 5", "\tCtrl+5"), ("heading6", "Heading 6", "\tCtrl+6"), ("bullet", "Bullets", "\tCtrl+Shift+L"), ("numbered", "Numbers", "\tCtrl+Shift+O"), ("checklist", "Checklist", ""),
    ("quote", "Quote", "\tCtrl+Shift+Q"), ("codeBlock", "Code Block", ""),
];

/// `on`: which are lit; `style`: what the style button says; `hover` and `focus`: the button the pointer or the keyboard is on.
pub fn draw(pen: &Pen, gfx: &Gfx, look: Look, width: f32, on: &dyn Fn(Button) -> bool, style: &str, hover: Option<Button>, focus: Option<Button>) -> Result<()> {
    let ink = look.ink();
    for (b, r) in places(width) {
        if on(b) { pen.round(r, 4.0, (ink, 0.16)); }
        if hover == Some(b) { pen.round(r, 4.0, (ink, 0.09)); }
        if focus == Some(b) { pen.ring(r, 4.0, (ink, 0.9), 1.5); }
        let mid = |t: &windows::Win32::Graphics::DirectWrite::IDWriteTextLayout| (r.top + r.bottom - measure(t).1) / 2.0;
        let icon = gfx.line(b.icon(), w!("Segoe Fluent Icons"), if matches!(b, Style | Close) { 10.0 } else { 14.0 }, 400, 40.0)?;
        if b == Style {
            let t = gfx.line(style, w!("Segoe UI Variable Text"), 12.0, 400, r.right - r.left - 26.0)?;
            pen.text(&t, r.left + 7.0, mid(&t), ink);
            pen.text(&icon, r.right - 17.0, mid(&icon), ink);
        } else {
            pen.text(&icon, (r.left + r.right - measure(&icon).0) / 2.0, mid(&icon), ink);
        }
    }
    Ok(())
}
