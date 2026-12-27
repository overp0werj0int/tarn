//! Unified circular progress indicator (`ProgressCircle`).
//!
//! Used across every Kanban view (`Columns`, `Dense`, `Strips`, `Lens`, `Swimlanes`, dragged
//! headers) and the Card Mini-Window for column stage progression, single-task completion, and
//! multitask subtask completion.
//!
//! Visual contract (zero checkmarks anywhere):
//! - `0%` (`fraction <= 0.001`): hollow outer ring.
//! - `0% < fraction < 100%`: outer ring + clockwise inner sectoral wedge starting at 12 o'clock.
//! - `100%` (`fraction >= 0.999`): outer ring + full inner filled circle (concentric with sectors).

use std::f32::consts::{FRAC_PI_2, TAU};

use rune::{Anim, Color, Cursor, El, LineCap, Shape, Tx, row};

use crate::app::App;
use crate::board;
use crate::roles::Roles;
use crate::ui::tokens::radius;

/// Locked size presets for [`ProgressCircle`] (at most 2 sizes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgressCircleSize {
    /// `12 pt` compact circle for task rows, subtask footers, and the Card Mini-Window pill.
    Sm,
    /// `14 pt` standard circle for column headers, folded rails, open dense titles, and rich cards.
    Md,
}

impl ProgressCircleSize {
    pub const fn px(self) -> f32 {
        match self {
            Self::Sm => 12.0,
            Self::Md => 14.0,
        }
    }
}

/// Deterministic 6-hue color for a column's progress circle (invariant under column reordering),
/// contrast-lifted to `>= 3.2:1` on `bg`.
pub fn column_progress_color(c: &Roles, label: &str, is_done_col: bool, bg: Color) -> Color {
    let raw = match board::column_hue_index(label, is_done_col) {
        0 => c.green,
        1 => c.orange,
        2 => c.magenta,
        3 => c.cyan,
        4 => c.yellow,
        _ => c.blue,
    };
    Roles::readable_on(raw, bg, 3.2)
}

/// Semantic color for a task/card progress circle (`0%` blue hollow, partial orange sectoral
/// wedge, `100%` green ring + filled inner circle), contrast-lifted to `>= 3.2:1` on `bg`.
pub fn task_progress_color(c: &Roles, fraction: f32, bg: Color) -> Color {
    let raw = if fraction >= 0.999 {
        c.green
    } else if fraction > 0.001 {
        c.orange
    } else {
        c.blue
    };
    Roles::readable_on(raw, bg, 3.2)
}

/// Rounded percentage string (`"0%"`..`"100%"`) for accessible labels on progress circles.
pub fn progress_pct_label(fraction: f32) -> String {
    format!("{}%", (fraction.clamp(0.0, 1.0) * 100.0).round() as u32)
}

fn circle_points(cx: f32, cy: f32, r: f32, steps: usize) -> Vec<[f32; 2]> {
    (0..steps)
        .map(|i| {
            let a = (i as f32 / steps as f32) * TAU;
            [cx + r * a.cos(), cy + r * a.sin()]
        })
        .collect()
}

/// Renders a crisp vector [`ProgressCircle`] with zero checkmarks:
/// - `<= 0.001`: hollow outer ring
/// - `0.001..0.999`: outer ring + clockwise 12-o'clock inner sectoral wedge
/// - `>= 0.999`: outer ring + full inner filled circle
pub fn progress_circle(fraction: f32, color: Color, size: ProgressCircleSize) -> El {
    let frac = fraction.clamp(0.0, 1.0);
    let sz = size.px();
    let k = sz / 14.0;
    let cx = 7.0 * k;
    let cy = 7.0 * k;
    let r = 5.6 * k;
    let r_in = 3.5 * k;
    let sw = 1.4 * k;

    let mut shape = Shape::new().stroke_with(circle_points(cx, cy, r, 32), true, sw, LineCap::Round, color);
    if frac >= 0.999 {
        shape = shape.fill(circle_points(cx, cy, r_in, 32), color);
    } else if frac > 0.001 {
        let sweep = frac * TAU;
        let steps = ((frac * 28.0).ceil() as usize).max(4);
        let mut pts = Vec::with_capacity(steps + 2);
        pts.push([cx, cy]);
        for i in 0..=steps {
            let a = -FRAC_PI_2 + sweep * (i as f32 / steps as f32);
            pts.push([cx + r_in * a.cos(), cy + r_in * a.sin()]);
        }
        shape = shape.fill(pts, color);
    }

    rune::canvas(shape).size(sz, sz).inert()
}

/// Keyed, accessibility-labeled [`progress_circle`] wrapper (used for column stage indicators).
pub fn progress_circle_labeled(
    key: impl Into<String>,
    label: impl Into<String>,
    fraction: f32,
    color: Color,
    size: ProgressCircleSize,
) -> El {
    row()
        .key(key.into())
        .size(size.px(), size.px())
        .center()
        .label(label.into())
        .child(progress_circle(fraction, color, size))
}

/// Interactive task [`ProgressCircle`] toggle button (18 × 18 pt hit target, hover wash, pointer
/// click without stealing Tab focus from board columns).
#[allow(clippy::too_many_arguments)]
pub fn progress_circle_toggle(
    c: &Roles,
    key: impl Into<String>,
    fraction: f32,
    color: Color,
    size: ProgressCircleSize,
    aria_label: impl Into<String>,
    tooltip: impl Into<String>,
    editable: bool,
    hover_anim: Anim,
    on_toggle: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let glyph = progress_circle(fraction, color, size);
    let hit_sz = match size {
        ProgressCircleSize::Sm => 18.0,
        ProgressCircleSize::Md => 20.0,
    };
    let mut hit = row()
        .key(key.into())
        .size(hit_sz, hit_sz)
        .center()
        .radius(radius::INNER)
        .role("checkbox")
        .checked(fraction >= 0.999)
        .label(aria_label.into())
        .child(glyph);
    if editable {
        hit = hit
            .cursor(Cursor::Pointer)
            .help(tooltip.into())
            .hover(c.hover)
            .hover_motion(hover_anim, hover_anim)
            .on_press(on_toggle);
    }
    hit
}
