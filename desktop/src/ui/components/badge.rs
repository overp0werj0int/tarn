//! Unified badges, tags, count pills, status/progress dots, and error lines (`SZ-09`, `LK-09`).
//!
//! `TagBadge` is the single canonical tag/chip component across the entire application (Board
//! cards, swimlanes, Board Tags dropdown, map node labels (`TagBadge::inline`), Tag Picker
//! removable chips, Palette mode chip, Preview tag lines and YAML frontmatter, and Settings
//! capability/custom badges).

use rune::{Color, Cursor, El, Icon, Tx, el, icon, row, text};

use super::{Control, Highlight, label, padded};
use crate::app::App;
use crate::roles::Roles;
use crate::theme::Pal;
use crate::ui::icons::{CHEVRON_DOWN, CLOSE, LOCK, WARNING};
use crate::ui::styles::{self, error_ink, nav};
use crate::ui::tokens::{Zone, motion, radius, space};

/// Unified numeric count pill (11 pt panel font, `SZ-09`).
pub fn count_pill(p: &Pal, key: impl Into<String>, count: usize) -> El {
    count_pill_on(p, key, count, false)
}

/// Numeric count pill aware of whether it sits on a selected row (`selected = true`), lifting its
/// ink to maintain `>= 4.8:1` WCAG AA contrast on dark and light selected rows alike.
pub fn count_pill_on(p: &Pal, key: impl Into<String>, count: usize, selected: bool) -> El {
    let c = Roles::panel(p);
    let over = |under: Color, fg: Color| crate::roles::mix(under, Color { a: 1.0, ..fg }, fg.a);
    let base = if selected { super::Highlight::active_fill_on(p, p.side) } else { p.side };
    let fill = if selected { p.ink.alpha(if p.dark { 0.14 } else { 0.10 }) } else { c.hover };
    let pill_bg = over(base, fill);
    let ink = if selected { Roles::readable_on(c.dim, pill_bg, 5.0) } else { Roles::readable_on(c.faint, pill_bg, 4.8) };
    row()
        .key(key.into())
        .h(16.0)
        .px(space::PX_6)
        .center()
        .radius(radius::PILL)
        .fill(fill)
        .child(text(count.to_string()).font(nav(styles::scale::SMALL, false).features(styles::INTER_FEATURES_TNUM)).color(ink))
}

/// High-contrast accent count badge pinned to dragged multi-selection stacks (Board & Map).
pub fn drag_stack_badge(p: &Pal, key: impl Into<String>, count: usize) -> El {
    row()
        .key(key.into())
        .pin(None, Some(-8.0), Some(-8.0), None)
        .h(20.0)
        .min_w(20.0)
        .px(space::PX_6)
        .center()
        .radius(radius::PILL)
        .fill(p.acc)
        .child(text(count.to_string()).font(styles::small().features(styles::INTER_FEATURES_TNUM)).color(p.bg))
}

/// Semantic tone of a canonical [`TagBadge`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TagTone {
    /// Accent wash (`p.soft` in light themes, the page 14% toward the accent in dark ones) with
    /// `p.acc` ink lifted to 4.8:1 on it (default tags, mode badges, capability chips).
    Accent,
    /// Neutral subtle wash (`c.hover`) with readable panel ink (e.g. "Untagged", neutral metadata).
    Neutral,
    /// Custom semantic tint (e.g. frontmatter status `active` / `done` / `blocked`).
    Tinted(Color),
}

/// A [`TagBadge`] drawn as a span of text (`TagBadge::inline`).
pub struct InlineTag {
    pub fill: Color,
    pub ink: Color,
    pub size: f32,
    pub weight: f32,
    pub pad_x: f32,
    pub pad_y: f32,
}

/// Builder for Tarn's single canonical tag/chip badge (`radius::INNER`, soft borderless fill,
/// 11 pt medium Inter Variable). Supports tones, optional `#` prefix, leading icon, clickable
/// link/button actions, dropdown chevron, and inline `×` remove action.
pub struct TagBadge<'a> {
    p: &'a Pal,
    label: String,
    key: Option<String>,
    tone: TagTone,
    hash_prefix: bool,
    leading: Option<&'static Icon>,
    dropdown_open: Option<bool>,
    scale: f32,
    aria_label: Option<String>,
    help: Option<String>,
    typeset_size: Option<f32>,
}

impl<'a> TagBadge<'a> {
    pub fn new(p: &'a Pal, label: impl Into<String>) -> Self {
        Self {
            p,
            label: label.into(),
            key: None,
            tone: TagTone::Accent,
            hash_prefix: false,
            leading: None,
            dropdown_open: None,
            scale: 1.0,
            aria_label: None,
            help: None,
            typeset_size: None,
        }
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    pub fn tone(mut self, tone: TagTone) -> Self {
        self.tone = tone;
        self
    }

    /// Prepends `#` to the displayed tag name when not already present.
    pub fn hash(mut self) -> Self {
        self.hash_prefix = true;
        self
    }

    pub fn leading_icon(mut self, ic: &'static Icon) -> Self {
        self.leading = Some(ic);
        self
    }

    /// Renders a rotating disclosure chevron for dropdown trigger chips.
    #[allow(dead_code)]
    pub fn dropdown(mut self, open: bool) -> Self {
        self.dropdown_open = Some(open);
        self
    }

    /// Zoom scale multiplier for canvas-embedded tags (defaults to `1.0`).
    pub fn scale(mut self, k: f32) -> Self {
        self.scale = k;
        self
    }

    pub fn aria_label(mut self, lbl: impl Into<String>) -> Self {
        self.aria_label = Some(lbl.into());
        self
    }

    pub fn help(mut self, tip: impl Into<String>) -> Self {
        self.help = Some(tip.into());
        self
    }

    /// Editorial LaTeX small-caps rendering for Preview `Typeset` layout: borderless on bare paper
    /// in `Latin Modern Roman Caps` (`size` pt) with quiet hover wash instead of a tinted UI pill.
    pub fn typeset(mut self, size: f32) -> Self {
        self.typeset_size = Some(size);
        self
    }

    /// Fill and ink. A tinted chip is the page 14% toward its colour in dark themes (a stronger
    /// wash made the tags the loudest thing on a board) and 12% in light ones, the accent's light
    /// wash being `p.soft`. The ink is the colour lifted to 4.8:1 on that fill, so it still reads
    /// 4.5:1 once drawn in 8-bit colour.
    fn colors(&self) -> (Color, Color) {
        let p = self.p;
        let wash = |col: Color| crate::roles::mix(p.bg, col, if p.dark { 0.14 } else { 0.12 });
        let (fill, col) = match self.tone {
            TagTone::Neutral => {
                let c = Roles::panel(p);
                return (c.hover, c.dim);
            }
            TagTone::Accent if !p.dark => (p.soft, p.acc),
            TagTone::Accent => (wash(p.acc), p.acc),
            TagTone::Tinted(col) => (wash(col), col),
        };
        (fill, Roles::readable_on(col, fill, 4.8))
    }

    /// The chip as a run inside a line of text, where it has to wrap with the words around it
    /// (a map node's label, MAP-053): the same fill, ink, font and padding as [`Self::el`].
    pub fn inline(&self) -> InlineTag {
        let (fill, ink) = self.colors();
        let k = self.scale;
        InlineTag { fill, ink, size: styles::scale::SMALL * k, weight: styles::weight::MEDIUM, pad_x: space::PX_6 * k, pad_y: space::PX_2 * k }
    }

    fn display_text(&self) -> String {
        if self.hash_prefix && !self.label.starts_with('#') {
            format!("#{}", self.label)
        } else {
            self.label.clone()
        }
    }

    /// Builds a static (non-interactive) tag badge.
    pub fn el(self) -> El {
        if let Some(ts) = self.typeset_size {
            let c = Roles::new(self.p);
            let ink = match self.tone {
                TagTone::Tinted(col) => Roles::readable_on(col, self.p.bg, 4.5),
                TagTone::Accent | TagTone::Neutral => c.readable_dim(),
            };
            let style = styles::typeset_caps(ts);
            let mut chip = row()
                .px(space::PX_2)
                .py(1.0)
                .center_y()
                .child(label(self.display_text(), style, ink));
            if let Some(k_id) = self.key {
                chip = chip.key(k_id);
            }
            if let Some(lbl) = self.aria_label {
                chip = chip.label(lbl);
            }
            if let Some(tip) = self.help {
                chip = chip.help(tip);
            }
            return chip;
        }
        let (fill, ink) = self.colors();
        let k = self.scale;
        let text_str = self.display_text();
        let style = styles::sans(styles::scale::SMALL * k, styles::weight::MEDIUM);
        let mut chip = if self.leading.is_none() && self.dropdown_open.is_none() {
            padded(text_str, style, ink, space::PX_6 * k, space::PX_2 * k, 0.0)
                .radius(radius::INNER * k)
                .fill(fill)
        } else {
            let mut r = row()
                .px(space::PX_6 * k)
                .py(space::PX_2 * k)
                .gap(space::PX_4 * k)
                .center_y()
                .radius(radius::INNER * k)
                .fill(fill);
            if let Some(ic) = self.leading {
                r = r.child(icon(ic, 10.0 * k).color(ink));
            }
            r = r.child(label(text_str, style, ink));
            r
        };
        if let Some(k_id) = self.key {
            chip = chip.key(k_id);
        }
        if let Some(lbl) = self.aria_label {
            chip = chip.label(lbl);
        }
        if let Some(tip) = self.help {
            chip = chip.help(tip);
        }
        chip
    }

    /// Builds a clickable tag chip (for example `#tag` links in Board/Preview/Frontmatter, or
    /// the Palette mode dropdown chip).
    pub fn on_press(self, role: &'static str, run: impl Fn(&mut App, &mut Tx) + 'static) -> El {
        if let Some(ts) = self.typeset_size {
            let p = self.p;
            let c = Roles::new(p);
            let ink = match self.tone {
                TagTone::Tinted(col) => Roles::readable_on(col, p.bg, 4.5),
                TagTone::Accent | TagTone::Neutral => c.readable_dim(),
            };
            let text_str = self.display_text();
            let a11y = self.aria_label.unwrap_or_else(|| text_str.clone());
            let style = styles::typeset_caps(ts);
            let key = self.key.clone().unwrap_or_else(|| format!("tag-badge:{text_str}"));
            let mut r = row()
                .key(key.clone())
                .px(space::PX_4)
                .py(1.0)
                .center_y()
                .radius(2.0)
                .cursor(Cursor::Pointer)
                .role(role)
                .label(a11y)
                .child(label(text_str, style, ink));
            if let Some(tip) = self.help {
                r = r.help(tip);
            }
            let hl = Highlight::chrome(p, Zone::Page).key(key).apply(r);
            return hl.control(run);
        }
        let p = self.p;
        let (fill, ink) = self.colors();
        let k = self.scale;
        let text_str = self.display_text();
        let a11y = self.aria_label.unwrap_or_else(|| text_str.clone());
        let style = styles::sans(styles::scale::SMALL * k, styles::weight::MEDIUM);
        let key = self.key.clone().unwrap_or_else(|| format!("tag-badge:{text_str}"));
        let mut r = row()
            .key(key.clone())
            .px(space::PX_6 * k)
            .py(space::PX_2 * k)
            .gap(space::PX_4 * k)
            .center_y()
            .radius(radius::INNER * k)
            .fill(fill)
            .cursor(Cursor::Pointer)
            .role(role)
            .label(a11y);
        if let Some(open) = self.dropdown_open {
            r = r.expanded(open);
        }
        if let Some(tip) = self.help {
            r = r.help(tip);
        }
        if let Some(ic) = self.leading {
            r = r.child(icon(ic, 10.0 * k).color(ink));
        }
        r = r.child(label(text_str, style, ink));
        if let Some(open) = self.dropdown_open {
            let angle = if open { std::f32::consts::PI } else { 0.0 };
            let chev = if crate::motion::reduced() {
                icon(&CHEVRON_DOWN, 10.0 * k).color(ink).rotate(angle)
            } else {
                icon(&CHEVRON_DOWN, 10.0 * k).color(ink).rotate(angle).rotate_motion(motion::drawer_spring())
            };
            r = r.child(chev);
        }
        let hl = Highlight::chrome(p, Zone::Chrome).key(key).apply(r);
        hl.control(run)
    }

    /// Builds a removable tag chip with an inline `×` dismiss control (Tag Picker header).
    pub fn removable(
        self,
        rm_key: impl Into<String>,
        rm_aria: impl Into<String>,
        on_remove: impl Fn(&mut App, &mut Tx) + 'static,
    ) -> El {
        let p = self.p;
        let (fill, ink) = self.colors();
        let k = self.scale;
        let text_str = self.display_text();
        let style = styles::sans(styles::scale::SMALL * k, styles::weight::MEDIUM);
        let rm_k = rm_key.into();
        let rm_btn = Highlight::chrome(p, Zone::Chrome)
            .key(rm_k.clone())
            .apply(
                row()
                    .key(rm_k)
                    .size(16.0 * k, 16.0 * k)
                    .center()
                    .radius(radius::INNER * k)
                    .cursor(Cursor::Pointer)
                    .role("button")
                    .label(rm_aria.into())
                    .child(icon(&CLOSE, 10.0 * k).color(ink)),
            )
            .on_press(on_remove);
        let mut r = row()
            .pl(space::PX_6 * k)
            .pr(space::PX_2 * k)
            .py(space::PX_2 * k)
            .gap(space::PX_2 * k)
            .center_y()
            .radius(radius::INNER * k)
            .fill(fill)
            .child(label(text_str, style, ink))
            .child(rm_btn);
        if let Some(k_id) = self.key {
            r = r.key(k_id);
        }
        r
    }
}

/// Measures the rendered width of a plain [`TagBadge`] (`11 pt` medium Inter Variable + `6 pt`
/// horizontal padding on each side) for single-line overflow fitting (for example Kanban card tag
/// rows collapsing overflow into a `+N` badge).
pub fn tag_badge_measure_w(label_text: &str) -> f32 {
    let style = styles::sans(styles::scale::SMALL, styles::weight::MEDIUM);
    rune::text::measure(label_text, &[], style, None).0.ceil() + 2.0 * space::PX_6
}

/// Canonical accent-tinted tag badge (`radius::INNER`, [`TagTone::Accent`], 11 pt medium ink).
pub fn tag_badge(p: &Pal, label_: impl Into<String>) -> El {
    TagBadge::new(p, label_).el()
}

/// Small 6 pt circular status indicator dot.
pub fn status_dot(color: Color) -> El {
    el().size(space::PX_6, space::PX_6).radius(radius::PILL).fill(color)
}

/// Maximum individual subtask dots before collapsing to a compact segmented hairline rail.
pub const MAX_SUBTASK_DOTS: usize = 5;

/// Maximum discrete segments in a [`segmented_progress_rail`] before collapsing smoothly into a
/// continuous `2 pt` hairline bar (`P-BRD-06`).
pub const MAX_RAIL_SEGMENTS: usize = 24;

/// Height of a segmented hairline progress rail (`2 pt`, `P-BRD-06`).
pub const PROGRESS_RAIL_H: f32 = 2.0;

/// Gap between discrete segments in a segmented hairline progress rail (`2 pt`, `P-BRD-06`).
pub const PROGRESS_RAIL_GAP: f32 = space::PX_2;

/// Width presets for [`segmented_progress_rail`] (locked to 2 sizes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgressRailSize {
    /// Compact `72 × 2 pt` rail (Card Mini-Editor footer `> 5` subtasks, board cards).
    Sm,
    /// Standard `96 × 2 pt` rail (Board header `board-progress`).
    Md,
}

impl ProgressRailSize {
    pub const fn width(self) -> f32 {
        match self {
            ProgressRailSize::Sm => 72.0,
            ProgressRailSize::Md => 96.0,
        }
    }
}

/// Hairline `2 pt` progress rail (`P-BRD-06`): renders one discrete segment per item (`2 pt` gaps)
/// up to [`MAX_RAIL_SEGMENTS`] (24) and collapses cleanly to a continuous `2 pt` hairline above 24.
/// Completed units paint in `p.ink` and pending units in `Roles::new(p).faint` (no accent fill).
pub fn segmented_progress_rail(
    p: &Pal,
    key: impl Into<String>,
    done: usize,
    total: usize,
    size: ProgressRailSize,
) -> El {
    let key_str = key.into();
    let w = size.width();
    let done = done.min(total);
    let done_col = p.ink;
    let pending_col = Roles::new(p).faint;

    if total == 0 {
        return el().key(key_str).size(w, PROGRESS_RAIL_H).radius(radius::PILL).fill(pending_col);
    }

    if total <= MAX_RAIL_SEGMENTS {
        let mut rail = row().key(key_str.clone()).size(w, PROGRESS_RAIL_H).gap(PROGRESS_RAIL_GAP);
        for i in 0..total {
            let fill = if i < done { done_col } else { pending_col };
            rail = rail.child(
                el().key(format!("{key_str}-seg:{i}"))
                    .grow(1.0)
                    .min_w(1.0)
                    .h(PROGRESS_RAIL_H)
                    .radius(radius::PILL)
                    .fill(fill),
            );
        }
        return rail;
    }

    let frac = (done as f32 / total as f32).clamp(0.0, 1.0);
    let fill_w = if done == 0 { 0.0 } else { (w * frac).round().max(2.0).min(w) };
    let mut track = el().key(key_str.clone()).size(w, PROGRESS_RAIL_H).radius(radius::PILL).fill(pending_col);
    if fill_w > 0.0 {
        track = track.child(
            el().key(format!("{key_str}-fill"))
                .size(fill_w, PROGRESS_RAIL_H)
                .radius(radius::PILL)
                .fill(done_col),
        );
    }
    track
}

/// Paired tabular count and [`segmented_progress_rail`] (`P-BRD-06`): `done of total done` at
/// `Md` (the board header, which names what it counts), `done of total` at `Sm` (a card's
/// subtasks, beside their own handle).
pub fn progress_summary(
    p: &Pal,
    key: impl Into<String>,
    done: usize,
    total: usize,
    text_color: Color,
    size: ProgressRailSize,
    aria_label: impl Into<String>,
) -> El {
    let key_str = key.into();
    let done = done.min(total);
    let (gap, count) = match size {
        ProgressRailSize::Sm => (space::PX_6, format!("{done} of {total}")),
        ProgressRailSize::Md => (space::PX_8, format!("{done} of {total} done")),
    };
    row()
        .key(key_str.clone())
        .center_y()
        .gap(gap)
        .label(aria_label.into())
        .child(text(count).font(styles::tabular(styles::small())).color(text_color))
        .child(segmented_progress_rail(p, format!("{key_str}-rail"), done, total, size))
}

/// Subtask progress indicator dot (6 pt circle): solid fill when `done`, 1.5 pt outlined circle
/// when incomplete.
pub fn progress_dot(color: Color, done: bool) -> El {
    let dot = el().size(space::PX_6, space::PX_6).radius(radius::PILL);
    if done {
        dot.fill(color)
    } else {
        dot.border(1.5, color).border_layout()
    }
}

/// Shared subtask progress summary (Board cards and Card Mini Window): renders individual
/// [`progress_dot`] circles up to [`MAX_SUBTASK_DOTS`] (5), then upgrades to tabular `done of total`
/// paired with a compact [`segmented_progress_rail`] (`ProgressRailSize::Sm`, `P-BRD-06`).
pub fn subtask_progress(p: &Pal, dots: &[bool], color: Color, faint: Color, key: impl Into<String>) -> El {
    let done_n = dots.iter().filter(|&&d| d).count();
    let total_n = dots.len();
    let key_str = key.into();
    let aria = format!("{done_n} of {total_n} subtasks done");
    if total_n <= MAX_SUBTASK_DOTS {
        let mut wrap = row()
            .key(key_str)
            .flex_wrap()
            .gap(space::GAP_TIGHT)
            .center_y()
            .label(aria);
        for &done in dots {
            wrap = wrap.child(progress_dot(color, done));
        }
        wrap
    } else {
        progress_summary(p, key_str, done_n, total_n, faint, ProgressRailSize::Sm, aria)
    }
}

/// The width [`subtask_progress`] takes for `dots`, so a row can leave it room before it lays out.
pub fn subtask_progress_measure_w(dots: &[bool]) -> f32 {
    let total_n = dots.len();
    if total_n <= MAX_SUBTASK_DOTS {
        return total_n as f32 * space::PX_6 + total_n.saturating_sub(1) as f32 * space::GAP_TIGHT;
    }
    let done_n = dots.iter().filter(|&&d| d).count();
    let label = format!("{done_n} of {total_n}");
    rune::text::measure(&label, &[], styles::tabular(styles::small()), None).0.ceil()
        + space::PX_6
        + ProgressRailSize::Sm.width()
}

/// Shared sync-conflict and lock status icons appended to sidebar tab and tree rows.
///
/// `lock_state`: `None` = unlocked/normal note, `Some(false)` = locked, `Some(true)` = unlocked in
/// this session.
pub fn note_status_icons(p: &Pal, kind: &str, path: &str, conflict: bool, lock_state: Option<bool>) -> Vec<El> {
    let c = Roles::panel(p);
    let mut out = Vec::new();
    if conflict {
        out.push(
            icon(&WARNING, 12.0)
                .key(format!("conflict-{kind}:{path}"))
                .color(p.err)
                .label("Sync conflict copy")
                .help("Sync conflict copy"),
        );
    }
    if let Some(unlocked) = lock_state {
        let tip = if unlocked { "Unlocked in this session" } else { "Locked note" };
        out.push(
            icon(&LOCK, 12.0)
                .key(format!("lock-{kind}:{path}"))
                .color(if unlocked { p.acc } else { c.faint })
                .label(tip)
                .help(tip),
        );
    }
    out
}

/// Unified readable error line (`LK-09`): `styles::control()` (12 pt) in `error_ink(p)`
/// (`>= 5.0:1` across all 15 themes), wrapped.
pub fn error_line(p: &Pal, msg: impl Into<String>) -> El {
    text(msg.into())
        .font(styles::control())
        .color(error_ink(p))
        .wrap()
        .shrink()
        .min_w(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::theme_pal;

    fn run_view(view: fn(&(), &mut rune::Cx<()>) -> El) -> Vec<rune::ElementInfo> {
        let mut rt = rune::Runtime::new((), view, (400.0, 200.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.frame(1.0 / 60.0);
        rt.elements()
    }

    #[test]
    fn segmented_rail_discrete_and_continuous_collapse() {
        // 1. Discrete segments at Md (96 x 2 pt, 2 px gaps, done = p.ink, pending = Roles::new(p).faint).
        let els = run_view(|_, _| {
            let p = theme_pal("paper", false);
            rune::col()
                .items_start()
                .child(segmented_progress_rail(p, "rail-md", 3, 6, ProgressRailSize::Md))
        });
        let p = theme_pal("paper", false);
        let pending = Roles::new(p).faint;
        let rail = els.iter().find(|e| e.key.as_deref() == Some("rail-md")).expect("rail-md");
        assert_eq!((rail.rect[2], rail.rect[3]), (96.0, 2.0));
        assert!(!els.iter().any(|e| e.key.as_deref() == Some("rail-md-fill")));
        let segs: Vec<_> = (0..6)
            .map(|i| els.iter().find(|e| e.key.as_deref() == Some(format!("rail-md-seg:{i}").as_str())).expect("seg"))
            .collect();
        for (i, s) in segs.iter().enumerate() {
            assert_eq!(s.rect[3], 2.0, "segment {i} height");
            assert_eq!(s.fill, if i < 3 { p.ink } else { pending }, "segment {i} fill");
            assert_ne!(s.fill, p.acc, "no loud accent fill on segment {i}");
        }
        for w in segs.windows(2) {
            let gap = w[1].rect[0] - (w[0].rect[0] + w[0].rect[2]);
            assert!((gap - 2.0).abs() < 0.1, "expected 2 px gap between segments, got {gap}");
        }

        // 2. Boundary: 24 items stays discrete at both Md (96 pt) and Sm (72 pt) without overflowing.
        let els_24 = run_view(|_, _| {
            let p = theme_pal("ink", true);
            rune::col()
                .items_start()
                .child(segmented_progress_rail(p, "rail-24-md", 12, 24, ProgressRailSize::Md))
                .child(segmented_progress_rail(p, "rail-24-sm", 12, 24, ProgressRailSize::Sm))
        });
        for (prefix, want_w) in [("rail-24-md", 96.0), ("rail-24-sm", 72.0)] {
            let r = els_24.iter().find(|e| e.key.as_deref() == Some(prefix)).expect(prefix);
            assert_eq!((r.rect[2], r.rect[3]), (want_w, 2.0));
            assert!(!els_24.iter().any(|e| e.key.as_deref() == Some(format!("{prefix}-fill").as_str())));
            let last = els_24
                .iter()
                .find(|e| e.key.as_deref() == Some(format!("{prefix}-seg:23").as_str()))
                .expect("24th segment");
            assert!(
                (last.rect[0] + last.rect[2] - (r.rect[0] + want_w)).abs() < 0.5,
                "{prefix}: 24 segments stay within {want_w} pt"
            );
        }

        // 3. Above 24 (e.g. 12 of 31): collapses cleanly to continuous 96 x 2 pt hairline.
        let els_31 = run_view(|_, _| {
            let p = theme_pal("paper", false);
            rune::col().items_start().child(progress_summary(
                p,
                "board-progress",
                12,
                31,
                Roles::new(p).faint,
                ProgressRailSize::Md,
                "12 of 31 tasks done",
            ))
        });
        let summary = els_31.iter().find(|e| e.key.as_deref() == Some("board-progress")).expect("summary");
        let summary_path = summary.path.clone();
        assert!(
            els_31.iter().any(|e| e.path.starts_with(&summary_path) && e.text.as_deref() == Some("12 of 31 done")),
            "renders tabular '12 of 31 done' label"
        );
        let rail = els_31.iter().find(|e| e.key.as_deref() == Some("board-progress-rail")).expect("rail");
        assert_eq!((rail.rect[2], rail.rect[3]), (96.0, 2.0));
        assert_eq!(rail.fill, pending);
        assert!(!els_31.iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("board-progress-rail-seg:"))));
        let fill = els_31.iter().find(|e| e.key.as_deref() == Some("board-progress-rail-fill")).expect("continuous fill");
        assert_eq!((fill.rect[2], fill.rect[3]), ((96.0_f32 * 12.0 / 31.0).round(), 2.0));
        assert_eq!(fill.fill, p.ink);
    }

    /// Tag ink reads at 4.5:1 on its chip in every theme once drawn in 8-bit colour (4.8:1 before),
    /// and a dark chip stays a quiet wash.
    #[test]
    fn tag_ink_reads_on_its_chip_in_every_theme() {
        for t in crate::theme::THEMES {
            let p = theme_pal(t.id, t.dark);
            let n = Roles::new(p);
            for tone in [TagTone::Accent, TagTone::Tinted(n.green), TagTone::Tinted(n.red)] {
                let (fill, ink) = TagBadge::new(p, "x").tone(tone).colors();
                let r = crate::theme::contrast(ink, fill);
                assert!(r >= 4.79, "{} {tone:?}: {r:.2}:1", t.id);
                if p.dark {
                    assert!(crate::theme::contrast(fill, p.bg) < 1.5, "{} {tone:?}: the chip is louder than a wash", t.id);
                }
            }
        }
    }

    #[test]
    fn subtask_progress_switches_from_dots_to_segmented_rail_past_five() {
        let p = theme_pal("paper", false);
        let els_5 = run_view(|_, _| {
            let p = theme_pal("paper", false);
            subtask_progress(p, &[true, false, true, false, true], p.acc, Roles::new(p).faint, "sub-5")
        });
        assert!(!els_5.iter().any(|e| e.key.as_deref() == Some("sub-5-rail")), "<= 5 subtasks uses dots, not rail");

        let els_7 = run_view(|_, _| {
            let p = theme_pal("paper", false);
            subtask_progress(p, &[true, true, false, true, false, false, false], p.acc, Roles::new(p).faint, "sub-7")
        });
        let rail = els_7.iter().find(|e| e.key.as_deref() == Some("sub-7-rail")).expect("> 5 subtasks uses compact rail");
        assert_eq!((rail.rect[2], rail.rect[3]), (72.0, 2.0));
        assert_eq!(
            els_7.iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("sub-7-rail-seg:"))).count(),
            7
        );
        let s0 = els_7.iter().find(|e| e.key.as_deref() == Some("sub-7-rail-seg:0")).unwrap();
        let s3 = els_7.iter().find(|e| e.key.as_deref() == Some("sub-7-rail-seg:3")).unwrap();
        assert_eq!(s0.fill, p.ink);
        assert_eq!(s3.fill, Roles::new(p).faint);
    }
}
