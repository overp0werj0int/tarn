//! The reader page's numbers: the column, the type scale, the vertical rhythm and table widths,
//! as `docs/reader-writer/behavior/page-and-typography.md` and `blocks.md` give them. Pure
//! functions, so the unit tests below read like the spec's worked values.

use rune::Family;

/// Shared window-chrome and Find-slot geometry metrics (Layer 0 layout constants so controllers
/// never import `crate::ui::*` to compute scroll offsets or canvas free rects).
pub const SIDEBAR_W: f32 = 248.0;
pub const SIDEBAR_DOCKED_W: f32 = SIDEBAR_W + 1.0;
pub const OUTLINE_W: f32 = 236.0;
pub const FIND_H: f32 = 40.0;
pub const FIND_REPLACE_H: f32 = 36.0;
pub const FIND_ERR_H: f32 = 28.0;
pub const FIND_NARROW_H: f32 = 36.0;
pub const FIND_BACKING_PAD: f32 = 8.0;
pub const TOOLBAR_TOP: f32 = 8.0;
/// The band under a canvas that its bottom toolbar takes: a 16 px gap and the 40 px bar.
pub const CANVAS_BOTTOM_CHROME: f32 = 56.0;
/// Top/bottom scroll reveal cushion inside a Kanban column (`SCROLL_FADE_PANEL` 14 + `PX_6` 6).
pub const BOARD_COL_REVEAL_PAD: f32 = 20.0;
/// Width of a folded Kanban column's rail, which keeps the column's place in the row (BRD-033).
pub const BOARD_RAIL_W: f32 = 40.0;
/// A Kanban column's inner padding (BRD-008) and its header row's height (BRD-009).
pub const BOARD_COL_PAD: f32 = 8.0;
pub const BOARD_HEAD_H: f32 = 32.0;
/// The Lens layout's stages: the widest one in focus, the one beside it, a further one's rail, and
/// the gap between them.
pub const LENS_MAX_FOCUS_W: f32 = 680.0;
pub const LENS_NEIGHBOR_W: f32 = 204.0;
pub const LENS_RAIL_W: f32 = 52.0;
pub const LENS_GAP: f32 = 8.0;
/// The furthest a board's header and its columns go from the edges on a wide window.
pub const BOARD_INSET_MAX: f32 = 80.0;

/// From the sides of a board `view_w` wide to its `columns`, as Lens centres them with its first
/// one in focus, between `outer_pad` and `BOARD_INSET_MAX`. Columns and Dense keep it at their
/// sides, and all three over the header (BRD-007). It holds still while the focus moves.
pub fn board_inset(view_w: f32, columns: usize, outer_pad: f32) -> f32 {
    if columns == 0 {
        return outer_pad;
    }
    let beside = match columns - 1 {
        0 => 0.0,
        n => LENS_NEIGHBOR_W + (n - 1) as f32 * LENS_RAIL_W + n as f32 * LENS_GAP,
    };
    r((view_w - LENS_MAX_FOCUS_W - beside) * 0.5).min(BOARD_INSET_MAX).max(outer_pad)
}
/// Frontmatter margin rail width (`176`), gap to the text column (`24`), and minimum left margin
/// required for the margin-rail layout (`200`).
pub const FRONT_RAIL_W: f32 = 176.0;
pub const FRONT_RAIL_GAP: f32 = 24.0;
pub const FRONT_RAIL_THRESHOLD: f32 = FRONT_RAIL_W + FRONT_RAIL_GAP;

/// Total height of the top Find header slot for a given note-area width when Find is open
/// without a formatting toolbar (`FINDMODEL`, `FINDSTATE`).
pub fn find_slot_h_for_width(doc_w: f32, narrow_max: f32) -> f32 {
    let narrow = doc_w <= narrow_max;
    let top = if narrow { 8.0 } else { TOOLBAR_TOP };
    let h = if narrow { FIND_NARROW_H } else { FIND_H };
    top + h + FIND_BACKING_PAD
}

/// JavaScript's `Math.round`: half rounds up.
pub fn r(x: f32) -> f32 {
    (x + 0.5).floor()
}

/// `size(step)` = round(B × 1.25^step) (PAGE-13).
pub fn step(b: f32, step: f32) -> f32 {
    r(b * 1.25f32.powf(step))
}

/// A line box: round(size × leading) (PAGE-11).
pub fn line(size: f32, leading: f32) -> f32 {
    r(size * leading)
}

/// A heading's text size and leading at `level` 1 to 6, at body size `b` (PAGE-03, PAGE-14).
pub fn heading_type(b: f32, level: usize) -> (f32, f32) {
    let level = level.clamp(1, 6);
    (step(b, [3.0, 2.0, 1.0, 0.5, 0.0, 0.0][level - 1]), if level <= 2 { 1.25 } else { 1.35 })
}

/// The text size of a code or diff block, at body size `b`.
pub fn code_size(b: f32) -> f32 {
    r(b * 0.84)
}

/// The text size inside a quote, at body size `b` (BLK-33).
pub fn quote_size(b: f32) -> f32 {
    r(b * 0.94)
}

/// How tall a line of a top-level block's own text is, at body size `b` and leading `lead`.
pub fn text_line_with_lead(b: f32, kind: &crate::blocks::Kind, lead: f32) -> f32 {
    use crate::blocks::Kind;
    match kind {
        Kind::Heading { level, .. } => {
            let (size, h_lead) = heading_type(b, *level);
            line(size, h_lead)
        }
        Kind::Code { .. } | Kind::Diff { .. } => line(code_size(b), 1.5),
        Kind::Quote { .. } => line(quote_size(b), lead),
        _ => line(b, lead),
    }
}

/// How tall the line containing find piece `pid` inside top-level `block` is at body size `b`
/// and leading `lead`. Walks nested containers so a heading or code block inside a quote centres
/// by its own rendered line box rather than the outer quote's body line.
pub fn match_line_with_lead(b: f32, block: &crate::blocks::Block, pid: usize, lead: f32) -> f32 {
    match_line_in(b, block, pid, 0, lead).unwrap_or_else(|| text_line_with_lead(b, &block.kind, lead))
}

fn match_line_in(b: f32, block: &crate::blocks::Block, pid: usize, container: u8, lead: f32) -> Option<f32> {
    use crate::blocks::Kind;
    // container: 0 = body/alert, 1 = quote, 2 = footnote
    if block.pid == Some(pid) {
        return Some(match &block.kind {
            Kind::Heading { level, .. } => {
                let (size, h_lead) = heading_type(b, *level);
                line(size, h_lead)
            }
            Kind::Code { .. } | Kind::Diff { .. } => line(code_size(b), 1.5),
            _ if container == 2 => line(r(b * 0.88), lead),
            _ if container == 1 => line(quote_size(b), lead),
            _ => line(b, lead),
        });
    }
    match &block.kind {
        Kind::Quote { blocks } => blocks.iter().find_map(|c| match_line_in(b, c, pid, 1, lead)),
        Kind::Alert { blocks, .. } => blocks.iter().find_map(|c| match_line_in(b, c, pid, 0, lead)),
        Kind::Details { blocks, summary_pid, .. } => {
            if *summary_pid == Some(pid) {
                Some(line(b, lead))
            } else {
                blocks.iter().find_map(|c| match_line_in(b, c, pid, 0, lead))
            }
        }
        Kind::List(l) => l.items.iter().flat_map(|it| &it.blocks).find_map(|c| match_line_in(b, c, pid, container, lead)),
        Kind::Footnotes { items } => items.iter().flat_map(|it| &it.blocks).find_map(|c| match_line_in(b, c, pid, 2, lead)),
        Kind::Table(t) => {
            if t.header_pids.contains(&pid) {
                Some(line(r(b * 0.72), 1.35))
            } else if t.row_pids.iter().any(|rw| rw.contains(&pid)) {
                Some(line(r(b * 0.94), 1.45))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// The OS/2 `xAvgCharWidth` of a bundled face, in em (PAGE-21).
pub fn avg_char(f: Family) -> f32 {
    match f {
        Family::Named("Inter Variable") => 0.6401,
        Family::Named("Newsreader") => 0.5435,
        Family::Named("Latin Modern Roman") => 0.549,
        Family::Named("Latin Modern Roman Caps") => 0.613,
        Family::Named("Latin Modern Mono") => 0.500,
        Family::Named("Instrument Sans") => 0.569,
        Family::Named("iA Writer Quattro S") => 0.608,
        _ => 0.6,
    }
}

/// The OS/2 x-height of a bundled face, in em, for centring markers (BLK-25).
pub fn x_height(f: Family) -> f32 {
    match f {
        Family::Named("Inter Variable") => 0.5459,
        Family::Named("Newsreader") => 0.426,
        Family::Named("Latin Modern Roman") | Family::Named("Latin Modern Mono") => 0.431,
        Family::Named("Latin Modern Roman Caps") => 0.514,
        Family::Named("Instrument Sans") => 0.51,
        Family::Named("Courier Prime") => 0.4512,
        Family::Named("Spline Sans Mono") => 0.5455,
        Family::Named("JetBrains Mono" | "Berkeley Mono") => 0.55,
        _ => 0.516,
    }
}

/// Prose task checkbox side length at text size `t`, proportioned to cap-height so the box sits
/// flush on the baseline without hanging into the descender zone.
pub fn task_box(t: f32) -> f32 {
    r(t * 0.80)
}

/// Where the column sits in the page area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Column {
    /// From the page area's left edge to the column's.
    pub gutter: f32,
    pub width: f32,
}

/// The column in a page area `view` wide (PAGE-21 to PAGE-27), centered symmetrically inside the
/// framed main workspace (`main-frame`), matching Typeset Preview and Board Strips.
pub fn column(view: f32, b: f32, avg: f32, wide: bool, _lean: f32) -> Column {
    let measure = r(avg * b * if wide { 100.0 } else { 68.0 });
    let side = 24f32.max(56f32.min(view * 0.06));
    let width = 200f32.max(measure.min(view - 2.0 * side));
    let free = view - width;
    let gutter = r(side.max((free - side).min(free * 0.5)));
    Column { gutter, width }
}

/// Room above the first block (PAGE-28) and after the last (PAGE-29).
pub const TOP_ROOM: f32 = 44.0;
pub fn bottom_room(view_h: f32) -> f32 {
    120f32.max(view_h * 0.3)
}

/// The room after the last line: the reader's (PAGE-29) or half the view in the writer (WR-86),
/// and at least `band`, the toast band's height, so the last line can sit above it (RD-104).
pub fn end_room(writer: bool, view_h: f32, band: f32) -> f32 {
    if writer { view_h * 0.5 } else { bottom_room(view_h) }.max(band)
}

/// What the rhythm needs to know of a block (PAGE-58).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rk {
    Heading(usize),
    Rule,
    FrontMatter,
    Footnotes,
    /// Code, diff, table, alert, image, gallery and quote.
    Framed,
    List,
    Other,
}

impl Rk {
    fn framed(self) -> bool {
        matches!(self, Rk::Framed | Rk::FrontMatter)
    }
}

/// The rhythm's view of a block (PAGE-58).
pub fn rk(k: &crate::blocks::Kind) -> Rk {
    use crate::blocks::Kind;
    match k {
        Kind::Heading { level, .. } => Rk::Heading(*level),
        Kind::Rule => Rk::Rule,
        Kind::FrontMatter { .. } => Rk::FrontMatter,
        Kind::Footnotes { .. } => Rk::Footnotes,
        Kind::Code { .. } | Kind::Diff { .. } | Kind::Table(_) | Kind::Alert { .. } | Kind::Details { .. } | Kind::Image { .. } | Kind::Gallery { .. } | Kind::Quote { .. } => Rk::Framed,
        Kind::List(_) => Rk::List,
        Kind::Paragraph { .. } | Kind::Html { .. } => Rk::Other,
    }
}

/// The height the page's virtual list gives a row not yet laid out, at body size `b` and `lead`.
pub fn row_estimate_with_lead(b: f32, lead: f32) -> f32 {
    r(b * lead) * 3.0
}

/// The gap above each top-level block of the page, at body size `b`.
pub fn gaps(b: f32, blocks: &[crate::blocks::Block]) -> Vec<f32> {
    let mut prev = None;
    blocks
        .iter()
        .map(|bl| {
            let k = rk(&bl.kind);
            let g = gap(b, prev, k);
            prev = Some(k);
            g
        })
        .collect()
}

/// The gap above `cur` after `prev` on the page (PAGE-54 to PAGE-65). The first match wins.
pub fn gap(b: f32, prev: Option<Rk>, cur: Rk) -> f32 {
    let Some(prev) = prev else { return 0.0 };
    let f = match (prev, cur) {
        (Rk::Rule, Rk::Heading(_)) => 1.5,
        (Rk::Heading(p), Rk::Heading(l)) if p < l => {
            if p <= 2 {
                1.25
            } else {
                0.7
            }
        }
        (_, Rk::Heading(l)) => [2.6, 2.2, 1.7, 1.4, 1.3, 1.3][l.clamp(1, 6) - 1],
        (Rk::Heading(p), c) => {
            if p <= 2 || c.framed() {
                0.75
            } else {
                0.5
            }
        }
        (Rk::FrontMatter, _) => 2.2,
        (Rk::Rule, _) | (_, Rk::Rule) => 1.9,
        (_, Rk::Footnotes) => 2.6,
        (p, c) if p.framed() || c.framed() => 1.25,
        _ => 0.9,
    };
    r(b * f)
}

/// Half-baseline vertical rhythm for Typeset (LaTeX / Onyx) layout (`lh = line(b, lead)`):
/// tighter paragraph cohesion, headings closer to what follows than to what precedes, and tight
/// byline/epigraph spacing under H1.
pub fn typeset_gaps(b: f32, lead: f32, blocks: &[crate::blocks::Block]) -> Vec<f32> {
    let lh = line(b, lead);
    let mut prev: Option<Rk> = None;
    let mut prev_h1_byline = false;
    blocks
        .iter()
        .map(|bl| {
            let k = rk(&bl.kind);
            let is_byline = matches!(prev, Some(Rk::Heading(1))) && is_typeset_byline(&bl.kind);
            let is_epigraph = (matches!(prev, Some(Rk::Heading(1))) || prev_h1_byline) && matches!(bl.kind, crate::blocks::Kind::Quote { .. });
            let g = match prev {
                None => 0.0,
                Some(_) if is_byline => r(lh * 0.25),
                Some(_) if is_epigraph => r(lh * 0.45),
                Some(Rk::Heading(1)) => r(lh * 1.0),
                Some(_) if prev_h1_byline => r(lh * 1.0),
                Some(Rk::Heading(p)) if matches!(k, Rk::Heading(l) if p < l) => r(lh * 0.5),
                Some(_) if matches!(k, Rk::Heading(_)) => {
                    let Rk::Heading(l) = k else { unreachable!() };
                    let m = [0.6, 1.65, 1.25, 1.0, 0.85, 0.85][l.clamp(1, 6) - 1];
                    r(lh * m)
                }
                Some(Rk::Heading(p)) => {
                    let m = [1.0, 0.45, 0.35, 0.25, 0.2, 0.2][p.clamp(1, 6) - 1];
                    r(lh * m)
                }
                Some(Rk::FrontMatter) => r(lh * 1.1),
                _ if k == Rk::Rule => r(lh * 1.25),
                _ if k == Rk::Footnotes => r(lh * 1.6),
                Some(p) if p.framed() || k.framed() => r(lh * 0.85),
                Some(Rk::List) if k == Rk::List => r(lh * 0.70),
                _ if k == Rk::List => r(lh * 0.35),
                Some(Rk::List) => r(lh * 0.55),
                _ => r(lh * 0.55),
            };
            prev_h1_byline = is_byline;
            prev = Some(k);
            g
        })
        .collect()
}

/// True when `kind` is a short `< 15`-word plain paragraph suitable as a centered `\date`/byline
/// directly under H1 in Typeset layout.
pub fn is_typeset_byline(kind: &crate::blocks::Kind) -> bool {
    let crate::blocks::Kind::Paragraph { runs } = kind else { return false };
    if runs.iter().any(|r| r.img.is_some() || r.note) {
        return false;
    }
    let words: usize = runs.iter().map(|r| r.t.split_whitespace().count()).sum();
    words > 0 && words < 15
}
/// The gap inside a container (PAGE-66), and inside a tight list item (PAGE-67).
pub fn inner_gap(b: f32, prev: Option<Rk>, cur: Rk, tight: bool) -> f32 {
    if prev.is_none() {
        return 0.0;
    }
    if tight && (cur == Rk::List || prev == Some(Rk::List)) {
        return r(b * 0.3);
    }
    gap(b, prev, cur).min(r(b * 0.9))
}

/// Column widths for a table (BLK-63 to BLK-65): the natural widths when they fit, else each
/// column gives up width in proportion to its slack above its minimum, else the table scrolls
/// with each column capped at `scroll_cap` and at least its minimum. Returns the widths and
/// whether the table scrolls.
pub fn table_widths(natural: &[f32], min: &[f32], avail: f32, scroll_cap: f32) -> (Vec<f32>, bool) {
    let nat: f32 = natural.iter().sum();
    if nat <= avail {
        return (natural.to_vec(), false);
    }
    let lo: f32 = min.iter().sum();
    if lo <= avail {
        let slack: f32 = natural.iter().zip(min).map(|(n, m)| n - m).sum();
        let give = avail - lo;
        let w = natural.iter().zip(min).map(|(n, m)| if slack > 0.0 { (m + (n - m) * give / slack).floor() } else { *m }).collect();
        return (w, false);
    }
    (natural.iter().zip(min).map(|(n, m)| n.min(scroll_cap).max(*m).ceil()).collect(), true)
}
