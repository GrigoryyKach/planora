//! The Settings page.

use super::dialogs::{color_swatches, open_folder, Dialog};
use super::widgets;
use super::App;
use crate::config::Nav;
use crate::fmt;
use crate::i18n;
use crate::model::storage;
use crate::model::Profile;
use crate::nimvoro::{self, UpdateState};
use crate::platform;
use crate::support;
use crate::update_ui;
use crate::theme::{self, Btn, Pal};
use eframe::egui::{self, Align, Layout, Margin, RichText, ScrollArea, Ui};

/// A titled group: a section title (24 above, 8 below) over a card.
fn group<R>(ui: &mut Ui, p: &Pal, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(24.0);
    theme::section(ui, title, p);
    ui.add_space(8.0);
    theme::card(p).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui)
    })
    .inner
}

fn switch_row(ui: &mut Ui, p: &Pal, title: &str, hint: &str, value: &mut bool) -> bool {
    let mut changed = false;
    let w = ui.available_width();
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width(w - 56.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(title).font(theme::reg(14.0)).color(p.text));
            if !hint.is_empty() {
                theme::hint(ui, hint, p);
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed = theme::switch(ui, value, p).changed();
        });
    });
    ui.add_space(8.0);
    changed
}

fn combo_row<T: PartialEq + Copy>(ui: &mut Ui, p: &Pal, title: &str, id: &str, current: T, options: &[(T, &str)], width: f32) -> Option<T> {
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(theme::reg(14.0)).color(p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let label = options.iter().find(|o| o.0 == current).map(|o| o.1).unwrap_or("");
            widgets::combo(id, label, width).show_ui(ui, |ui| {
                for (v, name) in options {
                    if ui.selectable_label(*v == current, RichText::new(*name).font(theme::reg(13.5))).clicked() {
                        picked = Some(*v);
                    }
                }
            });
        });
    });
    ui.add_space(8.0);
    picked
}

impl App {
    pub(super) fn settings_view(&mut self, ui: &mut Ui, p: &Pal) {
        let ctx = ui.ctx().clone();
        let t = self.s();
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
          // The column keeps its maximum width and sits in the middle of the main area.
          let avail = ui.available_width();
          let col_w = (avail - 12.0).clamp(300.0, 680.0);
          ui.horizontal_top(|ui| {
            ui.add_space(((avail - col_w) / 2.0).max(0.0));
            ui.vertical(|ui| {
            ui.set_width(col_w);
            ui.label(RichText::new(t.settings).font(theme::medium(24.0)).color(p.text));

            // ── Interface
            group(ui, p, t.group_interface, |ui| {
                // Language and theme use the same labels and values as the shared i18n rows, drawn with the
                // app's dropdown so the arrow is centred like everywhere else.
                let mut lang = self.lang;
                if let Some(l) = combo_row(
                    ui,
                    p,
                    i18n::language_label(self.lang),
                    "language",
                    lang,
                    &i18n::Lang::ALL.iter().map(|l| (*l, l.native_name())).collect::<Vec<_>>(),
                    150.0,
                ) {
                    lang = l;
                    self.lang = lang;
                    self.cfg.language = Some(lang.code().to_string());
                    if let Some(tr) = &self.tray {
                        tr.set_lang(lang);
                    }
                    self.sync_worker();
                    self.touch_cfg(&ctx);
                }
                let theme_opts: Vec<(theme::ThemeMode, &str)> = theme::ThemeMode::ALL.iter().map(|m| (*m, i18n::theme_name(*m, self.lang))).collect();
                if let Some(m) = combo_row(ui, p, i18n::theme_label(self.lang), "theme", self.cfg.theme, &theme_opts, 150.0) {
                    self.cfg.theme = m;
                    theme::apply(&ctx, m);
                    self.touch_cfg(&ctx);
                }
                if self.lang == i18n::Lang::En {
                    let cur = self.cfg.week_starts_sunday;
                    if let Some(v) = combo_row(ui, p, t.week_start, "weekstart", cur, &[(false, t.monday), (true, t.sunday)], 150.0) {
                        self.cfg.week_starts_sunday = v;
                        self.touch_cfg(&ctx);
                    }
                    let cur = self.cfg.time_24h;
                    if let Some(v) = combo_row(ui, p, t.time_format, "timefmt", cur, &[(true, "24-hour"), (false, "12-hour")], 150.0) {
                        self.cfg.time_24h = v;
                        self.sync_worker();
                        self.touch_cfg(&ctx);
                    }
                } else {
                    theme::hint(ui, t.week_fixed_hint, p);
                }
            });

            // ── Behaviour
            group(ui, p, t.group_behaviour, |ui| {
                let mut auto = self.autostart;
                if switch_row(ui, p, if cfg!(windows) { t.autostart } else { t.autostart_os }, t.autostart_hint, &mut auto) {
                    let ok = platform::set_autostart(auto);
                    self.autostart = platform::autostart_enabled();
                    self.settings_msg = if ok && self.autostart == auto { None } else { Some(t.autostart_failed.to_string()) };
                }
                let mut v = self.cfg.close_to_tray;
                if switch_row(ui, p, t.close_to_tray, t.close_to_tray_hint, &mut v) {
                    self.cfg.close_to_tray = v;
                    self.touch_cfg(&ctx);
                }
                let mut v = self.cfg.notifications;
                if switch_row(ui, p, t.notifications, if cfg!(windows) { t.notifications_hint } else { t.notifications_hint_os }, &mut v) {
                    self.cfg.notifications = v;
                    self.sync_worker();
                    self.touch_cfg(&ctx);
                }
                let cur = self.cfg.default_remind;
                let opts: Vec<(u32, String)> = [0u32, 5, 10, 15, 30, 60]
                    .iter()
                    .map(|m| (*m, if *m == 0 { t.remind_at.to_string() } else { t.remind_min.replace("{n}", &m.to_string()) }))
                    .collect();
                let refs: Vec<(u32, &str)> = opts.iter().map(|(m, s)| (*m, s.as_str())).collect();
                if let Some(v) = combo_row(ui, p, t.default_reminder, "defremind", cur, &refs, 150.0) {
                    self.cfg.default_remind = v;
                    self.sync_worker();
                    self.touch_cfg(&ctx);
                }
                if let Some(m) = &self.settings_msg {
                    ui.label(RichText::new(m).font(theme::reg(12.0)).color(p.negative));
                }
            });

            // ── Profiles
            group(ui, p, t.group_profiles, |ui| {
                for profile in Profile::ALL {
                    ui.label(RichText::new(self.profile_name(profile)).font(theme::reg(14.0)).color(p.text));
                    ui.add_space(4.0);
                    let mut c = self.cfg.profile_color(profile);
                    let before = c;
                    color_swatches(ui, &mut c, p);
                    if c != before {
                        match profile {
                            Profile::Personal => self.cfg.personal_color = c,
                            Profile::Work => self.cfg.work_color = c,
                        }
                        self.touch_cfg(&ctx);
                    }
                    ui.add_space(8.0);
                }
            });

            // ── Data
            group(ui, p, t.group_data, |ui| {
                // The Trash: how long deleted tasks wait before they are removed for good.
                let days: Vec<(u32, String)> = crate::model::trash::RETENTION_OPTIONS.iter().map(|d| (*d, t.days_n.replace("{n}", &d.to_string()))).collect();
                let refs: Vec<(u32, &str)> = days.iter().map(|(d, s)| (*d, s.as_str())).collect();
                if let Some(v) = combo_row(ui, p, t.keep_deleted, "trashdays", self.cfg.trash_days, &refs, 150.0) {
                    // Nothing is purged right now: items older than the new limit go at the next cleanup.
                    self.cfg.trash_days = v;
                    self.touch_cfg(&ctx);
                }
                theme::hint(ui, t.keep_deleted_hint, p);
                theme::divider(ui, p);
                ui.label(RichText::new(self.dir.display().to_string()).font(theme::mono(12.0)).color(p.muted));
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if widgets::btn(ui, t.open_data_folder, Btn::Secondary, p).clicked() {
                        open_folder(&self.dir);
                    }
                    if widgets::btn(ui, t.export_json, Btn::Secondary, p).clicked() {
                        self.export_json(&ctx);
                    }
                    if widgets::btn(ui, t.import_json, Btn::Secondary, p).clicked() {
                        self.import_json();
                    }
                });
                theme::divider(ui, p);
                theme::section(ui, t.backups, p);
                ui.add_space(4.0);
                theme::hint(ui, t.backups_hint, p);
                ui.add_space(8.0);
                if self.backups.is_empty() {
                    theme::hint(ui, t.no_backups, p);
                }
                let mut restore = None;
                for (day, path) in self.backups.iter().take(14) {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(fmt::date_long(self.lang, *day)).font(theme::reg(14.0)).color(p.text));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::btn(ui, t.restore, Btn::Small, p).clicked() {
                                restore = Some(path.clone());
                            }
                        });
                    });
                }
                if let Some(path) = restore {
                    self.dialog = Some(Dialog::ConfirmRestore(path));
                }
                if let Some(m) = &self.settings_msg {
                    let _ = m;
                }
            });

            // ── Updates
            let u = nimvoro::strings(self.lang);
            group(ui, p, u.updates, |ui| {
                let mut v = self.cfg.check_updates;
                if switch_row(ui, p, u.check_on_start, u.check_on_start_hint, &mut v) {
                    self.cfg.check_updates = v;
                    self.touch_cfg(&ctx);
                }
                if !update_ui::progress(ui, &self.updater, self.lang, p) {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(self.updater.status_text(self.lang)).font(theme::reg(13.0)).color(p.text2));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if let UpdateState::Available { .. } = self.updater.state() {
                                if widgets::btn(ui, u.update_btn, Btn::Primary, p).clicked() {
                                    let saved = self.flush();
                                    if self.updater.apply_if(saved) {
                                        self.quit(&ctx);
                                    }
                                }
                            }
                            if widgets::btn(ui, u.check_now, Btn::Secondary, p).clicked() {
                                let c = ctx.clone();
                                self.updater.check(move || c.request_repaint());
                            }
                        });
                    });
                }
            });

            // ── Support the author
            ui.add_space(24.0);
            support::support_section(ui, self.lang);

            // ── About
            group(ui, p, t.about, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::hover());
                    widgets::mark_glyph(ui.painter(), rect.center(), p);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new("Planora").font(theme::medium(15.0)).color(p.text));
                        theme::meta(ui, &format!("{} {}", t.version, env!("CARGO_PKG_VERSION")), p);
                    });
                });
                ui.add_space(8.0);
                if widgets::btn(ui, crate::REPO_URL, Btn::Link, p).clicked() {
                    ctx.open_url(egui::OpenUrl::new_tab(crate::REPO_URL));
                }
            });
            ui.add_space(24.0);
            });
          });
        });
        if self.cfg.nav != Nav::Settings {
            self.settings_msg = None;
        }
    }

    fn export_json(&mut self, ctx: &egui::Context) {
        let t = self.s();
        let name = format!("planora-{}.json", self.today.format("%Y-%m-%d"));
        if let Some(path) = rfd::FileDialog::new().set_file_name(name).add_filter("JSON", &["json"]).save_file() {
            let ok = serde_json::to_vec_pretty(&self.data).ok().is_some_and(|json| storage::write_atomic(&path, &json).is_ok());
            self.notify(ctx, if ok { t.exported.to_string() } else { t.export_failed.to_string() });
        }
    }

    fn import_json(&mut self) {
        let t = self.s();
        if let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
            match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| storage::parse(&s)) {
                Ok(data) => {
                    self.settings_msg = None;
                    self.dialog = Some(Dialog::ConfirmImport(Box::new(data)));
                }
                Err(_) => self.settings_msg = Some(t.import_failed.to_string()),
            }
        }
    }
}
