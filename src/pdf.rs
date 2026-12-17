//! A4 work report: header, summary, then one section per project with its completed tasks and subtasks.
//!
//! Pure Rust (`printpdf`, builds on GNU and MSVC). Noto Sans (SIL OFL, see `assets/fonts/OFL.txt`)
//! is embedded, and printpdf subsets it, so Latin and Cyrillic text render correctly.

use printpdf::{
    Color, Line, LinePoint, Mm, Op, ParsedFont, PdfDocument, PdfFontHandle, PdfPage, PdfSaveOptions, Point, Pt, Rgb, TextItem,
};

const REGULAR: &[u8] = include_bytes!("../assets/fonts/NotoSans-Regular.ttf");
const BOLD: &[u8] = include_bytes!("../assets/fonts/NotoSans-Bold.ttf");

const PAGE_W: f32 = 210.0;
const PAGE_H: f32 = 297.0;
const MARGIN: f32 = 20.0;
/// Millimetres per point.
const MM: f32 = 25.4 / 72.0;
/// Task text starts here (under the project name); subtasks hang a further `SUB_OFF` to the right.
const TASK_X: f32 = MARGIN + 6.0;
const SUB_OFF: f32 = 7.0;
const TASK_SIZE: f32 = 11.0;
const SUB_SIZE: f32 = 10.5;
const TASK_LH: f32 = 5.4;
const SUB_LH: f32 = 5.1;
const DATE_SIZE: f32 = 10.0;

pub struct Sub {
    pub title: String,
    pub date: String,
}

pub struct Task {
    pub title: String,
    pub date: String,
    /// Only there to show where the subtasks belong: grey, with the "(parent task)" label, no date.
    pub context: bool,
    pub subs: Vec<Sub>,
}

pub struct Group {
    /// `0xRRGGBB`.
    pub color: u32,
    pub name: String,
    /// "12 tasks".
    pub count: String,
    pub tasks: Vec<Task>,
}

pub struct SummaryLine {
    pub color: u32,
    pub name: String,
    pub count: String,
}

pub struct Doc {
    pub title: String,
    pub subtitle: String,
    pub generated: String,
    /// Bold "Completed tasks: 24", then the muted note ("including 9 subtasks").
    pub total: String,
    pub total_note: String,
    /// Per-project counts; empty when there is a single project.
    pub summary: Vec<SummaryLine>,
    pub groups: Vec<Group>,
    pub parent_label: String,
    pub continued: String,
    /// "Page {n} of {total}" in the interface language.
    pub page_label: String,
}

enum Item {
    Text { x: f32, y: f32, size: f32, bold: bool, grey: f32, text: String },
    Line { pts: Vec<(f32, f32)>, width: f32, rgb: (f32, f32, f32) },
}

struct Fonts {
    regular: ParsedFont,
    bold: ParsedFont,
}

impl Fonts {
    /// Text width in millimetres.
    fn width(&self, text: &str, size: f32, bold: bool) -> f32 {
        let f = if bold { &self.bold } else { &self.regular };
        let upm = f.units_per_em.max(1) as f32;
        text.chars()
            .map(|c| f.lookup_glyph_index(c as u32).and_then(|g| f.get_glyph_width(g)).unwrap_or((upm * 0.5) as u16) as f32)
            .sum::<f32>()
            / upm
            * size
            * MM
    }

    /// Greedy word wrap (long words are split by characters).
    fn wrap(&self, text: &str, size: f32, max: f32) -> Vec<String> {
        let mut lines = Vec::new();
        let mut cur = String::new();
        for word in text.split_whitespace() {
            let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
            if self.width(&cand, size, false) <= max {
                cur = cand;
                continue;
            }
            if !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
            }
            let mut piece = String::new();
            for ch in word.chars() {
                let mut next = piece.clone();
                next.push(ch);
                if self.width(&next, size, false) > max && !piece.is_empty() {
                    lines.push(std::mem::take(&mut piece));
                }
                piece.push(ch);
            }
            cur = piece;
        }
        if !cur.is_empty() || lines.is_empty() {
            lines.push(cur);
        }
        lines
    }
}

fn pt(mm: f32) -> Pt {
    Pt(mm / MM)
}

fn rgb(c: u32) -> (f32, f32, f32) {
    (((c >> 16) & 0xff) as f32 / 255.0, ((c >> 8) & 0xff) as f32 / 255.0, (c & 0xff) as f32 / 255.0)
}

/// Pages of items; `y` is the top of the next element, in millimetres from the top of the page.
struct Layout<'a> {
    fonts: &'a Fonts,
    pages: Vec<Vec<Item>>,
    y: f32,
    bottom: f32,
    date_w: f32,
    cont: &'a str,
}

impl Layout<'_> {
    fn put(&mut self, item: Item) {
        self.pages.last_mut().expect("page").push(item);
    }
    fn text(&mut self, x: f32, y: f32, size: f32, bold: bool, grey: f32, text: &str) {
        self.put(Item::Text { x, y, size, bold, grey, text: text.to_string() });
    }
    fn line(&mut self, pts: Vec<(f32, f32)>, width: f32, rgb: (f32, f32, f32)) {
        self.put(Item::Line { pts, width, rgb });
    }
    /// A filled square of `s` mm (a thick, short line).
    fn square(&mut self, x: f32, y: f32, s: f32, color: u32) {
        self.line(vec![(x + s / 2.0, y), (x + s / 2.0, y + s)], s, rgb(color));
    }
    fn new_page(&mut self) {
        self.pages.push(Vec::new());
        self.y = MARGIN;
    }
    fn at_top(&self) -> bool {
        self.y <= MARGIN + 0.01
    }

    /// Project heading: colour square, bold name, count on the right, thin rule.
    fn heading(&mut self, g: &Group, continued: bool) {
        if !self.at_top() {
            self.y += 8.0;
        }
        let (y, base) = (self.y, self.y + 3.8);
        self.square(MARGIN, y + 0.2, 3.6, g.color);
        let name = if continued { format!("{} {}", g.name, self.cont) } else { g.name.clone() };
        self.text(MARGIN + 6.0, base, 13.0, true, 0.1, &name);
        if !continued {
            let w = self.fonts.width(&g.count, 10.0, false);
            self.text(PAGE_W - MARGIN - w, base, 10.0, false, 0.5, &g.count);
        }
        self.line(vec![(MARGIN, y + 6.4), (PAGE_W - MARGIN, y + 6.4)], 0.35, (0.8, 0.8, 0.8));
        self.y += H_HEAD;
    }

    fn wrap_task(&self, title: &str, sub: bool, extra: f32) -> Vec<String> {
        let (x, size) = if sub { (TASK_X + SUB_OFF, SUB_SIZE) } else { (TASK_X, TASK_SIZE) };
        self.fonts.wrap(title, size, (PAGE_W - MARGIN - x - self.date_w - extra).max(30.0))
    }
}

/// Space a heading takes (the gap above it is added when it is not at the top of a page).
const H_HEAD: f32 = 9.2;

/// Places everything on pages (footers included).
fn layout(doc: &Doc, fonts: &Fonts) -> Vec<Vec<Item>> {
    let dates = doc.groups.iter().flat_map(|g| g.tasks.iter().flat_map(|t| std::iter::once(&t.date).chain(t.subs.iter().map(|s| &s.date))));
    let date_w = dates.map(|d| fonts.width(d, DATE_SIZE, false)).fold(0.0, f32::max) + 4.0;
    let mut l = Layout { fonts, pages: vec![Vec::new()], y: MARGIN, bottom: PAGE_H - MARGIN - 4.0, date_w, cont: &doc.continued };

    // Header and summary.
    let y0 = MARGIN + 7.0;
    l.text(MARGIN, y0, 22.0, true, 0.1, &doc.title);
    l.text(MARGIN, y0 + 8.0, 11.5, false, 0.35, &doc.subtitle);
    l.text(MARGIN, y0 + 13.5, 9.5, false, 0.55, &doc.generated);
    l.line(vec![(MARGIN, y0 + 17.5), (PAGE_W - MARGIN, y0 + 17.5)], 0.6, (0.75, 0.75, 0.75));
    l.y = y0 + 26.0;
    l.text(MARGIN, l.y, 13.0, true, 0.1, &doc.total);
    if !doc.total_note.is_empty() {
        let x = MARGIN + fonts.width(&doc.total, 13.0, true) + 3.0;
        l.text(x, l.y, 10.5, false, 0.5, &doc.total_note);
    }
    l.y += 3.0;
    for s in &doc.summary {
        l.square(MARGIN, l.y + 1.3, 2.8, s.color);
        l.text(MARGIN + 6.0, l.y + 4.0, 10.5, false, 0.25, &s.name);
        let w = fonts.width(&s.count, 10.5, false);
        l.text(MARGIN + 100.0 - w, l.y + 4.0, 10.5, false, 0.5, &s.count);
        l.y += 5.6;
    }
    l.y += 4.0;

    for g in &doc.groups {
        let mut need_head = true;
        let mut continued = false;
        for t in &g.tasks {
            let label_w = if t.context { fonts.width(&doc.parent_label, 9.0, false) + 2.5 } else { 0.0 };
            let lines = l.wrap_task(&t.title, false, label_w);
            let first_sub = t.subs.first().map_or(0.0, |s| SUB_LH * l.wrap_task(&s.title, true, 0.0).len() as f32);
            let block = TASK_LH * lines.len() as f32 + first_sub;
            // A heading stays with its first row, a parent with its first subtask.
            let head = if need_head { H_HEAD + if l.at_top() { 0.0 } else { 8.0 } } else { 0.0 };
            if l.y + head + block > l.bottom && !l.at_top() {
                l.new_page();
                if !need_head {
                    need_head = true;
                    continued = true;
                }
            }
            if need_head {
                l.heading(g, continued);
                need_head = false;
            }
            let y = l.y;
            let grey = if t.context { 0.5 } else { 0.1 };
            for (i, line) in lines.iter().enumerate() {
                l.text(TASK_X, y + 4.0 + TASK_LH * i as f32, TASK_SIZE, false, grey, line);
            }
            if t.context {
                let last = lines.last().map_or("", |s| s.as_str());
                let x = TASK_X + fonts.width(last, TASK_SIZE, false) + 2.5;
                l.text(x, y + 4.0 + TASK_LH * (lines.len() - 1) as f32, 9.0, false, 0.6, &doc.parent_label);
            } else {
                let w = fonts.width(&t.date, DATE_SIZE, false);
                l.text(PAGE_W - MARGIN - w, y + 4.0, DATE_SIZE, false, 0.45, &t.date);
            }
            l.y += TASK_LH * lines.len() as f32;
            // Tree connector: a vertical line from the parent down to each tick.
            let vx = TASK_X + 2.0;
            let mut from = l.y - 0.4;
            for s in &t.subs {
                let sl = l.wrap_task(&s.title, true, 0.0);
                let h = SUB_LH * sl.len() as f32;
                if l.y + h > l.bottom {
                    l.new_page();
                    l.heading(g, true);
                    from = l.y - 1.0;
                }
                let y = l.y + 0.6;
                let tick = y + 2.7;
                l.line(vec![(vx, from), (vx, tick)], 0.4, (0.72, 0.72, 0.72));
                l.line(vec![(vx, tick), (vx + 3.8, tick)], 0.4, (0.72, 0.72, 0.72));
                from = tick;
                for (i, line) in sl.iter().enumerate() {
                    l.text(TASK_X + SUB_OFF, y + 3.8 + SUB_LH * i as f32, SUB_SIZE, false, 0.2, line);
                }
                let w = fonts.width(&s.date, DATE_SIZE, false);
                l.text(PAGE_W - MARGIN - w, y + 3.8, DATE_SIZE, false, 0.45, &s.date);
                l.y += h + 0.8;
            }
            l.y += if t.subs.is_empty() { 1.6 } else { 1.2 };
        }
    }

    // Footers need the page count, so they are added last.
    let mut pages = l.pages;
    let total = pages.len();
    for (i, page) in pages.iter_mut().enumerate() {
        let label = doc.page_label.replace("{n}", &(i + 1).to_string()).replace("{total}", &total.to_string());
        let w = fonts.width(&label, 9.0, false);
        let fy = PAGE_H - MARGIN + 2.0;
        page.push(Item::Line { pts: vec![(MARGIN, fy - 4.5), (PAGE_W - MARGIN, fy - 4.5)], width: 0.3, rgb: (0.85, 0.85, 0.85) });
        page.push(Item::Text { x: PAGE_W - MARGIN - w, y: fy, size: 9.0, bold: false, grey: 0.5, text: label });
        page.push(Item::Text { x: MARGIN, y: fy, size: 9.0, bold: false, grey: 0.5, text: "Planora".into() });
    }

    pages
}

/// Renders the report. Errors when there is nothing to report.
pub fn render(doc: &Doc) -> Result<Vec<u8>, String> {
    if doc.groups.is_empty() {
        return Err("nothing to report".into());
    }
    let mut warn = Vec::new();
    let fonts = Fonts {
        regular: ParsedFont::from_bytes(REGULAR, 0, &mut warn).ok_or("regular font")?,
        bold: ParsedFont::from_bytes(BOLD, 0, &mut warn).ok_or("bold font")?,
    };
    let pages = layout(doc, &fonts);
    let mut pdf = PdfDocument::new(&doc.title);
    let regular = pdf.add_font(&fonts.regular);
    let bold = pdf.add_font(&fonts.bold);
    let grey = |g: f32| Color::Rgb(Rgb { r: g, g, b: g, icc_profile: None });
    let mut out_pages = Vec::new();
    for items in &pages {
        let mut ops: Vec<Op> = Vec::new();
        for it in items {
            match it {
                Item::Text { x, y, size, bold: b, grey: g, text } => {
                    ops.push(Op::StartTextSection);
                    ops.push(Op::SetTextCursor { pos: Point { x: pt(*x), y: pt(PAGE_H - *y) } });
                    ops.push(Op::SetFont { font: PdfFontHandle::External(if *b { bold.clone() } else { regular.clone() }), size: Pt(*size) });
                    ops.push(Op::SetFillColor { col: grey(*g) });
                    ops.push(Op::ShowText { items: vec![TextItem::Text(text.clone())] });
                    ops.push(Op::EndTextSection);
                }
                Item::Line { pts, width, rgb } => {
                    ops.push(Op::SetOutlineColor { col: Color::Rgb(Rgb { r: rgb.0, g: rgb.1, b: rgb.2, icc_profile: None }) });
                    ops.push(Op::SetOutlineThickness { pt: Pt(*width / MM) });
                    ops.push(Op::DrawLine {
                        line: Line {
                            points: pts.iter().map(|(x, y)| LinePoint { p: Point { x: pt(*x), y: pt(PAGE_H - *y) }, bezier: false }).collect(),
                            is_closed: false,
                        },
                    });
                }
            }
        }
        out_pages.push(PdfPage::new(Mm(PAGE_W), Mm(PAGE_H), ops));
    }
    let bytes = pdf.with_pages(out_pages).save(&PdfSaveOptions::default(), &mut Vec::new());
    if bytes.is_empty() {
        return Err("empty pdf".into());
    }
    Ok(bytes)
}

/// Makes a string safe to use as a Windows file name.
pub fn sanitize_file_name(s: &str) -> String {
    let cleaned: String = s.chars().map(|c| if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() { '_' } else { c }).collect();
    let t = cleaned.trim().trim_end_matches('.').trim();
    if t.is_empty() { "Planora".into() } else { t.chars().take(120).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(title: &str, date: &str, subs: &[&str]) -> Task {
        Task { title: title.into(), date: date.into(), context: false, subs: subs.iter().map(|s| Sub { title: (*s).into(), date: "Dec 16".into() }).collect() }
    }

    fn group(name: &str, tasks: Vec<Task>) -> Group {
        Group { color: 0x4f6bff, name: name.into(), count: format!("{} tasks", tasks.len()), tasks }
    }

    fn doc(groups: Vec<Group>) -> Doc {
        Doc {
            title: "Отчёт о проделанной работе / Work report".into(),
            subtitle: "Dec 14 \u{2013} Dec 20, 2026 \u{b7} Work".into(),
            generated: "Generated on December 17, 2026".into(),
            total: "Completed tasks: 3".into(),
            total_note: "including 1 subtask".into(),
            summary: vec![SummaryLine { color: 0x4f6bff, name: "Проект «Ремонт»".into(), count: "\u{2014} 12".into() }],
            groups,
            parent_label: "(parent task)".into(),
            continued: "(continued)".into(),
            page_label: "Page {n} of {total}".into(),
        }
    }

    fn big(projects: usize, per: usize) -> Doc {
        let groups = (0..projects)
            .map(|p| {
                let tasks = (0..per)
                    .map(|i| {
                        let subs: &[&str] = if i % 3 == 0 { &["Подзадача один", "Subtask two with a rather long title that has to wrap onto the next line of the page"] } else { &[] };
                        let mut t = task(&format!("Task {i}: a reasonably long title that may need to wrap onto a second line when the page is narrow, Завдання {i} \u{d7}3"), "Dec 15", subs);
                        t.context = i % 7 == 1;
                        t
                    })
                    .collect();
                group(&format!("Project {p} Проєкт"), tasks)
            })
            .collect();
        doc(groups)
    }

    fn fonts() -> Fonts {
        let mut w = Vec::new();
        Fonts { regular: ParsedFont::from_bytes(REGULAR, 0, &mut w).unwrap(), bold: ParsedFont::from_bytes(BOLD, 0, &mut w).unwrap() }
    }

    fn page_count(bytes: &[u8]) -> usize {
        PdfDocument::parse(bytes, &printpdf::PdfParseOptions::default(), &mut Vec::new()).unwrap().pages.len()
    }

    #[test]
    fn renders_cyrillic_and_latin() {
        let bytes = render(&doc(vec![group("Проєкт", vec![task("Купить молоко", "Dec 15", &["Зайти в магазин"]), task("Call the dentist", "Dec 16", &[])])])).unwrap();
        assert!(bytes.starts_with(b"%PDF") && bytes.len() > 5_000);
        assert_eq!(page_count(&bytes), 1);
    }

    #[test]
    fn symbols_used_in_the_report_are_in_the_font() {
        let f = fonts();
        for c in ['\u{d7}', '\u{2014}', '\u{2013}', '\u{b7}', '\u{ab}', '\u{bb}', '\u{456}', '\u{454}'] {
            assert!(f.regular.lookup_glyph_index(c as u32).is_some() && f.bold.lookup_glyph_index(c as u32).is_some(), "missing {c}");
        }
    }

    #[test]
    fn many_tasks_break_pages_and_the_project_continues() {
        let d = big(6, 25);
        let bytes = render(&d).unwrap();
        assert!(page_count(&bytes) >= 4);
        assert!(bytes.len() < 400_000, "size {}", bytes.len());
        let pages = layout(&d, &fonts());
        let continued = pages.iter().flatten().filter(|i| matches!(i, Item::Text { text, .. } if text.ends_with("(continued)"))).count();
        assert!(continued >= 1, "a project that runs over a page repeats its heading");
    }

    #[test]
    fn a_heading_is_never_the_last_thing_on_a_page() {
        // Different counts move the page breaks around; none may leave a heading at the bottom.
        for per in 1..40 {
            let pages = layout(&big(5, per), &fonts());
            for (n, page) in pages.iter().enumerate() {
                let body = |i: &&Item| matches!(i, Item::Text { size, .. } if *size != 9.0);
                let ys: Vec<(f32, bool)> = page.iter().filter(body).map(|i| match i { Item::Text { y, size, bold, .. } => (*y, *size == 13.0 && *bold), _ => unreachable!() }).collect();
                let lowest = ys.iter().cloned().fold((0.0, false), |a, b| if b.0 > a.0 { b } else { a });
                assert!(!lowest.1, "per {per}, page {n}: heading is the lowest text");
            }
        }
    }

    #[test]
    fn nothing_to_report_is_not_rendered() {
        assert!(render(&doc(Vec::new())).is_err());
    }

    #[test]
    fn file_names_are_sanitised() {
        assert_eq!(sanitize_file_name("a/b:c*?"), "a_b_c__");
        assert_eq!(sanitize_file_name("  "), "Planora");
        assert_eq!(sanitize_file_name("Ремонт."), "Ремонт");
    }
}
