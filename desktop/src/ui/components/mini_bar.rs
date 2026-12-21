//! Unified floating toolbar background and mini-bar buttons (`SP-02`, `LK-10`, `LK-13`).
//!
//! Shared by preview block actions, map cards, the edit sheet, the map zoom HUD, and the map
//! add-toolbar. `mini_button` / `mini_button_at` delegate directly to [`IconButton`] so every
//! 24 × 24 icon button shares one implementation.

use rune::{Color, El, Icon, row};

use super::icon_button::{IconButton, IconButtonSize, ToggleKind};
use crate::theme::Pal;
use crate::ui::tokens::{Elevation, Zone, radius, size, space, state};

pub const MINI_BTN: f32 = size::MINI_BTN;
#[allow(dead_code)]
pub const MINI_ICON: f32 = size::MINI_ICON;
pub const MINI_BAR_H: f32 = size::MINI_BAR_H;
pub const MINI_BAR_PX: f32 = size::MINI_BAR_PX;
pub const MINI_BAR_GAP: f32 = size::MINI_BAR_GAP;
pub const MINI_BAR_RADIUS: f32 = radius::CONTROL;
pub const MINI_BTN_RADIUS: f32 = radius::INNER;

/// Primary floating toolbar geometry — shared by the Edit/Source formatting bar and the Canvas
/// bottom tool bar so both match the 40 pt window title bar height (`size::TITLEBAR_H`), padding,
/// gap, `IconButtonSize::Md` target (`28 × 28`), and separator rhythm.
pub const TOOLBAR_H: f32 = size::TITLEBAR_H;
pub const TOOLBAR_PX: f32 = space::PX_4;
pub const TOOLBAR_GAP: f32 = space::PX_2;
pub const TOOLBAR_SEP_H: f32 = 16.0;
pub const TOOLBAR_SEP_MX: f32 = 5.0;
pub const TOOLBAR_RADIUS: f32 = radius::CONTROL;

/// Width of a primary 40 pt [`toolbar_bar`] holding `buttons` `IconButtonSize::Md` controls and
/// `seps` [`toolbar_sep`] dividers.
pub fn toolbar_bar_w(buttons: usize, seps: usize) -> f32 {
    let items = buttons + seps;
    2.0 * TOOLBAR_PX
        + buttons as f32 * size::CONTROL_PANEL
        + seps as f32 * (1.0 + 2.0 * TOOLBAR_SEP_MX)
        + items.saturating_sub(1) as f32 * TOOLBAR_GAP
}

/// Width of a floating action mini-bar holding `n` uniform icon buttons.
pub fn mini_bar_w(n: usize) -> f32 {
    2.0 * MINI_BAR_PX + n as f32 * MINI_BTN + n.saturating_sub(1) as f32 * MINI_BAR_GAP
}

/// Shared floating toolbar backing (mini-bars, formatting toolbar, toasts, notices and canvas
/// HUD): the opaque page background, so nothing under a bar reads through its buttons, a 1 pt
/// border, and `Elevation::Toolbar` scaled by `k`.
pub fn toolbar_surface(e: El, p: &Pal, k: f32) -> El {
    Elevation::Toolbar.apply(e.fill(p.bg).border(k, p.line), p, k)
}

/// Shared primary 40 pt toolbar row (without surface backing, for bars whose backing reveals on
/// scroll such as the Edit/Source formatting bar).
pub fn toolbar_row(key: &str) -> El {
    row()
        .key(key)
        .h(TOOLBAR_H)
        .px(TOOLBAR_PX)
        .gap(TOOLBAR_GAP)
        .center_y()
        .radius(TOOLBAR_RADIUS)
        .role("toolbar")
        .focus_group()
}

/// Shared floating primary 40 pt toolbar container (same height, surface, padding, gap, and
/// `IconButtonSize::Md` scale as the Edit/Source formatting bar and the 40 pt window title bar).
pub fn toolbar_bar(p: &Pal, key: &str) -> El {
    toolbar_surface(toolbar_row(key), p, 1.0)
}

/// Standard separator for a primary 40 pt [`toolbar_bar`].
pub fn toolbar_sep(p: &Pal, key: &str) -> El {
    super::chrome::bar_sep(p, key, TOOLBAR_SEP_H).mx(TOOLBAR_SEP_MX)
}

/// Shared floating mini-toolbar container (preview blocks, map cards, edit sheet, HUD), scaled by `k`.
/// Uses `role("toolbar").focus_group()` so any tabbable mini-bar acts as one composite Tab stop
/// with Left/Right arrow navigation between its buttons, matching the top bar (`right-zone`).
pub fn mini_bar_at(p: &Pal, key: &str, k: f32) -> El {
    toolbar_surface(
        row()
            .key(key)
            .h(MINI_BAR_H * k)
            .px(MINI_BAR_PX * k)
            .gap(MINI_BAR_GAP * k)
            .center_y()
            .radius(MINI_BAR_RADIUS * k)
            .role("toolbar")
            .focus_group(),
        p,
        k,
    )
}

/// Shared floating mini-toolbar container at 1× scale.
pub fn mini_bar(p: &Pal, key: &str) -> El {
    mini_bar_at(p, key, 1.0)
}

/// Uniform icon-only button for a floating mini-bar at scale `k`, delegating directly to
/// [`IconButton`] (`IconButtonSize::Sm`, `Zone::Page`, concentric `inner_radius`).
pub fn mini_button_at(p: &Pal, key: &str, glyph: &'static Icon, help: &str, tint: Option<(Color, Color)>, k: f32) -> El {
    let mut b = IconButton::new(p, key, glyph, help)
        .size(IconButtonSize::Sm)
        .zone(Zone::Page)
        .inner_radius()
        .scale(k)
        .cursor_pointer(true);
    if let Some((rest, hot)) = tint {
        b = b.tint(rest, hot);
    }
    b.el()
}

/// Uniform `24 × 24` icon-only button for a floating mini-bar, with tooltip.
pub fn mini_button(p: &Pal, key: &str, glyph: &'static Icon, help: &str, tint: Option<(Color, Color)>) -> El {
    mini_button_at(p, key, glyph, help, tint, 1.0)
}

/// Uniform toggle icon button for a floating mini-bar at scale `k`, delegating directly to
/// [`IconButton`] (`IconButtonSize::Sm`, `Zone::Page`, concentric `inner_radius`,
/// `ToggleKind::AccentSwitch`).
#[allow(dead_code)]
pub fn mini_toggle_at<'a>(
    p: &'a Pal,
    key: impl Into<String>,
    glyph: &'static Icon,
    help: impl Into<String>,
    active: bool,
    k: f32,
) -> IconButton<'a> {
    IconButton::new(p, key, glyph, help)
        .size(IconButtonSize::Sm)
        .zone(Zone::Page)
        .inner_radius()
        .toggle(ToggleKind::AccentSwitch(active))
        .scale(k)
        .cursor_pointer(true)
}

/// Uniform `24 × 24` toggle icon button for a floating mini-bar, with tooltip and active wash.
#[allow(dead_code)]
pub fn mini_toggle<'a>(
    p: &'a Pal,
    key: impl Into<String>,
    glyph: &'static Icon,
    help: impl Into<String>,
    active: bool,
) -> IconButton<'a> {
    mini_toggle_at(p, key, glyph, help, active, 1.0)
}

/// Disabled opacity for mini-bar buttons (matches `state::DISABLED_CONTENT`, 38%).
#[allow(dead_code)]
pub const MINI_DISABLED_ALPHA: f32 = state::DISABLED_CONTENT;

/// Vertical gap between a text selection and its floating action mini-bar (`6 pt`, `P-ZEN-03`).
pub const SEL_BAR_GAP: f32 = space::PX_6;

/// Window placement and flip state for a selection-anchored floating `mini_bar` (`P-ZEN-03`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectionBarPlacement {
    pub x: f32,
    pub y: f32,
    pub flipped_below: bool,
}

/// Computes window coordinates for a `mini_bar` (`28 pt` tall, `bar_w` wide) anchored `6 pt`
/// above selection start (`first`), flipping `6 pt` below when near the top edge of `bounds`
/// (`[x, y, w, h]` of `doc-scroll` in window points). Returns `None` if the selection is outside
/// `bounds`.
pub fn selection_bar_pos(
    first: [f32; 4],
    last: [f32; 4],
    bar_w: f32,
    bounds: [f32; 4],
) -> Option<SelectionBarPlacement> {
    let [sx, sy, _sw, sh] = first;
    let [_, ly, _, lh] = last;
    let [bx, by, bw, bh] = bounds;
    if bw <= 0.0 || bh <= 0.0 || sh <= 0.0 {
        return None;
    }
    if ly + lh <= by || sy >= by + bh {
        return None;
    }
    let margin = space::PX_8;
    let gap = SEL_BAR_GAP;
    let bar_h = MINI_BAR_H;
    let min_x = bx + margin;
    let max_x = (bx + bw - margin - bar_w).max(min_x);
    let x = sx.clamp(min_x, max_x);

    let top_limit = by + SEL_BAR_GAP;
    let bottom_limit = (by + bh - margin).max(top_limit + bar_h);
    let above_y = sy - gap - bar_h;
    if sy >= by && above_y >= top_limit && above_y + bar_h <= bottom_limit {
        return Some(SelectionBarPlacement { x, y: above_y, flipped_below: false });
    }

    let below_first = sy + sh + gap;
    let below_last = ly + lh + gap;
    let raw_below = if (ly - sy).abs() >= 1.0 && below_last >= top_limit && below_last + bar_h <= bottom_limit {
        below_last
    } else {
        below_first
    };
    let y = raw_below.clamp(top_limit, (bottom_limit - bar_h).max(top_limit));
    Some(SelectionBarPlacement { x, y, flipped_below: true })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_bar_places_6pt_above_and_flips_below_near_top_edge() {
        let bounds = [0.0, 40.0, 1280.0, 760.0];
        let w = mini_bar_w(4);

        let mid = selection_bar_pos([300.0, 200.0, 120.0, 24.0], [300.0, 200.0, 120.0, 24.0], w, bounds).unwrap();
        assert!(!mid.flipped_below);
        assert_eq!(mid.x, 300.0);
        assert!((200.0 - (mid.y + MINI_BAR_H) - SEL_BAR_GAP).abs() < 1e-4);

        let near_top = selection_bar_pos([300.0, 52.0, 120.0, 24.0], [300.0, 52.0, 120.0, 24.0], w, bounds).unwrap();
        assert!(near_top.flipped_below);
        assert!((near_top.y - (52.0 + 24.0 + SEL_BAR_GAP)).abs() < 1e-4);

        let right_edge = selection_bar_pos([1240.0, 200.0, 30.0, 24.0], [1240.0, 200.0, 30.0, 24.0], w, bounds).unwrap();
        assert!(right_edge.x + w <= 1280.0 - 8.0 + 1e-4);

        assert!(selection_bar_pos([300.0, 10.0, 120.0, 20.0], [300.0, 10.0, 120.0, 20.0], w, bounds).is_none());
        assert!(selection_bar_pos([300.0, 820.0, 120.0, 20.0], [300.0, 820.0, 120.0, 20.0], w, bounds).is_none());
    }
}
