//! Small drawing helpers: icons, status and priority marks, segmented controls, dropdowns, buttons.

use crate::model::{Priority, Status};
use crate::theme::{self, Btn, Pal};
use eframe::egui::{
    self, Align2, Color32, CursorIcon, Margin, Painter, Pos2, Rect, Response, Sense,
    Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

/// Urgent priority dot. The dot colours are the one place colour is semantic in the lists.
const URGENT: Color32 = theme::hex(0xe5484d);

pub fn priority_color(p: Priority) -> Color32 {
    match p {
        Priority::Low => theme::hex(0x5b9cf5),
        Priority::Medium => theme::hex(0xe0ac2b),
        Priority::High => theme::hex(0xf2803a),
        Priority::Urgent => URGENT,
    }
}

pub fn rgb(c: u32) -> Color32 {
    theme::hex(c)
}

/// Text colour that reads well on top of `bg`.
pub fn on_color(bg: Color32) -> Color32 {
    let l = 0.299 * bg.r() as f32 + 0.587 * bg.g() as f32 + 0.114 * bg.b() as f32;
    if l > 150.0 { theme::hex(0x141415) } else { Color32::WHITE }
}

/// Fill of the selected row on a surface that is not a card: raised on dark, the card white on light
/// (on light the sidebar and the raised step are the same grey, so the white card marks the selection).
pub fn selected_fill(p: &Pal) -> Color32 {
    if p.dark { p.raised } else { p.card }
}

/// Hover fill that fades in, for rows drawn by hand.
pub fn hover_fill(ui: &Ui, id: egui::Id, hovered: bool, p: &Pal) -> Color32 {
    theme::alpha(selected_fill(p), (theme::fade(ui, id.with("hover"), hovered) * 255.0) as u8)
}

pub use crate::lucide::Icon;

/// Draws a Lucide icon centred at `c` within a `size`×`size` box.
pub fn icon(p: &Painter, ic: Icon, c: Pos2, size: f32, col: Color32) {
    crate::lucide::paint(p, ic, c, size, col);
}

/// Size and hit area of the drag handle (Lucide `grip-vertical`) shared by the task list and the subtask list.
pub const GRIP_W: f32 = 16.0;

/// Drag handle drawn centred at `c`: `active` while hovered or dragged, `enabled` false when it cannot be used.
pub fn grip(p: &Painter, c: Pos2, active: bool, enabled: bool, pal: &Pal) {
    let col = if !enabled { theme::mix(pal.muted, pal.card, 0.5) } else if active { pal.text2 } else { pal.muted };
    icon(p, Icon::GripVertical, c, 16.0, col);
}

/// Where a dragged row lands: the number of the other rows whose centre is above the pointer.
pub fn drop_index(centres: &[f32], dragged: usize, pointer_y: f32) -> usize {
    centres.iter().enumerate().filter(|(i, y)| *i != dragged && **y < pointer_y).count()
}

/// Tests only: remembers where a widget was drawn, so a click test can aim at it by name.
pub fn rec(_ui: &Ui, _name: &str, _rect: Rect) {
    #[cfg(test)]
    {
        let pass = _ui.ctx().cumulative_pass_nr();
        _ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(("test-rect", _name.to_string())), (_rect, pass)));
    }
}

/// Square icon button; a raised fill fades in on hover.
pub fn icon_button(ui: &mut Ui, ic: Icon, size: f32, p: &Pal) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let t = theme::fade(ui, resp.id.with("hover"), resp.hovered());
    ui.painter().rect_filled(rect, theme::R_CONTROL, theme::alpha(p.raised, (t * 255.0) as u8));
    icon(ui.painter(), ic, rect.center(), size * 0.55, theme::mix(p.muted, p.text, t));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Status mark, one Lucide series at one size: a dashed circle (backlog), a circle (to do), a circle with a dot in
/// the accent (in progress), a green circle with a check (done), a red circle with a cross (cancelled).
/// Cancelled keeps its own mark even though the task counts as closed.
pub fn status_mark(painter: &Painter, c: Pos2, status: Status, done: bool, p: &Pal) {
    let status = if done && status != Status::Cancelled { Status::Done } else { status };
    let (ic, col) = match status {
        Status::Backlog => (Icon::CircleDashed, p.muted),
        Status::Todo => (Icon::Circle, p.muted),
        Status::InProgress => (Icon::CircleDot, p.accent),
        Status::Done => (Icon::CircleCheck, p.positive),
        Status::Cancelled => (Icon::CircleX, p.negative),
    };
    icon(painter, ic, c, STATUS_ICON, col);
}

/// Font size of the status marks: the circle is 16 px across with a 1.7 px line.
pub const STATUS_ICON: f32 = 19.2;

/// Height shared by every control that sits in a row (segmented control, buttons, inputs).
pub const ROW_BTN_H: f32 = 34.0;

/// Segmented control (like All, Personal, Work), 34 high like every other control in a row. Items may carry a
/// colour dot (a profile). Returns the picked index.
pub fn segmented(ui: &mut Ui, id: &str, labels: &[&str], selected: usize, colors: &[Option<Color32>], p: &Pal) -> Option<usize> {
    let font = theme::medium(13.0);
    let widths: Vec<f32> = labels.iter().map(|l| ui.painter().layout_no_wrap(l.to_string(), font.clone(), p.text).size().x + 28.0).collect();
    let total: f32 = widths.iter().sum::<f32>() + 8.0;
    let (rect, _) = ui.allocate_exact_size(vec2(total, ROW_BTN_H), Sense::hover());
    ui.painter().rect(rect, 10.0, p.card, Stroke::new(1.0, p.line), StrokeKind::Inside);
    let mut x = rect.left() + 4.0;
    let mut picked = None;
    for (i, l) in labels.iter().enumerate() {
        let r = Rect::from_min_size(pos2(x, rect.top() + 4.0), vec2(widths[i], ROW_BTN_H - 8.0));
        x += widths[i];
        let resp = ui.interact(r, ui.scope_id().with((id, i)), Sense::click());
        let on = i == selected;
        let t = theme::fade(ui, resp.id.with("hover"), resp.hovered() && !on);
        if on {
            ui.painter().rect(r, 6.0, p.raised, Stroke::new(1.0, p.line), StrokeKind::Inside);
            ui.painter().hline(r.x_range().shrink(6.0), r.top() + 0.5, Stroke::new(1.0, p.top_light()));
        } else if t > 0.0 {
            ui.painter().rect_filled(r, 6.0, theme::alpha(p.raised, (t * 160.0) as u8));
        }
        let col = if on { p.text } else { theme::mix(p.text2, p.text, t) };
        let mut tx = r.center().x;
        if let Some(Some(dot)) = colors.get(i) {
            let g = ui.painter().layout_no_wrap(l.to_string(), font.clone(), col);
            let w = g.size().x + 14.0;
            tx = r.center().x + 7.0;
            ui.painter().circle_filled(pos2(r.center().x - w / 2.0 + 4.0, r.center().y), 4.0, *dot);
        }
        ui.painter().text(pos2(tx, r.center().y), Align2::CENTER_CENTER, l, font.clone(), col);
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            picked = Some(i);
        }
    }
    picked
}

/// Height of the two big tabs above a list.
pub const TABS_H: f32 = 44.0;

/// Big tabs over the full width, equal parts, in the frame of [`segmented`]: an icon, a label and the number of
/// open items. Returns the picked index.
pub fn tabs(ui: &mut Ui, id: &str, items: &[(Icon, &str, usize)], selected: usize, p: &Pal) -> Option<usize> {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), TABS_H), Sense::hover());
    ui.painter().rect(rect, 10.0, p.card, Stroke::new(1.0, p.line), StrokeKind::Inside);
    let w = (rect.width() - 8.0) / items.len() as f32;
    let mut picked = None;
    for (i, (ic, label, count)) in items.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left() + 4.0 + w * i as f32, rect.top() + 4.0), vec2(w, TABS_H - 8.0));
        let resp = ui.interact(r, ui.scope_id().with((id, i)), Sense::click());
        rec(ui, &format!("{id}-{i}"), r);
        let on = i == selected;
        let t = theme::fade(ui, resp.id.with("hover"), resp.hovered() && !on);
        // The active tab is an accent tint with an accent outline and accent text: seen at a glance in both themes.
        if on {
            ui.painter().rect(r, 6.0, theme::mix(p.card, p.accent, if p.dark { 0.18 } else { 0.10 }), Stroke::new(1.5, p.accent), StrokeKind::Inside);
        } else if t > 0.0 {
            ui.painter().rect_filled(r, 6.0, theme::alpha(p.raised, (t * 160.0) as u8));
        }
        let col = if on { p.accent } else { theme::mix(p.text2, p.text, t) };
        let name = ui.painter().layout_no_wrap(label.to_string(), theme::medium(14.0), col);
        let num = ui.painter().layout_no_wrap(count.to_string(), theme::mono(12.0), p.muted);
        let total = 16.0 + 8.0 + name.size().x + 8.0 + num.size().x;
        let mut x = r.center().x - total / 2.0;
        icon(ui.painter(), *ic, pos2(x + 8.0, r.center().y), 16.0, col);
        x += 24.0;
        let y = |h: f32| r.center().y - h / 2.0;
        let nw = name.size().x;
        ui.painter().galley(pos2(x, y(name.size().y)), name, col);
        ui.painter().galley(pos2(x + nw + 8.0, y(num.size().y)), num, p.muted);
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            picked = Some(i);
        }
    }
    picked
}

/// Single-line text input in the suite style.
pub fn input(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(hint)
            .desired_width(width)
            .margin(Margin::symmetric(12, 8))
            .font(theme::reg(14.0)),
    )
}

/// The Planora mark: the app icon's shapes (assets/icon.png, measured on the 512 px master) scaled to ~24 px, without
/// the dark tile. Calendar, rings and header in the accent, the corner ring in the text colour.
pub fn mark_glyph(painter: &Painter, c: Pos2, p: &Pal) {
    const S: f32 = 0.07;
    let m = |x: f32, y: f32| c + vec2(x - 256.0, y - 245.5) * S;
    let w = 36.0 * S;
    let st = Stroke::new(w, p.accent);
    painter.rect_stroke(Rect::from_min_max(m(112.0, 131.0), m(400.0, 400.0)), 46.0 * S, st, StrokeKind::Middle);
    painter.line_segment([m(130.0, 220.0), m(382.0, 220.0)], st);
    for x in [193.0, 319.0] {
        painter.rect_filled(Rect::from_min_max(m(x - 18.0, 73.0), m(x + 18.0, 179.0)), w / 2.0, p.accent);
    }
    // Optical correction: the icon's ring (r 59.5 at 302.5,309.5) leaves ~1 px to the calendar line at 24 px, which
    // antialiasing eats. Slightly smaller and nudged up-left keeps >= 1.5 px of gap; the hole stays readable.
    let ring = m(297.0, 303.0);
    painter.circle_filled(ring, 52.0 * S, p.bg);
    painter.circle_stroke(ring, 38.0 * S, Stroke::new(28.0 * S, p.text));
}

// ───────────────────────── buttons with unique ids ─────────────────────────

/// `theme::button` derives its id from the label alone, so two buttons with the same text in one frame
/// ("Set date" twice, "Add" in the list and in the side panel) share one id: hovering one highlights both
/// and clicks get lost. This wrapper salts the id with the button's position, so every button is independent.
pub fn btn(ui: &mut Ui, label: &str, kind: Btn, p: &Pal) -> Response {
    let pos = ui.cursor().min;
    ui.push_id(("btn-at", pos.x as i32, pos.y as i32), |ui| theme::button(ui, label, kind, p)).inner
}

/// Like [`btn`], but can be shown disabled (muted, no hover, no click).
pub fn btn_enabled(ui: &mut Ui, label: &str, kind: Btn, enabled: bool, p: &Pal) -> Response {
    if enabled {
        return btn(ui, label, kind, p);
    }
    let font = theme::medium(14.0);
    let g = ui.painter().layout_no_wrap(label.to_string(), font.clone(), p.muted);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 24.0, kind.height()), Sense::hover());
    ui.painter().rect(rect, theme::R_CONTROL as f32, Color32::TRANSPARENT, Stroke::new(1.0, p.line), StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, font, p.muted);
    resp
}

// ───────────────────────── dropdowns ─────────────────────────

/// Paints the dropdown chevron, vertically centred on the text row.
fn chevron(ui: &Ui, rect: Rect, color: Color32) {
    icon(ui.painter(), Icon::ChevronDown, rect.center() + vec2(0.0, CHEVRON_NUDGE), 16.0, color);
}

/// Pixels to move the chevron so it looks level with the text.
const CHEVRON_NUDGE: f32 = 0.0;

/// A dropdown button in the suite style: text on the left, a chevron centred on the same row.
pub fn combo(id: &str, text: &str, width: f32) -> egui::ComboBox<'static> {
    egui::ComboBox::from_id_salt(id.to_string())
        .width(width)
        .selected_text(egui::RichText::new(text.to_string()).font(theme::reg(14.0)))
        .icon(|ui, rect, visuals, _open| chevron(ui, rect, visuals.fg_stroke.color))
}

/// A checkbox row for multi-select popups.
pub fn check_row(ui: &mut Ui, label: &str, checked: bool, p: &Pal) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(190.0), 32.0), Sense::click());
    ui.painter().rect_filled(rect, 6.0, theme::alpha(p.raised, (theme::fade(ui, resp.id.with("hover"), resp.hovered()) * 255.0) as u8));
    let b = Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(16.0, 16.0));
    check_box(ui.painter(), b, checked, p);
    ui.painter().text(pos2(rect.left() + 34.0, rect.center().y), Align2::LEFT_CENTER, label, theme::reg(14.0), p.text);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// A checkbox: accent fill and a check when on, a muted outline when off. Radius 4.
pub fn check_box(painter: &Painter, b: Rect, on: bool, p: &Pal) {
    if on {
        painter.rect_filled(b, 4.0, p.accent);
        icon(painter, Icon::Check, b.center(), 12.0, p.on_accent);
    } else {
        painter.rect_stroke(b, 4.0, Stroke::new(1.5, p.muted), StrokeKind::Inside);
    }
}

/// A multi-select dropdown ("Status: All", "Status: 2", "Status: Done") with checkboxes and a Clear entry.
/// Returns `true` when the selection changed.
#[allow(clippy::too_many_arguments)]
pub fn multi_select(ui: &mut Ui, id: &str, title: &str, all: &str, clear: &str, options: &[&str], flags: &mut [bool], p: &Pal) -> bool {
    let n = flags.iter().filter(|b| **b).count();
    let value = match n {
        0 => all.to_string(),
        1 => flags.iter().position(|b| *b).and_then(|i| options.get(i)).map(|s| s.to_string()).unwrap_or_default(),
        _ => n.to_string(),
    };
    let mut changed = false;
    combo(id, &format!("{title}: {value}"), 160.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            ui.set_min_width(190.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            for (i, o) in options.iter().enumerate() {
                if check_row(ui, o, flags[i], p).clicked() {
                    flags[i] = !flags[i];
                    changed = true;
                }
            }
            ui.add_space(4.0);
            theme::hairline(ui, p);
            ui.add_space(4.0);
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(190.0), 28.0), Sense::click());
            let t = theme::fade(ui, resp.id.with("hover"), resp.hovered() && n > 0);
            let col = theme::mix(p.muted, p.accent, t);
            ui.painter().text(pos2(rect.left() + 12.0, rect.center().y), Align2::LEFT_CENTER, clear, theme::medium(12.0), col);
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && n > 0 {
                flags.iter_mut().for_each(|f| *f = false);
                changed = true;
            }
        });
    changed
}
