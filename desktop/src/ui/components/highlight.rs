//! Unified keyboard and pointer selection for the entire app (`design/system/DESIGN.md`,
//! `MAP-055`, `BRD-012`).
//!
//! One codepath — [`SelectionStyle`], [`Selectable`] on [`rune::El`], and [`Highlight`] — governs
//! every selectable surface in Tarn with a crisp `1.5 pt` contrast-verified accent border
//! (`>= 3.1:1`), no fill, optional outer accent edge glow (`Settings::outline_blur`), and a `2 pt`
//! outset ring on solid-filled controls, completely independent of pointer hover.

use std::sync::atomic::{AtomicBool, Ordering};

use rune::{Color, El, Shadow, el};

use crate::roles::Roles;
use crate::theme::Pal;
use crate::ui::tokens::{Zone, border, radius};

/// Default corner radius of a spatial selection overlay (`MAP-055`, aligned with `radius::CONTROL`).
pub const GLASS_R: f32 = radius::CONTROL;
/// Default stroke width for unified Fey/Linear accent selection (`1.5 pt`).
pub const SELECTION_STROKE_W: f32 = border::ACTIVE;
/// Outset gap for accent rings around solid-filled controls (`Primary`, `ArmedDestructive`, `Switch`).
pub const SELECTION_OUTSET_GAP: f32 = 2.0;
/// Minimum graphic contrast of the accent selection stroke against its surface (`WCAG 2.4.13`, `MAP-055`).
pub const OUTLINE_MIN_CONTRAST: f32 = 3.1;
/// Subtle Fey-style diffused outer accent edge glow.
pub const SELECTION_GLOW_BLUR: f32 = 10.0;
pub const SELECTION_GLOW_DARK: f32 = 0.22;
pub const SELECTION_GLOW_LIGHT: f32 = 0.12;

static OUTLINE_BLUR: AtomicBool = AtomicBool::new(false);

/// Records this frame's outline blur setting from `Settings::outline_blur`.
pub fn set_outline_blur(on: bool) {
    OUTLINE_BLUR.store(on, Ordering::Relaxed);
}

/// Whether selection outlines render the soft outer accent edge glow.
pub fn outline_blur() -> bool {
    OUTLINE_BLUR.load(Ordering::Relaxed)
}

/// Unified visual specification for keyboard and pointer selection across the app.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectionStyle {
    pub stroke: Color,
    pub stroke_w: f32,
    pub offset: f32,
    pub glow: Option<Shadow>,
    pub lit: f32,
    pub radius: Option<f32>,
}

impl SelectionStyle {
    pub fn accent_for(p: &Pal, surface_bg: Color) -> Color {
        Roles::readable_on(p.acc, surface_bg, OUTLINE_MIN_CONTRAST)
    }

    fn glow_for(p: &Pal, stroke: Color) -> Option<Shadow> {
        outline_blur().then(|| {
            crate::ui::tokens::selection_glow(
                stroke,
                p.dark,
                SELECTION_GLOW_BLUR,
                SELECTION_GLOW_DARK,
                SELECTION_GLOW_LIGHT,
            )
        })
    }

    pub fn standard(p: &Pal, zone: Zone) -> Self {
        let stroke = Self::accent_for(p, zone.bg(p));
        Self {
            stroke,
            stroke_w: SELECTION_STROKE_W,
            offset: -SELECTION_STROKE_W,
            glow: Self::glow_for(p, stroke),
            lit: 1.0,
            radius: None,
        }
    }

    pub fn outset(p: &Pal, zone: Zone) -> Self {
        Self {
            stroke: Self::accent_for(p, zone.bg(p)),
            stroke_w: SELECTION_STROKE_W,
            offset: SELECTION_OUTSET_GAP,
            glow: None,
            lit: 1.0,
            radius: None,
        }
    }

    pub fn input(p: &Pal, zone: Zone) -> Self {
        Self {
            stroke: Self::accent_for(p, zone.bg(p)),
            stroke_w: SELECTION_STROKE_W,
            offset: -SELECTION_STROKE_W,
            glow: None,
            lit: 1.0,
            radius: None,
        }
    }

    pub fn spatial(p: &Pal, c: &Roles) -> Self {
        let stroke = Roles::readable_on(c.accent, c.bg, OUTLINE_MIN_CONTRAST);
        Self {
            stroke,
            stroke_w: SELECTION_STROKE_W,
            offset: 0.0,
            glow: Self::glow_for(p, stroke),
            lit: 1.0,
            radius: None,
        }
    }

    fn scale_color(c: Color, lit: f32) -> Color {
        if lit >= 0.999 { c } else { c.alpha(c.a * lit.clamp(0.0, 1.0)) }
    }

    pub fn resolved_stroke(self) -> Color {
        Self::scale_color(self.stroke, self.lit)
    }

    pub fn resolved_glow(self) -> Option<Shadow> {
        self.glow.map(|mut sh| {
            sh.color = Self::scale_color(sh.color, self.lit);
            sh
        })
    }
}

/// Uniform keyboard & pointer selection extension trait for any Rune element (`El`).
pub trait Selectable: Sized {
    fn selection(self, p: &Pal, zone: Zone) -> Self {
        self.selection_with(SelectionStyle::standard(p, zone))
    }

    fn selection_outset(self, p: &Pal, zone: Zone) -> Self {
        self.selection_with(SelectionStyle::outset(p, zone))
    }

    fn selection_menu(self, p: &Pal) -> Self;

    fn selection_when(self, p: &Pal, zone: Zone, selected: bool) -> Self {
        self.selection_when_with(SelectionStyle::standard(p, zone), selected)
    }

    fn selection_input(self, p: &Pal, zone: Zone, active: bool) -> Self;

    fn selection_with(self, style: SelectionStyle) -> Self;

    fn selection_when_with(self, style: SelectionStyle, selected: bool) -> Self;
}

impl Selectable for El {
    fn selection_menu(self, p: &Pal) -> Self {
        let style = SelectionStyle::standard(p, Zone::Chrome);
        self.no_focus_ring()
            .focus_highlight(p.hover)
            .focus_ring(style.stroke_w, style.offset, style.resolved_stroke())
    }

    fn selection_input(self, p: &Pal, zone: Zone, active: bool) -> Self {
        if !active {
            return self;
        }
        let style = SelectionStyle::input(p, zone);
        let mut e = self.focus_within_ring(style.stroke_w, style.offset, style.resolved_stroke());
        if let Some(r) = style.radius {
            e = e.focus_ring_radius(r);
        }
        e
    }

    fn selection_with(self, style: SelectionStyle) -> Self {
        let mut e = self
            .no_focus_ring()
            .focus_ring(style.stroke_w, style.offset, style.resolved_stroke());
        if let Some(r) = style.radius {
            e = e.focus_ring_radius(r);
        }
        e
    }

    fn selection_when_with(self, style: SelectionStyle, selected: bool) -> Self {
        let mut e = self.no_focus_ring();
        if selected {
            e = e.border(style.stroke_w, style.resolved_stroke());
            if let Some(glow) = style.resolved_glow() {
                e = e.shadow_outside().box_shadow(glow);
            }
        }
        e
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PointerMode {
    Chrome { zone: Zone },
    Menu,
    Controlled { active: bool, zone: Zone },
    Input { active: Option<bool>, zone: Zone },
}

/// Unified highlight builder for both in-place UI chrome controls and spatial selection overlays
/// (Map, Kanban Board, Attachments Gallery).
pub struct Highlight<'a> {
    p: &'a Pal,
    mode: PointerMode,
    style: SelectionStyle,
    hover_fill: Option<Color>,
    rect: [f32; 4],
    rim_key: String,
    rim_scale: f32,
    rim_order: Option<i16>,
}

impl<'a> Highlight<'a> {
    /// Unified active / toggled / current surface fill (`Roles::panel(p).hover`).
    pub fn active_fill(p: &Pal) -> Color {
        Roles::panel(p).hover
    }

    /// Opaque sRGB equivalent of [`Self::active_fill`] composited onto `surface`.
    pub fn active_fill_on(p: &Pal, surface: Color) -> Color {
        let fill = Self::active_fill(p);
        crate::roles::mix(surface, fill.alpha(1.0), fill.a)
    }

    /// Unified hover fill when hovering an already-active control or row.
    pub fn active_hover_fill(p: &Pal) -> Color {
        Roles::panel(p).selected
    }

    /// Opaque sRGB equivalent of [`Self::active_hover_fill`] composited onto `surface`.
    pub fn active_hover_fill_on(p: &Pal, surface: Color) -> Color {
        let fill = Self::active_hover_fill(p);
        crate::roles::mix(surface, fill.alpha(1.0), fill.a)
    }

    /// Unified hairline border for framed active controls.
    pub fn active_border(p: &Pal) -> Color {
        Roles::panel(p).hairline
    }

    /// Applies the unified active-control surface (`active_fill` + `0.5 pt` `active_border`).
    pub fn apply_active_control(e: El, p: &Pal, k: f32) -> El {
        e.fill(Self::active_fill(p)).border(border::HAIRLINE * k, Self::active_border(p))
    }

    fn from_style(p: &'a Pal, mode: PointerMode, style: SelectionStyle, hover_fill: Option<Color>) -> Self {
        Self {
            p,
            mode,
            style,
            hover_fill,
            rect: [0.0; 4],
            rim_key: String::new(),
            rim_scale: 1.0,
            rim_order: None,
        }
    }

    /// Standard UI chrome selection + independent zone hover for `zone`.
    pub fn chrome(p: &'a Pal, zone: Zone) -> Self {
        Self::from_style(p, PointerMode::Chrome { zone }, SelectionStyle::standard(p, zone), Some(zone.hover(p)))
    }

    /// Native menu item selection (`menu.rs`).
    pub fn menu(p: &'a Pal) -> Self {
        Self::from_style(p, PointerMode::Menu, SelectionStyle::standard(p, Zone::Chrome), Some(p.hover))
    }

    /// Externally-indexed list row selection (`Ctrl+K` Command Palette, Tag Picker, Keyboard Help,
    /// Editor Autocomplete).
    pub fn controlled(p: &'a Pal, active: bool) -> Self {
        Self::from_style(
            p,
            PointerMode::Controlled { active, zone: Zone::Chrome },
            SelectionStyle::standard(p, Zone::Chrome),
            None,
        )
    }

    /// Single-line / compound text-input focus-within accent border (`SB-95`, `KBDA11Y`).
    pub fn input(p: &'a Pal) -> Self {
        Self::from_style(
            p,
            PointerMode::Input { active: None, zone: Zone::Chrome },
            SelectionStyle::input(p, Zone::Chrome),
            None,
        )
    }

    /// Spatial sliding selection overlay for Map, Kanban Board, and Attachments Gallery.
    pub fn spatial(prefix: &str, p: &'a Pal, c: &'a Roles, rect: [f32; 4]) -> Self {
        let mut style = SelectionStyle::spatial(p, c);
        style.radius = Some(GLASS_R.min(rect[3] * 0.5));
        Self {
            p,
            mode: PointerMode::Chrome { zone: Zone::Page },
            style,
            hover_fill: None,
            rect,
            rim_key: format!("{prefix}-selection"),
            rim_scale: 1.0,
            rim_order: Some(25),
        }
    }

    /// No-op retained for call-site ergonomics; hover and keyboard selection stay independent.
    pub fn key(self, _key: impl Into<String>) -> Self {
        self
    }

    /// Gates `Highlight::input` on an explicit boolean (`input_focus_ring_when`).
    pub fn when(mut self, active: bool) -> Self {
        if let PointerMode::Input { active: ref mut a, .. } = self.mode {
            *a = Some(active);
        }
        self
    }

    /// Sets only the pointer hover fill, leaving keyboard selection untouched.
    pub fn hover_fill(mut self, color: Color) -> Self {
        self.hover_fill = Some(color);
        self
    }

    /// Overrides the spatial overlay element key (e.g. `"map-selection"`).
    pub fn rim_key(mut self, rim: impl Into<String>) -> Self {
        self.rim_key = rim.into();
        self
    }

    /// Overrides corner radius (clamped to half the spatial rect's height when spatial).
    pub fn radius(mut self, rad: f32) -> Self {
        let clamped = if self.rect[3] > 0.0 { rad.min(self.rect[3] * 0.5) } else { rad };
        self.style.radius = Some(clamped);
        self
    }

    /// Overrides the stroke scale multiplier (e.g. zoom-compensated on Map).
    pub fn rim(mut self, rim: f32) -> Self {
        self.rim_scale = rim;
        self
    }

    /// Sets active alpha intensity (`1.0` focused/active, `0.6` dimmed behind a layer).
    pub fn lit(mut self, lit: f32) -> Self {
        self.style.lit = lit.clamp(0.0, 1.0);
        self
    }

    /// Overrides spatial paint order (`None` lets the caller place elements in tree order).
    pub fn order(mut self, rim: Option<i16>) -> Self {
        self.rim_order = rim;
        self
    }

    /// Applies the configured selection and independent pointer hover to `e`.
    pub fn apply(self, mut e: El) -> El {
        match self.mode {
            PointerMode::Menu => Selectable::selection_menu(e, self.p),
            PointerMode::Controlled { active, .. } => e.selection_when_with(self.style, active),
            PointerMode::Input { active, zone } => {
                if active == Some(false) {
                    return e;
                }
                e.selection_input(self.p, zone, true)
            }
            PointerMode::Chrome { .. } => {
                if let Some(hover) = self.hover_fill {
                    let hc = SelectionStyle::scale_color(hover, self.style.lit);
                    if hc.a > 0.0 {
                        e = e.hover(hc);
                    }
                }
                e.selection_with(self.style)
            }
        }
    }

    /// Exact container-local `[x, y, w, h]` of item `idx` inside a uniform `cols`-wide grid.
    pub fn grid_item_rect(idx: usize, cols: usize, cell_w: f32, cell_h: f32, gap_x: f32, gap_y: f32) -> [f32; 4] {
        let cols = cols.max(1);
        [
            (idx % cols) as f32 * (cell_w + gap_x),
            (idx / cols) as f32 * (cell_h + gap_y),
            cell_w,
            cell_h,
        ]
    }

    /// Builds the persistent spatial selection overlay element: crisp contrast-verified accent
    /// border and optional diffused outer accent edge glow.
    pub fn rim_el(&self) -> El {
        let [x, y, w, h] = self.rect;
        let rad = self.style.radius.unwrap_or_else(|| GLASS_R.min(h * 0.5)).min(h * 0.5);
        let mut e = el()
            .key(self.rim_key.clone())
            .pin(Some(x), Some(y), None, None)
            .size(w, h)
            .radius(rad)
            .border(self.style.stroke_w * self.rim_scale, self.style.resolved_stroke())
            .inert();
        if let Some(mut sh) = self.style.resolved_glow() {
            sh.blur *= self.rim_scale;
            e = e.shadow_outside().box_shadow(sh);
        }
        if let Some(ord) = self.rim_order {
            e = e.paint_order(ord);
        }
        e
    }
}
