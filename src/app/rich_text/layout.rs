//! Inline marks and how a block is drawn. The marks (`**`, `*`, `~~`, `` ` ``, `[text](url)`) stay in the text and are
//! drawn small and weak (like source mode in Obsidian); the text between them gets its style.

use super::blocks::Kind;
use super::mentions;
use crate::theme::{self, Pal};
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{Color32, FontId, Stroke};
use std::ops::Range;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: bool,
    /// The mark itself (`**`, the brackets and the address of a link).
    pub marker: bool,
    /// The `@Title` of a mention, `[@Title](task:id)`.
    pub mention: bool,
    /// A marker that is not shown at all: the brackets and the address of a mention.
    pub hidden: bool,
}

/// A piece of the text (byte range) with one style. The pieces cover the whole text, in order.
pub type Span = (Range<usize>, Style);

fn has_closer(rest: &str, mark: &str) -> bool {
    rest.contains(mark)
}

/// Splits the text into styled pieces. A mark only counts when it has a partner later in the text, so a lone `*`
/// stays a character.
pub fn spans(text: &str) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let (mut bold, mut italic, mut strike) = (false, false, false);
    let mut plain_start = 0;
    let mut i = 0;
    let b = text.as_bytes();
    let cur = |bold, italic, strike| Style { bold, italic, strike, ..Style::default() };
    macro_rules! flush {
        ($end:expr) => {
            if $end > plain_start {
                out.push((plain_start..$end, cur(bold, italic, strike)));
            }
        };
    }
    while i < b.len() {
        let rest = &text[i..];
        if rest.starts_with('\\') && rest.len() >= 2 && matches!(b[i + 1], b'*' | b'~' | b'`' | b'[' | b']' | b'\\') {
            i += 2;
            continue;
        }
        if rest.starts_with('`') {
            if let Some(end) = rest[1..].find('`') {
                flush!(i);
                let close = i + 1 + end;
                out.push((i..i + 1, Style { marker: true, ..cur(bold, italic, strike) }));
                if close > i + 1 {
                    out.push((i + 1..close, Style { code: true, ..cur(bold, italic, strike) }));
                }
                out.push((close..close + 1, Style { marker: true, ..cur(bold, italic, strike) }));
                i = close + 1;
                plain_start = i;
                continue;
            }
        }
        if rest.starts_with('[') {
            if let Some(mid) = rest.find("](") {
                if let Some(end) = rest[mid + 2..].find(')') {
                    let address = &rest[mid + 2..mid + 2 + end];
                    let task = address.starts_with(mentions::SCHEME);
                    // A stray "[" before a mention must not swallow it.
                    if !rest[1..mid].contains('\n') && !address.contains(char::is_whitespace) && !(task && rest[1..mid].contains('[')) {
                        let mention = task && rest[1..].starts_with('@');
                        flush!(i);
                        let base = cur(bold, italic, strike);
                        out.push((i..i + 1, Style { marker: true, hidden: mention, ..base }));
                        if mid > 1 {
                            out.push((i + 1..i + mid, Style { link: !mention, mention, ..base }));
                        }
                        let close = i + mid + 2 + end + 1;
                        out.push((i + mid..close, Style { marker: true, hidden: mention, ..base }));
                        i = close;
                        plain_start = i;
                        continue;
                    }
                }
            }
        }
        let mark = if rest.starts_with("**") {
            Some(("**", 0))
        } else if rest.starts_with("~~") {
            Some(("~~", 1))
        } else if rest.starts_with('*') {
            Some(("*", 2))
        } else {
            None
        };
        if let Some((m, which)) = mark {
            let on = [bold, strike, italic][which];
            let usable = on || has_closer(&rest[m.len()..], m);
            if usable {
                flush!(i);
                out.push((i..i + m.len(), Style { marker: true, ..cur(bold, italic, strike) }));
                match which {
                    0 => bold = !bold,
                    1 => strike = !strike,
                    _ => italic = !italic,
                }
                i += m.len();
                plain_start = i;
                continue;
            }
        }
        // Step over one whole character.
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
    flush!(b.len());
    out
}

/// The text without marks, as plain words.
pub fn strip_inline(text: &str) -> String {
    let mut out = String::new();
    for (r, s) in spans(text) {
        if !s.marker {
            out.push_str(&text[r]);
        }
    }
    out.replace("\\*", "*").replace("\\~", "~").replace("\\`", "`")
}

/// The task id of the mention whose label ends at byte `label_end` (at its `](`).
pub fn mention_id(text: &str, label_end: usize) -> &str {
    let rest = &text[label_end + "](".len() + mentions::SCHEME.len()..];
    rest.split(')').next().unwrap_or("")
}

/// The link under a byte offset, if the offset is on the text or the address of a link.
pub fn link_at(text: &str, byte: usize) -> Option<String> {
    let mut i = 0;
    while let Some(open) = text[i..].find('[') {
        let open = i + open;
        if let Some(mid) = text[open..].find("](") {
            if let Some(end) = text[open + mid + 2..].find(')') {
                let close = open + mid + 2 + end;
                if byte >= open && byte <= close {
                    return Some(text[open + mid + 2..close].to_string());
                }
                i = close + 1;
                continue;
            }
        }
        i = open + 1;
    }
    None
}

/// Text size and line height of a block kind.
pub fn metrics(kind: Kind) -> (f32, f32) {
    match kind {
        Kind::Heading(1) => (22.0, 30.0),
        Kind::Heading(2) => (18.0, 26.0),
        Kind::Heading(_) => (15.0, 22.0),
        Kind::Code => (13.0, 20.0),
        _ => (14.0, 21.0),
    }
}

const HIDDEN_SIZE: f32 = 0.01;

fn base_font(kind: Kind, bold: bool, size: f32) -> FontId {
    if bold || matches!(kind, Kind::Heading(_)) { theme::medium(size) } else { theme::reg(size) }
}

/// The layout of one block's text with the marks drawn weak and the styles applied.
/// `alive` says whether a mentioned task still exists.
pub fn job(text: &str, kind: Kind, p: &Pal, wrap_width: f32, alive: &dyn Fn(&str) -> bool) -> LayoutJob {
    let (size, line) = metrics(kind);
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;
    let color = match kind {
        Kind::Quote => p.text2,
        Kind::Todo(true) => p.muted,
        _ => p.text,
    };
    let strike_all = matches!(kind, Kind::Todo(true));
    if kind == Kind::Code {
        job.append(text, 0.0, TextFormat { font_id: theme::mono(size), color, line_height: Some(line), ..Default::default() });
        return job;
    }
    if text.is_empty() {
        job.append("", 0.0, TextFormat { font_id: base_font(kind, false, size), color, line_height: Some(line), ..Default::default() });
        return job;
    }
    for (range, s) in spans(text) {
        let mut f = TextFormat { font_id: base_font(kind, s.bold, size), color, line_height: Some(line), italics: s.italic, ..Default::default() };
        if s.strike || strike_all {
            f.strikethrough = Stroke::new(1.0, if s.marker { Color32::TRANSPARENT } else { color });
        }
        if s.code {
            f.font_id = theme::mono(size - 1.0);
            f.background = p.raised;
            f.expand_bg = 1.5;
        }
        if s.link {
            f.color = p.accent;
            f.underline = Stroke::new(1.0, p.accent);
        }
        if s.mention {
            if alive(mention_id(text, range.end)) {
                f.color = p.accent;
            } else {
                f.color = p.muted;
                f.strikethrough = Stroke::new(1.0, p.muted);
            }
        }
        if s.marker {
            f.font_id = base_font(kind, false, size * 0.78);
            f.color = theme::alpha(p.muted, 190);
            f.italics = false;
            f.background = Color32::TRANSPARENT;
        }
        // Invisible and practically without width; the line keeps its height.
        if s.hidden {
            f.font_id = theme::reg(HIDDEN_SIZE);
            f.color = Color32::TRANSPARENT;
            f.strikethrough = Stroke::NONE;
        }
        job.append(&text[range], 0.0, f);
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styled(text: &str) -> Vec<(String, bool, bool, bool, bool, bool, bool)> {
        spans(text).into_iter().map(|(r, s)| (text[r].to_string(), s.bold, s.italic, s.strike, s.code, s.link, s.marker)).collect()
    }

    #[test]
    fn the_spans_cover_the_text_exactly() {
        for t in ["plain", "**b** and *i* and ~~s~~ `c` [l](https://x.y)", "a * b", "**unclosed", "ünï **cödé** ✓", "`a*b*c`", "***both***", ""] {
            let joined: String = spans(t).iter().map(|(r, _)| &t[r.clone()]).collect();
            assert_eq!(joined, t);
        }
    }

    #[test]
    fn marks_are_found_and_the_content_is_styled() {
        let s = styled("a **b** c");
        assert_eq!(s.len(), 5);
        assert_eq!(s[1], ("**".into(), false, false, false, false, false, true));
        assert_eq!(s[2], ("b".into(), true, false, false, false, false, false));
        let s = styled("x `y*z` w");
        assert_eq!(s[2].0, "y*z");
        assert!(s[2].4, "code");
        let s = styled("[site](https://a.b/c)");
        assert!(s[1].5 && s[1].0 == "site");
        assert!(s[2].6 && s[2].0 == "](https://a.b/c)");
    }

    #[test]
    fn a_lone_mark_is_just_a_character() {
        let s = styled("2 * 3 = 6");
        assert_eq!(s.len(), 1);
        assert!(!styled("**oops")[0].6);
    }

    #[test]
    fn stripping_removes_only_marks() {
        assert_eq!(strip_inline("**a** *b* ~~c~~ `d` [e](https://f.g)"), "a b c d e");
        assert_eq!(strip_inline("2 * 3"), "2 * 3");
        assert_eq!(strip_inline("\\*literal\\*"), "*literal*");
    }

    #[test]
    fn a_mention_hides_its_brackets_and_address() {
        let ctx = eframe::egui::Context::default();
        theme::install(&ctx, theme::ThemeMode::Dark);
        for zoom in [1.0, 1.25, 1.5] {
            ctx.set_zoom_factor(zoom);
            let mut widths = [0.0, 0.0];
            let mut out = ctx.run_ui(Default::default(), |ui| {
                for (w, text) in widths.iter_mut().zip(["a @Write the script b", "a [@Write the script](task:0123456789abcdef) b"]) {
                    let job = job(text, Kind::Paragraph, &Pal::dark(), 900.0, &|_| true);
                    let g = ui.fonts_mut(|f| f.layout_job(job));
                    assert_eq!(g.rows.len(), 1);
                    assert!((g.size().y - 21.0).abs() < 0.5, "{}", g.size().y);
                    *w = g.size().x;
                }
            });
            out.textures_delta.clear();
            assert!((widths[1] - widths[0]).abs() < 1.5, "zoom {zoom}: {widths:?}");
        }
        assert_eq!(strip_inline("see [@A b](task:1)."), "see @A b.");
    }

    #[test]
    fn a_link_is_found_by_position() {
        let t = "see [site](https://a.b) now";
        assert_eq!(link_at(t, 6).as_deref(), Some("https://a.b"));
        assert_eq!(link_at(t, 15).as_deref(), Some("https://a.b"));
        assert_eq!(link_at(t, 1), None);
        assert_eq!(link_at(t, t.len() - 1), None);
    }
}
