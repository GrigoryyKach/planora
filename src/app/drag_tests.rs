//! Drives the real window code with synthetic egui events (no OS input): drag by the handle in the list.

use super::*;
use crate::config::SortMode;
use crate::model::{Profile, Task};
use eframe::egui::{pos2, vec2, Event, PointerButton, Pos2, RawInput};
use std::path::Path;

const PID: &str = "proj";

impl App {
    /// An app on a throwaway folder: no tray, no update check, reminders off.
    fn for_test(ctx: &egui::Context, mut cfg: Config, dir: PathBuf, data: Data) -> App {
        theme::set_accent(ACCENT);
        theme::install(ctx, cfg.theme);
        crate::icons::install(ctx);
        ctx.all_styles_mut(|s| s.spacing.interact_size.y = ROW_H);
        cfg.notifications = false;
        cfg.check_updates = false;
        cfg.language = Some("en".into());
        let lang = Lang::En;
        let now = Local::now().naive_local();
        let worker = Worker::start(dir.clone(), dir.join("icon.png"), lang);
        worker.update(&data.tasks, cfg.default_remind, false, lang, true);
        let today = now.date();
        let last_nav = cfg.nav.clone();
        App {
            lang,
            updater: Updater::new("planora", "test/test", "0.0.0"),
            worker,
            tray: None,
            today,
            now,
            cal: (today.year(), today.month()),
            drag: None,
            day_panel: None,
            editor: None,
            selected: None,
            list_drag: None,
            dialog: None,
            picker: None,
            toast: None,
            filter: ListFilter::default(),
            show_archived: false,
            autostart: false,
            settings_msg: None,
            backups: Vec::new(),
            sidebar_drag: None,
            row_rects: Vec::new(),
            #[cfg(debug_assertions)]
            demo_frame: 0,
            editor_rect: None,
            editor_touched: false,
            modal_was_open: false,
            data_dirty: None,
            cfg_dirty: None,
            last_purge: today,
            quitting: false,
            last_nav,
            hide_frames: 0,
            cfg,
            dir,
            data,
        }
    }
}

struct H {
    ctx: egui::Context,
    app: App,
    t: f64,
}

fn tmp(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("planora-drag-{name}-{}", new_id()));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn now() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 12, 7).unwrap().and_hms_opt(9, 0, 0).unwrap()
}

fn task(d: &mut Data, title: &str) -> String {
    let mut t = Task::new(Profile::Work, title, now());
    t.project_id = Some(PID.into());
    t.id = title.to_lowercase();
    let id = t.id.clone();
    d.tasks.push(t);
    id
}

fn project_data() -> Data {
    let mut d = Data::default();
    d.projects.push(Project { id: PID.into(), profile: Profile::Work, name: "Proj".into(), description: String::new(), color: 0x4f6bff, archived: false, created: now() });
    d
}

impl H {
    fn new(data: Data, tweak: impl FnOnce(&mut Config)) -> H {
        let ctx = egui::Context::default();
        let mut cfg = Config::default();
        cfg.nav = Nav::Project(PID.into());
        cfg.expanded = data.tasks.iter().filter_map(|t| t.parent_id.clone()).collect();
        tweak(&mut cfg);
        let app = App::for_test(&ctx, cfg, tmp("app"), data);
        let mut h = H { ctx, app, t: 1.0 };
        h.frames(4);
        h
    }
    fn frame(&mut self, events: Vec<Event>) {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 780.0))),
            time: Some(self.t),
            events,
            ..Default::default()
        };
        self.t += 0.05;
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(raw, |ui| app.draw(ui));
        out.textures_delta.clear();
    }
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame(vec![]);
        }
    }
    fn rect(&self, id: &str) -> Rect {
        self.app.row_rects.iter().find(|r| r.0 == id).unwrap_or_else(|| panic!("no row {id}")).2
    }
    fn grip(&self, id: &str) -> Pos2 {
        let r = self.rect(id);
        pos2(r.left() + 13.0, r.center().y)
    }
    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
    }
    fn press(&mut self, pos: Pos2) {
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![Self::button(pos, true)]);
    }
    fn release(&mut self, pos: Pos2) {
        self.frame(vec![Self::button(pos, false)]);
        self.frames(2);
    }
    /// Moves the held pointer to `to` in steps.
    fn move_to(&mut self, from: Pos2, to: Pos2, steps: usize) {
        for i in 1..=steps {
            let p = from + (to - from) * (i as f32 / steps as f32);
            self.frame(vec![Event::PointerMoved(p)]);
        }
    }
    /// Grabs the handle of `id` and carries it to `to` (button still down).
    fn grab_and_carry(&mut self, id: &str, to: Pos2) -> Pos2 {
        let from = self.grip(id);
        self.press(from);
        self.move_to(from, to, 12);
        self.frames(2);
        from
    }
    fn key_escape(&mut self) {
        self.frame(vec![Event::Key { key: Key::Escape, physical_key: Some(Key::Escape), pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    }
    fn order(&self) -> Vec<String> {
        self.app.data.tasks.iter().map(|t| t.title.clone()).collect()
    }
    /// Pointer y just below the centre of row `id` (so the dragged row lands after it).
    fn below(&self, id: &str) -> Pos2 {
        let r = self.rect(id);
        pos2(r.center().x, r.center().y + 6.0)
    }
    fn above(&self, id: &str) -> Pos2 {
        let r = self.rect(id);
        pos2(r.center().x, r.center().y - 6.0)
    }
}

fn four() -> Data {
    let mut d = project_data();
    for t in ["T1", "T2", "T3", "T4"] {
        task(&mut d, t);
    }
    d
}

#[test]
fn drag_down_by_the_handle_moves_the_task() {
    let mut h = H::new(four(), |_| {});
    let to = h.below("t3");
    h.grab_and_carry("t1", to);
    assert!(h.app.list_drag.is_some(), "the drag must have started");
    h.release(to);
    assert!(h.app.list_drag.is_none());
    assert_eq!(h.order(), ["T2", "T3", "T1", "T4"]);
    assert!(h.app.editor.is_none(), "a drag must not open the task");
}

#[test]
fn drag_up_and_to_the_ends() {
    let mut h = H::new(four(), |_| {});
    let to = h.above("t2");
    h.grab_and_carry("t4", to);
    h.release(to);
    assert_eq!(h.order(), ["T1", "T4", "T2", "T3"]);
    // To the very top.
    let to = h.above("t1");
    h.grab_and_carry("t3", to);
    h.release(to);
    assert_eq!(h.order(), ["T3", "T1", "T4", "T2"]);
    // To the very bottom.
    let last = h.rect("t2");
    let to = pos2(last.center().x, last.bottom() + 20.0);
    h.grab_and_carry("t3", to);
    h.release(to);
    assert_eq!(h.order(), ["T1", "T4", "T2", "T3"]);
    // Dropped where it was: nothing changes.
    let to = h.grip("t4") + vec2(30.0, 0.0);
    h.grab_and_carry("t4", to);
    h.release(to);
    assert_eq!(h.order(), ["T1", "T4", "T2", "T3"]);
}

#[test]
fn a_parent_moves_with_its_expanded_subtasks() {
    let mut d = project_data();
    let p = task(&mut d, "P");
    d.add_subtask(&p, "s1", now());
    d.add_subtask(&p, "s2", now());
    task(&mut d, "T2");
    task(&mut d, "T3");
    let mut h = H::new(d, |_| {});
    assert!(h.app.row_rects.iter().any(|r| r.0 != "p" && r.1.as_deref() == Some("p")), "subtasks are shown");
    let to = h.below("t2");
    h.grab_and_carry("p", to);
    h.release(to);
    assert_eq!(h.order(), ["T2", "P", "s1", "s2", "T3"]);
    // And back up, onto the top: still together.
    let to = h.above("t2");
    h.grab_and_carry("p", to);
    h.release(to);
    assert_eq!(h.order(), ["P", "s1", "s2", "T2", "T3"]);
}

#[test]
fn a_subtask_moves_only_inside_its_parent() {
    let mut d = project_data();
    let p = task(&mut d, "P");
    let s1 = d.add_subtask(&p, "s1", now()).unwrap();
    let s2 = d.add_subtask(&p, "s2", now()).unwrap();
    task(&mut d, "T2");
    let mut h = H::new(d, |_| {});
    // Down below its sibling.
    let to = h.below(&s2);
    h.grab_and_carry(&s1, to);
    h.release(to);
    assert_eq!(h.order(), ["P", "s2", "s1", "T2"]);
    // Far down, past the next task: it stays in its parent.
    let t2 = h.rect("t2");
    let to = pos2(t2.center().x, t2.bottom() + 40.0);
    h.grab_and_carry(&s2, to);
    h.release(to);
    assert_eq!(h.order(), ["P", "s1", "s2", "T2"]);
    assert_eq!(h.app.data.task(&s1).unwrap().parent_id.as_deref(), Some("p"));
}

#[test]
fn escape_cancels_the_drag() {
    let mut h = H::new(four(), |_| {});
    let to = h.below("t3");
    h.grab_and_carry("t1", to);
    assert!(h.app.list_drag.is_some());
    h.key_escape();
    assert!(h.app.list_drag.is_none());
    h.release(to);
    assert_eq!(h.order(), ["T1", "T2", "T3", "T4"]);
    assert!(h.app.editor.is_none());
}

#[test]
fn escape_cancels_a_subtask_drag_in_the_editor_without_closing_it() {
    let mut d = project_data();
    let p = task(&mut d, "P");
    d.add_subtask(&p, "s1", now());
    let mut h = H::new(d, |_| {});
    h.app.open_editor("p");
    h.frames(3);
    h.app.editor.as_mut().unwrap().sub_drag = Some("s1".into());
    h.key_escape();
    assert!(h.app.editor.is_some(), "Esc stops at the drag");
    assert!(h.app.editor.as_ref().unwrap().sub_drag.is_none());
    h.key_escape();
    assert!(h.app.editor.is_none(), "the next Esc closes the editor");
}

#[test]
fn releasing_outside_the_list_cancels() {
    let mut h = H::new(four(), |_| {});
    let to = h.below("t3");
    let from = h.grab_and_carry("t1", to);
    let outside = pos2(100.0, from.y);
    h.frame(vec![Event::PointerMoved(outside)]);
    h.release(outside);
    assert!(h.app.list_drag.is_none());
    assert_eq!(h.order(), ["T1", "T2", "T3", "T4"]);
}

#[test]
fn the_list_scrolls_by_itself_near_the_edge() {
    let mut d = project_data();
    for i in 0..60 {
        task(&mut d, &format!("Task {i:02}"));
    }
    let mut h = H::new(d, |_| {});
    let first_top = h.rect("task 05").top();
    let from = h.grip("task 00");
    h.press(from);
    // Near the bottom edge of the window, then hold for a while.
    let edge = pos2(from.x + 40.0, 770.0);
    h.move_to(from, edge, 12);
    for _ in 0..40 {
        h.frame(vec![Event::PointerMoved(edge)]);
    }
    let moved = first_top - h.rect("task 05").top();
    assert!(moved > 100.0, "the list should have scrolled, moved by {moved}");
    h.release(edge);
    let order = h.order();
    let pos = order.iter().position(|t| t == "Task 00").unwrap();
    assert!(pos > 5, "the task lands far down the list, at {pos}");
    assert_eq!(order.len(), 60);
}

#[test]
fn a_click_on_the_handle_does_not_open_the_task_but_a_click_on_the_title_does() {
    let mut h = H::new(four(), |_| {});
    let g = h.grip("t2");
    h.press(g);
    h.release(g);
    assert!(h.app.editor.is_none());
    assert!(h.app.list_drag.is_none());
    let r = h.rect("t2");
    let title = pos2(r.left() + 120.0, r.center().y);
    h.press(title);
    h.release(title);
    assert!(h.app.editor.is_some(), "the title opens the task");
}

#[test]
fn other_sorts_do_not_reorder_top_level_tasks() {
    let mut h = H::new(four(), |c| c.sort = SortMode::Deadline);
    let to = h.below("t3");
    h.grab_and_carry("t1", to);
    assert!(h.app.list_drag.is_none(), "the handle is dimmed and does nothing");
    h.release(to);
    assert_eq!(h.order(), ["T1", "T2", "T3", "T4"]);
}

#[test]
fn subtasks_can_still_be_reordered_with_another_sort() {
    let mut d = project_data();
    let p = task(&mut d, "P");
    let s1 = d.add_subtask(&p, "s1", now()).unwrap();
    let s2 = d.add_subtask(&p, "s2", now()).unwrap();
    let mut h = H::new(d, |c| c.sort = SortMode::Priority);
    let to = h.below(&s2);
    h.grab_and_carry(&s1, to);
    h.release(to);
    assert_eq!(h.order(), ["P", "s2", "s1"]);
}

#[test]
fn the_new_order_survives_a_restart() {
    let mut h = H::new(four(), |_| {});
    let to = h.below("t3");
    h.grab_and_carry("t1", to);
    h.release(to);
    h.app.flush();
    let dir: &Path = &h.app.dir;
    let (loaded, _) = storage::load(dir, "x");
    let titles: Vec<_> = loaded.tasks.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["T2", "T3", "T1", "T4"]);
    // A second app on the same folder starts with that order.
    let ctx = egui::Context::default();
    let again = App::for_test(&ctx, Config::default(), dir.to_path_buf(), loaded);
    assert_eq!(again.data.tasks[2].title, "T1");
}
