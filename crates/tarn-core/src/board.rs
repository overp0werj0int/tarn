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
    Dense,
    Strips,
    Lens,
}

impl Layout {
    pub const ALL: [Layout; 6] = [
        Layout::Columns,
        Layout::Dither,
        Layout::Amoeba,
        Layout::Dense,
        Layout::Strips,
        Layout::Lens,
    ];

    /// Front matter value written under `kanban-layout`.
    pub fn word(self) -> &'static str {
        match self {
            Layout::Columns => "columns",
            Layout::Dither => "dither",
            Layout::Amoeba => "amoeba",
            Layout::Dense => "dense",
            Layout::Strips => "strips",
            Layout::Lens => "lens",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Layout::Columns => "Columns",
            Layout::Dither => "Dither",
            Layout::Amoeba => "Amoeba",
            Layout::Dense => "Dense",
            Layout::Strips => "Strips",
            Layout::Lens => "Lens",
        }
    }

    /// Parses a `kanban-layout` front-matter value case-insensitively.
    pub fn parse(s: &str) -> Option<Layout> {
        let trimmed = s.trim();
        Layout::ALL.into_iter().find(|l| l.word().eq_ignore_ascii_case(trimmed))
    }

    pub fn is_radial(self) -> bool {
        matches!(self, Layout::Dither | Layout::Amoeba)
    }

    pub fn supports_swimlanes(self) -> bool {
        !self.is_radial()
    }

    /// True when this layout renders user-folded columns (rails or collapsed groups).
    /// Radial layouts and Lens manage stage compression themselves and never fold columns.
    pub const fn supports_col_fold(self) -> bool {
        matches!(self, Layout::Columns | Layout::Dense | Layout::Strips)
    }

    /// Spatial navigation topology of this layout.
    pub const fn nav_topology(self) -> NavTopology {
        match self {
            Layout::Columns | Layout::Dense => NavTopology::Columns,
            Layout::Strips => NavTopology::VerticalList,
            Layout::Lens => NavTopology::Spatial2D,
            Layout::Dither | Layout::Amoeba => NavTopology::Radial2D,
        }
    }

    /// True when cards in this layout are arranged in two dimensions.
    pub const fn is_2d(self) -> bool {
        matches!(self.nav_topology(), NavTopology::Spatial2D | NavTopology::Radial2D)
    }
}

/// Spatial navigation topology of a Kanban board layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavTopology {
    /// Horizontal columns of 1D vertical card stacks (Columns, Dense).
    Columns,
    /// Single vertical stream of stacked collapsible groups (Strips).
    VerticalList,
    /// 2D spatial card layout inside a stage, flanked by adjacent stages (Lens).
    Spatial2D,
    /// 2D radial workflow canvas (Dither, Amoeba).
    Radial2D,
}

/// Cardinal direction for 2D spatial cursor movement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavDir {
    Up,
    Down,
    Left,
    Right,
}

/// Laid-out bounding rectangle `[x, y, w, h]` for one navigable board node.
#[derive(Clone, Copy, Debug)]
pub struct NavRect {
    pub node: usize,
    pub rect: [f32; 4],
}

/// Pure 2D spatial cursor movement among laid-out sibling items in one stage/container.
/// - `Left`/`Right`: picks the nearest item strictly to the left/right (separate sub-column),
///   preferring items whose vertical span overlaps the current item, else minimum vertical gap.
/// - `Up`/`Down`: picks the nearest item strictly above/below in the same horizontal sub-column
///   (horizontal span overlap), preferring closest vertical edge/center.
pub fn step_2d(items: &[NavRect], cur_node: usize, dir: NavDir) -> Option<usize> {
    let cur = items.iter().find(|it| it.node == cur_node)?;
    let [cur_l, cur_t, cur_w, cur_h] = cur.rect;
    if cur_w <= 0.0 || cur_h <= 0.0 {
        return None;
    }
    let cur_r = cur_l + cur_w;
    let cur_b = cur_t + cur_h;
    let cur_cx = cur_l + cur_w * 0.5;
    let cur_cy = cur_t + cur_h * 0.5;

    match dir {
        NavDir::Right | NavDir::Left => {
            let mut best: Option<(usize, u8, f32, f32)> = None;
            for cand in items {
                if cand.node == cur_node {
                    continue;
                }
                let [cand_l, cand_t, cand_w, cand_h] = cand.rect;
                if cand_w <= 0.0 || cand_h <= 0.0 {
                    continue;
                }
                let cand_r = cand_l + cand_w;
                let cand_b = cand_t + cand_h;
                let cand_cx = cand_l + cand_w * 0.5;
                let cand_cy = cand_t + cand_h * 0.5;
                let h_overlap = (cur_r.min(cand_r) - cur_l.max(cand_l)).max(0.0);
                let min_w = cur_w.min(cand_w);
                let in_dir = match dir {
                    NavDir::Right => {
                        cand_l >= cur_r - 4.0 || (cand_cx > cur_cx + 8.0 && h_overlap < 0.25 * min_w)
                    }
                    NavDir::Left => {
                        cand_r <= cur_l + 4.0 || (cand_cx < cur_cx - 8.0 && h_overlap < 0.25 * min_w)
                    }
                    _ => false,
                };
                if !in_dir {
                    continue;
                }
                let v_overlaps = cand_t < cur_b && cand_b > cur_t;
                let band = if v_overlaps { 0u8 } else { 1u8 };
                let v_dist = if v_overlaps {
                    (cand_cy - cur_cy).abs()
                } else if cand_t >= cur_b {
                    cand_t - cur_b
                } else {
                    cur_t - cand_b
                };
                let h_dist = match dir {
                    NavDir::Right => (cand_cx - cur_cx).max(0.0),
                    NavDir::Left => (cur_cx - cand_cx).max(0.0),
                    _ => 0.0,
                };
                let better = match best {
                    None => true,
                    Some((_, b_band, b_v, b_h)) => {
                        band.cmp(&b_band)
                            .then_with(|| v_dist.total_cmp(&b_v))
                            .then_with(|| h_dist.total_cmp(&b_h))
                            .is_lt()
                    }
                };
                if better {
                    best = Some((cand.node, band, v_dist, h_dist));
                }
            }
            best.map(|(node, _, _, _)| node)
        }
        NavDir::Down | NavDir::Up => {
            let mut best: Option<(usize, f32, f32)> = None;
            for cand in items {
                if cand.node == cur_node {
                    continue;
                }
                let [cand_l, cand_t, cand_w, cand_h] = cand.rect;
                if cand_w <= 0.0 || cand_h <= 0.0 {
                    continue;
                }
                let cand_r = cand_l + cand_w;
                let cand_cx = cand_l + cand_w * 0.5;
                if !(cand_l < cur_r - 2.0 && cand_r > cur_l + 2.0) {
                    continue;
                }
                let dy = match dir {
                    NavDir::Down if cand_t > cur_t + 2.0 => cand_t - cur_t,
                    NavDir::Up if cand_t < cur_t - 2.0 => cur_t - cand_t,
                    _ => continue,
                };
                let dx = (cand_cx - cur_cx).abs();
                let better = match best {
                    None => true,
                    Some((_, b_dy, b_dx)) => dy.total_cmp(&b_dy).then_with(|| dx.total_cmp(&b_dx)).is_lt(),
                };
                if better {
                    best = Some((cand.node, dy, dx));
                }
            }
            best.map(|(node, _, _)| node)
        }
    }
}

/// Static workflow stage fill fraction (`0.0..=1.0`) for a column at `col_idx` of `col_count`.
///
/// Reflects the column's current left-to-right stage position, so swapping or reordering columns
/// updates each column's stage fill automatically:
/// - Single column: `1.0` if designated done, else `0.0`.
/// - Multiple columns: evenly spaced from `0.0` (first stage) through partial sectoral wedges
///   to `1.0` (final stage).
pub fn column_stage_fraction(col_idx: usize, col_count: usize, is_done_col: bool) -> f32 {
    if col_count <= 1 {
        if is_done_col { 1.0 } else { 0.0 }
    } else {
        (col_idx as f32 / (col_count - 1) as f32).clamp(0.0, 1.0)
    }
}

/// Deterministic palette hue index (`0..6`: green, orange, magenta, cyan, yellow, blue) for a
/// column heading, invariant under column reordering.
pub fn column_hue_index(label: &str, is_done_col: bool) -> usize {
    let low = label.trim().to_ascii_lowercase();
    if is_done_col
        || ["done", "complete", "shipped", "closed", "finished"].iter().any(|k| low.contains(k))
    {
        return 0; // green
    }
    if ["block", "hold", "wait", "stuck", "pause"].iter().any(|k| low.contains(k)) {
        return 4; // yellow
    }
    if ["review", "qa", "verify", "test", "audit"].iter().any(|k| low.contains(k)) {
        return 3; // cyan
    }
    if ["progress", "doing", "active", "wip", "build", "working"].iter().any(|k| low.contains(k)) {
        return 2; // magenta
    }
    if ["next", "todo", "to do", "queue", "ready", "shaped", "up"].iter().any(|k| low.contains(k)) {
        return 1; // orange
    }
    if ["backlog", "icebox", "triage", "idea", "raw", "inbox", "later"].iter().any(|k| low.contains(k)) {
        return 5; // blue
    }
    // Deterministic FNV-1a hash of the normalized column title (position-independent).
    let mut h: u32 = 2166136261;
    for b in low.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    (h as usize) % 6
}

/// Completion fraction (`0.0..=1.0`) for a single-task or multitask card's progress circle:
/// - Checked parent task (`- [x]`): always `1.0` (solid fill), regardless of column.
/// - Unchecked single-task card (`sub_total == 0`): always `0.0` (hollow ring), even in Done.
/// - Unchecked multitask card (`sub_total > 0`): `sub_done / sub_total` (`0.0` hollow, partial
///   sectoral wedge when `0 < sub_done < sub_total`, `1.0` solid fill when all subtasks are done).
pub fn card_progress_fraction(checked: bool, sub_done: usize, sub_total: usize) -> f32 {
    if checked {
        1.0
    } else if sub_total > 0 {
        (sub_done as f32 / sub_total as f32).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Deterministic palette hue index (`0..6`: green, orange, magenta, cyan, yellow, blue) for a tag.
pub fn tag_hue_index(tag: &str) -> usize {
    let low = tag.trim().to_ascii_lowercase();
    match low.as_str() {
        "research" => 0,
        "marketing" => 1,
        "design" => 2,
        "a11y" => 3,
        "mobile" => 4,
        "eng" => 5,
        _ => {
            let mut h: u32 = 2166136261;
            for b in low.bytes() {
                h ^= u32::from(b);
                h = h.wrapping_mul(16777619);
            }
            (h as usize) % 6
        }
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

/// Formats a YAML scalar value safely (double-quoting when special YAML syntax characters or
/// leading/trailing whitespace are present).
fn yaml_scalar(val: &str) -> String {
    let trimmed = val.trim();
    let needs_quote = trimmed.is_empty()
        || trimmed != val
        || trimmed.contains([':', '#', '"', '\'', '\n', '\r'])
        || trimmed.starts_with(['-', '?', '[', ']', '{', '}', ',', '&', '*', '!', '|', '>', '%', '@', '`']);
    if !needs_quote {
        return trimmed.to_string();
    }
    let escaped = trimmed.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// Unquotes a single- or double-quoted YAML scalar value.
fn unquote_yaml(raw: &str) -> String {
    let s = raw.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s[1..s.len() - 1].replace("\\\"", "\"").replace("\\\\", "\\")
    } else if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') {
        s[1..s.len() - 1].replace("''", "'")
    } else {
        s.to_string()
    }
}

/// Reads the designated completed column name from `kanban-done` in front matter.
pub fn done_column_of(src: &str) -> Option<String> {
    let raw = crate::front_matter::raw(src)?;
    let val = crate::front_matter::parse(&raw)
        .into_iter()
        .find(|f| f.key.eq_ignore_ascii_case("kanban-done"))?
        .value;
    let clean = unquote_yaml(&val).trim().to_string();
    (!clean.is_empty()).then_some(clean)
}

/// True when a column heading carries a `#done` tag (in its parsed runs or label text).
pub fn heading_has_done_tag(t: &Tree, heading_idx: usize) -> bool {
    let n = &t.nodes[heading_idx];
    if let map::Body::Runs(runs) = &n.body
        && runs.iter().any(|r| matches!(&r.link, Some(Link::Tag(tag)) if tag.eq_ignore_ascii_case("done")))
    {
        return true;
    }
    n.label
        .split_whitespace()
        .any(|tok| tok.eq_ignore_ascii_case("#done"))
}

/// Normalizes a column heading title for matching against `kanban-done`, stripping any `#done`
/// tag token.
pub fn column_match_name(label: &str) -> String {
    label
        .split_whitespace()
        .filter(|tok| !tok.eq_ignore_ascii_case("#done"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Resolves the designated completed column index in `board`:
/// 1. Explicit `kanban-done: <Column>` in front matter (case-insensitive match against column heading).
/// 2. Fallback: first column whose heading carries a `#done` tag.
pub fn done_column_index(src: &str, t: &Tree, board: &Board) -> Option<usize> {
    if let Some(want) = done_column_of(src) {
        let want_norm = column_match_name(&want);
        return board.columns.iter().position(|c| {
            let lbl = t.nodes[c.heading].label.trim();
            lbl.eq_ignore_ascii_case(&want) || column_match_name(lbl).eq_ignore_ascii_case(&want_norm)
        });
    }
    board
        .columns
        .iter()
        .position(|c| heading_has_done_tag(t, c.heading))
}

/// Shared minimal front-matter line splice setting or removing `key` in `src`'s front matter.
fn front_matter_key_splice(src: &str, key: &str, value: Option<&str>) -> Result<map::Splice, Refused> {
    const BOM: char = '\u{feff}';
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
            if value.is_none() {
                return Err(None);
            }
            new.insert(0, format!("---{eol}"));
            new.insert(1, format!("---{eol}"));
            (false, 1usize, 1usize)
        }
    };

    let key_lines: Vec<usize> = (inner_start..inner_end)
        .filter(|&i| front_matter_key(&new[i]).is_some_and(|k| k.eq_ignore_ascii_case(key)))
        .collect();
    let mut gone = key_lines.clone();

    match value {
        None => {
            if gone.is_empty() {
                return Err(None);
            }
            let remaining_keys = (inner_start..inner_end)
                .filter(|i| !gone.contains(i) && front_matter_key(&new[*i]).is_some())
                .count();
            new = new.into_iter().enumerate().filter(|(i, _)| !gone.contains(i)).map(|(_, l)| l).collect();
            if is_bare && remaining_keys < 2 {
                let kept = inner_end - gone.len();
                new.insert(kept, format!("---{eol}"));
                new.insert(0, format!("---{eol}"));
            }
        }
        Some(val) => {
            let replacement = format!("{key}: {val}{eol}");
            if let Some(&first) = key_lines.first() {
                new[first] = replacement;
                gone.remove(0);
                new = new.into_iter().enumerate().filter(|(i, _)| !gone.contains(i)).map(|(_, l)| l).collect();
            } else {
                let anchor = (inner_start..inner_end).rfind(|&i| {
                    front_matter_key(&new[i]).is_some_and(|k| {
                        k.eq_ignore_ascii_case("kanban-layout") || k.eq_ignore_ascii_case("kanban-plugin")
                    })
                });
                let insert_at = anchor.map_or(inner_end, |i| i + 1);
                new.insert(insert_at, replacement);
            }
        }
    }

    if bom && let Some(first) = new.first_mut() {
        first.insert(0, BOM);
    }

    let pre = old.iter().zip(&new).take_while(|(a, b)| **a == b.as_str()).count();
    let room = old.len().min(new.len()) - pre;
    let post = old.iter().rev().zip(new.iter().rev()).take(room).take_while(|(a, b)| **a == b.as_str()).count();
    if pre + post == old.len() && old.len() == new.len() {
        return Err(None);
    }
    Ok(map::Splice {
        lines: pre..old.len() - post,
        with: new[pre..new.len() - post].to_vec(),
        focus: None,
        moved: None,
    })
}

/// Produces the minimal line splice that sets `kanban-layout` in `src`'s front matter.
///
/// `Layout::Columns` is the default, so setting it removes any `kanban-layout:` line(s) while
/// leaving `kanban-plugin:` and every other field intact. Returns `Err(None)` when the note
/// already resolves to `layout`.
pub fn layout_splice(src: &str, layout: Layout) -> Result<map::Splice, Refused> {
    if layout_of(src) == layout {
        return Err(None);
    }
    let val = (layout != Layout::Columns).then(|| layout.word());
    front_matter_key_splice(src, "kanban-layout", val)
}

/// Produces the minimal line splice that sets or clears `kanban-done` in `src`'s front matter.
pub fn done_column_splice(src: &str, col_name: Option<&str>) -> Result<map::Splice, Refused> {
    let clean = col_name.map(str::trim).filter(|s| !s.is_empty());
    let cur = done_column_of(src);
    if cur.as_deref() == clean {
        return Err(None);
    }
    let formatted = clean.map(yaml_scalar);
    front_matter_key_splice(src, "kanban-done", formatted.as_deref())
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

    /// Display label for this swimlane (tag name without `#`, or `"Untagged"`).
    pub fn title(&self) -> String {
        match &self.tag {
            Some(t) => t.clone(),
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

/// Toggles task state on `cards` and, when a completed column is designated (`kanban-done` in
/// front matter or a `#done` column heading), atomically moves any newly-completed top-level
/// cards from other columns to the end of that column in one undoable `Splice`.
/// Returns `(splice, moved_top_level_nodes)`.
pub fn toggle_and_move_tasks(
    src: &str,
    t: &Tree,
    board: &Board,
    cards: &[usize],
) -> Option<(map::Splice, Vec<usize>)> {
    if cards.is_empty() {
        return None;
    }
    let toggle_sp = if cards.len() == 1 {
        map::toggle_task(src, t, cards[0])?
    } else {
        map::toggle_tasks_many(src, t, cards)?
    };
    let Some(done_ci) = done_column_index(src, t, board) else {
        return Some((toggle_sp, Vec::new()));
    };
    // Only move top-level cards transitioning Todo -> Done that are not already in `done_ci`.
    // Subtasks stay inside their parent card.
    let to_move: Vec<usize> = map::top_level_selection(t, cards)
        .into_iter()
        .filter(|&idx| {
            task_state(t, idx) == Some(Task::Todo)
                && matches!(board.find_card_slot(idx), Some((SlotParent::Column(ci), _)) if ci != done_ci)
        })
        .collect();
    if to_move.is_empty() {
        return Some((toggle_sp, Vec::new()));
    }
    let toggled_src = toggle_sp.apply(src);
    let t2 = map::build(&crate::blocks::build(&toggled_src), &toggled_src, "");
    let b2 = build(&t2);
    let Some(target_col) = b2.columns.get(done_ci) else {
        return Some((toggle_sp, Vec::new()));
    };
    let move_lines: Vec<usize> = to_move.iter().map(|&idx| t.nodes[idx].own.start).collect();
    let roots2: Vec<usize> = move_lines
        .iter()
        .filter_map(|&li| t2.nodes.iter().position(|n| n.own.start == li))
        .collect();
    if roots2.is_empty() {
        return Some((toggle_sp, Vec::new()));
    }
    let slot = Slot {
        parent: SlotParent::Column(done_ci),
        index: target_col.cards.len(),
    };
    let move_sp = match move_cards_to_slot(&toggled_src, &t2, &b2, &roots2, slot) {
        Ok(sp) => sp,
        Err(_) => return Some((toggle_sp, Vec::new())),
    };
    let final_src = move_sp.apply(&toggled_src);
    let orig_lines: Vec<&str> = src.split('\n').collect();
    let final_lines: Vec<String> = final_src.split('\n').map(String::from).collect();
    let pre = orig_lines
        .iter()
        .zip(&final_lines)
        .take_while(|(a, b)| **a == b.as_str())
        .count();
    let room = orig_lines.len().min(final_lines.len()) - pre;
    let post = orig_lines
        .iter()
        .rev()
        .zip(final_lines.iter().rev())
        .take(room)
        .take_while(|(a, b)| **a == b.as_str())
        .count();
    Some((
        map::Splice {
            lines: pre..orig_lines.len() - post,
            with: final_lines[pre..final_lines.len() - post].to_vec(),
            focus: move_sp.focus,
            moved: move_sp.moved,
        },
        to_move,
    ))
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
