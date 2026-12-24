//! The side panels' type and spacing, taken from omarky's outline panel
//! (`components/Outline.qml`, decision 0008). omarky sizes its chrome from a 12 px base:
//! captions 10 px, small body 11 px, body 12 px, all in the panel family (`styles::nav`).

use rune::{Color, El, TextStyle, row};

use crate::roles::{Roles, mix};
use super::styles::{nav, panel_line};

pub const CAPTION: f32 = 10.0;
pub const BODY_SMALL: f32 = 11.0;
pub const BODY: f32 = 12.0;
/// A caption's distance from the top of its section (`16 pt` on 4 pt grid). Its left edge is the
/// rows' text edge, `TEXT_X`.
pub const CAPTION_Y: f32 = 16.0;
/// From a caption to the first row under it (`8 pt` element gap).
pub const CAPTION_GAP: f32 = 8.0;
/// The room a focused row's ring takes past the row's edge: its 3 point gap and 2 point stroke
/// (`ui::focus_ring`). A side list keeps it clear at both ends, at rest and as a row scrolls in
/// to take focus (RING).
pub const RING_ROOM: f32 = 5.0;
/// The row shade's inset from each side of the panel (aligned with sidebar, SP-01).
pub const INSET: f32 = super::tokens::space::PX_16;
/// A row's text starts here, plus `INDENT` a level (`INSET + 8`, aligned with sidebar, SP-01).
pub const TEXT_X: f32 = INSET + super::tokens::space::PX_8;
pub const INDENT: f32 = 12.0;
/// A row's text ends this far from the panel's right edge.
pub const RIGHT: f32 = INSET + super::tokens::space::PX_8;
const RADIUS: f32 = super::tokens::radius::CONTROL;

/// A row is its text's line plus 12 px.
pub fn row_h(size: f32) -> f32 {
    panel_line(size) + 12.0
}

/// A row's shade: inset `INSET` each side, unified `Highlight::active_fill` when current, and
/// unified hover fill under the pointer. `lead` is the room left of the text for a chevron.
pub fn shade(key: impl Into<String>, size: f32, depth: usize, lead: f32, p: &crate::theme::Pal, current: bool) -> El {
    use super::components::Highlight;
    row()
        .key(key.into())
        .h(row_h(size))
        .mx(INSET)
        .pl(TEXT_X - INSET - lead + depth as f32 * INDENT)
        .pr(RIGHT - INSET)
        .center_y()
        .radius(RADIUS)
        .fill(shade_fill(p, current))
        .hover(if current { Highlight::active_hover_fill(p) } else { Highlight::active_fill(p) })
}

/// A row's fill: unified `Highlight::active_fill` when current.
pub fn shade_fill(p: &crate::theme::Pal, current: bool) -> Color {
    if current { super::components::Highlight::active_fill(p) } else { Color::TRANSPARENT }
}

/// The text colour of a row: the text colour when current, dim at the top level, between dim
/// and faint below it.
pub fn ink(c: &Roles, depth: usize, current: bool) -> Color {
    if current {
        c.text
    } else if depth == 0 {
        c.dim
    } else {
        mix(c.dim, c.faint, 0.5)
    }
}

/// Body text of a row at `depth`: 12 px bold at the top level, 11 px below.
pub fn row_font(depth: usize) -> TextStyle {
    if depth == 0 { nav(BODY, true) } else { nav(BODY_SMALL, false) }
}
