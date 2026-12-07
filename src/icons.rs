//! Interface icons: the Lucide set (https://lucide.dev, ISC licence, see `assets/fonts/LICENSE-lucide.txt`).
//! `assets/fonts/lucide-subset.ttf` is the official `lucide-static` 1.88.0 font cut down to the glyphs below;
//! nothing is drawn by hand. Glyphs are drawn as text in the `lucide` font family.

use eframe::egui::{self, epaint::text::{FontInsert, FontPriority, InsertFontFamily}, Align2, Color32, FontData, FontFamily, FontId, Painter, Pos2};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    /// `settings`
    Gear,
    /// `plus`
    Plus,
    /// `search`
    Search,
    /// `chevron-left`
    Left,
    /// `chevron-right`
    Right,
    /// `chevron-down`
    Down,
    /// `x`
    Close,
    /// `flag`
    Flag,
    /// `link`
    Link,
    /// `trash-2`
    Trash,
    /// `check`
    Check,
    /// `calendar`
    Calendar,
    /// `calendar-check`
    Today,
    /// `inbox`
    Inbox,
    /// `repeat`
    Repeat,
    /// `clock`
    Clock,
    /// `grip-vertical`
    Grip,
    /// `circle-dashed`
    Backlog,
    /// `circle`
    Todo,
    /// `circle-dot`
    InProgress,
    /// `circle-check`
    Done,
    /// `circle-x`
    Cancelled,
}

impl Icon {
    /// The glyph in the Lucide font (code points from `lucide-static` `font/codepoints.json`).
    pub const fn glyph(self) -> char {
        match self {
            Icon::Gear => '\u{e154}',
            Icon::Plus => '\u{e13d}',
            Icon::Search => '\u{e151}',
            Icon::Left => '\u{e06e}',
            Icon::Right => '\u{e06f}',
            Icon::Down => '\u{e06d}',
            Icon::Close => '\u{e1b2}',
            Icon::Flag => '\u{e0d1}',
            Icon::Link => '\u{e102}',
            Icon::Trash => '\u{e18e}',
            Icon::Check => '\u{e06c}',
            Icon::Calendar => '\u{e063}',
            Icon::Today => '\u{e2b7}',
            Icon::Inbox => '\u{e0f7}',
            Icon::Repeat => '\u{e146}',
            Icon::Clock => '\u{e087}',
            Icon::Grip => '\u{e0eb}',
            Icon::Backlog => '\u{e4b0}',
            Icon::Todo => '\u{e076}',
            Icon::InProgress => '\u{e345}',
            Icon::Done => '\u{e226}',
            Icon::Cancelled => '\u{e084}',
        }
    }
}

pub fn family() -> FontFamily {
    FontFamily::Name("lucide".into())
}

/// Registers the Lucide font. Call after `theme::install` (which sets the other fonts).
pub fn install(ctx: &egui::Context) {
    ctx.add_font(FontInsert::new(
        "lucide",
        FontData::from_static(include_bytes!("../assets/fonts/lucide-subset.ttf")),
        vec![InsertFontFamily { family: family(), priority: FontPriority::Highest }],
    ));
}

/// Draws `ic` centred at `c` in a `size`×`size` box (Lucide is designed on a 24 grid with a 2 stroke, so the
/// line is `size / 12` thick at any size).
pub fn draw(p: &Painter, ic: Icon, c: Pos2, size: f32, col: Color32) {
    p.text(c, Align2::CENTER_CENTER, ic.glyph(), FontId::new(size, family()), col);
}
