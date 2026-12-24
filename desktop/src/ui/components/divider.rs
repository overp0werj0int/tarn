//! Canonical hairline divider (`Divider`) with parameterized edge fading into card/panel padding.
//!
//! Replaces raw edge-to-edge `border_sides` hairlines inside cards, modals, and menus so every
//! divider stops cleanly at the container's padding (`PAD_CARD_COMPACT` 8 pt for `Sm`,
//! `PAD_CARD_MODAL` 16 pt for `Md`) and fades its colour smoothly toward that padding.

use rune::{Color, El, col, el, row};

use crate::theme::Pal;
use crate::ui::tokens::{border, space, state};

/// Divider scale tier (locked to 2 sizes: `Sm` for compact cards/menus, `Md` for modal dialogs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DividerSize {
    /// Compact card / menu divider: `8 pt` (`PAD_CARD_COMPACT`) padding inset and `48 pt` edge fade.
    Sm,
    /// Modal dialog divider (`Ctrl+K`, `?` Help, Tag Picker, Settings): `16 pt` (`PAD_CARD_MODAL`)
    /// padding inset and `96 pt` edge fade.
    Md,
}

impl DividerSize {
    pub const fn inset(self) -> f32 {
        match self {
            DividerSize::Sm => space::PAD_CARD_COMPACT,
            DividerSize::Md => space::PAD_CARD_MODAL,
        }
    }

    pub const fn fade_px(self) -> f32 {
        match self {
            DividerSize::Sm => space::DIVIDER_FADE_SM,
            DividerSize::Md => space::DIVIDER_FADE_MD,
        }
    }
}

/// Orientation of a [`Divider`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DividerOrientation {
    Horizontal,
    Vertical,
}

/// Parameterized edge-fading curve and distances (in logical points) along a [`Divider`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)]
pub enum DividerFade {
    /// Crisp uniform hairline with no fade at either end.
    None,
    /// Symmetric cubic-eased fade of `px` points at both ends (`El::clip_fade`).
    Smooth(f32),
    /// Symmetric linear fade of `px` points at both ends (`El::clip_fade_linear`).
    Linear(f32),
    /// Independent start (left/top) and end (right/bottom) fade distances in points.
    Ends { start: f32, end: f32, linear: bool },
}

#[allow(dead_code)]
impl DividerFade {
    pub const fn none() -> Self {
        DividerFade::None
    }

    pub const fn smooth(px: f32) -> Self {
        DividerFade::Smooth(px)
    }

    pub const fn linear(px: f32) -> Self {
        DividerFade::Linear(px)
    }

    pub const fn ends(start: f32, end: f32) -> Self {
        DividerFade::Ends { start, end, linear: false }
    }

    pub const fn ends_linear(start: f32, end: f32) -> Self {
        DividerFade::Ends { start, end, linear: true }
    }

    fn resolve(self) -> (f32, f32, bool) {
        match self {
            DividerFade::None => (0.0, 0.0, false),
            DividerFade::Smooth(px) => (px.max(0.0), px.max(0.0), false),
            DividerFade::Linear(px) => (px.max(0.0), px.max(0.0), true),
            DividerFade::Ends { start, end, linear } => (start.max(0.0), end.max(0.0), linear),
        }
    }
}

/// Builder for Tarn's canonical horizontal and vertical hairline divider.
pub struct Divider<'a> {
    p: &'a Pal,
    orientation: DividerOrientation,
    size: DividerSize,
    key: Option<String>,
    color: Option<Color>,
    thickness: f32,
    length: Option<f32>,
    inset_start: f32,
    inset_end: f32,
    slot: Option<f32>,
    fade: DividerFade,
    edge_alpha: f32,
}

impl<'a> Divider<'a> {
    /// Horizontal hairline divider, defaulting to `DividerSize::Md` (`16 pt` padding inset,
    /// `96 pt` slow smooth fade toward `state::DIVIDER_EDGE_ALPHA` at both ends).
    pub fn horizontal(p: &'a Pal) -> Self {
        let size = DividerSize::Md;
        Self {
            p,
            orientation: DividerOrientation::Horizontal,
            size,
            key: None,
            color: None,
            thickness: border::HAIRLINE,
            length: None,
            inset_start: size.inset(),
            inset_end: size.inset(),
            slot: None,
            fade: DividerFade::Smooth(size.fade_px()),
            edge_alpha: state::DIVIDER_EDGE_ALPHA,
        }
    }

    /// Vertical hairline divider (`height = None` stretches to `h_full()`). Defaults to `Sm` with
    /// zero inset and crisp ends for compact toolbar separators; call `.fade(...)` or `.fade_ends(...)`
    /// for fading vertical rail/pane dividers.
    pub fn vertical(p: &'a Pal, height: Option<f32>) -> Self {
        Self {
            p,
            orientation: DividerOrientation::Vertical,
            size: DividerSize::Sm,
            key: None,
            color: None,
            thickness: border::HAIRLINE,
            length: height,
            inset_start: 0.0,
            inset_end: 0.0,
            slot: None,
            fade: DividerFade::None,
            edge_alpha: state::DIVIDER_EDGE_ALPHA,
        }
    }

    /// Selects a size tier (`Sm` or `Md`), updating both default inset and fade distance.
    pub fn size(mut self, size: DividerSize) -> Self {
        self.size = size;
        self.inset_start = size.inset();
        self.inset_end = size.inset();
        self.fade = DividerFade::Smooth(size.fade_px());
        self
    }

    /// Compact tier (`8 pt` inset, `24 pt` smooth edge fade) for menus, popups, and compact cards.
    pub fn sm(self) -> Self {
        self.size(DividerSize::Sm)
    }

    /// Modal tier (`16 pt` inset, `32 pt` smooth edge fade) for modal dialogs (`Ctrl+K`, `?`, Settings).
    pub fn md(self) -> Self {
        self.size(DividerSize::Md)
    }

    /// Optional element key attached to the drawn hairline element.
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// Overrides the hairline color (defaults to `border::divider(p)`).
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Minimum residual opacity ratio (`0.0..=1.0`) reached at faded ends (defaults to
    /// `state::DIVIDER_EDGE_ALPHA`, so faded ends stay softly visible instead of dropping to 0).
    #[allow(dead_code)]
    pub fn edge_alpha(mut self, ratio: f32) -> Self {
        self.edge_alpha = ratio.clamp(0.0, 1.0);
        self
    }

    /// Overrides the hairline thickness in points (defaults to `border::HAIRLINE` = `0.5 pt`).
    #[allow(dead_code)]
    pub fn thickness(mut self, px: f32) -> Self {
        self.thickness = px;
        self
    }

    /// Symmetric start and end inset from the container edge (in points).
    pub fn inset(mut self, px: f32) -> Self {
        self.inset_start = px;
        self.inset_end = px;
        self
    }

    /// Independent start (left/top) and end (right/bottom) inset from container edges.
    #[allow(dead_code)]
    pub fn inset_ends(mut self, start: f32, end: f32) -> Self {
        self.inset_start = start;
        self.inset_end = end;
        self
    }

    /// Centers the hairline inside a fixed cross-axis slot (e.g. `MENU_SEP_H` = `8 pt` in menus).
    pub fn slot(mut self, px: f32) -> Self {
        self.slot = Some(px);
        self
    }

    /// Sets the edge-fading mode and distances.
    pub fn fade(mut self, fade: DividerFade) -> Self {
        self.fade = fade;
        self
    }

    /// Symmetric smooth edge fade of `px` points at both ends.
    #[allow(dead_code)]
    pub fn fade_px(self, px: f32) -> Self {
        self.fade(DividerFade::smooth(px))
    }

    /// Asymmetric smooth edge fade (`start` = left/top, `end` = right/bottom).
    #[allow(dead_code)]
    pub fn fade_ends(self, start: f32, end: f32) -> Self {
        self.fade(DividerFade::ends(start, end))
    }

    /// Disables edge fading for a crisp uniform hairline.
    pub fn solid(self) -> Self {
        self.fade(DividerFade::none())
    }

    fn build_bar(&self, stretch_main: bool) -> El {
        let color = self.color.unwrap_or_else(|| border::divider(self.p));
        let t = self.thickness;
        let (f_start, f_end, linear) = self.fade.resolve();
        let edge = self.edge_alpha.clamp(0.0, 1.0);
        let has_fade = (f_start > 0.0 || f_end > 0.0) && edge < 1.0;

        let mut bar = match self.orientation {
            DividerOrientation::Horizontal => {
                if has_fade {
                    // When pinned on both left & right (`!stretch_main`), omit `w_full()` on the
                    // pinned wrapper so `pin(left, _, right, _)` determines its exact inset width.
                    let make_clip = |e: El| {
                        if linear {
                            e.clip_fade_linear(f_start, 0.0, f_end, 0.0)
                        } else {
                            e.clip_fade(f_start, 0.0, f_end, 0.0)
                        }
                    };
                    if edge > 0.0 {
                        let a_full = color.a;
                        let a_base = a_full * edge;
                        let a_top = ((a_full - a_base) / (1.0 - a_base).max(1e-4)).clamp(0.0, 1.0);
                        let mut host = el().h(t);
                        if stretch_main {
                            host = host.w_full();
                        } else if let Some(w) = self.length {
                            host = host.w(w);
                        }
                        let base = el()
                            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                            .fill(Color { a: a_base, ..color });
                        let faded = make_clip(row().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)))
                            .child(el().w_full().h(t).fill(Color { a: a_top, ..color }));
                        host.child(base).child(faded)
                    } else {
                        let mut clip = row().h(t);
                        if stretch_main {
                            clip = clip.w_full();
                        } else if let Some(w) = self.length {
                            clip = clip.w(w);
                        }
                        make_clip(clip).child(el().w_full().h(t).fill(color))
                    }
                } else {
                    let mut line = el().h(t).fill(color);
                    if stretch_main {
                        line = line.w_full();
                    } else if let Some(w) = self.length {
                        line = line.w(w);
                    }
                    line
                }
            }
            DividerOrientation::Vertical => {
                if has_fade {
                    let make_clip = |e: El| {
                        if linear {
                            e.clip_fade_linear(0.0, f_start, 0.0, f_end)
                        } else {
                            e.clip_fade(0.0, f_start, 0.0, f_end)
                        }
                    };
                    if edge > 0.0 {
                        let a_full = color.a;
                        let a_base = a_full * edge;
                        let a_top = ((a_full - a_base) / (1.0 - a_base).max(1e-4)).clamp(0.0, 1.0);
                        let mut host = el().w(t);
                        if let Some(h) = self.length {
                            host = host.h(h);
                        } else if stretch_main {
                            host = host.h_full();
                        }
                        let base = el()
                            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                            .fill(Color { a: a_base, ..color });
                        let faded = make_clip(col().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)))
                            .child(el().w(t).h_full().fill(Color { a: a_top, ..color }));
                        host.child(base).child(faded)
                    } else {
                        let mut clip = col().w(t);
                        if let Some(h) = self.length {
                            clip = clip.h(h);
                        } else if stretch_main {
                            clip = clip.h_full();
                        }
                        make_clip(clip).child(el().w(t).h_full().fill(color))
                    }
                } else {
                    let mut line = el().w(t).fill(color);
                    if let Some(h) = self.length {
                        line = line.h(h);
                    } else if stretch_main {
                        line = line.h_full();
                    }
                    line
                }
            }
        };

        if let Some(key) = &self.key {
            bar = bar.key(key.clone());
        }
        bar
    }

    /// Builds the divider as a normal flow element.
    pub fn el(self) -> El {
        let has_inset = self.inset_start > 0.0 || self.inset_end > 0.0;
        let bar = self.build_bar(true);
        match self.orientation {
            DividerOrientation::Horizontal => {
                if self.slot.is_some() || has_inset {
                    row()
                        .w_full()
                        .h(self.slot.unwrap_or(self.thickness))
                        .pl(self.inset_start)
                        .pr(self.inset_end)
                        .center_y()
                        .inert()
                        .child(bar)
                } else {
                    bar.inert()
                }
            }
            DividerOrientation::Vertical => {
                if self.slot.is_some() || has_inset {
                    let mut c = col()
                        .w(self.slot.unwrap_or(self.thickness))
                        .pt(self.inset_start)
                        .pb(self.inset_end)
                        .items_center()
                        .inert();
                    if self.length.is_none() {
                        c = c.h_full();
                    }
                    c.child(bar)
                } else {
                    bar
                }
            }
        }
    }

    /// Pins a horizontal divider flush to the bottom edge of its parent, inset from left and right
    /// padding with zero added layout height.
    pub fn pin_bottom(self) -> El {
        debug_assert_eq!(self.orientation, DividerOrientation::Horizontal);
        self.build_bar(false)
            .pin(Some(self.inset_start), None, Some(self.inset_end), Some(0.0))
            .inert()
    }

    /// Pins a horizontal divider flush to the top edge of its parent, inset from left and right
    /// padding with zero added layout height.
    pub fn pin_top(self) -> El {
        debug_assert_eq!(self.orientation, DividerOrientation::Horizontal);
        self.build_bar(false)
            .pin(Some(self.inset_start), Some(0.0), Some(self.inset_end), None)
            .inert()
    }

    /// Pins a vertical divider flush to the right edge of its parent, inset from top and bottom
    /// padding with zero added layout width.
    #[allow(dead_code)]
    pub fn pin_right(self) -> El {
        debug_assert_eq!(self.orientation, DividerOrientation::Vertical);
        self.build_bar(false)
            .pin(None, Some(self.inset_start), Some(0.0), Some(self.inset_end))
            .inert()
    }

    /// Pins a vertical divider flush to the left edge of its parent, inset from top and bottom
    /// padding with zero added layout width.
    #[allow(dead_code)]
    pub fn pin_left(self) -> El {
        debug_assert_eq!(self.orientation, DividerOrientation::Vertical);
        self.build_bar(false)
            .pin(Some(0.0), Some(self.inset_start), None, Some(self.inset_end))
            .inert()
    }
}
