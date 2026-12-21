//! Unified keyboard and pointer selection for the entire app (`design/system/DESIGN.md`,
//! `MAP-055`, `BRD-012`).
//!
//! One configurable codepath — [`SelectionStyle`], the [`Selectable`] extension trait on
//! [`rune::El`], and the [`Highlight`] builder — governs every selectable surface in Tarn
//! using a Fey / Linear-inspired accent language completely independent of pointer hover:
//! - Crisp `1.5 pt` contrast-verified accent border (`>= 3.1:1` on every light and dark theme).
//! - No fill: the border alone marks the selection, so nothing behind it is tinted.
//! - Subtle Fey-style diffused inner accent edge glow on controlled lists and spatial overlays.
//! - Outset (`2 pt` gap) accent ring on solid-filled controls (`Primary` / `ArmedDestructive` /
//!   `Switch`) so the ring stays razor-sharp against accent or error fills.
//! - Optional opt-in glass treatment (`GlassConfig`) kept customizable for special views, off by
//!   default so Map, Board, and Attachments share the exact same crisp accent selection with zero
//!   zoom popping or drop shadows.

use std::sync::atomic::{AtomicBool, Ordering};

use rune::{Color, El, Shadow, el};

use crate::roles::Roles;
use crate::theme::Pal;
use crate::ui::tokens::{Elevation, Zone};

/// Default corner radius of a spatial selection overlay (`MAP-055`).
pub const GLASS_R: f32 = 10.0;
/// Default stroke width for unified Fey/Linear accent selection (`1.5 pt`).
pub const SELECTION_STROKE_W: f32 = 1.5;
/// Alias for spatial accent outline stroke width at `1×` zoom (multiplied by `rim_scale`).
#[allow(dead_code)]
pub const OUTLINE_W: f32 = SELECTION_STROKE_W;
/// Outset gap for accent rings around solid-filled controls (`Primary`, `ArmedDestructive`, `Switch`).
pub const SELECTION_OUTSET_GAP: f32 = 2.0;
/// Minimum graphic contrast of the accent selection stroke against its surface (`WCAG 2.4.13`, `MAP-055`).
pub const OUTLINE_MIN_CONTRAST: f32 = 3.1;
/// Subtle Fey-style diffused inner accent edge glow.
pub const SELECTION_GLOW_BLUR: f32 = 10.0;
pub const SELECTION_GLOW_DARK: f32 = 0.22;
pub const SELECTION_GLOW_LIGHT: f32 = 0.12;

static OUTLINE_BLUR: AtomicBool = AtomicBool::new(false);

/// Records this frame's outline blur setting from `Settings::outline_blur`.
pub fn set_outline_blur(on: bool) {
    OUTLINE_BLUR.store(on, Ordering::Relaxed);
}

/// Whether selection outlines render the soft inner accent edge glow.
pub fn outline_blur() -> bool {
    OUTLINE_BLUR.load(Ordering::Relaxed)
}

/// Active default glass configuration (`None`: unified crisp Fey/Linear accent selection with zero
/// content zoom or glass drop shadow).
pub const DEFAULT_GLASS: Option<GlassConfig> = None;

/// Maximum scale factor of selected spatial content when opt-in glass zoom is enabled.
pub const GLASS_K: f32 = 1.035;
/// Maximum pixel expansion per side when scaling large items under opt-in glass.
pub const GLASS_GROW: f32 = 4.0;
/// Minimum `[x, y]` margin around a boxed spatial card/tile when opt-in glass is enabled.
#[allow(dead_code)]
pub const SPATIAL_MIN_PAD: [f32; 2] = [3.0, 2.0];
/// Mix weight of `c.text` over `c.bg` for opt-in `GlassBackdrop::OpaqueBase`.
pub const BASE_MIX: f32 = 0.035;
/// Top-edge glass highlight gradient opacity at full lighting (`lit = 1.0`).
pub const SHEEN_TOP_ALPHA: f32 = 0.07;
/// Top-edge glass rim border gradient opacity at full lighting (`lit = 1.0`).
pub const RIM_TOP_ALPHA: f32 = 0.55;
/// Bottom-edge glass rim border gradient opacity at full lighting (`lit = 1.0`).
pub const RIM_BOT_ALPHA: f32 = 0.12;
/// Inset glow blur radius on the opt-in top-lit glass rim.
pub const INNER_GLOW_BLUR: f32 = 10.0;
/// Inset glow opacity at full lighting (`lit = 1.0`).
pub const INNER_GLOW_ALPHA: f32 = 0.08;

/// Stroke pattern for a selection outline.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)]
pub enum LineType {
    /// Continuous solid stroke.
    Solid,
    /// Dashed stroke with explicit `(dash_px, gap_px)`.
    Dashed { dash: f32, gap: f32 },
    /// Fine dotted stroke (`2 pt` dash, `3 pt` gap).
    Dotted,
}

impl LineType {
    fn dash_pair(self, scale: f32) -> Option<(f32, f32)> {
        match self {
            LineType::Solid => None,
            LineType::Dashed { dash, gap } => Some((dash * scale, gap * scale)),
            LineType::Dotted => Some((2.0 * scale, 3.0 * scale)),
        }
    }
}

/// Optional outline configuration shared by UI chrome and spatial overlays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutlineConfig {
    /// Stroke colour.
    pub color: Color,
    /// Stroke thickness in points at `1×` scale.
    pub width: f32,
    /// Outward offset from the item's edge in points (`0.0` = flush, positive = outward,
    /// negative = inset).
    pub distance: f32,
    /// Stroke line pattern (solid, dashed, or dotted).
    pub line: LineType,
    /// Alpha multiplier (`0.0..=1.0`).
    pub alpha: f32,
}

impl OutlineConfig {
    /// Flush `0 pt` distance solid outline in `color` at `width` pt.
    pub const fn flush(color: Color, width: f32) -> Self {
        Self { color, width, distance: 0.0, line: LineType::Solid, alpha: 1.0 }
    }

    /// Outset solid outline `distance` pt past the item's edge.
    #[allow(dead_code)]
    pub const fn outset(color: Color, width: f32, distance: f32) -> Self {
        Self { color, width, distance, line: LineType::Solid, alpha: 1.0 }
    }

    /// Resolved stroke color with `alpha` applied.
    pub fn resolved_color(self) -> Color {
        if self.alpha >= 0.999 {
            self.color
        } else {
            self.color.alpha(self.color.a * self.alpha.clamp(0.0, 1.0))
        }
    }
}

/// Backdrop layer placement for spatial selection overlays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassBackdrop {
    /// Mounts any explicit `.fill(...)` *behind* unboxed canvas items painted directly over
    /// `c.bg` (Map nodes) so label text stays razor-sharp on top while the crisp border and inner
    /// glow paint over the frame.
    OpaqueBase,
    /// Paints border, any explicit fill, and inset glow in one overlay layer with no separate base
    /// element behind the item (Board cards/headers/folded columns, Attachments tiles).
    RimOnly,
}

/// Optional top-lit glass highlight configuration (disabled by default; opt-in per view).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassConfig {
    /// Lighting intensity (`1.0` active, `0.6` dimmed behind a layer).
    pub lit: f32,
    /// Backdrop treatment (`OpaqueBase` behind unboxed items, `RimOnly` over boxed cards).
    pub backdrop: GlassBackdrop,
    /// Rim stroke width multiplier (e.g. zoom-compensated on Map).
    pub rim_scale: f32,
    /// Subtle content zoom (`GLASS_K`) under the glass rim.
    pub zoom: bool,
}

impl Default for GlassConfig {
    fn default() -> Self {
        Self { lit: 1.0, backdrop: GlassBackdrop::RimOnly, rim_scale: 1.0, zoom: true }
    }
}

/// Unified, customizable visual specification for keyboard and pointer selection across the entire
/// app (Fey / Linear-inspired crisp accent border with no fill, and optional diffused inner
/// accent edge glow — completely independent of pointer hover).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectionStyle {
    /// Contrast-verified accent stroke color (`>= 3.1:1` against its surface).
    pub stroke: Color,
    /// Stroke thickness in points (`1.5 pt` default).
    pub stroke_w: f32,
    /// Ring offset in points for Rune's `focus_ring` (`-stroke_w` = flush inside element bounds,
    /// `0.0` = flush outside, `> 0.0` = outset gap).
    pub offset: f32,
    /// Optional tint painted inside the selected bounds (`None` by default: the border alone
    /// marks the selection).
    pub wash: Option<Color>,
    /// Subtle Fey-style diffused inner accent edge glow (`inset: true`), painted on controlled
    /// list rows and spatial overlays.
    pub glow: Option<Shadow>,
    /// Active lighting / dimming multiplier (`1.0` active, `0.6` behind a modal layer).
    pub lit: f32,
    /// Optional explicit corner radius override.
    pub radius: Option<f32>,
    /// Stroke pattern (`Solid`, `Dashed`, or `Dotted`).
    pub line: LineType,
}

impl SelectionStyle {
    /// Contrast-verified accent stroke color on `surface_bg` (`>= 3.1:1` WCAG 2.4.13 graphic
    /// contrast on every built-in and Omarchy theme).
    pub fn accent_for(p: &Pal, surface_bg: Color) -> Color {
        Roles::readable_on(p.acc, surface_bg, OUTLINE_MIN_CONTRAST)
    }

    /// Canonical Fey/Linear accent selection for UI chrome, toolbars, buttons, segmented items,
    /// menus, sidebar/outline lists, settings, command palette, tag picker, and help rows.
    pub fn standard(p: &Pal, zone: Zone) -> Self {
        let stroke = Self::accent_for(p, zone.bg(p));
        Self {
            stroke,
            stroke_w: SELECTION_STROKE_W,
            offset: -SELECTION_STROKE_W,
            wash: None,
            glow: outline_blur().then(|| crate::ui::tokens::selection_glow(stroke, p.dark, SELECTION_GLOW_BLUR, SELECTION_GLOW_DARK, SELECTION_GLOW_LIGHT)),
            lit: 1.0,
            radius: None,
            line: LineType::Solid,
        }
    }

    /// Outset accent ring (`2 pt` gap, no wash) for solid-filled controls (`Primary`,
    /// `ArmedDestructive`, `Switch`) where a flush accent border would merge into the fill.
    pub fn outset(p: &Pal, zone: Zone) -> Self {
        let stroke = Self::accent_for(p, zone.bg(p));
        Self {
            stroke,
            stroke_w: SELECTION_STROKE_W,
            offset: SELECTION_OUTSET_GAP,
            wash: None,
            glow: None,
            lit: 1.0,
            radius: None,
            line: LineType::Solid,
        }
    }

    /// Crisp flush accent border (`1.5 pt`, no wash) for focused single-line and compound text
    /// inputs (`SearchField`, `input_frame`, `find-bar`, rename fields).
    pub fn input(p: &Pal, zone: Zone) -> Self {
        let stroke = Self::accent_for(p, zone.bg(p));
        Self {
            stroke,
            stroke_w: SELECTION_STROKE_W,
            offset: -SELECTION_STROKE_W,
            wash: None,
            glow: None,
            lit: 1.0,
            radius: None,
            line: LineType::Solid,
        }
    }

    /// Canonical Fey/Linear accent selection for spatial canvas and grid overlays (Map nodes,
    /// Board cards/headers/folded columns, Attachments gallery tiles).
    pub fn spatial(p: &Pal, c: &Roles) -> Self {
        let stroke = Roles::readable_on(c.accent, c.bg, OUTLINE_MIN_CONTRAST);
        Self {
            stroke,
            stroke_w: SELECTION_STROKE_W,
            offset: 0.0,
            wash: None,
            glow: outline_blur().then(|| crate::ui::tokens::selection_glow(stroke, p.dark, SELECTION_GLOW_BLUR, SELECTION_GLOW_DARK, SELECTION_GLOW_LIGHT)),
            lit: 1.0,
            radius: None,
            line: LineType::Solid,
        }
    }

    #[allow(dead_code)]
    pub fn stroke(mut self, color: Color) -> Self {
        self.stroke = color;
        self
    }

    #[allow(dead_code)]
    pub fn stroke_w(mut self, width: f32) -> Self {
        self.stroke_w = width;
        self
    }

    #[allow(dead_code)]
    pub fn offset(mut self, px: f32) -> Self {
        self.offset = px;
        self
    }

    #[allow(dead_code)]
    pub fn wash(mut self, color: Color) -> Self {
        self.wash = Some(color);
        self
    }

    #[allow(dead_code)]
    pub fn no_wash(mut self) -> Self {
        self.wash = None;
        self
    }

    #[allow(dead_code)]
    pub fn glow(mut self, shadow: Shadow) -> Self {
        self.glow = Some(shadow);
        self
    }

    #[allow(dead_code)]
    pub fn no_glow(mut self) -> Self {
        self.glow = None;
        self
    }

    #[allow(dead_code)]
    pub fn lit(mut self, lit: f32) -> Self {
        self.lit = lit.clamp(0.0, 1.0);
        self
    }

    #[allow(dead_code)]
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius);
        self
    }

    #[allow(dead_code)]
    pub fn line_type(mut self, line: LineType) -> Self {
        self.line = line;
        self
    }

    fn scale_color(c: Color, lit: f32) -> Color {
        if lit >= 0.999 { c } else { c.alpha(c.a * lit.clamp(0.0, 1.0)) }
    }

    pub fn resolved_stroke(self) -> Color {
        Self::scale_color(self.stroke, self.lit)
    }

    pub fn resolved_wash(self) -> Option<Color> {
        self.wash.map(|w| Self::scale_color(w, self.lit))
    }

    pub fn resolved_glow(self) -> Option<Shadow> {
        self.glow.map(|mut sh| {
            sh.color = Self::scale_color(sh.color, self.lit);
            sh
        })
    }
}

/// Uniform keyboard & pointer selection extension trait for any Rune element (`El`).
///
/// Applies Tarn's canonical Fey/Linear-inspired accent selection independently of pointer
/// hover (so `.hover(...)` remains completely decoupled from selection), while allowing
/// per-item customization through [`SelectionStyle`] whenever a special surface needs it.
pub trait Selectable: Sized {
    /// Standard keyboard-focus selection (`:focus-visible`) in `zone`. Independent of pointer
    /// hover (`El::hover`).
    fn selection(self, p: &Pal, zone: Zone) -> Self {
        self.selection_with(SelectionStyle::standard(p, zone))
    }

    /// Outset (`2 pt` gap) keyboard-focus accent ring for solid-filled controls (`Primary`,
    /// `ArmedDestructive`, `Switch`).
    fn selection_outset(self, p: &Pal, zone: Zone) -> Self {
        self.selection_with(SelectionStyle::outset(p, zone))
    }

    /// Menu row selection: neutral pointer hover (`focus_highlight`) decoupled from canonical
    /// Fey/Linear accent selection on keyboard navigation (`focus_ring` + `focus_fill`).
    fn selection_menu(self, p: &Pal) -> Self;

    /// Externally-driven selection (`Ctrl+K` Command Palette, Tag Picker, Keyboard Help, Editor
    /// Autocomplete) where `selected` is tracked in app state while focus stays in a search input.
    fn selection_when(self, p: &Pal, zone: Zone, selected: bool) -> Self {
        self.selection_when_with(SelectionStyle::standard(p, zone), selected)
    }

    /// Focus-within accent border for single-line and compound text inputs (`:focus-within`).
    fn selection_input(self, p: &Pal, zone: Zone, active: bool) -> Self;

    /// Customizable keyboard-focus selection with an explicit [`SelectionStyle`].
    fn selection_with(self, style: SelectionStyle) -> Self;

    /// Customizable externally-driven selection with an explicit [`SelectionStyle`].
    fn selection_when_with(self, style: SelectionStyle, selected: bool) -> Self;
}

impl Selectable for El {
    fn selection_menu(self, p: &Pal) -> Self {
        let style = SelectionStyle::standard(p, Zone::Chrome);
        let mut e = self
            .no_focus_ring()
            .focus_highlight(p.hover)
            .focus_ring(style.stroke_w, style.offset, style.resolved_stroke());
        if let Some(wash) = style.resolved_wash() {
            e = e.focus_fill(wash);
        }
        e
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
        let mut e = self.no_focus_ring();
        e = e.focus_ring(style.stroke_w, style.offset, style.resolved_stroke());
        if let Some(r) = style.radius {
            e = e.focus_ring_radius(r);
        }
        if let Some(wash) = style.resolved_wash() {
            e = e.focus_fill(wash);
        }
        e
    }

    fn selection_when_with(self, style: SelectionStyle, selected: bool) -> Self {
        let mut e = self.no_focus_ring();
        if selected {
            if let Some(wash) = style.resolved_wash() {
                e = e.fill(wash);
            }
            e = e.border(style.stroke_w, style.resolved_stroke());
            if let Some((d, g)) = style.line.dash_pair(1.0) {
                e = e.border_dash(d, g);
            }
            if let Some(glow) = style.resolved_glow() {
                e = e.box_shadow(glow);
            }
        }
        e
    }
}

/// Interaction mode for in-place UI chrome highlights.
#[derive(Clone, Debug, PartialEq, Eq)]
enum PointerMode {
    /// Keyboard-focus selection (`Selectable`) paired with optional independent pointer hover fill.
    Chrome { zone: Zone, outset: bool },
    /// Native menu item highlight (`Selectable::selectable_menu`).
    Menu,
    /// Externally-indexed selection (`Selectable::selectable_when`).
    Controlled { active: bool, zone: Zone },
    /// Text-input focus-within accent border (`Selectable::selectable_input`).
    Input { active: Option<bool>, zone: Zone },
}

/// Unified configurable highlight builder for both in-place UI chrome controls and spatial
/// selection overlays (Map, Kanban Board, Attachments Gallery).
pub struct Highlight<'a> {
    p: &'a Pal,
    c: Option<&'a Roles>,
    mode: PointerMode,
    fill: Option<Color>,
    wash_overridden: bool,
    hover_fill: Option<Color>,
    transparency: f32,
    outline: Option<OutlineConfig>,
    glow: Option<Shadow>,
    glass: Option<GlassConfig>,
    backdrop: GlassBackdrop,
    radius: Option<f32>,
    // Spatial overlay fields (used by `Highlight::spatial`).
    rect: [f32; 4],
    base_key: String,
    rim_key: String,
    rim_scale: f32,
    lit: f32,
    base_order: Option<i16>,
    rim_order: Option<i16>,
}

impl<'a> Highlight<'a> {
    /// Single unified active / toggled / current surface fill (`Roles::panel(p).hover` — quiet
    /// neutral ink tint calibrated >= 1.13:1 on every dark and light theme). Used by every
    /// toggled button, active toolbar mode pill, active sidebar tab/result, active outline
    /// heading/column, active settings nav tab, active menu item, and active choice card/pill.
    pub fn active_fill(p: &Pal) -> Color {
        Roles::panel(p).hover
    }

    /// Opaque sRGB equivalent of [`Self::active_fill`] composited onto `surface` (for sliding
    /// indicators such as `segmented_toolbar` and `choice_card` that must mask underlying content
    /// while matching translucent `active_fill` pixel-for-pixel).
    pub fn active_fill_on(p: &Pal, surface: Color) -> Color {
        let fill = Self::active_fill(p);
        crate::roles::mix(surface, fill.alpha(1.0), fill.a)
    }

    /// Unified hover fill when hovering an already-active control or row (one quiet step stronger
    /// than [`Self::active_fill`]).
    pub fn active_hover_fill(p: &Pal) -> Color {
        Roles::panel(p).selected
    }

    /// Unified hairline border for framed active controls (toggled icon buttons and active toolbar
    /// mode segments).
    pub fn active_border(p: &Pal) -> Color {
        Roles::panel(p).hairline
    }

    /// Applies the single unified active-control surface (`active_fill` + `1 pt` `active_border`,
    /// scaled by `k`) to any toggled button across Sidebar, Topbar, Find bar, Mini-bars, and Panels.
    pub fn apply_active_control(e: El, p: &Pal, k: f32) -> El {
        e.fill(Self::active_fill(p)).border(k, Self::active_border(p))
    }

    /// Opaque variant of [`Self::apply_active_control`] composited onto `surface` (for sliding
    /// indicators such as `segmented_toolbar` that cover resting glyphs underneath).
    pub fn apply_active_control_on(e: El, p: &Pal, surface: Color, k: f32) -> El {
        e.fill(Self::active_fill_on(p, surface)).border(k, Self::active_border(p))
    }

    /// Standard UI chrome selection + independent zone hover for `zone`.
    ///
    /// Keyboard selection renders Tarn's canonical Fey/Linear accent border (no fill)
    /// via [`Selectable`]; pointer hover renders `zone.hover(p)` independently.
    pub fn chrome(p: &'a Pal, zone: Zone) -> Self {
        let style = SelectionStyle::standard(p, zone);
        Self {
            p,
            c: None,
            mode: PointerMode::Chrome { zone, outset: false },
            fill: style.wash,
            wash_overridden: false,
            hover_fill: Some(zone.hover(p)),
            transparency: 1.0,
            outline: Some(OutlineConfig {
                color: style.stroke,
                width: style.stroke_w,
                distance: style.offset,
                line: style.line,
                alpha: 1.0,
            }),
            glow: style.glow,
            glass: None,
            backdrop: GlassBackdrop::RimOnly,
            radius: None,
            rect: [0.0; 4],
            base_key: String::new(),
            rim_key: String::new(),
            rim_scale: 1.0,
            lit: 1.0,
            base_order: None,
            rim_order: None,
        }
    }

    /// Outset UI chrome selection (`2 pt` accent ring gap, no wash) for solid-filled controls.
    #[allow(dead_code)]
    pub fn chrome_outset(p: &'a Pal, zone: Zone) -> Self {
        let style = SelectionStyle::outset(p, zone);
        Self {
            p,
            c: None,
            mode: PointerMode::Chrome { zone, outset: true },
            fill: None,
            wash_overridden: true,
            hover_fill: None,
            transparency: 1.0,
            outline: Some(OutlineConfig {
                color: style.stroke,
                width: style.stroke_w,
                distance: style.offset,
                line: style.line,
                alpha: 1.0,
            }),
            glow: None,
            glass: None,
            backdrop: GlassBackdrop::RimOnly,
            radius: None,
            rect: [0.0; 4],
            base_key: String::new(),
            rim_key: String::new(),
            rim_scale: 1.0,
            lit: 1.0,
            base_order: None,
            rim_order: None,
        }
    }

    /// Native menu item selection (`menu.rs`): neutral hover on pointer, canonical Fey/Linear
    /// accent selection on keyboard arrows.
    pub fn menu(p: &'a Pal) -> Self {
        let style = SelectionStyle::standard(p, Zone::Chrome);
        Self {
            p,
            c: None,
            mode: PointerMode::Menu,
            fill: style.wash,
            wash_overridden: false,
            hover_fill: Some(p.hover),
            transparency: 1.0,
            outline: Some(OutlineConfig {
                color: style.stroke,
                width: style.stroke_w,
                distance: style.offset,
                line: style.line,
                alpha: 1.0,
            }),
            glow: style.glow,
            glass: None,
            backdrop: GlassBackdrop::RimOnly,
            radius: None,
            rect: [0.0; 4],
            base_key: String::new(),
            rim_key: String::new(),
            rim_scale: 1.0,
            lit: 1.0,
            base_order: None,
            rim_order: None,
        }
    }

    /// Externally-indexed list row selection (`Ctrl+K` Command Palette, Tag Picker, Keyboard Help,
    /// Editor Autocomplete): renders Tarn's canonical Fey/Linear accent border and optional
    /// inner glow when `active` is true, completely independent of pointer hover.
    pub fn controlled(p: &'a Pal, active: bool) -> Self {
        let style = SelectionStyle::standard(p, Zone::Chrome);
        Self {
            p,
            c: None,
            mode: PointerMode::Controlled { active, zone: Zone::Chrome },
            fill: style.wash,
            wash_overridden: false,
            hover_fill: None,
            transparency: 1.0,
            outline: Some(OutlineConfig {
                color: style.stroke,
                width: style.stroke_w,
                distance: style.offset,
                line: style.line,
                alpha: 1.0,
            }),
            glow: style.glow,
            glass: None,
            backdrop: GlassBackdrop::RimOnly,
            radius: None,
            rect: [0.0; 4],
            base_key: String::new(),
            rim_key: String::new(),
            rim_scale: 1.0,
            lit: 1.0,
            base_order: None,
            rim_order: None,
        }
    }

    /// Single-line / compound text-input focus-within accent border (`SB-95`, `KBDA11Y`).
    pub fn input(p: &'a Pal) -> Self {
        let style = SelectionStyle::input(p, Zone::Chrome);
        Self {
            p,
            c: None,
            mode: PointerMode::Input { active: None, zone: Zone::Chrome },
            fill: None,
            wash_overridden: true,
            hover_fill: None,
            transparency: 1.0,
            outline: Some(OutlineConfig {
                color: style.stroke,
                width: style.stroke_w,
                distance: style.offset,
                line: style.line,
                alpha: 1.0,
            }),
            glow: None,
            glass: None,
            backdrop: GlassBackdrop::RimOnly,
            radius: None,
            rect: [0.0; 4],
            base_key: String::new(),
            rim_key: String::new(),
            rim_scale: 1.0,
            lit: 1.0,
            base_order: None,
            rim_order: None,
        }
    }

    /// Spatial sliding selection overlay for Map, Kanban Board, and Attachments Gallery.
    ///
    /// Defaults to Tarn's unified Fey/Linear accent selection (`SelectionStyle::spatial`: crisp
    /// `1.5 pt` contrast-lifted accent border flush on the item's edge, no fill, and optional
    /// diffused inner accent edge glow, with zero zoom or drop shadow). Callers can
    /// customize any property or opt into `.glass(GlassConfig)` through the same builder.
    pub fn spatial(prefix: &str, p: &'a Pal, c: &'a Roles, rect: [f32; 4]) -> Self {
        let backdrop = GlassBackdrop::RimOnly;
        let style = SelectionStyle::spatial(p, c);
        Self {
            p,
            c: Some(c),
            mode: PointerMode::Chrome { zone: Zone::Page, outset: false },
            fill: style.wash,
            wash_overridden: false,
            hover_fill: None,
            transparency: 1.0,
            outline: Some(OutlineConfig::flush(style.stroke, style.stroke_w)),
            glow: style.glow,
            glass: DEFAULT_GLASS,
            backdrop,
            radius: Some(GLASS_R.min(rect[3] * 0.5)),
            rect,
            base_key: format!("{prefix}-glass"),
            rim_key: format!("{prefix}-selection"),
            rim_scale: 1.0,
            lit: 1.0,
            base_order: None,
            rim_order: Some(25),
        }
    }

    /// Retains call-site ergonomics (`Highlight::chrome(...).key(...)`). Hover no longer hijacks
    /// keyboard focus — hover and keyboard selection stay strictly independent.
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

    /// Sets the pointer hover fill independently of keyboard selection.
    ///
    /// For `Highlight::chrome`, this updates pointer `.hover(...)` without replacing the canonical
    /// accent keyboard selection wash. For spatial/controlled overlays, this sets the selection
    /// wash fill.
    #[allow(dead_code)]
    pub fn fill(mut self, color: Color) -> Self {
        match self.mode {
            PointerMode::Chrome { .. } if self.c.is_none() => {
                self.hover_fill = Some(color);
            }
            _ => {
                self.fill = Some(color);
                self.wash_overridden = true;
            }
        }
        self
    }

    /// Sets only the pointer hover fill, leaving keyboard selection completely untouched.
    pub fn hover_fill(mut self, color: Color) -> Self {
        self.hover_fill = Some(color);
        self
    }

    /// Disables pointer hover fill (and wash on spatial/controlled overlays).
    #[allow(dead_code)]
    pub fn no_fill(mut self) -> Self {
        self.hover_fill = None;
        if self.c.is_some() || matches!(self.mode, PointerMode::Controlled { .. }) {
            self.fill = None;
            self.wash_overridden = true;
        }
        self
    }

    /// Multiplies the alpha of selection fills, glows, and outlines (`0.0..=1.0`).
    #[allow(dead_code)]
    pub fn transparency(mut self, alpha: f32) -> Self {
        self.transparency = alpha.clamp(0.0, 1.0);
        self
    }

    /// Overrides the selection outline (color, stroke width, distance in px, line type, alpha).
    #[allow(dead_code)]
    pub fn outline(mut self, outline: OutlineConfig) -> Self {
        self.outline = Some(outline);
        self
    }

    /// Sets or updates the outline color (enables a `1.5 pt` flush outline if none was set).
    #[allow(dead_code)]
    pub fn outline_color(mut self, color: Color) -> Self {
        match &mut self.outline {
            Some(o) => o.color = color,
            None => self.outline = Some(OutlineConfig::flush(color, SELECTION_STROKE_W)),
        }
        self
    }

    /// Sets the outline stroke thickness in points.
    #[allow(dead_code)]
    pub fn outline_width(mut self, width: f32) -> Self {
        if let Some(o) = &mut self.outline {
            o.width = width;
        }
        self
    }

    /// Sets the outline distance in pixels from the item's edge (`0.0` = flush, positive = outward,
    /// negative = inset).
    #[allow(dead_code)]
    pub fn outline_distance(mut self, px: f32) -> Self {
        if let Some(o) = &mut self.outline {
            o.distance = px;
        }
        self
    }

    /// Sets the outline line style (`Solid`, `Dashed`, or `Dotted`).
    #[allow(dead_code)]
    pub fn line_type(mut self, line: LineType) -> Self {
        if let Some(o) = &mut self.outline {
            o.line = line;
        }
        self
    }

    /// Enables optional top-lit glass highlight treatment through this same codepath.
    #[allow(dead_code)]
    pub fn glass(mut self, glass: GlassConfig) -> Self {
        self.backdrop = glass.backdrop;
        self.glass = Some(glass);
        self
    }

    /// Disables glass treatment (default).
    #[allow(dead_code)]
    pub fn no_glass(mut self) -> Self {
        self.glass = None;
        self
    }

    /// Sets the spatial backdrop placement (`OpaqueBase` mounts any explicit fill behind unboxed
    /// Map node text; `RimOnly` paints border, fill, and glow in one overlay).
    pub fn backdrop(mut self, backdrop: GlassBackdrop) -> Self {
        self.backdrop = backdrop;
        if let Some(g) = &mut self.glass {
            g.backdrop = backdrop;
        }
        self
    }

    /// Overrides spatial element keys (e.g. `"map-glass"` / `"map-selection"`).
    pub fn keys(mut self, base: impl Into<String>, rim: impl Into<String>) -> Self {
        self.base_key = base.into();
        self.rim_key = rim.into();
        self
    }

    /// Overrides corner radius (clamped to half the spatial rect's height when spatial).
    pub fn radius(mut self, rad: f32) -> Self {
        let clamped = if self.rect[3] > 0.0 { rad.min(self.rect[3] * 0.5) } else { rad };
        self.radius = Some(clamped);
        self
    }

    /// Overrides the stroke/rim scale multiplier (e.g. zoom-compensated on Map).
    pub fn rim(mut self, rim: f32) -> Self {
        self.rim_scale = rim;
        if let Some(g) = &mut self.glass {
            g.rim_scale = rim;
        }
        self
    }

    /// Sets lighting / active alpha intensity (`1.0` focused/active, `0.6` dimmed behind a layer).
    pub fn lit(mut self, lit: f32) -> Self {
        self.lit = lit.clamp(0.0, 1.0);
        if let Some(g) = &mut self.glass {
            g.lit = self.lit;
        }
        self
    }

    /// Overrides spatial paint orders (`None` lets the caller place elements in tree order).
    pub fn orders(mut self, base: Option<i16>, rim: Option<i16>) -> Self {
        self.base_order = base;
        self.rim_order = rim;
        self
    }

    fn scale_alpha(&self, c: Color) -> Color {
        let a = self.transparency * self.lit;
        if a >= 0.999 { c } else { c.alpha(c.a * a) }
    }

    fn resolved_style(&self, zone: Zone, outset: bool) -> SelectionStyle {
        let mut style = if outset {
            SelectionStyle::outset(self.p, zone)
        } else {
            SelectionStyle::standard(self.p, zone)
        };
        if let Some(o) = self.outline {
            style.stroke = o.resolved_color();
            style.stroke_w = o.width;
            style.offset = o.distance;
            style.line = o.line;
        }
        if self.wash_overridden {
            style.wash = self.fill;
        }
        style.glow = self.glow;
        style.lit = self.lit * self.transparency;
        style.radius = self.radius;
        style
    }

    /// Applies the configured selection and independent pointer hover to an interactive chrome
    /// element `e`.
    pub fn apply(self, mut e: El) -> El {
        match self.mode {
            PointerMode::Menu => e.selection_menu(self.p),
            PointerMode::Controlled { active, zone } => {
                let style = self.resolved_style(zone, false);
                e.selection_when_with(style, active)
            }
            PointerMode::Input { active, zone } => {
                if active == Some(false) {
                    return e;
                }
                e.selection_input(self.p, zone, true)
            }
            PointerMode::Chrome { zone, outset } => {
                if let Some(hover) = self.hover_fill {
                    let hc = self.scale_alpha(hover);
                    if hc.a > 0.0 {
                        e = e.hover(hc);
                    }
                }
                let style = self.resolved_style(zone, outset);
                e.selection_with(style)
            }
        }
    }

    // ---------- Spatial overlay helpers (Map, Kanban Board, Attachments Gallery) ----------

    /// Content zoom scale for an optional glass configuration (`1.0` when glass or zoom is off).
    pub fn scale_for_glass(w: f32, h: f32, no_zoom: bool, glass: Option<GlassConfig>) -> f32 {
        match glass {
            Some(g) if g.zoom && !no_zoom => GLASS_K.min(1.0 + 2.0 * GLASS_GROW / w.max(h).max(1.0)),
            _ => 1.0,
        }
    }

    /// Content zoom scale under default spatial configuration (`1.0` — zero zoom jump).
    pub fn scale_for(w: f32, h: f32, no_zoom: bool) -> f32 {
        Self::scale_for_glass(w, h, no_zoom, DEFAULT_GLASS)
    }

    /// Boxed spatial item rect expanded for glass when `glass.is_some()`, else exact `[x, y, w, h]`.
    pub fn expanded_rect_for([x, y, w, h]: [f32; 4], glass: Option<GlassConfig>) -> [f32; 4] {
        match glass {
            Some(g) => {
                let k = Self::scale_for_glass(w, h, false, Some(g));
                let dx = (w * (k - 1.0) * 0.5).max(SPATIAL_MIN_PAD[0]);
                let dy = (h * (k - 1.0) * 0.5).max(SPATIAL_MIN_PAD[1]);
                [x - dx, y - dy, w + 2.0 * dx, h + 2.0 * dy]
            }
            None => [x, y, w, h],
        }
    }

    /// Boxed spatial item rect under default spatial configuration (exact `[x, y, w, h]`).
    #[allow(dead_code)]
    pub fn expanded_rect(rect: [f32; 4]) -> [f32; 4] {
        Self::expanded_rect_for(rect, DEFAULT_GLASS)
    }

    /// Exact scaled rect of a boxed spatial item under optional glass configuration.
    pub fn scaled_rect_for([x, y, w, h]: [f32; 4], no_zoom: bool, glass: Option<GlassConfig>) -> ([f32; 4], f32) {
        let k = Self::scale_for_glass(w, h, no_zoom, glass);
        let dx = w * (k - 1.0) * 0.5;
        let dy = h * (k - 1.0) * 0.5;
        ([x - dx, y - dy, w * k, h * k], k)
    }

    /// Exact scaled rect of a boxed spatial item under default spatial configuration (`1.0×`).
    pub fn scaled_rect(rect: [f32; 4], no_zoom: bool) -> ([f32; 4], f32) {
        Self::scaled_rect_for(rect, no_zoom, DEFAULT_GLASS)
    }

    /// Exact container-local `[x, y, w, h]` of item `idx` inside a uniform `cols`-wide grid.
    pub fn grid_item_rect(idx: usize, cols: usize, cell_w: f32, cell_h: f32, gap_x: f32, gap_y: f32) -> [f32; 4] {
        let cols = cols.max(1);
        let col_i = idx % cols;
        let row_i = idx / cols;
        [
            col_i as f32 * (cell_w + gap_x),
            row_i as f32 * (cell_h + gap_y),
            cell_w,
            cell_h,
        ]
    }

    /// Applies the opt-in glass lift shadow when `glass.is_some()` and `selected`, else leaves `e` flat.
    pub fn lift_for(e: El, p: &Pal, selected: bool, glass: Option<GlassConfig>) -> El {
        if selected && glass.is_some() {
            Elevation::SelectionGlass.apply(e, p, 1.0)
        } else {
            e
        }
    }

    /// Applies selection lift treatment under default spatial configuration (flat, no drop shadow).
    pub fn lift(e: El, p: &Pal, selected: bool) -> El {
        Self::lift_for(e, p, selected, DEFAULT_GLASS)
    }

    /// Builds the optional spatial backdrop element mounted behind unboxed canvas items
    /// (`GlassBackdrop::OpaqueBase` on Map): paints an explicit `.fill(...)` behind node
    /// text, if one was set, (or the opt-in glass base when `.glass(...)` is explicitly enabled).
    pub fn base_el(&self) -> Option<El> {
        let [x, y, w, h] = self.rect;
        let rad = self.radius.unwrap_or_else(|| GLASS_R.min(h * 0.5));
        if let Some(g) = self.glass {
            let c = self.c?;
            if g.backdrop != GlassBackdrop::OpaqueBase {
                return None;
            }
            let mut e = el()
                .key(self.base_key.clone())
                .pin(Some(x), Some(y), None, None)
                .size(w, h)
                .radius(rad)
                .fill(crate::roles::mix(c.bg, c.text, BASE_MIX))
                .inert();
            e = Elevation::SelectionGlass.apply(e, self.p, 1.0);
            if let Some(ord) = self.base_order {
                e = e.paint_order(ord);
            }
            return Some(e);
        }
        if self.backdrop != GlassBackdrop::OpaqueBase {
            return None;
        }
        let wash = self.fill?;
        let mut e = el()
            .key(self.base_key.clone())
            .pin(Some(x), Some(y), None, None)
            .size(w, h)
            .radius(rad)
            .fill(self.scale_alpha(wash))
            .inert();
        if let Some(ord) = self.base_order {
            e = e.paint_order(ord);
        }
        Some(e)
    }

    /// Builds the persistent spatial selection overlay element: crisp contrast-verified accent
    /// border, any explicit fill (when `RimOnly`), and optional diffused Fey inner accent glow
    /// (or opt-in top-lit glass rim when `.glass(...)` is explicitly enabled).
    pub fn rim_el(&self) -> El {
        let [rx, ry, rw, rh] = self.rect;
        let rad_base = self.radius.unwrap_or_else(|| GLASS_R.min(rh * 0.5));

        if let Some(g) = self.glass {
            let c = self.c.expect("Highlight::spatial sets Roles");
            let lit = g.lit * self.transparency;
            let rim = g.rim_scale;
            let dist = self.outline.map_or(0.0, |o| o.distance) * rim;
            let x = rx - dist;
            let y = ry - dist;
            let w = (rw + 2.0 * dist).max(0.0);
            let h = (rh + 2.0 * dist).max(0.0);
            let rad = (rad_base + dist).max(0.0).min(h * 0.5);
            let mut e = el()
                .key(self.rim_key.clone())
                .pin(Some(x), Some(y), None, None)
                .size(w, h)
                .radius(rad)
                .gradient(c.text.alpha(SHEEN_TOP_ALPHA * lit), c.text.alpha(0.0))
                .box_shadow(Shadow { x: 0.0, y: 0.0, blur: INNER_GLOW_BLUR, spread: 0.0, color: c.text.alpha(INNER_GLOW_ALPHA * lit), inset: true })
                .inert();
            if let Some(o) = self.outline {
                let stroke = self.scale_alpha(o.resolved_color());
                e = e.border(o.width * rim, stroke);
                if let Some((dash, gap)) = o.line.dash_pair(rim) {
                    e = e.border_dash(dash, gap);
                }
            } else {
                e = e.border_gradient(rim, c.text.alpha(RIM_TOP_ALPHA * lit), c.text.alpha(RIM_BOT_ALPHA * lit));
            }
            if let Some(ord) = self.rim_order {
                e = e.paint_order(ord);
            }
            return e;
        }

        let dist = self.outline.map_or(0.0, |o| o.distance) * self.rim_scale;
        let x = rx - dist;
        let y = ry - dist;
        let w = (rw + 2.0 * dist).max(0.0);
        let h = (rh + 2.0 * dist).max(0.0);
        let rad = (rad_base + dist).max(0.0).min(h * 0.5);

        let mut e = el()
            .key(self.rim_key.clone())
            .pin(Some(x), Some(y), None, None)
            .size(w, h)
            .radius(rad)
            .inert();
        if self.backdrop != GlassBackdrop::OpaqueBase
            && let Some(fill) = self.fill
        {
            e = e.fill(self.scale_alpha(fill));
        }
        if let Some(mut sh) = self.glow {
            sh.blur *= self.rim_scale;
            sh.color = self.scale_alpha(sh.color);
            e = e.box_shadow(sh);
        }
        if let Some(o) = self.outline {
            let stroke = self.scale_alpha(o.resolved_color());
            e = e.border(o.width * self.rim_scale, stroke);
            if let Some((dash, gap)) = o.line.dash_pair(self.rim_scale) {
                e = e.border_dash(dash, gap);
            }
        }
        if let Some(ord) = self.rim_order {
            e = e.paint_order(ord);
        }
        e
    }

    /// Mounts optional `base_el()` and `rim_el()` onto `container`.
    #[allow(dead_code)]
    pub fn mount(&self, mut container: El) -> El {
        if let Some(base) = self.base_el() {
            container = container.child(base);
        }
        container.child(self.rim_el())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{THEMES, contrast, omarchy_pal, theme_pal};

    #[test]
    fn selection_style_meets_wcag_graphic_contrast_across_every_theme() {
        let _env = crate::gui_tests::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let om = omarchy_pal("background = \"#282828\"\nforeground = \"#d4be98\"\naccent = \"#7daea3\"").unwrap();
        let mut palettes: Vec<(&str, Pal)> = THEMES.iter().map(|t| (t.id, *theme_pal(t.id, t.dark))).collect();
        palettes.push(("omarchy", om));

        for blur in [false, true] {
            set_outline_blur(blur);
            for (id, p) in &palettes {
                for zone in [Zone::Chrome, Zone::Panel, Zone::Page] {
                    let st = SelectionStyle::standard(p, zone);
                    let cr = contrast(st.stroke, zone.bg(p));
                    assert!(cr >= OUTLINE_MIN_CONTRAST - 0.05, "{id} {zone:?}: selection stroke contrast {cr:.2}:1 (< {OUTLINE_MIN_CONTRAST})");
                    assert_eq!(st.stroke_w, SELECTION_STROKE_W);
                    assert_eq!(st.offset, -SELECTION_STROKE_W);
                    assert!(st.wash.is_none(), "{id} {zone:?}: selection paints no fill");
                    assert_eq!(st.glow.is_some(), blur, "{id} {zone:?}: standard glow with outline_blur={blur}");

                    let out = SelectionStyle::outset(p, zone);
                    assert_eq!(out.offset, SELECTION_OUTSET_GAP);
                    assert!(out.wash.is_none());

                    let inp = SelectionStyle::input(p, zone);
                    assert_eq!(inp.offset, -SELECTION_STROKE_W);
                    assert!(inp.wash.is_none());
                }
                let c = Roles::new(p);
                let sp = SelectionStyle::spatial(p, &c);
                let cr = contrast(sp.stroke, c.bg);
                assert!(cr >= OUTLINE_MIN_CONTRAST - 0.05, "{id}: spatial selection stroke contrast {cr:.2}:1");
                assert!(sp.wash.is_none(), "{id}: spatial selection paints no fill");
                assert_eq!(sp.glow.is_some(), blur, "{id}: spatial glow with outline_blur={blur}");
            }
        }
        set_outline_blur(false);
    }

    #[test]
    fn highlight_defaults_to_uniform_accent_selection_and_keeps_customization_open() {
        let p = theme_pal("ink", true);
        let c = Roles::new(p);
        let rect = [10.0, 20.0, 120.0, 40.0];

        // Default spatial highlight uses crisp Fey/Linear accent outline with zero zoom or glass shadow.
        let def = Highlight::spatial("test", p, &c, rect);
        assert!(def.base_el().is_none(), "RimOnly spatial accent overlay mounts no separate base");
        assert_eq!(Highlight::scale_for(120.0, 40.0, false), 1.0);
        assert_eq!(Highlight::expanded_rect(rect), rect);
        assert_eq!(Highlight::scaled_rect(rect, false), (rect, 1.0));
        let _rim = def.rim_el();

        // OpaqueBase (Map) mounts no base by default: the selection is the border alone.
        let map_hl = Highlight::spatial("map", p, &c, rect).backdrop(GlassBackdrop::OpaqueBase);
        assert!(map_hl.base_el().is_none(), "OpaqueBase mounts no fill behind unboxed nodes");
        let _map_rim = map_hl.rim_el();

        // Custom outline width, distance, line type, transparency, and opt-in glass remain available.
        let custom = Highlight::spatial("test", p, &c, rect)
            .outline(OutlineConfig::outset(p.acc, 2.0, 3.0))
            .line_type(LineType::Dashed { dash: 4.0, gap: 3.0 })
            .transparency(0.75)
            .fill(p.acc.alpha(0.08));
        let _custom_rim = custom.rim_el();

        let g = GlassConfig { lit: 0.8, backdrop: GlassBackdrop::OpaqueBase, rim_scale: 1.0, zoom: true };
        let glass_hl = Highlight::spatial("test", p, &c, rect).glass(g).outline_color(p.acc);
        assert!(glass_hl.base_el().is_some());
        assert!(Highlight::scale_for_glass(120.0, 40.0, false, Some(g)) > 1.0);
        let exp = Highlight::expanded_rect_for(rect, Some(g));
        assert!(exp[2] > rect[2] && exp[3] > rect[3]);

        // Selectable trait works uniformly across chrome, outset, menu, controlled, and input elements.
        let _chrome = el().hover(p.hover).selection(p, Zone::Chrome);
        let _outset = el().selection_outset(p, Zone::Chrome);
        let _menu = el().selection_menu(p);
        let _ctrl_on = el().selection_when(p, Zone::Chrome, true);
        let _ctrl_off = el().selection_when(p, Zone::Chrome, false);
        let _input = el().selection_input(p, Zone::Chrome, true);
        let _custom_sel = el().selection_with(
            SelectionStyle::standard(p, Zone::Panel)
                .stroke_w(2.0)
                .no_wash()
                .lit(0.7),
        );
    }

    /// Behavioral proof: hovering an unselected chrome control never hijacks keyboard selection,
    /// and Board / Map spatial selections hug exact unscaled bounds (`1.0×`, zero glass zoom).
    #[test]
    fn keyboard_selection_is_independent_of_hover_and_unscaled_on_board_and_map() {
        let _env = crate::gui_tests::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-sel-uniform-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let note = "---\nkanban-plugin: list\n---\n\n# Board\n\n## Todo\n\n- [ ] First card\n- [ ] Second card\n";
        let (mut rt, _) = crate::bench::open(&dir, note, crate::app::Mode::Board);
        rt.on_key = Some(crate::keys::on_key);
        for _ in 0..10 {
            rt.frame(crate::bench::DT);
        }

        // 1. Focus a titlebar button via keyboard, then hover a sibling button:
        //    keyboard selection must stay on the focused button (hover is independent).
        rt.update(|_, tx| tx.focus("toggle-left", true));
        rt.frame(crate::bench::DT);
        let find_r = rt.presented("find").expect("find button").0;
        rt.pointer_move(find_r[0] + find_r[2] * 0.5, find_r[1] + find_r[3] * 0.5);
        rt.frame(crate::bench::DT);
        let focused_key = rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
        assert_eq!(
            focused_key.as_deref(),
            Some("toggle-left"),
            "pointer hover on sibling button must not hijack keyboard selection",
        );

        // 2. Board spatial selection hugs the exact selected card bounds with zero 3.5% glass zoom.
        let sel_id = rt.state.board_selected().expect("selected board card");
        let card_r = rt.presented(&format!("board-card:{sel_id}")).expect("board card").0;
        let sel_r = rt.presented("board-selection").expect("board-selection").0;
        assert!(
            (sel_r[2] - card_r[2]).abs() < 0.75 && (sel_r[3] - card_r[3]).abs() < 0.75,
            "board-selection {sel_r:?} must match unscaled card bounds {card_r:?}",
        );

        // 3. Map spatial selection mounts only the accent border (`map-selection`), no fill base.
        rt.update(|s, tx| s.enter_map(tx));
        for _ in 0..15 {
            rt.frame(crate::bench::DT);
        }
        assert!(rt.find("map-glass").is_none(), "map selection paints no fill behind the node");
        assert!(rt.find("map-selection").is_some(), "map accent selection border mounts over selected node");

        // 4. Command palette (`Ctrl+K`) renders selected row cleanly with no layout jitter.
        rt.update(|s, tx| s.open_palette(crate::app::PalMode::All, tx));
        for _ in 0..6 {
            rt.frame(crate::bench::DT);
        }
        assert!(rt.find("pal-0").is_some(), "palette first selected row mounts");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn active_surface_model_is_single_unified_token_across_zones() {
        for t in crate::theme::THEMES {
            let p = crate::theme::theme_pal(t.id, t.dark);
            let fill = Highlight::active_fill(p);
            let hover_active = Highlight::active_hover_fill(p);
            assert!(hover_active.a > fill.a, "{}: active_hover_fill stronger than active_fill", t.id);
            assert_eq!(Zone::Chrome.hover(p), fill, "{}: Chrome hover matches unified active_fill", t.id);
            assert_eq!(Zone::Panel.hover(p), fill, "{}: Panel hover matches unified active_fill", t.id);
            assert_eq!(Zone::Page.hover(p), fill, "{}: Page hover matches unified active_fill", t.id);
            assert_eq!(Zone::Chrome.selected(p), hover_active, "{}: Chrome selected matches active_hover_fill", t.id);
            assert_eq!(Zone::Panel.selected(p), hover_active, "{}: Panel selected matches active_hover_fill", t.id);
            assert_eq!(Zone::Page.selected(p), hover_active, "{}: Page selected matches active_hover_fill", t.id);
            assert_eq!(
                Highlight::active_fill_on(p, p.bg),
                crate::roles::mix(p.bg, fill.alpha(1.0), fill.a),
                "{}: active_fill_on matches sRGB composite over p.bg",
                t.id,
            );
            assert_eq!(
                crate::ui::panel::shade_fill(p, true),
                fill,
                "{}: outline/panel active row matches unified active_fill",
                t.id,
            );
        }
    }
}
