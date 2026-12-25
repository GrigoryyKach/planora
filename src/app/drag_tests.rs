//! Drives the real window code with synthetic egui events (no OS input): drag by the handle in the list.

use super::*;
use crate::config::SortMode;
use crate::lucide::Icon;
use crate::model::{Profile, RecKind, Recurrence, Task};
use eframe::egui::{pos2, vec2, Event, PointerButton, Pos2, RawInput};
use std::path::Path;

const PID: &str = "proj";

impl App {
    /// An app on a throwaway folder: no tray, no update check, reminders off.
    fn for_test(ctx: &egui::Context, mut cfg: Config, dir: PathBuf, data: Data) -> App {
        theme::set_accent(ACCENT);
        theme::install(ctx, cfg.theme);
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
            ideas_tab: false,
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
            text_focused: false,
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
    size: egui::Vec2,
    /// What egui was asked to do outside the window (clipboard, browser).
    commands: Vec<egui::OutputCommand>,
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
        let mut h = H { ctx, app, t: 1.0, size: vec2(1100.0, 780.0), commands: Vec::new() };
        h.frames(4);
        h
    }
    fn frame(&mut self, events: Vec<Event>) {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.t),
            events,
            ..Default::default()
        };
        self.t += 0.05;
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(raw, |ui| app.draw(ui));
        out.textures_delta.clear();
        self.commands.append(&mut out.platform_output.commands);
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

// ───────────────────────── the task page ─────────────────────────

fn with_parent() -> Data {
    let mut d = project_data();
    let p = task(&mut d, "P");
    d.add_subtask(&p, "s1", now());
    d
}

/// The id of the subtask `with_parent` made.
fn sub_id(h: &H) -> String {
    h.app.data.tasks.iter().find(|t| t.parent_id.is_some()).unwrap().id.clone()
}

fn open_id(h: &H) -> Option<String> {
    h.app.editor.as_ref().map(|e| e.id.clone())
}

#[test]
fn a_task_opens_as_a_page_over_the_list_and_a_click_outside_does_not_close_it() {
    let mut h = H::new(four(), |_| {});
    let r = h.rect("t2");
    let title = pos2(r.left() + 120.0, r.center().y);
    h.press(title);
    h.release(title);
    assert_eq!(open_id(&h).as_deref(), Some("t2"));
    // The list is gone from under the page.
    h.frames(3);
    let nav_before = h.app.cfg.nav.clone();
    let blank = pos2(700.0, 700.0);
    h.press(blank);
    h.release(blank);
    assert_eq!(open_id(&h).as_deref(), Some("t2"), "a click on empty space keeps the page");
    assert_eq!(h.app.cfg.nav, nav_before, "the sidebar keeps its choice");
}

#[test]
fn back_goes_to_the_parent_and_then_to_the_list() {
    let mut h = H::new(with_parent(), |_| {});
    h.app.open_editor("p");
    h.frames(3);
    let sub = sub_id(&h);
    h.app.open_editor(&sub);
    h.frames(3);
    assert_eq!(open_id(&h), Some(sub));
    assert_eq!(h.app.editor.as_ref().unwrap().history, ["p"]);
    h.app.page_back(&h.ctx.clone());
    h.frames(3);
    assert_eq!(open_id(&h).as_deref(), Some("p"));
    h.app.page_back(&h.ctx.clone());
    h.frames(3);
    assert!(h.app.editor.is_none(), "the list again");
}

#[test]
fn alt_left_goes_back() {
    let mut h = H::new(with_parent(), |_| {});
    h.app.open_editor("p");
    let sub = sub_id(&h);
    h.app.open_editor(&sub);
    h.frames(3);
    let mods = Modifiers::ALT;
    h.frame(vec![Event::Key { key: Key::ArrowLeft, physical_key: Some(Key::ArrowLeft), pressed: true, repeat: false, modifiers: mods }]);
    h.frames(3);
    assert_eq!(open_id(&h).as_deref(), Some("p"));
}

#[test]
fn escape_first_leaves_the_text_field_and_then_closes_the_page() {
    let mut d = project_data();
    let mut t = Task::new(Profile::Work, "", now());
    t.id = "blank".into();
    t.project_id = Some(PID.into());
    d.tasks.push(t);
    let mut h = H::new(d, |_| {});
    h.app.open_editor("blank");
    h.frames(4);
    assert!(h.ctx.memory(|m| m.focused()).is_some(), "the empty title has the cursor");
    h.key_escape();
    h.frames(2);
    assert!(h.app.editor.is_some(), "the first Esc only leaves the field");
    assert!(h.ctx.memory(|m| m.focused()).is_none());
    h.key_escape();
    h.frames(2);
    assert!(h.app.editor.is_none(), "the second one closes the page");
}

#[test]
fn a_sidebar_click_leaves_the_page_even_on_the_item_that_is_already_chosen() {
    let mut h = H::new(four(), |_| {});
    h.app.open_editor("t1");
    h.frames(3);
    let ctx = h.ctx.clone();
    let nav = h.app.cfg.nav.clone();
    h.app.go(&ctx, nav);
    assert!(h.app.editor.is_none());
}

#[test]
fn deleting_the_open_task_closes_the_page_without_a_panic() {
    let mut h = H::new(with_parent(), |_| {});
    let sub = sub_id(&h);
    h.app.open_editor(&sub);
    h.frames(3);
    h.app.data.tasks.clear();
    h.frames(3);
    assert!(h.app.editor.is_none());
    let ctx = h.ctx.clone();
    h.app.open_editor("p");
    h.app.delete_task(&ctx, "p");
    h.frames(2);
    assert!(h.app.editor.is_none());
}

#[test]
fn the_page_lays_out_at_the_smallest_window_and_at_a_big_one() {
    for size in [vec2(900.0, 600.0), vec2(1120.0, 660.0), vec2(1400.0, 900.0)] {
        let mut h = H::new(with_parent(), |_| {});
        h.size = size;
        h.app.open_editor("p");
        h.frames(4);
        assert!(h.app.editor.is_some(), "{size:?}");
        let sub = sub_id(&h);
        h.app.open_editor(&sub);
        h.frames(4);
        assert!(h.app.editor.is_some(), "{size:?}");
    }
}

#[test]
fn the_page_does_not_change_a_plain_description() {
    let mut d = project_data();
    let id = task(&mut d, "Plain");
    d.task_mut(&id).unwrap().description = "old note\nsecond line\n\n\nodd spacing".into();
    let mut h = H::new(d, |_| {});
    h.app.open_editor("plain");
    h.frames(6);
    h.app.close_page();
    assert_eq!(h.app.data.task("plain").unwrap().description, "old note\nsecond line\n\n\nodd spacing");
}

#[test]
fn leaving_the_page_deletes_pictures_nothing_refers_to() {
    let mut d = project_data();
    let id = task(&mut d, "Pics");
    d.task_mut(&id).unwrap().description = "![](attachments/pics/keep.png)".into();
    let mut h = H::new(d, |_| {});
    let folder = h.app.dir.join("attachments").join("pics");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("keep.png"), b"x").unwrap();
    std::fs::write(folder.join("loose.png"), b"x").unwrap();
    h.app.open_editor("pics");
    h.frames(3);
    h.app.close_page();
    assert!(folder.join("keep.png").exists());
    assert!(!folder.join("loose.png").exists());
}

/// Centres of the "to do" status circles on screen, top to bottom (one frame, so the screen is as it is now).
fn todo_circles(h: &mut H) -> Vec<Pos2> {
    let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, h.size)), time: Some(h.t), ..Default::default() };
    h.t += 0.05;
    let app = &mut h.app;
    let out = h.ctx.run_ui(raw, |ui| app.draw(ui));
    let glyph = Icon::Circle.glyph().to_string();
    let mut v: Vec<Pos2> = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::epaint::Shape::Text(t) if t.galley.text() == glyph => Some(t.pos + t.galley.rect.center().to_vec2()),
            _ => None,
        })
        .collect();
    v.sort_by(|a, b| a.y.total_cmp(&b.y));
    v
}

#[test]
fn a_recurring_task_in_today_and_coming_up_keeps_its_circles_apart() {
    let mut d = project_data();
    let id = task(&mut d, "Stand-up");
    let t = d.task_mut(&id).unwrap();
    t.scheduled = Some(Local::now().date_naive());
    t.recurrence = Some(Recurrence { kind: RecKind::Daily, interval: 1, until: None });
    let mut h = H::new(d, |c| c.nav = Nav::Today);
    let today = h.app.today;
    let circles = todo_circles(&mut h);
    assert!(circles.len() >= 2, "today row and the first coming-up row");
    // The second circle belongs to tomorrow's row, which is also the first row of its list.
    h.press(circles[1]);
    h.release(circles[1]);
    assert_eq!(h.app.data.task(&id).unwrap().done_dates, [today + chrono::Duration::days(1)]);
}

// ───────────────────────── Export PDF modal ─────────────────────────

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

impl H {
    /// Centre of a widget recorded with `widgets::rec`, if it was drawn last frame.
    fn seen(&self, name: &str) -> Option<Pos2> {
        // Only what the last pass drew (older records are stale).
        let last = self.ctx.cumulative_pass_nr();
        self.ctx.data(|d| d.get_temp::<(Rect, u64)>(egui::Id::unique(("test-rect", name.to_string())))).filter(|(_, n)| *n + 1 >= last).map(|(r, _)| r.center())
    }
    fn click_on(&mut self, name: &str) {
        let pos = self.seen(name).unwrap_or_else(|| panic!("no widget {name}"));
        self.press(pos);
        self.release(pos);
        self.frames(2);
    }
    fn export(&self) -> (Option<super::export::ExportMode>, NaiveDate, NaiveDate, bool) {
        match &self.app.dialog {
            Some(Dialog::ExportPdf { mode, from, to, empty, .. }) => (Some(*mode), *from, *to, *empty),
            _ => (None, day(2000, 1, 1), day(2000, 1, 1), false),
        }
    }
}

fn export_data() -> Data {
    let mut d = project_data();
    d.projects.push(Project { id: "alpha".into(), profile: Profile::Work, name: "Alpha".into(), description: String::new(), color: 0x22aa66, archived: true, created: now() });
    let mut add = |title: &str, project: Option<&str>, parent: Option<&str>, done: Option<NaiveDate>| -> String {
        let mut t = Task::new(Profile::Work, title, now());
        t.project_id = project.map(Into::into);
        t.parent_id = parent.map(Into::into);
        if let Some(day) = done {
            t.set_status(crate::model::Status::Done, day.and_hms_opt(10, 0, 0).unwrap());
        }
        let id = t.id.clone();
        d.tasks.push(t);
        id
    };
    let (p, a) = (Some(PID), Some("alpha"));
    add("Done14", p, None, Some(day(2026, 12, 14)));
    add("Done20", p, None, Some(day(2026, 12, 20)));
    add("Done13", p, None, Some(day(2026, 12, 13)));
    add("Done21", p, None, Some(day(2026, 12, 21)));
    add("OpenTask", p, None, None);
    add("Old", p, None, Some(day(2016, 3, 3)));
    let parent = add("Parent", p, None, Some(day(2026, 12, 15)));
    add("SubIn", p, Some(&parent), Some(day(2026, 12, 16)));
    add("SubOut", p, Some(&parent), Some(day(2026, 12, 25)));
    let open = add("OpenParent", p, None, None);
    add("CtxSub", p, Some(&open), Some(day(2026, 12, 18)));
    add("AlphaDone", a, None, Some(day(2026, 12, 19)));
    // An Inbox task of the same profile: only the Inbox export (and Today) has it.
    add("InboxDone", None, None, Some(day(2026, 12, 16)));
    d
}

fn export_harness(nav: Nav) -> H {
    let mut h = H::new(export_data(), |c| c.nav = nav);
    h.app.today = day(2026, 12, 17);
    h.frames(2);
    h
}

#[test]
fn header_button_opens_the_modal_without_a_file_dialog() {
    let mut h = export_harness(Nav::Project(PID.into()));
    assert!(h.app.dialog.is_none());
    h.click_on("export-pdf-header");
    let (mode, from, to, empty) = h.export();
    assert_eq!(mode, Some(super::export::ExportMode::Week), "This week is the default");
    assert_eq!((from, to, empty), (day(2026, 12, 1), day(2026, 12, 31), false));
    // The modal is on screen: every option row and both footer buttons were drawn.
    for n in ["export-opt-week", "export-opt-month", "export-opt-range", "export-opt-whole", "footer-primary-Export", "footer-secondary-Cancel"] {
        assert!(h.seen(n).is_some(), "{n} missing");
    }
}

#[test]
fn each_option_row_selects_only_itself() {
    use super::export::ExportMode::*;
    let mut h = export_harness(Nav::Project(PID.into()));
    h.click_on("export-pdf-header");
    for (name, want) in [("month", Month), ("range", Range), ("whole", Whole), ("week", Week), ("range", Range), ("month", Month)] {
        h.click_on(&format!("export-opt-{name}"));
        assert_eq!(h.export().0, Some(want), "after clicking {name}");
    }
    // The From / To fields exist only while "Date range" is selected.
    assert!(h.seen("export-from").is_none());
    h.click_on("export-opt-range");
    assert!(h.seen("export-from").is_some() && h.seen("export-to").is_some());
}

#[test]
fn whole_project_row_is_only_on_a_list() {
    let mut h = export_harness(Nav::Today);
    h.click_on("export-pdf-header");
    assert!(h.export().0.is_some());
    assert!(h.seen("export-opt-week").is_some() && h.seen("export-opt-range").is_some());
    assert!(h.seen("export-opt-whole").is_none());
}

#[test]
fn from_and_to_open_the_popup_with_their_target_and_arrows_change_their_own_value() {
    let mut h = export_harness(Nav::Project(PID.into()));
    h.click_on("export-pdf-header");
    h.click_on("export-opt-range");
    h.click_on("export-from");
    assert_eq!(h.app.picker.as_ref().map(|p| p.target.clone()), Some(DateTarget::ExportFrom));
    // The popup shows no Clear for a range end; arrows: month only moves the month, year only the year.
    assert_eq!(h.app.picker.as_ref().unwrap().month, (2026, 12));
    h.click_on("pk-month-prev");
    assert_eq!(h.app.picker.as_ref().unwrap().month, (2026, 11));
    h.click_on("pk-year-prev");
    assert_eq!(h.app.picker.as_ref().unwrap().month, (2025, 11));
    h.click_on("pk-year-next");
    h.click_on("pk-year-next");
    assert_eq!(h.app.picker.as_ref().unwrap().month, (2027, 11));
    h.click_on("pk-month-next");
    assert_eq!(h.app.picker.as_ref().unwrap().month, (2027, 12));
    assert!(h.app.dialog.is_some(), "the arrows must not close the modal");
    // Ten years back is ten clicks.
    for _ in 0..11 {
        h.click_on("pk-year-prev");
    }
    assert_eq!(h.app.picker.as_ref().unwrap().month, (2016, 12));
    // A day sets From and keeps the modal open; To follows only when From would pass it.
    h.click_on("pk-day-2016-12-10");
    assert!(h.app.picker.is_none());
    assert_eq!(h.export(), (Some(super::export::ExportMode::Range), day(2016, 12, 10), day(2026, 12, 31), false));
    h.click_on("export-to");
    assert_eq!(h.app.picker.as_ref().map(|p| p.target.clone()), Some(DateTarget::ExportTo));
    for _ in 0..11 {
        h.click_on("pk-year-prev");
    }
    h.click_on("pk-day-2015-12-20");
    assert_eq!(h.export(), (Some(super::export::ExportMode::Range), day(2015, 12, 20), day(2015, 12, 20), false));
    h.click_on("export-from");
    h.click_on("pk-year-next");
    h.click_on("pk-day-2016-12-05");
    assert_eq!(h.export(), (Some(super::export::ExportMode::Range), day(2016, 12, 5), day(2016, 12, 5), false));
}

#[test]
fn cancel_closes_and_an_empty_period_keeps_the_modal_open() {
    let mut h = export_harness(Nav::Project(PID.into()));
    h.click_on("export-pdf-header");
    h.click_on("footer-secondary-Cancel");
    assert!(h.app.dialog.is_none());
    // A period without any dated task: no file dialog, the modal stays and says so.
    h.click_on("export-pdf-header");
    h.click_on("export-opt-range");
    h.click_on("export-from");
    for _ in 0..11 {
        h.click_on("pk-year-prev");
    }
    h.click_on("pk-day-2015-12-20");
    h.click_on("export-to");
    for _ in 0..11 {
        h.click_on("pk-year-prev");
    }
    h.click_on("pk-day-2015-12-25");
    h.click_on("footer-primary-Export");
    assert_eq!(h.export().0, Some(super::export::ExportMode::Range));
    assert!(h.export().3, "the empty-period line must show");
    assert!(!matches!(h.app.dialog, Some(Dialog::PdfSaved(_))));
    // Changing the selection clears the line.
    h.click_on("export-opt-month");
    assert!(!h.export().3);
}

/// Every task and subtask title of the report in order; groups as "# name", subtasks with "- ".
fn titles(doc: &crate::pdf::Doc) -> Vec<String> {
    let mut v = Vec::new();
    for g in &doc.groups {
        v.push(format!("# {}", g.name));
        for t in &g.tasks {
            v.push(if t.context { format!("{} (context)", t.title) } else { t.title.clone() });
            v.extend(t.subs.iter().map(|s| format!("- {}", s.title)));
        }
    }
    v
}

#[test]
fn report_lists_completed_tasks_by_project_and_limits_them_to_the_context() {
    let h = export_harness(Nav::Project(PID.into()));
    let week = super::export::ExportTarget::Period { scope: Some(super::list_view::Scope::Project(PID.into())), from: day(2026, 12, 14), to: day(2026, 12, 20), mode: super::export::ExportMode::Week };
    let (doc, file) = h.app.pdf_doc(&week);
    assert_eq!(titles(&doc), ["# Proj", "Done14", "Parent", "- SubIn", "OpenParent (context)", "- CtxSub", "Done20"]);
    assert_eq!((doc.title.as_str(), doc.subtitle.as_str()), ("Work report", "Week: Dec 14 \u{2013} Dec 20, 2026 \u{b7} Work"));
    assert_eq!((doc.total.as_str(), doc.total_note.as_str()), ("Completed tasks: 5", "including 2 subtasks"));
    assert!(doc.summary.is_empty(), "one project has no per-project list");
    assert_eq!(file, "Report - Proj - 2026-12-14_2026-12-20");
    // Dates: no year inside one year, nothing on the context row.
    let g = &doc.groups[0];
    assert_eq!((g.tasks[0].date.as_str(), g.tasks[2].date.as_str(), g.tasks[1].subs[0].date.as_str()), ("Dec 14", "", "Dec 16"));
    // The Inbox has only its own task.
    let inbox = super::export::ExportTarget::Period { scope: Some(super::list_view::Scope::Inbox(Profile::Work)), from: day(2026, 12, 14), to: day(2026, 12, 20), mode: super::export::ExportMode::Week };
    let (doc, file) = h.app.pdf_doc(&inbox);
    assert_eq!(titles(&doc), ["# Inbox", "InboxDone"]);
    assert_eq!(file, "Report - Inbox - Work - 2026-12-14_2026-12-20");
    // Today: every project A-Z (the archived one too), the Inbox last, counts in the summary.
    let today = super::export::ExportTarget::Period { scope: None, from: day(2026, 12, 1), to: day(2026, 12, 31), mode: super::export::ExportMode::Month };
    let (doc, file) = h.app.pdf_doc(&today);
    assert_eq!(doc.groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Alpha", "Proj", "Inbox"]);
    assert_eq!(doc.summary.iter().map(|s| s.count.as_str()).collect::<Vec<_>>(), ["1 task", "8 tasks", "1 task"]);
    assert_eq!((doc.subtitle.as_str(), file.as_str(), doc.total.as_str()), ("December 2026 \u{b7} Profile: All", "Report - Tasks - 2026-12", "Completed tasks: 10"));
    // The whole list has every Done task, whatever the date, and the file has no period.
    let whole = super::export::ExportTarget::Scope(super::list_view::Scope::Project(PID.into()));
    let (doc, file) = h.app.pdf_doc(&whole);
    assert_eq!(titles(&doc)[1..3], ["Old", "Done13"]);
    assert_eq!((doc.subtitle.as_str(), file.as_str()), ("Proj \u{b7} Work", "Report - Proj"));
    // The old task has a year because the list spans years; a single day uses the same report.
    assert_eq!(doc.groups[0].tasks[0].date, "Mar 3, 2016");
    let one = super::export::ExportTarget::Day(day(2026, 12, 16));
    let (doc, file) = h.app.pdf_doc(&one);
    assert_eq!(titles(&doc), ["# Proj", "Parent (context)", "- SubIn", "# Inbox", "InboxDone"]);
    assert_eq!((doc.subtitle.as_str(), file.as_str()), ("Wednesday, December 16, 2026 \u{b7} Profile: All", "Report - Tasks - 2026-12-16"));
    // An empty period gives no groups (nothing is saved).
    let none = super::export::ExportTarget::Period { scope: None, from: day(2001, 1, 1), to: day(2001, 1, 31), mode: super::export::ExportMode::Range };
    assert!(h.app.pdf_doc(&none).0.groups.is_empty());
}

// ───────────────────────── tabs and ideas ─────────────────────────

/// A task "T1", and ideas "I1" (with the subtask "i1a") and "I2".
fn mixed() -> Data {
    let mut d = project_data();
    task(&mut d, "T1");
    for name in ["I1", "I2"] {
        let id = task(&mut d, name);
        d.task_mut(&id).unwrap().idea = true;
    }
    d.add_subtask("i1", "i1a", now());
    d
}

fn shown(h: &H) -> Vec<String> {
    h.app.row_rects.iter().map(|r| h.app.data.task(&r.0).unwrap().title.clone()).collect()
}

impl H {
    fn key(&mut self, key: Key, mods: Modifiers) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: mods }]);
        }
        self.frames(2);
    }
    fn text(&mut self, s: &str) {
        self.frame(vec![Event::Text(s.into())]);
        self.frames(2);
    }
    fn right_click(&mut self, pos: Pos2) {
        let button = |pressed| Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
        self.frames(3);
    }
    fn menu_of(&mut self, id: &str) {
        let r = self.rect(id);
        self.right_click(pos2(r.left() + 200.0, r.center().y));
    }
}

#[test]
fn each_tab_shows_its_own_rows() {
    let mut h = H::new(mixed(), |_| {});
    assert_eq!(shown(&h), ["T1"]);
    h.click_on("list-tab-1");
    assert!(h.app.ideas_tab);
    assert_eq!(shown(&h), ["I1", "i1a", "I2"]);
    assert!(h.seen("export-pdf-header").is_none(), "no PDF export for ideas");
    h.click_on("list-tab-0");
    assert!(!h.app.ideas_tab);
    assert_eq!(shown(&h), ["T1"]);
    assert!(h.seen("export-pdf-header").is_some());
    // Another section starts on "Tasks".
    h.click_on("list-tab-1");
    let ctx = h.ctx.clone();
    h.app.go(&ctx, Nav::Inbox(Profile::Work));
    assert!(!h.app.ideas_tab);
    // The Inbox has the tabs too, also without project cards.
    h.app.data.projects.clear();
    h.frames(3);
    h.click_on("list-tab-1");
    assert!(h.app.ideas_tab);
}

#[test]
fn switching_tabs_resets_filters_and_the_selected_row() {
    let mut h = H::new(mixed(), |_| {});
    h.app.open_editor("t1");
    h.frames(2);
    h.app.close_page();
    h.app.filter.text = "T".into();
    h.frames(2);
    assert_eq!(h.app.selected.as_deref(), Some("t1"));
    h.click_on("list-tab-1");
    assert!(h.app.filter.text.is_empty() && h.app.selected.is_none());
    h.key(Key::Delete, Modifiers::NONE);
    assert!(h.app.dialog.is_none(), "Delete removes nothing after the tab changed");
    // An idea opened by search does not stay a target of Delete on the "Tasks" tab.
    h.click_on("list-tab-0");
    h.app.open_editor("i1");
    h.frames(2);
    h.app.close_page();
    h.frames(2);
    h.key(Key::Delete, Modifiers::NONE);
    assert!(h.app.dialog.is_none());
}

#[test]
fn adding_and_ctrl_n_follow_the_tab() {
    for ideas in [false, true] {
        let mut h = H::new(mixed(), |_| {});
        if ideas {
            h.click_on("list-tab-1");
        }
        h.key(Key::N, Modifiers::COMMAND);
        assert!(matches!(h.app.dialog, Some(Dialog::QuickAdd { idea, .. }) if idea == ideas));
        h.text("From dialog");
        h.key(Key::Enter, Modifiers::NONE);
        let t = h.app.data.tasks.last().unwrap();
        assert_eq!((t.title.as_str(), t.idea), ("From dialog", ideas));
        // The row above the list.
        h.click_on("inline-add");
        h.text("From row");
        h.key(Key::Enter, Modifiers::NONE);
        let t = h.app.data.tasks.last().unwrap();
        assert_eq!((t.title.as_str(), t.idea), ("From row", ideas));
    }
}

#[test]
fn the_row_menu_converts_a_task_and_back() {
    let mut h = H::new(mixed(), |_| {});
    h.menu_of("t1");
    h.click_on("menu-kind");
    assert!(h.app.data.task("t1").unwrap().idea);
    assert!(h.app.data.task("i1").unwrap().idea, "only the chosen one");
    assert!(h.app.toast.is_some() && shown(&h).is_empty());
    h.click_on("list-tab-1");
    h.menu_of("i1");
    h.click_on("menu-kind");
    assert!(!h.app.data.task("i1").unwrap().idea);
    assert!(h.app.data.subtasks_of("i1").iter().all(|s| !s.idea));
    assert!(h.app.data.task("i2").unwrap().idea);
}

#[test]
fn a_subtask_of_an_idea_becomes_a_separate_idea() {
    let mut h = H::new(mixed(), |_| {});
    h.click_on("list-tab-1");
    let sub = h.app.data.subtasks_of("i1")[0].id.clone();
    h.menu_of(&sub);
    assert!(h.seen("menu-kind").is_none(), "a subtask cannot change its kind");
    h.click_on("menu-own");
    let s = h.app.data.task(&sub).unwrap();
    assert!(s.idea && s.parent_id.is_none());
}

#[test]
fn the_page_menu_converts_an_idea_into_a_task() {
    let mut h = H::new(mixed(), |_| {});
    h.app.open_editor("i1");
    h.frames(3);
    h.click_on("page-more");
    h.click_on("page-kind");
    assert!(!h.app.data.task("i1").unwrap().idea);
    assert!(h.app.data.subtasks_of("i1").iter().all(|s| !s.idea));
    assert!(h.app.data.task("i2").unwrap().idea);
}

// ───────────────────────── mentions ─────────────────────────

/// "Home" with an empty description, and three tasks to mention.
fn mentionable(description: &str) -> Data {
    let mut d = project_data();
    for t in ["Home", "Alpha", "Alpine", "Beta"] {
        task(&mut d, t);
    }
    d.task_mut("home").unwrap().description = description.into();
    d
}

/// Opens "Home" with the cursor at the start of its description.
fn write(description: &str) -> H {
    let mut h = H::new(mentionable(description), |_| {});
    h.app.open_editor("home");
    h.frames(3);
    h.app.editor.as_mut().unwrap().focus_description();
    h.frames(3);
    h
}

impl H {
    fn desc(&self) -> String {
        self.app.data.task("home").unwrap().description.clone()
    }
    fn listed(&self) -> Vec<&'static str> {
        ["alpha", "alpine", "beta", "home"].into_iter().filter(|id| self.seen(&format!("mention-row-{id}")).is_some()).collect()
    }
    fn tap(&mut self, key: Key) {
        self.key(key, Modifiers::NONE);
    }
    fn click_at(&mut self, pos: Pos2) {
        self.press(pos);
        self.release(pos);
        self.frames(3);
    }
}

#[test]
fn typing_at_shows_the_list_and_enter_tab_and_arrows_pick() {
    for (keys, want) in [(vec![Key::Enter], "alpha"), (vec![Key::Tab], "alpha"), (vec![Key::ArrowDown, Key::Enter], "alpine"), (vec![Key::ArrowUp, Key::Enter], "alpine")] {
        let mut h = write("");
        h.text("see @al");
        assert_eq!(h.listed(), ["alpha", "alpine"], "never the open task");
        for k in keys {
            h.tap(k);
        }
        let title = h.app.data.task(want).unwrap().title.clone();
        assert_eq!(h.desc(), format!("see [@{title}](task:{want}) "));
        assert!(h.listed().is_empty());
        h.text("end");
        assert_eq!(h.desc(), format!("see [@{title}](task:{want}) end"), "the cursor is after the space");
    }
}

#[test]
fn a_click_on_a_row_inserts_that_task_and_keeps_typing() {
    for id in ["alpha", "alpine", "beta"] {
        let mut h = write("");
        h.text("@");
        assert_eq!(h.listed(), ["alpha", "alpine", "beta"]);
        h.click_on(&format!("mention-row-{id}"));
        h.frames(3);
        let title = h.app.data.task(id).unwrap().title.clone();
        assert_eq!(h.desc(), format!("[@{title}](task:{id}) "));
        assert_eq!(open_id(&h).as_deref(), Some("home"));
        h.text("x");
        assert_eq!(h.desc(), format!("[@{title}](task:{id}) x"));
    }
}

#[test]
fn escape_closes_only_the_list_and_the_cursor_stays() {
    let mut h = write("");
    h.text("@al");
    h.key_escape();
    h.frames(3);
    assert!(h.app.editor.is_some() && h.listed().is_empty());
    h.text("p");
    assert_eq!(h.desc(), "@alp", "the cursor is still in the field");
    assert!(h.listed().is_empty(), "this @ stays closed");
    h.text(" @be");
    assert_eq!(h.listed(), ["beta"], "another @ opens the list again");
}

#[test]
fn old_text_and_mail_addresses_open_no_list() {
    let mut h = write("@al");
    assert!(h.listed().is_empty());
    h.tap(Key::End);
    assert!(h.listed().is_empty(), "only typing opens it");
    h.text(" name@al");
    assert!(h.listed().is_empty());
}

const MENTION: &str = "ab [@Alpha](task:alpha) cd";

#[test]
fn the_cursor_never_stops_inside_a_mention() {
    // Right from the start: a, b, space, the mention as one step, space.
    for (steps, want) in [(3, "ab X[@Alpha](task:alpha) cd"), (4, "ab [@Alpha](task:alpha)X cd"), (5, "ab [@Alpha](task:alpha) Xcd")] {
        let mut h = write(MENTION);
        for _ in 0..steps {
            h.tap(Key::ArrowRight);
        }
        h.text("X");
        assert_eq!(h.desc(), want, "{steps} to the right");
    }
    // Left from the end.
    let mut h = write(MENTION);
    h.tap(Key::End);
    for _ in 0..4 {
        h.tap(Key::ArrowLeft);
    }
    h.text("X");
    assert_eq!(h.desc(), "ab X[@Alpha](task:alpha) cd");
    // A selection takes the whole mention.
    let mut h = write(MENTION);
    for _ in 0..3 {
        h.tap(Key::ArrowRight);
    }
    h.key(Key::ArrowRight, Modifiers::SHIFT);
    h.text("X");
    assert_eq!(h.desc(), "ab X cd");
}

#[test]
fn backspace_and_delete_remove_a_mention_whole() {
    for (right, key, mods, want) in [
        (4, Key::Backspace, Modifiers::NONE, "ab  cd"),
        (3, Key::Delete, Modifiers::NONE, "ab  cd"),
        (4, Key::Backspace, Modifiers::COMMAND, "ab  cd"),
        (3, Key::Delete, Modifiers::COMMAND, "ab  cd"),
        (5, Key::Backspace, Modifiers::COMMAND, "ab cd"),
    ] {
        let mut h = write(MENTION);
        for _ in 0..right {
            h.tap(Key::ArrowRight);
        }
        h.key(key, mods);
        assert_eq!(h.desc(), want, "{right} {key:?} {mods:?}");
    }
}

#[test]
fn a_click_opens_the_mentioned_task_and_back_returns() {
    let mut h = write(MENTION);
    let at = h.seen("mention-alpha").expect("the mention is drawn");
    // The empty rest of the line opens nothing.
    h.click_at(pos2(at.x + 260.0, at.y));
    assert_eq!(open_id(&h).as_deref(), Some("home"));
    h.commands.clear();
    h.click_at(at);
    assert_eq!(open_id(&h).as_deref(), Some("alpha"));
    // Ctrl+click neither: task: never goes to the browser.
    h.app.page_back(&h.ctx.clone());
    h.frames(4);
    assert_eq!(open_id(&h).as_deref(), Some("home"));
    let at = h.seen("mention-alpha").unwrap();
    let ctrl = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::COMMAND };
    h.frame(vec![Event::PointerMoved(at)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::COMMAND)]);
    h.frame(vec![ctrl(true)]);
    h.frame(vec![ctrl(false)]);
    h.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    h.frames(3);
    assert!(!h.commands.iter().any(|c| matches!(c, egui::OutputCommand::OpenUrl(_))), "{:?}", h.commands);
    assert_eq!(h.desc(), MENTION, "clicking edits nothing");
}

#[test]
fn a_deleted_task_keeps_its_name_and_a_click_says_so() {
    let mut h = write(MENTION);
    let ctx = h.ctx.clone();
    for (forever, want) in [(false, "The task is in the Trash"), (true, "This task no longer exists")] {
        if forever {
            h.app.data.empty_trash();
        } else {
            h.app.delete_task(&ctx, "alpha");
        }
        h.app.toast = None;
        h.frames(3);
        let at = h.seen("mention-alpha").unwrap();
        h.click_at(at);
        assert_eq!(open_id(&h).as_deref(), Some("home"));
        assert_eq!(h.app.toast.as_ref().map(|t| t.text.as_str()), Some(want));
        assert_eq!(h.desc(), MENTION);
    }
}

#[test]
fn a_rename_reaches_the_mentions_when_the_page_is_left() {
    let mut h = H::new(mentionable(MENTION), |_| {});
    let updated = h.app.data.task("home").unwrap().updated;
    h.app.open_editor("alpha");
    h.frames(3);
    h.app.data.task_mut("alpha").unwrap().title = "Omega".into();
    h.app.close_page();
    assert_eq!(h.desc(), "ab [@Omega](task:alpha) cd");
    assert_eq!(h.app.data.task("home").unwrap().updated, updated);
    assert_eq!(h.app.data.search("@omega").len(), 1);
}

#[test]
fn the_report_holds_no_mention_or_address() {
    let mut d = mentionable(MENTION);
    d.task_mut("home").unwrap().set_status(Status::Done, now());
    let h = H::new(d, |_| {});
    let (doc, _) = h.app.pdf_doc(&super::export::ExportTarget::Scope(super::list_view::Scope::Project(PID.into())));
    let all = format!("{:?}", doc.groups.iter().flat_map(|g| g.tasks.iter().map(|t| &t.title)).collect::<Vec<_>>());
    assert!(all.contains("Home") && !all.contains('@') && !all.contains("task:"), "{all}");
}

#[test]
fn tray_and_day_panel_add_a_task_even_on_the_ideas_tab() {
    let mut h = H::new(mixed(), |_| {});
    h.click_on("list-tab-1");
    let ctx = h.ctx.clone();
    // Only this test starts the bus, and only the real update loop drains it.
    crate::bus::init(ctx.clone());
    crate::bus::push(crate::bus::Cmd::NewTask);
    h.app.handle_commands(&ctx);
    assert!(matches!(h.app.dialog, Some(Dialog::QuickAdd { idea: false, date: None, .. })));

    h.app.dialog = None;
    h.app.day_panel = Some(h.app.today);
    h.frames(3);
    let add = h.app.s().add_on_day;
    h.click_on(&format!("footer-primary-{add}"));
    assert!(matches!(h.app.dialog, Some(Dialog::QuickAdd { idea: false, date: Some(d), .. }) if d == h.app.today));
}
