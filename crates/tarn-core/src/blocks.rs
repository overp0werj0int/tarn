//! A note as a flat list of blocks (`behavior/blocks.md`, section 1), parsed with pulldown-cmark.
//!
//! The model and its rules follow omarky's `lib/blocks.js`: every top-level block knows its source
//! lines; lists, quotes, alerts and footnotes hold their child blocks; inline text is a list of
//! styled runs whose plain text is exactly what the reader sees. Front matter is cut out first
//! with its lines blanked, so every later block keeps its true line numbers (BLK-04).

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;

use pulldown_cmark::{Alignment, CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd};

use crate::md::{self, Img};

/// One stretch of inline text with one style (omarky's run).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub t: String,
    pub b: bool,
    pub i: bool,
    pub s: bool,
    /// `==highlighted text==` or `<mark>...</mark>` inline mark.
    pub mark: bool,
    /// `~subscript~` or `<sub>...</sub>` inline run.
    pub sub: bool,
    /// `^superscript^` or `<sup>...</sup>` inline run.
    pub sup: bool,
    /// `<kbd>...</kbd>` inline keycap badge.
    pub kbd: bool,
    pub code: bool,
    /// Raw inline HTML, shown literally (PAGE-80).
    pub raw: bool,
    /// A hard break: `t` is "\n".
    pub br: bool,
    /// A soft break: `t` is " ".
    pub soft: bool,
    /// A footnote citation, its number in `t`.
    pub note: bool,
    /// The anchor this run is, `fnref-N-M` for a citation.
    pub anchor: Option<String>,
    /// An inline image (`![alt](src)` or `![[file.png]]`); `t` is its alt text.
    pub img: Option<Img>,
    pub link: Option<Link>,
}

impl Run {
    fn text(t: impl Into<String>) -> Run {
        Run { t: t.into(), ..Run::default() }
    }
    /// Plain prose: no code, HTML, keycap, break, citation, image or link, so typographer,
    /// autolinks and tags may touch it.
    fn plain(&self) -> bool {
        !self.code && !self.raw && !self.kbd && !self.br && !self.soft && !self.note && self.img.is_none() && self.anchor.is_none() && self.link.is_none()
    }
    fn same_style(&self, o: &Run) -> bool {
        self.b == o.b && self.i == o.i && self.s == o.s && self.mark == o.mark && self.sub == o.sub && self.sup == o.sup
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Url(String),
    /// `#fn-N` and other anchors in the note.
    Anchor(String),
    /// `[[target]]`, Tarn's note link (BLK-101).
    Wiki(String),
    /// `#tag`, Tarn's tag (BLK-101).
    Tag(String),
}

/// The text the reader sees in `runs`.
pub fn plain(runs: &[Run]) -> String {
    runs.iter().map(|r| r.t.as_str()).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub kind: Kind,
    /// Source lines, 0-based, end exclusive.
    pub lines: Range<usize>,
    /// A hash of the block's source lines and its ordinal among equal ones, so a block keeps its
    /// key across edits elsewhere and reloads. Set on top-level blocks only.
    pub key: (u64, u32),
    /// The block's find piece (`Doc::pieces`), for paragraphs, headings, code and diffs.
    pub pid: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    FrontMatter { title: String, fields: Vec<Field> },
    Heading { level: usize, runs: Vec<Run>, text: String, slug: String },
    Paragraph { runs: Vec<Run> },
    List(List),
    Quote { blocks: Vec<Block> },
    Alert { kind: Alert, blocks: Vec<Block> },
    Code { lang: String, text: String },
    Diff { lang: String, text: String, lines: Vec<DiffLine>, added: usize, removed: usize },
    Table(Table),
    Rule,
    Image { img: Img, title: String },
    /// HTML that is only `<img>` tags, or a paragraph of only images (BLK-101).
    Gallery { items: Vec<GalleryItem> },
    /// Raw HTML, shown literally. Comments are dropped.
    Html { text: String },
    /// Safe `<details><summary>...</summary>...</details>` collapsible disclosure block (`P-MD-06`).
    Details { summary: Vec<Run>, open: bool, blocks: Vec<Block>, summary_pid: Option<usize> },
    Footnotes { items: Vec<Footnote> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub key: String,
    pub kind: FieldKind,
    pub value: String,
    pub items: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Pill,
    List,
    Link,
    Text,
    Empty,
}

#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub ordered: bool,
    pub start: u64,
    pub tight: bool,
    pub depth: usize,
    pub tasks: bool,
    pub items: Vec<Item>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    None,
    Todo,
    Done,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// The item's own number, or start + position.
    pub number: u64,
    pub task: Task,
    /// The source line of the item's marker.
    pub line: usize,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alert {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl Alert {
    fn parse(s: &str) -> Option<Alert> {
        Some(match s.to_ascii_uppercase().as_str() {
            "NOTE" => Alert::Note,
            "TIP" => Alert::Tip,
            "IMPORTANT" => Alert::Important,
            "WARNING" => Alert::Warning,
            "CAUTION" => Alert::Caution,
            _ => return None,
        })
    }
    pub fn title(self) -> &'static str {
        match self {
            Alert::Note => "Note",
            Alert::Tip => "Tip",
            Alert::Important => "Important",
            Alert::Warning => "Warning",
            Alert::Caution => "Caution",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffKind {
    Meta,
    Hunk,
    Add,
    Del,
    Ctx,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiffLine {
    pub kind: DiffKind,
    pub sign: &'static str,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableFormat {
    Markdown,
    Csv,
    Tsv,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub aligns: Vec<Align>,
    pub header: Vec<Vec<Run>>,
    pub rows: Vec<Vec<Vec<Run>>>,
    /// Columns whose every non-empty body cell is a number, set right-aligned in tabular figures.
    pub numeric: Vec<bool>,
    pub header_pids: Vec<usize>,
    pub row_pids: Vec<Vec<usize>>,
}

impl Table {
    /// Number of columns in the table (`header` and `aligns`, matching `BLK-68`).
    pub fn col_count(&self) -> usize {
        self.header.len().max(self.aligns.len())
    }

    fn cell_text(cells: &[Vec<Run>], col: usize) -> String {
        cells.get(col).map_or_else(String::new, |runs| plain(runs))
    }

    /// Serializes the table as RFC-4180 CSV (quoting any cell containing `,`, `"`, `\n`, or `\r`
    /// and doubling internal `"`).
    pub fn to_csv(&self) -> String {
        let n = self.col_count();
        let row_line = |cells: &[Vec<Run>]| -> String {
            (0..n).map(|i| csv_cell(&Self::cell_text(cells, i))).collect::<Vec<_>>().join(",")
        };
        let mut lines = Vec::with_capacity(1 + self.rows.len());
        lines.push(row_line(&self.header));
        for rw in &self.rows {
            lines.push(row_line(rw));
        }
        lines.join("\n")
    }

    /// Serializes the table as TSV, escaping tabs (`\t`) and line breaks (`\r\n`, `\n`, `\r`)
    /// inside cells so spreadsheet paste preserves exact row and column boundaries.
    pub fn to_tsv(&self) -> String {
        let n = self.col_count();
        let row_line = |cells: &[Vec<Run>]| -> String {
            (0..n).map(|i| tsv_cell(&Self::cell_text(cells, i))).collect::<Vec<_>>().join("\t")
        };
        let mut lines = Vec::with_capacity(1 + self.rows.len());
        lines.push(row_line(&self.header));
        for rw in &self.rows {
            lines.push(row_line(rw));
        }
        lines.join("\n")
    }

    /// Serializes the parsed table back to GFM pipe Markdown (used as fallback when raw source
    /// lines are unavailable).
    pub fn to_markdown(&self) -> String {
        let n = self.col_count();
        let fmt_row = |cells: &[Vec<Run>]| -> String {
            let inner = (0..n).map(|i| md_cell(&Self::cell_text(cells, i))).collect::<Vec<_>>().join(" | ");
            format!("| {inner} |")
        };
        let sep = (0..n)
            .map(|i| match self.aligns.get(i).copied().unwrap_or(Align::None) {
                Align::None => "---",
                Align::Left => ":---",
                Align::Center => ":---:",
                Align::Right => "---:",
            })
            .collect::<Vec<_>>()
            .join(" | ");
        let mut lines = Vec::with_capacity(2 + self.rows.len());
        lines.push(fmt_row(&self.header));
        lines.push(format!("| {sep} |"));
        for rw in &self.rows {
            lines.push(fmt_row(rw));
        }
        lines.join("\n")
    }

    /// Serializes the table in `fmt`. When `fmt == TableFormat::Markdown` and `raw_source` is
    /// provided (a table's original GFM source lines), preserves the raw Markdown verbatim.
    pub fn serialize(&self, fmt: TableFormat, raw_source: Option<&str>) -> String {
        match fmt {
            TableFormat::Markdown => match raw_source {
                Some(raw) if !raw.trim().is_empty() => raw.to_string(),
                _ => self.to_markdown(),
            },
            TableFormat::Csv => self.to_csv(),
            TableFormat::Tsv => self.to_tsv(),
        }
    }
}

fn csv_cell(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('"');
        for ch in s.chars() {
            if ch == '"' {
                out.push('"');
            }
            out.push(ch);
        }
        out.push('"');
        out
    } else {
        s.to_string()
    }
}

fn tsv_cell(s: &str) -> String {
    if !s.contains(['\t', '\n', '\r']) {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 4);
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\t' => out.push_str("\\t"),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                    out.push_str("\\n");
                } else {
                    out.push_str("\\r");
                }
            }
            '\n' => out.push_str("\\n"),
            _ => out.push(ch),
        }
    }
    out
}

fn md_cell(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '|' => out.push_str("\\|"),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str("<br>");
            }
            '\n' => out.push_str("<br>"),
            _ => out.push(ch),
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct GalleryItem {
    pub img: Img,
    pub title: String,
    /// CSS px from `width` and `height`, 0 when unset.
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Footnote {
    pub number: usize,
    pub label: String,
    pub anchor: String,
    /// How many times it is cited.
    pub refs: usize,
    pub blocks: Vec<Block>,
    /// The definition's own source lines: definitions may sit anywhere in the note.
    pub lines: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Heading {
    pub level: usize,
    pub text: String,
    pub slug: String,
    /// The top-level block index.
    pub index: usize,
    pub line: usize,
}

/// A piece of searchable text: its id is its index in `Doc::pieces`.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub block: usize,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Doc {
    pub blocks: Vec<Block>,
    pub headings: Vec<Heading>,
    /// Anchor name to top-level block index: heading slugs, `fn-N` and `fnref-N-M` (BLK-07).
    pub anchors: HashMap<String, usize>,
    pub pieces: Vec<Piece>,
    pub line_count: usize,
}

// ---------- Building ----------

fn parser_options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_SUBSCRIPT
        | Options::ENABLE_SUPERSCRIPT
        | Options::ENABLE_SMART_PUNCTUATION
        | Options::ENABLE_WIKILINKS
}

pub fn build(src: &str) -> Doc {
    let line_count = src.split('\n').count();
    let fm = crate::front_matter::split(src);
    let body = fm.as_ref().map_or(src, |f| f.body.as_str());
    let opts = parser_options();
    let ev: Vec<(Event, Range<usize>)> = Parser::new_ext(body, opts).into_offset_iter().collect();
    let mut w = Walker { src: body, ev, i: 0, starts: line_starts(body), cites: Vec::new(), defs: Vec::new() };
    let mut blocks = w.collect(0);
    if let Some(f) = &fm {
        blocks.insert(0, front_matter_block(f));
    }
    if let Some(b) = w.footnotes() {
        blocks.push(b);
    }
    stamp_keys(src, &mut blocks);
    let (headings, anchors, pieces) = index(&mut blocks);
    Doc { blocks, headings, anchors, pieces, line_count }
}

fn line_starts(s: &str) -> Vec<usize> {
    std::iter::once(0).chain(s.match_indices('\n').map(|(i, _)| i + 1)).collect()
}

struct Walker<'a> {
    src: &'a str,
    ev: Vec<(Event<'a>, Range<usize>)>,
    i: usize,
    starts: Vec<usize>,
    /// Cited labels in order of first citation, lowercased, with their counts.
    cites: Vec<(String, usize)>,
    /// Definitions in source order: label as written, blocks, first line.
    defs: Vec<(String, Vec<Block>, Range<usize>)>,
}

fn is_inline(e: &Event) -> bool {
    match e {
        Event::Text(_) | Event::Code(_) | Event::InlineHtml(_) | Event::FootnoteReference(_) | Event::SoftBreak | Event::HardBreak => true,
        Event::Start(t) => matches!(
            t,
            Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Subscript | Tag::Superscript | Tag::Link { .. } | Tag::Image { .. }
        ),
        Event::End(t) => matches!(
            t,
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Subscript | TagEnd::Superscript | TagEnd::Link | TagEnd::Image
        ),
        _ => false,
    }
}

impl<'a> Walker<'a> {
    fn line(&self, at: usize) -> usize {
        self.starts.partition_point(|&s| s <= at).saturating_sub(1)
    }

    /// The lines a byte range covers, trailing blank lines left out.
    fn lines(&self, r: &Range<usize>) -> Range<usize> {
        let b = self.src.as_bytes();
        let mut end = r.end.min(b.len());
        while end > r.start && b[end - 1].is_ascii_whitespace() {
            end -= 1;
        }
        let first = self.line(r.start);
        first..(self.line(end.max(r.start + 1) - 1) + 1).max(first + 1)
    }

    fn block(&self, kind: Kind, r: &Range<usize>) -> Block {
        Block { kind, lines: self.lines(r), key: (0, 0), pid: None }
    }

    /// Blocks until the end of the enclosing container (consumed) or of the events.
    fn collect(&mut self, depth: usize) -> Vec<Block> {
        let mut out = Vec::new();
        while self.i < self.ev.len() {
            let e = &self.ev[self.i].0;
            if is_inline(e) {
                // A tight list item's text, which has no paragraph around it.
                let r0 = self.ev[self.i].1.clone();
                let (runs, r1) = self.inline();
                out.push(self.block(Kind::Paragraph { runs }, &(r0.start..r1.end)));
                continue;
            }
            match e {
                Event::End(_) => {
                    self.i += 1;
                    break;
                }
                Event::Start(_) => {
                    if let Some(b) = self.one(depth) {
                        out.push(b);
                    }
                }
                Event::Rule => {
                    let r = self.ev[self.i].1.clone();
                    self.i += 1;
                    out.push(self.block(Kind::Rule, &r));
                }
                _ => self.i += 1,
            }
        }
        out
    }

    fn one(&mut self, depth: usize) -> Option<Block> {
        let (e, r) = self.ev[self.i].clone();
        let Event::Start(tag) = e else { unreachable!() };
        match tag {
            Tag::Paragraph => Some(self.paragraph(&r)),
            Tag::Heading { level, .. } => {
                self.i += 1;
                let (runs, _) = self.inline();
                self.i += 1;
                let text = plain(&runs).trim().to_string();
                Some(self.block(Kind::Heading { level: level as usize, runs, text, slug: String::new() }, &r))
            }
            Tag::List(start) => Some(self.list(start, depth, &r)),
            Tag::BlockQuote(_) => {
                self.i += 1;
                let mut blocks = self.collect(0);
                Some(match alert_of(&mut blocks) {
                    Some(kind) => self.block(Kind::Alert { kind, blocks }, &r),
                    None => self.block(Kind::Quote { blocks }, &r),
                })
            }
            Tag::CodeBlock(k) => {
                self.i += 1;
                let text = self.text_until_end();
                let lang = match k {
                    CodeBlockKind::Fenced(info) => info.split_whitespace().next().unwrap_or("").to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                let text = text.strip_suffix('\n').unwrap_or(&text).to_string();
                Some(self.block(code(lang, text), &r))
            }
            Tag::HtmlBlock => {
                self.i += 1;
                let text = self.text_until_end();
                if let Some(details) = self.try_details(&text, &r) {
                    return Some(details);
                }
                html(text.trim_end()).map(|k| self.block(k, &r))
            }
            Tag::Table(aligns) => Some(self.table(aligns, &r)),
            Tag::FootnoteDefinition(label) => {
                self.i += 1;
                let lines = self.lines(&r);
                let blocks = self.collect(0);
                if !self.defs.iter().any(|d| d.0.to_lowercase() == label.to_lowercase()) {
                    self.defs.push((label.to_string(), blocks, lines));
                }
                None
            }
            _ => {
                // Anything else (definition lists, metadata) is skipped whole.
                self.skip();
                None
            }
        }
    }

    /// Skips from a start event through its matching end.
    fn skip(&mut self) {
        let mut d = 0;
        while self.i < self.ev.len() {
            match self.ev[self.i].0 {
                Event::Start(_) => d += 1,
                Event::End(_) => d -= 1,
                _ => {}
            }
            self.i += 1;
            if d == 0 {
                break;
            }
        }
    }

    /// The text of a code or HTML block, through its end event.
    fn text_until_end(&mut self) -> String {
        let mut s = String::new();
        while self.i < self.ev.len() {
            match &self.ev[self.i].0 {
                Event::Text(t) | Event::Html(t) | Event::InlineHtml(t) => s.push_str(t),
                Event::End(_) => {
                    self.i += 1;
                    break;
                }
                _ => {}
            }
            self.i += 1;
        }
        s
    }

    fn paragraph(&mut self, r: &Range<usize>) -> Block {
        self.i += 1;
        let images = self.only_images();
        let (runs, _) = self.inline();
        self.i += 1;
        match images {
            Some(mut imgs) if imgs.len() == 1 => {
                let (img, title) = imgs.remove(0);
                self.block(Kind::Image { img, title }, r)
            }
            Some(imgs) => self.block(Kind::Gallery { items: imgs.into_iter().map(|(img, title)| GalleryItem { img, title, w: 0.0, h: 0.0 }).collect() }, r),
            None => self.block(Kind::Paragraph { runs }, r),
        }
    }

    /// The images of a paragraph that holds only images, soft breaks and spaces (BLK-05, BLK-101).
    fn only_images(&self) -> Option<Vec<(Img, String)>> {
        let mut out = Vec::new();
        let mut j = self.i;
        while j < self.ev.len() {
            match &self.ev[j].0 {
                Event::End(TagEnd::Paragraph) => break,
                Event::SoftBreak => {}
                Event::Text(t) if t.trim().is_empty() => {}
                Event::Start(Tag::Image { link_type, dest_url, title, .. }) => {
                    let img = image(*link_type, dest_url, &self.alt_at(j + 1))?;
                    out.push((img, title.to_string()));
                    while !matches!(self.ev[j].0, Event::End(TagEnd::Image)) {
                        j += 1;
                    }
                }
                _ => return None,
            }
            j += 1;
        }
        (!out.is_empty()).then_some(out)
    }

    /// The alt text of an image whose content starts at event `j`.
    fn alt_at(&self, mut j: usize) -> String {
        let mut s = String::new();
        while j < self.ev.len() && !matches!(self.ev[j].0, Event::End(TagEnd::Image)) {
            if let Event::Text(t) | Event::Code(t) = &self.ev[j].0 {
                s.push_str(t);
            }
            j += 1;
        }
        s
    }

    /// Inline events from here to the first block event, as runs, and the byte range they span.
    fn inline(&mut self) -> (Vec<Run>, Range<usize>) {
        let mut out: Vec<(Run, bool)> = Vec::new();
        let (mut b, mut it, mut s, mut sub, mut sup) = (0, 0, 0, 0, 0);
        let mut links: Vec<Link> = Vec::new();
        let start = self.ev.get(self.i).map_or(0, |e| e.1.start);
        let mut end = start;
        let push = |out: &mut Vec<(Run, bool)>, mut r: Run, escaped_eq: bool, b: i32, it: i32, s: i32, sub: i32, sup: i32, links: &[Link]| {
            r.b = b > 0;
            r.i = it > 0;
            r.s = s > 0;
            r.sub = sub > 0;
            r.sup = sup > 0;
            if r.link.is_none() {
                r.link = links.last().cloned();
            }
            out.push((r, escaped_eq));
        };
        while self.i < self.ev.len() && is_inline(&self.ev[self.i].0) {
            let (e, r) = self.ev[self.i].clone();
            end = end.max(r.end);
            self.i += 1;
            match e {
                Event::Text(t) => {
                    let mut bs = 0;
                    let mut k = r.start;
                    while k > 0 && self.src.as_bytes()[k - 1] == b'\\' {
                        bs += 1;
                        k -= 1;
                    }
                    let leading_esc = self.src.as_bytes().get(r.start) == Some(&b'\\') || bs % 2 == 1;
                    if leading_esc && let Some(ch) = t.chars().next().filter(|c| matches!(c, '=' | '~' | '^')) {
                        push(&mut out, Run::text(ch.to_string()), true, b, it, s, sub, sup, &links);
                        if t.len() > 1 {
                            push(&mut out, Run::text(t[1..].to_string()), false, b, it, s, sub, sup, &links);
                        }
                    } else {
                        push(&mut out, Run::text(t.to_string()), false, b, it, s, sub, sup, &links);
                    }
                }
                Event::Code(t) => push(&mut out, Run { t: t.to_string(), code: true, ..Run::default() }, false, b, it, s, sub, sup, &links),
                Event::SoftBreak => push(&mut out, Run { t: " ".into(), soft: true, ..Run::default() }, false, b, it, s, sub, sup, &links),
                Event::HardBreak => push(&mut out, Run { t: "\n".into(), br: true, ..Run::default() }, false, b, it, s, sub, sup, &links),
                Event::InlineHtml(h) => {
                    let h = h.trim();
                    if h.starts_with("<!--") {
                    } else if is_br(h) {
                        push(&mut out, Run { t: "\n".into(), br: true, ..Run::default() }, false, b, it, s, sub, sup, &links);
                    } else {
                        push(&mut out, Run { t: h.to_string(), raw: true, ..Run::default() }, false, b, it, s, sub, sup, &links);
                    }
                }
                Event::FootnoteReference(label) => {
                    let key = label.to_lowercase();
                    let n = match self.cites.iter().position(|c| c.0 == key) {
                        Some(k) => k,
                        None => {
                            self.cites.push((key, 0));
                            self.cites.len() - 1
                        }
                    };
                    self.cites[n].1 += 1;
                    let (num, sub_n) = (n + 1, self.cites[n].1);
                    let r = Run { t: num.to_string(), note: true, anchor: Some(format!("fnref-{num}-{sub_n}")), link: Some(Link::Anchor(format!("fn-{num}"))), ..Run::default() };
                    push(&mut out, r, false, b, it, s, sub, sup, &links);
                }
                Event::Start(Tag::Strong) => b += 1,
                Event::End(TagEnd::Strong) => b = (b - 1).max(0),
                Event::Start(Tag::Emphasis) => it += 1,
                Event::End(TagEnd::Emphasis) => it = (it - 1).max(0),
                Event::Start(Tag::Strikethrough) => s += 1,
                Event::End(TagEnd::Strikethrough) => s = (s - 1).max(0),
                Event::Start(Tag::Subscript) => sub += 1,
                Event::End(TagEnd::Subscript) => sub = (sub - 1).max(0),
                Event::Start(Tag::Superscript) => sup += 1,
                Event::End(TagEnd::Superscript) => sup = (sup - 1).max(0),
                Event::Start(Tag::Link { link_type, dest_url, .. }) => links.push(match link_type {
                    LinkType::WikiLink { .. } => Link::Wiki(dest_url.to_string()),
                    LinkType::Email => Link::Url(format!("mailto:{dest_url}")),
                    _ => Link::Url(dest_url.to_string()),
                }),
                Event::End(TagEnd::Link) => {
                    links.pop();
                }
                Event::Start(Tag::Image { link_type, dest_url, .. }) => {
                    let alt = self.alt_at(self.i);
                    while self.i < self.ev.len() && !matches!(self.ev[self.i].0, Event::End(TagEnd::Image)) {
                        self.i += 1;
                    }
                    self.i += 1;
                    match image(link_type, &dest_url, &alt) {
                        Some(img) => {
                            let link = links.last().cloned().or_else(|| Some(Link::Url(img.src.clone())));
                            let t = if alt.is_empty() { "image".to_string() } else { alt };
                            push(&mut out, Run { t, img: Some(img), link, ..Run::default() }, false, b, it, s, sub, sup, &links);
                        }
                        // `![[Note]]`, an embed of a note: its link.
                        None => push(&mut out, Run { t: dest_url.to_string(), link: Some(Link::Wiki(dest_url.to_string())), ..Run::default() }, false, b, it, s, sub, sup, &links),
                    }
                }
                _ => {}
            }
        }
        (finish(apply_scripts(apply_highlights(apply_inline_html(out)))), start..end)
    }

    fn list(&mut self, start: Option<u64>, depth: usize, r: &Range<usize>) -> Block {
        self.i += 1;
        let ordered = start.is_some();
        let first = start.unwrap_or(1);
        let mut tight = true;
        let mut items = Vec::new();
        while self.i < self.ev.len() {
            let (e, ir) = self.ev[self.i].clone();
            match e {
                Event::End(TagEnd::List(_)) => {
                    self.i += 1;
                    break;
                }
                Event::Start(Tag::Item) => {
                    if self.has_paragraph() {
                        tight = false;
                    }
                    self.i += 1;
                    let number = if ordered { own_number(&self.src[ir.start..]).unwrap_or(first + items.len() as u64) } else { 0 };
                    let mut blocks = self.collect(depth + 1);
                    let task = task_of(&mut blocks);
                    items.push(Item { number, task, line: self.line(ir.start), blocks });
                }
                _ => self.i += 1,
            }
        }
        let tasks = items.iter().any(|it| it.task != Task::None);
        self.block(Kind::List(List { ordered, start: first, tight, depth, tasks, items }), r)
    }

    /// Whether the item starting here has a paragraph of its own, which pulldown-cmark leaves
    /// out in tight lists.
    fn has_paragraph(&self) -> bool {
        let mut d = 0;
        for (e, _) in &self.ev[self.i + 1..] {
            match e {
                Event::Start(Tag::Paragraph) if d == 0 => return true,
                Event::Start(_) => d += 1,
                Event::End(_) if d == 0 => return false,
                Event::End(_) => d -= 1,
                _ => {}
            }
        }
        false
    }

    fn table(&mut self, aligns: Vec<Alignment>, r: &Range<usize>) -> Block {
        self.i += 1;
        let mut header = Vec::new();
        let mut rows: Vec<Vec<Vec<Run>>> = Vec::new();
        let mut in_head = false;
        while self.i < self.ev.len() {
            match &self.ev[self.i].0 {
                Event::End(TagEnd::Table) => {
                    self.i += 1;
                    break;
                }
                Event::Start(Tag::TableHead) => in_head = true,
                Event::End(TagEnd::TableHead) => in_head = false,
                Event::Start(Tag::TableRow) => rows.push(Vec::new()),
                Event::Start(Tag::TableCell) => {
                    self.i += 1;
                    let (runs, _) = self.inline();
                    if in_head {
                        header.push(runs);
                    } else if let Some(row) = rows.last_mut() {
                        row.push(runs);
                    }
                }
                _ => {}
            }
            self.i += 1;
        }
        let cols = header.len();
        for row in &mut rows {
            row.resize(cols, Vec::new());
        }
        let numeric = (0..cols)
            .map(|c| {
                let cells: Vec<String> = rows.iter().map(|row| plain(&row[c]).trim().to_string()).filter(|t| !t.is_empty()).collect();
                !cells.is_empty() && cells.iter().all(|t| is_numeric(t))
            })
            .collect();
        let aligns = aligns
            .into_iter()
            .map(|a| match a {
                Alignment::None => Align::None,
                Alignment::Left => Align::Left,
                Alignment::Center => Align::Center,
                Alignment::Right => Align::Right,
            })
            .collect();
        self.block(Kind::Table(Table { aligns, header, rows, numeric, header_pids: Vec::new(), row_pids: Vec::new() }), r)
    }

    /// Parses a safe `<details><summary>...</summary>...</details>` disclosure block (`P-MD-06`),
    /// handling both self-contained single `HtmlBlock`s and multi-block sections across blank lines
    /// (including `</details>` tucked onto the end of a paragraph without a blank line before it).
    /// Unclosed `<details>` or tags carrying unsafe attributes fall back to `None` (literal HTML).
    fn try_details(&mut self, open_text: &str, open_range: &Range<usize>) -> Option<Block> {
        let trimmed_lead = open_text.len() - open_text.trim_start().len();
        let after_lead = &open_text[trimmed_lead..];
        let tag_end_rel = find_tag_end(after_lead)?;
        let open_tag = &after_lead[..tag_end_rel];
        let open = parse_details_open_tag(open_tag)?;
        let open_end = trimmed_lead + tag_end_rel;
        let base_line = self.line(open_range.start);

        // Case 1: matching `</details>` sits inside the same HTML block.
        if let Some((close_start, _close_end)) = find_matching_details_close(open_text, open_end) {
            let inner = &open_text[open_end..close_start];
            let (summary, body, body_rel) = self.split_details_summary(inner);
            let body_line = base_line + count_newlines(&open_text[..open_end + body_rel]);
            let blocks = self.parse_fragment(body, body_line);
            return Some(self.block(Kind::Details { summary, open, blocks, summary_pid: None }, open_range));
        }

        // Case 2: multi-block `<details>` separated by blank lines. Look ahead at container depth 0
        // for the matching closing `</details>` (either its own `HtmlBlock` or a paragraph ending in
        // `</details>`), so an unclosed `<details>` never swallows the rest of the note.
        let close_target = self.find_details_close_event()?;
        let (summary, lead_body, lead_rel) = self.split_details_summary(&open_text[open_end..]);
        let lead_line = base_line + count_newlines(&open_text[..open_end + lead_rel]);
        let mut blocks = self.parse_fragment(lead_body, lead_line);

        let end_byte = match close_target {
            DetailsClose::HtmlBlock(close_idx) => {
                while self.i < close_idx {
                    let e = &self.ev[self.i].0;
                    if is_inline(e) {
                        let r0 = self.ev[self.i].1.clone();
                        let (runs, r1) = self.inline();
                        blocks.push(self.block(Kind::Paragraph { runs }, &(r0.start..r1.end)));
                    } else if matches!(e, Event::Start(_)) {
                        if let Some(b) = self.one(0) {
                            blocks.push(b);
                        }
                    } else if matches!(e, Event::Rule) {
                        let r = self.ev[self.i].1.clone();
                        self.i += 1;
                        blocks.push(self.block(Kind::Rule, &r));
                    } else {
                        self.i += 1;
                    }
                }
                let close_range = self.ev[self.i].1.clone();
                self.i += 1;
                let close_text = self.text_until_end();
                if let Some((close_at, _)) = find_matching_details_close(&close_text, 0) {
                    let before_close = &close_text[..close_at];
                    if !before_close.trim().is_empty() {
                        let before_line = self.line(close_range.start);
                        blocks.extend(self.parse_fragment(before_close, before_line));
                    }
                }
                close_range.end
            }
            DetailsClose::ParagraphEnd(para_idx) => {
                while self.i < para_idx {
                    let e = &self.ev[self.i].0;
                    if is_inline(e) {
                        let r0 = self.ev[self.i].1.clone();
                        let (runs, r1) = self.inline();
                        blocks.push(self.block(Kind::Paragraph { runs }, &(r0.start..r1.end)));
                    } else if matches!(e, Event::Start(_)) {
                        if let Some(b) = self.one(0) {
                            blocks.push(b);
                        }
                    } else if matches!(e, Event::Rule) {
                        let r = self.ev[self.i].1.clone();
                        self.i += 1;
                        blocks.push(self.block(Kind::Rule, &r));
                    } else {
                        self.i += 1;
                    }
                }
                let para_range = self.ev[self.i].1.clone();
                if let Some(mut b) = self.one(0) {
                    if let Kind::Paragraph { runs } = &mut b.kind {
                        if runs.last().is_some_and(|r| r.raw && is_details_close_tag(&r.t)) {
                            runs.pop();
                            if runs.last().is_some_and(|r| r.soft || r.br) {
                                runs.pop();
                            }
                        }
                        if !runs.is_empty() {
                            blocks.push(b);
                        }
                    } else {
                        blocks.push(b);
                    }
                }
                para_range.end
            }
        };

        Some(self.block(Kind::Details { summary, open, blocks, summary_pid: None }, &(open_range.start..end_byte)))
    }

    fn find_details_close_event(&self) -> Option<DetailsClose> {
        let mut j = self.i;
        let mut container_depth = 0usize;
        let mut details_depth = 1usize;
        while j < self.ev.len() {
            match &self.ev[j].0 {
                Event::Start(Tag::HtmlBlock) if container_depth == 0 => {
                    let start_j = j;
                    j += 1;
                    let mut raw = String::new();
                    while j < self.ev.len() {
                        match &self.ev[j].0 {
                            Event::Html(t) | Event::Text(t) | Event::InlineHtml(t) => raw.push_str(t),
                            Event::End(TagEnd::HtmlBlock) => {
                                j += 1;
                                break;
                            }
                            _ => {}
                        }
                        j += 1;
                    }
                    let (opens, closes) = count_details_tags(&raw);
                    details_depth += opens;
                    if closes >= details_depth {
                        return Some(DetailsClose::HtmlBlock(start_j));
                    }
                    details_depth -= closes;
                    continue;
                }
                Event::Start(Tag::Paragraph) if container_depth == 0 => {
                    let start_j = j;
                    j += 1;
                    let mut last_non_ws_close = false;
                    while j < self.ev.len() && !matches!(self.ev[j].0, Event::End(TagEnd::Paragraph)) {
                        match &self.ev[j].0 {
                            Event::InlineHtml(h) => {
                                let t = h.trim();
                                if is_any_details_open_tag(t) {
                                    details_depth += 1;
                                    last_non_ws_close = false;
                                } else {
                                    last_non_ws_close = is_details_close_tag(t);
                                }
                            }
                            Event::Text(t) if t.trim().is_empty() => {}
                            Event::SoftBreak | Event::HardBreak => {}
                            _ => last_non_ws_close = false,
                        }
                        j += 1;
                    }
                    if j < self.ev.len() {
                        j += 1;
                    }
                    if last_non_ws_close {
                        details_depth -= 1;
                        if details_depth == 0 {
                            return Some(DetailsClose::ParagraphEnd(start_j));
                        }
                    }
                    continue;
                }
                Event::Start(_) => container_depth += 1,
                Event::End(_) => {
                    if container_depth == 0 {
                        return None;
                    }
                    container_depth -= 1;
                }
                _ => {}
            }
            j += 1;
        }
        None
    }

    fn split_details_summary<'b>(&mut self, s: &'b str) -> (Vec<Run>, &'b str, usize) {
        let lead = s.len() - s.trim_start().len();
        let after = &s[lead..];
        if let Some(tag_end) = find_tag_end(after)
            && is_summary_open_tag(&after[..tag_end])
            && let Some((close_start, close_end)) = find_summary_close(after, tag_end)
        {
            let summary_src = after[tag_end..close_start].trim();
            let runs = if summary_src.is_empty() {
                vec![Run::text("Details")]
            } else {
                let parsed = self.parse_inline_fragment(summary_src);
                if parsed.is_empty() { vec![Run::text("Details")] } else { parsed }
            };
            let rest_offset = lead + close_end;
            return (runs, &s[rest_offset..], rest_offset);
        }
        (vec![Run::text("Details")], s, 0)
    }

    fn parse_inline_fragment(&mut self, md_slice: &str) -> Vec<Run> {
        let ev: Vec<(Event, Range<usize>)> = Parser::new_ext(md_slice, parser_options()).into_offset_iter().collect();
        let cites = std::mem::take(&mut self.cites);
        let defs = std::mem::take(&mut self.defs);
        let mut sub = Walker { src: md_slice, ev, i: 0, starts: line_starts(md_slice), cites, defs };
        let blocks = sub.collect(0);
        self.cites = sub.cites;
        self.defs = sub.defs;
        match blocks.into_iter().next().map(|b| b.kind) {
            Some(Kind::Paragraph { runs } | Kind::Heading { runs, .. }) => runs,
            _ => vec![Run::text(md_slice)],
        }
    }

    fn parse_fragment(&mut self, md_slice: &str, base_line: usize) -> Vec<Block> {
        let mut lead_nl = 0usize;
        let mut start = 0usize;
        for (idx, ch) in md_slice.char_indices() {
            if ch == '\n' {
                lead_nl += 1;
                start = idx + 1;
            } else if ch == ' ' || ch == '\t' || ch == '\r' {
                continue;
            } else {
                break;
            }
        }
        let body = md_slice[start..].trim_end();
        if body.is_empty() {
            return Vec::new();
        }
        let ev: Vec<(Event, Range<usize>)> = Parser::new_ext(body, parser_options()).into_offset_iter().collect();
        let cites = std::mem::take(&mut self.cites);
        let defs = std::mem::take(&mut self.defs);
        let mut sub = Walker { src: body, ev, i: 0, starts: line_starts(body), cites, defs };
        let mut blocks = sub.collect(0);
        self.cites = sub.cites;
        self.defs = sub.defs;
        shift_lines(&mut blocks, base_line + lead_nl);
        blocks
    }

    /// The footnotes block: cited notes in order of first citation, then the rest as written.
    fn footnotes(&mut self) -> Option<Block> {
        if self.defs.is_empty() {
            return None;
        }
        let mut defs = std::mem::take(&mut self.defs);
        let mut picked: Vec<(String, usize, Vec<Block>, Range<usize>)> = Vec::new();
        for (label, n) in &self.cites {
            if let Some(k) = defs.iter().position(|d| d.0.to_lowercase() == *label) {
                let (l, b, line) = defs.remove(k);
                picked.push((l, *n, b, line));
            }
        }
        picked.extend(defs.into_iter().map(|(l, b, line)| (l, 0, b, line)));
        let start = picked.iter().map(|p| p.3.start).min().unwrap_or(0);
        let end = picked.iter().map(|p| p.3.start + 1).max().unwrap_or(0);
        let items = picked.into_iter().enumerate().map(|(k, (label, refs, blocks, lines))| Footnote { number: k + 1, label, anchor: format!("fn-{}", k + 1), refs, blocks, lines }).collect();
        Some(Block { kind: Kind::Footnotes { items }, lines: start..end, key: (0, 0), pid: None })
    }
}

enum DetailsClose {
    HtmlBlock(usize),
    ParagraphEnd(usize),
}

fn count_newlines(s: &str) -> usize {
    s.bytes().filter(|&b| b == b'\n').count()
}

fn shift_lines(blocks: &mut [Block], delta: usize) {
    if delta == 0 {
        return;
    }
    for b in blocks {
        b.lines.start += delta;
        b.lines.end += delta;
        match &mut b.kind {
            Kind::List(l) => {
                for it in &mut l.items {
                    it.line += delta;
                    shift_lines(&mut it.blocks, delta);
                }
            }
            Kind::Quote { blocks } | Kind::Alert { blocks, .. } | Kind::Details { blocks, .. } => shift_lines(blocks, delta),
            Kind::Footnotes { items } => {
                for it in items {
                    it.lines.start += delta;
                    it.lines.end += delta;
                    shift_lines(&mut it.blocks, delta);
                }
            }
            _ => {}
        }
    }
}

/// Byte offset immediately after the `>` closing the tag starting at byte 0 of `s`.
fn find_tag_end(s: &str) -> Option<usize> {
    if !s.starts_with('<') {
        return None;
    }
    let mut quote: Option<char> = None;
    for (k, ch) in s[1..].char_indices() {
        match (quote, ch) {
            (None, '"' | '\'') => quote = Some(ch),
            (Some(q), c) if c == q => quote = None,
            (None, '>') => return Some(k + 2),
            _ => {}
        }
    }
    None
}

/// Parses a safe `<details>` or `<details open>` opening tag, returning its initial open state.
/// Any unknown or event-handler attribute is rejected (`None`).
fn parse_details_open_tag(tag: &str) -> Option<bool> {
    let inner = tag.strip_prefix('<')?.strip_suffix('>')?.trim();
    if inner.starts_with('/') {
        return None;
    }
    let name_len = inner.bytes().take_while(|b| b.is_ascii_alphabetic()).count();
    if !inner[..name_len].eq_ignore_ascii_case("details") {
        return None;
    }
    let rest = inner[name_len..].trim();
    if rest.is_empty() {
        return Some(false);
    }
    if rest.eq_ignore_ascii_case("open") {
        return Some(true);
    }
    if let Some(eq) = rest.find('=') {
        let key = rest[..eq].trim();
        let val = rest[eq + 1..].trim();
        if key.eq_ignore_ascii_case("open") {
            let unquoted = val
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .or_else(|| val.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
                .unwrap_or(val);
            if unquoted.is_empty() || unquoted.eq_ignore_ascii_case("open") {
                return Some(true);
            }
        }
    }
    None
}

fn is_any_details_open_tag(tag: &str) -> bool {
    let Some(inner) = tag.strip_prefix('<').and_then(|s| s.strip_suffix('>')) else {
        return false;
    };
    let inner = inner.trim();
    if inner.starts_with('/') {
        return false;
    }
    let name_len = inner.bytes().take_while(|b| b.is_ascii_alphabetic()).count();
    inner[..name_len].eq_ignore_ascii_case("details")
        && inner[name_len..].bytes().next().is_none_or(|b| b.is_ascii_whitespace() || b == b'/')
}

fn is_details_close_tag(tag: &str) -> bool {
    let Some(inner) = tag.strip_prefix('<').and_then(|s| s.strip_suffix('>')) else {
        return false;
    };
    inner.trim().strip_prefix('/').is_some_and(|rest| rest.trim().eq_ignore_ascii_case("details"))
}

fn is_summary_open_tag(tag: &str) -> bool {
    let Some(inner) = tag.strip_prefix('<').and_then(|s| s.strip_suffix('>')) else {
        return false;
    };
    inner.trim().eq_ignore_ascii_case("summary")
}

fn is_summary_close_tag(tag: &str) -> bool {
    let Some(inner) = tag.strip_prefix('<').and_then(|s| s.strip_suffix('>')) else {
        return false;
    };
    inner.trim().strip_prefix('/').is_some_and(|rest| rest.trim().eq_ignore_ascii_case("summary"))
}

fn find_summary_close(s: &str, from: usize) -> Option<(usize, usize)> {
    let mut i = from;
    while let Some(rel) = s[i..].find('<') {
        let lt = i + rel;
        if let Some(end_rel) = find_tag_end(&s[lt..]) {
            let tag = &s[lt..lt + end_rel];
            if is_summary_close_tag(tag) {
                return Some((lt, lt + end_rel));
            }
            i = lt + end_rel;
        } else {
            break;
        }
    }
    None
}

/// Finds the matching `</details>` closing tag in `s[from..]`, tracking nested `<details>` depth.
fn find_matching_details_close(s: &str, from: usize) -> Option<(usize, usize)> {
    let mut depth = 1usize;
    let mut i = from;
    while let Some(rel) = s[i..].find('<') {
        let lt = i + rel;
        if let Some(end_rel) = find_tag_end(&s[lt..]) {
            let tag = &s[lt..lt + end_rel];
            if is_any_details_open_tag(tag) {
                depth += 1;
            } else if is_details_close_tag(tag) {
                depth -= 1;
                if depth == 0 {
                    return Some((lt, lt + end_rel));
                }
            }
            i = lt + end_rel;
        } else {
            break;
        }
    }
    None
}

fn count_details_tags(s: &str) -> (usize, usize) {
    let (mut opens, mut closes) = (0usize, 0usize);
    let mut i = 0;
    while let Some(rel) = s[i..].find('<') {
        let lt = i + rel;
        if let Some(end_rel) = find_tag_end(&s[lt..]) {
            let tag = &s[lt..lt + end_rel];
            if is_any_details_open_tag(tag) {
                opens += 1;
            } else if is_details_close_tag(tag) {
                closes += 1;
            }
            i = lt + end_rel;
        } else {
            break;
        }
    }
    (opens, closes)
}

fn is_br(h: &str) -> bool {
    let l = h.to_ascii_lowercase();
    let inner = l.strip_prefix("<br").and_then(|r| r.strip_suffix('>')).map(|r| r.trim_end().trim_end_matches('/').trim());
    inner == Some("")
}

/// An image from an image event: `![alt](src)`, or `![[file.png]]` (BLK-101). A `![[Note]]` is
/// not an image.
fn image(link_type: LinkType, dest: &str, alt: &str) -> Option<Img> {
    if let LinkType::WikiLink { .. } = link_type {
        let name = dest.trim();
        if !md::is_image(name) {
            return None;
        }
        let stem = name.rsplit('/').next().unwrap_or(name);
        let stem = stem.rsplit_once('.').map_or(stem, |(b, _)| b);
        return Some(Img { alt: stem.to_string(), src: name.to_string(), embed: true });
    }
    Some(Img { alt: alt.to_string(), src: md::image_src(dest), embed: false })
}

/// The number an ordered item's marker shows, from the source at the item's start.
fn own_number(s: &str) -> Option<u64> {
    let s = s.trim_start_matches([' ', '\t', '>']);
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

// ---------- Runs: inline HTML allowlist, highlights, merge, typographer, autolinks, tags ----------

#[derive(Clone, Copy, PartialEq, Eq)]
enum InlineTag {
    Mark,
    Kbd,
    Sub,
    Sup,
}

/// Matches a bare safe inline HTML allowlist tag (`<mark>`, `<kbd>`, `<sub>`, `<sup>` and their
/// closing counterparts). Tags with attributes or unknown names return `None` and stay literal raw HTML.
fn parse_inline_tag(h: &str) -> Option<(InlineTag, bool)> {
    let inner = h.strip_prefix('<')?.strip_suffix('>')?.trim();
    let (closing, name) = match inner.strip_prefix('/') {
        Some(rest) => (true, rest.trim()),
        None => (false, inner),
    };
    let tag = if name.eq_ignore_ascii_case("mark") {
        InlineTag::Mark
    } else if name.eq_ignore_ascii_case("kbd") {
        InlineTag::Kbd
    } else if name.eq_ignore_ascii_case("sub") {
        InlineTag::Sub
    } else if name.eq_ignore_ascii_case("sup") {
        InlineTag::Sup
    } else {
        return None;
    };
    Some((tag, closing))
}

/// Resolves paired allowlisted inline HTML tags (`<mark>`, `<kbd>`, `<sub>`, `<sup>`) into styled
/// runs. Unclosed tags, empty `<kbd></kbd>`, and non-allowlisted tags stay literal `raw` HTML.
fn apply_inline_html(items: Vec<(Run, bool)>) -> Vec<(Run, bool)> {
    let mut out = Vec::with_capacity(items.len());
    let mut i = 0;
    while i < items.len() {
        let (r, esc) = &items[i];
        if r.raw
            && let Some((tag, false)) = parse_inline_tag(&r.t)
        {
            let mut depth = 1usize;
            let mut close = None;
            for (j, (candidate, _)) in items.iter().enumerate().skip(i + 1) {
                if candidate.br && tag != InlineTag::Mark {
                    break;
                }
                if candidate.raw
                    && let Some((t2, is_close)) = parse_inline_tag(&candidate.t)
                    && t2 == tag
                {
                    if is_close {
                        depth -= 1;
                        if depth == 0 {
                            close = Some(j);
                            break;
                        }
                    } else {
                        depth += 1;
                    }
                }
            }
            if let Some(j) = close {
                let inner_slice = items[i + 1..j].to_vec();
                match tag {
                    InlineTag::Kbd => {
                        let text: String = inner_slice.iter().map(|(x, _)| x.t.as_str()).collect();
                        if !text.trim().is_empty() {
                            out.push((
                                Run {
                                    t: text,
                                    kbd: true,
                                    b: r.b,
                                    i: r.i,
                                    s: r.s,
                                    mark: r.mark,
                                    sub: r.sub,
                                    sup: r.sup,
                                    link: r.link.clone(),
                                    ..Run::default()
                                },
                                false,
                            ));
                            i = j + 1;
                            continue;
                        }
                    }
                    InlineTag::Mark | InlineTag::Sub | InlineTag::Sup => {
                        let resolved = apply_inline_html(inner_slice);
                        for (mut ir, iesc) in resolved {
                            match tag {
                                InlineTag::Mark => ir.mark = true,
                                InlineTag::Sub => ir.sub = true,
                                InlineTag::Sup => ir.sup = true,
                                InlineTag::Kbd => {}
                            }
                            out.push((ir, iesc));
                        }
                        i = j + 1;
                        continue;
                    }
                }
            }
        }
        out.push((r.clone(), *esc));
        i += 1;
    }
    out
}

/// Parses `==highlighted text==` spans across non-code, non-escaped runs (skipping inline code
/// and backslash-escaped `\==`, and requiring non-whitespace just inside both `==` marks).
/// Preserves the per-run escape flag so downstream `apply_scripts` still respects `\~` and `\^`.
fn apply_highlights(items: Vec<(Run, bool)>) -> Vec<(Run, bool)> {
    // Merge adjacent plain non-escaped runs of identical style first so pulldown-cmark splits on
    // unescaped `=` recombine, while escaped `\=` stays isolated and cannot form `==`.
    let mut coalesced: Vec<(Run, bool)> = Vec::with_capacity(items.len());
    for (r, esc) in items {
        if !esc
            && r.plain()
            && let Some((last, last_esc)) = coalesced.last_mut()
            && !*last_esc
            && last.plain()
            && last.same_style(&r)
        {
            last.t.push_str(&r.t);
            continue;
        }
        coalesced.push((r, esc));
    }

    enum Piece {
        Mark(Run),
        Run(Run, bool),
    }

    let mut pieces: Vec<Piece> = Vec::with_capacity(coalesced.len());
    for (r, esc) in coalesced {
        if esc || !r.plain() || !r.t.contains("==") {
            pieces.push(Piece::Run(r, esc));
            continue;
        }
        let s = r.t.as_str();
        let bytes = s.as_bytes();
        let mut at = 0;
        let mut k = 0;
        while k + 1 < bytes.len() {
            if bytes[k] == b'=' && bytes[k + 1] == b'=' {
                let mut end = k + 2;
                while end < bytes.len() && bytes[end] == b'=' {
                    end += 1;
                }
                // Only an exact `==` pair opens/closes a highlight (never `===` or longer).
                if end - k == 2 {
                    if k > at {
                        pieces.push(Piece::Run(Run { t: s[at..k].to_string(), ..r.clone() }, false));
                    }
                    pieces.push(Piece::Mark(Run { t: "==".to_string(), ..r.clone() }));
                    at = end;
                }
                k = end;
            } else {
                k += 1;
            }
        }
        if at < s.len() {
            pieces.push(Piece::Run(Run { t: s[at..].to_string(), ..r }, false));
        }
    }

    let mut out = Vec::with_capacity(pieces.len());
    let mut i = 0;
    while i < pieces.len() {
        match &pieces[i] {
            Piece::Run(r, esc) => {
                out.push((r.clone(), *esc));
                i += 1;
            }
            Piece::Mark(open) => {
                // Must have non-whitespace immediately inside the opening `==`.
                let open_ok = match pieces.get(i + 1) {
                    Some(Piece::Run(r, _)) => !r.br && !r.soft && r.t.chars().next().is_some_and(|c| !c.is_whitespace()),
                    _ => false,
                };
                let close = if open_ok {
                    let mut found = None;
                    for j in (i + 2)..pieces.len() {
                        match &pieces[j] {
                            Piece::Run(r, _) if r.br => break,
                            Piece::Mark(_) => {
                                let close_ok = match &pieces[j - 1] {
                                    Piece::Run(r, _) => !r.br && !r.soft && r.t.chars().next_back().is_some_and(|c| !c.is_whitespace()),
                                    _ => false,
                                };
                                if close_ok {
                                    found = Some(j);
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    found
                } else {
                    None
                };
                if let Some(j) = close {
                    for p in &pieces[i + 1..j] {
                        let (mut r, esc) = match p {
                            Piece::Run(r, esc) => (r.clone(), *esc),
                            Piece::Mark(r) => (r.clone(), false),
                        };
                        r.mark = true;
                        out.push((r, esc));
                    }
                    i = j + 1;
                } else {
                    out.push((open.clone(), false));
                    i += 1;
                }
            }
        }
    }
    out
}

/// Parses intraword `~sub~` and `^sup^` runs (e.g. `H~2~O`, `mc^2^`, `2^nd^`) that pulldown-cmark's
/// non-intraword delimiter rules leave literal, while keeping `~~strikethrough~~`, `[^1]` footnotes,
/// backslash-escaped `\~` / `\^`, inline code, and spaced `~` / `^` untouched.
fn apply_scripts(items: Vec<(Run, bool)>) -> Vec<Run> {
    let mut coalesced: Vec<(Run, bool)> = Vec::with_capacity(items.len());
    for (r, esc) in items {
        if !esc
            && r.plain()
            && let Some((last, last_esc)) = coalesced.last_mut()
            && !*last_esc
            && last.plain()
            && last.same_style(&r)
        {
            last.t.push_str(&r.t);
            continue;
        }
        coalesced.push((r, esc));
    }

    let mut out = Vec::with_capacity(coalesced.len());
    for (r, esc) in coalesced {
        if esc || !r.plain() || (!r.t.contains('~') && !r.t.contains('^')) {
            out.push(r);
            continue;
        }
        split_scripts_in_run(&r, &mut out);
    }
    out
}

fn split_scripts_in_run(r: &Run, out: &mut Vec<Run>) {
    let s = r.t.as_str();
    let b = s.as_bytes();
    let mut at = 0usize;
    let mut i = 0usize;
    while i < b.len() {
        let ch = b[i];
        if (ch == b'~' || ch == b'^')
            && (i == 0 || b[i - 1] != ch)
            && b.get(i + 1) != Some(&ch)
        {
            // Scan forward for a matching single `ch` with non-empty, non-whitespace content.
            let mut j = i + 1;
            let mut close = None;
            while j < b.len() {
                let c = s[j..].chars().next().unwrap();
                if c.is_whitespace() {
                    break;
                }
                if b[j] == ch {
                    if b.get(j + 1) != Some(&ch) && j > i + 1 {
                        close = Some(j);
                    }
                    break;
                }
                j += c.len_utf8();
            }
            if let Some(end) = close {
                if i > at {
                    out.push(Run { t: s[at..i].to_string(), ..r.clone() });
                }
                let mut inner = Run { t: s[i + 1..end].to_string(), ..r.clone() };
                if ch == b'~' {
                    inner.sub = true;
                } else {
                    inner.sup = true;
                }
                out.push(inner);
                at = end + 1;
                i = end + 1;
                continue;
            }
        }
        i += s[i..].chars().next().map_or(1, char::len_utf8);
    }
    if at < s.len() {
        out.push(Run { t: s[at..].to_string(), ..r.clone() });
    }
}

/// Joins neighbouring plain runs of one style, then applies the typographer's remaining
/// replacements (PAGE-81), autolinks (PAGE-82) and `#tags` (BLK-101).
fn finish(runs: Vec<Run>) -> Vec<Run> {
    let mut merged: Vec<Run> = Vec::new();
    for r in runs {
        if let Some(last) = merged.last_mut()
            && last.plain()
            && r.plain()
            && last.same_style(&r)
        {
            last.t.push_str(&r.t);
            continue;
        }
        merged.push(r);
    }
    let mut out = Vec::new();
    for mut r in merged {
        if !r.plain() || r.t.is_empty() {
            if !r.t.is_empty() {
                out.push(r);
            }
            continue;
        }
        r.t = typographer(&r.t);
        split_links(r, &mut out);
    }
    out
}

/// markdown-it's replacements that pulldown-cmark's smart punctuation leaves out.
fn typographer(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut at = 0;
    for (r, to) in typographer_marks(s) {
        out.push_str(&s[at..r.start]);
        out.push_str(to);
        at = r.end;
    }
    out.push_str(&s[at..]);
    out
}

/// Where [`typographer`] replaces bytes of `s`, in order, and with what.
fn typographer_marks(s: &str) -> Vec<(Range<usize>, &'static str)> {
    const SIGNS: [(&str, &str); 4] = [("(c)", "©"), ("(r)", "®"), ("(tm)", "™"), ("+-", "±")];
    let mut out = Vec::new();
    if !s.contains(['(', '+', '.', '?', '!', ',']) {
        return out;
    }
    let mut at = 0;
    let mut prev = ' ';
    while let Some(ch) = s[at..].chars().next() {
        let rest = &s[at..];
        let run = |of: &[char]| rest.len() - rest.trim_start_matches(of).len();
        let sign = SIGNS.iter().find(|(from, _)| rest.get(..from.len()).is_some_and(|t| t.eq_ignore_ascii_case(from)));
        let (len, to) = match ch {
            '(' | '+' if sign.is_some() => sign.map(|&(from, to)| (from.len(), to)).unwrap_or_default(),
            // Two or more dots, or pulldown-cmark's ellipsis and any dots after it: one
            // ellipsis, or two dots after `?` and `!`.
            '.' | '…' if run(&['.', '…']) > 1 => (run(&['.', '…']), if matches!(prev, '?' | '!') { ".." } else { "…" }),
            '?' if run(&['?']) >= 4 => (run(&['?']), "???"),
            '!' if run(&['!']) >= 4 => (run(&['!']), "!!!"),
            ',' if run(&[',']) >= 2 => (run(&[',']), ","),
            _ => (ch.len_utf8(), ""),
        };
        if !to.is_empty() && &rest[..len] != to {
            out.push((at..at + len, to));
        }
        prev = rest[..len].chars().next_back().unwrap_or(ch);
        at += len;
    }
    out
}

/// Where the page draws other characters than `src` holds (PAGE-81), in order: its curly quotes,
/// dashes, ellipses, signs and entities. A field with the source in it draws the same ones, so
/// its words stand where the page has them (WR-230).
pub fn drawn_marks(src: &str) -> Vec<(Range<usize>, String)> {
    let mut out = Vec::new();
    if !src.contains(['"', '\'', '-', '.', '&', '(', '+', '?', '!', ',']) {
        return out;
    }
    // A block's own indent is not code.
    let lead = src.len() - src.trim_start_matches([' ', '\t']).len();
    let src = &src[lead..];
    // The text since the last mark, and where each of its bytes is from.
    let mut text = String::new();
    let mut from: Vec<Range<usize>> = Vec::new();
    let mut flush = |text: &mut String, from: &mut Vec<Range<usize>>| {
        let mut marks = typographer_marks(text).into_iter().peekable();
        let mut at = 0;
        while at < text.len() {
            if let Some((r, to)) = marks.next_if(|(r, _)| r.start == at) {
                out.push((lead + from[r.start].start..lead + from[r.end - 1].end, to.to_string()));
                at = r.end;
                continue;
            }
            let r = from[at].clone();
            let n = from[at..].iter().take_while(|x| **x == r).count();
            if text[at..at + n] != src[r.clone()] {
                out.push((lead + r.start..lead + r.end, text[at..at + n].to_string()));
            }
            at += n;
        }
        text.clear();
        from.clear();
    };
    let mut skip = 0usize;
    for (e, r) in Parser::new_ext(src, parser_options()).into_offset_iter() {
        match e {
            Event::Start(Tag::CodeBlock(_) | Tag::Image { .. }) => skip += 1,
            Event::End(TagEnd::CodeBlock | TagEnd::Image) => skip = skip.saturating_sub(1),
            Event::Text(t) if skip == 0 => {
                if t[..] == src[r.clone()] {
                    for (i, ch) in t.char_indices() {
                        from.extend(std::iter::repeat_n(r.start + i..r.start + i + ch.len_utf8(), ch.len_utf8()));
                    }
                } else {
                    from.extend(std::iter::repeat_n(r, t.len()));
                }
                text.push_str(&t);
                continue;
            }
            _ => {}
        }
        flush(&mut text, &mut from);
    }
    flush(&mut text, &mut from);
    out
}

/// Splits a plain run at autolinks and tags.
fn split_links(r: Run, out: &mut Vec<Run>) {
    let mut marks: Vec<(Range<usize>, Link)> = autolinks(&r.t).into_iter().map(|(rg, url)| (rg, Link::Url(url))).collect();
    for (tok, rg) in md::inline_tokens(&r.t) {
        if tok == md::Tok::Tag && !marks.iter().any(|(m, _)| m.start < rg.end && rg.start < m.end) {
            let tag = r.t[rg.start + 1..rg.end].to_string();
            marks.push((rg, Link::Tag(tag)));
        }
    }
    if marks.is_empty() {
        out.push(r);
        return;
    }
    marks.sort_by_key(|m| m.0.start);
    let mut at = 0;
    for (rg, link) in marks {
        if rg.start > at {
            out.push(Run { t: r.t[at..rg.start].to_string(), ..r.clone() });
        }
        out.push(Run { t: r.t[rg.clone()].to_string(), link: Some(link), ..r.clone() });
        at = rg.end;
    }
    if at < r.t.len() {
        out.push(Run { t: r.t[at..].to_string(), ..r });
    }
}

/// omarky's linkify: http, https and ftp URLs, `www.` hosts and e-mail addresses, with their
/// trailing punctuation trimmed and only balanced closing parentheses kept (PAGE-82).
pub fn autolinks(s: &str) -> Vec<(Range<usize>, String)> {
    let mut out = Vec::new();
    if !(s.contains("://") || s.contains("www.") || s.contains('@')) {
        return out;
    }
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if !s.is_char_boundary(i) {
            i += 1;
            continue;
        }
        let rest = &s[i..];
        let url = ["https://", "http://", "ftp://", "www."].iter().any(|p| rest.starts_with(p));
        let m = if url { url_at(s, i) } else { email_at(s, i) };
        let Some(end) = m else {
            i += 1;
            continue;
        };
        let raw = &s[i..end];
        let glued = i > 0 && b[i - 1].is_ascii_alphanumeric() && !raw.contains('@');
        if !glued {
            let t = trim_parens(raw);
            let link = if t.starts_with("www.") {
                format!("http://{t}")
            } else if t.contains('@') && !t.contains("://") {
                format!("mailto:{t}")
            } else {
                t.to_string()
            };
            out.push((i..i + t.len(), link));
        }
        i = end;
    }
    out
}

/// `(scheme://|www.)[^\s<>]*[^\s<>.,:;"'!?*_~\]]`: the end of a URL starting at `i`.
fn url_at(s: &str, i: usize) -> Option<usize> {
    let run = s[i..].find(|c: char| c.is_whitespace() || c == '<' || c == '>').map_or(s.len(), |k| i + k);
    let t = s[i..run].trim_end_matches(['.', ',', ':', ';', '"', '\'', '!', '?', '*', '_', '~', ']']);
    let prefix = if s[i..].starts_with("www.") { 4 } else { s[i..].find("://").map_or(0, |k| k + 3) };
    // The pattern needs one character after the prefix.
    (t.len() > prefix).then_some(i + t.len())
}

/// `[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}` starting at `i`.
fn email_at(s: &str, i: usize) -> Option<usize> {
    let b = s.as_bytes();
    let local = |c: u8| c.is_ascii_alphanumeric() || b"._%+-".contains(&c);
    let mut j = i;
    while j < b.len() && local(b[j]) {
        j += 1;
    }
    if j == i || b.get(j) != Some(&b'@') {
        return None;
    }
    let d0 = j + 1;
    let mut k = d0;
    while k < b.len() && (b[k].is_ascii_alphanumeric() || b[k] == b'-' || b[k] == b'.') {
        k += 1;
    }
    // The longest prefix of the domain that ends in `.` and two or more letters.
    (d0..=k).rev().find(|&e| {
        let d = &s[d0..e];
        let labels: Vec<&str> = d.split('.').collect();
        labels.len() >= 2
            && labels.iter().all(|l| !l.is_empty() && l.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'))
            && labels.last().is_some_and(|l| l.len() >= 2 && l.bytes().all(|c| c.is_ascii_alphabetic()))
    })
}

fn trim_parens(u: &str) -> &str {
    let open = u.matches('(').count();
    let mut close = u.matches(')').count();
    let mut t = u;
    while close > open && t.ends_with(')') {
        t = &t[..t.len() - 1];
        close -= 1;
    }
    t
}

// ---------- Block rules ----------

/// `[ ]`, `[x]` or `[X]` and a space at the start of an item makes it a task (BLK-28).
fn task_of(blocks: &mut [Block]) -> Task {
    let Some(Block { kind: Kind::Paragraph { runs }, .. }) = blocks.first_mut() else { return Task::None };
    let Some(r) = runs.first_mut() else { return Task::None };
    if r.code || r.raw || r.link.is_some() {
        return Task::None;
    }
    let t = r.t.as_bytes();
    if t.len() < 3 || t[0] != b'[' || t[2] != b']' || !matches!(t[1], b' ' | b'x' | b'X') {
        return Task::None;
    }
    let rest = &r.t[3..];
    if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        return Task::None;
    }
    let done = t[1] != b' ';
    r.t = rest.trim_start().to_string();
    if r.t.is_empty() {
        runs.remove(0);
    }
    if done { Task::Done } else { Task::Todo }
}

/// `> [!NOTE]` alone on a quote's first line makes it an alert (BLK-101 section 7).
fn alert_of(blocks: &mut Vec<Block>) -> Option<Alert> {
    let Some(Block { kind: Kind::Paragraph { runs }, .. }) = blocks.first_mut() else { return None };
    let mut line = String::new();
    let mut n = 0;
    while n < runs.len() {
        let r = &runs[n];
        if r.soft || r.br {
            break;
        }
        if r.code || r.raw || (r.link.is_some() && !matches!(r.link, Some(Link::Tag(_)))) {
            return None;
        }
        line.push_str(&r.t);
        n += 1;
    }
    let inner = line.trim().strip_prefix("[!")?.strip_suffix(']')?;
    if inner.is_empty() || !inner.bytes().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let kind = Alert::parse(inner)?;
    runs.drain(..(n + 1).min(runs.len()));
    if runs.is_empty() {
        blocks.remove(0);
    }
    Some(kind)
}

fn code(lang: String, text: String) -> Kind {
    if matches!(lang.to_lowercase().as_str(), "diff" | "patch" | "udiff") {
        let (mut added, mut removed) = (0, 0);
        let lines = text
            .split('\n')
            .map(|l| {
                let meta = ["diff ", "index ", "--- ", "+++ ", "new file", "deleted file", "similarity", "rename ", "old mode", "new mode", "Binary files"];
                let (kind, sign, body) = if meta.iter().any(|m| l.starts_with(m)) {
                    (DiffKind::Meta, "", l)
                } else if l.starts_with("@@") {
                    (DiffKind::Hunk, "", l)
                } else if let Some(r) = l.strip_prefix('+') {
                    added += 1;
                    (DiffKind::Add, "+", r)
                } else if let Some(r) = l.strip_prefix('-') {
                    removed += 1;
                    (DiffKind::Del, "−", r)
                } else if let Some(r) = l.strip_prefix(' ') {
                    (DiffKind::Ctx, " ", r)
                } else if l.starts_with('\\') {
                    (DiffKind::Meta, "", l)
                } else {
                    (DiffKind::Ctx, " ", l)
                };
                DiffLine { kind, sign, text: body.to_string() }
            })
            .collect();
        return Kind::Diff { lang, text, lines, added, removed };
    }
    Kind::Code { lang, text }
}

/// `^[-+−]?[$€£¥]?\d[\d,]*(\.\d+)?(%|:\d+(\.\d+)?|[kKmMbBx]|ms|s|h)?$`
fn is_numeric(s: &str) -> bool {
    let mut c: &str = s;
    c = c.strip_prefix(['-', '+', '−']).unwrap_or(c);
    c = c.strip_prefix(['$', '€', '£', '¥']).unwrap_or(c);
    let digits = |t: &str| t.len() - t.trim_start_matches(|ch: char| ch.is_ascii_digit()).len();
    if !c.starts_with(|ch: char| ch.is_ascii_digit()) {
        return false;
    }
    c = c.trim_start_matches(|ch: char| ch.is_ascii_digit() || ch == ',');
    if let Some(r) = c.strip_prefix('.') {
        if digits(r) == 0 {
            return false;
        }
        c = &r[digits(r)..];
    }
    if c.is_empty() || matches!(c, "%" | "k" | "K" | "m" | "M" | "b" | "B" | "x" | "ms" | "s" | "h") {
        return true;
    }
    let Some(r) = c.strip_prefix(':') else { return false };
    let n = digits(r);
    if n == 0 {
        return false;
    }
    let r = &r[n..];
    r.is_empty() || r.strip_prefix('.').is_some_and(|f| !f.is_empty() && digits(f) == f.len())
}

/// An HTML block: dropped when it is only comments, a gallery when it is only images.
fn html(text: &str) -> Option<Kind> {
    if only_comments(text) {
        return None;
    }
    if let Some(items) = html_images(text) {
        return Some(Kind::Gallery { items });
    }
    Some(Kind::Html { text: text.to_string() })
}

fn only_comments(t: &str) -> bool {
    let mut rest = t.trim();
    if rest.is_empty() {
        return false;
    }
    while !rest.is_empty() {
        let Some(r) = rest.strip_prefix("<!--") else { return false };
        let Some(end) = r.find("-->") else { return false };
        rest = r[end + 3..].trim_start();
    }
    true
}

fn unescape_html(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'").replace("&nbsp;", " ").replace("&amp;", "&")
}

fn css_px(v: &str) -> f32 {
    let v = v.trim();
    let v = v.strip_suffix("px").or_else(|| v.strip_suffix("PX")).unwrap_or(v);
    if v.is_empty() || !v.bytes().all(|c| c.is_ascii_digit() || c == b'.') {
        return 0.0;
    }
    v.parse().unwrap_or(0.0)
}

/// HTML that is nothing but `<img>` tags, optionally wrapped in `<p>`, `<div>`, `<center>` or
/// `<a>` and spaced with `<br>` or `&nbsp;`.
fn html_images(text: &str) -> Option<Vec<GalleryItem>> {
    let mut items = Vec::new();
    let mut rest = text;
    loop {
        let Some(lt) = rest.find('<') else {
            if !rest.replace("&nbsp;", "").trim().is_empty() {
                return None;
            }
            break;
        };
        if !rest[..lt].replace("&nbsp;", "").trim().is_empty() {
            return None;
        }
        let tag = &rest[lt + 1..];
        // The tag's end, skipping `>` inside quotes.
        let mut q = None;
        let mut end = None;
        for (k, ch) in tag.char_indices() {
            match (q, ch) {
                (None, '"' | '\'') => q = Some(ch),
                (Some(o), c) if c == o => q = None,
                (None, '>') => {
                    end = Some(k);
                    break;
                }
                _ => {}
            }
        }
        let end = end?;
        let body = &tag[..end];
        rest = &tag[end + 1..];
        let closing = body.starts_with('/');
        let body = body.trim_start_matches('/');
        let name: String = body.chars().take_while(|c| c.is_ascii_alphabetic()).collect::<String>().to_ascii_lowercase();
        if name.is_empty() {
            return None;
        }
        if name == "img" && !closing {
            let attrs = attributes(body[3..].trim_end().trim_end_matches('/'));
            let get = |k: &str| attrs.iter().find(|a| a.0 == k).map(|a| a.1.clone());
            let src = get("src")?;
            let style: Vec<(String, String)> = get("style")
                .unwrap_or_default()
                .split(';')
                .filter_map(|d| {
                    let kv: Vec<&str> = d.split(':').collect();
                    (kv.len() == 2).then(|| (kv[0].trim().to_ascii_lowercase(), kv[1].trim().to_string()))
                })
                .collect();
            let sty = |k: &str| style.iter().find(|s| s.0 == k).map_or(0.0, |s| css_px(&s.1));
            let w = Some(sty("width")).filter(|&x| x > 0.0).unwrap_or_else(|| css_px(&get("width").unwrap_or_default()));
            let h = Some(sty("height")).filter(|&x| x > 0.0).unwrap_or_else(|| css_px(&get("height").unwrap_or_default()));
            let img = Img { alt: unescape_html(&get("alt").unwrap_or_default()), src: unescape_html(&src), embed: false };
            items.push(GalleryItem { img, title: unescape_html(&get("title").unwrap_or_default()), w, h });
        } else if !matches!(name.as_str(), "p" | "div" | "center" | "a" | "br") {
            return None;
        }
    }
    (!items.is_empty()).then_some(items)
}

/// `name=value` pairs of a tag, names lowercased; values quoted with either quote or bare.
fn attributes(s: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let c: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < c.len() {
        if !(c[i].is_ascii_alphabetic() || c[i] == '-') {
            i += 1;
            continue;
        }
        let n0 = i;
        while i < c.len() && (c[i].is_ascii_alphabetic() || c[i] == '-') {
            i += 1;
        }
        let name: String = c[n0..i].iter().collect::<String>().to_ascii_lowercase();
        let mut j = i;
        while j < c.len() && c[j].is_whitespace() {
            j += 1;
        }
        if j >= c.len() || c[j] != '=' {
            continue;
        }
        j += 1;
        while j < c.len() && c[j].is_whitespace() {
            j += 1;
        }
        let value: String;
        if j < c.len() && (c[j] == '"' || c[j] == '\'') {
            let q = c[j];
            let v0 = j + 1;
            let mut k = v0;
            while k < c.len() && c[k] != q {
                k += 1;
            }
            value = c[v0..k.min(c.len())].iter().collect();
            i = k + 1;
        } else {
            let v0 = j;
            let mut k = v0;
            while k < c.len() && !c[k].is_whitespace() && !matches!(c[k], '"' | '\'' | '>') {
                k += 1;
            }
            value = c[v0..k].iter().collect();
            i = k;
        }
        out.push((name, value));
    }
    out
}

// ---------- Keys and index ----------

/// Hashes a source line for `Block::key`, normalizing Markdown task checkboxes (`[x]` / `[X]`
/// -> `[ ]`) so toggling a task in preview keeps the list block's identity and avoids unmount
/// / growth-animation reflow of the blocks below it.
fn hash_block_line<H: Hasher>(line: &str, h: &mut H) {
    let bytes = line.as_bytes();
    let mut i = 0;
    loop {
        while i < bytes.len() && bytes[i] == b' ' {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'>' {
            i += 1;
            continue;
        }
        break;
    }
    let after_marker = if i + 1 < bytes.len() && matches!(bytes[i], b'-' | b'*' | b'+') && matches!(bytes[i + 1], b' ' | b'\t') {
        Some(i + 1)
    } else {
        let mut d = i;
        while d < bytes.len() && bytes[d].is_ascii_digit() {
            d += 1;
        }
        if d > i && d + 1 < bytes.len() && matches!(bytes[d], b'.' | b')') && matches!(bytes[d + 1], b' ' | b'\t') {
            Some(d + 1)
        } else {
            None
        }
    };
    if let Some(mut j) = after_marker {
        while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
            j += 1;
        }
        if j + 3 <= bytes.len()
            && bytes[j] == b'['
            && matches!(bytes[j + 1], b' ' | b'x' | b'X')
            && bytes[j + 2] == b']'
            && (j + 3 == bytes.len() || matches!(bytes[j + 3], b' ' | b'\t'))
        {
            line[..j].hash(h);
            "[ ]".hash(h);
            line[j + 3..].hash(h);
            return;
        }
    }
    line.hash(h);
}

/// Each top-level block's key: its source text's hash and how many blocks before it had the same.
fn stamp_keys(src: &str, blocks: &mut [Block]) {
    let lines: Vec<&str> = src.split('\n').collect();
    let mut seen: HashMap<u64, u32> = HashMap::new();
    for b in blocks {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let (a, z) = (b.lines.start.min(lines.len()), b.lines.end.min(lines.len()));
        (z - a).hash(&mut h);
        for &ln in &lines[a..z] {
            hash_block_line(ln, &mut h);
        }
        std::mem::discriminant(&b.kind).hash(&mut h);
        let hash = h.finish();
        let n = seen.entry(hash).or_insert(0);
        b.key = (hash, *n);
        *n += 1;
    }
}

/// GitHub's heading anchors: lower case, punctuation and symbols dropped, each space a hyphen.
pub fn slugify(t: &str) -> String {
    t.to_lowercase()
        .chars()
        .filter(|&c| {
            let u = c as u32;
            !(u <= 0x1f
                || ('!'..=',').contains(&c)
                || c == '.'
                || c == '/'
                || (':'..='@').contains(&c)
                || ('['..='^').contains(&c)
                || c == '`'
                || ('{'..='~').contains(&c)
                || ('\u{a1}'..='\u{bf}').contains(&c)
                || c == '×'
                || c == '÷'
                || ('\u{2000}'..='\u{206f}').contains(&c)
                || ('\u{2190}'..='\u{2bff}').contains(&c)
                || ('\u{3000}'..='\u{303f}').contains(&c)
                || ('\u{fe00}'..='\u{fe0f}').contains(&c))
        })
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

/// Stamps slugs and find pieces, and lists headings and anchors.
fn index(blocks: &mut [Block]) -> (Vec<Heading>, HashMap<String, usize>, Vec<Piece>) {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut headings = Vec::new();
    for (i, b) in blocks.iter_mut().enumerate() {
        if let Kind::Heading { level, text, slug, .. } = &mut b.kind {
            let base = slugify(text);
            let n = seen.entry(base.clone()).or_insert(0);
            *slug = if *n > 0 { format!("{base}-{n}") } else { base };
            *n += 1;
            headings.push(Heading { level: *level, text: text.clone(), slug: slug.clone(), index: i, line: b.lines.start });
        }
    }
    let mut anchors = HashMap::new();
    for (i, b) in blocks.iter().enumerate() {
        match &b.kind {
            Kind::Heading { slug, .. } => {
                anchors.entry(slug.clone()).or_insert(i);
            }
            Kind::Footnotes { items } => {
                for it in items {
                    anchors.insert(it.anchor.clone(), i);
                }
            }
            _ => cited(b, i, &mut anchors),
        }
    }
    let mut pieces = Vec::new();
    for (i, b) in blocks.iter_mut().enumerate() {
        stamp(b, i, &mut pieces);
    }
    (headings, anchors, pieces)
}

fn cited(b: &Block, top: usize, out: &mut HashMap<String, usize>) {
    let mut runs = |rs: &[Run]| {
        for r in rs {
            if let Some(a) = &r.anchor {
                out.entry(a.clone()).or_insert(top);
            }
        }
    };
    match &b.kind {
        Kind::Paragraph { runs: rs } | Kind::Heading { runs: rs, .. } => runs(rs),
        Kind::Table(t) => t.header.iter().chain(t.rows.iter().flatten()).for_each(|c| runs(c)),
        Kind::Quote { blocks } | Kind::Alert { blocks, .. } => blocks.iter().for_each(|c| cited(c, top, out)),
        Kind::Details { summary, blocks, .. } => {
            runs(summary);
            blocks.iter().for_each(|c| cited(c, top, out));
        }
        Kind::List(l) => l.items.iter().flat_map(|it| &it.blocks).for_each(|c| cited(c, top, out)),
        _ => {}
    }
}

fn stamp(b: &mut Block, top: usize, out: &mut Vec<Piece>) {
    let add = |text: String, out: &mut Vec<Piece>| {
        out.push(Piece { block: top, text });
        out.len() - 1
    };
    match &mut b.kind {
        Kind::Paragraph { runs } | Kind::Heading { runs, .. } => b.pid = Some(add(plain(runs), out)),
        Kind::Code { text, .. } | Kind::Diff { text, .. } => b.pid = Some(add(text.clone(), out)),
        Kind::List(l) => l.items.iter_mut().flat_map(|it| &mut it.blocks).for_each(|c| stamp(c, top, out)),
        Kind::Quote { blocks } | Kind::Alert { blocks, .. } => blocks.iter_mut().for_each(|c| stamp(c, top, out)),
        Kind::Details { summary, blocks, summary_pid, .. } => {
            *summary_pid = Some(add(plain(summary), out));
            blocks.iter_mut().for_each(|c| stamp(c, top, out));
        }
        Kind::Footnotes { items } => items.iter_mut().flat_map(|it| &mut it.blocks).for_each(|c| stamp(c, top, out)),
        Kind::Table(t) => {
            t.header_pids = t.header.iter().map(|c| add(plain(c), out)).collect();
            t.row_pids = t.rows.iter().map(|r| r.iter().map(|c| add(plain(c), out)).collect()).collect();
        }
        _ => {}
    }
}

/// The find pieces inside block `bl`, as `stamp` numbered them: (piece, its text).
pub fn pieces_in(bl: &Block, out: &mut Vec<(usize, String)>) {
    match &bl.kind {
        Kind::Paragraph { runs } | Kind::Heading { runs, .. } => out.extend(bl.pid.map(|p| (p, plain(runs)))),
        Kind::Code { text, .. } | Kind::Diff { text, .. } => out.extend(bl.pid.map(|p| (p, text.clone()))),
        Kind::List(l) => l.items.iter().flat_map(|it| &it.blocks).for_each(|c| pieces_in(c, out)),
        Kind::Quote { blocks } | Kind::Alert { blocks, .. } => blocks.iter().for_each(|c| pieces_in(c, out)),
        Kind::Details { summary, blocks, summary_pid, .. } => {
            out.extend(summary_pid.map(|p| (p, plain(summary))));
            blocks.iter().for_each(|c| pieces_in(c, out));
        }
        Kind::Footnotes { items } => items.iter().flat_map(|it| &it.blocks).for_each(|c| pieces_in(c, out)),
        Kind::Table(t) => {
            out.extend(t.header_pids.iter().zip(&t.header).map(|(&p, c)| (p, plain(c))));
            for (pids, row) in t.row_pids.iter().zip(&t.rows) {
                out.extend(pids.iter().zip(row).map(|(&p, c)| (p, plain(c))));
            }
        }
        _ => {}
    }
}

/// A find match: the piece, its top-level block, and which match within the piece it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    pub pid: usize,
    pub block: usize,
    pub k: usize,
}

/// Every non-overlapping match of `matcher`, in document order, capped at [`md::FIND_MATCH_CAP`].
pub fn find_all_with(doc: &Doc, matcher: &md::FindMatcher) -> Vec<Match> {
    let mut out = Vec::new();
    for (pid, p) in doc.pieces.iter().enumerate() {
        for k in 0..matcher.find_ranges(&p.text).len() {
            out.push(Match { pid, block: p.block, k });
            if out.len() >= md::FIND_MATCH_CAP {
                return out;
            }
        }
    }
    out
}

/// Byte range and replacement character to tick (`done`) or clear the task box on 0-based `line`.
pub fn toggle_task_splice(src: &str, line: usize, done: bool) -> Option<(std::ops::Range<usize>, &'static str)> {
    let mut start = 0;
    for (i, l) in src.split('\n').enumerate() {
        if i == line {
            let at = task_box(l)?;
            return Some((start + at..start + at + 1, if done { "x" } else { " " }));
        }
        start += l.len() + 1;
    }
    None
}

/// `src` with the task box on 0-based `line` ticked or cleared, or `None` when that line is
/// not a task item. Only the one character changes.
pub fn toggle_task(src: &str, line: usize, done: bool) -> Option<String> {
    let (r, with) = toggle_task_splice(src, line, done)?;
    let mut out = src.to_string();
    out.replace_range(r, with);
    Some(out)
}

/// The byte of the task box's mark on a line: quote marks, indent, a bullet or number, then `[`.
fn task_box(l: &str) -> Option<usize> {
    let b = l.as_bytes();
    let mut i = 0;
    loop {
        while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
            i += 1;
        }
        if b.get(i) == Some(&b'>') {
            i += 1;
        } else {
            break;
        }
    }
    match b.get(i)? {
        b'-' | b'*' | b'+' => i += 1,
        c if c.is_ascii_digit() => {
            let d0 = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if i - d0 > 9 || !matches!(b.get(i), Some(b'.' | b')')) {
                return None;
            }
            i += 1;
        }
        _ => return None,
    }
    let s0 = i;
    while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
        i += 1;
    }
    if i == s0 || b.get(i) != Some(&b'[') || !matches!(b.get(i + 1), Some(b' ' | b'x' | b'X')) || b.get(i + 2) != Some(&b']') {
        return None;
    }
    matches!(b.get(i + 3), None | Some(b' ' | b'\t' | b'\r')).then_some(i + 1)
}

// ---------- Front matter & block traversal ----------

/// Finds the list item starting at 0-based source `line` anywhere in `blocks` and returns its
/// child content blocks (everything under the item's own title paragraph, matching `map::build`).
pub fn item_content_blocks(blocks: &[Block], line: usize) -> Option<&[Block]> {
    for bl in blocks {
        match &bl.kind {
            Kind::List(l) => {
                for it in &l.items {
                    if it.line == line {
                        let start = match it.blocks.first().map(|b| &b.kind) {
                            Some(Kind::Paragraph { .. } | Kind::Heading { .. }) => 1,
                            _ => 0,
                        };
                        return Some(&it.blocks[start..]);
                    }
                    if let Some(found) = item_content_blocks(&it.blocks, line) {
                        return Some(found);
                    }
                }
            }
            Kind::Quote { blocks: inner } | Kind::Alert { blocks: inner, .. } | Kind::Details { blocks: inner, .. } => {
                if let Some(found) = item_content_blocks(inner, line) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

/// First paragraph block of the list item starting on `line`, if any (used by the card preview
/// mini-window to surface inline images written inside a tight list item without a blank line).
pub fn item_first_paragraph(blocks: &[Block], line: usize) -> Option<&Block> {
    for bl in blocks {
        match &bl.kind {
            Kind::List(l) => {
                for it in &l.items {
                    if it.line == line {
                        return it.blocks.first().filter(|b| matches!(b.kind, Kind::Paragraph { .. }));
                    }
                    if let Some(found) = item_first_paragraph(&it.blocks, line) {
                        return Some(found);
                    }
                }
            }
            Kind::Quote { blocks: inner } | Kind::Alert { blocks: inner, .. } | Kind::Details { blocks: inner, .. } => {
                if let Some(found) = item_first_paragraph(inner, line) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

/// Recursively collects the narrowest blocks whose line range falls inside `span` (used by Map
/// mode's mini-preview when a block leaf such as a table, code block, or paragraph sits nested
/// inside a list item or blockquote).
pub fn find_blocks_in_span(blocks: &[Block], span: &Range<usize>) -> Vec<Block> {
    let mut direct = Vec::new();
    for bl in blocks {
        if bl.lines.start >= span.start && bl.lines.end <= span.end {
            direct.push(bl.clone());
        } else if bl.lines.start <= span.start && bl.lines.end >= span.end {
            let nested = match &bl.kind {
                Kind::List(l) => l
                    .items
                    .iter()
                    .flat_map(|it| find_blocks_in_span(&it.blocks, span))
                    .collect(),
                Kind::Quote { blocks: inner } | Kind::Alert { blocks: inner, .. } | Kind::Details { blocks: inner, .. } => {
                    find_blocks_in_span(inner, span)
                }
                Kind::Footnotes { items } => items
                    .iter()
                    .flat_map(|it| find_blocks_in_span(&it.blocks, span))
                    .collect(),
                _ => Vec::new(),
            };
            if !nested.is_empty() {
                return nested;
            }
        }
    }
    direct
}

/// Finds the table block starting at source `line` (searching top-level blocks and nested list,
/// quote, alert, and footnote children), returning `(block, table, is_top_level)`.
pub fn find_table_at(blocks: &[Block], line: usize) -> Option<(&Block, &Table, bool)> {
    fn walk(blocks: &[Block], line: usize, top: bool) -> Option<(&Block, &Table, bool)> {
        for bl in blocks {
            if let Kind::Table(t) = &bl.kind
                && bl.lines.start == line
            {
                return Some((bl, t, top));
            }
            if bl.lines.start <= line && line < bl.lines.end {
                let found = match &bl.kind {
                    Kind::List(l) => l.items.iter().find_map(|it| walk(&it.blocks, line, false)),
                    Kind::Quote { blocks: inner } | Kind::Alert { blocks: inner, .. } | Kind::Details { blocks: inner, .. } => walk(inner, line, false),
                    Kind::Footnotes { items } => items.iter().find_map(|it| walk(&it.blocks, line, false)),
                    _ => None,
                };
                if found.is_some() {
                    return found;
                }
            }
        }
        None
    }
    walk(blocks, line, true)
}

/// Finds the code block starting at source `line` (searching top-level blocks and nested list,
/// quote, alert, details, and footnote children), returning `(block, lang, text)`.
pub fn find_code_at(blocks: &[Block], line: usize) -> Option<(&Block, &str, &str)> {
    for bl in blocks {
        if let Kind::Code { lang, text } = &bl.kind
            && bl.lines.start == line
        {
            return Some((bl, lang.as_str(), text.as_str()));
        }
        if bl.lines.start <= line && line < bl.lines.end {
            let found = match &bl.kind {
                Kind::List(l) => l.items.iter().find_map(|it| find_code_at(&it.blocks, line)),
                Kind::Quote { blocks: inner } | Kind::Alert { blocks: inner, .. } | Kind::Details { blocks: inner, .. } => find_code_at(inner, line),
                Kind::Footnotes { items } => items.iter().find_map(|it| find_code_at(&it.blocks, line)),
                _ => None,
            };
            if found.is_some() {
                return found;
            }
        }
    }
    None
}

/// Finds the fenced `Kind::Code` block owning find piece `pid` (searching top-level and nested
/// list, quote, alert, details, and footnote containers), returning `(start_line, lang, text)`.
pub fn find_code_for_pid(blocks: &[Block], pid: usize) -> Option<(usize, &str, &str)> {
    for bl in blocks {
        if let Kind::Code { lang, text } = &bl.kind
            && bl.pid == Some(pid)
        {
            return Some((bl.lines.start, lang.as_str(), text.as_str()));
        }
        let found = match &bl.kind {
            Kind::List(l) => l.items.iter().find_map(|it| find_code_for_pid(&it.blocks, pid)),
            Kind::Quote { blocks: inner } | Kind::Alert { blocks: inner, .. } | Kind::Details { blocks: inner, .. } => {
                find_code_for_pid(inner, pid)
            }
            Kind::Footnotes { items } => items.iter().find_map(|it| find_code_for_pid(&it.blocks, pid)),
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Finds the fenced `Kind::Code` block whose source line range covers `line` (searching top-level
/// and nested containers), returning `(start_line, lang, text)`.
pub fn find_code_covering_line(blocks: &[Block], line: usize) -> Option<(usize, &str, &str)> {
    for bl in blocks {
        if !(bl.lines.start <= line && line < bl.lines.end) {
            continue;
        }
        if let Kind::Code { lang, text } = &bl.kind {
            return Some((bl.lines.start, lang.as_str(), text.as_str()));
        }
        let found = match &bl.kind {
            Kind::List(l) => l.items.iter().find_map(|it| find_code_covering_line(&it.blocks, line)),
            Kind::Quote { blocks: inner } | Kind::Alert { blocks: inner, .. } | Kind::Details { blocks: inner, .. } => {
                find_code_covering_line(inner, line)
            }
            Kind::Footnotes { items } => items.iter().find_map(|it| find_code_covering_line(&it.blocks, line)),
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Extracts a table's raw Markdown source lines from `doc_text`, preserving exact source lines
/// for top-level tables and cleanly stripping common blockquote/list indentation for nested ones.
pub fn raw_table_markdown(doc_text: &str, lines: Range<usize>, is_top_level: bool) -> Option<String> {
    let raw: Vec<&str> = doc_text.split('\n').skip(lines.start).take(lines.len()).collect();
    if raw.is_empty() {
        return None;
    }
    if is_top_level {
        return Some(raw.join("\n"));
    }
    let cleaned: Vec<&str> = raw
        .iter()
        .map(|l| {
            let mut s = *l;
            loop {
                let t = s.trim_start();
                if let Some(rest) = t.strip_prefix('>') {
                    s = rest.strip_prefix(' ').unwrap_or(rest);
                } else {
                    s = t;
                    break;
                }
            }
            s
        })
        .collect();
    if cleaned.iter().all(|l| l.contains('|')) {
        Some(cleaned.join("\n"))
    } else {
        None
    }
}

fn front_matter_block(f: &crate::front_matter::Split) -> Block {
    let mut title = String::new();
    let mut fields = Vec::new();
    for r in crate::front_matter::parse(&f.raw) {
        if r.key.eq_ignore_ascii_case("title") && r.items.is_none() && title.is_empty() {
            title = r.value;
            continue;
        }
        let link = |v: &str| (v.starts_with("http://") || v.starts_with("https://") || v.starts_with("mailto:")) && !v.contains(char::is_whitespace) && v.len() > v.find(':').unwrap_or(0) + 1;
        let kind = if r.items.is_some() {
            FieldKind::List
        } else if r.value.is_empty() {
            FieldKind::Empty
        } else if link(&r.value) {
            FieldKind::Link
        } else if r.value.chars().count() <= 32 && r.value.split_whitespace().count() <= 4 {
            FieldKind::Pill
        } else {
            FieldKind::Text
        };
        fields.push(Field { key: r.key, kind, value: r.value, items: r.items.unwrap_or_default() });
    }
    Block { kind: Kind::FrontMatter { title, fields }, lines: 0..f.end, key: (0, 0), pid: None }
}

/// Machine-owned front-matter keys hidden from Preview's collapsed metadata line (`P-PRV-01`),
/// while still counted in `· N more`.
pub fn is_machine_front_matter_key(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "kanban-plugin" | "kanban-layout" | "kanban-done" | "markmap"
    )
}

/// Whether `v` is an ISO `YYYY-MM-DD` date, optionally followed by a space/`T` and time (`BLK-95`).
pub fn is_front_matter_date(v: &str) -> bool {
    let b = v.trim().as_bytes();
    b.len() >= 10
        && b[..10]
            .iter()
            .enumerate()
            .all(|(i, ch)| if i == 4 || i == 7 { *ch == b'-' } else { ch.is_ascii_digit() })
        && (b.len() == 10 || matches!(b[10], b' ' | b'T'))
}

/// Clean tag names (leading `#` and surrounding quotes stripped) extracted from a `tags`/`tag`
/// front-matter field.
pub fn front_matter_tags(f: &Field) -> Vec<String> {
    let clean = |raw: &str| {
        raw.trim()
            .trim_matches('"')
            .trim_matches('\'')
            .trim()
            .trim_start_matches('#')
            .to_string()
    };
    match f.kind {
        FieldKind::List => f.items.iter().map(|s| clean(s)).filter(|s| !s.is_empty()).collect(),
        FieldKind::Pill | FieldKind::Text => f.value.split(',').map(clean).filter(|s| !s.is_empty()).collect(),
        FieldKind::Empty | FieldKind::Link => Vec::new(),
    }
}

/// Collapsed single-line summary of top file front-matter (`P-PRV-01`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrontMatterSummary {
    /// Clean tag names extracted from `tags` / `tag` fields.
    pub tags: Vec<String>,
    /// First non-empty `status` / `state` field as `(key, value)`.
    pub status: Option<(String, String)>,
    /// Primary date formatted as `YYYY-MM-DD` (preferring `date`, then
    /// `updated` / `modified` / `created` / `published`, then the first date pill).
    pub date: Option<String>,
    /// Count of fields omitted from the collapsed line (other properties, machine keys, empty
    /// keys, and a non-empty lifted `title`) revealed when expanded.
    pub more: usize,
}

/// Summarises a `Kind::FrontMatter` block into Preview's collapsed 24 pt borderless metadata line
/// (`P-PRV-01`). Machine keys (`kanban-plugin`, `markmap`) and empty keys are hidden from the
/// collapsed line and counted in `more`.
pub fn front_matter_summary(title: &str, fields: &[Field]) -> FrontMatterSummary {
    let mut tags = Vec::new();
    let mut status: Option<(String, String)> = None;
    let mut shown = vec![false; fields.len()];

    for (i, f) in fields.iter().enumerate() {
        if is_machine_front_matter_key(&f.key) || f.kind == FieldKind::Empty {
            continue;
        }
        if matches!(f.key.to_ascii_lowercase().as_str(), "tags" | "tag") {
            let parsed = front_matter_tags(f);
            if !parsed.is_empty() {
                for t in parsed {
                    if !tags.contains(&t) {
                        tags.push(t);
                    }
                }
                shown[i] = true;
            }
        }
    }

    for (i, f) in fields.iter().enumerate() {
        if shown[i] || is_machine_front_matter_key(&f.key) || f.kind == FieldKind::Empty {
            continue;
        }
        if matches!(f.key.to_ascii_lowercase().as_str(), "status" | "state")
            && f.kind != FieldKind::List
            && !f.value.trim().is_empty()
        {
            status = Some((f.key.clone(), f.value.trim().to_string()));
            shown[i] = true;
            break;
        }
    }

    let date_idx = fields
        .iter()
        .enumerate()
        .find(|&(i, f)| {
            !shown[i]
                && !is_machine_front_matter_key(&f.key)
                && f.kind != FieldKind::Empty
                && f.kind != FieldKind::List
                && f.key.eq_ignore_ascii_case("date")
                && is_front_matter_date(&f.value)
        })
        .or_else(|| {
            fields.iter().enumerate().find(|&(i, f)| {
                !shown[i]
                    && !is_machine_front_matter_key(&f.key)
                    && f.kind != FieldKind::Empty
                    && f.kind != FieldKind::List
                    && matches!(f.key.to_ascii_lowercase().as_str(), "updated" | "modified" | "created" | "published")
                    && is_front_matter_date(&f.value)
            })
        })
        .or_else(|| {
            fields.iter().enumerate().find(|&(i, f)| {
                !shown[i]
                    && !is_machine_front_matter_key(&f.key)
                    && f.kind == FieldKind::Pill
                    && is_front_matter_date(&f.value)
            })
        })
        .map(|(i, _)| i);

    let date = date_idx.map(|i| {
        shown[i] = true;
        fields[i].value.trim()[..10].to_string()
    });

    let hidden_fields = shown.iter().filter(|&&s| !s).count();
    let _ = title;
    FrontMatterSummary { tags, status, date, more: hidden_fields }
}

/// Converts a `Kind::FrontMatter` block's fields into the pure [`crate::front_matter::FrontMatterModel`]
/// shared by Margin Rail and Property Rows.
pub fn front_matter_model(title: &str, fields: &[Field]) -> crate::front_matter::FrontMatterModel {
    let raw: Vec<crate::front_matter::RawField> = fields
        .iter()
        .map(|f| crate::front_matter::RawField {
            key: f.key.clone(),
            value: f.value.clone(),
            items: (f.kind == FieldKind::List).then(|| f.items.clone()),
        })
        .collect();
    crate::front_matter::classify(title, &raw)
}
