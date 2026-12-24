//! Unified modal mini-card (`MiniCard`): Edit Sheet, Kanban Card Preview/Edit, Map Lightbox,
//! and Expanded Preview Table (`P-PRV-04`).
//!
//! Enforces Tarn's mini-card design-system rules structurally:
//! - Built on `dialog_frame` (`radius::DIALOG` 12, `Elevation::Dialog`).
//! - Three borderless bands: **header** (hover area), **body** (not a hover area, so reading and
//!   typing keep chrome invisible), and **footer** (hover area).
//! - Header and footer share one `hover_group_shared` group; hovering anywhere in either band (or
//!   over the bar itself) reveals the single floating top-right `mini_bar` on `motion::zen_spring()`.
//!   Callers may set `pin_actions(true)` while a destructive discard is armed or an error is shown.
//! - Every action is an icon-only `mini_button` (`24 × 24`, `12 pt` icon, `"Action · Key"` tooltip);
//!   text `Button`s and permanently visible standalone close buttons are never used.
//! - The close/cancel (`×`) icon is passed separately and always appended as the **rightmost** button.

use rune::{El, col, row};

use super::dialog::dialog_frame;
use super::mini_bar::{MINI_BAR_H, mini_bar, mini_bar_w};
use crate::theme::Pal;
use crate::ui::tokens::{motion, space};

/// Standard corner padding (`16 pt`) shared across all 4 corners of every `MiniCard`.
pub const MINI_CARD_PAD: f32 = space::PAD_CARD_MODAL;
/// Equal top & right inset (`14 pt`) for the top-right floating `mini_bar` (`14 pt` + `2 pt`
/// `MINI_BAR_PX` puts the rightmost `24 × 24` close button at exact `16 × 16 pt` from the corner).
pub const MINI_CARD_BAR_INSET: f32 = MINI_CARD_PAD - super::mini_bar::MINI_BAR_PX;
/// Standard header height (`56 pt`) vertically centering a `28 pt` top-right `mini_bar` with
/// equal `14 pt` top & right bar inset (`16 pt` to its `24 × 24` inner buttons).
pub const MINI_CARD_HEADER_H: f32 = MINI_BAR_H + 2.0 * MINI_CARD_BAR_INSET;
/// Standard footer height (`52 pt` = `16 pt` top + `20 pt` keycap + `16 pt` bottom) so bottom-left
/// and bottom-right footer items sit `16 × 16 pt` from the bottom corners.
pub const MINI_CARD_FOOTER_H: f32 = 20.0 + 2.0 * MINI_CARD_PAD;
/// Standard right inset for the top-right floating mini-bar inside a mini-card.
pub const MINI_CARD_BAR_PR: f32 = MINI_CARD_BAR_INSET;
/// Standard top inset for the top-right floating mini-bar inside a mini-card header.
pub const MINI_CARD_BAR_PT: f32 = MINI_CARD_BAR_INSET;

/// Builder for a Tarn modal mini-card with shared header/footer hover zones and a top-right
/// icon-only `mini_bar` whose close/cancel (`×`) icon is structurally guaranteed to sit rightmost.
pub struct MiniCard<'a> {
    p: &'a Pal,
    frame_key: String,
    card_key: String,
    hover_group: String,
    actions_key: String,
    actions_zone_key: String,
    label: String,
    width: Option<f32>,
    pin_actions: bool,
    leading: Vec<El>,
    close: Option<El>,
    extra: Vec<El>,
}

impl<'a> MiniCard<'a> {
    /// Starts a modal mini-card keyed `frame_key` (e.g. `"sheet-pop"`, `"lightbox"`) with a shared
    /// hover group for its header, footer, and top-right mini-bar.
    pub fn new(p: &'a Pal, frame_key: impl Into<String>, hover_group: impl Into<String>, label: impl Into<String>) -> Self {
        let frame_key = frame_key.into();
        let hover_group = hover_group.into();
        Self {
            p,
            frame_key,
            card_key: "sheet-card".into(),
            hover_group,
            actions_key: "sheet-actions".into(),
            actions_zone_key: "sheet-actions-zone".into(),
            label: label.into(),
            width: None,
            pin_actions: false,
            leading: Vec::new(),
            close: None,
            extra: Vec::new(),
        }
    }

    /// Sets the inner card column's key (e.g. `"sheet-card"`, `"card-sheet"`, `"lightbox-card"`).
    pub fn card_key(mut self, key: impl Into<String>) -> Self {
        self.card_key = key.into();
        self
    }

    /// Sets the keys for the floating mini-bar and its pinned wrapper.
    pub fn actions_keys(mut self, bar: impl Into<String>, zone: impl Into<String>) -> Self {
        self.actions_key = bar.into();
        self.actions_zone_key = zone.into();
        self
    }

    /// Fixed width for the inner card column (when callers compute an exact dialog width).
    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }

    /// Keeps the mini-bar visible without hover (used when discard is armed or on conflict error).
    pub fn pin_actions(mut self, pin: bool) -> Self {
        self.pin_actions = pin;
        self
    }

    /// Appends an icon-only `mini_button` before the rightmost close/cancel (`×`) icon.
    pub fn action(mut self, btn: El) -> Self {
        self.leading.push(btn);
        self
    }

    /// Sets the close/cancel (`×`) `mini_button`, always placed as the rightmost icon in the bar.
    pub fn close(mut self, btn: El) -> Self {
        self.close = Some(btn);
        self
    }

    /// Adds an extra child inside the card column ahead of header/body/footer (e.g. a hidden focus anchor).
    pub fn anchor(mut self, el: El) -> Self {
        self.extra.push(el);
        self
    }

    /// Right padding a header row should reserve so its title/metadata never collides with a
    /// top-right mini-bar holding `total_buttons` icons (including `×`).
    pub fn actions_reserve(total_buttons: usize) -> f32 {
        mini_bar_w(total_buttons) + space::PX_8
    }

    /// Maximum dialog width inside a window `vw` points wide, preserving standard dialog margins
    /// on both sides (for full-width modal mini-cards such as expanded Preview tables).
    pub fn max_width_in(vw: f32) -> f32 {
        (vw - space::DIALOG_MARGIN_BOTH).max(360.0)
    }

    /// Builds the complete `dialog_frame` mini-card from `header`, `body`, and `footer`.
    /// Both `header` and `footer` are automatically wired into the shared hover group so hovering
    /// anywhere in either band reveals the top-right `mini_bar`; `body` stays outside the group.
    pub fn build(self, header: El, body: El, footer: El) -> El {
        let hover = motion::hover(motion::zen_spring());
        let header = header.hover_group_shared(self.hover_group.clone()).hover_motion(hover, hover);
        let footer = footer.hover_group_shared(self.hover_group.clone()).hover_motion(hover, hover);

        let mut bar = mini_bar(self.p, &self.actions_key);
        for btn in self.leading {
            bar = bar.child(btn);
        }
        if let Some(close) = self.close {
            bar = bar.child(close);
        }
        let bar = bar.group_opacity(if self.pin_actions { 1.0 } else { 0.0 }, 1.0);

        let actions_zone = row()
            .key(self.actions_zone_key)
            .pin(None, Some(MINI_CARD_BAR_PT), Some(MINI_CARD_BAR_PR), None)
            .hover_group_shared(self.hover_group)
            .hover_motion(hover, hover)
            .child(bar);

        let mut inner = col().key(self.card_key);
        if let Some(w) = self.width {
            inner = inner.w(w);
        }
        for a in self.extra {
            inner = inner.child(a);
        }
        inner = inner.child(header).child(body).child(footer);

        dialog_frame(self.p, self.frame_key, None)
            .role("dialog")
            .label(self.label)
            .child(inner)
            .child(actions_zone)
    }
}
