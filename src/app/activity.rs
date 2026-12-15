//! The Activity timeline at the bottom of the task page: when the task was created and every status change.

use super::list_view::status_name;
use super::task_page::Page;
use super::widgets;
use super::*;
use crate::lucide::Icon;
use crate::strings::S;
use eframe::egui::{pos2, vec2, Align2, CursorIcon, Sense, Stroke};
use crate::model::StatusChange;
use crate::i18n::Lang;

/// More entries than this are trimmed: the creation entry stays, then the latest `KEEP_TAIL`.
pub const TRIM_ABOVE: usize = 30;
pub const KEEP_TAIL: usize = 20;
const ROW_H: f32 = 28.0;

/// One line of the timeline.
pub enum Step<'a> {
    Created(NaiveDateTime),
    Change(&'a StatusChange),
}

impl Step<'_> {
    fn at(&self) -> NaiveDateTime {
        match self {
            Step::Created(at) => *at,
            Step::Change(c) => c.at,
        }
    }
}

/// The steps in order, oldest first: creation, then the status log.
pub fn steps(task: &Task) -> Vec<Step<'_>> {
    std::iter::once(Step::Created(task.created)).chain(task.status_log.iter().map(Step::Change)).collect()
}

/// For `total` steps: the index the visible tail starts at (the first step is always shown). Everything between
/// is hidden until the user asks for it.
pub fn tail_start(total: usize, expanded: bool) -> usize {
    if expanded || total <= TRIM_ABOVE {
        1
    } else {
        total - KEEP_TAIL
    }
}

/// "14:32", "Yesterday 14:32", "Dec 3, 14:32", "Dec 3 2025, 14:32".
pub fn when_label(at: NaiveDateTime, today: NaiveDate, lang: Lang, h24: bool, t: &S) -> String {
    let time = crate::fmt::time_text(at.time(), h24);
    let day = at.date();
    if day == today {
        time
    } else if day == today.pred_opt().unwrap_or(today) {
        format!("{} {time}", t.yesterday)
    } else if day.year() == today.year() {
        format!("{}, {time}", crate::fmt::date_short(lang, day))
    } else {
        format!("{}, {time}", crate::fmt::date_full(lang, day))
    }
}

impl App {
    pub(super) fn activity(&mut self, ui: &mut Ui, p: &Pal, pg: &mut Page, task: &Task, w: f32) {
        let t = self.s();
        theme::section(ui, t.activity, p);
        ui.add_space(6.0);
        let all = steps(task);
        let from = tail_start(all.len(), pg.log_open);
        let hidden = from - 1;
        let shown: Vec<Option<&Step>> =
            std::iter::once(Some(&all[0])).chain(if hidden > 0 { Some(None) } else { None }).chain(all[from..].iter().map(Some)).collect();
        let n = shown.len();
        let (area, _) = ui.allocate_exact_size(vec2(w, ROW_H * n as f32), Sense::hover());
        let x = area.left() + 9.0;
        // The thin line behind the icons.
        ui.painter().line_segment([pos2(x, area.top() + ROW_H / 2.0), pos2(x, area.bottom() - ROW_H / 2.0)], Stroke::new(1.0, p.muted.gamma_multiply(0.4)));
        for (i, step) in shown.iter().enumerate() {
            let row = Rect::from_min_size(pos2(area.left(), area.top() + ROW_H * i as f32), vec2(w, ROW_H));
            let c = pos2(x, row.center().y);
            let Some(step) = step else {
                let r = ui.interact(row, ui.scope_id().with("log-more"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                ui.painter().circle_filled(c, 2.5, p.line);
                let label = t.show_earlier.replace("{n}", &hidden.to_string());
                ui.painter().text(pos2(row.left() + 28.0, c.y), Align2::LEFT_CENTER, label, theme::medium(12.5), if r.hovered() { p.text } else { p.accent });
                if r.clicked() {
                    pg.log_open = true;
                }
                continue;
            };
            // A filled disc under the icon hides the line behind it.
            ui.painter().circle_filled(c, 9.0, p.bg);
            let mut parts: Vec<(String, bool)> = Vec::new();
            match step {
                Step::Created(_) => {
                    widgets::icon(ui.painter(), Icon::Sparkle, c, 15.0, p.muted);
                    parts.push((t.activity_created.to_string(), false));
                }
                Step::Change(ch) => match ch.occurrence {
                    Some(d) => {
                        widgets::icon(ui.painter(), Icon::CircleCheck, c, 15.0, p.positive);
                        parts.push((t.activity_occurrence.replace("{d}", &crate::fmt::date_full(self.lang, d)), false));
                    }
                    None => {
                        widgets::status_mark(ui.painter(), c, ch.to, false, p);
                        parts.push((format!("{} ", t.activity_from), false));
                        parts.push((status_name(t, ch.from).to_string(), true));
                        parts.push((format!(" {} ", t.activity_to), false));
                        parts.push((status_name(t, ch.to).to_string(), true));
                    }
                },
            }
            let mut tx = row.left() + 28.0;
            for (text, bold) in parts {
                let font = if bold { theme::medium(13.0) } else { theme::reg(13.0) };
                let col = if bold { p.text } else { p.muted };
                let g = ui.painter().layout_no_wrap(text, font, col);
                let width = g.size().x;
                ui.painter().galley(pos2(tx, c.y - g.size().y / 2.0), g, col);
                tx += width;
            }
            let at = step.at();
            let label = when_label(at, self.now.date(), self.lang, self.h24(), t);
            ui.painter().text(pos2(row.right(), c.y), Align2::RIGHT_CENTER, label, theme::reg(12.0), p.muted);
            let full = format!("{} {}", crate::fmt::date_full(self.lang, at.date()), crate::fmt::time_text(at.time(), self.h24()));
            ui.interact(row, ui.scope_id().with(("log-row", i)), Sense::hover()).on_hover_text(full);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dt(d: u32, h: u32, m: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, d).unwrap().and_hms_opt(h, m, 0).unwrap()
    }

    #[test]
    fn short_history_is_shown_whole() {
        assert_eq!(tail_start(1, false), 1);
        assert_eq!(tail_start(30, false), 1);
    }

    #[test]
    fn long_history_keeps_the_first_and_the_last_twenty() {
        let from = tail_start(45, false);
        assert_eq!(from, 25);
        assert_eq!(45 - from, KEEP_TAIL);
        assert_eq!(from - 1, 24); // "Show 24 earlier"
        assert_eq!(tail_start(45, true), 1);
    }

    #[test]
    fn steps_start_with_the_creation() {
        let mut t = Task::new(Profile::Work, "x", dt(1, 9, 0));
        t.set_status(Status::Done, dt(2, 10, 0));
        let s = steps(&t);
        assert_eq!(s.len(), 2);
        assert!(matches!(s[0], Step::Created(_)));
        assert_eq!(s[1].at(), dt(2, 10, 0));
    }

    #[test]
    fn times_read_by_distance() {
        let t = crate::strings::TABLE.get(Lang::En);
        let today = dt(12, 0, 0).date();
        assert_eq!(when_label(dt(12, 14, 32), today, Lang::En, true, t), "14:32");
        assert_eq!(when_label(dt(11, 14, 32), today, Lang::En, true, t), "Yesterday 14:32");
        assert_eq!(when_label(dt(3, 14, 32), today, Lang::En, true, t), "Dec 3, 14:32");
        let last_year = NaiveDate::from_ymd_opt(2025, 12, 3).unwrap().and_hms_opt(14, 32, 0).unwrap();
        assert_eq!(when_label(last_year, today, Lang::En, true, t), "Dec 3 2025, 14:32");
    }
}
