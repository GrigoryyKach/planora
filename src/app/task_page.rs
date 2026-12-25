//! The task page: a whole-area view with the title, the description editor and the checklist on the left, the
//! properties and subtasks on the right, and a top bar with the way back. Changes are applied to the task
//! immediately (autosave is debounced).

use super::rich_text::editor::{Env, RichEditor};
use super::task_props::{add_row, commit_check, SubRow, TimeField};
use super::widgets::{self, Icon};
use super::{App, Dialog};
use crate::config::Nav;
use crate::model::{Status, Task};
use crate::theme::{self, Pal};
use eframe::egui::{self, pos2, vec2, Align, CursorIcon, Layout, Rect, RichText, ScrollArea, Sense, Stroke, Ui, UiBuilder};

/// Height of the top bar.
const TOP_H: f32 = 56.0;
/// Width of the properties column.
pub const PROPS_W: f32 = 300.0;
/// Below this width of the page the properties go under the text.
const WIDE_MIN: f32 = 860.0;
/// Widest the text column gets.
const TEXT_MAX_W: f32 = 760.0;

/// The page state: which task, where it was opened from, and the editors' own state.
pub struct Page {
    pub id: String,
    /// Tasks left through a link (parent, subtask, search): Back returns to them, last first.
    pub history: Vec<String>,
    pub(super) plan: TimeField,
    pub(super) dl: TimeField,
    pub(super) new_link: String,
    new_check: String,
    pub(super) new_sub: String,
    /// The subtask being dragged to a new place.
    pub(super) sub_drag: Option<String>,
    focus_title: bool,
    /// Put the cursor in the "Add subtask" field (set when "Add subtask" was chosen in a menu).
    pub focus_sub: bool,
    /// The last title that was not empty: an empty title is replaced by it when the page is left.
    last_title: String,
    /// The whole Activity history is shown (not just the latest entries).
    pub(super) log_open: bool,
    rich: Option<RichEditor>,
}

impl Page {
    pub fn new(id: String) -> Self {
        Page {
            id,
            history: Vec::new(),
            plan: TimeField::default(),
            dl: TimeField::default(),
            new_link: String::new(),
            new_check: String::new(),
            new_sub: String::new(),
            sub_drag: None,
            focus_title: true,
            focus_sub: false,
            last_title: String::new(),
            log_open: false,
            rich: None,
        }
    }

    /// Puts the cursor in the description (the screenshot demo, tests).
    #[cfg(any(debug_assertions, test))]
    pub fn focus_description(&mut self) {
        if let Some(r) = &mut self.rich {
            r.focus_start();
        }
    }

    /// Esc on the "@" list of the description closes only the list.
    pub fn dismiss_mention(&mut self) -> bool {
        self.rich.as_mut().is_some_and(|r| r.dismiss_mention())
    }

    /// Cancels a subtask drag in progress. `true` if there was one (Esc then stops there, the page stays).
    pub fn cancel_sub_drag(&mut self) -> bool {
        self.sub_drag.take().is_some()
    }

    /// The task to go back to, taking it off the history. Tasks that no longer exist are skipped.
    pub fn back_target(&mut self, exists: impl Fn(&str) -> bool) -> Option<String> {
        while let Some(id) = self.history.pop() {
            if exists(&id) {
                return Some(id);
            }
        }
        None
    }
}

/// What the page needs to know about the task's subtasks.
pub struct PageData {
    pub is_sub: bool,
    pub idea: bool,
    pub subs: Vec<SubRow>,
    pub sub_done: usize,
    pub sub_total: usize,
    pub all_subs_done: bool,
}

/// Actions that touch other tasks or the app: they run after the edits of this task were written.
#[derive(Default)]
pub struct Acts {
    pub sub_open: Option<String>,
    pub sub_cycle: Option<String>,
    pub sub_delete: Option<String>,
    pub sub_add: Option<String>,
    pub sub_move: Option<(String, usize)>,
    pub mark_done: bool,
    pub ask_complete: bool,
    pub to_task: bool,
    /// "Move to ideas" (`Some(true)`) or "Turn into task" (`Some(false)`).
    pub set_idea: Option<bool>,
    pub delete: bool,
    pub back: bool,
    pub open_parent: bool,
    pub go_project: bool,
    pub duplicate: bool,
    pub add_sub: bool,
    pub make_sub: bool,
}

/// Does the page put the properties beside the text? (`width` is the width of the page.)
pub fn is_wide(width: f32) -> bool {
    width >= WIDE_MIN
}

impl App {
    /// Draws the page in `rect`. The page is taken out of `self.editor` while it draws and put back unless it closed.
    pub(super) fn task_page(&mut self, ui: &mut Ui, p: &Pal, rect: Rect) {
        let ctx = ui.ctx().clone();
        let Some(mut pg) = self.editor.take() else { return };
        // A task that was deleted meanwhile (from a notification, another view) closes the page.
        let Some(orig) = self.data.task(&pg.id).cloned() else { return };
        let mut task = orig.clone();
        if pg.rich.is_none() {
            pg.rich = Some(RichEditor::new(&orig.id, &orig.description));
            pg.last_title = orig.title.clone();
        }
        let is_sub = orig.parent_id.is_some();
        let parent: Option<(String, String)> = self.data.parent_of(&orig).map(|x| (x.id.clone(), x.title.clone()));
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
        let pd = PageData { is_sub, idea: orig.idea, subs, sub_done, sub_total, all_subs_done: self.data.all_subtasks_done(&orig.id) && !orig.is_closed() };
        let mut acts = Acts::default();

        // The top bar.
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), TOP_H));
        self.top_bar(ui, p, bar, &task, &parent, &mut acts);
        ui.painter().hline(rect.x_range(), bar.bottom(), Stroke::new(1.0, p.line));

        // The body: text on the left, properties on the right (or under the text on a narrow page).
        let body = Rect::from_min_max(pos2(rect.left(), bar.bottom() + 1.0), rect.max);
        let wide = is_wide(body.width());
        let (text_rect, props_rect) = if wide {
            (Rect::from_min_max(body.min, pos2(body.right() - PROPS_W, body.bottom())), Some(Rect::from_min_max(pos2(body.right() - PROPS_W, body.top()), body.max)))
        } else {
            (body, None)
        };
        let mut toasts: Vec<String> = Vec::new();
        {
            let mut cui = ui.new_child(UiBuilder::new().id_salt(("page-text", &pg.id)).max_rect(text_rect).layout(Layout::top_down(Align::Min)));
            cui.set_clip_rect(text_rect);
            let area = ScrollArea::vertical().id_salt(("page-scroll", &pg.id, wide)).auto_shrink([false, false]);
            #[cfg(debug_assertions)]
            let area = match (std::env::var_os("PLANORA_DATA_DIR"), std::env::var("PLANORA_SCROLL").ok().and_then(|v| v.parse::<f32>().ok())) {
                (Some(_), Some(px)) => area.vertical_scroll_offset(px),
                _ => area,
            };
            area.show(&mut cui, |ui| {
                let avail = ui.available_width();
                let w = (avail - 64.0).clamp(240.0, TEXT_MAX_W);
                let pad = ((avail - w) / 2.0).max(24.0);
                ui.horizontal_top(|ui| {
                    ui.add_space(pad);
                    ui.vertical(|ui| {
                        ui.set_width(w);
                        ui.add_space(28.0);
                        self.text_column(ui, p, &mut pg, &mut task, w, &mut toasts);
                        // A clicked mention.
                        if let Some(id) = pg.rich.as_mut().and_then(|r| r.open_task.take()) {
                            acts.sub_open = Some(id);
                        }
                        if !wide {
                            ui.add_space(24.0);
                            theme::hairline(ui, p);
                            ui.add_space(20.0);
                            self.props_column(ui, p, &mut pg, &mut task, &pd, &mut acts, w);
                        }
                        ui.add_space(32.0);
                    });
                });
            });
        }
        if let Some(pr) = props_rect {
            ui.painter().rect_filled(pr, 0.0, p.sidebar);
            ui.painter().vline(pr.left(), pr.y_range(), Stroke::new(1.0, p.line));
            let inner = Rect::from_min_max(pr.min + vec2(16.0, 20.0), pr.max - vec2(8.0, 12.0));
            let mut pui = ui.new_child(UiBuilder::new().id_salt(("page-props", &pg.id)).max_rect(inner).layout(Layout::top_down(Align::Min)));
            pui.set_clip_rect(pr);
            ScrollArea::vertical().id_salt(("props-scroll", &pg.id)).auto_shrink([false, false]).show(&mut pui, |ui| {
                let w = ui.available_width() - 8.0;
                ui.set_width(w);
                self.props_column(ui, p, &mut pg, &mut task, &pd, &mut acts, w);
                ui.add_space(16.0);
            });
        }
        for text in toasts {
            self.notify(&ctx, text);
        }

        // An empty title is not kept: it goes back to what it was once the field is left.
        let title_focused = ctx.memory(|m| m.focused()) == Some(egui::Id::unique(("page-title", &pg.id)));
        if task.title.trim().is_empty() && !title_focused && !pg.last_title.is_empty() {
            task.title = pg.last_title.clone();
        } else if !task.title.trim().is_empty() {
            pg.last_title = task.title.clone();
        }
        if task != orig {
            let id = task.id.clone();
            let now = self.now;
            let new = task;
            self.edit_task(&ctx, &id, move |old| {
                *old = new;
                old.updated = now;
            });
        }
        self.run_page_acts(&ctx, pg, acts, parent.map(|x| x.0));
    }

    /// Runs what the page asked for, then puts the page back (or closes it).
    fn run_page_acts(&mut self, ctx: &egui::Context, mut pg: Page, acts: Acts, parent: Option<String>) {
        let id = pg.id.clone();
        // Actions that change other tasks run after the edits of this one were written.
        if let Some(sid) = acts.sub_cycle {
            self.cycle_status(ctx, &sid);
        }
        if let Some((sid, to)) = acts.sub_move {
            if self.data.move_subtask(&id, &sid, to) {
                self.touch_data(ctx);
            }
        }
        if let Some(title) = acts.sub_add.filter(|x| !x.trim().is_empty()) {
            self.add_subtask(ctx, &id, &title);
        }
        if let Some(sid) = acts.sub_delete {
            self.ask_delete(&sid);
        }
        if acts.mark_done {
            self.set_status(ctx, &id, Status::Done);
        }
        if acts.ask_complete {
            self.dialog = Some(Dialog::ConfirmComplete { id: id.clone() });
        }
        if acts.to_task {
            self.convert_to_task(ctx, &id);
        }
        if let Some(idea) = acts.set_idea {
            self.set_idea(ctx, &id, idea);
        }
        if acts.duplicate {
            self.duplicate_task(ctx, &id);
        }
        if acts.make_sub {
            self.dialog = Some(Dialog::PickParent { id: id.clone(), query: String::new(), focus: true });
        }
        if acts.add_sub {
            pg.focus_sub = true;
        }
        let project = self.data.task(&id).map(|t| (t.profile, t.project_id.clone(), t.idea));
        self.editor = Some(pg);
        if acts.delete {
            self.ask_delete(&id);
        } else if acts.back {
            self.page_back(ctx);
        } else if let Some(sid) = acts.sub_open {
            self.flush();
            self.open_editor(&sid);
        } else if acts.open_parent {
            if let Some(pid) = parent {
                self.flush();
                self.open_editor(&pid);
            }
        } else if acts.go_project {
            if let Some((profile, project, idea)) = project {
                let nav = match project {
                    Some(pid) => Nav::Project(pid),
                    None => Nav::Inbox(profile),
                };
                self.go(ctx, nav);
                self.set_tab(idea);
            }
        }
    }

    /// The top bar: back, the path to the task, and the actions menu.
    fn top_bar(&mut self, ui: &mut Ui, p: &Pal, bar: Rect, task: &Task, parent: &Option<(String, String)>, acts: &mut Acts) {
        let t = self.s();
        let is_sub = task.parent_id.is_some();
        let back = Rect::from_center_size(pos2(bar.left() + 24.0 + 15.0, bar.center().y), vec2(30.0, 30.0));
        let mut b = ui.new_child(UiBuilder::new().max_rect(back));
        if widgets::icon_button(&mut b, Icon::ArrowLeft, 30.0, p).on_hover_text(format!("{} (Alt+←)", t.back)).clicked() {
            acts.back = true;
        }
        let menu = Rect::from_center_size(pos2(bar.right() - 24.0 - 15.0, bar.center().y), vec2(30.0, 30.0));
        let mut m = ui.new_child(UiBuilder::new().max_rect(menu));
        let more = widgets::icon_button(&mut m, Icon::Ellipsis, 30.0, p).on_hover_text(t.more_actions);
        widgets::rec(&m, "page-more", more.rect);
        egui::Popup::menu(&more).show(|ui| {
            ui.set_min_width(200.0);
            if !task.is_closed() && ui.button(t.mark_done).clicked() {
                acts.mark_done = true;
                ui.close();
            }
            if is_sub {
                if ui.button(if task.idea { t.separate_idea } else { t.convert_to_task }).clicked() {
                    acts.to_task = true;
                    ui.close();
                }
            } else {
                if ui.button(t.add_subtask).clicked() {
                    acts.add_sub = true;
                    ui.close();
                }
                let blocked = if task.recurrence.is_some() {
                    Some(if task.idea { t.no_subidea_recurring } else { t.no_subtask_recurring })
                } else if self.data.has_subtasks(&task.id) {
                    Some(if task.idea { t.no_subidea_has_subtasks } else { t.no_subtask_has_subtasks })
                } else {
                    None
                };
                let r = ui.add_enabled(blocked.is_none(), egui::Button::new(t.make_subtask));
                if let Some(why) = blocked {
                    r.on_disabled_hover_text(why);
                } else if r.clicked() {
                    acts.make_sub = true;
                    ui.close();
                }
                let kind = ui.button(if task.idea { t.to_task } else { t.to_ideas });
                widgets::rec(ui, "page-kind", kind.rect);
                if kind.clicked() {
                    acts.set_idea = Some(!task.idea);
                    ui.close();
                }
            }
            if ui.button(t.duplicate).clicked() {
                acts.duplicate = true;
                ui.close();
            }
            ui.separator();
            if ui.button(RichText::new(t.delete).color(p.negative)).clicked() {
                acts.delete = true;
                ui.close();
            }
        });

        // Breadcrumbs: project, parent, the task.
        let left = back.right() + 12.0;
        let crumbs = Rect::from_min_max(pos2(left, bar.top()), pos2(menu.left() - 12.0, bar.bottom()));
        let mut c = ui.new_child(UiBuilder::new().max_rect(crumbs).layout(Layout::left_to_right(Align::Center)));
        c.set_clip_rect(crumbs);
        c.spacing_mut().item_spacing.x = 6.0;
        let place = task.project_id.as_deref().and_then(|id| self.project_name(id)).map(str::to_string).unwrap_or_else(|| t.inbox.to_string());
        if crumb(&mut c, &place, p, true) {
            acts.go_project = true;
        }
        if task.idea {
            sep(&mut c, p);
            if crumb(&mut c, t.ideas, p, true) {
                acts.go_project = true;
            }
        }
        if let Some((_, title)) = parent {
            sep(&mut c, p);
            if crumb(&mut c, title, p, true) {
                acts.open_parent = true;
            }
        }
        sep(&mut c, p);
        let shown = if task.title.trim().is_empty() { t.title_hint.to_string() } else { task.title.clone() };
        c.add(egui::Label::new(RichText::new(shown).font(theme::medium(14.0)).color(p.text)).truncate());
    }

    /// Title, description, checklist and the dates line of the left column.
    fn text_column(&mut self, ui: &mut Ui, p: &Pal, pg: &mut Page, task: &mut Task, w: f32, toasts: &mut Vec<String>) {
        let ctx = ui.ctx().clone();
        let t = self.s();

        // Title: a multi-line field without a frame. Enter moves on to the description.
        let title_id = egui::Id::unique(("page-title", &pg.id));
        let r = ui.add(
            egui::TextEdit::multiline(&mut task.title)
                .id(title_id)
                .hint_text(RichText::new(t.title_hint).font(theme::medium(24.0)).color(p.muted))
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .desired_rows(1)
                .desired_width(w)
                .font(theme::medium(24.0))
                .return_key(None::<egui::KeyboardShortcut>),
        );
        if task.title.contains('\n') {
            task.title = task.title.replace('\n', " ");
        }
        if pg.focus_title && task.title.is_empty() {
            r.request_focus();
        }
        pg.focus_title = false;
        if r.has_focus() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
            if let Some(rich) = &mut pg.rich {
                rich.focus_start();
            }
        }
        ui.add_space(10.0);

        // Description.
        if let Some(rich) = &mut pg.rich {
            let env = Env { t, dir: &self.dir, task_id: &task.id, data: &self.data };
            if let Some(md) = rich.show(ui, p, &env, toasts) {
                task.description = md;
            }
        }

        // Checklist.
        ui.add_space(12.0);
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
                let box_r = Rect::from_center_size(r.center(), vec2(16.0, 16.0));
                widgets::check_box(ui.painter(), box_r, c.done, p);
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    c.done = !c.done;
                }
                let col = if c.done { p.muted } else { p.text };
                ui.add(egui::TextEdit::singleline(&mut c.text).desired_width(w - 80.0).align(egui::Align2::LEFT_CENTER).frame(egui::Frame::NONE).text_color(col).font(theme::reg(14.0)));
                if widgets::icon_button(ui, Icon::X, 24.0, p).clicked() {
                    remove_item = Some(i);
                }
            });
        }
        if let Some(i) = remove_item {
            task.checklist.remove(i);
        }
        if add_row(ui, p, w, t.add_item_hint, t.add, &mut pg.new_check, "pg-new-check", false) {
            commit_check(&mut task.checklist, &mut pg.new_check);
        }

        ui.add_space(28.0);
        self.activity(ui, p, pg, task, w);
        ui.add_space(24.0);
    }

    // ───────────────────────── opening, history, closing ─────────────────────────

    /// Opens the page of a task. A page that is already open stays in the history, so Back returns to it.
    pub fn open_editor(&mut self, id: &str) {
        if self.data.task(id).is_none() {
            return;
        }
        let mut history = Vec::new();
        if let Some(cur) = self.editor.take() {
            if cur.id == id {
                self.editor = Some(cur);
                return;
            }
            self.leave_page(&cur);
            history = cur.history.clone();
            history.push(cur.id.clone());
        }
        self.begin_page(id, history);
    }

    fn begin_page(&mut self, id: &str, history: Vec<String>) {
        let mut pg = Page::new(id.to_string());
        pg.history = history;
        self.editor = Some(pg);
        self.selected = Some(id.to_string());
        self.day_panel = None;
    }

    /// What happens to a page that is left: the changes are written and pictures nothing refers to are deleted.
    fn leave_page(&mut self, pg: &Page) {
        if let Some(task) = self.data.task_mut(&pg.id) {
            if task.title.trim().is_empty() && !pg.last_title.is_empty() {
                task.title = pg.last_title.clone();
                self.data_dirty = Some(0.0);
            }
        }
        // A new title reaches the mentions before the save.
        if self.data.refresh_mentions() {
            self.data_dirty = Some(0.0);
        }
        self.flush();
        super::rich_text::images::sweep_task(&self.dir, &pg.id, &self.data);
    }

    /// Closes the page and shows the list that is under it.
    pub fn close_page(&mut self) {
        if let Some(pg) = self.editor.take() {
            self.leave_page(&pg);
        }
    }

    /// Back: to the task the page was reached from, or to the list.
    pub fn page_back(&mut self, ctx: &egui::Context) {
        let Some(mut pg) = self.editor.take() else { return };
        let target = pg.back_target(|id| self.data.task(id).is_some());
        self.leave_page(&pg);
        if let Some(id) = target {
            self.begin_page(&id, std::mem::take(&mut pg.history));
        }
        ctx.request_repaint();
    }
}

fn sep(ui: &mut Ui, p: &Pal) {
    let (r, _) = ui.allocate_exact_size(vec2(14.0, 20.0), Sense::hover());
    widgets::icon(ui.painter(), Icon::ChevronRight, r.center(), 14.0, p.muted);
}

/// A clickable crumb. Returns `true` when it was clicked.
fn crumb(ui: &mut Ui, text: &str, p: &Pal, click: bool) -> bool {
    let g = ui.painter().layout_no_wrap(text.to_string(), theme::reg(14.0), p.text2);
    let w = g.size().x.min(180.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w + 12.0, 28.0), if click { Sense::click() } else { Sense::hover() });
    let hov = theme::fade(ui, resp.id.with("hover"), resp.hovered());
    ui.painter().rect_filled(r, 6.0, theme::alpha(p.raised, (hov * 255.0) as u8));
    let shown = super::calendar_view::fit_text(ui.painter(), text, theme::reg(14.0), theme::mix(p.text2, p.text, hov), w, None);
    ui.painter().galley(pos2(r.left() + 6.0, r.center().y - shown.size().y / 2.0), shown, p.text2);
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_properties_go_under_the_text_below_860_px() {
        assert!(is_wide(880.0));
        assert!(is_wide(860.0));
        assert!(!is_wide(859.0));
        assert!(!is_wide(660.0));
    }

    #[test]
    fn back_walks_the_history_and_skips_vanished_tasks() {
        let mut pg = Page::new("c".into());
        pg.history = vec!["a".into(), "gone".into(), "b".into()];
        let exists = |id: &str| id != "gone";
        assert_eq!(pg.back_target(exists).as_deref(), Some("b"));
        assert_eq!(pg.back_target(exists).as_deref(), Some("a"));
        assert_eq!(pg.back_target(exists), None);
        assert!(pg.history.is_empty());
    }
}
