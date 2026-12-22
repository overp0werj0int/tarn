//! Unified side-panel & chrome micro-components:
//! - [`panel_card`]: rounded elevated panel card shared by docked Sidebar `shelf` (`Elevation::Card`)
//!   and Zen floating `zen-tabs-card` (`Elevation::Popup`).
//! - [`section_header`]: 10 pt uppercase small-caps section header (Sidebar, Outline, Settings,
//!   Menus, Tag Picker).
//! - [`active_bar`]: 2 pt left accent indicator pill (4× across Sidebar tabs, TOC, folders, notes).
//! - [`branch_bar`]: 3 × 12 / 3 × 14 branch-colour bar (Menus, Card Sheet, Outline, Board headers).
//! - [`panel_scroll`]: side-panel scroll container with `SCROLL_FADE_PANEL` and `RING_ROOM` margin.

use rune::{Color, El, ScrollSpec, col, el};

use crate::roles::Roles;
use crate::theme::Pal;
use crate::ui::panel;
use crate::ui::styles;
use crate::ui::tokens::{Elevation, border, radius, space};

/// Border thickness of an elevated panel card (`0.5 pt` Linear hairline).
pub const CARD_BORDER: f32 = border::HAIRLINE;

/// Elevated side-panel card shell (`p.side` fill, `radius::DIALOG`, `1 pt` panel hairline,
/// rounded inner clip), shared by the docked Open-notes shelf (`Elevation::Card`) and the Zen
/// floating Open-notes card (`Elevation::Popup`).
pub fn panel_card(p: &Pal, key: impl Into<String>, elevation: Elevation, inner: El) -> El {
    let c = Roles::panel(p);
    let inner_r = (radius::DIALOG - CARD_BORDER).max(0.0);
    elevation.apply(
        col()
            .key(key.into())
            .min_h(0.0)
            .fill(p.side)
            .radius(radius::DIALOG)
            .border(CARD_BORDER, c.hairline)
            .border_layout()
            .child(inner.w_full().min_h(0.0).clip_rounded(inner_r)),
        p,
        1.0,
    )
}

/// Side-panel vertical scroll container with consistent `SCROLL_FADE_PANEL` and `RING_ROOM` margin.
/// Callers that fill remaining vertical space chain `.grow(1.0)`; height-capped drawers chain `.max_h(...)`.
pub fn panel_scroll(key: impl Into<String>, body: El) -> El {
    col()
        .key(key.into())
        .min_h(0.0)
        .w_full()
        .scroll(ScrollSpec { stick_bottom: false })
        .scroll_fade(rune::ScrollFade::strength(space::SCROLL_FADE_PANEL).full_at(1.0).linear())
        .scroll_margin(panel::RING_ROOM)
        .child(body)
}

/// 10 pt uppercase small-caps section header with optional leading icon and right-aligned count,
/// unifying Sidebar, Outline, Tag Picker, and Menu picker captions.
pub fn section_header(p: &Pal, title: &str, nav_font: bool) -> El {
    styles::caption(title, nav_font, p)
}

/// 2 pt left active-indicator accent pill pinned to the left edge of a sidebar tab, tree row,
/// folder, or outline entry.
pub fn active_bar(key: impl Into<String>, color: Color, top_bottom_inset: f32) -> El {
    el().key(key.into())
        .w(2.0)
        .radius(1.0)
        .fill(color)
        .pin(Some(0.0), Some(top_bottom_inset), None, Some(top_bottom_inset))
        .inert()
}

/// 3 pt wide vertical branch-colour pill bar (`3 × h`, `radius(1.5)`) shared across Board column
/// headers, Menus, Card Mini-Window, and Outline headings.
pub fn branch_bar(color: Color, h: f32) -> El {
    el().size(3.0, h).radius(1.5).fill(color)
}
