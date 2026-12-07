//! The task editor side panel. Changes are applied to the task immediately (autosave is debounced).

use super::list_view::status_name;
use super::widgets::{self, Icon};
use super::{below, App, DateTarget, Dialog};
use crate::fmt;
use crate::model::{CheckItem, Link, Priority, Profile, RecKind, Recurrence, Remind, Status};
use crate::theme::{self, Btn, Pal};
use chrono::NaiveTime;
use eframe::egui::{self, Align, Color32, CursorIcon, Layout, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, vec2};

/// A time-of-day text field that keeps what the user types until it parses.
#[derive(Default)]
struct TimeField {
    buf: String,
    synced: Option<NaiveTime>,
    init: bool,
}

impl TimeField {
    /// Re-reads the value when it changed from outside (picker, clear button).
    fn sync(&mut self, value: Option<NaiveTime>, h24: bool) {
        if !self.init || self.synced != value {
            self.buf = value.map(|x| fmt::time_text(x, h24)).unwrap_or_default();
            self.synced = value;
            self.init = true;
        }
    }

    fn show(&mut self, ui: &mut Ui, value: &mut Option<NaiveTime>, h24: bool, p: &Pal) {
        let bad = !self.buf.trim().is_empty() && fmt::parse_time(&self.buf).is_none();
        let hint = if h24 { "HH:MM" } else { "h:MM AM" };
        let resp = ui.add(
            egui::TextEdit::singleline(&mut self.buf).hint_text(hint).desired_width(80.0).margin(egui::Margin::symmetric(10, 8)).align(egui::Align2::LEFT_CENTER).font(theme::mono(13.0)),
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

pub struct Editor {
    pub id: String,
    plan: TimeField,
    dl: TimeField,
    new_link: String,
    new_check: String,
    new_sub: String,
    /// The subtask being dragged to a new place.
    sub_drag: Option<String>,
    focus_title: bool,
    /// Put the cursor in the "Add subtask" field (set when "Add subtask" was chosen in a menu).
    pub focus_sub: bool,
}

impl Editor {
    pub fn new(id: String) -> Self {
        Editor {
            id,
            plan: TimeField::default(),
            dl: TimeField::default(),
            new_link: String::new(),
            new_check: String::new(),
            new_sub: String::new(),
            sub_drag: None,
            focus_title: true,
            focus_sub: false,
        }
    }
}

/// One subtask as the editor lists it.
struct SubRow {
    id: String,
    title: String,
    status: Status,
    closed: bool,
    date: Option<String>,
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

impl App {
    pub(super) fn editor_panel(&mut self, ui: &mut Ui, p: &Pal) {
        let ctx = ui.ctx().clone();
        let t = self.s();
        let Some(mut ed) = self.editor.take() else { return };
        let Some(orig) = self.data.task(&ed.id).cloned() else { return };
        let mut task = orig.clone();
        let mut close = false;
        let mut delete = false;
        let is_sub = orig.parent_id.is_some();
        let parent: Option<(String, String)> = self.data.parent_of(&orig).map(|p| (p.id.clone(), p.title.clone()));
        let subs: Vec<SubRow> = self
            .data
            .subtasks_of(&orig.id)
            .iter()
            .map(|x| SubRow {
                id: x.id.clone(),
                title: x.title.clone(),
                status: x.status,
                closed: x.is_closed(),
                date: x.scheduled.or(x.deadline).map(|d| super::today_view::date_label(self, d)),
            })
            .collect();
        let (sub_done, sub_total) = self.data.subtask_progress(&orig.id);
        let all_subs_done = self.data.all_subtasks_done(&orig.id) && !orig.is_closed();
        let mut sub_open: Option<String> = None;
        let mut sub_cycle: Option<String> = None;
        let mut sub_delete: Option<String> = None;
        let mut sub_add: Option<String> = None;
        let mut sub_move: Option<(String, usize)> = None;
        let mut open_parent = false;
        let mut to_task = false;
        let mut mark_done = false;
        let mut ask_complete = false;

        let h24 = self.h24();
        ed.plan.sync(task.time, h24);
        ed.dl.sync(task.deadline_time, h24);

        ui.horizontal(|ui| {
            // A subtask shows a breadcrumb back to its parent instead of the plain "Task" label.
            match &parent {
                Some((_, title)) => {
                    theme::section(ui, t.subtask_of, p);
                    let w = (ui.available_width() - 90.0).max(60.0);
                    let r = ui.add_sized(
                        vec2(w, 28.0),
                        egui::Label::new(RichText::new(title).font(theme::medium(13.0)).color(p.accent)).truncate().sense(Sense::click()),
                    );
                    if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        open_parent = true;
                    }
                }
                None => {
                    theme::section(ui, t.task, p);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::icon_button(ui, Icon::Close, 30.0, p).on_hover_text(format!("{} (Esc)", t.close)).clicked() {
                    close = true;
                }
                if widgets::icon_button(ui, Icon::Trash, 30.0, p).on_hover_text(t.delete).clicked() {
                    delete = true;
                }
            });
        });
        ui.add_space(8.0);

        ScrollArea::vertical().id_salt(ed.id.clone()).auto_shrink([false, false]).show(ui, |ui| {
            ui.set_width(ui.available_width() - 6.0);
            let w = ui.available_width();

            // Title.
            let r = ui.add(
                egui::TextEdit::singleline(&mut task.title)
                    .hint_text(t.title_hint)
                    .desired_width(w)
                    .margin(egui::Margin::symmetric(12, 10))
                    .font(theme::medium(16.0)),
            );
            if ed.focus_title && task.title.is_empty() {
                r.request_focus();
            }
            ed.focus_title = false;
            ui.add_space(8.0);

            // Profile and project. A subtask has the ones of its parent.
            if is_sub {
                let place = task.project_id.as_deref().and_then(|id| self.project_name(id)).map(str::to_string).unwrap_or_else(|| format!("{} · {}", self.profile_name(task.profile), t.inbox));
                ui.horizontal(|ui| {
                    ui.label(RichText::new(place).font(theme::reg(14.0)).color(p.text2));
                    if widgets::btn(ui, t.convert_to_task, Btn::Link, p).clicked() {
                        to_task = true;
                    }
                });
                theme::hint(ui, t.sub_location_hint, p);
            } else {
            ui.horizontal(|ui| {
                let labels = [t.personal, t.work];
                let colors = [Some(self.color_of(Profile::Personal)), Some(self.color_of(Profile::Work))];
                let sel = if task.profile == Profile::Personal { 0 } else { 1 };
                if let Some(i) = widgets::segmented(ui, "ed-profile", &labels, sel, &colors, p) {
                    task.profile = Profile::ALL[i];
                    if task.project_id.as_deref().and_then(|id| self.data.project(id)).is_some_and(|pr| pr.profile != task.profile) {
                        task.project_id = None;
                    }
                }
                let current = task.project_id.as_deref().and_then(|id| self.project_name(id)).unwrap_or(t.inbox).to_string();
                widgets::combo("ed-project", &current, ui.available_width() - 4.0).show_ui(ui, |ui| {
                    if ui.selectable_label(task.project_id.is_none(), t.inbox).clicked() {
                        task.project_id = None;
                    }
                    for pr in self.data.projects.iter().filter(|x| x.profile == task.profile && !x.archived) {
                        if ui.selectable_label(task.project_id.as_deref() == Some(&pr.id), &pr.name).clicked() {
                            task.project_id = Some(pr.id.clone());
                        }
                    }
                });
            });
            }

            // Status and priority.
            ui.add_space(20.0);
            theme::section(ui, t.status_label, p);
            ui.add_space(4.0);
            let labels: Vec<&str> = Status::ALL.iter().map(|s| status_name(t, *s)).collect();
            let sel = Some(task.status.index());
            if let Some(Some(n)) = widgets::pills(ui, "ed-status", &labels, &[], sel, false, p) {
                let new = Status::ALL[n];
                // Done on a parent with open subtasks asks first; the status stays as it was meanwhile.
                if new == Status::Done && task.status != Status::Done && task.recurrence.is_none() && sub_total > sub_done {
                    ask_complete = true;
                } else {
                    crate::model::calendar::set_status(&mut task, new, self.now);
                }
            }
            ui.add_space(8.0);
            theme::section(ui, t.priority_label, p);
            ui.add_space(4.0);
            let labels = [t.prio_low, t.prio_medium, t.prio_high, t.prio_urgent];
            let colors: Vec<Option<Color32>> = Priority::ALL.iter().map(|x| Some(widgets::priority_color(*x))).collect();
            let sel = task.priority.and_then(|s| Priority::ALL.iter().position(|x| *x == s));
            if let Some(n) = widgets::pills(ui, "ed-prio", &labels, &colors, sel, true, p) {
                task.priority = n.map(|i| Priority::ALL[i]);
            }

            // Subtasks (a subtask cannot have its own: depth is one level).
            if !is_sub {
                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    theme::section(ui, t.subtasks, p);
                    if sub_total > 0 {
                        theme::meta(ui, &format!("{sub_done}/{sub_total}"), p);
                    }
                });
                ui.add_space(2.0);
                if all_subs_done {
                    ui.horizontal_wrapped(|ui| {
                        theme::hint(ui, t.subtasks_all_done, p);
                        if widgets::btn(ui, t.mark_done, Btn::Link, p).clicked() {
                            mark_done = true;
                        }
                    });
                    ui.add_space(4.0);
                }
                let mut rects: Vec<(String, egui::Rect)> = Vec::new();
                for sr in &subs {
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
                    let hov = theme::fade(ui, resp.id.with("hover"), resp.hovered());
                    let dragging_this = ed.sub_drag.as_deref() == Some(sr.id.as_str());
                    ui.painter().rect(
                        rect,
                        theme::R_CONTROL as f32,
                        if dragging_this { p.raised_hi } else { theme::mix(p.card, p.raised, hov) },
                        Stroke::new(1.0, p.line),
                        StrokeKind::Inside,
                    );
                    let cy = rect.center().y;
                    // Grip: drag to reorder.
                    let grip = egui::Rect::from_center_size(egui::pos2(rect.left() + 11.0, cy), vec2(16.0, 28.0));
                    let gresp = ui.interact(grip, ui.scope_id().with(("sub-grip", &sr.id)), Sense::drag());
                    widgets::grip(ui.painter(), grip.center(), gresp.hovered() || dragging_this, true, p);
                    if gresp.drag_started() {
                        ed.sub_drag = Some(sr.id.clone());
                    }
                    gresp.on_hover_cursor(CursorIcon::Grab).on_hover_text(t.drag_to_reorder);
                    // Status, title, date, delete.
                    let st = egui::Rect::from_center_size(egui::pos2(rect.left() + 34.0, cy), vec2(24.0, 24.0));
                    let sresp = ui.interact(st, ui.scope_id().with(("sub-status", &sr.id)), Sense::click());
                    if sresp.hovered() {
                        ui.painter().circle_filled(st.center(), 12.0, p.raised_hi);
                    }
                    widgets::status_mark(ui.painter(), st.center(), sr.status, sr.closed && sr.status != Status::Cancelled, p);
                    if sresp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(t.click_status).clicked() {
                        sub_cycle = Some(sr.id.clone());
                    } else if resp.clicked() {
                        sub_open = Some(sr.id.clone());
                    }
                    let del = egui::Rect::from_center_size(egui::pos2(rect.right() - 16.0, cy), vec2(24.0, 24.0));
                    let dresp = ui.interact(del, ui.scope_id().with(("sub-del", &sr.id)), Sense::click());
                    if dresp.hovered() {
                        ui.painter().rect_filled(del, theme::R_CONTROL as f32, p.raised_hi);
                    }
                    widgets::icon(ui.painter(), Icon::Trash, del.center(), 14.0, if dresp.hovered() { p.negative } else { p.muted });
                    if dresp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(t.delete).clicked() {
                        sub_delete = Some(sr.id.clone());
                    }
                    let mut rx = del.left() - 6.0;
                    if let Some(d) = &sr.date {
                        let g = ui.painter().layout_no_wrap(d.clone(), theme::reg(12.0), p.muted);
                        rx -= g.size().x;
                        ui.painter().galley(egui::pos2(rx, cy - g.size().y / 2.0), g, p.muted);
                        rx -= 8.0;
                    }
                    let col = if sr.closed { p.muted } else { p.text };
                    let strike = sr.closed.then(|| Stroke::new(1.0, p.muted));
                    let g = super::calendar_view::fit_text(ui.painter(), &sr.title, theme::reg(13.5), col, rx - (rect.left() + 52.0), strike);
                    ui.painter().galley(egui::pos2(rect.left() + 52.0, cy - g.size().y / 2.0), g, col);
                    rects.push((sr.id.clone(), rect));
                    ui.add_space(2.0);
                }
                // The insertion line while a subtask is dragged; the move happens on release.
                if let Some(did) = ed.sub_drag.clone() {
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
                            sub_move = Some((did.clone(), to));
                        }
                    }
                    if ctx.input(|i| i.pointer.any_released()) {
                        ed.sub_drag = None;
                    }
                }
                let focus = std::mem::take(&mut ed.focus_sub);
                if add_row(ui, p, w, t.add_subtask_hint, t.add, &mut ed.new_sub, "ed-new-sub", focus) {
                    sub_add = Some(std::mem::take(&mut ed.new_sub));
                }
            }

            // Dates.
            ui.add_space(20.0);
            theme::section(ui, t.when, p);
            ui.add_space(4.0);
            self.date_row(ui, p, t.scheduled_label, &mut task.scheduled, DateTarget::Scheduled(task.id.clone()), |ui| {
                ed.plan.show(ui, &mut task.time, h24, p);
            });
            self.date_row(ui, p, t.deadline_label, &mut task.deadline, DateTarget::Deadline(task.id.clone()), |ui| {
                ed.dl.show(ui, &mut task.deadline_time, h24, p);
            });

            // Recurrence. Subtasks do not repeat (a series inside a parent has no clear meaning).
            if task.anchor().is_some() && !is_sub {
                ui.add_space(20.0);
                theme::section(ui, t.repeat, p);
                ui.add_space(4.0);
                let labels = [t.rec_none, t.rec_daily, t.rec_weekdays, t.rec_weekly, t.rec_monthly, t.rec_days];
                let sel = match task.recurrence {
                    None => 0,
                    Some(r) => 1 + RecKind::ALL.iter().position(|k| *k == r.kind).unwrap_or(0),
                };
                let mut picked = None;
                widgets::combo("ed-rec", labels[sel], ui.available_width()).show_ui(ui, |ui| {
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
                if let Some(mut rec) = task.recurrence {
                    if rec.kind == RecKind::Days {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(t.every).font(theme::reg(14.0)).color(p.text));
                            let mut n = rec.interval as i32;
                            ui.add(egui::DragValue::new(&mut n).range(1..=365).speed(0.2));
                            rec.interval = n.max(1) as u32;
                            ui.label(RichText::new(t.days_word).font(theme::reg(14.0)).color(p.text));
                        });
                    }
                    self.date_row(ui, p, t.until, &mut rec.until, DateTarget::Until(task.id.clone()), |_| {});
                    task.recurrence = Some(rec);
                    theme::hint(ui, t.rec_hint, p);
                }
            }

            // Reminder.
            if (task.time.is_some() && task.scheduled.is_some()) || (task.deadline_time.is_some() && task.deadline.is_some()) {
                ui.add_space(20.0);
                theme::section(ui, t.reminder, p);
                ui.add_space(4.0);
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
                widgets::combo("ed-remind", &current, ui.available_width()).show_ui(ui, |ui| {
                    for (value, label) in &options {
                        if ui.selectable_label(task.remind == *value, RichText::new(label).font(theme::reg(14.0))).clicked() {
                            picked = Some(*value);
                        }
                    }
                });
                if let Some(v) = picked {
                    task.remind = v;
                }
            }

            // Description.
            ui.add_space(20.0);
            theme::section(ui, t.description, p);
            ui.add_space(4.0);
            ui.add(
                egui::TextEdit::multiline(&mut task.description)
                    .hint_text(t.description_hint)
                    .desired_width(w)
                    .desired_rows(4)
                    .margin(egui::Margin::symmetric(12, 9))
                    .font(theme::reg(14.0)),
            );

            // Links.
            ui.add_space(20.0);
            theme::section(ui, t.links, p);
            ui.add_space(4.0);
            let mut remove_link = None;
            for (i, l) in task.links.iter_mut().enumerate() {
                let bad = !l.url.trim().is_empty() && !valid_url(&l.url);
                ui.horizontal(|ui| {
                    let r = widgets::input(ui, &mut l.url, "https://", (w - 150.0).max(80.0));
                    if bad {
                        ui.painter().rect_stroke(r.rect, 8.0, Stroke::new(1.5, p.negative), StrokeKind::Outside);
                        r.on_hover_text(t.bad_url);
                    }
                    if !bad && !l.url.trim().is_empty() {
                        if widgets::btn(ui, t.open, Btn::Small, p).clicked() {
                            ctx.open_url(egui::OpenUrl::new_tab(normalize_url(&l.url)));
                        }
                        if widgets::btn(ui, t.copy, Btn::Small, p).clicked() {
                            ctx.copy_text(normalize_url(&l.url));
                        }
                    }
                    if widgets::icon_button(ui, Icon::Close, 24.0, p).clicked() {
                        remove_link = Some(i);
                    }
                });
                widgets::input(ui, &mut l.title, t.link_title_hint, w - 4.0);
                ui.add_space(4.0);
            }
            if let Some(i) = remove_link {
                task.links.remove(i);
            }
            if add_row(ui, p, w, t.add_link_hint, t.add, &mut ed.new_link, "ed-new-link", false) {
                commit_link(&mut task.links, &mut ed.new_link);
            }

            // Checklist.
            ui.add_space(20.0);
            let (cd, ct) = task.progress();
            ui.horizontal(|ui| {
                theme::section(ui, t.checklist, p);
                if ct > 0 {
                    theme::meta(ui, &format!("{cd}/{ct}"), p);
                }
            });
            ui.add_space(2.0);
            let mut remove_item = None;
            for (i, c) in task.checklist.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let (r, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                    let box_r = egui::Rect::from_center_size(r.center(), vec2(16.0, 16.0));
                    widgets::check_box(ui.painter(), box_r, c.done, p);
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        c.done = !c.done;
                    }
                    let col = if c.done { p.muted } else { p.text };
                    ui.add(
                        egui::TextEdit::singleline(&mut c.text)
                            .desired_width(w - 80.0)
                            .align(egui::Align2::LEFT_CENTER)
                            .frame(egui::Frame::NONE)
                            .text_color(col)
                            .font(theme::reg(14.0)),
                    );
                    if widgets::icon_button(ui, Icon::Close, 24.0, p).clicked() {
                        remove_item = Some(i);
                    }
                });
            }
            if let Some(i) = remove_item {
                task.checklist.remove(i);
            }
            if add_row(ui, p, w, t.add_item_hint, t.add, &mut ed.new_check, "ed-new-check", false) {
                commit_check(&mut task.checklist, &mut ed.new_check);
            }

            ui.add_space(24.0);
            theme::hint(
                ui,
                &t.created_updated
                    .replace("{c}", &format!("{} {}", fmt::date_full(self.lang, task.created.date()), fmt::time_text(task.created.time(), self.h24())))
                    .replace("{u}", &format!("{} {}", fmt::date_full(self.lang, task.updated.date()), fmt::time_text(task.updated.time(), self.h24()))),
                p,
            );
            ui.add_space(8.0);
        });

        if task != orig {
            let id = task.id.clone();
            let now = self.now;
            let new = task;
            self.edit_task(&ctx, &id, move |old| {
                *old = new;
                old.updated = now;
            });
        }
        let id = ed.id.clone();
        // Actions that change other tasks run after the edits of this one were written.
        if let Some(sid) = sub_cycle {
            self.cycle_status(&ctx, &sid);
        }
        if let Some((sid, to)) = sub_move {
            if self.data.move_subtask(&id, &sid, to) {
                self.touch_data(&ctx);
            }
        }
        if let Some(title) = sub_add.filter(|x| !x.trim().is_empty()) {
            self.add_subtask(&ctx, &id, &title);
        }
        if let Some(sid) = sub_delete {
            self.ask_delete(&sid);
        }
        if mark_done {
            self.set_status(&ctx, &id, Status::Done);
        }
        if ask_complete {
            self.dialog = Some(Dialog::ConfirmComplete { id: id.clone() });
        }
        if to_task {
            self.convert_to_task(&ctx, &id);
        }
        if delete {
            self.ask_delete(&id);
            self.editor = Some(ed);
        } else if let Some(sid) = sub_open {
            self.flush();
            self.open_editor(&sid);
        } else if open_parent {
            if let Some((pid, _)) = parent {
                self.flush();
                self.open_editor(&pid);
            }
        } else if close {
            self.flush();
        } else {
            self.editor = Some(ed);
        }
    }

    /// A labelled row: label, date button (opens the picker), the extras (time field) when a date is set, and a clear button.
    fn date_row(&mut self, ui: &mut Ui, p: &Pal, label: &str, value: &mut Option<chrono::NaiveDate>, target: DateTarget, extra: impl FnOnce(&mut Ui)) {
        let t = self.s();
        // The salt keeps the two rows' widgets apart even though their labels and buttons look alike.
        ui.push_id(label, |ui| {
            ui.horizontal(|ui| {
                ui.add_sized(vec2(84.0, 28.0), egui::Label::new(RichText::new(label).font(theme::reg(14.0)).color(p.text2)));
                let text = match value {
                    Some(d) => fmt::date_full(self.lang, *d),
                    None => t.set_date.to_string(),
                };
                let resp = widgets::btn(ui, &text, Btn::Secondary, p);
                if resp.clicked() {
                    self.open_picker(target.clone(), below(resp.rect), *value);
                }
                if value.is_some() {
                    extra(ui);
                    if widgets::icon_button(ui, Icon::Close, 26.0, p).on_hover_text(t.clear).clicked() {
                        *value = None;
                    }
                }
            });
        });
        ui.add_space(2.0);
    }
}

/// An "input + Add" row that fits the panel width. Returns `true` when the user asked to add: Add was clicked
/// or Enter was pressed with non-empty text. The input keeps (or regains) focus afterwards.
#[allow(clippy::too_many_arguments)]
fn add_row(ui: &mut Ui, p: &Pal, width: f32, hint: &str, add_label: &str, text: &mut String, id: &str, focus: bool) -> bool {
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
