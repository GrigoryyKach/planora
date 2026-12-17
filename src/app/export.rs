//! "Export PDF": a plain list of task titles for a project, the inbox or a single day.

use super::dialogs::Dialog;
use super::list_view::Scope;
use super::App;
use crate::fmt;
use crate::model::calendar::{self, items_in_range, period_items, ItemKind};
use crate::model::{ProfileFilter, Project};
use crate::pdf;
use crate::theme::{self, Pal};
use chrono::{Datelike, NaiveDate};
use super::widgets;
use super::DateTarget;
use crate::theme::Btn;
use eframe::egui::{self, pos2, vec2, Align2, Rect, RichText, Sense, Stroke, StrokeKind, Ui};
use std::path::PathBuf;

#[derive(Clone)]
pub enum ExportTarget {
    Scope(Scope),
    Day(NaiveDate),
    /// Tasks whose plan date or deadline falls in `from..=to`; `scope` None is the Today page.
    Period { scope: Option<Scope>, from: NaiveDate, to: NaiveDate, mode: ExportMode },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExportMode {
    Week,
    Month,
    Range,
    /// The whole project or Inbox list, as the list shows it.
    Whole,
}

impl App {
    fn filter_name(&self) -> &'static str {
        let t = self.s();
        match self.cfg.filter {
            ProfileFilter::All => t.all,
            ProfileFilter::Personal => t.personal,
            ProfileFilter::Work => t.work,
        }
    }

    /// Builds the document for a target, respecting the active filters. Also returns a file name stem.
    pub(super) fn pdf_doc(&self, target: &ExportTarget) -> (pdf::Doc, String) {
        let t = self.s();
        let (title, subtitle, rows, file) = match target {
            ExportTarget::Scope(scope) => {
                let (title, subtitle) = match scope {
                    Scope::Project(id) => {
                        let pr = self.data.project(id);
                        (pr.map(|x| x.name.clone()).unwrap_or_default(), pr.map(|x| self.profile_name(x.profile).to_string()).unwrap_or_default())
                    }
                    Scope::Inbox(p) => (t.inbox.to_string(), self.profile_name(*p).to_string()),
                };
                // Each task, then its subtasks under it (indented).
                let mut rows: Vec<pdf::Row> = Vec::new();
                for x in self.list_rows(scope) {
                    let row = |x: &crate::model::Task, sub: bool| pdf::Row {
                        sub,
                        state: row_state(x.is_cancelled(), x.is_closed()),
                        time: x.scheduled.and(x.time).map(|tm| fmt::time_text(tm, self.h24())),
                        title: x.title.clone(),
                        heading: false,
                    };
                    rows.push(row(x, false));
                    rows.extend(self.sub_rows(&x.id).into_iter().map(|s| row(s, true)));
                }
                let file = match scope {
                    Scope::Inbox(p) => format!("{} - {}", t.inbox, self.profile_name(*p)),
                    Scope::Project(_) => title.clone(),
                };
                (title, subtitle, rows, file)
            }
            ExportTarget::Day(d) => {
                let items = items_in_range(&self.data.tasks, *d, *d, self.cfg.filter, self.cfg.hide_done, self.now).remove(d).unwrap_or_default();
                let rows = items.iter().filter_map(|i| self.item_row(i)).collect();
                let sub = t.pdf_profile.replace("{p}", self.filter_name());
                (fmt::date_long(self.lang, *d), sub, rows, d.format("%Y-%m-%d").to_string())
            }
            ExportTarget::Period { scope, from, to, mode } => {
                let keep = |x: &crate::model::Task| scope.as_ref().map_or(true, |s| self.scope_matches(s, x));
                // A list has its own profile; only the Today page follows the profile filter.
                let filter = if scope.is_some() { ProfileFilter::All } else { self.cfg.filter };
                let days = period_items(&self.data.tasks, *from, *to, filter, self.cfg.hide_done, self.now, keep);
                let mut rows = Vec::new();
                for (day, items) in &days {
                    rows.push(pdf::Row { sub: false, state: pdf::RowState::Open, time: None, title: fmt::date_long_year(self.lang, *day), heading: true });
                    rows.extend(items.iter().filter_map(|i| self.item_row(i)));
                }
                let (title, profile, ctx_file) = match scope {
                    Some(Scope::Project(id)) => {
                        let pr: Option<&Project> = self.data.project(id);
                        let name = pr.map(|x| x.name.clone()).unwrap_or_default();
                        (name.clone(), pr.map(|x| self.profile_name(x.profile).to_string()).unwrap_or_default(), name)
                    }
                    Some(Scope::Inbox(p)) => (t.inbox.to_string(), self.profile_name(*p).to_string(), format!("{} - {}", t.inbox, self.profile_name(*p))),
                    None => (t.pdf_tasks.to_string(), t.pdf_profile.replace("{p}", self.filter_name()), t.pdf_tasks.to_string()),
                };
                let (period, stem) = match mode {
                    ExportMode::Month => (fmt::month_title(self.lang, from.year(), from.month()), from.format("%Y-%m").to_string()),
                    _ => {
                        let r = fmt::range_text(self.lang, *from, *to);
                        let text = if *mode == ExportMode::Week { t.pdf_week.replace("{r}", &r) } else { r };
                        (text, format!("{}_{}", from.format("%Y-%m-%d"), to.format("%Y-%m-%d")))
                    }
                };
                (title, format!("{period} \u{b7} {profile}"), rows, format!("{ctx_file} - {stem}"))
            }
        };
        let doc = pdf::Doc { title, subtitle, rows, page_label: t.pdf_page.to_string(), empty_label: t.no_tasks.to_string() };
        (doc, file)
    }

    /// One list row for a calendar item (plan or deadline of a task or of one occurrence).
    fn item_row(&self, i: &crate::model::calendar::Item) -> Option<pdf::Row> {
        let task = self.data.task(&i.task_id)?;
        let name = self.display_title(task);
        let title = if i.kind == ItemKind::Deadline { format!("{name} ({})", self.s().pdf_deadline) } else { name };
        Some(pdf::Row { sub: false, state: row_state(task.is_cancelled(), i.done), time: i.time.map(|tm| fmt::time_text(tm, self.h24())), title, heading: false })
    }

    pub(super) fn export_pdf(&mut self, ctx: &egui::Context, target: ExportTarget) {
        let (doc, file) = self.pdf_doc(&target);
        self.save_pdf(ctx, doc, file);
    }

    /// Asks for a path and writes the document; on success the "PDF saved" dialog replaces whatever was open.
    fn save_pdf(&mut self, ctx: &egui::Context, doc: pdf::Doc, file: String) {
        let t = self.s();
        let name = format!("Planora - {}.pdf", pdf::sanitize_file_name(&file));
        let Some(path) = rfd::FileDialog::new().set_file_name(name).add_filter("PDF", &["pdf"]).save_file() else { return };
        match pdf::render(&doc).and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string())) {
            Ok(()) => self.dialog = Some(Dialog::PdfSaved(path)),
            Err(_) => self.notify(ctx, t.pdf_failed.to_string()),
        }
    }

    /// The "Export PDF" modal: pick the period (and the whole list when opened from one).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn export_dialog(&mut self, ctx: &egui::Context, p: &Pal, scope: Option<Scope>, mode: ExportMode, from: NaiveDate, to: NaiveDate, empty: bool) -> Option<Dialog> {
        let t = self.s();
        let (mut mode, mut empty) = (mode, empty);
        let (mut close, mut go) = (false, false);
        let mut pick: Option<(DateTarget, Rect, NaiveDate)> = None;
        let (wf, wt) = calendar::week_range(self.today, self.week_start());
        let (mf, mt) = calendar::month_range(self.today);
        let whole = match &scope {
            Some(Scope::Inbox(_)) => Some(t.export_inbox_all),
            Some(Scope::Project(_)) => Some(t.export_whole),
            None => None,
        };
        let week_sub = fmt::range_text(self.lang, wf, wt);
        let month_sub = fmt::month_title(self.lang, mf.year(), mf.month());
        let backdrop = super::dialogs::modal(ctx, p, "export-pdf", 440.0, |ui: &mut Ui| {
            ui.label(RichText::new(t.export_pdf).font(theme::medium(18.0)).color(p.text));
            ui.add_space(14.0);
            let mut opts = vec![(ExportMode::Week, "week", t.export_week, Some(week_sub.as_str())), (ExportMode::Month, "month", t.export_month, Some(month_sub.as_str())), (ExportMode::Range, "range", t.export_range, None)];
            if let Some(w) = whole {
                opts.push((ExportMode::Whole, "whole", w, None));
            }
            for (m, key, label, sub) in opts {
                if option_row(ui, p, key, mode == m, label, sub) && mode != m {
                    mode = m;
                    empty = false;
                }
                if m == ExportMode::Range && mode == ExportMode::Range {
                    ui.horizontal(|ui| {
                        ui.add_space(30.0);
                        for (key, label, date, target) in [("export-from", t.export_from, from, DateTarget::ExportFrom), ("export-to", t.export_to, to, DateTarget::ExportTo)] {
                            ui.label(RichText::new(label).font(theme::reg(13.0)).color(p.text2));
                            let r = ui.push_id(key, |ui| theme::button(ui, &fmt::date_with_year(self.lang, date), Btn::Secondary, p)).inner;
                            widgets::rec(ui, key, r.rect);
                            if r.clicked() {
                                pick = Some((target, r.rect, date));
                            }
                            ui.add_space(8.0);
                        }
                    });
                    ui.add_space(4.0);
                }
            }
            if empty {
                ui.add_space(4.0);
                theme::hint(ui, t.export_empty, p);
            }
            ui.add_space(20.0);
            let f = super::dialogs::footer(ui, self, p, None, &[t.cancel], t.export_go, true);
            go |= f.primary;
            close |= f.secondary.is_some();
        });
        if let Some((target, r, date)) = pick {
            self.open_picker(target, super::below(r), Some(date));
            empty = false;
        }
        if close || backdrop {
            return None;
        }
        if go {
            let (f, e) = match mode {
                ExportMode::Week => (wf, wt),
                ExportMode::Month => (mf, mt),
                _ => (from, to),
            };
            let target = match (&scope, mode) {
                (Some(s), ExportMode::Whole) => ExportTarget::Scope(s.clone()),
                _ => ExportTarget::Period { scope: scope.clone(), from: f, to: e, mode },
            };
            let (doc, file) = self.pdf_doc(&target);
            if mode != ExportMode::Whole && doc.rows.is_empty() {
                empty = true;
            } else {
                // Success opens "PDF saved" over this dialog; a cancelled file dialog leaves it open.
                self.save_pdf(ctx, doc, file);
            }
        }
        Some(Dialog::ExportPdf { scope, mode, from, to, empty })
    }

    pub(super) fn pdf_saved_dialog(&mut self, ctx: &egui::Context, p: &Pal, path: PathBuf) -> Option<Dialog> {
        let t = self.s();
        let mut close = false;
        let backdrop = super::dialogs::modal(ctx, p, "pdf-saved", 480.0, |ui: &mut Ui| {
            ui.label(RichText::new(t.pdf_saved).font(theme::medium(18.0)).color(p.text));
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(path.display().to_string()).font(theme::mono(12.0)).color(p.muted)).wrap());
            ui.add_space(14.0);
            let f = super::dialogs::footer(ui, self, p, None, &[t.close, t.show_in_folder], t.open, true);
            if f.primary {
                let _ = std::process::Command::new(if cfg!(windows) { "explorer.exe" } else { "xdg-open" }).arg(&path).spawn();
                close = true;
            }
            match f.secondary {
                Some(1) => {
                    #[cfg(windows)]
                    let _ = std::process::Command::new("explorer.exe").arg(format!("/select,{}", path.display())).spawn();
                    // No portable "select this file" on Linux: open the folder that holds it.
                    #[cfg(not(windows))]
                    if let Some(dir) = path.parent() {
                        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
                    }
                    close = true;
                }
                Some(_) => close = true,
                None => {}
            }
        });
        if close || backdrop {
            return None;
        }
        Some(Dialog::PdfSaved(path))
    }
}

fn row_state(cancelled: bool, closed: bool) -> pdf::RowState {
    if cancelled {
        pdf::RowState::Cancelled
    } else if closed {
        pdf::RowState::Done
    } else {
        pdf::RowState::Open
    }
}

/// One selectable row of the export modal: a radio dot, the label and an optional second line.
/// Returns true when it was clicked.
fn option_row(ui: &mut Ui, p: &Pal, key: &str, selected: bool, label: &str, sub: Option<&str>) -> bool {
    let h = if sub.is_some() { 54.0 } else { 40.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let resp = ui.interact(rect, ui.scope_id().with(("export-option", key)), Sense::click());
    widgets::rec(ui, &format!("export-opt-{key}"), rect);
    let fill = if selected { widgets::selected_fill(p) } else { widgets::hover_fill(ui, resp.id, resp.hovered(), p) };
    let stroke = if selected { Stroke::new(1.5, p.accent) } else { Stroke::new(1.0, p.line) };
    ui.painter().rect(rect, theme::R_CONTROL as f32, fill, stroke, StrokeKind::Inside);
    let c = pos2(rect.left() + 18.0, rect.center().y);
    ui.painter().circle_stroke(c, 7.0, Stroke::new(1.5, if selected { p.accent } else { p.muted }));
    if selected {
        ui.painter().circle_filled(c, 3.5, p.accent);
    }
    let x = rect.left() + 38.0;
    match sub {
        Some(s) => {
            ui.painter().text(pos2(x, rect.center().y - 9.0), Align2::LEFT_CENTER, label, theme::medium(14.0), p.text);
            ui.painter().text(pos2(x, rect.center().y + 10.0), Align2::LEFT_CENTER, s, theme::reg(12.0), p.muted);
        }
        None => {
            ui.painter().text(pos2(x, rect.center().y), Align2::LEFT_CENTER, label, theme::medium(14.0), p.text);
        }
    }
    ui.add_space(6.0);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
