//! "@" mentions of tasks in descriptions. On disk a mention is a plain Markdown link, `[@Title](task:<id>)`; on
//! screen only `@Title` is seen and it behaves as one character. Offsets here are character offsets, the unit of the
//! egui cursor. Everything except `Data::refresh_mentions` is pure.

use super::{blocks, layout, ops};
use crate::model::{Data, Task};
use std::collections::HashMap;
use std::ops::Range;

/// Longest text after "@" that still searches.
const MAX_QUERY: usize = 60;
/// Rows of the list.
pub const MAX_ROWS: usize = 8;
/// What the address of a mention starts with. Such a link never goes to the browser.
pub const SCHEME: &str = "task:";

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Mention {
    /// The whole `[@Title](task:id)`.
    pub all: Range<usize>,
    /// The visible `@Title`.
    pub label: Range<usize>,
    pub id: String,
}

/// The mentions of one block's text.
pub fn find(text: &str) -> Vec<Mention> {
    let chars = |byte: usize| ops::char_len(&text[..byte]);
    layout::spans(text)
        .into_iter()
        .filter(|(_, s)| s.mention)
        .map(|(r, _)| {
            let id = layout::mention_id(text, r.end);
            let end = r.end + "](".len() + SCHEME.len() + id.len() + ")".len();
            Mention { all: chars(r.start - 1)..chars(end), label: chars(r.start)..chars(r.end), id: id.to_string() }
        })
        .collect()
}

/// A cursor never stops inside a mention. `prev` is where it was (`None`, or a mouse click: take the nearer end).
pub fn snap(mentions: &[Mention], prev: Option<usize>, pos: usize) -> usize {
    let Some(m) = mentions.iter().find(|m| m.all.start < pos && pos < m.all.end) else { return pos };
    let forward = match prev {
        Some(p) if p != pos => p < pos,
        // Nearer end of what is seen: the brackets and the address take no room.
        _ => pos.saturating_sub(m.label.start) > m.label.end.saturating_sub(pos),
    };
    if forward { m.all.end } else { m.all.start }
}

/// The search that is being typed at `cursor`: the position of its "@" and the text after it.
pub fn query(text: &str, cursor: usize) -> Option<(usize, String)> {
    let chars: Vec<char> = text.chars().collect();
    let head = chars.get(..cursor)?;
    let at = head.iter().rposition(|c| *c == '@' || *c == '\n')?;
    let q = &head[at + 1..];
    if head[at] != '@' || q.len() > MAX_QUERY || q.first().is_some_and(|c| c.is_whitespace()) {
        return None;
    }
    // After a letter, a digit or "._-+" the "@" is part of an e-mail address or a word.
    if at > 0 && !(chars[at - 1].is_whitespace() || "([{«„“\"'—–".contains(chars[at - 1])) {
        return None;
    }
    // Not inside code, a link or another mention.
    let byte = ops::byte_at(text, at);
    if layout::spans(text).iter().any(|(r, s)| r.contains(&byte) && (s.code || s.link || s.mention || s.marker)) {
        return None;
    }
    Some((at, q.iter().collect()))
}

fn fold(s: &str) -> String {
    s.to_lowercase().replace('ё', "е")
}

/// 0: the title starts with the query, 1: a word does, 2: it is inside.
fn rank(title: &str, q: &str) -> Option<u8> {
    let title = fold(title);
    if title.starts_with(q) {
        return Some(0);
    }
    let mut boundary = true;
    let mut inside = false;
    for (i, c) in title.char_indices() {
        if title[i..].starts_with(q) {
            if boundary {
                return Some(1);
            }
            inside = true;
        }
        boundary = !c.is_alphanumeric();
    }
    inside.then_some(2)
}

/// The tasks and ideas the list offers in the description of `current`.
pub fn candidates<'a>(data: &'a Data, query: &str, current: &str) -> Vec<&'a Task> {
    let q = fold(query);
    let place = data.task(current).map(|t| (t.profile, t.project_id.as_deref()));
    let mut found: Vec<((u8, bool, bool, bool), &Task)> = data
        .tasks
        .iter()
        .filter(|t| t.id != current)
        .filter_map(|t| {
            let r = if q.is_empty() { 0 } else { rank(&t.title, &q)? };
            let elsewhere = place != Some((t.profile, t.project_id.as_deref()));
            Some(((r, elsewhere, t.is_closed(), t.idea), t))
        })
        .collect();
    found.sort_by_key(|x| x.0);
    found.into_iter().take(MAX_ROWS).map(|x| x.1).collect()
}

/// The visible text of a mention of a task.
fn label(title: &str) -> String {
    format!("@{}", title.replace('[', "(").replace(']', ")").replace(['\n', '\r'], " "))
}

/// Replaces the search `at..cursor` with a mention. Returns the text and the cursor after it.
pub fn insert(text: &str, at: usize, cursor: usize, title: &str, id: &str) -> (String, usize) {
    let (a, c) = (ops::byte_at(text, at), ops::byte_at(text, cursor));
    let mention = format!("[{}]({SCHEME}{id})", label(title));
    let tail = &text[c..];
    let space = tail.chars().next().is_none_or(|c| !(c.is_whitespace() || c.is_ascii_punctuation() || "»”“—–…".contains(c)));
    let pos = at + ops::char_len(&mention) + space as usize;
    (format!("{}{mention}{}{tail}", &text[..a], if space { " " } else { "" }), pos)
}

/// The description with every mention of a known task showing its present title; `None` when nothing changes.
/// Fenced code is left alone, and so is everything else.
fn retitle(md: &str, names: &HashMap<String, String>) -> Option<String> {
    let mut fence = 0;
    let mut changed = false;
    let lines: Vec<String> = md
        .split('\n')
        .map(|line| {
            let n = blocks::fence_len(line);
            if fence > 0 {
                if n >= fence && line.trim().chars().all(|c| c == '`') {
                    fence = 0;
                }
                return line.to_string();
            }
            fence = n;
            let mut out = line.to_string();
            if n == 0 && line.contains("](task:") {
                for m in find(line).iter().rev() {
                    let r = ops::byte_at(line, m.label.start)..ops::byte_at(line, m.label.end);
                    if let Some(name) = names.get(&m.id).filter(|name| **name != line[r.clone()]) {
                        out.replace_range(r, name);
                        changed = true;
                    }
                }
            }
            out
        })
        .collect();
    changed.then(|| lines.join("\n"))
}

impl Data {
    /// Renamed tasks show their new title in every mention. `updated` does not change: the user edited nothing.
    pub fn refresh_mentions(&mut self) -> bool {
        let names: HashMap<String, String> = self.tasks.iter().map(|t| (t.id.clone(), label(&t.title))).collect();
        let mut changed = false;
        for t in self.tasks.iter_mut().chain(self.trash.iter_mut().flat_map(|e| e.tasks.iter_mut())) {
            if let Some(md) = retitle(&t.description, &names) {
                t.description = md;
                changed = true;
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Profile, Status};
    use chrono::NaiveDate;

    #[test]
    fn the_list_opens_only_after_an_at_sign_that_starts_a_word() {
        for (text, want) in [
            ("@", Some((0, ""))),
            ("@rep", Some((0, "rep"))),
            ("see @two words ", Some((4, "two words "))),
            ("(@a", Some((1, "a"))),
            ("«@а", Some((1, "а"))),
            ("„@а", Some((1, "а"))),
            ("— @Ёлка", Some((2, "Ёлка"))),
            ("line\n@x", Some((5, "x"))),
            ("@x\nline", None),
            ("name@mail.com", None),
            ("mail me: name@", None),
            ("9@", None),
            ("a.@", None),
            ("a_@", None),
            ("a-@", None),
            ("a+@", None),
            ("@@", None),
            ("@ x", None),
            ("`@x`", None),
            ("`a @x` ", None),
            ("[a @x](https://b.c)", None),
            ("[@Done](task:1)", None),
            ("nothing", None),
        ] {
            let cursor = if text == "`@x`" { 3 } else if text.starts_with('`') { 5 } else if text.starts_with("[a ") { 5 } else if text.starts_with("[@") { 6 } else { ops::char_len(text) };
            assert_eq!(query(text, cursor), want.map(|(a, q): (usize, &str)| (a, q.to_string())), "{text:?}");
        }
        // A mail address at the start of a line, the cursor after the domain.
        assert_eq!(query("bob@x.org", 9), None);
        assert!(query(&format!("@{}", "a".repeat(60)), 61).is_some());
        assert!(query(&format!("@{}", "a".repeat(61)), 62).is_none());
    }

    fn data() -> Data {
        let now = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap().and_hms_opt(9, 0, 0).unwrap();
        let mut d = Data::default();
        let mut add = |id: &str, title: &str, project: Option<&str>, idea: bool, closed: bool| {
            let mut t = Task::new(Profile::Work, title, now);
            t.id = id.into();
            t.project_id = project.map(Into::into);
            t.idea = idea;
            if closed {
                t.set_status(Status::Done, now);
            }
            d.tasks.push(t);
        };
        add("cur", "Current report", Some("p"), false, false);
        add("inside", "Unreported things", Some("p"), false, false);
        add("word", "Weekly report", Some("p"), false, false);
        add("other", "Report elsewhere", None, false, false);
        add("idea", "Report idea", Some("p"), true, false);
        add("done", "Report done", Some("p"), false, true);
        add("start", "Report", Some("p"), false, false);
        add("yo", "Ёжик", None, false, false);
        d
    }

    #[test]
    fn the_candidates_are_ranked_and_never_the_open_task() {
        let d = data();
        let ids = |q: &str| candidates(&d, q, "cur").iter().map(|t| t.id.as_str()).collect::<Vec<_>>();
        assert_eq!(ids("REPORT"), ["start", "idea", "done", "other", "word", "inside"]);
        assert_eq!(ids("ежик"), ["yo"]);
        assert!(ids("zzz").is_empty());
        assert_eq!(ids("").len(), 7);
        assert_eq!(ids("")[0], "inside", "same project, open tasks first");
    }

    #[test]
    fn a_mention_is_written_as_a_link_and_found_again() {
        let (text, pos) = insert("see @rep", 4, 8, "A [draft]\nplan", "7");
        assert_eq!(text, "see [@A (draft) plan](task:7) ");
        assert_eq!(pos, ops::char_len(&text));
        let m = &find(&text)[0];
        assert_eq!((m.all.clone(), m.label.clone(), m.id.as_str()), (4..29, 5..20, "7"));
        // No space before punctuation or an existing space.
        assert_eq!(insert("@a, b", 0, 2, "T", "1").0, "[@T](task:1), b");
        assert_eq!(insert("@a b", 0, 2, "T", "1").0, "[@T](task:1) b");
        // A stray bracket before it does not swallow the mention; code does.
        assert_eq!(find("[ ] x [@T](task:1)").len(), 1);
        assert!(find("`[@T](task:1)`").is_empty());
        assert!(find("[T](task:1) [@T](https://x.y)").is_empty());
    }

    #[test]
    fn the_cursor_skips_over_a_mention() {
        let m = find("a [@Bob](task:1) b");
        let (s, e) = (m[0].all.start, m[0].all.end);
        assert_eq!(snap(&m, Some(s), s + 1), e, "moving right");
        assert_eq!(snap(&m, Some(e), e - 1), s, "moving left");
        assert_eq!(snap(&m, None, s + 1), s, "a click near the start");
        assert_eq!(snap(&m, None, e - 1), e);
        assert_eq!((snap(&m, Some(0), s), snap(&m, Some(0), e)), (s, e));
    }

    #[test]
    fn renaming_updates_mentions_outside_code_without_touching_updated() {
        let mut d = data();
        let md = "- [ ] [@Old](task:word) and `[@Old](task:word)`\n```\n[@Old](task:word)\n```\n[@Gone](task:nope)";
        d.tasks[1].description = md.into();
        let before = d.tasks[1].updated;
        assert!(d.refresh_mentions());
        assert_eq!(d.tasks[1].description, md.replacen("@Old", "@Weekly report", 1));
        assert_eq!(d.tasks[1].updated, before);
        assert!(!d.refresh_mentions());
    }
}
