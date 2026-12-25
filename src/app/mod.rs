//! The application: state, the per-frame logic, navigation and shared operations.
//! Views live in the sibling modules.

use std::path::PathBuf;
use std::time::Duration;

use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, Weekday};
use eframe::egui::{self, Frame, Id, Key, Margin, Modifiers, Rect, Ui};

use crate::bus::{self, Cmd};
use crate::config::{Config, Nav, State, Window};
use crate::i18n::{self, Lang};
use crate::model::calendar::{self, ItemKind};
use crate::model::reminders::{missed_reminders, timed_for_reminders, Reminder};
use crate::model::storage::{self, LoadOutcome};
use crate::model::{new_id, Data, Priority, Profile, ProfileFilter, Project, Status, Task};
use crate::nimvoro::Updater;
use crate::notify::{self, Worker};
use crate::platform;
use crate::strings::{self, S};
use crate::theme::{self, Pal};
use crate::tray::Tray;

mod calendar_view;
mod dialogs;
#[cfg(debug_assertions)]
mod demo;
#[cfg(test)]
mod drag_tests;
mod rich_text;
mod export;
mod forms;
mod list_view;
mod overlays;
mod settings_view;
mod sidebar;
mod activity;
mod task_page;
mod task_props;
mod today_view;
mod trash;
pub mod widgets;

pub use dialogs::Dialog;

/// A description without its Markdown marks, for search.
pub fn plain_description(md: &str) -> String {
    rich_text::blocks::plain_text(md)
}

/// Minimum row height (see `App::new`).
pub const ROW_H: f32 = 34.0;
pub const ICON_PNG: &[u8] = include_bytes!("../../assets/icon.png");
/// The app accent: teal, away from the blue and amber of the project colours. The light shade is dark enough to
/// stay readable as text on the sidebar grey (see the contrast test below).
pub const ACCENT: theme::Accent = theme::Accent::new(0x2ec4b6, 0x0c7a70, 0x141415, 0xffffff);
/// Colours offered for projects and profiles.
pub const PALETTE: [u32; 10] = [0x4f6bff, 0x8a5bff, 0xec4899, 0xef4444, 0xf59e0b, 0xeab308, 0x10b981, 0x06b6d4, 0x64748b, 0x78716c];

/// Where a date picked in the popup goes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum DateTarget {
    Deadline(String),
    Scheduled(String),
    Until(String),
    QuickAdd,
    ExportFrom,
    ExportTo,
}

pub struct Picker {
    pub target: DateTarget,
    pub anchor: egui::Pos2,
    pub month: (i32, u32),
    pub current: Option<NaiveDate>,
}

pub struct Drag {
    pub task_id: String,
    pub kind: ItemKind,
    pub from: NaiveDate,
}

pub enum Undo {
    /// Takes the trashed task (by its Trash entry) back to where it was.
    Trash { entry: String },
}

/// How long the "moved to Trash" toast with Undo stays.
const TRASH_TOAST_SECS: f64 = 5.0;

pub struct Toast {
    pub text: String,
    pub undo: Option<Undo>,
    pub until: f64,
}

#[derive(Default, Clone)]
pub struct ListFilter {
    pub text: String,
    /// Indexes: 0 none, 1 todo, 2 in progress, 3 done, 4 cancelled. Empty = all.
    pub status: [bool; 5],
    /// Indexes: 0 none, 1 low .. 4 urgent. Empty = all.
    pub priority: [bool; 5],
    /// Indexes: 0 overdue, 1 today, 2 this week, 3 no deadline. Empty = all.
    pub deadline: [bool; 4],
}

pub struct App {
    pub cfg: Config,
    pub lang: Lang,
    pub dir: PathBuf,
    pub data: Data,
    pub updater: Updater,
    pub worker: Worker,
    pub tray: Option<Tray>,
    pub today: NaiveDate,
    pub now: NaiveDateTime,
    pub cal: (i32, u32),
    pub drag: Option<Drag>,
    pub day_panel: Option<NaiveDate>,
    /// The task page, when one is open (it takes the whole central area).
    pub editor: Option<task_page::Page>,
    pub selected: Option<String>,
    /// A task row dragged by its handle in the list.
    pub list_drag: Option<list_view::ListDrag>,
    /// The "Ideas" tab of the Inbox or a project is shown. Not saved; another section starts on "Tasks".
    pub ideas_tab: bool,
    pub dialog: Option<Dialog>,
    pub picker: Option<Picker>,
    pub toast: Option<Toast>,
    pub filter: ListFilter,
    pub show_archived: bool,
    pub autostart: bool,
    pub settings_msg: Option<String>,
    pub backups: Vec<(NaiveDate, PathBuf)>,
    pub sidebar_drag: Option<String>,
    /// Where the list rows were drawn last frame (id, parent, rect): for the debug demo and the tests.
    #[cfg(any(debug_assertions, test))]
    pub row_rects: Vec<(String, Option<String>, Rect)>,
    /// Frame counter of the scripted demo drag (debug builds with `PLANORA_DATA_DIR` only).
    #[cfg(debug_assertions)]
    pub demo_frame: u32,
    /// A text field had the keyboard at the end of the last frame (Esc then only leaves the field).
    text_focused: bool,
    modal_was_open: bool,
    data_dirty: Option<f64>,
    cfg_dirty: Option<f64>,
    quitting: bool,
    last_nav: Nav,
    /// Frames left in which a `--minimized` start keeps the window hidden (the runtime shows it after the first paint).
    hide_frames: u8,
    /// The day the Trash was last purged (it runs at startup and once a day).
    last_purge: NaiveDate,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, mut cfg: Config, dir: PathBuf, start_hidden: bool) -> Self {
        theme::set_accent(ACCENT);
        theme::install(&cc.egui_ctx, cfg.theme);
        // One rule for vertical alignment: every row is at least as tall as the tallest control (the segmented
        // control and icon buttons are 34 px), so labels, buttons, chips and icons that share a row are centred
        // on the same line instead of hugging the top.
        cc.egui_ctx.all_styles_mut(|s| s.spacing.interact_size.y = ROW_H);
        let lang = i18n::resolve(cfg.language.as_deref());
        let mut cfg_dirty = None;
        if cfg.language.as_deref() != Some(lang.code()) {
            cfg.language = Some(lang.code().to_string());
            cfg_dirty = Some(0.0);
        }
        let now = Local::now().naive_local();
        let (mut data, outcome) = storage::load(&dir, &now.format("%Y%m%d-%H%M%S").to_string());
        // Items that outstayed the retention period go at startup (and once a day while the app runs).
        let before = rich_text::images::trashed_ids(&data);
        let purged = data.purge_expired(now, cfg.trash_days) > 0;
        if purged {
            rich_text::images::remove_tasks(&dir, &rich_text::images::gone_for_good(&before, &data), &data);
        }
        // Mentions show the titles as they are now (a data file may come from elsewhere).
        let renamed = data.refresh_mentions();
        // Only parents that still have subtasks keep an "expanded" mark.
        let before = cfg.expanded.len();
        cfg.expanded.retain(|id| data.has_subtasks(id));
        if cfg.expanded.len() != before {
            cfg_dirty = Some(0.0);
        }
        bus::init(cc.egui_ctx.clone());

        // The toast icon must be a real file.
        let icon_path = dir.join("icon.png");
        let _ = std::fs::create_dir_all(&dir);
        if std::fs::read(&icon_path).map(|b| b != ICON_PNG).unwrap_or(true) {
            let _ = std::fs::write(&icon_path, ICON_PNG);
        }
        notify::register_identity();

        let state = State::load_from(&dir);
        let missed: Vec<Reminder> = match state.last_tick {
            Some(last) if cfg.notifications => missed_reminders(&timed_for_reminders(&data.tasks), cfg.default_remind, last, now, 14),
            _ => Vec::new(),
        };
        let worker = Worker::start(dir.clone(), icon_path, lang);
        worker.update(&data.tasks, cfg.default_remind, cfg.notifications, lang, cfg.time_24h);

        platform::init(&cc.egui_ctx);
        let tray = Tray::new(lang, ICON_PNG);
        // Without a tray (for example GNOME without the AppIndicator extension) a hidden window could never come back.
        if start_hidden && tray.is_none() {
            platform::show_main_window();
        }
        let start_hidden = start_hidden && tray.is_some();
        {
            let ctx = cc.egui_ctx.clone();
            platform::watch_for_second_launch(move || {
                bus::push(Cmd::Show);
                ctx.request_repaint();
            });
        }

        let updater = Updater::new("planora", crate::REPO_URL.trim_start_matches("https://github.com/"), env!("CARGO_PKG_VERSION"));
        if cfg.check_updates {
            let ctx = cc.egui_ctx.clone();
            updater.check(move || ctx.request_repaint());
        }

        let mut dialog = None;
        if let LoadOutcome::Recovered { moved_to } = outcome {
            dialog = Some(Dialog::Corrupt(moved_to));
        } else if !missed.is_empty() {
            dialog = Some(Dialog::Missed(missed));
        }
        // A project that no longer exists falls back to Today.
        if let Nav::Project(id) = &cfg.nav {
            if data.project(id).is_none() {
                cfg.nav = Nav::Today;
            }
        }
        let today = now.date();
        let last_nav = cfg.nav.clone();
        Self {
            lang,
            updater,
            worker,
            tray,
            today,
            now,
            cal: (today.year(), today.month()),
            drag: None,
            day_panel: None,
            editor: None,
            selected: None,
            list_drag: None,
            ideas_tab: false,
            dialog,
            picker: None,
            toast: None,
            filter: ListFilter::default(),
            show_archived: false,
            autostart: platform::autostart_enabled(),
            settings_msg: None,
            backups: storage::list_backups(&dir),
            sidebar_drag: None,
            #[cfg(any(debug_assertions, test))]
            row_rects: Vec::new(),
            #[cfg(debug_assertions)]
            demo_frame: 0,
            text_focused: false,
            modal_was_open: false,
            data_dirty: (purged || renamed).then_some(0.0),
            cfg_dirty,
            last_purge: today,
            quitting: false,
            last_nav,
            hide_frames: if start_hidden { 4 } else { 0 },
            cfg,
            dir,
            data,
        }
    }

    pub fn s(&self) -> &'static S {
        strings::TABLE.get(self.lang)
    }

    pub fn week_start(&self) -> Weekday {
        calendar::week_start_from(self.cfg.week_starts_sunday && self.lang == Lang::En)
    }

    pub fn h24(&self) -> bool {
        self.cfg.time_24h || self.lang != Lang::En
    }

    pub fn color_of(&self, p: Profile) -> egui::Color32 {
        widgets::rgb(self.cfg.profile_color(p))
    }

    // ───────────────────────── persistence ─────────────────────────

    pub fn touch_data(&mut self, ctx: &egui::Context) {
        self.data_dirty = Some(ctx.input(|i| i.time));
        self.worker.update(&self.data.tasks, self.cfg.default_remind, self.cfg.notifications, self.lang, self.h24());
        ctx.request_repaint_after(Duration::from_millis(450));
    }

    pub fn touch_cfg(&mut self, ctx: &egui::Context) {
        self.cfg_dirty = Some(ctx.input(|i| i.time));
        ctx.request_repaint_after(Duration::from_millis(450));
    }

    /// Re-sends the settings to the reminder thread (after a settings change).
    pub fn sync_worker(&self) {
        self.worker.update(&self.data.tasks, self.cfg.default_remind, self.cfg.notifications, self.lang, self.h24());
    }

    /// Writes tasks and settings if they changed. `false` if something could not be written.
    pub fn flush(&mut self) -> bool {
        let mut ok = true;
        if self.data_dirty.take().is_some() {
            if storage::save(&self.dir, &self.data, self.today).is_err() {
                self.toast_text_now(self.s().save_failed.to_string());
                ok = false;
            }
            self.backups = storage::list_backups(&self.dir);
        }
        if self.cfg_dirty.take().is_some() && !self.cfg.save_to(&self.dir) {
            ok = false;
        }
        ok
    }

    fn toast_text_now(&mut self, text: String) {
        self.toast = Some(Toast { text, undo: None, until: f64::MAX });
    }

    pub fn notify(&mut self, ctx: &egui::Context, text: String) {
        let now = ctx.input(|i| i.time);
        self.toast = Some(Toast { text, undo: None, until: now + 4.0 });
    }

    // ───────────────────────── operations ─────────────────────────

    pub fn add_task(&mut self, ctx: &egui::Context, profile: Profile, project: Option<String>, title: &str, date: Option<NaiveDate>, idea: bool) -> String {
        let mut t = Task::new(profile, title, self.now);
        t.idea = idea;
        t.project_id = project;
        t.scheduled = date;
        let id = t.id.clone();
        self.data.tasks.push(t);
        self.touch_data(ctx);
        id
    }

    pub fn edit_task(&mut self, ctx: &egui::Context, id: &str, f: impl FnOnce(&mut Task)) {
        let now = self.now;
        if let Some(t) = self.data.task_mut(id) {
            f(t);
            t.updated = now;
            // A time without a day makes no sense.
            if t.scheduled.is_none() {
                t.time = None;
            }
            // A subtask lives where its parent lives: when a parent moved, its subtasks follow.
            if t.parent_id.is_none() {
                self.data.sync_children(id);
            }
            self.touch_data(ctx);
        }
    }

    /// Asks before deleting (the confirmation modal); nothing is removed until the user agrees.
    pub fn ask_delete(&mut self, id: &str) {
        if self.data.task(id).is_some() {
            self.dialog = Some(Dialog::ConfirmDeleteTask { id: id.to_string() });
        }
    }

    /// Moves the task (and its subtasks) to the Trash. Call it only after the user confirmed.
    pub fn delete_task(&mut self, ctx: &egui::Context, id: &str) {
        let mut gone: Vec<String> = self.data.subtasks_of(id).iter().map(|t| t.id.clone()).collect();
        gone.push(id.to_string());
        let idea = self.data.task(id).is_some_and(|t| t.idea);
        if self.data.trash_task(id, self.now) == 0 {
            return;
        }
        if self.editor.as_ref().is_some_and(|e| gone.contains(&e.id)) {
            self.editor = None;
        }
        if self.selected.as_ref().is_some_and(|s| gone.contains(s)) {
            self.selected = None;
        }
        let now = ctx.input(|i| i.time);
        let text = if idea { self.s().idea_trashed } else { self.s().task_trashed };
        self.toast = Some(Toast { text: text.to_string(), undo: Some(Undo::Trash { entry: id.to_string() }), until: now + TRASH_TOAST_SECS });
        self.touch_data(ctx);
    }

    pub fn undo(&mut self, ctx: &egui::Context) {
        if let Some(Toast { undo: Some(Undo::Trash { entry }), .. }) = self.toast.take() {
            if self.data.restore_from_trash(&entry).is_some() {
                self.touch_data(ctx);
            }
        }
    }

    /// Restores an item of the Trash and says what happened when it could not go back exactly where it was.
    pub fn restore_trashed(&mut self, ctx: &egui::Context, entry: &str) {
        let Some(r) = self.data.restore_from_trash(entry) else { return };
        let t = self.s();
        let idea = self.data.task(&r.id).is_some_and(|x| x.idea);
        let text = if r.project_missing {
            if idea { t.idea_restored_inbox } else { t.restored_inbox }
        } else if r.detached {
            if idea { t.idea_restored_detached } else { t.restored_detached }
        } else if idea {
            t.idea_restored
        } else {
            t.restored
        };
        self.touch_data(ctx);
        self.notify(ctx, text.to_string());
    }

    /// Removes what outstayed the retention period. Runs at startup and once a day.
    pub fn purge_trash(&mut self, ctx: &egui::Context) {
        let before = rich_text::images::trashed_ids(&self.data);
        if self.data.purge_expired(self.now, self.cfg.trash_days) > 0 {
            self.forget_pictures(&before);
            self.touch_data(ctx);
        }
    }

    /// Deletes the pictures of tasks that left the Trash for good (`before` is who was in it earlier).
    pub fn forget_pictures(&self, before: &[String]) {
        let gone = rich_text::images::gone_for_good(before, &self.data);
        rich_text::images::remove_tasks(&self.dir, &gone, &self.data);
    }

    pub fn duplicate_task(&mut self, ctx: &egui::Context, id: &str) {
        let Some(index) = self.data.tasks.iter().position(|t| t.id == id) else { return };
        let dir = self.dir.clone();
        let copy_of = |t: &Task, now: NaiveDateTime| {
            let mut copy = t.clone();
            copy.id = new_id();
            copy.description = rich_text::images::copy_pictures(&dir, &t.id, &copy.id, &t.description);
            copy.created = now;
            copy.updated = now;
            copy.completed_at = None;
            copy.status = Status::Todo;
            copy.status_log.clear();
            copy.done_dates.clear();
            for c in &mut copy.checklist {
                c.done = false;
            }
            copy
        };
        let mut copy = copy_of(&self.data.tasks[index], self.now);
        copy.title = format!("{} {}", copy.title, self.s().copy_suffix);
        // A parent is copied with its subtasks; a subtask is copied next to its siblings.
        let subs: Vec<Task> = self.data.subtasks_of(id).into_iter().map(|t| copy_of(t, self.now)).collect();
        let at = (index + 1 + if copy.parent_id.is_none() { self.data.subtasks_of(id).len() } else { 0 }).min(self.data.tasks.len());
        let new_parent = copy.id.clone();
        self.data.tasks.insert(at, copy);
        for (i, mut sub) in subs.into_iter().enumerate() {
            sub.parent_id = Some(new_parent.clone());
            self.data.tasks.insert(at + 1 + i, sub);
        }
        self.touch_data(ctx);
    }

    /// Moves a task one place in the manual order, past its neighbour (siblings: top-level with top-level, subtask
    /// with subtask of the same parent). A parent keeps its subtasks.
    pub fn move_task(&mut self, ctx: &egui::Context, id: &str, neighbour: &str) {
        let (Some(a), Some(b)) = (
            self.data.tasks.iter().position(|t| t.id == id),
            self.data.tasks.iter().position(|t| t.id == neighbour),
        ) else {
            return;
        };
        let (visible, to) = if b > a { ([id.to_string(), neighbour.to_string()], 1) } else { ([neighbour.to_string(), id.to_string()], 0) };
        if self.data.reorder(id, &visible, to) {
            self.touch_data(ctx);
        }
    }

    /// Moves a task to another profile/project. Its subtasks go with it; a subtask cannot be moved on its own.
    pub fn move_task_to(&mut self, ctx: &egui::Context, id: &str, profile: Profile, project: Option<String>) {
        if self.data.set_location(id, profile, project, self.now) {
            self.touch_data(ctx);
        }
    }

    /// Would marking this task done leave open subtasks behind? Then the user is asked first.
    fn ask_complete(&mut self, id: &str) -> bool {
        let needs = self.data.task(id).is_some_and(|t| t.recurrence.is_none() && t.status != Status::Done) && self.data.open_subtask_count(id) > 0;
        if needs {
            self.dialog = Some(Dialog::ConfirmComplete { id: id.to_string() });
        }
        needs
    }

    /// Sets the status; marking a parent done while subtasks are open opens the question instead.
    pub fn set_status(&mut self, ctx: &egui::Context, id: &str, status: Status) {
        if status == Status::Done && self.ask_complete(id) {
            return;
        }
        let now = self.now;
        self.edit_task(ctx, id, |t| calendar::set_status(t, status, now));
    }

    pub fn toggle_done(&mut self, ctx: &egui::Context, id: &str, occ: Option<NaiveDate>) {
        if self.ask_complete(id) {
            return;
        }
        let now = self.now;
        if let Some(t) = self.data.task_mut(id) {
            calendar::toggle_done(t, occ, now);
            self.touch_data(ctx);
        }
    }

    pub fn cycle_status(&mut self, ctx: &egui::Context, id: &str) {
        let today = self.today;
        let now = self.now;
        let Some(t) = self.data.task(id) else { return };
        if t.recurrence.is_none() && Status::cycle(t.status) == Status::Done && self.ask_complete(id) {
            return;
        }
        let Some(t) = self.data.task_mut(id) else { return };
        if t.recurrence.is_some() {
            let occ = calendar::current_occurrence(t, today);
            calendar::toggle_done(t, occ, now);
        } else {
            let next = Status::cycle(t.status);
            calendar::set_status(t, next, now);
        }
        self.touch_data(ctx);
    }

    pub fn set_priority(&mut self, ctx: &egui::Context, id: &str, p: Option<Priority>) {
        self.edit_task(ctx, id, |t| t.priority = p);
    }

    pub fn add_subtask(&mut self, ctx: &egui::Context, parent: &str, title: &str) -> Option<String> {
        let id = self.data.add_subtask(parent, title.trim(), self.now)?;
        self.touch_data(ctx);
        Some(id)
    }

    pub fn make_subtask(&mut self, ctx: &egui::Context, id: &str, parent: &str) {
        use crate::model::tree::SubtaskError;
        let t = self.s();
        match self.data.make_subtask(id, parent, self.now) {
            Ok(()) => self.touch_data(ctx),
            Err(SubtaskError::Recurring) => self.notify(ctx, self.blocked_text(id, t.no_subtask_recurring, t.no_subidea_recurring)),
            Err(SubtaskError::HasSubtasks | SubtaskError::ParentIsSubtask) => self.notify(ctx, self.blocked_text(id, t.no_subtask_has_subtasks, t.no_subidea_has_subtasks)),
            Err(_) => {}
        }
    }

    pub fn convert_to_task(&mut self, ctx: &egui::Context, id: &str) {
        if self.data.convert_to_task(id, self.now) {
            self.touch_data(ctx);
        }
    }

    fn blocked_text(&self, id: &str, task: &'static str, idea: &'static str) -> String {
        if self.data.task(id).is_some_and(|t| t.idea) { idea } else { task }.to_string()
    }

    /// "Move to ideas" and "Turn into task": the task and its subtasks change kind, everything else stays.
    pub fn set_idea(&mut self, ctx: &egui::Context, id: &str, idea: bool) {
        if !self.data.set_idea(id, idea, self.now) {
            return;
        }
        // The row is on the other tab now: Delete must not act on it.
        self.selected = None;
        self.touch_data(ctx);
        let t = self.s();
        self.notify(ctx, if idea { t.now_idea } else { t.now_task }.to_string());
    }

    /// Switches between the "Tasks" and "Ideas" tabs: filters, the selection and a drag do not carry over.
    pub fn set_tab(&mut self, ideas: bool) {
        if self.ideas_tab != ideas {
            self.ideas_tab = ideas;
            self.filter = ListFilter::default();
            self.selected = None;
            self.list_drag = None;
        }
    }

    pub fn is_expanded(&self, id: &str) -> bool {
        self.cfg.expanded.iter().any(|x| x == id)
    }

    pub fn toggle_expanded(&mut self, ctx: &egui::Context, id: &str) {
        if let Some(i) = self.cfg.expanded.iter().position(|x| x == id) {
            self.cfg.expanded.remove(i);
        } else {
            self.cfg.expanded.push(id.to_string());
        }
        self.touch_cfg(ctx);
    }

    /// The title with its parent as context for planned views: "Write script · Make video".
    pub fn display_title(&self, task: &Task) -> String {
        match self.data.parent_of(task) {
            Some(p) => format!("{} · {}", task.title, p.title),
            None => task.title.clone(),
        }
    }

    pub fn go(&mut self, ctx: &egui::Context, nav: Nav) {
        // Any click in the sidebar leaves the task page, also the one on the item that is already chosen.
        if self.editor.is_some() {
            self.close_page();
            ctx.request_repaint();
        }
        if self.cfg.nav != nav {
            self.cfg.nav = nav;
            self.filter = ListFilter::default();
            self.ideas_tab = false;
            self.selected = None;
            self.list_drag = None;
            self.touch_cfg(ctx);
        }
    }

    pub fn project_name(&self, id: &str) -> Option<&str> {
        self.data.project(id).map(|p| p.name.as_str())
    }

    pub fn profile_name(&self, p: Profile) -> &'static str {
        match p {
            Profile::Personal => self.s().personal,
            Profile::Work => self.s().work,
        }
    }

    pub fn new_project(&mut self, ctx: &egui::Context, profile: Profile, name: &str, description: &str, color: u32) -> String {
        let p = Project {
            id: new_id(),
            profile,
            name: name.trim().to_string(),
            description: description.trim().to_string(),
            color,
            archived: false,
            created: self.now,
        };
        let id = p.id.clone();
        self.data.projects.push(p);
        self.touch_data(ctx);
        id
    }

    /// Open tasks with a deadline in the past, for a project or the inbox.
    pub fn overdue_count(&self, profile: Profile, project: Option<&str>) -> usize {
        self.data
            .tasks
            .iter()
            .filter(|t| !t.idea && t.profile == profile && t.project_id.as_deref() == project && calendar::is_overdue(t, self.now))
            .count()
    }

    /// Open (not done, not cancelled) tasks and subtasks of a project, or of the inbox.
    pub fn open_count(&self, profile: Profile, project: Option<&str>) -> usize {
        self.data.count_items(|t| t.profile == profile && t.project_id.as_deref() == project).open
    }

    fn handle_commands(&mut self, ctx: &egui::Context) {
        for cmd in bus::drain() {
            match cmd {
                Cmd::Show => {}
                Cmd::OpenTask(id) => self.open_editor(&id),
                Cmd::NewTask => self.open_quick_add(None, false),
                Cmd::GoToday => {
                    let n = Nav::Today;
                    self.go(ctx, n);
                }
                Cmd::Quit => self.quit(ctx),
            }
        }
    }

    pub fn quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        self.flush();
        if let Some(t) = &self.tray {
            t.remove();
        }
        self.worker.stop();
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    // ───────────────────────── frame ─────────────────────────

    fn track_window(&mut self, ctx: &egui::Context) {
        let (inner, outer, minimized, maximized) =
            ctx.input(|i| (i.viewport().inner_rect, i.viewport().outer_rect, i.viewport().minimized, i.viewport().maximized));
        if minimized == Some(true) || maximized == Some(true) || !platform::main_window_visible() {
            return;
        }
        if let (Some(inner), Some(outer)) = (inner, outer) {
            let w = Window { w: inner.width(), h: inner.height(), x: Some(outer.min.x), y: Some(outer.min.y) };
            let same = self.cfg.window.is_some_and(|c| {
                (c.w - w.w).abs() < 1.0 && (c.h - w.h).abs() < 1.0 && c.x == w.x && c.y == w.y
            });
            if !same && w.w > 300.0 && w.h > 300.0 {
                self.cfg.window = Some(w);
                self.touch_cfg(ctx);
            }
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        let none = Modifiers::NONE;
        let ctrl = Modifiers::COMMAND;
        if ctx.input_mut(|i| i.consume_key(ctrl, Key::N)) {
            self.open_quick_add(None, self.ideas_tab);
        }
        if ctx.input_mut(|i| i.consume_key(ctrl, Key::F)) {
            self.dialog = Some(Dialog::Search { query: String::new(), focus: true });
        }
        if ctx.input_mut(|i| i.consume_key(ctrl, Key::Num1)) {
            self.go(ctx, Nav::Today);
        }
        if ctx.input_mut(|i| i.consume_key(ctrl, Key::Num2)) {
            self.go(ctx, Nav::Calendar);
        }
        if self.editor.is_some() && ctx.input_mut(|i| i.consume_key(ctrl, Key::Enter)) {
            self.close_page();
        }
        // Back to the task or the list the page was reached from: Alt+Left and the mouse "back" button.
        if self.editor.is_some() && self.dialog.is_none() && self.picker.is_none() {
            let back = ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowLeft)) | ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra1));
            if back {
                self.page_back(ctx);
            }
        }
        // Escape closes the top-most thing. An open dropdown or context menu gets it first.
        if !egui::Popup::is_any_open(ctx) && ctx.input_mut(|i| i.consume_key(none, Key::Escape)) {
            // A drag in progress is cancelled first: the row goes back and nothing else closes.
            if self.list_drag.take().is_some() {
            } else if self.editor.as_mut().is_some_and(|e| e.cancel_sub_drag()) {
            } else if self.editor.as_mut().is_some_and(|e| e.dismiss_mention()) {
            } else if self.picker.is_some() {
                self.picker = None;
            } else if self.dialog.is_some() {
                self.dialog = None;
            } else if self.day_panel.is_some() {
                self.day_panel = None;
            } else if self.editor.is_some() && self.text_focused {
                // The first Esc only leaves the text field (egui let go of it already); the next one closes the page.
                if let Some(f) = ctx.memory(|m| m.focused()) {
                    ctx.memory_mut(|m| m.surrender_focus(f));
                }
            } else if self.editor.is_some() {
                self.close_page();
            } else if self.drag.is_some() {
                self.drag = None;
            }
        }
        if !ctx.egui_wants_keyboard_input() && self.dialog.is_none() && self.editor.is_none() {
            if self.cfg.nav == Nav::Calendar {
                if ctx.input_mut(|i| i.consume_key(none, Key::PageUp)) {
                    self.cal = calendar::shift_month(self.cal.0, self.cal.1, -1);
                }
                if ctx.input_mut(|i| i.consume_key(none, Key::PageDown)) {
                    self.cal = calendar::shift_month(self.cal.0, self.cal.1, 1);
                }
            }
            if ctx.input_mut(|i| i.consume_key(none, Key::Delete)) {
                // Only what the current view can show: an idea never goes while the "Tasks" tab is up, or back.
                if let Some(id) = self.selected.clone().filter(|id| self.data.task(id).is_some_and(|t| t.idea == self.ideas_tab)) {
                    self.ask_delete(&id);
                }
            }
        }
    }

    pub fn open_quick_add(&mut self, date: Option<NaiveDate>, idea: bool) {
        let (profile, project) = match &self.cfg.nav {
            Nav::Inbox(p) => (*p, None),
            Nav::Project(id) => match self.data.project(id) {
                Some(pr) => (pr.profile, Some(pr.id.clone())),
                None => (Profile::Personal, None),
            },
            _ => (
                match self.cfg.filter {
                    ProfileFilter::Work => Profile::Work,
                    _ => Profile::Personal,
                },
                None,
            ),
        };
        self.dialog = Some(Dialog::QuickAdd { title: String::new(), profile, project, date, idea, focus: true });
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.updater.is_busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        // A self-update has started the new version: flush, remove the tray icon and quit by the normal path.
        if self.updater.should_exit() && !self.quitting {
            // Test hook: `PLANORA_TEST_TASK_AT_EXIT=<title>` adds a task right before the exit, to prove that the
            // exit path flushes unsaved changes (see tasks/selfupdate_live_test.py `--expect-in-data`).
            if let Ok(title) = std::env::var("PLANORA_TEST_TASK_AT_EXIT") {
                self.add_task(ctx, Profile::Work, None, &title, None, false);
            }
            self.quit(ctx);
        }
        self.now = Local::now().naive_local();
        self.today = self.now.date();
        if self.today != self.last_purge {
            self.last_purge = self.today;
            self.purge_trash(ctx);
        }
        if self.hide_frames > 0 && !bus::pending() {
            self.hide_frames -= 1;
            platform::hide_main_window();
            ctx.request_repaint();
        }
        self.handle_commands(ctx);

        // Close button: hide to the tray instead of quitting.
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            if self.cfg.close_to_tray && self.tray.is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.flush();
                platform::hide_main_window();
            } else {
                self.quitting = true;
                self.flush();
                self.worker.stop();
            }
        }

        let t = ctx.input(|i| i.time);
        if self.data_dirty.is_some_and(|d| t - d > 0.4) || self.cfg_dirty.is_some_and(|d| t - d > 0.4) {
            self.flush();
        }
        if let Some(toast) = &self.toast {
            if t > toast.until {
                self.toast = None;
            }
        }
        if self.cfg.nav != self.last_nav {
            self.last_nav = self.cfg.nav.clone();
            self.selected = None;
            self.picker = None;
        }
        if platform::main_window_visible() {
            self.track_window(ctx);
            // Keep "today" and the clock fresh without a busy loop.
            ctx.request_repaint_after(Duration::from_secs(30));
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }

    /// Debug builds only, and only with `PLANORA_DATA_DIR` (a throwaway folder): `PLANORA_DEMO_DRAG=<row>:<dy>` grabs the
    /// handle of the <row>-th top-level task and drags it <dy> px down (negative: up), then holds the button. It
    /// feeds synthetic events to egui itself, so no OS input is needed.
    #[cfg(debug_assertions)]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.demo_shots(ctx, raw);
        let (Some(_), Ok(spec)) = (std::env::var_os("PLANORA_DATA_DIR"), std::env::var("PLANORA_DEMO_DRAG")) else { return };
        let mut it = spec.split(':');
        let (Some(row), Some(dy)) = (it.next().and_then(|s| s.parse::<usize>().ok()), it.next().and_then(|s| s.parse::<f32>().ok())) else { return };
        self.demo_frame += 1;
        ctx.request_repaint();
        let f = self.demo_frame;
        let Some(r) = self.row_rects.iter().filter(|r| r.1.is_none()).nth(row).map(|r| r.2) else { return };
        let grip = egui::pos2(r.left() + 13.0, r.center().y);
        let at = |k: f32| grip + egui::vec2(0.0, dy * k);
        let btn = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        if f == 40 {
            raw.events.push(egui::Event::PointerMoved(grip));
        } else if f == 42 {
            raw.events.push(btn(grip, true));
        } else if (44..=70).contains(&f) {
            raw.events.push(egui::Event::PointerMoved(at((f - 43) as f32 / 27.0)));
        } else if f > 70 {
            raw.events.push(egui::Event::PointerMoved(at(1.0)));
        }
    }
}

impl App {
    /// One frame of the whole window (the sidebar, the central area, the side panel and the overlays).
    pub(crate) fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let p = Pal::of(ui.visuals().dark_mode);
        self.handle_keys(&ctx);

        egui::Panel::left("sidebar")
            .exact_size(if self.cfg.sidebar_collapsed { 68.0 } else { 240.0 })
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(p.sidebar).stroke(egui::Stroke::NONE).inner_margin(if self.cfg.sidebar_collapsed {
                Margin { left: 8, right: 8, top: 16, bottom: 12 }
            } else {
                Margin { left: 12, right: 12, top: 16, bottom: 12 }
            }))
            .show(ui, |ui| self.sidebar(ui, &p));

        // The central area is laid out by hand from the space left after the sidebar. An open task page takes all of it.
        let area = ui.available_rect_before_wrap();
        ui.painter().rect_filled(area, 0.0, p.bg);
        ui.painter().vline(area.left(), area.y_range(), egui::Stroke::new(1.0, p.line));
        if self.editor.is_some() {
            let mut pui = ui.new_child(egui::UiBuilder::new().id_salt("task-page").max_rect(area).layout(egui::Layout::top_down(egui::Align::Min)));
            pui.set_clip_rect(area);
            self.task_page(&mut pui, &p, area);
        } else {
            let inner = Rect::from_min_max(area.min + egui::vec2(24.0, 24.0), area.max - egui::vec2(24.0, 16.0));
            let mut cui = ui.new_child(egui::UiBuilder::new().id_salt("central").max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
            cui.set_clip_rect(area);
            match self.cfg.nav.clone() {
                Nav::Today => self.today_view(&mut cui, &p),
                Nav::Calendar => self.calendar_view(&mut cui, &p),
                Nav::Inbox(profile) => self.list_view(&mut cui, &p, list_view::Scope::Inbox(profile)),
                Nav::Project(id) => self.list_view(&mut cui, &p, list_view::Scope::Project(id)),
                Nav::Trash => self.trash_view(&mut cui, &p),
                Nav::Settings => self.settings_view(&mut cui, &p),
            }
        }

        let modal_open = self.dialog.is_some() || self.day_panel.is_some();
        let gen = next_generation(self.modal_was_open, modal_open, modal_generation(&ctx));
        ctx.data_mut(|d| d.insert_temp(Id::unique("modal-generation"), gen));
        self.modal_was_open = modal_open;
        self.day_panel_ui(&ctx, &p);
        self.dialog_ui(&ctx, &p);
        self.picker_ui(&ctx, &p);
        self.toast_ui(&ctx, &p);
        self.drag_ghost(&ctx, &p);
        self.text_focused = ctx.memory(|m| m.focused()).is_some();
        // Ensure the whole window clears the drag when the pointer is released outside any cell.
        if self.drag.is_some() && ctx.input(|i| i.pointer.any_released()) {
            self.drag = None;
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.flush();
        self.worker.stop();
        if let Some(t) = &self.tray {
            t.remove();
        }
    }
}

/// Rect helper for popups placed under a response.
pub fn below(r: Rect) -> egui::Pos2 {
    egui::pos2(r.left(), r.bottom() + 4.0)
}

pub fn id_of(s: &str) -> Id {
    Id::unique(("planora", s))
}

/// Current modal generation (see `dialogs::modal`).
pub fn modal_generation(ctx: &egui::Context) -> u64 {
    ctx.data(|d| d.get_temp::<u64>(Id::unique("modal-generation"))).unwrap_or(0)
}

/// Pure rule: a new generation starts whenever a modal opens after none was open.
pub fn next_generation(was_open: bool, is_open: bool, gen: u64) -> u64 {
    if is_open && !was_open { gen + 1 } else { gen }
}

#[cfg(test)]
mod accent_tests {
    use super::ACCENT;
    use crate::theme::{self, Pal};

    #[test]
    fn accent_is_readable_in_both_themes() {
        theme::set_accent(ACCENT);
        assert!(theme::accent_problems().is_empty(), "{:?}", theme::accent_problems());
        // The light accent is also used as text inside the raised side panel and on the raised hover surface.
        let l = Pal::light();
        for (name, s) in [("sidebar", l.sidebar), ("raised", l.raised)] {
            assert!(theme::contrast(l.accent, s) >= 4.5, "light accent on {name}");
        }
    }
}

#[cfg(test)]
mod modal_tests {
    use super::next_generation;

    #[test]
    fn every_reopening_gets_a_fresh_generation() {
        let mut gen = 0;
        let mut was_open = false;
        let mut seen = vec![];
        // open, close, open, close, open: three openings
        for open in [true, true, false, true, false, false, true] {
            gen = next_generation(was_open, open, gen);
            was_open = open;
            if open && seen.last() != Some(&gen) {
                seen.push(gen);
            }
        }
        assert_eq!(seen, vec![1, 2, 3]);
    }

    #[test]
    fn switching_between_modals_keeps_the_generation() {
        assert_eq!(next_generation(true, true, 5), 5);
        assert_eq!(next_generation(false, false, 5), 5);
    }
}
