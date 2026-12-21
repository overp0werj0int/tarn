//! Board mode's pure model: a `kanban-plugin` note's `map::Tree` projected into heading columns
//! of task cards with recursive subtask trees (`docs/reader-writer/behavior/board.md`, decision 0015).
//!
//! Pure, with no `App` or UI. Every move maps a board `Slot` to a `map::Add` and asks
//! `map::zone` whether the note's Markdown rules allow it.

use std::collections::{HashMap, HashSet};

use crate::blocks::{Doc, Kind, Link, Run, Task};
use crate::map::{self, Add, NodeId, NodeKind, ROOT, Refused, Tree};
use crate::md::Img;

fn is_kanban_entry(key: &str, value: &str) -> bool {
    key.eq_ignore_ascii_case("kanban-plugin")
        && !matches!(value.trim().to_ascii_lowercase().as_str(), "false" | "no" | "off")
}

/// True when `doc` declares `kanban-plugin` in its front matter (and does not explicitly disable
/// it with `false`, `no`, or `off`).
pub fn is_kanban(doc: &Doc) -> bool {
    doc.blocks.iter().any(|bl| match &bl.kind {
        Kind::FrontMatter { fields, .. } => fields.iter().any(|f| is_kanban_entry(&f.key, &f.value)),
        _ => false,
    })
}

/// Fast front-matter check directly on raw Markdown source (avoids parsing the entire note with
/// `pulldown-cmark` on every Source keystroke).
pub fn is_kanban_text(src: &str) -> bool {
    let Some(raw) = crate::front_matter::raw(src) else { return false };
    crate::front_matter::parse(&raw).iter().any(|f| is_kanban_entry(&f.key, &f.value))
}

/// Visual layout for Board mode, persisted in front matter under `kanban-layout`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Layout {
    #[default]
    Columns,
    Dither,
    Amoeba,
}

impl Layout {
    pub const ALL: [Layout; 3] = [Layout::Columns, Layout::Dither, Layout::Amoeba];

    /// Front matter value written under `kanban-layout`.
    pub fn word(self) -> &'static str {
        match self {
            Layout::Columns => "columns",
            Layout::Dither => "dither",
            Layout::Amoeba => "amoeba",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Layout::Columns => "Columns",
            Layout::Dither => "Dither",
            Layout::Amoeba => "Amoeba",
        }
    }

    /// Parses a `kanban-layout` front-matter value case-insensitively.
    pub fn parse(s: &str) -> Option<Layout> {
        let trimmed = s.trim();
        Layout::ALL.into_iter().find(|l| l.word().eq_ignore_ascii_case(trimmed))
    }

    pub fn is_radial(self) -> bool {
        !matches!(self, Layout::Columns)
    }
}

/// Reads `kanban-layout` from `src`'s front matter, defaulting to [`Layout::Columns`].
pub fn layout_of(src: &str) -> Layout {
    let Some(raw) = crate::front_matter::raw(src) else { return Layout::Columns };
    crate::front_matter::parse(&raw)
        .iter()
        .find(|f| f.key.eq_ignore_ascii_case("kanban-layout"))
        .and_then(|f| Layout::parse(&f.value))
        .unwrap_or(Layout::Columns)
}

fn front_matter_key(line: &str) -> Option<&str> {
    if line.starts_with([' ', '\t']) {
        return None;
    }
    let clean = line.trim_end_matches('\r');
    let (key, rest) = clean.split_once(':')?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    Some(key.trim())
}

fn fenced_front_end(lines: &[&str]) -> Option<usize> {
    if lines.first() != Some(&"---") {
        return None;
    }
    lines.iter().skip(1).position(|l| *l == "---" || *l == "...").map(|i| i + 1)
}

/// Produces the minimal line splice that sets `kanban-layout` in `src`'s front matter.
///
/// `Layout::Columns` is the default, so setting it removes any `kanban-layout:` line(s) while
/// leaving `kanban-plugin:` and every other field intact. Returns `Err(None)` when the note
/// already resolves to `layout`.
pub fn layout_splice(src: &str, layout: Layout) -> Result<map::Splice, Refused> {
    const BOM: char = '\u{feff}';
    if layout_of(src) == layout {
        return Err(None);
    }
    let old: Vec<&str> = src.split('\n').collect();
    let eol = if old.first().is_some_and(|l| l.ends_with('\r')) { "\r" } else { "" };
    let mut new: Vec<String> = old.iter().map(|l| (*l).to_string()).collect();
    let bom = new.first().is_some_and(|l| l.starts_with(BOM));
    if bom {
        new[0].remove(0);
    }

    let (is_bare, inner_start, inner_end) = {
        let clean: Vec<&str> = new.iter().map(|l| l.trim_end_matches('\r')).collect();
        if let Some(close) = fenced_front_end(&clean) {
            (false, 1usize, close)
        } else if let Some(bare_n) = crate::front_matter::bare_len(&clean) {
            (true, 0usize, bare_n)
        } else {
            new.insert(0, format!("---{eol}"));
            new.insert(1, format!("---{eol}"));
            (false, 1usize, 1usize)
        }
    };

    let layout_lines: Vec<usize> = (inner_start..inner_end)
        .filter(|&i| front_matter_key(&new[i]).is_some_and(|k| k.eq_ignore_ascii_case("kanban-layout")))
        .collect();
    let mut gone = layout_lines.clone();

    if layout == Layout::Columns {
        let remaining_keys = (inner_start..inner_end)
            .filter(|i| !gone.contains(i) && front_matter_key(&new[*i]).is_some())
            .count();
        new = new.into_iter().enumerate().filter(|(i, _)| !gone.contains(i)).map(|(_, l)| l).collect();
        if is_bare && remaining_keys < 2 {
            let kept = inner_end - gone.len();
            new.insert(kept, format!("---{eol}"));
            new.insert(0, format!("---{eol}"));
        }
    } else {
        let replacement = format!("kanban-layout: {}{eol}", layout.word());
        if let Some(&first) = layout_lines.first() {
            new[first] = replacement;
            gone.remove(0);
            new = new.into_iter().enumerate().filter(|(i, _)| !gone.contains(i)).map(|(_, l)| l).collect();
        } else {
            let plugin_line = (inner_start..inner_end)
                .find(|&i| front_matter_key(&new[i]).is_some_and(|k| k.eq_ignore_ascii_case("kanban-plugin")));
            let insert_at = plugin_line.map_or(inner_end, |i| i + 1);
            new.insert(insert_at, replacement);
        }
    }

    if bom && let Some(first) = new.first_mut() {
        first.insert(0, BOM);
    }

    let pre = old.iter().zip(&new).take_while(|(a, b)| **a == b.as_str()).count();
    let room = old.len().min(new.len()) - pre;
    let post = old.iter().rev().zip(new.iter().rev()).take(room).take_while(|(a, b)| **a == b.as_str()).count();
    Ok(map::Splice {
        lines: pre..old.len() - post,
        with: new[pre..new.len() - post].to_vec(),
        focus: None,
        moved: None,
    })
}

/// True when tree node `i` is a task list item (`- [ ]` or `- [x]`).
pub fn is_task(t: &Tree, i: usize) -> bool {
    matches!(t.nodes[i].kind, NodeKind::Item { task, .. } if task != Task::None)
}

/// Task state of node `i`, or `None` when it is not a task item.
pub fn task_state(t: &Tree, i: usize) -> Option<Task> {
    match t.nodes[i].kind {
        NodeKind::Item { task, .. } if task != Task::None => Some(task),
        _ => None,
    }
}

pub fn is_heading(t: &Tree, i: usize) -> bool {
    matches!(t.nodes[i].kind, NodeKind::Heading { .. })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Board {
    /// Root `H1` heading node index in `Tree::nodes` when the note has a single `H1` board title.
    pub header: Option<usize>,
    pub columns: Vec<Column>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    /// Heading node index in `Tree::nodes`.
    pub heading: usize,
    /// Top-level task cards directly under this column heading, in note order.
    pub cards: Vec<Card>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    /// Task item node index in `Tree::nodes`.
    pub node: usize,
    /// Direct child task items, recursively modeled with the exact same rules.
    pub subtasks: Vec<Card>,
}

/// Where a card drop slot lives: in a column's top-level card list or in an expanded card's
/// subtask list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SlotParent {
    /// Column index in `Board::columns`.
    Column(usize),
    /// Parent task card's node index in `Tree::nodes`.
    Card(usize),
}

/// One cross-board horizontal swimlane grouping cards by their primary `#tag` (or untagged).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Swimlane {
    /// `Some("ui")` for `#ui`, or `None` for cards without any tag.
    pub tag: Option<String>,
}

impl Swimlane {
    /// Stable element-key suffix (`"tag:ui"` or `"untagged"`).
    pub fn key(&self) -> String {
        match &self.tag {
            Some(t) => format!("tag:{}", t.to_ascii_lowercase()),
            None => "untagged".to_string(),
        }
    }

    /// Display label for this swimlane (`"#ui"` with `#`, or `"Untagged"`).
    pub fn title(&self) -> String {
        match &self.tag {
            Some(t) => format!("#{t}"),
            None => "Untagged".to_string(),
        }
    }

    /// True when top-level `card` belongs to this swimlane.
    pub fn matches_card(&self, t: &Tree, card: &Card) -> bool {
        match (&self.tag, card.primary_tag(t)) {
            (Some(want), Some(got)) => got.eq_ignore_ascii_case(want),
            (None, None) => true,
            _ => false,
        }
    }
}

/// Ephemeral visibility filters applied to board cards and swimlanes.
#[derive(Clone, Copy, Debug, Default)]
pub struct BoardFilters<'a> {
    pub hide_done: bool,
    pub tag_filter: Option<&'a str>,
    pub hidden_tags: Option<&'a HashSet<String>>,
    pub hide_untagged: bool,
}

impl BoardFilters<'_> {
    pub fn has_tag_filtering(self) -> bool {
        self.tag_filter.is_some()
            || self.hide_untagged
            || self.hidden_tags.is_some_and(|set| !set.is_empty())
    }
}

/// Splits a task card's inline runs into `(display_runs, footer_tags)` for Kanban card display:
/// strips `#tag` runs at the very beginning and very end of the task string (plus adjacent
/// whitespace) into `footer_tags` (without leading `#`, preserving order and deduplicating
/// case-insensitively), while leaving `#tag` tokens inside the middle of the text untouched.
/// If stripping would leave no visible display text (a tag-only task), returns all runs intact
/// with an empty footer so the card never renders blank.
pub fn split_card_edge_tags(runs: &[Run]) -> (Vec<Run>, Vec<String>) {
    let is_tag = |r: &Run| matches!(&r.link, Some(Link::Tag(_)));
    let is_blank = |r: &Run| r.img.is_none() && r.link.is_none() && r.t.trim().is_empty();

    let mut lo = 0usize;
    let mut leading: Vec<String> = Vec::new();
    while lo < runs.len() {
        if let Some(Link::Tag(t)) = &runs[lo].link {
            leading.push(t.clone());
            lo += 1;
        } else if is_blank(&runs[lo]) {
            lo += 1;
        } else {
            break;
        }
    }

    let mut hi = runs.len();
    let mut trailing_rev: Vec<String> = Vec::new();
    while hi > lo {
        if let Some(Link::Tag(t)) = &runs[hi - 1].link {
            trailing_rev.push(t.clone());
            hi -= 1;
        } else if is_blank(&runs[hi - 1]) {
            hi -= 1;
        } else {
            break;
        }
    }

    if leading.is_empty() && trailing_rev.is_empty() {
        return (runs.to_vec(), Vec::new());
    }

    let mut mid: Vec<Run> = runs[lo..hi].to_vec();
    if !leading.is_empty()
        && let Some(first) = mid.first_mut()
        && first.link.is_none()
        && first.img.is_none()
        && !first.code
    {
        let trimmed = first.t.trim_start();
        if trimmed.len() != first.t.len() {
            first.t = trimmed.to_string();
        }
    }
    if !trailing_rev.is_empty()
        && let Some(last) = mid.last_mut()
        && last.link.is_none()
        && last.img.is_none()
        && !last.code
    {
        let trimmed = last.t.trim_end();
        if trimmed.len() != last.t.len() {
            last.t = trimmed.to_string();
        }
    }
    while mid.first().is_some_and(|r| !is_tag(r) && r.img.is_none() && r.t.is_empty()) {
        mid.remove(0);
    }
    while mid.last().is_some_and(|r| !is_tag(r) && r.img.is_none() && r.t.is_empty()) {
        mid.pop();
    }

    let has_visible = mid.iter().any(|r| r.img.is_some() || !r.t.trim().is_empty());
    if !has_visible {
        return (runs.to_vec(), Vec::new());
    }

    let mut footer_tags: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for t in leading.into_iter().chain(trailing_rev.into_iter().rev()) {
        if seen.insert(t.to_ascii_lowercase()) {
            footer_tags.push(t);
        }
    }
    (mid, footer_tags)
}

/// A kind of block under a task that its card marks in the footer (BRD-005), in footer order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CardMark {
    Table,
    Code,
    Diagram,
    Image,
    Quote,
}

impl CardMark {
    /// Element-key suffix: `board-mark:{id}:{key}`.
    pub fn key(self) -> &'static str {
        match self {
            CardMark::Table => "table",
            CardMark::Code => "code",
            CardMark::Diagram => "diagram",
            CardMark::Image => "image",
            CardMark::Quote => "quote",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            CardMark::Table => "Table",
            CardMark::Code => "Code",
            CardMark::Diagram => "Diagram",
            CardMark::Image => "Image",
            CardMark::Quote => "Quote",
        }
    }
}

/// A quote under a task no longer than this, in characters, shows as the card's body.
pub const QUOTE_BODY_MAX: usize = 120;

/// What a card draws (BRD-010): the task's first source line as its title, its other lines (or
/// else its first paragraph, or a short quote) as the body, the first image, the edge `#tag`s for
/// the footer, and one mark per kind of block under it.
#[derive(Clone, Debug, PartialEq)]
pub struct CardFace {
    pub title: Vec<Run>,
    pub body: Vec<Run>,
    /// The body is a quote under the task.
    pub quote: bool,
    pub tags: Vec<String>,
    pub marks: Vec<CardMark>,
    /// The first image that gives the card its image mark, in source order: the card shows it
    /// as a strip (BRD-010).
    pub image: Option<Img>,
}

pub fn card_face(t: &Tree, card: &Card) -> CardFace {
    let n = &t.nodes[card.node];
    let runs = match &n.body {
        map::Body::Runs(runs) => runs.clone(),
        _ => vec![Run { t: n.label.clone(), ..Run::default() }],
    };
    let (first, rest) = match runs.iter().position(|r| r.soft || r.br) {
        Some(k) => (&runs[..k], &runs[k + 1..]),
        None => (&runs[..], &[][..]),
    };
    let mut marks = Vec::new();
    let mut image = None;
    let (mut title, mut tags) = split_card_edge_tags(first);
    if title.iter().any(|r| r.img.is_none() && !r.t.trim().is_empty()) {
        title = without_images(&title, &mut marks, &mut image);
    }
    let (body, body_tags) = split_card_edge_tags(rest);
    let only_tags = body.iter().all(|r| matches!(r.link, Some(Link::Tag(_))) || (r.t.trim().is_empty() && r.img.is_none()));
    let mut body = if body_tags.is_empty() && only_tags {
        tags.extend(body.iter().filter_map(|r| match &r.link {
            Some(Link::Tag(tg)) => Some(tg.clone()),
            _ => None,
        }));
        Vec::new()
    } else {
        tags.extend(body_tags);
        without_images(&body, &mut marks, &mut image)
    };
    let mut seen = HashSet::new();
    tags.retain(|tg| seen.insert(tg.to_ascii_lowercase()));

    let mut quote = false;
    for &c in &n.children {
        let child = &t.nodes[c];
        let block = match &child.body {
            map::Body::Card(bl) => Some(&bl.kind),
            _ => None,
        };
        let mark = match child.kind {
            NodeKind::Footnotes => continue,
            _ if is_task(t, c) => continue,
            NodeKind::Block(map::BlockKind::Paragraph) => match &child.body {
                map::Body::Runs(runs) if body.is_empty() => {
                    body = without_images(runs, &mut marks, &mut image);
                    continue;
                }
                _ => continue,
            },
            NodeKind::Block(map::BlockKind::Code) => match block {
                Some(Kind::Code { lang, .. }) if lang.eq_ignore_ascii_case("mermaid") => CardMark::Diagram,
                _ => CardMark::Code,
            },
            NodeKind::Block(map::BlockKind::Diff) => CardMark::Code,
            NodeKind::Block(map::BlockKind::Table) => CardMark::Table,
            NodeKind::Block(map::BlockKind::Image | map::BlockKind::Gallery) => {
                let first = match block {
                    Some(Kind::Image { img, .. }) => Some(img),
                    Some(Kind::Gallery { items }) => items.first().map(|it| &it.img),
                    _ => None,
                };
                if image.is_none() {
                    image = first.cloned();
                }
                CardMark::Image
            }
            NodeKind::Block(map::BlockKind::Quote) => match block {
                Some(Kind::Quote { blocks: inner }) if body.is_empty() => match inner.as_slice() {
                    [crate::blocks::Block { kind: Kind::Paragraph { runs }, .. }]
                        if runs.iter().all(|r| r.img.is_none())
                            && crate::blocks::plain(runs).trim().chars().count() <= QUOTE_BODY_MAX =>
                    {
                        body = runs.clone();
                        quote = true;
                        continue;
                    }
                    _ => CardMark::Quote,
                },
                _ => CardMark::Quote,
            },
            _ => continue,
        };
        marks.push(mark);
    }
    marks.sort();
    marks.dedup();
    CardFace { title, body, quote, tags, marks, image }
}

/// `runs` without their inline images, which add an image mark, the first of them becoming
/// `image` if it has none yet; empty when only whitespace is left.
fn without_images(runs: &[Run], marks: &mut Vec<CardMark>, image: &mut Option<Img>) -> Vec<Run> {
    if let Some(img) = runs.iter().find_map(|r| r.img.as_ref()) {
        marks.push(CardMark::Image);
        if image.is_none() {
            *image = Some(img.clone());
        }
    }
    let out: Vec<Run> = runs.iter().filter(|r| r.img.is_none()).cloned().collect();
    if out.iter().all(|r| r.t.trim().is_empty()) { Vec::new() } else { out }
}

/// Applies an exact set of added and removed tags to a single Markdown task line, preserving
/// untouched text and existing tag casing/order where kept, and appending newly added tags at the
/// end of the line.
pub fn update_line_tags(line: &str, add: &[String], remove: &[String]) -> String {
    let mut out = line.to_string();
    for rem in remove {
        out = retag_line(&out, Some(rem), None);
    }
    let existing: HashSet<String> = crate::md::note_tags(&out)
        .into_iter()
        .map(|t| t.to_ascii_lowercase())
        .collect();
    let mut seen = existing;
    for tag in add {
        let low = tag.to_ascii_lowercase();
        if !low.is_empty() && seen.insert(low) {
            out = retag_line(&out, None, Some(tag));
        }
    }
    out
}

/// Returns all unique `#tag` names appearing on task node `i` (preserving first-seen casing).
pub fn card_tags(t: &Tree, i: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let raw: Vec<String> = match &t.nodes[i].body {
        map::Body::Runs(runs) => runs
            .iter()
            .filter_map(|r| match &r.link {
                Some(Link::Tag(tg)) => Some(tg.clone()),
                _ => None,
            })
            .collect(),
        _ => crate::md::note_tags(&t.nodes[i].label),
    };
    for tg in raw {
        if seen.insert(tg.to_ascii_lowercase()) {
            out.push(tg);
        }
    }
    out
}

/// Builds a single undoable splice updating `#tag` tokens across one or more task card lines.
pub fn set_cards_tags_splice(
    src: &str,
    t: &Tree,
    nodes: &[usize],
    add: &[String],
    remove: &[String],
) -> Option<map::Splice> {
    if nodes.is_empty() || (add.is_empty() && remove.is_empty()) {
        return None;
    }
    let src_lines: Vec<&str> = src.split('\n').collect();
    let mut line_nums: Vec<usize> = nodes
        .iter()
        .filter_map(|&n| t.nodes.get(n).and_then(|nd| (!nd.own.is_empty()).then_some(nd.own.start)))
        .filter(|&ln| ln < src_lines.len())
        .collect();
    line_nums.sort_unstable();
    line_nums.dedup();
    if line_nums.is_empty() {
        return None;
    }
    let lo = *line_nums.first()?;
    let hi = *line_nums.last()? + 1;
    let target_set: HashSet<usize> = line_nums.iter().copied().collect();
    let mut changed = false;
    let mut replacement = Vec::with_capacity(hi - lo);
    for (offset, orig) in src_lines[lo..hi].iter().enumerate() {
        let ln = lo + offset;
        if target_set.contains(&ln) {
            let next = update_line_tags(orig, add, remove);
            if next != *orig {
                changed = true;
            }
            replacement.push(next);
        } else {
            replacement.push((*orig).to_string());
        }
    }
    if !changed {
        return None;
    }
    Some(map::Splice {
        lines: lo..hi,
        with: replacement,
        focus: Some(lo),
        moved: None,
    })
}

/// Replaces, adds, or removes a `#tag` token on a single Markdown task line when dragging a card
/// between horizontal swimlanes.
pub fn retag_line(line: &str, old_tag: Option<&str>, new_tag: Option<&str>) -> String {
    let same = match (old_tag, new_tag) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        (None, None) => true,
        _ => false,
    };
    if same {
        return line.to_string();
    }
    let is_tag_char = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '/');
    let find_tag = |s: &str, want: &str| -> Option<(usize, usize)> {
        let want_low = want.to_ascii_lowercase();
        let bytes = s.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'#' {
                let prev_ok = i == 0 || s[..i].chars().next_back().is_some_and(|c| !is_tag_char(c));
                if prev_ok {
                    let rest = &s[i + 1..];
                    let end_rel = rest.find(|c: char| !is_tag_char(c)).unwrap_or(rest.len());
                    if end_rel > 0 && rest[..end_rel].to_ascii_lowercase() == want_low {
                        return Some((i, i + 1 + end_rel));
                    }
                }
            }
            i += s[i..].chars().next().map_or(1, char::len_utf8);
        }
        None
    };

    if let Some(old) = old_tag
        && let Some((a, b)) = find_tag(line, old)
    {
        return match new_tag {
            Some(new) => format!("{}#{new}{}", &line[..a], &line[b..]),
            None => {
                let before = &line[..a];
                let after = &line[b..];
                if before.ends_with(' ') && (after.is_empty() || after.starts_with(' ')) {
                    format!("{}{}", &before[..before.len() - 1], after)
                } else if let Some(rest) = after.strip_prefix(' ') {
                    format!("{before}{rest}")
                } else {
                    format!("{before}{after}")
                }
            }
        };
    }
    if let Some(new) = new_tag {
        let trimmed = line.trim_end();
        return format!("{trimmed} #{new}");
    }
    line.to_string()
}

/// Computes a single atomic `Splice` moving multiple selected board cards together to `slot`
/// (preserving their original document order).
pub fn move_cards_to_slot(
    src: &str,
    t: &Tree,
    board: &Board,
    cards: &[usize],
    slot: Slot,
) -> Result<map::Splice, Refused> {
    let roots = map::top_level_selection(t, cards);
    if roots.is_empty() {
        return Err(Refused::None);
    }
    if roots.len() == 1 {
        let add = slot_add(board, t, roots[0], slot)?;
        return map::move_to(src, t, roots[0], add);
    }
    let selected_set: HashSet<usize> = roots.iter().copied().collect();
    let list: Vec<usize> = match slot.parent {
        SlotParent::Column(ci) => board
            .columns
            .get(ci)
            .ok_or(Refused::None)?
            .cards
            .iter()
            .map(|c| c.node)
            .collect(),
        SlotParent::Card(p) => board
            .card(p)
            .ok_or(Refused::None)?
            .subtasks
            .iter()
            .map(|c| c.node)
            .collect(),
    };
    let rest: Vec<usize> = list.into_iter().filter(|n| !selected_set.contains(n)).collect();
    let idx = slot.index.min(rest.len());
    let add = if let Some(&after_card) = rest.get(idx) {
        Add::Before(after_card)
    } else if let Some(&before_card) = idx.checked_sub(1).and_then(|k| rest.get(k)) {
        Add::After(before_card)
    } else {
        match slot.parent {
            SlotParent::Column(ci) => Add::Child(board.columns[ci].heading),
            SlotParent::Card(p) => Add::Child(p),
        }
    };
    map::move_many_to(src, t, &roots, add)
}

/// Moves `cards` to `slot` and optionally retags every moved root card to `target_lane` in a single splice.
pub fn move_cards_to_slot_in_lane(
    src: &str,
    t: &Tree,
    board: &Board,
    cards: &[usize],
    slot: Slot,
    target_lane: Option<&Option<String>>,
) -> Result<map::Splice, Refused> {
    let Some(want_tag) = target_lane else {
        return move_cards_to_slot(src, t, board, cards, slot);
    };
    let roots = map::top_level_selection(t, cards);
    if roots.is_empty() {
        return Err(Refused::None);
    }
    let orig_lines: Vec<String> = src.lines().map(String::from).collect();
    let mut retagged_lines = orig_lines.clone();
    let mut any_retagged = false;
    let mut root_start_lines: Vec<usize> = Vec::with_capacity(roots.len());
    for &r in &roots {
        let line_idx = t.nodes[r].own.start;
        root_start_lines.push(line_idx);
        let old_tag = board.card(r).and_then(|c| c.primary_tag(t));
        if let Some(orig) = retagged_lines.get_mut(line_idx) {
            let next = retag_line(orig, old_tag.as_deref(), want_tag.as_deref());
            if next != *orig {
                *orig = next;
                any_retagged = true;
            }
        }
    }
    if !any_retagged {
        return move_cards_to_slot(src, t, board, cards, slot);
    }
    let eol = if src.contains("\r\n") { "\r\n" } else { "\n" };
    let trailing_nl = src.ends_with('\n');
    let mut retagged_src = retagged_lines.join(eol);
    if trailing_nl && !retagged_src.is_empty() {
        retagged_src.push_str(eol);
    }
    let t2 = map::build(&crate::blocks::build(&retagged_src), &retagged_src, "");
    let b2 = build(&t2);
    let roots2: Vec<usize> = root_start_lines
        .iter()
        .filter_map(|&li| t2.nodes.iter().position(|n| n.own.start == li))
        .collect();
    let (final_lines, focus) = match move_cards_to_slot(&retagged_src, &t2, &b2, &roots2, slot) {
        Ok(s2) => {
            let applied = s2.apply(&retagged_src);
            (applied.lines().map(String::from).collect::<Vec<_>>(), s2.focus)
        }
        Err(Refused::None) => (retagged_lines, root_start_lines.first().copied()),
        Err(err) => return Err(err),
    };
    let mut start = 0usize;
    while start < orig_lines.len() && start < final_lines.len() && orig_lines[start] == final_lines[start] {
        start += 1;
    }
    let mut end_orig = orig_lines.len();
    let mut end_final = final_lines.len();
    while end_orig > start && end_final > start && orig_lines[end_orig - 1] == final_lines[end_final - 1] {
        end_orig -= 1;
        end_final -= 1;
    }
    if start == end_orig && start == end_final {
        return Err(Refused::None);
    }
    Ok(map::Splice {
        lines: start..end_orig,
        with: final_lines[start..end_final].to_vec(),
        focus,
        moved: None,
    })
}

/// Computes a single atomic `Splice` moving multiple selected columns together to `target_slot`
/// among the remaining (unselected) columns, preserving their relative order.
pub fn move_columns_to_slot(
    src: &str,
    t: &Tree,
    board: &Board,
    col_headings: &[usize],
    target_slot: usize,
) -> Result<map::Splice, Refused> {
    let roots = map::top_level_selection(t, col_headings);
    if roots.is_empty() {
        return Err(Refused::None);
    }
    let selected_set: HashSet<usize> = roots.iter().copied().collect();
    let rest: Vec<usize> = board
        .columns
        .iter()
        .map(|c| c.heading)
        .filter(|h| !selected_set.contains(h))
        .collect();
    if rest.is_empty() {
        return Err(None);
    }
    let idx = target_slot.min(rest.len());
    let add = if let Some(&after_col) = rest.get(idx) {
        Add::Before(after_col)
    } else {
        Add::After(*rest.last().expect("non-empty"))
    };
    map::move_many_to(src, t, &roots, add)
}

/// A drop position on the board: `index` is the insertion index among remaining direct task cards
/// under `parent` (excluding the held card if it comes from there).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub parent: SlotParent,
    pub index: usize,
}

impl Card {
    fn build(t: &Tree, node: usize) -> Card {
        let subtasks = t.nodes[node].children.iter().filter(|&&c| is_task(t, c)).map(|&c| Card::build(t, c)).collect();
        Card { node, subtasks }
    }

    /// Completion state (`true` = done, `false` = todo) of each direct subtask, in note order.
    pub fn subtask_dots(&self, t: &Tree) -> Vec<bool> {
        self.subtasks.iter().map(|c| task_state(t, c.node) == Some(Task::Done)).collect()
    }

    /// Finds `node` anywhere inside this card subtree.
    pub fn find(&self, node: usize) -> Option<&Card> {
        if self.node == node {
            return Some(self);
        }
        for sub in &self.subtasks {
            if let Some(found) = sub.find(node) {
                return Some(found);
            }
        }
        None
    }

    pub fn find_by_id(&self, t: &Tree, id: NodeId) -> Option<&Card> {
        if t.nodes[self.node].id == id {
            return Some(self);
        }
        for sub in &self.subtasks {
            if let Some(found) = sub.find_by_id(t, id) {
                return Some(found);
            }
        }
        None
    }

    fn find_parent(&self, target: usize) -> Option<(SlotParent, usize)> {
        for (idx, sub) in self.subtasks.iter().enumerate() {
            if sub.node == target {
                return Some((SlotParent::Card(self.node), idx));
            }
            if let Some(found) = sub.find_parent(target) {
                return Some(found);
            }
        }
        None
    }

    fn collect_visible(
        &self,
        t: &Tree,
        expanded: &HashSet<NodeId>,
        held: Option<usize>,
        filters: BoardFilters,
        depth: usize,
        out: &mut Vec<(usize, usize)>,
    ) {
        if Some(self.node) == held || !self.matches_filters(t, filters) {
            return;
        }
        out.push((self.node, depth));
        if !self.subtasks.is_empty() && expanded.contains(&t.nodes[self.node].id) {
            for sub in &self.subtasks {
                sub.collect_visible(t, expanded, held, filters, depth + 1, out);
            }
        }
    }

    fn collect_all(&self, out: &mut Vec<usize>) {
        out.push(self.node);
        for sub in &self.subtasks {
            sub.collect_all(out);
        }
    }

    /// First `#tag` appearing in this card's own inline runs (or subtasks), used as its primary
    /// swimlane tag.
    pub fn primary_tag(&self, t: &Tree) -> Option<String> {
        if let map::Body::Runs(runs) = &t.nodes[self.node].body {
            for r in runs {
                if let Some(crate::blocks::Link::Tag(tag)) = &r.link {
                    return Some(tag.clone());
                }
            }
        }
        for sub in &self.subtasks {
            if let Some(tag) = sub.primary_tag(t) {
                return Some(tag);
            }
        }
        None
    }

    /// True when this card or any subtask contains `#tag` (case-insensitive).
    pub fn has_tag(&self, t: &Tree, tag: &str) -> bool {
        if let map::Body::Runs(runs) = &t.nodes[self.node].body
            && runs.iter().any(|r| matches!(&r.link, Some(crate::blocks::Link::Tag(tg)) if tg.eq_ignore_ascii_case(tag)))
        {
            return true;
        }
        self.subtasks.iter().any(|sub| sub.has_tag(t, tag))
    }

    /// True when this card should remain visible under ephemeral board filters (`hide_done`,
    /// solo `tag_filter`, and per-tag visibility toggles `hidden_tags` / `hide_untagged`).
    pub fn matches_filters(&self, t: &Tree, f: BoardFilters) -> bool {
        if f.hide_done && task_state(t, self.node) == Some(Task::Done) {
            return false;
        }
        if let Some(tg) = f.tag_filter {
            return self.has_tag(t, tg);
        }
        match self.primary_tag(t) {
            Some(pt) => {
                if f.hidden_tags.is_some_and(|set| set.contains(&pt.to_ascii_lowercase())) {
                    return false;
                }
            }
            None => {
                if f.hide_untagged {
                    return false;
                }
            }
        }
        true
    }
}

impl Column {
    /// Stable key id for this column (its heading's `NodeId`).
    pub fn key_id(&self, t: &Tree) -> u64 {
        t.nodes[self.heading].id
    }

    /// Visible cards `(node_idx, depth)` in visual preorder, respecting `expanded` and omitting
    /// `held` (and its subtree).
    pub fn visible_cards(&self, t: &Tree, expanded: &HashSet<NodeId>, held: Option<usize>) -> Vec<(usize, usize)> {
        self.visible_cards_filtered(t, expanded, held, BoardFilters::default())
    }

    /// Visible cards `(node_idx, depth)` respecting ephemeral board filters.
    pub fn visible_cards_filtered(
        &self,
        t: &Tree,
        expanded: &HashSet<NodeId>,
        held: Option<usize>,
        filters: BoardFilters,
    ) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for card in &self.cards {
            card.collect_visible(t, expanded, held, filters, 0, &mut out);
        }
        out
    }

    /// Visible cards `(node_idx, depth)` ordered by cross-board swimlanes.
    pub fn visible_cards_in_lanes(
        &self,
        t: &Tree,
        expanded: &HashSet<NodeId>,
        held: Option<usize>,
        filters: BoardFilters,
        lanes: &[Swimlane],
    ) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for lane in lanes {
            for card in &self.cards {
                if lane.matches_card(t, card) {
                    card.collect_visible(t, expanded, held, filters, 0, &mut out);
                }
            }
        }
        out
    }

    /// Top-level cards matching the active ephemeral board filters.
    pub fn filtered_cards<'a>(&'a self, t: &Tree, filters: BoardFilters) -> Vec<&'a Card> {
        self.cards.iter().filter(|c| c.matches_filters(t, filters)).collect()
    }

    /// Every task card in this column (including folded subtasks), in note order.
    pub fn all_cards(&self) -> Vec<usize> {
        let mut out = Vec::new();
        for card in &self.cards {
            card.collect_all(&mut out);
        }
        out
    }

    /// `(done_count, total_count)` of top-level task cards in this column.
    pub fn stats(&self, t: &Tree) -> (usize, usize) {
        let done = self
            .cards
            .iter()
            .filter(|card| task_state(t, card.node) == Some(Task::Done))
            .count();
        (done, self.cards.len())
    }
}

impl Board {
    /// Whether the board has any heading columns.
    pub fn has_headings(&self) -> bool {
        !self.columns.is_empty()
    }

    /// Cross-board horizontal swimlanes ordered by `tag_order` (with any remaining visible primary
    /// tags appended in first-appearance order), followed by an `Untagged` lane when any visible
    /// card carries no tag.
    pub fn swimlanes(&self, t: &Tree, filters: BoardFilters, tag_order: &[String]) -> Vec<Swimlane> {
        let mut present: HashMap<String, String> = HashMap::new();
        let mut note_order: Vec<String> = Vec::new();
        let mut has_untagged = false;
        for col in &self.columns {
            for card in &col.cards {
                if !card.matches_filters(t, filters) {
                    continue;
                }
                match card.primary_tag(t) {
                    Some(tg) => {
                        let key = tg.to_ascii_lowercase();
                        if !present.contains_key(&key) {
                            present.insert(key.clone(), tg);
                            note_order.push(key);
                        }
                    }
                    None => has_untagged = true,
                }
            }
        }
        let mut lanes: Vec<Swimlane> = Vec::new();
        for want in tag_order {
            if let Some(orig) = present.remove(&want.to_ascii_lowercase()) {
                lanes.push(Swimlane { tag: Some(orig) });
            }
        }
        for key in note_order {
            if let Some(orig) = present.remove(&key) {
                lanes.push(Swimlane { tag: Some(orig) });
            }
        }
        if has_untagged {
            lanes.push(Swimlane { tag: None });
        }
        lanes
    }

    /// True when any top-level card across all columns has no `#tag`.
    pub fn has_untagged(&self, t: &Tree) -> bool {
        self.columns.iter().any(|col| col.cards.iter().any(|c| c.primary_tag(t).is_none()))
    }

    /// Count of top-level cards whose primary tag matches `tag` (`None` = untagged), respecting
    /// `hide_done`.
    pub fn tag_card_count(&self, t: &Tree, tag: Option<&str>, hide_done: bool) -> usize {
        self.columns
            .iter()
            .flat_map(|col| col.cards.iter())
            .filter(|card| {
                if hide_done && task_state(t, card.node) == Some(Task::Done) {
                    return false;
                }
                match (tag, card.primary_tag(t)) {
                    (Some(want), Some(got)) => got.eq_ignore_ascii_case(want),
                    (None, None) => true,
                    _ => false,
                }
            })
            .count()
    }

    /// `(done_count, total_count)` of top-level task cards across all columns.
    pub fn stats(&self, t: &Tree) -> (usize, usize) {
        self.columns.iter().fold((0usize, 0usize), |(done, total), col| {
            let (d, n) = col.stats(t);
            (done + d, total + n)
        })
    }

    /// All unique `#tag` names appearing anywhere across board cards (including subtasks), paired
    /// with their card count and sorted by descending count then ascending name.
    pub fn all_board_tags(&self, t: &Tree) -> Vec<(String, usize)> {
        fn walk(card: &Card, t: &Tree, counts: &mut HashMap<String, (String, usize)>) {
            for tg in card_tags(t, card.node) {
                let low = tg.to_ascii_lowercase();
                counts
                    .entry(low)
                    .and_modify(|e| e.1 += 1)
                    .or_insert((tg, 1));
            }
            for sub in &card.subtasks {
                walk(sub, t, counts);
            }
        }
        let mut counts: HashMap<String, (String, usize)> = HashMap::new();
        for col in &self.columns {
            for card in &col.cards {
                walk(card, t, &mut counts);
            }
        }
        let mut out: Vec<(String, usize)> = counts.into_values().collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase())));
        out
    }

    /// All unique primary `#tag` names appearing across top-level board cards in note order
    /// (case-insensitive dedup). Each primary tag owns one horizontal swimlane.
    pub fn primary_tags(&self, t: &Tree) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for col in &self.columns {
            for card in &col.cards {
                if let Some(tg) = card.primary_tag(t)
                    && seen.insert(tg.to_ascii_lowercase())
                {
                    out.push(tg);
                }
            }
        }
        out
    }

    /// Finds the `Card` for tree node `i` anywhere on the board (top-level or subtask).
    pub fn card(&self, i: usize) -> Option<&Card> {
        self.columns.iter().find_map(|col| col.cards.iter().find_map(|c| c.find(i)))
    }

    /// Finds the column index that contains card `i` (top-level or subtask).
    pub fn find_card_column(&self, i: usize) -> Option<usize> {
        self.columns.iter().position(|col| col.cards.iter().any(|c| c.find(i).is_some()))
    }

    /// Finds the direct `(SlotParent, index)` owning card `i`.
    pub fn find_card_slot(&self, i: usize) -> Option<(SlotParent, usize)> {
        for (ci, col) in self.columns.iter().enumerate() {
            for (ki, card) in col.cards.iter().enumerate() {
                if card.node == i {
                    return Some((SlotParent::Column(ci), ki));
                }
                if let Some(found) = card.find_parent(i) {
                    return Some(found);
                }
            }
        }
        None
    }

    /// Finds which column has heading node `h`.
    pub fn find_column(&self, h: usize) -> Option<usize> {
        self.columns.iter().position(|c| c.heading == h)
    }

    /// Direct task cards under `parent`, excluding `held` if present.
    pub fn rest(&self, parent: SlotParent, held: Option<usize>) -> Vec<usize> {
        let slice = match parent {
            SlotParent::Column(ci) => self.columns.get(ci).map(|c| c.cards.as_slice()),
            SlotParent::Card(node) => self.card(node).map(|c| c.subtasks.as_slice()),
        };
        slice
            .unwrap_or(&[])
            .iter()
            .map(|c| c.node)
            .filter(|&n| Some(n) != held)
            .collect()
    }

    /// Tree node index of `parent`'s owning node (the column heading or parent task card).
    pub fn parent_node(&self, parent: SlotParent) -> Option<usize> {
        match parent {
            SlotParent::Column(ci) => self.columns.get(ci).map(|c| c.heading),
            SlotParent::Card(node) => self.card(node).map(|c| c.node),
        }
    }
}

/// Builds the task-only kanban board from `t`:
/// - When the root is a single `H1` heading, it becomes `Board::header` (displayed above the canvas).
/// - Root's heading children become columns in note order. When `Board::header` is present and the
///   root has any `H2` children, headings appearing before the first `H2` belong to the collapsible
///   header preamble rather than becoming columns.
/// - Each column's direct task-item children become cards, with direct child tasks nested
///   recursively as `Card::subtasks`.
/// - Non-heading root blocks, non-task children, subheadings, and `Footnotes` are excluded.
pub fn build(t: &Tree) -> Board {
    let header = matches!(t.root().kind, NodeKind::Heading { level: 1, .. }).then_some(ROOT);
    let first_h2 = header.and_then(|_| {
        t.root()
            .children
            .iter()
            .position(|&c| matches!(t.nodes[c].kind, NodeKind::Heading { level: 2, .. }))
    });
    let mut columns = Vec::new();
    for (idx, &c) in t.root().children.iter().enumerate() {
        if first_h2.is_some_and(|start| idx < start) {
            continue;
        }
        if matches!(t.nodes[c].kind, NodeKind::Heading { .. }) {
            let cards = t.nodes[c]
                .children
                .iter()
                .copied()
                .filter(|&k| is_task(t, k))
                .map(|k| Card::build(t, k))
                .collect();
            columns.push(Column { heading: c, cards });
        }
    }
    Board { header, columns }
}

/// Returns `(h1_block_index, preamble_blocks)` for a board with a root `H1` header: all Markdown
/// blocks strictly between the `H1` and the closest `H2` (or first column heading when there is no
/// `H2`), excluding `FrontMatter` and `Footnotes`.
pub fn header_preamble(doc: &Doc, t: &Tree, board: &Board) -> Option<(usize, Vec<crate::blocks::Block>)> {
    let h = board.header?;
    let h1_line = t.nodes[h].own.start;
    let h1_idx = doc
        .blocks
        .iter()
        .position(|bl| bl.lines.start == h1_line && matches!(bl.kind, Kind::Heading { level: 1, .. }))?;
    let stop_line = board
        .columns
        .first()
        .map(|col| t.nodes[col.heading].own.start);
    let end_idx = doc
        .blocks
        .iter()
        .enumerate()
        .skip(h1_idx + 1)
        .find(|(_, bl)| {
            matches!(bl.kind, Kind::Heading { level: 2, .. })
                || stop_line.is_some_and(|line| bl.lines.start >= line)
        })
        .map_or(doc.blocks.len(), |(i, _)| i);
    let preamble: Vec<_> = doc.blocks[h1_idx + 1..end_idx]
        .iter()
        .filter(|bl| !matches!(bl.kind, Kind::FrontMatter { .. } | Kind::Footnotes { .. }))
        .cloned()
        .collect();
    Some((h1_idx, preamble))
}

/// Maps `slot` on `board` for held task card `held` to a `map::Add` and checks `map::zone`.
pub fn slot_add(board: &Board, t: &Tree, held: usize, slot: Slot) -> Result<Add, Refused> {
    let parent_node = board.parent_node(slot.parent).ok_or(None)?;
    let rest = board.rest(slot.parent, Some(held));
    let idx = slot.index.min(rest.len());
    let add = if idx < rest.len() {
        Add::Before(rest[idx])
    } else if let Some(&last) = rest.last() {
        Add::After(last)
    } else {
        // Empty task list in this column/card: append as child, or before the first subheading
        // if a heading column has subheadings under it.
        let child_add = Add::Child(parent_node);
        if map::zone(t, held, child_add).is_ok() {
            return Ok(child_add);
        }
        if let SlotParent::Column(_) = slot.parent
            && let Some(&first_head) = t.nodes[parent_node].children.iter().find(|&&k| is_heading(t, k))
        {
            let before_head = Add::Before(first_head);
            map::zone(t, held, before_head)?;
            return Ok(before_head);
        }
        map::zone(t, held, child_add)?;
        return Ok(child_add);
    };
    map::zone(t, held, add)?;
    Ok(add)
}

/// Nearest slot under `slot.parent` that `slot_add` allows for `held`, or `None` if disallowed.
pub fn nearest_allowed(board: &Board, t: &Tree, held: usize, slot: Slot) -> Option<Slot> {
    board.parent_node(slot.parent)?;
    let len = board.rest(slot.parent, Some(held)).len();
    let want = slot.index.min(len);
    if slot_add(board, t, held, Slot { parent: slot.parent, index: want }).is_ok() {
        return Some(Slot { parent: slot.parent, index: want });
    }
    for d in 1..=len {
        if let Some(lo) = want.checked_sub(d)
            && slot_add(board, t, held, Slot { parent: slot.parent, index: lo }).is_ok()
        {
            return Some(Slot { parent: slot.parent, index: lo });
        }
        let hi = want + d;
        if hi <= len && slot_add(board, t, held, Slot { parent: slot.parent, index: hi }).is_ok() {
            return Some(Slot { parent: slot.parent, index: hi });
        }
    }
    None
}

/// Refusal reason when `nearest_allowed` returns `None` for `slot.parent`.
pub fn slot_refusal(board: &Board, t: &Tree, held: usize, slot: Slot) -> Option<&'static str> {
    slot_add(board, t, held, slot).err().flatten()
}

/// True when dropping `held` at `slot` leaves it in the exact place it came from.
pub fn is_same_slot(board: &Board, held: usize, slot: Slot) -> bool {
    let Some((parent, idx)) = board.find_card_slot(held) else { return false };
    parent == slot.parent && idx == slot.index
}

/// Maps moving column heading `held` to target index `target_col` among the remaining heading
/// columns.
pub fn column_add(board: &Board, t: &Tree, held: usize, target_col: usize) -> Result<Add, Refused> {
    let heads: Vec<usize> = board.columns.iter().map(|c| c.heading).filter(|&h| h != held).collect();
    if heads.is_empty() {
        return Err(None);
    }
    let idx = target_col.min(heads.len());
    let add = if idx < heads.len() { Add::Before(heads[idx]) } else { Add::After(*heads.last().unwrap()) };
    map::zone(t, held, add)?;
    Ok(add)
}

/// True when dropping column heading `held` at `target_col` leaves it in place.
pub fn is_same_column_slot(board: &Board, held: usize, target_col: usize) -> bool {
    board.find_column(held) == Some(target_col)
}

/// True when every card ancestor of task card `i` is expanded in `expanded` (so `i` is visible
/// on the board right now).
pub fn is_card_visible(t: &Tree, board: &Board, expanded: &HashSet<NodeId>, i: usize) -> bool {
    if board.card(i).is_none() {
        return false;
    }
    let mut cur = i;
    while let Some(p) = t.nodes[cur].parent {
        if board.find_column(p).is_some() {
            return true;
        }
        if !expanded.contains(&t.nodes[p].id) {
            return false;
        }
        cur = p;
    }
    false
}

/// Resolves any tree node `i` to the deepest visible board item (card or column heading) that owns
/// it, respecting `expanded` for subtasks.
pub fn item_of(t: &Tree, board: &Board, expanded: &HashSet<NodeId>, i: usize) -> Option<usize> {
    let mut cur = i;
    loop {
        if cur == ROOT || matches!(t.nodes[cur].kind, NodeKind::Footnotes | NodeKind::Footnote { .. }) {
            return None;
        }
        if board.find_column(cur).is_some() {
            return Some(cur);
        }
        if is_card_visible(t, board, expanded, cur) {
            return Some(cur);
        }
        cur = t.nodes[cur].parent?;
    }
}

/// Ancestor card `NodeId`s that must be expanded so task card `i` becomes visible (outermost first).
pub fn ancestors_to_expand(t: &Tree, board: &Board, i: usize) -> Vec<NodeId> {
    if board.card(i).is_none() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut cur = i;
    while let Some(p) = t.nodes[cur].parent {
        if board.find_column(p).is_some() {
            break;
        }
        if board.card(p).is_some() {
            out.push(t.nodes[p].id);
        }
        cur = p;
    }
    out.reverse();
    out
}

/// First selectable board item: the first column's first top-level card, else its heading.
pub fn default_selection(board: &Board) -> Option<usize> {
    let col = board.columns.first()?;
    Some(col.cards.first().map_or(col.heading, |c| c.node))
}

/// Computes the `map::Splice` that inserts a brand-new task block `raw` (single or multi-line)
/// into the column headed by `col_heading`: immediately after the column's last task card when
/// it has cards, or under the column heading (preserving clean blank-line separation) when empty.
pub fn new_task_splice(src: &str, t: &Tree, col_heading: usize, raw: &str) -> Option<map::Splice> {
    let board = build(t);
    let col = board.columns.iter().find(|c| c.heading == col_heading)?;
    let raw_lines: Vec<String> = raw.split('\n').map(str::to_string).collect();
    if let Some(last) = col.cards.last() {
        let at = t.nodes[last.node].span.end;
        return Some(map::Splice { lines: at..at, with: raw_lines, focus: Some(at), moved: None });
    }
    let src_lines: Vec<&str> = src.lines().collect();
    let mut at = t.nodes[col.heading].own.end;
    let mut with = Vec::with_capacity(raw_lines.len() + 2);
    let focus;
    if at < src_lines.len() && src_lines[at].trim().is_empty() {
        at += 1;
        focus = at;
        with.extend(raw_lines);
        if at < src_lines.len() && !src_lines[at].trim().is_empty() {
            with.push(String::new());
        }
    } else {
        with.push(String::new());
        focus = at + 1;
        with.extend(raw_lines);
        if at < src_lines.len() {
            with.push(String::new());
        }
    }
    Some(map::Splice { lines: at..at, with, focus: Some(focus), moved: None })
}

/// Computes the `map::Splice` that appends a new `## <Title>` column section at the end of the
/// board (before any trailing footnotes block, preserving clean single-blank-line separation and
/// any trailing newline). Returns `None` when `title` is empty or whitespace-only.
pub fn new_column_splice(src: &str, t: &Tree, title: &str) -> Option<map::Splice> {
    let single_line = title.replace(['\r', '\n'], " ");
    let clean = single_line.trim();
    if clean.is_empty() {
        return None;
    }
    let board = build(t);
    let raw_lines: Vec<&str> = src.split('\n').collect();
    let content_len = if src.ends_with('\n') {
        raw_lines.len().saturating_sub(1)
    } else {
        raw_lines.len()
    };
    let mut at = if let Some(last) = board.columns.last() {
        t.nodes[last.heading].span.end.min(content_len)
    } else if let Some(&fn_idx) = t
        .root()
        .children
        .iter()
        .find(|&&c| matches!(t.nodes[c].kind, NodeKind::Footnotes))
    {
        t.nodes[fn_idx].span.start.min(content_len)
    } else {
        content_len
    };
    while at > 0 && raw_lines[at - 1].trim().is_empty() {
        at -= 1;
    }
    let mut end = at;
    while end < content_len && raw_lines[end].trim().is_empty() {
        end += 1;
    }
    let mut with = Vec::with_capacity(3);
    if at > 0 {
        with.push(String::new());
    }
    let focus = at + with.len();
    with.push(format!("## {clean}"));
    if end < content_len {
        with.push(String::new());
    }
    Some(map::Splice { lines: at..end, with, focus: Some(focus), moved: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc_and_tree(src: &str) -> (Doc, Tree) {
        let doc = crate::blocks::build(src);
        let t = map::build(&doc, src, "Board.md");
        (doc, t)
    }

    #[test]
    fn kanban_metadata_gate() {
        let cases = [
            ("---\nkanban-plugin: board\n---\n\n## Todo\n\n- [ ] One\n", true),
            ("---\nkanban-plugin: basic\n...\n\n## Todo\n", true),
            ("\u{feff}---\nKANBAN-PLUGIN: list\n---\n\n## Todo\n", true),
            ("kanban-plugin: board\ntitle: Bare\n\n## Todo\n", true),
            ("---\ntitle: Regular\n---\n\n## Todo\n\n- [ ] One\n", false),
            ("## Todo\n\n- [ ] One\n", false),
            ("---\nkanban-plugin: false\n---\n\n## Todo\n", false),
            ("---\nkanban-plugin: no\n---\n\n## Todo\n", false),
            ("---\nkanban-plugin: off\n---\n\n## Todo\n", false),
        ];
        for (src, expected) in cases {
            let (doc, _) = doc_and_tree(src);
            assert_eq!(is_kanban(&doc), expected, "is_kanban mismatch for {src:?}");
            assert_eq!(is_kanban_text(src), expected, "is_kanban_text mismatch for {src:?}");
        }
    }

    #[test]
    fn builds_task_cards_only_with_recursive_subtasks_and_dots() {
        let src = "---\nkanban-plugin: board\n---\n\nLoose para\n\n## Todo\n\nIntro text\n\n- Plain bullet\n- [ ] Parent\n\n  Notes under parent\n\n  - [x] Done sub\n  - [ ] Todo sub\n    - [x] Deep done\n- [x] Second\n\n### Subheading\n\n- [ ] Hidden under subheading\n\n## Done\n\n[^1]: Footnote\n";
        let (_, t) = doc_and_tree(src);
        let b = build(&t);
        assert_eq!(b.columns.len(), 2);
        assert_eq!(b.columns[0].cards.len(), 2);
        assert_eq!(b.columns[1].cards.len(), 0);

        let parent = &b.columns[0].cards[0];
        assert_eq!(card_face(&t, parent).body.first().map(|r| r.t.as_str()), Some("Notes under parent"), "the paragraph under the task is its body");
        assert_eq!(parent.subtasks.len(), 2);
        assert_eq!(parent.subtask_dots(&t), vec![true, false]);

        let nested = &parent.subtasks[1];
        assert_eq!(nested.subtasks.len(), 1);
        assert_eq!(nested.subtask_dots(&t), vec![true]);
        let face = card_face(&t, nested);
        assert!(face.body.is_empty() && face.marks.is_empty(), "a task with only subtasks has no body and no marks");

        let rich_src = "---\nkanban-plugin: board\n---\n\n## Todo\n\n- [ ] Card with markdown body\n\n  First paragraph.\n\n  Second paragraph.\n\n  - Plain bullet inside card\n";
        let (_, rich_t) = doc_and_tree(rich_src);
        let rich_b = build(&rich_t);
        let rich_face = card_face(&rich_t, &rich_b.columns[0].cards[0]);
        assert!(rich_face.marks.is_empty(), "extra prose and plain lists emit no document icon mark: {:?}", rich_face.marks);

        // Visible cards respect expanded set.
        let empty = HashSet::new();
        assert_eq!(b.columns[0].visible_cards(&t, &empty, None).len(), 2);
        let mut exp = HashSet::new();
        exp.insert(t.nodes[parent.node].id);
        let vis = b.columns[0].visible_cards(&t, &exp, None);
        assert_eq!(vis.len(), 4);
        assert_eq!(vis[0], (parent.node, 0));
        assert_eq!(vis[1], (parent.subtasks[0].node, 1));
        assert_eq!(vis[2], (parent.subtasks[1].node, 1));
        assert_eq!(vis[3], (b.columns[0].cards[1].node, 0));
    }

    #[test]
    fn subcard_slot_and_column_with_subheading_allowed() {
        let src = "---\nkanban-plugin: board\n---\n\n## Todo\n\n- [ ] Parent\n  - [ ] Sub A\n  - [x] Sub B\n- [ ] Other\n\n## Done\n\n### Archive\n\n- [x] Old\n";
        let (_, t) = doc_and_tree(src);
        let b = build(&t);
        let parent = b.columns[0].cards[0].node;
        let sub_a = b.columns[0].cards[0].subtasks[0].node;
        let other = b.columns[0].cards[1].node;

        // Reorder Sub A after Sub B inside Parent.
        let add = slot_add(&b, &t, sub_a, Slot { parent: SlotParent::Card(parent), index: 1 });
        assert!(add.is_ok(), "reorder subtask inside parent: {add:?}");

        // Cannot drop Parent into its own subtask list (cycle).
        let self_nest = slot_add(&b, &t, parent, Slot { parent: SlotParent::Card(parent), index: 0 });
        assert!(self_nest.is_err(), "parent cannot drop into itself");

        // Drop Other into Done (which has no direct tasks, only a subheading).
        let into_done = slot_add(&b, &t, other, Slot { parent: SlotParent::Column(1), index: 0 });
        assert!(into_done.is_ok(), "drop task into heading column with subheading: {into_done:?}");
    }

    #[test]
    fn new_task_splice_appends_to_populated_and_empty_columns() {
        let apply = |src: &str, s: &map::Splice| -> String {
            let mut lines: Vec<String> = src.lines().map(str::to_string).collect();
            lines.splice(s.lines.clone(), s.with.iter().cloned());
            lines.join("\n") + "\n"
        };
        let src = "---\nkanban-plugin: board\n---\n\n## Todo\n\n- [ ] First\n\n## Doing\n\n## Done\n";
        let (_, t) = doc_and_tree(src);
        let b = build(&t);

        let s0 = new_task_splice(src, &t, b.columns[0].heading, "- [ ] Second\n  Notes").unwrap();
        let out0 = apply(src, &s0);
        assert!(out0.contains("- [ ] First\n- [ ] Second\n  Notes\n\n## Doing"), "populated col:\n{out0}");

        let s1 = new_task_splice(src, &t, b.columns[1].heading, "- [ ] Active").unwrap();
        let out1 = apply(src, &s1);
        assert!(out1.contains("## Doing\n\n- [ ] Active\n\n## Done"), "empty middle col:\n{out1}");

        let s2 = new_task_splice(src, &t, b.columns[2].heading, "- [ ] Shipped").unwrap();
        let out2 = apply(src, &s2);
        assert!(out2.ends_with("## Done\n\n- [ ] Shipped\n"), "empty tail col:\n{out2}");
    }

    #[test]
    fn new_column_splice_appends_heading_cleanly_across_board_shapes() {
        // Empty or whitespace title is refused without editing.
        let base = "---\nkanban-plugin: board\n---\n\n## Todo\n\n- [ ] One\n";
        let (_, t) = doc_and_tree(base);
        assert!(new_column_splice(base, &t, "").is_none());
        assert!(new_column_splice(base, &t, "   \n\t ").is_none());

        // Standard board with trailing newline.
        let s = new_column_splice(base, &t, " Review ").unwrap();
        let out = s.apply(base);
        assert_eq!(out, "---\nkanban-plugin: board\n---\n\n## Todo\n\n- [ ] One\n\n## Review\n");
        let (_, new_t) = doc_and_tree(&out);
        let at = new_t.at_line(s.focus.unwrap());
        assert_eq!(new_t.nodes[at].label, "Review");

        // Board without trailing newline.
        let no_nl = "---\nkanban-plugin: board\n---\n\n## Todo\n\n- [ ] One";
        let (_, t2) = doc_and_tree(no_nl);
        let s2 = new_column_splice(no_nl, &t2, "Done").unwrap();
        assert_eq!(s2.apply(no_nl), "---\nkanban-plugin: board\n---\n\n## Todo\n\n- [ ] One\n\n## Done");

        // Board with trailing blank lines collapses to one separator line.
        let trailing = "---\nkanban-plugin: board\n---\n\n## Todo\n\n\n";
        let (_, t3) = doc_and_tree(trailing);
        let s3 = new_column_splice(trailing, &t3, "Doing").unwrap();
        assert_eq!(s3.apply(trailing), "---\nkanban-plugin: board\n---\n\n## Todo\n\n## Doing\n");

        // Board with footnotes keeps footnotes at the bottom.
        let with_fn = "---\nkanban-plugin: board\n---\n\n## Todo\n\n- [ ] Note[^1]\n\n[^1]: Footnote\n";
        let (_, t4) = doc_and_tree(with_fn);
        let s4 = new_column_splice(with_fn, &t4, "Review").unwrap();
        assert_eq!(
            s4.apply(with_fn),
            "---\nkanban-plugin: board\n---\n\n## Todo\n\n- [ ] Note[^1]\n\n## Review\n\n[^1]: Footnote\n"
        );

        // Empty board (no headings yet, H1 + preamble).
        let empty = "---\nkanban-plugin: board\n---\n\n# Scratchpad\n\nLoose note.\n";
        let (_, t5) = doc_and_tree(empty);
        let s5 = new_column_splice(empty, &t5, "Backlog").unwrap();
        assert_eq!(
            s5.apply(empty),
            "---\nkanban-plugin: board\n---\n\n# Scratchpad\n\nLoose note.\n\n## Backlog\n"
        );
    }

    #[test]
    fn swimlanes_group_by_primary_tag_and_retag_line_updates_tags() {
        let src = "---\nkanban-plugin: board\n---\n\n## Todo\n\n- [ ] Alpha #ui #polish\n- [ ] Plain task\n\n## Doing\n\n- [ ] Beta #ux\n- [ ] Gamma #UI\n";
        let (_, t) = doc_and_tree(src);
        let b = build(&t);
        let lanes = b.swimlanes(&t, BoardFilters::default(), &[]);
        let labels: Vec<String> = lanes.iter().map(Swimlane::title).collect();
        assert_eq!(labels, vec!["#ui", "#ux", "Untagged"]);
        assert!(lanes[0].matches_card(&t, &b.columns[0].cards[0]));
        assert!(lanes[0].matches_card(&t, &b.columns[1].cards[1]));
        assert!(lanes[2].matches_card(&t, &b.columns[0].cards[1]));

        // Explicit tag_order pins swimlane order regardless of note appearance order.
        let ordered = b.swimlanes(&t, BoardFilters::default(), &["ux".into(), "ui".into()]);
        let ordered_labels: Vec<String> = ordered.iter().map(Swimlane::title).collect();
        assert_eq!(ordered_labels, vec!["#ux", "#ui", "Untagged"]);

        // Hidden tags omit both cards and swimlanes.
        let hidden: HashSet<String> = ["ui".to_string()].into_iter().collect();
        let filt = BoardFilters { hidden_tags: Some(&hidden), ..BoardFilters::default() };
        let filtered_lanes = b.swimlanes(&t, filt, &["ui".into(), "ux".into()]);
        let filtered_labels: Vec<String> = filtered_lanes.iter().map(Swimlane::title).collect();
        assert_eq!(filtered_labels, vec!["#ux", "Untagged"]);

        assert_eq!(retag_line("- [ ] Alpha #ui #polish", Some("ui"), Some("ux")), "- [ ] Alpha #ux #polish");
        assert_eq!(retag_line("- [ ] Alpha #ui", Some("ui"), None), "- [ ] Alpha");
        assert_eq!(retag_line("- [ ] Plain task", None, Some("ui")), "- [ ] Plain task #ui");
    }

    #[test]
    fn split_card_edge_tags_strips_leading_and_trailing_but_keeps_middle_tags() {
        let src = "---\nkanban-plugin: board\n---\n\n## Todo\n\n- [ ] #ui #bug Fix #middle shadow #night #UI\n- [ ] #onlytag\n- [ ] Keep #mid inside sentence\n";
        let (_, t) = doc_and_tree(src);
        let b = build(&t);
        let runs_of = |idx: usize| match &t.nodes[b.columns[0].cards[idx].node].body {
            map::Body::Runs(r) => r.clone(),
            _ => panic!("expected runs"),
        };

        let (mid0, tags0) = split_card_edge_tags(&runs_of(0));
        let text0: String = mid0.iter().map(|r| r.t.as_str()).collect();
        assert_eq!(text0, "Fix #middle shadow");
        assert_eq!(tags0, vec!["ui", "bug", "night"]);

        // Tag-only task stays intact in card text with empty footer.
        let (mid1, tags1) = split_card_edge_tags(&runs_of(1));
        let text1: String = mid1.iter().map(|r| r.t.as_str()).collect();
        assert_eq!(text1, "#onlytag");
        assert!(tags1.is_empty());

        // Mid-sentence tag stays inline with no footer.
        let (mid2, tags2) = split_card_edge_tags(&runs_of(2));
        let text2: String = mid2.iter().map(|r| r.t.as_str()).collect();
        assert_eq!(text2, "Keep #mid inside sentence");
        assert!(tags2.is_empty());
    }

    #[test]
    fn layout_of_and_layout_splice_round_trip_fenced_bare_bom_crlf_and_duplicates() {
        let base = "---\nkanban-plugin: board\ntitle: Roadmap\n---\n\n## Todo\n- [ ] Alpha\n";
        assert_eq!(layout_of(base), Layout::Columns);
        assert_eq!(layout_splice(base, Layout::Columns), Err(None));

        let to_dither = layout_splice(base, Layout::Dither).unwrap().apply(base);
        assert_eq!(
            to_dither,
            "---\nkanban-plugin: board\nkanban-layout: dither\ntitle: Roadmap\n---\n\n## Todo\n- [ ] Alpha\n"
        );
        assert_eq!(layout_of(&to_dither), Layout::Dither);
        assert_eq!(layout_splice(&to_dither, Layout::Dither), Err(None));

        let to_amoeba = layout_splice(&to_dither, Layout::Amoeba).unwrap().apply(&to_dither);
        assert_eq!(
            to_amoeba,
            "---\nkanban-plugin: board\nkanban-layout: amoeba\ntitle: Roadmap\n---\n\n## Todo\n- [ ] Alpha\n"
        );
        assert_eq!(layout_of(&to_amoeba), Layout::Amoeba);

        let back = layout_splice(&to_amoeba, Layout::Columns).unwrap().apply(&to_amoeba);
        assert_eq!(back, base);

        let dup = "---\nkanban-plugin: board\nKanban-Layout: DITHER\ntitle: X\nkanban-layout: amoeba\n---\n\n## Todo\n";
        assert_eq!(layout_of(dup), Layout::Dither);
        let dedup = layout_splice(dup, Layout::Amoeba).unwrap().apply(dup);
        assert_eq!(dedup, "---\nkanban-plugin: board\nkanban-layout: amoeba\ntitle: X\n---\n\n## Todo\n");
        let cleared = layout_splice(dup, Layout::Columns).unwrap().apply(dup);
        assert_eq!(cleared, "---\nkanban-plugin: board\ntitle: X\n---\n\n## Todo\n");

        let crlf = "\u{feff}---\r\nkanban-plugin: board\r\n---\r\n\r\n## Todo\r\n";
        let crlf_dither = layout_splice(crlf, Layout::Dither).unwrap().apply(crlf);
        assert_eq!(crlf_dither, "\u{feff}---\r\nkanban-plugin: board\r\nkanban-layout: dither\r\n---\r\n\r\n## Todo\r\n");
        assert_eq!(layout_of(&crlf_dither), Layout::Dither);
        let crlf_back = layout_splice(&crlf_dither, Layout::Columns).unwrap().apply(&crlf_dither);
        assert_eq!(crlf_back, crlf);

        let bare = "kanban-plugin: board\ntitle: Bare\n\n## Todo\n";
        let bare_dither = layout_splice(bare, Layout::Dither).unwrap().apply(bare);
        assert_eq!(bare_dither, "kanban-plugin: board\nkanban-layout: dither\ntitle: Bare\n\n## Todo\n");
        assert_eq!(layout_of(&bare_dither), Layout::Dither);
        let bare_back = layout_splice(&bare_dither, Layout::Columns).unwrap().apply(&bare_dither);
        assert_eq!(bare_back, bare);

        let bare_two = "kanban-plugin: board\nkanban-layout: amoeba\n\n## Todo\n";
        let bare_fenced = layout_splice(bare_two, Layout::Columns).unwrap().apply(bare_two);
        assert_eq!(bare_fenced, "---\nkanban-plugin: board\n---\n\n## Todo\n");
        assert!(is_kanban_text(&bare_fenced));
        assert_eq!(layout_of(&bare_fenced), Layout::Columns);
    }

    #[test]
    fn move_cards_to_slot_in_lane_retags_across_and_within_columns() {
        let src = "---\nkanban-plugin: board\n---\n\n## Raw\n\n- [ ] Alpha #Product\n- [ ] Beta #Product\n\n## Shaped\n\n- [ ] Gamma #Process\n";
        let t = map::build(&crate::blocks::build(src), src, "");
        let b = build(&t);
        let cards = vec![b.columns[0].cards[0].node, b.columns[0].cards[1].node];

        let want = Some("Process".to_string());
        let cross = move_cards_to_slot_in_lane(src, &t, &b, &cards, Slot { parent: SlotParent::Column(1), index: 1 }, Some(&want))
            .unwrap()
            .apply(src);
        assert!(cross.contains("- [ ] Alpha #Process\n- [ ] Beta #Process\n"));
        assert!(!cross.contains("#Product"));

        let same_col = move_cards_to_slot_in_lane(src, &t, &b, &cards, Slot { parent: SlotParent::Column(0), index: 0 }, Some(&want))
            .unwrap()
            .apply(src);
        assert!(same_col.contains("## Raw\n\n- [ ] Alpha #Process\n- [ ] Beta #Process\n"));
    }
}
