//! Editing operations on the block list. They are plain functions on blocks and character offsets (the unit egui
//! uses for the cursor), so the keyboard rules can be tested without a window.

use super::blocks::{Block, Kind, MAX_LEVEL};

/// Where the cursor goes after an operation: a block index and a character offset in it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Caret {
    pub block: usize,
    pub pos: usize,
}

/// What a key press did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Moved {
    /// The cursor goes here.
    Caret(Caret),
    /// This image or rule is selected.
    Select(usize),
}

pub fn char_len(s: &str) -> usize {
    s.chars().count()
}

/// Byte offset of a character offset (clamped to the end).
pub fn byte_at(s: &str, chars: usize) -> usize {
    s.char_indices().nth(chars).map_or(s.len(), |(b, _)| b)
}

fn split_at_chars(s: &str, at: usize) -> (&str, &str) {
    s.split_at(byte_at(s, at))
}

/// Makes sure the list ends in something one can type in and is never empty.
pub fn normalize(blocks: &mut Vec<Block>) {
    if blocks.is_empty() || !blocks.last().is_some_and(|b| b.kind.is_text()) {
        blocks.push(Block::paragraph(""));
    }
}

/// Enter at `start..end` (the selection) in block `idx`.
pub fn enter(blocks: &mut Vec<Block>, idx: usize, start: usize, end: usize) -> Caret {
    let kind = blocks[idx].kind;
    let at = |block, pos| Caret { block, pos };
    if !kind.is_text() {
        return at(idx, 0);
    }
    let text = blocks[idx].text.clone();
    let (before, _) = split_at_chars(&text, start);
    let (_, after) = split_at_chars(&text, end.max(start));
    let (before, after) = (before.to_string(), after.to_string());
    match kind {
        Kind::Code => {
            // A newline; a second Enter on the empty last line leaves the block.
            if start == end && text.ends_with('\n') && start == char_len(&text) {
                blocks[idx].text.pop();
                blocks.insert(idx + 1, Block::paragraph(""));
                return at(idx + 1, 0);
            }
            blocks[idx].text = format!("{before}\n{after}");
            return at(idx, start + 1);
        }
        Kind::Paragraph if start == end && before.trim() == "```" && after.is_empty() => {
            blocks[idx].kind = Kind::Code;
            blocks[idx].text.clear();
            return at(idx, 0);
        }
        Kind::Paragraph if start == end && before.trim() == "---" && after.is_empty() => {
            blocks[idx].kind = Kind::Rule;
            blocks[idx].text.clear();
            blocks.insert(idx + 1, Block::paragraph(""));
            return at(idx + 1, 0);
        }
        k if k.is_list() && text.is_empty() => {
            blocks[idx].kind = Kind::Paragraph;
            blocks[idx].level = 0;
            return at(idx, 0);
        }
        _ => {}
    }
    let next = match kind {
        Kind::Bullet | Kind::Numbered => Block::item(kind, blocks[idx].level, after),
        Kind::Todo(_) => Block::item(Kind::Todo(false), blocks[idx].level, after),
        _ => Block::paragraph(after),
    };
    blocks[idx].text = before;
    blocks.insert(idx + 1, next);
    at(idx + 1, 0)
}

/// Backspace with the cursor at the very start of block `idx`. `None`: nothing to do there.
pub fn backspace_at_start(blocks: &mut Vec<Block>, idx: usize) -> Option<Moved> {
    let b = &mut blocks[idx];
    if b.kind != Kind::Paragraph {
        if !b.kind.is_text() {
            return None;
        }
        b.kind = Kind::Paragraph;
        b.level = 0;
        return Some(Moved::Caret(Caret { block: idx, pos: 0 }));
    }
    if idx == 0 {
        return None;
    }
    if !blocks[idx - 1].kind.is_text() {
        return Some(Moved::Select(idx - 1));
    }
    let cur = blocks.remove(idx);
    let prev = &mut blocks[idx - 1];
    let pos = char_len(&prev.text);
    prev.text.push_str(&cur.text);
    Some(Moved::Caret(Caret { block: idx - 1, pos }))
}

/// Removes an image or a rule (or any block) and says where the cursor goes.
pub fn remove_block(blocks: &mut Vec<Block>, idx: usize) -> Caret {
    blocks.remove(idx);
    normalize(blocks);
    // Prefer the end of the block before; fall back to the start of the one that moved up.
    if idx > 0 && blocks[idx - 1].kind.is_text() {
        return Caret { block: idx - 1, pos: char_len(&blocks[idx - 1].text) };
    }
    let i = idx.min(blocks.len() - 1);
    Caret { block: i, pos: 0 }
}

/// Tab and Shift+Tab on a list item.
pub fn indent(blocks: &mut [Block], idx: usize, deeper: bool) -> bool {
    let b = &mut blocks[idx];
    if !b.kind.is_list() {
        return false;
    }
    let old = b.level;
    b.level = if deeper { (b.level + 1).min(MAX_LEVEL) } else { b.level.saturating_sub(1) };
    b.level != old
}

/// The toolbar and shortcut for a block kind: the same kind again turns it back into a paragraph.
pub fn toggle_kind(blocks: &mut [Block], idx: usize, kind: Kind) {
    let b = &mut blocks[idx];
    if !b.kind.is_text() {
        return;
    }
    let same = match (b.kind, kind) {
        (Kind::Todo(_), Kind::Todo(_)) => true,
        (a, c) => a == c,
    };
    if same {
        b.kind = Kind::Paragraph;
        b.level = 0;
    } else {
        if !kind.is_list() {
            b.level = 0;
        }
        if matches!(kind, Kind::Heading(_)) {
            b.text = b.text.replace('\n', " ");
        }
        b.kind = kind;
    }
}

/// Where the cursor lands when the arrow leaves block `idx` upwards or downwards. `col` is the cursor's column in
/// its line, so it stays roughly in place.
pub fn vertical(blocks: &mut Vec<Block>, idx: usize, up: bool, col: usize) -> Option<Moved> {
    let target = if up {
        idx.checked_sub(1)?
    } else {
        if idx + 1 >= blocks.len() {
            if blocks[idx].kind == Kind::Code || !blocks[idx].kind.is_text() {
                blocks.push(Block::paragraph(""));
            } else {
                return None;
            }
        }
        idx + 1
    };
    if !blocks[target].kind.is_text() {
        return Some(Moved::Select(target));
    }
    let text = &blocks[target].text;
    let line = if up { text.rsplit('\n').next().unwrap_or("") } else { text.split('\n').next().unwrap_or("") };
    let line_start = if up { char_len(text) - char_len(line) } else { 0 };
    Some(Moved::Caret(Caret { block: target, pos: line_start + col.min(char_len(line)) }))
}

/// A column inside the line the cursor is in.
pub fn column(text: &str, pos: usize) -> usize {
    let upto = &text[..byte_at(text, pos)];
    char_len(upto.rsplit('\n').next().unwrap_or(""))
}

/// Inserts an image block at the cursor. Returns the caret for the text that follows the image.
pub fn insert_image(blocks: &mut Vec<Block>, idx: usize, pos: usize, path: &str) -> Caret {
    let img = Block::new(Kind::Image, path);
    if !blocks[idx].kind.is_text() {
        blocks.insert(idx + 1, img);
        if blocks.get(idx + 2).is_none_or(|b| !b.kind.is_text()) {
            blocks.insert(idx + 2, Block::paragraph(""));
        }
        return Caret { block: idx + 2, pos: 0 };
    }
    let len = char_len(&blocks[idx].text);
    let kind = blocks[idx].kind;
    if kind == Kind::Paragraph && len == 0 {
        blocks[idx] = img;
        if blocks.get(idx + 1).is_none_or(|b| !b.kind.is_text()) {
            blocks.insert(idx + 1, Block::paragraph(""));
        }
        return Caret { block: idx + 1, pos: 0 };
    }
    if pos == 0 && len > 0 {
        blocks.insert(idx, img);
        return Caret { block: idx + 1, pos: 0 };
    }
    if pos >= len {
        blocks.insert(idx + 1, img);
        if blocks.get(idx + 2).is_none_or(|b| !b.kind.is_text()) {
            blocks.insert(idx + 2, Block::paragraph(""));
        }
        return Caret { block: idx + 2, pos: 0 };
    }
    // In the middle: the block is split around the picture.
    let (before, after) = split_at_chars(&blocks[idx].text, pos);
    let (before, after) = (before.to_string(), after.to_string());
    let rest = if kind.is_list() { Block::item(kind, blocks[idx].level, after) } else { Block::new(if kind == Kind::Code { Kind::Code } else { Kind::Paragraph }, after) };
    blocks[idx].text = before;
    blocks.insert(idx + 1, img);
    blocks.insert(idx + 2, rest);
    Caret { block: idx + 2, pos: 0 }
}

/// Markdown shortcuts typed at the start of a block: `# `, `- `, `1. `, `[] `, `> ` and so on. Returns the new cursor
/// position when the block was converted. The cursor must sit right after the shortcut.
pub fn apply_shortcut(b: &mut Block, cursor: usize) -> Option<usize> {
    if !matches!(b.kind, Kind::Paragraph | Kind::Bullet) {
        return None;
    }
    let t = b.text.clone();
    let todo = [("[] ", false), ("[ ] ", false), ("[x] ", true), ("[X] ", true)];
    for (m, done) in todo {
        if t.starts_with(m) && cursor == char_len(m) {
            b.kind = Kind::Todo(done);
            b.text = t[m.len()..].to_string();
            return Some(0);
        }
    }
    if b.kind != Kind::Paragraph {
        return None;
    }
    let simple = [("### ", Kind::Heading(3)), ("## ", Kind::Heading(2)), ("# ", Kind::Heading(1)), ("- ", Kind::Bullet), ("* ", Kind::Bullet), ("+ ", Kind::Bullet), ("> ", Kind::Quote)];
    for (m, kind) in simple {
        if t.starts_with(m) && cursor == char_len(m) {
            b.kind = kind;
            b.text = t[m.len()..].to_string();
            return Some(0);
        }
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if (1..=9).contains(&digits) && t[digits..].starts_with(". ") && cursor == digits + 2 {
        b.kind = Kind::Numbered;
        b.text = t[digits + 2..].to_string();
        return Some(0);
    }
    None
}

// ───────────────────────── inline marks ─────────────────────────

/// Result of a formatting command: the new text and the new selection (character offsets).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Edit {
    pub text: String,
    pub sel: (usize, usize),
}

fn run_before(s: &str, c: char) -> usize {
    s.chars().rev().take_while(|x| *x == c).count()
}

fn run_after(s: &str, c: char) -> usize {
    s.chars().take_while(|x| *x == c).count()
}

/// Wraps the selection in `mark` (`**`, `*`, `~~`, `` ` ``), or removes the mark when the selection is already
/// wrapped. Without a selection a pair of marks is inserted and the cursor goes between them.
pub fn toggle_mark(text: &str, sel: (usize, usize), mark: &str) -> Edit {
    let (s, e) = (sel.0.min(sel.1), sel.0.max(sel.1));
    let (bs, be) = (byte_at(text, s), byte_at(text, e));
    let (head, mid, tail) = (&text[..bs], &text[bs..be], &text[be..]);
    let ml = char_len(mark);
    let c = mark.chars().next().unwrap_or('*');
    let wrapped_outside = match mark {
        "*" => run_before(head, c) % 2 == 1 && run_after(tail, c) % 2 == 1,
        "**" => run_before(head, c) >= 2 && run_after(tail, c) >= 2,
        _ => head.ends_with(mark) && tail.starts_with(mark),
    };
    if wrapped_outside {
        let text = format!("{}{}{}", &head[..head.len() - mark.len()], mid, &tail[mark.len()..]);
        return Edit { text, sel: (s - ml, e - ml) };
    }
    let wrapped_inside = char_len(mid) >= 2 * ml && mid.starts_with(mark) && mid.ends_with(mark) && (mark != "*" || !mid.starts_with("**"));
    if wrapped_inside {
        let inner = &mid[mark.len()..mid.len() - mark.len()];
        return Edit { text: format!("{head}{inner}{tail}"), sel: (s, e - 2 * ml) };
    }
    Edit { text: format!("{head}{mark}{mid}{mark}{tail}"), sel: (s + ml, e + ml) }
}

/// Makes the selection a link: `[text](` with the cursor where the address goes. Without a selection the text part is
/// left empty and the cursor sits inside the brackets.
pub fn make_link(text: &str, sel: (usize, usize)) -> Edit {
    let (s, e) = (sel.0.min(sel.1), sel.0.max(sel.1));
    let (bs, be) = (byte_at(text, s), byte_at(text, e));
    let (head, mid, tail) = (&text[..bs], &text[bs..be], &text[be..]);
    if mid.is_empty() {
        return Edit { text: format!("{head}[]({tail}"), sel: (s + 1, s + 1) }.fix_close();
    }
    let new = format!("{head}[{mid}]()");
    let at = s + 1 + char_len(mid) + 2;
    Edit { text: format!("{new}{tail}"), sel: (at, at) }
}

impl Edit {
    /// Adds the closing parenthesis of an empty link.
    fn fix_close(mut self) -> Edit {
        let at = byte_at(&self.text, self.sel.0 + 2);
        self.text.insert(at, ')');
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bl(spec: &[(Kind, &str)]) -> Vec<Block> {
        spec.iter().map(|(k, t)| Block::new(*k, *t)).collect()
    }

    fn texts(b: &[Block]) -> Vec<String> {
        b.iter().map(|b| b.text.clone()).collect()
    }

    #[test]
    fn enter_splits_the_block_at_the_cursor() {
        let mut b = bl(&[(Kind::Paragraph, "hello world")]);
        let c = enter(&mut b, 0, 5, 5);
        assert_eq!(c, Caret { block: 1, pos: 0 });
        assert_eq!(texts(&b), ["hello", " world"]);
        // A selection is replaced.
        let mut b = bl(&[(Kind::Paragraph, "hello world")]);
        enter(&mut b, 0, 2, 8);
        assert_eq!(texts(&b), ["he", "rld"]);
    }

    #[test]
    fn enter_in_a_list_makes_another_item_and_an_empty_one_ends_the_list() {
        let mut b = bl(&[(Kind::Todo(true), "done")]);
        b[0].level = 1;
        enter(&mut b, 0, 4, 4);
        assert_eq!(b[1].shape(), (Kind::Todo(false), 1, ""));
        // Enter in the empty item turns it into a paragraph.
        let c = enter(&mut b, 1, 0, 0);
        assert_eq!(c, Caret { block: 1, pos: 0 });
        assert_eq!(b[1].shape(), (Kind::Paragraph, 0, ""));
        assert_eq!(b.len(), 2);
    }

    #[test]
    fn enter_after_a_heading_or_quote_starts_a_paragraph() {
        for k in [Kind::Heading(2), Kind::Quote] {
            let mut b = bl(&[(k, "abc")]);
            enter(&mut b, 0, 3, 3);
            assert_eq!(b[1].kind, Kind::Paragraph);
        }
    }

    #[test]
    fn code_takes_newlines_and_a_second_enter_on_the_empty_line_leaves() {
        let mut b = bl(&[(Kind::Code, "ab")]);
        let c = enter(&mut b, 0, 2, 2);
        assert_eq!((b[0].text.as_str(), c), ("ab\n", Caret { block: 0, pos: 3 }));
        let c = enter(&mut b, 0, 3, 3);
        assert_eq!(b[0].text, "ab");
        assert_eq!((b[1].kind, c), (Kind::Paragraph, Caret { block: 1, pos: 0 }));
        // Enter in the middle of the code is a plain newline.
        let mut b = bl(&[(Kind::Code, "abcd")]);
        enter(&mut b, 0, 2, 2);
        assert_eq!(b[0].text, "ab\ncd");
    }

    #[test]
    fn triple_backtick_and_dashes_plus_enter_make_blocks() {
        let mut b = bl(&[(Kind::Paragraph, "```")]);
        enter(&mut b, 0, 3, 3);
        assert_eq!(b[0].shape(), (Kind::Code, 0, ""));
        let mut b = bl(&[(Kind::Paragraph, "---")]);
        let c = enter(&mut b, 0, 3, 3);
        assert_eq!(b[0].kind, Kind::Rule);
        assert_eq!((b[1].kind, c.block), (Kind::Paragraph, 1));
    }

    #[test]
    fn backspace_at_the_start_removes_the_type_then_merges() {
        let mut b = bl(&[(Kind::Paragraph, "one"), (Kind::Bullet, "two")]);
        assert_eq!(backspace_at_start(&mut b, 1), Some(Moved::Caret(Caret { block: 1, pos: 0 })));
        assert_eq!(b[1].kind, Kind::Paragraph);
        assert_eq!(backspace_at_start(&mut b, 1), Some(Moved::Caret(Caret { block: 0, pos: 3 })));
        assert_eq!(texts(&b), ["onetwo"]);
        assert_eq!(backspace_at_start(&mut b, 0), None);
        // A heading becomes a paragraph, too.
        let mut b = bl(&[(Kind::Heading(1), "x")]);
        backspace_at_start(&mut b, 0);
        assert_eq!(b[0].kind, Kind::Paragraph);
    }

    #[test]
    fn backspace_before_an_image_selects_it_and_removing_it_returns_to_the_text() {
        let mut b = bl(&[(Kind::Paragraph, "a"), (Kind::Image, "x.png"), (Kind::Paragraph, "b")]);
        assert_eq!(backspace_at_start(&mut b, 2), Some(Moved::Select(1)));
        assert_eq!(b.len(), 3);
        let c = remove_block(&mut b, 1);
        assert_eq!(texts(&b), ["a", "b"]);
        assert_eq!(c, Caret { block: 0, pos: 1 });
        // A list that held only an image keeps one empty paragraph.
        let mut b = bl(&[(Kind::Image, "x.png")]);
        let c = remove_block(&mut b, 0);
        assert_eq!((b.len(), b[0].kind, c), (1, Kind::Paragraph, Caret { block: 0, pos: 0 }));
    }

    #[test]
    fn tab_changes_the_level_within_bounds() {
        let mut b = bl(&[(Kind::Bullet, "a")]);
        assert!(indent(&mut b, 0, true) && indent(&mut b, 0, true));
        assert!(!indent(&mut b, 0, true));
        assert_eq!(b[0].level, 2);
        assert!(indent(&mut b, 0, false));
        b[0].level = 0;
        assert!(!indent(&mut b, 0, false));
        let mut p = bl(&[(Kind::Paragraph, "a")]);
        assert!(!indent(&mut p, 0, true));
    }

    #[test]
    fn arrows_cross_into_the_neighbour_keeping_the_column() {
        let mut b = bl(&[(Kind::Paragraph, "first\nsecond line"), (Kind::Paragraph, "xyz"), (Kind::Image, "i.png")]);
        assert_eq!(vertical(&mut b, 1, true, 2), Some(Moved::Caret(Caret { block: 0, pos: 6 + 2 })));
        assert_eq!(vertical(&mut b, 0, false, 99), Some(Moved::Caret(Caret { block: 1, pos: 3 })));
        assert_eq!(vertical(&mut b, 1, false, 0), Some(Moved::Select(2)));
        assert_eq!(vertical(&mut b, 0, true, 0), None);
        assert_eq!(column("ab\ncde", 5), 2);
    }

    #[test]
    fn images_go_after_the_cursor_and_split_a_paragraph() {
        let mut b = bl(&[(Kind::Paragraph, "hello world")]);
        let c = insert_image(&mut b, 0, 5, "a.png");
        assert_eq!(texts(&b), ["hello", "a.png", " world"]);
        assert_eq!(c, Caret { block: 2, pos: 0 });
        let mut b = bl(&[(Kind::Paragraph, "end")]);
        let c = insert_image(&mut b, 0, 3, "a.png");
        assert_eq!((b.len(), b[1].kind, b[2].kind, c.block), (3, Kind::Image, Kind::Paragraph, 2));
        let mut b = bl(&[(Kind::Paragraph, "")]);
        insert_image(&mut b, 0, 0, "a.png");
        assert_eq!((b[0].kind, b[1].kind, b.len()), (Kind::Image, Kind::Paragraph, 2));
        let mut b = bl(&[(Kind::Paragraph, "start")]);
        let c = insert_image(&mut b, 0, 0, "a.png");
        assert_eq!((b[0].kind, b[1].text.as_str(), c.block), (Kind::Image, "start", 1));
    }

    #[test]
    fn typing_a_shortcut_converts_the_block() {
        let cases = [("# a", 2, Kind::Heading(1)), ("## a", 3, Kind::Heading(2)), ("### a", 4, Kind::Heading(3)), ("- a", 2, Kind::Bullet), ("* a", 2, Kind::Bullet), ("1. a", 3, Kind::Numbered), ("[] a", 3, Kind::Todo(false)), ("[ ] a", 4, Kind::Todo(false)), ("> a", 2, Kind::Quote)];
        for (text, cursor, kind) in cases {
            let mut b = Block::paragraph(text);
            assert_eq!(apply_shortcut(&mut b, cursor), Some(0), "{text}");
            assert_eq!((b.kind, b.text.as_str()), (kind, "a"), "{text}");
        }
        // The cursor must be right after the shortcut, and plain text stays.
        let mut b = Block::paragraph("# a");
        assert_eq!(apply_shortcut(&mut b, 3), None);
        let mut b = Block::paragraph("a - b");
        assert_eq!(apply_shortcut(&mut b, 5), None);
        // A to-do shortcut inside a bullet turns it into a to-do item.
        let mut b = Block::new(Kind::Bullet, "[] task");
        assert_eq!(apply_shortcut(&mut b, 3), Some(0));
        assert_eq!((b.kind, b.text.as_str()), (Kind::Todo(false), "task"));
    }

    #[test]
    fn marks_wrap_and_unwrap_the_selection() {
        let e = toggle_mark("say hello now", (4, 9), "**");
        assert_eq!((e.text.as_str(), e.sel), ("say **hello** now", (6, 11)));
        // Selecting the text inside the marks removes them.
        let back = toggle_mark(&e.text, e.sel, "**");
        assert_eq!((back.text.as_str(), back.sel), ("say hello now", (4, 9)));
        // Selecting the marks too removes them as well.
        let back = toggle_mark(&e.text, (4, 13), "**");
        assert_eq!(back.text, "say hello now");
        for mark in ["*", "~~", "`"] {
            let e = toggle_mark("abc", (0, 3), mark);
            assert_eq!(e.text, format!("{mark}abc{mark}"));
            assert_eq!(toggle_mark(&e.text, e.sel, mark).text, "abc");
        }
        // Italic inside bold is wrapped, not mistaken for the bold marks.
        let e = toggle_mark("**abc**", (2, 5), "*");
        assert_eq!(e.text, "***abc***");
        assert_eq!(toggle_mark(&e.text, e.sel, "*").text, "**abc**");
    }

    #[test]
    fn marks_without_a_selection_insert_a_pair_and_a_second_press_removes_it() {
        let e = toggle_mark("ab", (1, 1), "**");
        assert_eq!((e.text.as_str(), e.sel), ("a****b", (3, 3)));
        let back = toggle_mark(&e.text, e.sel, "**");
        assert_eq!(back.text, "ab");
        // Multi-byte text is handled by characters.
        let e = toggle_mark("привет мир", (0, 6), "*");
        assert_eq!(e.text, "*привет* мир");
    }

    #[test]
    fn a_link_wraps_the_selection_and_leaves_the_cursor_for_the_address() {
        let e = make_link("see site here", (4, 8));
        assert_eq!(e.text, "see [site]() here");
        assert_eq!(e.sel, (11, 11));
        let e = make_link("ab", (1, 1));
        assert_eq!(e.text, "a[]()b");
        assert_eq!(e.sel, (2, 2));
    }

    #[test]
    fn toggling_a_block_kind_twice_returns_to_a_paragraph() {
        let mut b = bl(&[(Kind::Paragraph, "a")]);
        toggle_kind(&mut b, 0, Kind::Heading(1));
        assert_eq!(b[0].kind, Kind::Heading(1));
        toggle_kind(&mut b, 0, Kind::Heading(2));
        assert_eq!(b[0].kind, Kind::Heading(2));
        toggle_kind(&mut b, 0, Kind::Heading(2));
        assert_eq!(b[0].kind, Kind::Paragraph);
        toggle_kind(&mut b, 0, Kind::Todo(false));
        b[0].kind = Kind::Todo(true);
        toggle_kind(&mut b, 0, Kind::Todo(false));
        assert_eq!(b[0].kind, Kind::Paragraph);
    }
}
