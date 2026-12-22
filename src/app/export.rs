//! "Export PDF": a work report of the completed tasks of a project, the inbox, a day or the Today page.

use super::dialogs::Dialog;
use super::list_view::Scope;
use super::App;
use crate::fmt;
use crate::i18n;
use crate::model::calendar;
use crate::model::report;
use crate::model::{ProfileFilter, Project};
use crate::pdf;
use crate::theme::{self, Pal};
use chrono::{Datelike, NaiveDate};
use super::widgets;
use super::DateTarget;
use crate::theme::Btn;
use eframe::egui::{self, pos2, vec2, Align2, Rect, RichText, Sense, Stroke, StrokeKind, Ui};
use std::path::PathBuf;

/// Grey of the Inbox in the report (it has no colour of its own).
const INBOX_COLOR: u32 = 0x8a8f98;

#[derive(Clone)]
pub enum ExportTarget {
    Scope(Scope),
    Day(NaiveDate),
    /// Tasks completed in `from..=to`; `scope` None is the Today page.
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

    /// Builds the work report for a target (completed tasks only, grouped by project), respecting the active
    /// filters. Also returns a file name stem.
    pub(super) fn pdf_doc(&self, target: &ExportTarget) -> (pdf::Doc, String) {
        let t = self.s();
        let (scope, range, mode) = match target {
            ExportTarget::Scope(s) => (Some(s.clone()), None, ExportMode::Whole),
            ExportTarget::Day(d) => (None, Some((*d, *d)), ExportMode::Range),
            ExportTarget::Period { scope, from, to, mode } => (scope.clone(), Some((*from, *to)), *mode),
        };
        // A list has its own profile; only the Today page follows the profile filter.
        let filter = if scope.is_some() { ProfileFilter::All } else { self.cfg.filter };
        let groups = report::completed(&self.data, range, filter, |x| scope.as_ref().map_or(true, |s| self.scope_matches(s, x)));
        let (name, profile) = match &scope {
            Some(Scope::Project(id)) => {
                let pr: Option<&Project> = self.data.project(id);
                (pr.map(|x| x.name.clone()).unwrap_or_default(), pr.map(|x| self.profile_name(x.profile).to_string()).unwrap_or_default())
            }
            Some(Scope::Inbox(p)) => (t.inbox.to_string(), self.profile_name(*p).to_string()),
            None => (t.pdf_tasks.to_string(), t.pdf_profile.replace("{p}", self.filter_name())),
        };
        let (period, stem) = match (target, mode) {
            (_, ExportMode::Whole) => (name.clone(), None),
            (ExportTarget::Day(d), _) => (fmt::date_long_year(self.lang, *d), Some(d.format("%Y-%m-%d").to_string())),
            (_, ExportMode::Month) => {
                let f = range.map_or(self.today, |r| r.0);
                (fmt::month_title(self.lang, f.year(), f.month()), Some(f.format("%Y-%m").to_string()))
            }
            _ => {
                let (f, e) = range.unwrap_or((self.today, self.today));
                let r = fmt::range_text(self.lang, f, e);
                (if mode == ExportMode::Week { t.pdf_week.replace("{r}", &r) } else { r }, Some(format!("{}_{}", f.format("%Y-%m-%d"), e.format("%Y-%m-%d"))))
            }
        };
        // The year goes into the row dates only when the period (or, for a whole list, the data) spans years.
        let years = match range {
            Some((f, e)) => (f.year(), e.year()),
            None => {
                let ys = groups.iter().flat_map(|g| g.entries.iter().flat_map(|e| std::iter::once(&e.top).chain(e.subs.iter()))).filter_map(|d| d.date).map(|d| d.year());
                (ys.clone().min().unwrap_or(0), ys.max().unwrap_or(0))
            }
        };
        let date = |d: Option<NaiveDate>| d.map_or(String::new(), |d| if years.0 != years.1 { fmt::date_with_year(self.lang, d) } else { fmt::date_short(self.lang, d) });
        let title = |d: &report::Done| if d.times > 1 { format!("{} \u{d7}{}", d.task.title, d.times) } else { d.task.title.clone() };
        let (mut total, mut subs) = (0, 0);
        let mut out = Vec::new();
        for g in &groups {
            let (n, s) = g.counts();
            (total, subs) = (total + n, subs + s);
            let tasks = g
                .entries
                .iter()
                .map(|e| pdf::Task {
                    title: title(&e.top),
                    date: if e.context { String::new() } else { date(e.top.date) },
                    context: e.context,
                    subs: e.subs.iter().map(|s| pdf::Sub { title: title(s), date: date(s.date) }).collect(),
                })
                .collect();
            out.push(pdf::Group {
                color: g.project.map_or(INBOX_COLOR, |p| p.color),
                name: g.project.map_or_else(|| t.inbox.to_string(), |p| p.name.clone()),
                count: i18n::plural(self.lang, n, &t.tasks_plural),
                tasks,
            });
        }
        let summary = if out.len() > 1 { out.iter().map(|g| pdf::SummaryLine { color: g.color, name: g.name.clone(), count: g.count.clone() }).collect() } else { Vec::new() };
        let doc = pdf::Doc {
            title: t.pdf_report.to_string(),
            subtitle: format!("{period} \u{b7} {profile}"),
            generated: t.pdf_generated.replace("{d}", &fmt::date_words(self.lang, self.today)),
            total: t.pdf_completed.replace("{n}", &total.to_string()),
            total_note: if subs > 0 { i18n::plural(self.lang, subs, &t.pdf_subs_plural) } else { String::new() },
            summary,
            groups: out,
            parent_label: t.pdf_parent.to_string(),
            continued: t.pdf_continued.to_string(),
            page_label: t.pdf_page.to_string(),
        };
        let ctx = match &scope {
            Some(Scope::Inbox(p)) => format!("{name} - {}", self.profile_name(*p)),
            _ => name,
        };
        let file = match stem {
            Some(st) => format!("{} - {ctx} - {st}", t.pdf_report_file),
            None => format!("{} - {ctx}", t.pdf_report_file),
        };
        (doc, file)
    }

    pub(super) fn export_pdf(&mut self, ctx: &egui::Context, target: ExportTarget) {
        let (doc, file) = self.pdf_doc(&target);
        if doc.groups.is_empty() {
            let msg = self.s().export_empty.to_string();
            return self.notify(ctx, msg);
        }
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
            if doc.groups.is_empty() {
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
                let _ = std::process::Command::new(if cfg!(windows) { "explorer.exe" } else if cfg!(target_os="macos") { "/usr/bin/open" } else { "xdg-open" }).arg(&path).spawn();
                close = true;
            }
            match f.secondary {
                Some(1) => {
                    #[cfg(windows)]
                    let _ = std::process::Command::new("explorer.exe").arg(format!("/select,{}", path.display())).spawn();
                    // No portable "select this file" on Linux: open the folder that holds it.
                    #[cfg(not(windows))]
                    if let Some(dir) = path.parent() {
                        let _ = std::process::Command::new(if cfg!(target_os="macos") { "/usr/bin/open" } else { "xdg-open" }).arg(dir).spawn();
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
