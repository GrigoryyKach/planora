//! The right column of the task page: properties (status, priority, place, dates, reminder, repeat), links and
//! subtasks. Every row edits the task right away; actions that touch other tasks are collected in [`Acts`].

use super::list_view::status_name;
use super::task_page::{Acts, Page, PageData};
use super::widgets::{self, Icon};
use super::{below, App, DateTarget};
use crate::fmt;
use crate::model::{CheckItem, Link, Priority, Profile, RecKind, Recurrence, Remind, Status, Task};
use crate::theme::{self, Btn, Pal};
use chrono::NaiveTime;
use eframe::egui::{self, pos2, vec2, Align2, Color32, CursorIcon, Painter, Pos2, RichText, Sense, Stroke, StrokeKind, Ui};

/// Width of the label column of the property rows.
const LABEL_W: f32 = 84.0;

/// A time-of-day text field that keeps what the user types until it parses.
#[derive(Default)]
pub struct TimeField {
    buf: String,
    synced: Option<NaiveTime>,
    init: bool,
}

impl TimeField {
    /// Re-reads the value when it changed from outside (picker, clear button).
    pub fn sync(&mut self, value: Option<NaiveTime>, h24: bool) {
        if !self.init || self.synced != value {
            self.buf = value.map(|x| fmt::time_text(x, h24)).unwrap_or_default();
            self.synced = value;
            self.init = true;
        }
    }

    pub fn show(&mut self, ui: &mut Ui, value: &mut Option<NaiveTime>, h24: bool, p: &Pal) {
        let bad = !self.buf.trim().is_empty() && fmt::parse_time(&self.buf).is_none();
        let hint = if h24 { "HH:MM" } else { "h:MM AM" };
        let resp = ui.add(
            egui::TextEdit::singleline(&mut self.buf).hint_text(hint).desired_width(88.0).margin(egui::Margin::symmetric(10, 8)).align(Align2::LEFT_CENTER).font(theme::mono(13.0)),
        );
        if bad {
            ui.painter().rect_stroke(resp.rect, 8.0, Stroke::new(1.5, p.negative), StrokeKind::Outside);
        }
        if resp.changed() {
            if self.buf.trim().is_empty() {
                *value = None;
                self.synced = None;
            } else if let Some(tm) = fmt::parse_time(&self.buf) {
                *value = Some(tm);
                self.synced = Some(tm);
            }
        }
        if resp.lost_focus() {
            self.buf = value.map(|x| fmt::time_text(x, h24)).unwrap_or_default();
        }
    }
}

/// One subtask as the page lists it.
pub struct SubRow {
    pub id: String,
    pub title: String,
    pub status: Status,
    pub closed: bool,
    pub date: Option<String>,
}

pub use super::widgets::drop_index;

/// Commits the typed text as a new link. Returns `false` (and changes nothing) for empty input.
pub fn commit_link(list: &mut Vec<Link>, input: &mut String) -> bool {
    let url = input.trim().to_string();
    if url.is_empty() {
        return false;
    }
    list.push(Link { url, title: String::new() });
    input.clear();
    true
}

/// Commits the typed text as a new checklist item. Returns `false` (and changes nothing) for empty input.
pub fn commit_check(list: &mut Vec<CheckItem>, input: &mut String) -> bool {
    let text = input.trim().to_string();
    if text.is_empty() {
        return false;
    }
    list.push(CheckItem { text, done: false });
    input.clear();
    true
}

/// Adds `https://` when the user typed a bare address.
pub fn normalize_url(s: &str) -> String {
    let s = s.trim();
    if s.contains("://") || s.starts_with("mailto:") { s.to_string() } else { format!("https://{s}") }
}

/// A usable link: a scheme and a host with a dot (or localhost), no spaces.
pub fn valid_url(s: &str) -> bool {
    let s = s.trim();
    if s.is_empty() || s.contains(char::is_whitespace) {
        return false;
    }
    if s.starts_with("mailto:") {
        return s.contains('@');
    }
    let n = normalize_url(s);
    let Some((scheme, rest)) = n.split_once("://") else { return false };
    if !matches!(scheme, "http" | "https" | "ftp") {
        return false;
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty() && (host.contains('.') || host.starts_with("localhost"))
}

/// An "input + Add" row that fits the column width. Returns `true` when the user asked to add: Add was clicked
/// or Enter was pressed with non-empty text. The input keeps (or regains) focus afterwards.
#[allow(clippy::too_many_arguments)]
pub fn add_row(ui: &mut Ui, p: &Pal, width: f32, hint: &str, add_label: &str, text: &mut String, id: &str, focus: bool) -> bool {
    let btn_w = ui.painter().layout_no_wrap(add_label.to_string(), theme::medium(14.0), p.text).size().x + 24.0;
    let mut add = false;
    ui.push_id(id, |ui| {
        ui.horizontal(|ui| {
            // A stable id: rows are inserted above this input when an item is added, which would shift
            // an automatic id and send the restored focus to the wrong field.
            let r = ui.add(
                egui::TextEdit::singleline(text)
                    .id_salt((id, "input"))
                    .hint_text(hint)
                    .desired_width((width - btn_w - 12.0).max(60.0))
                    .margin(egui::Margin::symmetric(12, 8))
                    .font(theme::reg(14.0)),
            );
            if focus {
                r.request_focus();
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let click = widgets::btn_enabled(ui, add_label, Btn::Secondary, !text.trim().is_empty(), p).clicked();
            if (enter || click) && !text.trim().is_empty() {
                add = true;
                r.request_focus();
            }
        });
    });
    add
}

/// A dropdown row: an icon drawn by `mark`, the label, a raised fill for the chosen one.
fn option_row(ui: &mut Ui, p: &Pal, selected: bool, label: &str, mark: impl FnOnce(&Painter, Pos2)) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(170.0), 30.0), Sense::click());
    let hov = theme::fade(ui, resp.id.with("hover"), resp.hovered());
    let fill = if selected { p.raised } else { theme::alpha(p.raised, (hov * 255.0) as u8) };
    ui.painter().rect_filled(rect, 6.0, fill);
    mark(ui.painter(), pos2(rect.left() + 16.0, rect.center().y));
    ui.painter().text(pos2(rect.left() + 34.0, rect.center().y), Align2::LEFT_CENTER, label, theme::reg(14.0), p.text);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn dot(painter: &Painter, c: Pos2, color: Color32) {
    painter.circle_filled(c, 4.5, color);
}

/// A property row: the label on the left, the value on the right.
fn prop_row(ui: &mut Ui, p: &Pal, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (r, _) = ui.allocate_exact_size(vec2(LABEL_W, 30.0), Sense::hover());
        ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, label, theme::reg(13.0), p.muted);
        add(ui);
    });
}

impl App {
    /// Properties, links and subtasks. `w` is the width of the column's content.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn props_column(&mut self, ui: &mut Ui, p: &Pal, pg: &mut Page, task: &mut Task, pd: &PageData, acts: &mut Acts, w: f32) {
        let ctx = ui.ctx().clone();
        let t = self.s();
        let h24 = self.h24();
        let vw = (w - LABEL_W - 8.0).max(120.0);
        pg.plan.sync(task.time, h24);
        pg.dl.sync(task.deadline_time, h24);

        // Status.
        prop_row(ui, p, t.status_label, |ui| {
            let mut picked = None;
            widgets::combo("pg-status", status_name(t, task.status), vw).show_ui(ui, |ui| {
                for s in Status::ALL {
                    if option_row(ui, p, task.status == s, status_name(t, s), |pt, c| widgets::status_mark(pt, c, s, false, p)).clicked() {
                        picked = Some(s);
                    }
                }
            });
            if let Some(new) = picked {
                // Done on a parent with open subtasks asks first; the status stays as it was meanwhile.
                if new == Status::Done && task.status != Status::Done && task.recurrence.is_none() && pd.sub_total > pd.sub_done {
                    acts.ask_complete = true;
                } else {
                    crate::model::calendar::set_status(task, new, self.now);
                }
            }
        });

        // Priority.
        prop_row(ui, p, t.priority_label, |ui| {
            let names = [t.prio_low, t.prio_medium, t.prio_high, t.prio_urgent];
            let current = task.priority.and_then(|s| Priority::ALL.iter().position(|x| *x == s)).map_or(t.priority_none, |i| names[i]);
            let mut picked: Option<Option<Priority>> = None;
            widgets::combo("pg-prio", current, vw).show_ui(ui, |ui| {
                if option_row(ui, p, task.priority.is_none(), t.priority_none, |pt, c| {
                    pt.circle_stroke(c, 4.0, Stroke::new(1.3, p.muted));
                }).clicked() {
                    picked = Some(None);
                }
                for (i, pr) in Priority::ALL.iter().enumerate() {
                    if option_row(ui, p, task.priority == Some(*pr), names[i], |pt, c| dot(pt, c, widgets::priority_color(*pr))).clicked() {
                        picked = Some(Some(*pr));
                    }
                }
            });
            if let Some(v) = picked {
                task.priority = v;
            }
        });

        // Profile and project. A subtask has the ones of its parent.
        if pd.is_sub {
            let place = task.project_id.as_deref().and_then(|id| self.project_name(id)).map(str::to_string).unwrap_or_else(|| format!("{} · {}", self.profile_name(task.profile), t.inbox));
            prop_row(ui, p, t.project_label, |ui| {
                ui.add(egui::Label::new(RichText::new(place).font(theme::reg(14.0)).color(p.text2)).truncate());
            });
            theme::hint(ui, t.sub_location_hint, p);
        } else {
            prop_row(ui, p, t.profile_label, |ui| {
                let names = [t.personal, t.work];
                let mut picked = None;
                widgets::combo("pg-profile", self.profile_name(task.profile), vw).show_ui(ui, |ui| {
                    for (i, pf) in Profile::ALL.iter().enumerate() {
                        let col = self.color_of(*pf);
                        if option_row(ui, p, task.profile == *pf, names[i], |pt, c| dot(pt, c, col)).clicked() {
                            picked = Some(*pf);
                        }
                    }
                });
                if let Some(pf) = picked {
                    task.profile = pf;
                    if task.project_id.as_deref().and_then(|id| self.data.project(id)).is_some_and(|pr| pr.profile != task.profile) {
                        task.project_id = None;
                    }
                }
            });
            prop_row(ui, p, t.project_label, |ui| {
                let current = task.project_id.as_deref().and_then(|id| self.project_name(id)).unwrap_or(t.inbox).to_string();
                widgets::combo("pg-project", &current, vw).show_ui(ui, |ui| {
                    if option_row(ui, p, task.project_id.is_none(), t.inbox, |pt, c| widgets::icon(pt, Icon::Inbox, c, 14.0, p.muted)).clicked() {
                        task.project_id = None;
                    }
                    for pr in self.data.projects.iter().filter(|x| x.profile == task.profile && !x.archived) {
                        if option_row(ui, p, task.project_id.as_deref() == Some(&pr.id), &pr.name, |pt, c| widgets::icon(pt, Icon::Folder, c, 14.0, widgets::rgb(pr.color))).clicked() {
                            task.project_id = Some(pr.id.clone());
                        }
                    }
                });
            });
        }

        // Dates.
        ui.add_space(8.0);
        let (plan, dl) = (&mut pg.plan, &mut pg.dl);
        self.date_row(ui, p, t.scheduled_label, &mut task.scheduled, DateTarget::Scheduled(task.id.clone()), Some((plan, &mut task.time)));
        self.date_row(ui, p, t.deadline_label, &mut task.deadline, DateTarget::Deadline(task.id.clone()), Some((dl, &mut task.deadline_time)));

        if task.idea {
            ui.add(egui::Label::new(RichText::new(t.idea_note).font(theme::reg(12.0)).color(p.muted)).wrap());
        }

        // Reminder.
        if !task.idea && ((task.time.is_some() && task.scheduled.is_some()) || (task.deadline_time.is_some() && task.deadline.is_some())) {
            prop_row(ui, p, t.reminder, |ui| {
                let def = t.remind_default.replace("{n}", &self.cfg.default_remind.to_string());
                let mins = [5u32, 10, 15, 30];
                let min_label = |m: u32| t.remind_min.replace("{n}", &m.to_string());
                let mut options: Vec<(Remind, String)> = vec![(Remind::Default, def), (Remind::Off, t.remind_off.to_string()), (Remind::Min(0), t.remind_at.to_string())];
                options.extend(mins.iter().map(|m| (Remind::Min(*m), min_label(*m))));
                let current = match task.remind {
                    Remind::Min(m) if !mins.contains(&m) && m != 0 => min_label(m),
                    r => options.iter().find(|o| o.0 == r).map(|o| o.1.clone()).unwrap_or_default(),
                };
                let mut picked = None;
                widgets::combo("pg-remind", &current, vw).show_ui(ui, |ui| {
                    for (value, label) in &options {
                        if ui.selectable_label(task.remind == *value, RichText::new(label).font(theme::reg(14.0))).clicked() {
                            picked = Some(*value);
                        }
                    }
                });
                if let Some(v) = picked {
                    task.remind = v;
                }
            });
        }

        // Recurrence. Subtasks do not repeat (a series inside a parent has no clear meaning).
        if task.anchor().is_some() && !pd.is_sub {
            prop_row(ui, p, t.repeat, |ui| {
                let labels = [t.rec_none, t.rec_daily, t.rec_weekdays, t.rec_weekly, t.rec_monthly, t.rec_days];
                let sel = match task.recurrence {
                    None => 0,
                    Some(r) => 1 + RecKind::ALL.iter().position(|k| *k == r.kind).unwrap_or(0),
                };
                let mut picked = None;
                widgets::combo("pg-rec", labels[sel], vw).show_ui(ui, |ui| {
                    for (i, l) in labels.iter().enumerate() {
                        if ui.selectable_label(sel == i, RichText::new(*l).font(theme::reg(14.0))).clicked() {
                            picked = Some(i);
                        }
                    }
                });
                if let Some(i) = picked {
                    task.recurrence = if i == 0 {
                        None
                    } else {
                        let old = task.recurrence;
                        Some(Recurrence { kind: RecKind::ALL[i - 1], interval: old.map_or(2, |o| o.interval.max(1)), until: old.and_then(|o| o.until) })
                    };
                }
            });
            if let Some(mut rec) = task.recurrence {
                if rec.kind == RecKind::Days {
                    prop_row(ui, p, t.every, |ui| {
                        let mut n = rec.interval as i32;
                        ui.add(egui::DragValue::new(&mut n).range(1..=365).speed(0.2));
                        rec.interval = n.max(1) as u32;
                        ui.label(RichText::new(t.days_word).font(theme::reg(14.0)).color(p.text));
                    });
                }
                self.date_row(ui, p, t.until, &mut rec.until, DateTarget::Until(task.id.clone()), None);
                task.recurrence = Some(rec);
                theme::hint(ui, t.rec_hint, p);
            }
        }

        // Links.
        ui.add_space(20.0);
        theme::section(ui, t.links, p);
        ui.add_space(4.0);
        let mut remove_link = None;
        for (i, l) in task.links.iter_mut().enumerate() {
            let bad = !l.url.trim().is_empty() && !valid_url(&l.url);
            let can_open = !bad && !l.url.trim().is_empty();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let buttons = 24.0 + if can_open { 2.0 * 28.0 } else { 0.0 };
                let r = widgets::input(ui, &mut l.url, "https://", (w - buttons - 16.0).max(80.0));
                if bad {
                    ui.painter().rect_stroke(r.rect, 8.0, Stroke::new(1.5, p.negative), StrokeKind::Outside);
                    r.on_hover_text(t.bad_url);
                }
                if can_open {
                    if widgets::icon_button(ui, Icon::ExternalLink, 28.0, p).on_hover_text(t.open).clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(normalize_url(&l.url)));
                    }
                    if widgets::icon_button(ui, Icon::Copy, 28.0, p).on_hover_text(t.copy).clicked() {
                        ctx.copy_text(normalize_url(&l.url));
                    }
                }
                if widgets::icon_button(ui, Icon::X, 24.0, p).clicked() {
                    remove_link = Some(i);
                }
            });
            widgets::input(ui, &mut l.title, t.link_title_hint, w - 4.0);
            ui.add_space(4.0);
        }
        if let Some(i) = remove_link {
            task.links.remove(i);
        }
        if add_row(ui, p, w, t.add_link_hint, t.add, &mut pg.new_link, "pg-new-link", false) {
            commit_link(&mut task.links, &mut pg.new_link);
        }

        // Subtasks (a subtask cannot have its own: depth is one level).
        if !pd.is_sub {
            self.subtasks_section(ui, p, pg, pd, acts, w);
        }
    }

    /// A labelled row: label, date button (opens the picker), a clear button and, when a date is set, the time field.
    fn date_row(&mut self, ui: &mut Ui, p: &Pal, label: &str, value: &mut Option<chrono::NaiveDate>, target: DateTarget, time: Option<(&mut TimeField, &mut Option<NaiveTime>)>) {
        let t = self.s();
        let h24 = self.h24();
        // The salt keeps the two rows' widgets apart even though their labels and buttons look alike.
        ui.push_id(label, |ui| {
            prop_row(ui, p, label, |ui| {
                let text = match value {
                    Some(d) => fmt::date_full(self.lang, *d),
                    None => t.set_date.to_string(),
                };
                let resp = widgets::btn(ui, &text, Btn::Secondary, p);
                if resp.clicked() {
                    self.open_picker(target.clone(), below(resp.rect), *value);
                }
                if value.is_some() && widgets::icon_button(ui, Icon::X, 26.0, p).on_hover_text(t.clear).clicked() {
                    *value = None;
                }
            });
            if let (Some(_), Some((field, tv))) = (value.as_ref(), time) {
                prop_row(ui, p, t.time_label, |ui| field.show(ui, tv, h24, p));
            }
        });
        ui.add_space(2.0);
    }

    /// The "Subtasks" section: progress, the list with drag handles, and the add field.
    fn subtasks_section(&mut self, ui: &mut Ui, p: &Pal, pg: &mut Page, pd: &PageData, acts: &mut Acts, w: f32) {
        let ctx = ui.ctx().clone();
        let t = self.s();
        ui.add_space(20.0);
        ui.horizontal(|ui| {
            theme::section(ui, t.subtasks, p);
            if pd.sub_total > 0 {
                theme::meta(ui, &format!("{}/{}", pd.sub_done, pd.sub_total), p);
            }
        });
        ui.add_space(2.0);
        if pd.all_subs_done {
            ui.horizontal_wrapped(|ui| {
                theme::hint(ui, if pd.idea { t.subideas_all_done } else { t.subtasks_all_done }, p);
                if widgets::btn(ui, t.mark_done, Btn::Link, p).clicked() {
                    acts.mark_done = true;
                }
            });
            ui.add_space(4.0);
        }
        let mut rects: Vec<(String, egui::Rect)> = Vec::new();
        for sr in &pd.subs {
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
            let hov = theme::fade(ui, resp.id.with("hover"), resp.hovered());
            let dragging_this = pg.sub_drag.as_deref() == Some(sr.id.as_str());
            ui.painter().rect(rect, theme::R_CONTROL as f32, if dragging_this { p.raised_hi } else { theme::mix(p.card, p.raised, hov) }, Stroke::new(1.0, p.line), StrokeKind::Inside);
            let cy = rect.center().y;
            // Grip: drag to reorder.
            let grip = egui::Rect::from_center_size(pos2(rect.left() + 11.0, cy), vec2(16.0, 28.0));
            let gresp = ui.interact(grip, ui.scope_id().with(("sub-grip", &sr.id)), Sense::drag());
            widgets::grip(ui.painter(), grip.center(), gresp.hovered() || dragging_this, true, p);
            if gresp.drag_started() {
                pg.sub_drag = Some(sr.id.clone());
            }
            gresp.on_hover_cursor(CursorIcon::Grab).on_hover_text(t.drag_to_reorder);
            // Status, title, date, delete.
            let st = egui::Rect::from_center_size(pos2(rect.left() + 34.0, cy), vec2(24.0, 24.0));
            let sresp = ui.interact(st, ui.scope_id().with(("sub-status", &sr.id)), Sense::click());
            if sresp.hovered() {
                ui.painter().circle_filled(st.center(), 12.0, p.raised_hi);
            }
            widgets::status_mark(ui.painter(), st.center(), sr.status, sr.closed && sr.status != Status::Cancelled, p);
            if sresp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(t.click_status).clicked() {
                acts.sub_cycle = Some(sr.id.clone());
            } else if resp.clicked() {
                acts.sub_open = Some(sr.id.clone());
            }
            let del = egui::Rect::from_center_size(pos2(rect.right() - 16.0, cy), vec2(24.0, 24.0));
            let dresp = ui.interact(del, ui.scope_id().with(("sub-del", &sr.id)), Sense::click());
            if dresp.hovered() {
                ui.painter().rect_filled(del, theme::R_CONTROL as f32, p.raised_hi);
            }
            widgets::icon(ui.painter(), Icon::Trash2, del.center(), 14.0, if dresp.hovered() { p.negative } else { p.muted });
            if dresp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(t.delete).clicked() {
                acts.sub_delete = Some(sr.id.clone());
            }
            let mut rx = del.left() - 6.0;
            if let Some(d) = &sr.date {
                let g = ui.painter().layout_no_wrap(d.clone(), theme::reg(12.0), p.muted);
                rx -= g.size().x;
                ui.painter().galley(pos2(rx, cy - g.size().y / 2.0), g, p.muted);
                rx -= 8.0;
            }
            let col = if sr.closed { p.muted } else { p.text };
            let strike = sr.closed.then(|| Stroke::new(1.0, p.muted));
            let g = super::calendar_view::fit_text(ui.painter(), &sr.title, theme::reg(13.5), col, rx - (rect.left() + 52.0), strike);
            ui.painter().galley(pos2(rect.left() + 52.0, cy - g.size().y / 2.0), g, col);
            rects.push((sr.id.clone(), rect));
            ui.add_space(2.0);
        }
        // The insertion line while a subtask is dragged; the move happens on release.
        if let Some(did) = pg.sub_drag.clone() {
            ctx.set_cursor_icon(CursorIcon::Grabbing);
            if let (Some(pos), Some(di)) = (ctx.input(|i| i.pointer.latest_pos()), rects.iter().position(|r| r.0 == did)) {
                let centres: Vec<f32> = rects.iter().map(|r| r.1.center().y).collect();
                let to = drop_index(&centres, di, pos.y);
                let others: Vec<&egui::Rect> = rects.iter().filter(|r| r.0 != did).map(|r| &r.1).collect();
                let y = match others.get(to) {
                    Some(r) => r.top() - 1.0,
                    None => others.last().map_or(rects[di].1.top(), |r| r.bottom() + 1.0),
                };
                ui.painter().hline(rects[0].1.x_range(), y, Stroke::new(2.0, p.accent));
                if ctx.input(|i| i.pointer.any_released()) {
                    acts.sub_move = Some((did.clone(), to));
                }
            }
            if ctx.input(|i| i.pointer.any_released()) {
                pg.sub_drag = None;
            }
        }
        let focus = std::mem::take(&mut pg.focus_sub);
        if add_row(ui, p, w, t.add_subtask_hint, t.add, &mut pg.new_sub, "pg-new-sub", focus) {
            acts.sub_add = Some(std::mem::take(&mut pg.new_sub));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adding_a_link_commits_and_clears_the_input() {
        let mut links = Vec::new();
        let mut input = "  https://example.com/a  ".to_string();
        assert!(commit_link(&mut links, &mut input));
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].url, "https://example.com/a");
        assert!(input.is_empty());
    }

    #[test]
    fn empty_input_adds_nothing() {
        let mut links = Vec::new();
        let mut items = Vec::new();
        let mut blank = "   ".to_string();
        assert!(!commit_link(&mut links, &mut blank));
        assert!(!commit_check(&mut items, &mut blank));
        assert!(links.is_empty() && items.is_empty());
    }

    #[test]
    fn adding_checklist_items_keeps_order() {
        let mut items = Vec::new();
        let mut input = "First".to_string();
        assert!(commit_check(&mut items, &mut input));
        input = "Second".into();
        assert!(commit_check(&mut items, &mut input));
        assert_eq!(items.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["First", "Second"]);
        assert!(items.iter().all(|c| !c.done));
    }

    #[test]
    fn drop_index_counts_the_other_rows_above_the_pointer() {
        let centres = [10.0, 50.0, 90.0, 130.0];
        // Dragging row 0 down past two rows lands at position 2.
        assert_eq!(drop_index(&centres, 0, 95.0), 2);
        // Dragging the last row to the top lands at 0.
        assert_eq!(drop_index(&centres, 3, 0.0), 0);
        // Staying near its own row keeps it in place.
        assert_eq!(drop_index(&centres, 1, 52.0), 1);
        assert_eq!(drop_index(&centres, 2, 1000.0), 3);
    }

    #[test]
    fn urls_are_validated() {
        assert!(valid_url("example.com"));
        assert!(valid_url("https://example.com/path?q=1"));
        assert!(!valid_url("not a url"));
        assert!(!valid_url("http://nodot"));
    }
}
