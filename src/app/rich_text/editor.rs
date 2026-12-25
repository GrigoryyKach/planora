//! The description editor: a column of blocks, each its own text field, with a format bar, keyboard rules and
//! pictures between the paragraphs.

use super::blocks::{numbers, parse, serialize, Block, Kind};
use super::images::{self, ImageCache, ImportError, Tex};
use super::layout;
use super::mentions::{self, Mention};
use super::ops::{self, Caret, Moved};
use crate::app::widgets::{self, Icon};
use crate::model::{Data, Task};
use crate::strings::S;
use crate::theme::{self, Pal};
use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{self, pos2, vec2, Align2, Color32, Context, CursorIcon, Event, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui};
use std::collections::HashMap;
use std::path::Path;

/// What the editor needs to know about the task it edits.
pub struct Env<'a> {
    pub t: &'static S,
    pub dir: &'a Path,
    pub task_id: &'a str,
    /// The tasks an "@" mention can point to.
    pub data: &'a Data,
}

/// The open "@" list: the block, the position of the "@", the cursor, and where the cursor is on screen.
struct MentionList {
    block: u64,
    at: usize,
    cursor: usize,
    query: String,
    sel: usize,
    caret: Rect,
}

const LIST_W: f32 = 340.0;
const LIST_ROW_H: f32 = 32.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tool {
    Mark(&'static str),
    Link,
    Kind(Kind),
    Image,
}

struct Focus {
    id: u64,
    sel: (usize, usize),
}

enum Act {
    Remove(usize),
    Select(u64),
}

pub struct RichEditor {
    pub blocks: Vec<Block>,
    task_id: String,
    /// The Markdown last reported to the caller (or the one the page opened with).
    synced: String,
    /// A cursor to place before the next frame draws.
    focus: Option<Focus>,
    /// The picture or rule the arrow keys and Delete act on.
    selected: Option<u64>,
    /// The last text block the cursor was in, with its selection: the format bar works on it after it took the focus.
    active: Option<(u64, (usize, usize))>,
    /// Row of the cursor and the last row of each block, from the previous frame.
    rows: HashMap<u64, (usize, usize)>,
    toolbar: Rect,
    mention: Option<MentionList>,
    /// The "@" (block, position) whose list was closed with Esc.
    dismissed: Option<(u64, usize)>,
    /// Where the list was drawn: the pointer on it keeps it open.
    list_rect: Rect,
    /// The cursor of each block on the previous frame, to tell which way it moved.
    carets: HashMap<u64, usize>,
    /// A clicked mention: the page of this task is to be opened.
    pub open_task: Option<String>,
}

fn take(ctx: &Context, mods: Modifiers, key: Key) -> bool {
    ctx.input_mut(|i| {
        let before = i.events.len();
        i.events.retain(|e| !matches!(e, Event::Key { key: k, pressed: true, modifiers: m, .. } if *k == key && m.matches_exact(mods)));
        i.events.len() != before
    })
}

impl RichEditor {
    pub fn new(task_id: &str, md: &str) -> Self {
        let mut blocks = parse(md);
        ops::normalize(&mut blocks);
        let synced = serialize(&blocks);
        RichEditor {
            blocks,
            task_id: task_id.to_string(),
            synced,
            focus: None,
            selected: None,
            active: None,
            rows: HashMap::new(),
            toolbar: Rect::NOTHING,
            mention: None,
            dismissed: None,
            list_rect: Rect::NOTHING,
            carets: HashMap::new(),
            open_task: None,
        }
    }

    /// Puts the cursor at the start of the first block (Enter in the title).
    pub fn focus_start(&mut self) {
        if let Some(b) = self.blocks.first() {
            self.focus = Some(Focus { id: b.id, sel: (0, 0) });
        }
    }

    /// Esc: closes the "@" list and nothing else, the cursor stays. `false` when no list is shown.
    pub fn dismiss_mention(&mut self) -> bool {
        if self.list_rect == Rect::NOTHING {
            return false;
        }
        let Some(m) = self.mention.take() else { return false };
        self.dismissed = Some((m.block, m.at));
        self.list_rect = Rect::NOTHING;
        // egui lets go of the text field on Esc: take it back.
        self.focus = Some(Focus { id: m.block, sel: (m.cursor, m.cursor) });
        true
    }

    fn fid(&self, block: u64) -> Id {
        Id::unique(("planora-rich", &self.task_id, block))
    }

    fn index_of(&self, block: u64) -> Option<usize> {
        self.blocks.iter().position(|b| b.id == block)
    }

    fn focused(&self, ctx: &Context) -> Option<usize> {
        let f = ctx.memory(|m| m.focused())?;
        self.blocks.iter().position(|b| self.fid(b.id) == f)
    }

    /// Some other field (the title, a link, a dialog) has the keyboard.
    fn elsewhere(&self, ctx: &Context) -> bool {
        ctx.memory(|m| m.focused()).is_some_and(|f| !self.blocks.iter().any(|b| self.fid(b.id) == f))
    }

    fn selection(&self, ctx: &Context, idx: usize) -> (usize, usize) {
        let id = self.fid(self.blocks[idx].id);
        let len = ops::char_len(&self.blocks[idx].text);
        match TextEditState::load(ctx, id).and_then(|s| s.cursor.char_range()) {
            Some(r) => {
                let [a, b] = r.sorted_cursors();
                (a.index.0.min(len), b.index.0.min(len))
            }
            None => (len, len),
        }
    }

    fn set_caret(&mut self, c: Caret) {
        self.selected = None;
        self.focus = Some(Focus { id: self.blocks[c.block].id, sel: (c.pos, c.pos) });
    }

    fn select_block(&mut self, ctx: &Context, idx: usize) {
        self.selected = Some(self.blocks[idx].id);
        if let Some(f) = ctx.memory(|m| m.focused()) {
            ctx.memory_mut(|m| m.surrender_focus(f));
        }
    }

    fn apply_move(&mut self, ctx: &Context, m: Moved) {
        match m {
            Moved::Caret(c) => self.set_caret(c),
            Moved::Select(i) => self.select_block(ctx, i),
        }
    }

    // ───────────────────────── keys, paste and drops ─────────────────────────

    fn keys(&mut self, ctx: &Context, env: &Env, out: &mut Vec<String>) {
        if let Some(i) = self.focused(ctx) {
            if !self.mention_keys(ctx, env, i) {
                self.text_keys(ctx, i);
            }
        } else if let Some(i) = self.selected.and_then(|id| self.index_of(id)) {
            let none = Modifiers::NONE;
            if take(ctx, none, Key::Backspace) || take(ctx, none, Key::Delete) {
                let c = ops::remove_block(&mut self.blocks, i);
                self.set_caret(c);
            } else if take(ctx, none, Key::ArrowUp) {
                if let Some(m) = ops::vertical(&mut self.blocks, i, true, 0) {
                    self.apply_move(ctx, m);
                }
            } else if take(ctx, none, Key::ArrowDown) || take(ctx, none, Key::Enter) {
                if let Some(m) = ops::vertical(&mut self.blocks, i, false, 0) {
                    self.apply_move(ctx, m);
                }
            }
        }
        if self.elsewhere(ctx) {
            return;
        }
        let pasted: Vec<_> = ctx.input(|i| i.events.iter().filter_map(|e| if let Event::PasteImage(img) = e { Some(img.clone()) } else { None }).collect());
        for img in pasted {
            let r = images::import_color_image(env.dir, env.task_id, &img);
            self.add_image(ctx, env, r, out);
        }
        let dropped: Vec<_> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        for path in dropped.into_iter().filter(|p| images::is_image_name(&p.to_string_lossy())) {
            let r = images::import_file(env.dir, env.task_id, &path);
            self.add_image(ctx, env, r, out);
        }
    }

    /// Arrows, Enter and Tab while the "@" list is shown.
    fn mention_keys(&mut self, ctx: &Context, env: &Env, i: usize) -> bool {
        let Some(m) = self.mention.as_mut().filter(|m| m.block == self.blocks[i].id) else { return false };
        let found = mentions::candidates(env.data, &m.query, env.task_id);
        if found.is_empty() {
            return false;
        }
        let none = Modifiers::NONE;
        let n = found.len();
        if take(ctx, none, Key::ArrowUp) {
            m.sel = (m.sel + n - 1) % n;
        } else if take(ctx, none, Key::ArrowDown) {
            m.sel = (m.sel + 1) % n;
        } else if take(ctx, none, Key::Enter) || take(ctx, none, Key::Tab) {
            let t = found[m.sel.min(n - 1)];
            self.pick_mention(t);
        } else {
            return false;
        }
        true
    }

    /// Replaces "@query" with the mention of `task`.
    fn pick_mention(&mut self, task: &Task) {
        let Some(m) = self.mention.take() else { return };
        self.list_rect = Rect::NOTHING;
        let Some(i) = self.index_of(m.block) else { return };
        let (text, pos) = mentions::insert(&self.blocks[i].text, m.at, m.cursor, &task.title, &task.id);
        self.blocks[i].text = text;
        self.carets.insert(m.block, pos);
        self.focus = Some(Focus { id: m.block, sel: (pos, pos) });
    }

    /// A mention is one character to Backspace and Delete, and to the word-wise variants.
    fn delete_mention(&mut self, ctx: &Context, i: usize, at: usize) -> bool {
        if self.blocks[i].kind == Kind::Code {
            return false;
        }
        let text = &self.blocks[i].text;
        let chars: Vec<char> = text.chars().collect();
        let found = mentions::find(text);
        let blank = |r: std::ops::Range<usize>| chars[r].iter().all(|c| c.is_whitespace());
        for mods in [Modifiers::NONE, Modifiers::SHIFT, Modifiers::COMMAND, Modifiers::ALT] {
            let word = mods == Modifiers::COMMAND || mods == Modifiers::ALT;
            for (key, back) in [(Key::Backspace, true), (Key::Delete, false)] {
                let hit = found.iter().find_map(|m| {
                    if back {
                        (m.all.end == at || word && m.all.end < at && blank(m.all.end..at)).then(|| (m.all.start, at))
                    } else {
                        (m.all.start == at || word && m.all.start > at && blank(at..m.all.start)).then(|| (at, m.all.end))
                    }
                });
                let Some((from, to)) = hit else { continue };
                if take(ctx, mods, key) {
                    let range = ops::byte_at(text, from)..ops::byte_at(text, to);
                    self.blocks[i].text.replace_range(range, "");
                    self.focus = Some(Focus { id: self.blocks[i].id, sel: (from, from) });
                    return true;
                }
            }
        }
        false
    }

    fn text_keys(&mut self, ctx: &Context, i: usize) {
        let (s, e) = self.selection(ctx, i);
        let kind = self.blocks[i].kind;
        let (none, shift, cmd) = (Modifiers::NONE, Modifiers::SHIFT, Modifiers::COMMAND);
        if s == e && self.delete_mention(ctx, i, s) {
            return;
        }
        let tools: [(Modifiers, Key, Tool); 5] = [
            (cmd, Key::B, Tool::Mark("**")),
            (cmd, Key::I, Tool::Mark("*")),
            (cmd | shift, Key::X, Tool::Mark("~~")),
            (cmd, Key::E, Tool::Mark("`")),
            (cmd, Key::K, Tool::Link),
        ];
        for (m, k, tool) in tools {
            if take(ctx, m, k) {
                self.apply_tool(tool, i, (s, e));
                return;
            }
        }
        if take(ctx, none, Key::Enter) {
            let c = ops::enter(&mut self.blocks, i, s, e);
            self.set_caret(c);
            return;
        }
        let deeper = take(ctx, none, Key::Tab);
        if deeper || take(ctx, shift, Key::Tab) {
            ops::indent(&mut self.blocks, i, deeper);
            self.focus = Some(Focus { id: self.blocks[i].id, sel: (s, e) });
            return;
        }
        if s == e && s == 0 && take(ctx, none, Key::Backspace) {
            if let Some(m) = ops::backspace_at_start(&mut self.blocks, i) {
                self.apply_move(ctx, m);
            }
            return;
        }
        if s == e {
            let (row, last) = self.rows.get(&self.blocks[i].id).copied().unwrap_or((1, 0));
            let col = ops::column(&self.blocks[i].text, s);
            if row == 0 && take(ctx, none, Key::ArrowUp) {
                if let Some(m) = ops::vertical(&mut self.blocks, i, true, col) {
                    self.apply_move(ctx, m);
                }
            } else if row == last && take(ctx, none, Key::ArrowDown) {
                let _ = kind;
                if let Some(m) = ops::vertical(&mut self.blocks, i, false, col) {
                    self.apply_move(ctx, m);
                }
            }
        }
    }

    fn apply_tool(&mut self, tool: Tool, i: usize, sel: (usize, usize)) {
        let id = self.blocks[i].id;
        match tool {
            Tool::Mark(m) if self.blocks[i].kind != Kind::Code => {
                let e = ops::toggle_mark(&self.blocks[i].text, sel, m);
                self.blocks[i].text = e.text;
                self.focus = Some(Focus { id, sel: e.sel });
            }
            Tool::Link if self.blocks[i].kind != Kind::Code => {
                let e = ops::make_link(&self.blocks[i].text, sel);
                self.blocks[i].text = e.text;
                self.focus = Some(Focus { id, sel: e.sel });
            }
            Tool::Kind(k) => {
                ops::toggle_kind(&mut self.blocks, i, k);
                self.focus = Some(Focus { id, sel });
            }
            _ => {}
        }
    }

    /// Where a new picture goes: at the cursor, or after the last block.
    fn insert_point(&self, ctx: &Context) -> (usize, usize) {
        if let Some(i) = self.focused(ctx) {
            return (i, self.selection(ctx, i).0);
        }
        if let Some(i) = self.selected.and_then(|id| self.index_of(id)) {
            return (i, 0);
        }
        if let Some((id, sel)) = self.active {
            if let Some(i) = self.index_of(id) {
                return (i, sel.0.min(ops::char_len(&self.blocks[i].text)));
            }
        }
        let last = self.blocks.len() - 1;
        (last, ops::char_len(&self.blocks[last].text))
    }

    fn add_image(&mut self, ctx: &Context, env: &Env, stored: Result<String, ImportError>, out: &mut Vec<String>) {
        match stored {
            Ok(rel) => {
                let (i, pos) = self.insert_point(ctx);
                let c = ops::insert_image(&mut self.blocks, i, pos, &rel);
                self.set_caret(c);
            }
            Err(ImportError::TooBig) => out.push(env.t.image_too_big.to_string()),
            Err(_) => out.push(env.t.image_failed.to_string()),
        }
    }

    // ───────────────────────── drawing ─────────────────────────

    /// Draws the editor. Returns the new Markdown when the text changed.
    pub fn show(&mut self, ui: &mut Ui, p: &Pal, env: &Env, out: &mut Vec<String>) -> Option<String> {
        let saved = ui.spacing().clone();
        // Blocks sit close together: the gaps are set per block kind below, and a row is as high as its text.
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.spacing_mut().interact_size.y = 18.0;
        let md = self.show_blocks(ui, p, env, out);
        *ui.spacing_mut() = saved;
        md
    }

    fn show_blocks(&mut self, ui: &mut Ui, p: &Pal, env: &Env, out: &mut Vec<String>) -> Option<String> {
        let ctx = ui.ctx().clone();
        ops::normalize(&mut self.blocks);
        self.keys(&ctx, env, out);
        ops::normalize(&mut self.blocks);
        self.format_bar(ui, p, env, out);
        ui.add_space(4.0);

        let nums = numbers(&self.blocks);
        let single_empty = self.blocks.len() == 1 && self.blocks[0].kind == Kind::Paragraph && self.blocks[0].text.is_empty();
        let mut acts: Vec<Act> = Vec::new();
        for idx in 0..self.blocks.len() {
            match self.blocks[idx].kind {
                Kind::Image => self.image_block(ui, p, env, idx, &mut acts, out),
                Kind::Rule => self.rule_block(ui, p, idx, &mut acts),
                _ => self.text_block(ui, p, env, idx, nums[idx], single_empty, out),
            }
        }
        self.mention_list(ui, p, env);
        // The empty space under the last block puts the cursor into it.
        let rest = ui.allocate_response(vec2(ui.available_width(), 40.0), Sense::click());
        if rest.clicked() {
            let last = self.blocks.len() - 1;
            if !self.blocks[last].kind.is_text() || (self.blocks[last].kind != Kind::Paragraph && !self.blocks[last].text.is_empty()) {
                self.blocks.push(Block::paragraph(""));
            }
            let last = self.blocks.len() - 1;
            let end = ops::char_len(&self.blocks[last].text);
            self.set_caret(Caret { block: last, pos: end });
        }
        for a in acts {
            match a {
                Act::Remove(i) if i < self.blocks.len() => {
                    let c = ops::remove_block(&mut self.blocks, i);
                    self.set_caret(c);
                }
                Act::Select(id) => {
                    if let Some(i) = self.index_of(id) {
                        self.select_block(&ctx, i);
                    }
                }
                _ => {}
            }
        }

        // Which block the format bar works on.
        if let Some(i) = self.focused(&ctx) {
            self.active = Some((self.blocks[i].id, self.selection(&ctx, i)));
            self.selected = None;
        } else if self.elsewhere(&ctx) {
            self.active = None;
        } else if ctx.input(|i| i.pointer.any_pressed()) {
            let on_bar = ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| self.toolbar.contains(p));
            if !on_bar {
                self.active = None;
            }
        }

        let md = serialize(&self.blocks);
        if md != self.synced {
            self.synced = md.clone();
            return Some(md);
        }
        None
    }

    fn format_bar(&mut self, ui: &mut Ui, p: &Pal, env: &Env, out: &mut Vec<String>) {
        let ctx = ui.ctx().clone();
        let t = env.t;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
        self.toolbar = rect;
        let Some((active_id, active_sel)) = self.active else { return };
        let active_kind = self.index_of(active_id).map(|i| self.blocks[i].kind);
        let cmd = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
        let groups: [&[(Icon, &str, String, Tool)]; 4] = [
            &[
                (Icon::Bold, t.fmt_bold, format!("{cmd}+B"), Tool::Mark("**")),
                (Icon::Italic, t.fmt_italic, format!("{cmd}+I"), Tool::Mark("*")),
                (Icon::Strikethrough, t.fmt_strike, format!("{cmd}+Shift+X"), Tool::Mark("~~")),
                (Icon::Code, t.fmt_code, format!("{cmd}+E"), Tool::Mark("`")),
            ],
            &[(Icon::Heading1, t.fmt_h1, "# ".into(), Tool::Kind(Kind::Heading(1))), (Icon::Heading2, t.fmt_h2, "## ".into(), Tool::Kind(Kind::Heading(2)))],
            &[
                (Icon::List, t.fmt_bullets, "- ".into(), Tool::Kind(Kind::Bullet)),
                (Icon::ListOrdered, t.fmt_numbers, "1. ".into(), Tool::Kind(Kind::Numbered)),
                (Icon::ListChecks, t.fmt_todos, "[] ".into(), Tool::Kind(Kind::Todo(false))),
                (Icon::TextQuote, t.fmt_quote, "> ".into(), Tool::Kind(Kind::Quote)),
            ],
            &[(Icon::Link, t.fmt_link, format!("{cmd}+K"), Tool::Link), (Icon::Image, t.fmt_image, format!("{cmd}+V"), Tool::Image)],
        ];
        let mut x = rect.left() + 2.0;
        let mut clicked: Option<Tool> = None;
        for (g, group) in groups.iter().enumerate() {
            if g > 0 {
                ui.painter().vline(x + 4.0, Rect::from_center_size(pos2(x + 4.0, rect.center().y), vec2(0.0, 16.0)).y_range(), Stroke::new(1.0, p.line));
                x += 10.0;
            }
            for (icon, tip, key, tool) in group.iter() {
                let r = Rect::from_min_size(pos2(x, rect.center().y - 14.0), vec2(28.0, 28.0));
                x += 30.0;
                let resp = ui.interact(r, Id::unique(("fmt", &self.task_id, icon.name())), Sense::CLICK);
                let on = matches!(tool, Tool::Kind(k) if active_kind.is_some_and(|a| a == *k || matches!((a, *k), (Kind::Todo(_), Kind::Todo(_)))));
                let hover = theme::fade(ui, resp.id.with("hover"), resp.hovered());
                let fill = if on { theme::mix(p.raised, p.raised_hi, hover) } else { theme::alpha(p.raised, (hover * 255.0) as u8) };
                ui.painter().rect_filled(r, theme::R_CONTROL as f32, fill);
                let col = if on { p.accent } else { theme::mix(p.text2, p.text, hover) };
                widgets::icon(ui.painter(), *icon, r.center(), 16.0, col);
                let tip = if key.is_empty() { tip.to_string() } else { format!("{tip} ({key})") };
                if resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip).clicked() {
                    clicked = Some(*tool);
                }
            }
        }
        let Some(tool) = clicked else { return };
        if tool == Tool::Image {
            let filter = t.images_filter;
            if let Some(path) = rfd::FileDialog::new().add_filter(filter, &images::EXTENSIONS).pick_file() {
                let r = images::import_file(env.dir, env.task_id, &path);
                self.add_image(&ctx, env, r, out);
            }
        } else if let Some(i) = self.index_of(active_id) {
            self.apply_tool(tool, i, active_sel);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn text_block(&mut self, ui: &mut Ui, p: &Pal, env: &Env, idx: usize, num: u32, hint: bool, out: &mut Vec<String>) {
        let ctx = ui.ctx().clone();
        let (bid, kind, level) = (self.blocks[idx].id, self.blocks[idx].kind, self.blocks[idx].level);
        let tid = self.fid(bid);
        let (size, line_h) = layout::metrics(kind);
        if idx > 0 {
            let prev = self.blocks[idx - 1].kind;
            ui.add_space(match kind {
                Kind::Heading(1) => 22.0,
                Kind::Heading(2) => 18.0,
                Kind::Heading(_) => 14.0,
                k if k.is_list() && prev.is_list() => 2.0,
                k if k.is_list() => 8.0,
                _ if prev.is_list() => 12.0,
                _ => 10.0,
            });
        }
        let mut scroll = false;
        if let Some(f) = self.focus.take_if(|f| f.id == bid) {
            ctx.memory_mut(|m| m.request_focus(tid));
            let mut st = TextEditState::load(&ctx, tid).unwrap_or_default();
            st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(f.sel.0), CCursor::new(f.sel.1))));
            st.store(&ctx, tid);
            scroll = true;
        }
        let deco = match kind {
            Kind::Bullet | Kind::Numbered | Kind::Todo(_) => 24.0,
            Kind::Quote => 16.0,
            _ => 0.0,
        };
        let mut toggle = false;
        let mut sel_after = None;
        let blk = &mut self.blocks[idx];
        let rows = &mut self.rows;
        let pal = *p;
        let output = ui
            .horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(level as f32 * 24.0);
                if deco > 0.0 {
                    let (r, resp) = ui.allocate_exact_size(vec2(deco, line_h), Sense::click());
                    let c = pos2(r.left() + 8.0, r.top() + line_h / 2.0);
                    match kind {
                        Kind::Bullet => {
                            match level {
                                0 => ui.painter().circle_filled(c, 2.5, pal.text2),
                                1 => ui.painter().circle_stroke(c, 2.5, Stroke::new(1.3, pal.text2)),
                                _ => ui.painter().rect_filled(Rect::from_center_size(c, vec2(5.0, 5.0)), 1.0, pal.text2),
                            };
                        }
                        Kind::Numbered => {
                            ui.painter().text(pos2(r.right() - 6.0, c.y), Align2::RIGHT_CENTER, format!("{num}."), theme::reg(size), pal.text2);
                        }
                        Kind::Todo(done) => {
                            widgets::check_box(ui.painter(), Rect::from_center_size(c, vec2(16.0, 16.0)), done, &pal);
                            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                toggle = true;
                            }
                        }
                        _ => {}
                    }
                }
                let width = ui.available_width();
                let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, wrap: f32| {
                    let job = layout::job(text.as_str(), kind, &pal, wrap, &|id| env.data.task(id).is_some());
                    ui.fonts_mut(|f| f.layout_job(job))
                };
                let font = if matches!(kind, Kind::Heading(_)) { theme::medium(size) } else if kind == Kind::Code { theme::mono(size) } else { theme::reg(size) };
                let mut edit = |ui: &mut Ui, w: f32| {
                    let mut te = egui::TextEdit::multiline(&mut blk.text)
                        .id(tid)
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::ZERO)
                        .desired_rows(1)
                        .desired_width(w)
                        .font(font.clone())
                        .lock_focus(true)
                        .return_key(egui::KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
                        .layouter(&mut layouter);
                    if hint {
                        te = te.hint_text(egui::RichText::new(env.t.description_hint).font(font.clone()).color(pal.muted));
                    }
                    te.show(ui)
                };
                if kind == Kind::Code {
                    egui::Frame::new().fill(pal.raised).corner_radius(8.0).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| edit(ui, width - 24.0)).inner
                } else {
                    edit(ui, width)
                }
            })
            .inner;
        let r = &output.response;
        if scroll {
            r.scroll_to_me(None);
        }
        if kind == Kind::Quote {
            let bar = Rect::from_min_max(pos2(r.rect.left() - 12.0, r.rect.top()), pos2(r.rect.left() - 9.0, r.rect.bottom()));
            ui.painter().rect_filled(bar, 1.5, p.line_hi);
        }
        let found = if kind == Kind::Code { Vec::new() } else { mentions::find(&blk.text) };
        let pointer = r.clicked() || r.dragged() || r.is_pointer_button_down_on();
        let mut caret = None;
        if r.has_focus() {
            if let Some(cr) = output.cursor_range {
                // The cursor never stops inside a mention.
                let prev = if pointer { None } else { self.carets.get(&bid).copied() };
                let primary = mentions::snap(&found, prev, cr.primary.index.0);
                let secondary = if cr.secondary.index == cr.primary.index { primary } else { mentions::snap(&found, None, cr.secondary.index.0) };
                if (primary, secondary) != (cr.primary.index.0, cr.secondary.index.0) {
                    let mut st = TextEditState::load(&ctx, tid).unwrap_or_default();
                    st.cursor.set_char_range(Some(CCursorRange { primary: CCursor::new(primary), secondary: CCursor::new(secondary), h_pos: None }));
                    st.store(&ctx, tid);
                    ctx.request_repaint();
                }
                self.carets.insert(bid, primary);
                caret = Some((primary, output.galley.pos_from_cursor(CCursor::new(primary)).translate(output.galley_pos.to_vec2())));
            }
        }
        if r.has_focus() {
            if let Some(cr) = output.cursor_range {
                let [a, b] = cr.sorted_cursors();
                sel_after = Some((a.index.0, b.index.0));
                let cur = output.galley.layout_from_cursor(cr.primary);
                rows.insert(bid, (cur.row, output.galley.rows.len().saturating_sub(1)));
            }
        }
        let _ = sel_after;
        // Ctrl+click opens a link.
        if r.hovered() && ui.input(|i| i.modifiers.command) {
            if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                let cursor = output.galley.cursor_from_pos(pos - output.galley_pos);
                let byte = ops::byte_at(&blk.text, cursor.index.0);
                if let Some(url) = layout::link_at(&blk.text, byte).filter(|u| !u.starts_with(mentions::SCHEME)) {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    if r.clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(crate::app::task_props::normalize_url(&url)));
                    }
                }
            }
        }
        if r.changed() {
            let cursor = output.cursor_range.map_or(0, |c| c.primary.index.0);
            if let Some(pos) = ops::apply_shortcut(blk, cursor) {
                let mut st = TextEditState::load(&ctx, tid).unwrap_or_default();
                st.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(pos))));
                st.store(&ctx, tid);
            }
        }
        if toggle {
            if let Kind::Todo(d) = blk.kind {
                blk.kind = Kind::Todo(!d);
            }
        }
        #[cfg(test)]
        for m in &found {
            if let Some(rect) = label_rects(&output.galley, output.galley_pos, m).into_iter().reduce(Rect::union) {
                widgets::rec(ui, &format!("mention-{}", m.id), rect);
            }
        }
        // A click on a mention opens its task. Only the drawn label counts, not the empty rest of the line.
        if r.hovered() {
            let hit = ui.input(|i| i.pointer.hover_pos()).and_then(|pos| found.iter().find(|m| label_rects(&output.galley, output.galley_pos, m).iter().any(|r| r.contains(pos))));
            if let Some(m) = hit {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
                let task = env.data.task(&m.id);
                let gone = if env.data.trash.iter().any(|e| e.tasks.iter().any(|t| t.id == m.id)) { env.t.mention_trashed } else { env.t.mention_gone };
                let tip = task.map_or(gone, |t| if t.idea { env.t.mention_open_idea } else { env.t.mention_open });
                if r.clicked() && !ui.input(|i| i.modifiers.shift) {
                    match task {
                        Some(t) => self.open_task = Some(t.id.clone()),
                        None => out.push(gone.to_string()),
                    }
                }
                egui::Response::clone(r).on_hover_text_at_pointer(tip);
            }
        }
        // The list opens from typing only; once open it follows the cursor.
        let open = self.mention.as_ref().filter(|m| m.block == bid).map(|m| (m.at, m.query.clone(), m.sel));
        if r.changed() && self.dismissed.is_some_and(|(b, at)| b == bid && blk.text.chars().nth(at) != Some('@')) {
            self.dismissed = None;
        }
        if let Some((cursor, rect)) = caret.filter(|_| r.changed() || open.is_some()) {
            // A Markdown shortcut may just have changed the block and moved the cursor: look again next time.
            let q = (blk.kind != Kind::Code).then(|| mentions::query(&blk.text, cursor)).flatten();
            match q.filter(|(at, _)| self.dismissed != Some((bid, *at)) && (r.changed() || open.as_ref().is_some_and(|o| o.0 == *at))) {
                Some((at, query)) => {
                    let sel = open.filter(|o| o.0 == at && o.1 == query).map_or(0, |o| o.2);
                    self.mention = Some(MentionList { block: bid, at, cursor, query, sel, caret: rect });
                }
                None if open.is_some() => {
                    self.mention = None;
                    self.list_rect = Rect::NOTHING;
                }
                None => {}
            }
        }
    }

    /// The list of tasks under (or above) the cursor.
    fn mention_list(&mut self, ui: &mut Ui, p: &Pal, env: &Env) {
        let ctx = ui.ctx().clone();
        let Some(m) = &self.mention else { return };
        // A click on a row takes the focus from the text for a moment: the pointer on the list keeps it open.
        let focused = ctx.memory(|mem| mem.focused()) == Some(self.fid(m.block));
        let on_list = ctx.input(|i| i.pointer.interact_pos()).is_some_and(|pos| self.list_rect.contains(pos));
        if !(focused || on_list || self.focus.is_some()) || self.index_of(m.block).is_none() {
            self.mention = None;
            self.list_rect = Rect::NOTHING;
            return;
        }
        let found = mentions::candidates(env.data, &m.query, env.task_id);
        let caret = m.caret;
        if found.is_empty() || !ui.clip_rect().contains(caret.center()) {
            self.list_rect = Rect::NOTHING;
            return;
        }
        let screen = ctx.content_rect();
        let h = found.len() as f32 * LIST_ROW_H + 10.0;
        let y = if caret.bottom() + 4.0 + h <= screen.bottom() { caret.bottom() + 4.0 } else { (caret.top() - 4.0 - h).max(screen.top()) };
        let x = caret.left().min(screen.right() - LIST_W - 8.0).max(screen.left() + 8.0);
        let sel = m.sel.min(found.len() - 1);
        let mut picked = None;
        let mut hovered = None;
        let area = egui::Area::new(Id::unique("mention-list")).order(egui::Order::Foreground).fixed_pos(pos2(x, y)).show(&ctx, |ui| {
            egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.line_hi)).corner_radius(theme::R_CARD).inner_margin(egui::Margin::same(4)).shadow(theme::shadow_for(p)).show(ui, |ui| {
                ui.set_width(LIST_W - 10.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                for (i, t) in found.iter().enumerate() {
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), LIST_ROW_H), Sense::hover());
                    let resp = ui.interact(rect, Id::unique(("mention-row", &t.id)), Sense::CLICK);
                    widgets::rec(ui, &format!("mention-row-{}", t.id), rect);
                    if resp.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                        hovered = Some(i);
                    }
                    if i == sel {
                        ui.painter().rect_filled(rect, theme::R_CONTROL as f32, p.raised);
                    }
                    let mark = pos2(rect.left() + 14.0, rect.center().y);
                    if t.idea {
                        widgets::icon(ui.painter(), Icon::Lightbulb, mark, 16.0, p.muted);
                    } else {
                        widgets::status_mark(ui.painter(), mark, t.status, t.is_closed(), p);
                    }
                    let place = match env.data.parent_of(t) {
                        Some(parent) => parent.title.clone(),
                        None => t.project_id.as_deref().and_then(|id| env.data.project(id)).map_or_else(|| env.t.inbox.to_string(), |pr| pr.name.clone()),
                    };
                    let place = crate::app::calendar_view::fit_text(ui.painter(), &place, theme::reg(12.0), p.muted, 120.0, None);
                    let right = rect.right() - 8.0 - place.size().x;
                    ui.painter().galley(pos2(right, rect.center().y - place.size().y / 2.0), place, p.muted);
                    let col = if t.is_closed() { p.muted } else { p.text };
                    let title = crate::app::calendar_view::fit_text(ui.painter(), &t.title, theme::reg(14.0), col, right - rect.left() - 40.0, None);
                    ui.painter().galley(pos2(rect.left() + 28.0, rect.center().y - title.size().y / 2.0), title, col);
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        picked = Some(i);
                    }
                }
            });
        });
        self.list_rect = area.response.rect;
        if let (Some(i), Some(m)) = (hovered, &mut self.mention) {
            m.sel = i;
        }
        if let Some(i) = picked {
            self.pick_mention(found[i]);
            ctx.request_repaint();
        }
    }

    fn rule_block(&mut self, ui: &mut Ui, p: &Pal, idx: usize, acts: &mut Vec<Act>) {
        let id = self.blocks[idx].id;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
        let on = self.selected == Some(id);
        let (col, w) = if on { (p.accent, 2.0) } else { (p.line_hi, 1.0) };
        ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(w, col));
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            acts.push(Act::Select(id));
        }
    }

    fn image_block(&mut self, ui: &mut Ui, p: &Pal, env: &Env, idx: usize, acts: &mut Vec<Act>, out: &mut Vec<String>) {
        let ctx = ui.ctx().clone();
        let id = self.blocks[idx].id;
        let rel = self.blocks[idx].text.clone();
        let abs = images::resolve(env.dir, &rel);
        let tex = abs.as_ref().map_or(Tex::Failed, |a| if a.is_file() { ImageCache::of(&ctx).get(&ctx, a) } else { Tex::Failed });
        let avail = ui.available_width();
        ui.add_space(4.0);
        let rect = match &tex {
            Tex::Ready(h) => {
                let sz = h.size_vec2();
                let w = sz.x.min(avail).max(1.0);
                let (rect, _) = ui.allocate_exact_size(vec2(w, sz.y * w / sz.x), Sense::hover());
                egui::Image::new(egui::load::SizedTexture::new(h.id(), sz)).corner_radius(theme::R_CARD as f32).paint_at(ui, rect);
                rect
            }
            Tex::Loading => {
                let (rect, _) = ui.allocate_exact_size(vec2(avail.min(420.0), 140.0), Sense::hover());
                ui.painter().rect_filled(rect, theme::R_CARD as f32, p.raised);
                rect
            }
            Tex::Failed => {
                let (rect, _) = ui.allocate_exact_size(vec2(avail, 56.0), Sense::hover());
                ui.painter().rect(rect, theme::R_CARD as f32, p.card, Stroke::new(1.0, p.line), StrokeKind::Inside);
                widgets::icon(ui.painter(), Icon::Image, pos2(rect.left() + 28.0, rect.center().y), 20.0, p.muted);
                ui.painter().text(pos2(rect.left() + 52.0, rect.center().y), Align2::LEFT_CENTER, env.t.image_missing, theme::reg(13.0), p.text2);
                rect
            }
        };
        let resp = ui.interact(rect, Id::unique(("planora-image", &self.task_id, id)), Sense::click());
        if resp.clicked() {
            acts.push(Act::Select(id));
        }
        if self.selected == Some(id) {
            ui.painter().rect_stroke(rect.expand(1.0), theme::R_CARD as f32, Stroke::new(2.0, p.accent), StrokeKind::Outside);
        }
        let mut buttons: Vec<(Icon, &str)> = vec![(Icon::Trash2, env.t.image_remove)];
        if matches!(tex, Tex::Ready(_)) {
            buttons.insert(0, (Icon::ExternalLink, env.t.image_open));
            buttons.insert(0, (Icon::Copy, env.t.image_copy));
        }
        // A narrow picture cannot hold the buttons: they start at its left edge and reach past its right one, and
        // count as part of the picture so that they stay while the pointer is on them.
        let right = (rect.right() - 8.0).max(rect.left() + 34.0 * buttons.len() as f32);
        let strip = Rect::from_min_max(pos2(rect.left(), rect.top()), pos2(right.max(rect.right()), rect.top() + 40.0));
        if ui.rect_contains_pointer(rect) || ui.rect_contains_pointer(strip) || (self.selected == Some(id) && matches!(tex, Tex::Failed)) {
            let mut x = right;
            for (icon, tip) in buttons.iter().rev() {
                let r = Rect::from_min_size(pos2(x - 28.0, rect.top() + 8.0), vec2(28.0, 28.0));
                x -= 34.0;
                let b = ui.interact(r, Id::unique(("planora-image-btn", &self.task_id, id, icon.name())), Sense::CLICK);
                let a = if b.hovered() { 215 } else { 160 };
                ui.painter().rect_filled(r, theme::R_CONTROL as f32, Color32::from_black_alpha(a));
                widgets::icon(ui.painter(), *icon, r.center(), 16.0, Color32::WHITE);
                widgets::rec(ui, &format!("image-{id}-{}", icon.name()), r);
                if b.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(*tip).clicked() {
                    if *icon == Icon::Trash2 {
                        acts.push(Act::Remove(idx));
                    } else if *icon == Icon::Copy {
                        // The file itself, in full size: the texture on screen may be scaled.
                        match abs.as_ref().and_then(|a| images::read_pixels(a)) {
                            Some(img) => {
                                ctx.copy_image(img);
                                out.push(env.t.image_copied.to_string());
                            }
                            None => out.push(env.t.image_copy_failed.to_string()),
                        }
                    } else if let Some(a) = &abs {
                        images::open_in_viewer(a);
                    }
                }
            }
        }
        ui.add_space(4.0);
    }
}

/// Where the visible `@Title` of a mention is drawn, one rectangle per character.
fn label_rects(galley: &egui::Galley, at: egui::Pos2, m: &Mention) -> Vec<Rect> {
    m.label
        .clone()
        .filter_map(|c| {
            let from = galley.pos_from_cursor(CCursor { index: c.into(), prefer_next_row: true });
            let to = galley.pos_from_cursor(CCursor { index: (c + 1).into(), prefer_next_row: false });
            (from.top() == to.top()).then(|| Rect::from_min_max(from.min, pos2(to.right(), from.bottom())).translate(at.to_vec2()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{RawInput, Vec2};

    struct H {
        ctx: Context,
        ed: RichEditor,
        dir: std::path::PathBuf,
        time: f64,
        pub md: Option<String>,
        /// What egui was asked to copy, and the messages the editor showed.
        copied: Vec<egui::OutputCommand>,
        toasts: Vec<String>,
    }

    impl H {
        fn new(md: &str) -> Self {
            let ctx = Context::default();
            theme::install(&ctx, theme::ThemeMode::Dark);
            let dir = std::env::temp_dir().join(format!("planora-rich-{}", crate::model::new_id()));
            std::fs::create_dir_all(&dir).unwrap();
            let mut h = H { ctx, ed: RichEditor::new("task1", md), dir, time: 0.0, md: None, copied: Vec::new(), toasts: Vec::new() };
            h.frame(vec![]);
            h
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += 0.05;
            let mut raw = RawInput { time: Some(self.time), events, ..Default::default() };
            raw.screen_rect = Some(Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(900.0, 700.0)));
            let ed = &mut self.ed;
            let dir = self.dir.clone();
            let mut md = None;
            let toasts = &mut self.toasts;
            let mut output = self.ctx.run_ui(raw, |ui| {
                let p = Pal::dark();
                let data = Data::default();
                let env = Env { t: crate::strings::TABLE.get(crate::i18n::Lang::En), dir: &dir, task_id: "task1", data: &data };
                if let Some(m) = ed.show(ui, &p, &env, toasts) {
                    md = Some(m);
                }
            });
            output.textures_delta.clear();
            self.copied.append(&mut output.platform_output.commands);
            if md.is_some() {
                self.md = md;
            }
        }

        fn frames(&mut self, n: usize) {
            for _ in 0..n {
                self.frame(vec![]);
            }
        }

        fn key(&mut self, key: Key, mods: Modifiers) {
            let ev = |pressed| Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: mods };
            self.frame(vec![ev(true)]);
            self.frame(vec![ev(false)]);
            self.frames(2);
        }

        fn type_text(&mut self, s: &str) {
            self.frame(vec![Event::Text(s.to_string())]);
            self.frames(2);
        }

        fn focus_first(&mut self) {
            self.ed.focus_start();
            self.frames(3);
        }

        fn current(&self) -> String {
            serialize(&self.ed.blocks)
        }
    }

    #[test]
    fn typing_and_enter_make_paragraphs() {
        let mut h = H::new("");
        h.focus_first();
        h.type_text("hello");
        h.key(Key::Enter, Modifiers::NONE);
        h.type_text("world");
        assert_eq!(h.current(), "hello\n\nworld");
        assert_eq!(h.md.as_deref(), Some("hello\n\nworld"));
    }

    #[test]
    fn shift_enter_is_a_line_break_inside_the_block() {
        let mut h = H::new("");
        h.focus_first();
        h.type_text("a");
        h.key(Key::Enter, Modifiers::SHIFT);
        h.type_text("b");
        assert_eq!(h.ed.blocks.len(), 1);
        assert_eq!(h.ed.blocks[0].text, "a\nb");
    }

    #[test]
    fn a_markdown_shortcut_turns_the_paragraph_into_a_block() {
        let mut h = H::new("");
        h.focus_first();
        h.type_text("# ");
        assert_eq!(h.ed.blocks[0].shape(), (Kind::Heading(1), 0, ""));
        h.type_text("Title");
        h.key(Key::Enter, Modifiers::NONE);
        assert_eq!(h.ed.blocks[1].kind, Kind::Paragraph);
        h.type_text("- ");
        h.type_text("one");
        h.key(Key::Enter, Modifiers::NONE);
        h.type_text("two");
        h.key(Key::Enter, Modifiers::NONE);
        h.key(Key::Enter, Modifiers::NONE);
        assert_eq!(h.current(), "# Title\n\n- one\n- two");
        assert_eq!(h.ed.blocks.last().unwrap().kind, Kind::Paragraph);
    }

    #[test]
    fn backspace_at_the_start_removes_the_type_and_merges() {
        let mut h = H::new("# Head\n\ntail");
        h.focus_first();
        h.key(Key::Backspace, Modifiers::NONE);
        assert_eq!(h.ed.blocks[0].kind, Kind::Paragraph);
        h.key(Key::ArrowDown, Modifiers::NONE);
        h.key(Key::Home, Modifiers::NONE);
        h.key(Key::Backspace, Modifiers::NONE);
        assert_eq!(h.ed.blocks.len(), 1);
        assert_eq!(h.ed.blocks[0].text, "Headtail");
    }

    #[test]
    fn the_arrows_cross_between_blocks() {
        let mut h = H::new("one\n\ntwo");
        h.focus_first();
        h.key(Key::ArrowDown, Modifiers::NONE);
        h.type_text("X");
        assert_eq!(h.ed.blocks[1].text.contains('X'), true, "{:?}", h.ed.blocks);
        h.key(Key::ArrowUp, Modifiers::NONE);
        h.type_text("Y");
        assert!(h.ed.blocks[0].text.contains('Y'));
    }

    #[test]
    fn ctrl_b_wraps_the_selection_and_a_second_press_unwraps_it() {
        let mut h = H::new("make bold");
        h.focus_first();
        h.key(Key::A, Modifiers::COMMAND);
        h.key(Key::B, Modifiers::COMMAND);
        assert_eq!(h.current(), "**make bold**");
        h.key(Key::B, Modifiers::COMMAND);
        assert_eq!(h.current(), "make bold");
    }

    #[test]
    fn tab_nests_a_list_item() {
        let mut h = H::new("- a\n- b");
        h.focus_first();
        h.key(Key::ArrowDown, Modifiers::NONE);
        h.key(Key::Tab, Modifiers::NONE);
        assert_eq!(h.current(), "- a\n  - b");
        h.key(Key::Tab, Modifiers::SHIFT);
        assert_eq!(h.current(), "- a\n- b");
    }

    #[test]
    fn a_pasted_picture_lands_between_paragraphs_and_a_second_backspace_removes_it() {
        let mut h = H::new("before after");
        h.focus_first();
        // Cursor after "before".
        for _ in 0..6 {
            h.key(Key::ArrowRight, Modifiers::NONE);
        }
        let img = egui::ColorImage::from_rgba_unmultiplied([8, 8], &[255u8; 8 * 8 * 4]);
        h.frame(vec![Event::PasteImage(std::sync::Arc::new(img))]);
        h.frames(3);
        assert_eq!(h.ed.blocks.len(), 3);
        assert_eq!(h.ed.blocks[1].kind, Kind::Image);
        assert_eq!(h.ed.blocks[0].text, "before");
        assert_eq!(h.ed.blocks[2].text, " after");
        let rel = h.ed.blocks[1].text.clone();
        assert!(h.dir.join(&rel).is_file(), "the file is stored: {rel}");
        // The cursor is at the start of " after": Backspace selects the picture, the next one removes it.
        h.key(Key::Backspace, Modifiers::NONE);
        assert_eq!(h.ed.blocks.len(), 3);
        h.key(Key::Backspace, Modifiers::NONE);
        assert_eq!(h.ed.blocks.len(), 2);
        assert_eq!(h.current(), "before\n\n after");
    }

    /// Where `widgets::rec` saw a picture button, if the last frame drew it.
    fn seen(h: &H, name: &str) -> Option<egui::Pos2> {
        let last = h.ctx.cumulative_pass_nr();
        h.ctx.data(|d| d.get_temp::<(Rect, u64)>(Id::unique(("test-rect", name.to_string())))).filter(|(_, n)| *n + 1 >= last).map(|(r, _)| r.center())
    }

    fn click(h: &mut H, pos: egui::Pos2) {
        let button = |pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        h.frame(vec![Event::PointerMoved(pos)]);
        h.frame(vec![button(true)]);
        h.frame(vec![button(false)]);
        h.frames(2);
    }

    /// Hovers the picture of block `n` and clicks its button.
    fn click_picture(h: &mut H, n: usize, icon: Icon) {
        let id = h.ed.blocks[n].id;
        let area = h.ctx.read_response(Id::unique(("planora-image", "task1", id))).expect("picture").rect;
        h.frame(vec![Event::PointerMoved(area.center())]);
        h.frames(2);
        let pos = seen(h, &format!("image-{id}-{}", icon.name())).expect("button shown on hover");
        click(h, pos);
    }

    fn picture(dir: &Path, name: &str, w: u32, h: u32, rgba: [u8; 4]) -> String {
        let folder = images::task_dir(dir, "task1");
        std::fs::create_dir_all(&folder).unwrap();
        image::RgbaImage::from_pixel(w, h, image::Rgba(rgba)).save(folder.join(name)).unwrap();
        images::rel_path("task1", name)
    }

    fn with_pictures() -> H {
        let mut h = H::new("");
        let a = picture(&h.dir, "a.png", 40, 24, [200, 10, 20, 255]);
        let b = picture(&h.dir, "b.png", 30, 18, [10, 200, 20, 255]);
        h.ed = RichEditor::new("task1", &format!("![]({a})\n\n![]({b})"));
        // Pictures are decoded on a worker thread.
        for _ in 0..200 {
            h.frame(vec![]);
            std::thread::sleep(std::time::Duration::from_millis(5));
            let ready = [&a, &b].iter().all(|rel| matches!(ImageCache::of(&h.ctx).get(&h.ctx, &images::resolve(&h.dir, rel).unwrap()), Tex::Ready(_)));
            if ready {
                break;
            }
        }
        h.frames(3);
        h
    }

    fn copied_images(h: &H) -> Vec<([usize; 2], Color32)> {
        h.copied.iter().filter_map(|c| if let egui::OutputCommand::CopyImage(i) = c { Some((i.size, i.pixels[0])) } else { None }).collect()
    }

    #[test]
    fn copy_puts_the_clicked_picture_on_the_clipboard_and_nothing_else() {
        let mut h = with_pictures();
        let before = h.current();
        click_picture(&mut h, 1, Icon::Copy);
        assert_eq!(copied_images(&h), [([30, 18], Color32::from_rgb(10, 200, 20))]);
        assert_eq!(h.current(), before, "nothing is removed");
        assert!(!h.copied.iter().any(|c| matches!(c, egui::OutputCommand::OpenUrl(_))));
        assert_eq!(h.toasts, ["Image copied"]);
        h.copied.clear();
        click_picture(&mut h, 0, Icon::Copy);
        assert_eq!(copied_images(&h), [([40, 24], Color32::from_rgb(200, 10, 20))]);
    }

    #[test]
    fn a_picture_file_that_is_gone_is_reported() {
        let mut h = with_pictures();
        let first = images::resolve(&h.dir, &h.ed.blocks[0].text).unwrap();
        // The texture stays on screen; the file disappears under it.
        let id = h.ed.blocks[0].id;
        let area = h.ctx.read_response(Id::unique(("planora-image", "task1", id))).unwrap().rect;
        h.frame(vec![Event::PointerMoved(area.center())]);
        h.frames(2);
        let pos = seen(&h, &format!("image-{id}-{}", Icon::Copy.name())).unwrap();
        std::fs::write(&first, b"not a picture").unwrap();
        click(&mut h, pos);
        assert!(copied_images(&h).is_empty());
        assert_eq!(h.toasts, ["Could not copy the image"]);
    }

    #[test]
    fn trash_on_a_picture_still_removes_it() {
        let mut h = with_pictures();
        click_picture(&mut h, 0, Icon::Trash2);
        assert_eq!(h.current(), "![](attachments/task1/b.png)");
        assert!(copied_images(&h).is_empty());
    }

    #[test]
    fn opening_and_saving_without_edits_reports_nothing() {
        let mut h = H::new("old\nplain text\n\n\nwith odd spacing");
        h.frames(5);
        assert!(h.md.is_none());
    }
}
