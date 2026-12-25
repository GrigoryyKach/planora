//! Debug builds only, and only with `PLANORA_DATA_DIR` (a throwaway folder): `PLANORA_SHOT=<file.png>` opens the app
//! the way the other `PLANORA_*` variables ask, takes a screenshot of its own window through egui and quits. No
//! operating-system input is involved, so nothing can reach another program.
//!
//! * `PLANORA_SIZE=900x600`: the window size (the usual minimum is lifted).
//! * `PLANORA_OPEN=<task title>`: opens the task page.
//! * `PLANORA_NAV=<project name>` or `inbox:work` / `inbox:personal`: shows a list.
//! * `PLANORA_TAB=ideas`: the "Ideas" tab of that list.
//! * `PLANORA_TYPE=<text>`: typed into the description (egui events) after `PLANORA_FOCUS_DESC`.
//! * `PLANORA_HOVER=<x>,<y>`: holds the pointer there (egui points).
//! * `PLANORA_FOCUS_DESC=1`: puts the cursor in the description (the format bar shows).
//! * `PLANORA_ZOOM=1.25`: interface scale on top of the system one (to check 125 / 150 %).
//! * `PLANORA_SCROLL=<px>`: scrolls the page text down.
//! * `PLANORA_EXPORT=week|month|range|whole|empty[,picker]`: opens the "Export PDF" modal (`picker`: with the From popup).

use super::*;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static FRAME: AtomicU32 = AtomicU32::new(0);
static SAVED: AtomicBool = AtomicBool::new(false);

impl App {
    pub(super) fn demo_shots(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let (Some(_), Ok(out)) = (std::env::var_os("PLANORA_DATA_DIR"), std::env::var("PLANORA_SHOT")) else { return };
        let f = FRAME.fetch_add(1, Ordering::Relaxed) + 1;
        ctx.request_repaint();
        // The screenshot window is usually not in front; show what a focused window would.
        raw.focused = true;
        raw.events.retain(|e| !matches!(e, egui::Event::WindowFocused(_)));
        if f == 1 {
            if let Some(z) = std::env::var("PLANORA_ZOOM").ok().and_then(|z| z.parse().ok()) {
                ctx.set_zoom_factor(z);
            }
        }
        if f == 2 {
            if let Some((w, h)) = std::env::var("PLANORA_SIZE").ok().and_then(|s| s.split_once('x').map(|(a, b)| (a.parse::<f32>().ok(), b.parse::<f32>().ok()))).and_then(|(a, b)| a.zip(b)) {
                ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(300.0, 300.0)));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, h)));
            }
        }
        if f == 12 {
            if let Ok(name) = std::env::var("PLANORA_NAV") {
                if let Some(id) = self.data.projects.iter().find(|p| p.name == name).map(|p| p.id.clone()) {
                    self.cfg.nav = Nav::Project(id);
                } else if name == "inbox:work" {
                    self.cfg.nav = Nav::Inbox(Profile::Work);
                } else if name == "inbox:personal" {
                    self.cfg.nav = Nav::Inbox(Profile::Personal);
                }
            }
            if std::env::var("PLANORA_TAB").is_ok_and(|t| t == "ideas") {
                self.ideas_tab = true;
            }
            if let Ok(title) = std::env::var("PLANORA_OPEN") {
                if let Some(id) = self.data.tasks.iter().find(|t| t.title == title).map(|t| t.id.clone()) {
                    self.open_editor(&id);
                }
            }
        }
        if f == 16 {
            if let Ok(spec) = std::env::var("PLANORA_EXPORT") {
                use super::export::ExportMode;
                let scope = match &self.cfg.nav {
                    Nav::Project(id) => Some(list_view::Scope::Project(id.clone())),
                    Nav::Inbox(p) => Some(list_view::Scope::Inbox(*p)),
                    _ => None,
                };
                let (mut from, mut to) = calendar::month_range(self.today);
                let (mut mode, mut empty) = (ExportMode::Week, false);
                for tok in spec.split(',') {
                    match tok {
                        "month" => mode = ExportMode::Month,
                        "range" | "picker" => mode = ExportMode::Range,
                        "whole" => mode = ExportMode::Whole,
                        "empty" => {
                            mode = ExportMode::Range;
                            from = NaiveDate::from_ymd_opt(2001, 1, 1).unwrap_or(from);
                            to = NaiveDate::from_ymd_opt(2001, 1, 31).unwrap_or(to);
                            empty = true;
                        }
                        _ => {}
                    }
                }
                self.dialog = Some(Dialog::ExportPdf { scope, mode, from, to, empty });
                if spec.contains("picker") {
                    self.open_picker(DateTarget::ExportFrom, egui::pos2(348.0, ctx.content_rect().center().y + 72.0), Some(from));
                }
            }
        }
        if f == 20 && std::env::var_os("PLANORA_FOCUS_DESC").is_some() {
            if let Some(pg) = &mut self.editor {
                pg.focus_description();
            }
        }
        if f == 25 {
            if let Ok(text) = std::env::var("PLANORA_TYPE") {
                raw.events.push(egui::Event::Text(text));
            }
        }
        if f >= 5 {
            if let Some((x, y)) = std::env::var("PLANORA_HOVER").ok().and_then(|v| v.split_once(',').and_then(|(x, y)| Some((x.parse::<f32>().ok()?, y.parse::<f32>().ok()?)))) {
                raw.events.push(egui::Event::PointerMoved(egui::pos2(x, y)));
            }
        }
        if f == 45 {
            let path = out.clone();
            let ctx2 = ctx.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |image| {
                let mut rgba = Vec::with_capacity(image.pixels.len() * 4);
                for p in &image.pixels {
                    rgba.extend_from_slice(&p.to_srgba_unmultiplied());
                }
                let _ = image::save_buffer(&path, &rgba, image.size[0] as u32, image.size[1] as u32, image::ColorType::Rgba8);
                SAVED.store(true, Ordering::Relaxed);
                ctx2.request_repaint();
            })));
        }
        if SAVED.load(Ordering::Relaxed) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            self.quitting = true;
        }
    }
}
