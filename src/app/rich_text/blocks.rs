//! The block model of the description editor and its Markdown reader and writer.
//!
//! A description is stored as Markdown (a CommonMark subset). The editor works on a list of blocks: it is built by
//! [`parse`] when a task page opens and written back by [`serialize`] after every change. Inline marks (`**bold**`
//! and so on) stay inside the block text; only block level structure lives here.

use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Paragraph,
    /// Heading level 1 to 3.
    Heading(u8),
    Bullet,
    Numbered,
    /// A to-do item; the flag says it is ticked.
    Todo(bool),
    Quote,
    Code,
    Rule,
    /// `text` holds the path relative to the data folder.
    Image,
}

impl Kind {
    pub fn is_list(self) -> bool {
        matches!(self, Kind::Bullet | Kind::Numbered | Kind::Todo(_))
    }

    /// Blocks that hold editable text.
    pub fn is_text(self) -> bool {
        !matches!(self, Kind::Rule | Kind::Image)
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Block {
    /// Stable inside one editor session; it names the text field of the block.
    pub id: u64,
    pub kind: Kind,
    /// Nesting of a list item, 0 to 2.
    pub level: u8,
    pub text: String,
}

pub const MAX_LEVEL: u8 = 2;

fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Block {
    pub fn new(kind: Kind, text: impl Into<String>) -> Self {
        Block { id: next_id(), kind, level: 0, text: text.into() }
    }

    pub fn item(kind: Kind, level: u8, text: impl Into<String>) -> Self {
        Block { id: next_id(), kind, level: level.min(MAX_LEVEL), text: text.into() }
    }

    pub fn paragraph(text: impl Into<String>) -> Self {
        Block::new(Kind::Paragraph, text)
    }

    /// Kind, level and text without the id: what the tests compare.
    #[cfg(test)]
    pub fn shape(&self) -> (Kind, u8, &str) {
        (self.kind, self.level, self.text.as_str())
    }
}

// ───────────────────────── line classification ─────────────────────────

fn indent_of(line: &str) -> usize {
    let mut n = 0;
    for c in line.chars() {
        match c {
            ' ' => n += 1,
            '\t' => n += 4,
            _ => break,
        }
    }
    n
}

pub(super) fn fence_len(line: &str) -> usize {
    let t = line.trim_start();
    let n = t.chars().take_while(|c| *c == '`').count();
    if n >= 3 { n } else { 0 }
}

fn is_rule(line: &str) -> bool {
    let t = line.trim();
    t.len() >= 3 && t.chars().all(|c| c == '-')
}

fn heading(line: &str) -> Option<(u8, &str)> {
    for n in 1..=3u8 {
        let marks = "#".repeat(n as usize);
        if let Some(rest) = line.strip_prefix(&marks) {
            if let Some(text) = rest.strip_prefix(' ') {
                return Some((n, text));
            }
        }
    }
    None
}

fn is_quote(line: &str) -> bool {
    line.starts_with('>')
}

fn image_path(line: &str) -> Option<&str> {
    let t = line.trim();
    let rest = t.strip_prefix("![")?;
    let (_, rest) = rest.split_once("](")?;
    let path = rest.strip_suffix(')')?;
    (!path.is_empty() && !path.contains(')')).then_some(path)
}

/// A list line: level, kind and text. An empty item is written without trailing space (`-`, `1.`, `- [ ]`).
fn list_item(line: &str) -> Option<(u8, Kind, &str)> {
    let level = (indent_of(line) / 2).min(MAX_LEVEL as usize) as u8;
    let t = line.trim_start();
    for m in ["- ", "* ", "+ "] {
        if let Some(rest) = t.strip_prefix(m) {
            for (tick, kind) in [("[ ]", Kind::Todo(false)), ("[x]", Kind::Todo(true)), ("[X]", Kind::Todo(true))] {
                if let Some(text) = rest.strip_prefix(tick) {
                    if text.is_empty() {
                        return Some((level, kind, ""));
                    }
                    if let Some(text) = text.strip_prefix(' ') {
                        return Some((level, kind, text));
                    }
                }
            }
            return Some((level, Kind::Bullet, rest));
        }
    }
    for tick in ["- [ ]", "- [x]", "- [X]"] {
        if t == tick {
            return Some((level, Kind::Todo(tick != "- [ ]"), ""));
        }
    }
    if t == "-" {
        return Some((level, Kind::Bullet, ""));
    }
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    if (1..=9).contains(&digits) {
        let rest = &t[digits..];
        if rest == "." {
            return Some((level, Kind::Numbered, ""));
        }
        if let Some(text) = rest.strip_prefix(". ") {
            return Some((level, Kind::Numbered, text));
        }
    }
    None
}

/// Would this line start a block of its own when read back?
fn starts_block(line: &str) -> bool {
    fence_len(line) > 0 || is_rule(line) || heading(line).is_some() || is_quote(line) || list_item(line).is_some() || image_path(line).is_some()
}

/// A paragraph line that looks like a block start (or like an escaped one) gets a backslash in front.
fn needs_escape(line: &str) -> bool {
    starts_block(line) || line.strip_prefix('\\').is_some_and(starts_block)
}

fn unescape(line: &str) -> &str {
    match line.strip_prefix('\\') {
        Some(rest) if needs_escape(rest) => rest,
        _ => line,
    }
}

// ───────────────────────── reading ─────────────────────────

/// Reads Markdown into blocks. Never fails: whatever does not look like a block is a paragraph.
pub fn parse(md: &str) -> Vec<Block> {
    let md = md.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = md.split('\n').collect();
    let mut out: Vec<Block> = Vec::new();
    let mut i = 0;
    let mut blank = 0usize;
    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() {
            blank += 1;
            i += 1;
            continue;
        }
        if !out.is_empty() {
            // One blank line separates blocks; every further pair of them is an empty paragraph.
            for _ in 0..blank.saturating_sub(1) / 2 {
                out.push(Block::paragraph(""));
            }
        }
        blank = 0;
        let fl = fence_len(line);
        if fl > 0 {
            let mut inner: Vec<&str> = Vec::new();
            i += 1;
            while i < lines.len() {
                let t = lines[i].trim();
                if t.len() >= fl && t.chars().all(|c| c == '`') {
                    i += 1;
                    break;
                }
                inner.push(lines[i]);
                i += 1;
            }
            out.push(Block::new(Kind::Code, inner.join("\n")));
        } else if is_rule(line) {
            out.push(Block::new(Kind::Rule, ""));
            i += 1;
        } else if let Some((n, text)) = heading(line) {
            out.push(Block::new(Kind::Heading(n), text));
            i += 1;
        } else if is_quote(line) {
            let mut parts: Vec<&str> = Vec::new();
            while i < lines.len() && is_quote(lines[i]) {
                let l = &lines[i][1..];
                parts.push(l.strip_prefix(' ').unwrap_or(l));
                i += 1;
            }
            out.push(Block::new(Kind::Quote, parts.join("\n")));
        } else if let Some(path) = image_path(line) {
            out.push(Block::new(Kind::Image, path));
            i += 1;
        } else if let Some((level, kind, text)) = list_item(line) {
            let mut text = text.to_string();
            i += 1;
            // Indented lines that are not items continue the text of this item.
            while i < lines.len() && !lines[i].trim().is_empty() && indent_of(lines[i]) >= 2 && list_item(lines[i]).is_none() && fence_len(lines[i]) == 0 {
                text.push('\n');
                text.push_str(unescape(lines[i].trim_start()));
                i += 1;
            }
            out.push(Block::item(kind, level, text));
        } else {
            let mut parts: Vec<&str> = vec![unescape(line)];
            i += 1;
            while i < lines.len() && !lines[i].trim().is_empty() && !starts_block(lines[i]) {
                parts.push(unescape(lines[i]));
                i += 1;
            }
            out.push(Block::paragraph(parts.join("\n")));
        }
    }
    out
}

// ───────────────────────── writing ─────────────────────────

/// The number each numbered block shows: counts one run of items on one level.
pub fn numbers(blocks: &[Block]) -> Vec<u32> {
    let mut counters = [0u32; 3];
    blocks
        .iter()
        .map(|b| {
            let l = (b.level as usize).min(2);
            match b.kind {
                Kind::Numbered => {
                    counters[l] += 1;
                    for c in counters.iter_mut().skip(l + 1) {
                        *c = 0;
                    }
                    counters[l]
                }
                k if k.is_list() => {
                    for c in counters.iter_mut().skip(l) {
                        *c = 0;
                    }
                    0
                }
                _ => {
                    counters = [0; 3];
                    0
                }
            }
        })
        .collect()
}

fn push_lines(out: &mut String, text: &str, first_prefix: &str, rest_prefix: &str, escape_first: bool, escape_rest: bool) {
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }
        out.push_str(if n == 0 { first_prefix } else { rest_prefix });
        if (if n == 0 { escape_first } else { escape_rest }) && needs_escape(line) {
            out.push('\\');
        }
        out.push_str(line);
    }
}

/// Writes blocks as Markdown. Trailing empty paragraphs are dropped.
pub fn serialize(blocks: &[Block]) -> String {
    let nums = numbers(blocks);
    let mut out = String::new();
    for (i, b) in blocks.iter().enumerate() {
        if i > 0 {
            // Items of one list sit on consecutive lines; a bullet after a numbered item starts another list.
            let tight = b.kind.is_list() && blocks[i - 1].kind.is_list() && (b.kind == Kind::Numbered) == (blocks[i - 1].kind == Kind::Numbered);
            out.push_str(if tight { "\n" } else { "\n\n" });
        }
        let indent = "  ".repeat(b.level as usize);
        let cont = "  ".repeat(b.level as usize + 1);
        match b.kind {
            Kind::Paragraph => push_lines(&mut out, &b.text, "", "", true, true),
            Kind::Heading(n) => {
                // A heading is one line.
                out.push_str(&"#".repeat(n.clamp(1, 3) as usize));
                out.push(' ');
                out.push_str(&b.text.replace('\n', " "));
            }
            Kind::Bullet | Kind::Numbered | Kind::Todo(_) => {
                let marker = match b.kind {
                    Kind::Bullet => "-".to_string(),
                    Kind::Numbered => format!("{}.", nums[i].max(1)),
                    Kind::Todo(true) => "- [x]".to_string(),
                    _ => "- [ ]".to_string(),
                };
                let first = if b.text.is_empty() { format!("{indent}{marker}") } else { format!("{indent}{marker} ") };
                push_lines(&mut out, &b.text, &first, &cont, false, true);
            }
            Kind::Quote => push_lines(&mut out, &b.text, "> ", "> ", false, false),
            Kind::Code => {
                let longest = b.text.lines().map(fence_len).max().unwrap_or(0);
                let fence = "`".repeat(longest.max(2) + 1);
                out.push_str(&fence);
                out.push('\n');
                if !b.text.is_empty() {
                    out.push_str(&b.text);
                    out.push('\n');
                }
                out.push_str(&fence);
            }
            Kind::Rule => out.push_str("---"),
            Kind::Image => {
                out.push_str("![](");
                out.push_str(&b.text);
                out.push(')');
            }
        }
    }
    out.trim_end_matches('\n').to_string()
}

/// The description as plain lines for lists, search results and exports: no Markdown marks, an image is `[image]`.
pub fn plain_text(md: &str) -> String {
    let blocks = parse(md);
    let nums = numbers(&blocks);
    let mut lines: Vec<String> = Vec::new();
    for (i, b) in blocks.iter().enumerate() {
        let text = super::layout::strip_inline(&b.text);
        let indent = "  ".repeat(b.level as usize);
        match b.kind {
            Kind::Paragraph | Kind::Heading(_) | Kind::Quote => lines.extend(text.split('\n').map(str::to_string)),
            Kind::Code => lines.extend(b.text.split('\n').map(str::to_string)),
            Kind::Bullet => lines.push(format!("{indent}• {text}")),
            Kind::Numbered => lines.push(format!("{indent}{}. {text}", nums[i].max(1))),
            Kind::Todo(done) => lines.push(format!("{indent}{} {text}", if done { "[x]" } else { "[ ]" })),
            Kind::Rule => {}
            Kind::Image => lines.push("[image]".to_string()),
        }
    }
    lines.join("\n").trim().to_string()
}

/// The image paths a description refers to (relative to the data folder).
pub fn image_paths(md: &str) -> Vec<String> {
    md.lines().filter_map(|l| image_path(l).map(str::to_string)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(md: &str) -> String {
        serialize(&parse(md))
    }

    #[test]
    fn every_block_type_survives_a_round_trip() {
        let md = "# One\n\n## Two\n\n### Three\n\nPlain **bold** text\nsecond line\n\n- a\n  - nested\n    - deep\n- b\n\n1. first\n2. second\n  1. inner\n3. third\n\n- [ ] open\n- [x] done\n\n> quoted\n> two lines\n\n```\ncode()\n\nmore\n```\n\n---\n\n![](attachments/t1/a.png)\n\nEnd";
        assert_eq!(roundtrip(md), md);
        let blocks = parse(md);
        let kinds: Vec<Kind> = blocks.iter().map(|b| b.kind).collect();
        assert!(kinds.contains(&Kind::Heading(1)) && kinds.contains(&Kind::Heading(3)));
        assert!(kinds.contains(&Kind::Todo(true)) && kinds.contains(&Kind::Code) && kinds.contains(&Kind::Rule) && kinds.contains(&Kind::Image));
        assert_eq!(blocks.iter().find(|b| b.kind == Kind::Image).unwrap().text, "attachments/t1/a.png");
    }

    #[test]
    fn a_plain_description_is_one_paragraph_per_text_block() {
        let md = "multi\nline\n\nsecond paragraph";
        let blocks = parse(md);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].shape(), (Kind::Paragraph, 0, "multi\nline"));
        assert_eq!(roundtrip(md), md);
        assert_eq!(roundtrip("just text"), "just text");
        assert!(parse("").is_empty());
    }

    #[test]
    fn numbering_counts_runs_and_levels() {
        let blocks = parse("1. a\n2. b\n  1. c\n  2. d\n3. e\n\ntext\n\n1. again");
        assert_eq!(numbers(&blocks), [1, 2, 1, 2, 3, 0, 1]);
        // The written numbers are renumbered even if the editor changed the order.
        let mut b = parse("1. a\n2. b\n3. c");
        b.remove(1);
        assert_eq!(serialize(&b), "1. a\n2. c");
    }

    #[test]
    fn text_that_looks_like_markup_is_escaped_and_comes_back() {
        for text in ["# not a heading", "- not a list", "1. not numbered", "> not a quote", "---", "```", "\\# already", "![](x.png)", "- [ ] box"] {
            let blocks = vec![Block::paragraph(text)];
            let md = serialize(&blocks);
            assert_ne!(md, text, "{text} must be escaped");
            let back = parse(&md);
            assert_eq!(back.len(), 1, "{text}");
            assert_eq!(back[0].shape(), (Kind::Paragraph, 0, text));
        }
        // A second line of a paragraph is escaped the same way.
        let md = serialize(&[Block::paragraph("first\n# second")]);
        assert_eq!(parse(&md)[0].text, "first\n# second");
    }

    #[test]
    fn code_keeps_its_content_and_longer_fences() {
        let b = Block::new(Kind::Code, "a\n```\nb");
        let md = serialize(&[b]);
        assert!(md.starts_with("````"));
        assert_eq!(parse(&md)[0].text, "a\n```\nb");
        let empty = serialize(&[Block::new(Kind::Code, "")]);
        assert_eq!(parse(&empty)[0].shape(), (Kind::Code, 0, ""));
    }

    #[test]
    fn list_items_with_more_lines_keep_them() {
        let blocks = vec![Block::item(Kind::Bullet, 1, "one\ntwo")];
        let md = serialize(&blocks);
        assert_eq!(md, "  - one\n    two");
        assert_eq!(parse(&md)[0].shape(), (Kind::Bullet, 1, "one\ntwo"));
    }

    #[test]
    fn empty_paragraphs_in_the_middle_are_kept() {
        let blocks = vec![Block::paragraph("a"), Block::paragraph(""), Block::paragraph("b"), Block::paragraph("")];
        let md = serialize(&blocks);
        assert_eq!(md, "a\n\n\n\nb");
        let back = parse(&md);
        assert_eq!(back.iter().map(|b| b.text.as_str()).collect::<Vec<_>>(), ["a", "", "b"]);
    }

    #[test]
    fn windows_line_endings_are_read() {
        let blocks = parse("# T\r\n\r\n- a\r\n- b");
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[0].text, "T");
    }

    #[test]
    fn plain_text_has_no_marks() {
        let md = "# Title\n\nSome **bold**, *italic*, ~~gone~~ and `code` with [a link](https://example.com).\n\n- one\n- [x] two\n\n1. first\n\n![](attachments/t/a.png)";
        assert_eq!(plain_text(md), "Title\nSome bold, italic, gone and code with a link.\n• one\n[x] two\n1. first\n[image]");
        assert_eq!(plain_text("see [@Plan](task:abc) now"), "see @Plan now");
    }

    #[test]
    fn image_paths_are_listed() {
        assert_eq!(image_paths("a\n\n![](attachments/t/a.png)\n![x](attachments/t/b.jpg)\ntext"), ["attachments/t/a.png", "attachments/t/b.jpg"]);
    }
}
