//! Unified desktop design tokens: spacing, corner radii, control heights, elevation shadows,
//! motion durations, interaction states, focus rings and surface roles.
//!
//! Every component under `ui/components/` reads its geometry and interaction style from here so
//! a change in one place updates every screen.

use rune::{Anim, Color, Curve, Edge, Effect, El, Shadow, Spring, SpringPair, Transition};

use crate::roles::Roles;
use crate::theme::Pal;

/// Hairline and control border thicknesses and unified surface border colours:
/// `0.5 pt` hairlines separate surfaces and panels; `1.0 pt` outlines frame interactive controls;
/// `1.5 pt` strokes mark active selection and focus rings.
///
/// Change [`border::surface`] or [`border::panel`] here to update every elevated surface border
/// (menus, popups, dialogs, mini-cards, toolbars, tooltips, panel cards, and shell frames) in one
/// place.
pub mod border {
    use super::{Color, Pal, Roles};

    /// Structural surface frames, dialogs, popups, panels, floating bars, tooltips, dividers, keycaps.
    pub const HAIRLINE: f32 = 0.5;
    /// Interactive control outlines (outline/destructive/pill buttons, text inputs, checkboxes, choice cards/pills).
    pub const CONTROL: f32 = 1.0;
    /// Active selection and focus accent rings (`Highlight`, `FocusRing`, selected cards, drop zones).
    pub const ACTIVE: f32 = 1.5;

    /// Unified hairline border colour for elevated surfaces on `p.bg` (menus, popups, dialogs,
    /// mini-cards, toolbars, tooltips, find bar, action cards).
    pub fn surface(p: &Pal) -> Color {
        Roles::new(p).hairline
    }

    /// Unified hairline border colour for surfaces sitting on `p.side` (`panel_card`, inset `main`
    /// shell frame, narrow overlay drawers).
    pub fn panel(p: &Pal) -> Color {
        Roles::panel(p).hairline
    }

    /// Unified quiet hairline divider colour matching the main area's subtle topbar seam:
    /// softer than outer `border::surface(p)` frames so internal dividers never compete with card edges.
    pub fn divider(p: &Pal) -> Color {
        if p.dark {
            crate::roles::mix(p.bg, Roles::panel(p).hairline, 0.72)
        } else {
            Roles::new(p).hairline_soft
        }
    }
}

/// Spacing and distancing scale: Linear's 4 pt base grid (`4..32`) plus `1` and `2` micro steps
/// (legacy `6` and `10` retained only for tight optical sub-alignments).
pub mod space {
    pub const PX_1: f32 = 1.0;
    pub const PX_2: f32 = 2.0;
    pub const PX_4: f32 = 4.0;
    pub const PX_6: f32 = 6.0;
    pub const PX_8: f32 = 8.0;
    pub const PX_10: f32 = 10.0;
    pub const PX_12: f32 = 12.0;
    pub const PX_16: f32 = 16.0;
    pub const PX_20: f32 = 20.0;
    pub const PX_24: f32 = 24.0;
    pub const PX_28: f32 = 28.0;
    pub const PX_32: f32 = 32.0;

    /// Between adjacent list rows or mini-bar icon buttons.
    pub const GAP_MICRO: f32 = PX_1;
    /// Between an icon and its count, or sibling controls in a tight bar.
    pub const GAP_TIGHT: f32 = PX_4;
    /// Between a field label and its input, or a dialog title and description (`8 pt` element gap).
    pub const GAP_FIELD: f32 = PX_8;
    /// Between adjacent buttons or inputs in a row (`8 pt` element gap).
    pub const GAP_CONTROL: f32 = PX_8;
    /// Between form groups or items in a header.
    pub const GAP_GROUP: f32 = PX_12;
    /// Between sections inside a dialog or settings page.
    pub const GAP_SECTION: f32 = PX_16;

    /// Track inset inside segmented controls, mini-bars and switches.
    pub const PAD_TRACK: f32 = PX_2;
    /// Horizontal padding inside single-line text inputs (`12 pt` on 4 pt grid).
    pub const PAD_INPUT_X: f32 = PX_12;
    /// Horizontal padding inside text buttons (`12 pt` outline/ghost; `16 pt` primary Md).
    pub const PAD_BUTTON_X: f32 = PX_12;
    /// Compact card corner padding (`8 pt`): equal X/Y inset at all 4 corners of popup menus,
    /// dropdown lists, autocomplete popovers, panel-card lists, and board columns (`8 pt` +
    /// `radius::CONTROL` `6 pt` cleanly clears `radius::DIALOG` / `radius::COLUMN` `12 pt`).
    pub const PAD_CARD_COMPACT: f32 = PX_8;
    /// Standard card corner padding (`12 pt`): equal X/Y inset at all 4 corners of medium cards
    /// (board task cards, bloom preview cards, canvas peek header, canvas formatting popout).
    pub const PAD_CARD: f32 = PX_12;
    /// Modal card corner padding (`16 pt`): equal X/Y inset at all 4 corners of modal cards
    /// (`MiniCard` sheets, `PickerModal` Command Palette & Tag Picker, Settings, Layout Picker,
    /// confirmation popovers, Welcome action cards), matching the sidebar's `16 × 16 pt` corner
    /// alignment.
    pub const PAD_CARD_MODAL: f32 = PX_16;
    /// Padding inside modal dialogs (`24 pt` card padding).
    pub const PAD_DIALOG: f32 = PX_24;
    /// Wide body padding in Settings.
    pub const PAD_DIALOG_WIDE: f32 = PX_32;

    /// Minimum clearance between a modal dialog and one window edge.
    pub const DIALOG_MARGIN: f32 = PX_24;
    /// Total horizontal or vertical window clearance (`2 * DIALOG_MARGIN`).
    pub const DIALOG_MARGIN_BOTH: f32 = DIALOG_MARGIN * 2.0;

    /// Edge fade height for scrolling side panels (`16 pt` on 4 pt grid).
    pub const SCROLL_FADE_PANEL: f32 = PX_16;
    /// Edge fade/blur zone width on all four sides (top, bottom, left, right) of every main-area
    /// view in both regular and Zen modes (`24 pt` on 4 pt grid).
    pub const MAIN_EDGE_FADE: f32 = PX_24;
    /// Edge fade height for scrolling modal sheets (Settings, Help; `28 pt` on 4 pt grid).
    pub const SCROLL_FADE_DIALOG: f32 = PX_28;
    /// Default edge fade distance for compact dividers (`DividerSize::Sm`: menus, popups, find bar).
    pub const DIVIDER_FADE_SM: f32 = 48.0;
    /// Default edge fade distance for modal dividers (`DividerSize::Md`: `Ctrl+K`, `?` Help, Settings).
    pub const DIVIDER_FADE_MD: f32 = 96.0;
}

/// Linear's strict five-step corner radius vocabulary (`2 / 4 / 6 / 12 / 9999`).
pub mod radius {
    /// Micro indicators, typeset controls, minimap rectangles (`--radius-small`).
    #[allow(dead_code)]
    pub const SMALL: f32 = 2.0;
    /// Badges, tags, key caps, checkboxes, and inner controls inside `6 pt` tracks (`--radius-badges`).
    pub const INNER: f32 = 4.0;
    /// Buttons, icon buttons, inputs, list rows, menu rows, floating bars, subtle cards (`--radius-buttons`).
    pub const CONTROL: f32 = 6.0;
    /// Inputs, dialog buttons, segmented tracks, and subtle cards (`--radius-inputs`, `6 pt`).
    pub const FIELD: f32 = 6.0;
    /// Board columns (`--radius-cards`, `12 pt`).
    pub const COLUMN: f32 = 12.0;
    /// Modal dialogs, panel cards, floating popups/menus, and main workspace frame (`--radius-cards`, `12 pt`).
    pub const DIALOG: f32 = 12.0;
    /// Fully rounded pills (toasts, notices, count pills, pill buttons, switches; `--radius-pills`).
    pub const PILL: f32 = 9999.0;
}

/// Interactive control heights (strict 4 pt steps, all `>= 24 pt` pointer targets) and shared layout
/// dimensions.
pub mod size {
    /// Compact buttons inside a bar (title bar, mini-bar, find bar, toast actions, mode pills).
    pub const CONTROL_BAR: f32 = 24.0;
    /// Standalone panel controls (panel icon buttons, row buttons, segments, switch, search box).
    pub const CONTROL_PANEL: f32 = 28.0;
    /// Dialog buttons and single-line dialog inputs.
    pub const CONTROL_DIALOG: f32 = 32.0;

    /// Compact menu, palette, and settings navigation row height (`28 pt`, aligned with sidebar/outline rows).
    pub const MENU_ROW: f32 = CONTROL_PANEL;
    /// Window title bar height (`40 pt`).
    pub const TITLEBAR_H: f32 = 40.0;
    /// Top inset above the framed main surface when a docked sidebar is visible.
    pub const MAIN_TOP: f32 = super::space::PX_8;
    /// Shared left/right panel footer height (`40 pt`, aligned with `TITLEBAR_H` on 4 pt grid).
    pub const FOOTER_H: f32 = TITLEBAR_H;
    /// Docked outline panel width.
    pub const OUTLINE_W: f32 = crate::page::OUTLINE_W;

    /// Narrow modal dialog max width (Lock, Confirm).
    pub const DIALOG_W_SM: f32 = 400.0;
    /// Medium modal dialog max width (Trash).
    pub const DIALOG_W_MD: f32 = 460.0;
    /// Command palette / quick switcher max width.
    pub const DIALOG_W_PALETTE: f32 = 600.0;
    /// Settings dialog max width.
    pub const DIALOG_W_SETTINGS: f32 = 780.0;
    /// Note-area narrow breakpoint.
    pub const NARROW_NOTE_W: f32 = 720.0;

    /// Floating mini-bar geometry.
    pub const MINI_BTN: f32 = CONTROL_BAR;
    pub const MINI_ICON: f32 = 12.0;
    pub const MINI_BAR_PX: f32 = super::space::PAD_TRACK;
    pub const MINI_BAR_GAP: f32 = super::space::GAP_MICRO;
    pub const MINI_BAR_H: f32 = MINI_BTN + 2.0 * MINI_BAR_PX;

    /// Switch geometry (`48 × 28 pt` on 4 pt grid, `24 pt` knob with `2 pt` inset).
    pub const SWITCH_W: f32 = 48.0;
    pub const SWITCH_H: f32 = CONTROL_PANEL;
    pub const KNOB_INSET: f32 = super::space::PAD_TRACK;
    pub const KNOB: f32 = SWITCH_H - 2.0 * KNOB_INSET;

    /// Zen-mode edge hover hot band width (`14 pt`, `P-ZEN-01`).
    pub const ZEN_EDGE_W: f32 = 14.0;
    /// Vertical clearance between the Zen title bar and the edge hot band (`8 pt`).
    pub const ZEN_EDGE_TOP_GAP: f32 = super::space::PX_8;
    /// Minimum vertical span of a Zen edge hot band (`140 pt`).
    pub const ZEN_EDGE_MIN_H: f32 = 140.0;
    /// Maximum vertical span of a Zen edge hot band (`360 pt`).
    pub const ZEN_EDGE_MAX_H: f32 = 360.0;
    /// Fraction of remaining viewport height covered by a Zen edge hot band (`45%`).
    pub const ZEN_EDGE_H_RATIO: f32 = 0.45;

    /// Vertical `(top, height)` span of Zen edge hot bands (`P-ZEN-01`), anchored at
    /// `TITLEBAR_H + 8` down to top `45%` of remaining window height (clamped `140..360 pt`)
    /// so hot bands never collide with the top-right `zen-actions` pill.
    pub fn zen_edge_band(vh: f32) -> (f32, f32) {
        let top = TITLEBAR_H + ZEN_EDGE_TOP_GAP;
        let h = ((vh - top) * ZEN_EDGE_H_RATIO).clamp(ZEN_EDGE_MIN_H, ZEN_EDGE_MAX_H);
        (top, h)
    }
}

/// Interaction state opacities: disabled is distinct from busy.
pub mod state {
    /// Disabled icons and plain text labels.
    pub const DISABLED_CONTENT: f32 = 0.38;
    /// Disabled bordered buttons.
    pub const DISABLED_BORDERED: f32 = 0.45;
    /// Active async busy buttons (`Unlocking…`, `Locking…`, `Working…`).
    pub const BUSY: f32 = 0.65;
    /// Residual divider opacity at faded padding ends (soft whisper, never completely 0).
    pub const DIVIDER_EDGE_ALPHA: f32 = 0.28;
}

/// Named motion durations and springs.
pub mod motion {
    use super::*;

    pub use crate::motion::InputSource;

    /// Hover colour fade duration in seconds (100 ms).
    pub const HOVER_FADE: f32 = 0.1;
    /// Hover-revealed block and map-card controls fade-in duration in seconds (120 ms).
    pub const HOVER_REVEAL: f32 = 0.12;
    /// Modal dialog and scrim fade spring.
    pub const MODAL_SPRING: f32 = 0.08;
    /// Held board card/column tilt spring (120 ms, BRD-015).
    pub const TILT_SPRING: f32 = 0.12;
    /// In-place swap transition spring (160 ms).
    pub const SWAP_SPRING: f32 = 0.16;
    /// Sidebar and outline drawer slide spring (160 ms).
    pub const DRAWER_SPRING: f32 = 0.16;
    /// Tab switch slide spring (180 ms).
    pub const TAB_SLIDE_SPRING: f32 = 0.18;
    /// Board card/column layout glide and settle duration (180 ms, BRD-016, BRD-019).
    pub const LAYOUT_GLIDE_SPRING: f32 = crate::motion::LAYOUT_GLIDE_SPRING_SECS;
    /// Zen bar and HUD reveal spring (250 ms).
    pub const ZEN_REVEAL_SPRING: f32 = 0.25;
    /// Zen edge hot-band hover dwell before opening a floating edge panel (120 ms, `P-ZEN-01`).
    pub const ZEN_EDGE_DWELL_SECS: f64 = 0.12;
    /// Zen edge leave grace before closing after leaving both hot band and panel (160 ms, `P-ZEN-01`).
    pub const ZEN_EDGE_LEAVE_GRACE_SECS: f64 = 0.16;
    /// Post-keystroke suppression window blocking Zen edge opens while typing (600 ms, `P-ZEN-01`).
    pub const ZEN_TYPING_LOCK_SECS: f64 = 0.60;
    /// Active typing duration before non-focused chrome fades to `0%` opacity (800 ms, `P-ZEN-04`).
    pub const QUIET_TYPING_DELAY_SECS: f64 = 0.80;
    /// Cumulative pointer travel in points required to wake receded chrome (`> 12 px`, `P-ZEN-04`).
    pub const QUIET_TYPING_WAKE_PX: f32 = 12.0;
    /// Draining hairline duration for inline no-hole `UndoRow` list deletions (4 s, `P-MOT-05`).
    pub const INLINE_UNDO_SECS: f64 = crate::motion::INLINE_UNDO_SECS;

    /// The hover colour fade, gated by [`hover`].
    pub fn hover_fade() -> Anim {
        hover(Curve::linear(HOVER_FADE))
    }

    /// The fade of controls a hover reveals (block actions, code and table bars, map cards),
    /// gated by [`hover`].
    pub fn hover_reveal() -> Anim {
        hover(Curve::linear(HOVER_REVEAL))
    }

    /// Curve for a hover group's `hover_motion` (`P-MOT-01`): `anim`, or `Anim::INSTANT` under
    /// reduced motion, so hover controls appear and leave at once. Rune shortens only long
    /// curves under reduced motion, so a short hover fade must be gated here.
    pub fn hover(anim: impl Into<Anim>) -> Anim {
        if crate::motion::reduced() { Anim::INSTANT } else { anim.into() }
    }

    pub fn modal_spring() -> Spring {
        Spring::new(MODAL_SPRING, 0.0)
    }

    pub fn tilt_spring() -> Spring {
        Spring::new(TILT_SPRING, 0.0)
    }

    pub fn swap_spring() -> Spring {
        Spring::new(SWAP_SPRING, 0.0)
    }

    pub fn drawer_spring() -> Spring {
        Spring::new(DRAWER_SPRING, 0.0)
    }

    pub fn tab_spring() -> Spring {
        Spring::new(TAB_SLIDE_SPRING, 0.0)
    }

    pub fn layout_glide_spring() -> Spring {
        Spring::new(LAYOUT_GLIDE_SPRING, 0.0)
    }

    pub fn zen_spring() -> Spring {
        Spring::new(ZEN_REVEAL_SPRING, 0.0)
    }

    /// Physical direction an element travels on screen during a sliding transition.
    ///
    /// Design-system rule (`design/system/DESIGN.md`, Motion -> Directional continuity):
    /// every sliding animation must move in the direction of the underlying state change.
    /// Naming the travel direction rather than a raw `Edge` prevents inverted slides (such as a
    /// card's subtask checklist entering from below instead of unfolding downward).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Travel {
        Up,
        Down,
        Left,
        Right,
    }

    impl Travel {
        /// Edge the element starts outside when entering while moving in `self`.
        pub const fn enter_edge(self) -> Edge {
            match self {
                Travel::Up => Edge::Bottom,
                Travel::Down => Edge::Top,
                Travel::Left => Edge::Trailing,
                Travel::Right => Edge::Leading,
            }
        }

        /// Edge the element leaves through when exiting while moving in `self`.
        pub const fn exit_edge(self) -> Edge {
            match self {
                Travel::Up => Edge::Top,
                Travel::Down => Edge::Bottom,
                Travel::Left => Edge::Leading,
                Travel::Right => Edge::Trailing,
            }
        }
    }

    /// Reversible directional slide: enters moving in `enter_travel`, and exits moving back in
    /// `enter_travel.opposite()` (for drawers, disclosures, and items moving between two regions).
    pub fn slide_reversible(enter_travel: Travel, spring: Spring, fade: bool) -> Transition {
        if spring == Spring::NONE {
            return Transition::none();
        }
        let mut t = Transition::move_edge(enter_travel.enter_edge()).springs(SpringPair::new(spring, spring));
        if fade {
            t.insertion.opacity = 0.0;
            t.removal.opacity = 0.0;
        }
        t
    }

    /// Continuous directional swap pair: the incoming view enters moving in `travel` while the
    /// outgoing view exits in the same `travel` direction (for tabs, palette modes, and settings
    /// pages).
    pub fn slide_pair(travel: Travel, spring: Spring) -> (Transition, Transition) {
        if spring == Spring::NONE {
            return (Transition::none(), Transition::none());
        }
        let enter_edge = travel.enter_edge();
        let exit_edge = travel.exit_edge();
        let springs = SpringPair::new(spring, spring);
        let mut enter = Transition::move_edge(enter_edge).springs(springs);
        enter.removal = Effect { offset_fraction: exit_edge.direction(), ..Effect::IDENTITY };
        let exit = Transition::move_edge(exit_edge).springs(springs);
        (enter, exit)
    }

    /// Overlay opacity transition gated by input source and reduced motion (`P-MOT-01`).
    ///
    /// Keyboard-triggered opens and dismissals (`Ctrl+K`, quick-move pickers, `Shift+F10`, `Esc`)
    /// and reduced-motion frames resolve to `Transition::none()`. Pointer-triggered overlays fade
    /// with `spring` (for example `modal_spring()` or `drawer_spring()`).
    pub fn overlay_fade(spring: Spring, source: InputSource) -> Transition {
        if source.is_keyboard() || crate::motion::reduced() || spring == Spring::NONE {
            return Transition::none();
        }
        Transition::opacity().springs(SpringPair::new(spring, spring))
    }

    /// Modal dialog and popup fade gated by `source` (`modal_spring()` on pointer, instant on
    /// keyboard or reduced motion).
    pub fn modal_fade(source: InputSource) -> Transition {
        overlay_fade(modal_spring(), source)
    }

    /// Reversible directional overlay slide gated by `source` (`slide_reversible` on pointer,
    /// instant on keyboard or reduced motion), preserving directional continuity (`Travel`).
    pub fn overlay_slide(enter_travel: Travel, spring: Spring, fade: bool, source: InputSource) -> Transition {
        if source.is_keyboard() || crate::motion::reduced() {
            return Transition::none();
        }
        slide_reversible(enter_travel, spring, fade)
    }

    /// Continuous directional overlay swap pair gated by `source` (`slide_pair` on pointer,
    /// instant on keyboard or reduced motion), preserving directional continuity (`Travel`).
    pub fn overlay_slide_pair(travel: Travel, spring: Spring, source: InputSource) -> (Transition, Transition) {
        if source.is_keyboard() || crate::motion::reduced() {
            return (Transition::none(), Transition::none());
        }
        slide_pair(travel, spring)
    }

    /// Reversible slide transition for a Zen-mode floating edge panel (`P-ZEN-01`, `P-MOT-01`):
    /// `Travel::Right` on the left edge, `Travel::Left` on the right edge, using `drawer_spring()`.
    pub fn zen_edge_slide(edge: crate::app::ZenEdge, source: InputSource) -> Transition {
        let travel = match edge {
            crate::app::ZenEdge::Left => Travel::Right,
            crate::app::ZenEdge::Right => Travel::Left,
        };
        overlay_slide(travel, drawer_spring(), true, source)
    }

    /// Sliding indicator animation for segmented controls and mode switchers (`P-MOT-04`,
    /// `P-MOT-01`): pointer clicks glide on `tab_spring()` (`TAB_SLIDE_SPRING`), while keyboard
    /// switches and reduced motion snap immediately (`Anim::INSTANT`).
    pub fn segment_indicator_anim(source: InputSource) -> Anim {
        if source.is_keyboard() || crate::motion::reduced() {
            Anim::INSTANT
        } else {
            tab_spring().into()
        }
    }

    /// Opacity-only animation for chrome recession while typing (`P-ZEN-04`):
    /// smooth `zen_spring()` (250 ms) under normal motion, `Anim::INSTANT` under reduced motion
    /// or keyboard (`Esc`) wake (`P-MOT-01`).
    pub fn quiet_chrome_anim(instant: bool) -> Anim {
        if instant || crate::motion::reduced() {
            Anim::INSTANT
        } else {
            zen_spring().into()
        }
    }

    /// Anchored scale + fade transition for Preview footnote and wikilink bloom cards (`P-PRV-05`,
    /// `P-MOT-01`): keyboard (`Space`) opens and reduced-motion frames resolve to
    /// `Transition::none()`, while pointer hover blooms smoothly out of the anchored corner.
    pub fn bloom_transition(source: InputSource, flipped_left: bool, flipped_up: bool) -> Transition {
        if source.is_keyboard() || crate::motion::reduced() {
            return Transition::none();
        }
        let anchor = rune::Vec2::new(if flipped_left { 1.0 } else { 0.0 }, if flipped_up { 1.0 } else { 0.0 });
        Transition::scale_anchor(0.94, anchor).springs(SpringPair::new(tilt_spring(), modal_spring()))
    }
}

/// Unified elevation and surface-framing system: one place to configure every elevated surface's
/// hairline border (`border_spec` / `frame`) and neutral drop shadow (`shadows` / `apply`) across
/// all light and dark themes, with zero extra hard outer ring shadows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elevation {
    /// Floating mini-bars, formatting toolbar, toasts, tooltips and canvas HUDs.
    Toolbar,
    /// Embedded panel cards separated by a hairline border with zero outer drop shadow.
    Card,
    /// Menus, find bar, layout picker, autocomplete, bloom cards, and lightweight popups.
    Popup,
    /// Modal dialogs: Settings, Lock, Trash, Palette, Help, Edit sheet, Lightbox, Peek.
    Dialog,
    /// Raised active segment inside a segmented track and primary CTA buttons.
    Segment,
    /// Switch knob.
    Knob,
    /// Tight lift shadow.
    SelectionGlass,
}

impl Elevation {
    /// Unified hairline border `(width, color)` for this elevation tier.
    pub fn border_spec(self, p: &Pal) -> (f32, Color) {
        let color = match self {
            Elevation::Card => border::panel(p),
            _ => border::surface(p),
        };
        (border::HAIRLINE, color)
    }

    /// Unified neutral drop shadows for this elevation tier (pure soft shadows; borders are drawn
    /// once via [`Self::border_spec`] / [`Self::frame`], never duplicated as 0-blur black rings).
    pub fn shadows(self, p: &Pal, k: f32) -> Vec<Shadow> {
        match self {
            Elevation::Toolbar => vec![Shadow {
                x: 0.0,
                y: 2.0 * k,
                blur: 4.0 * k,
                spread: 0.0,
                color: Color::BLACK.alpha(if p.dark { 0.32 } else { 0.10 }),
                inset: false,
            }],
            Elevation::Card => Vec::new(),
            Elevation::Popup => vec![Shadow {
                x: 0.0,
                y: 4.0 * k,
                blur: 12.0 * k,
                spread: 0.0,
                color: Color::BLACK.alpha(if p.dark { 0.36 } else { 0.12 }),
                inset: false,
            }],
            Elevation::Dialog => vec![Shadow {
                x: 0.0,
                y: 4.0 * k,
                blur: 32.0 * k,
                spread: 0.0,
                color: Color::BLACK.alpha(if p.dark { 0.50 } else { 0.18 }),
                inset: false,
            }],
            Elevation::Segment => vec![Shadow {
                x: 0.0,
                y: 1.0 * k,
                blur: 2.0 * k,
                spread: 0.0,
                color: Color::BLACK.alpha(if p.dark { 0.30 } else { 0.10 }),
                inset: false,
            }],
            Elevation::Knob => vec![Shadow {
                x: 0.0,
                y: 1.0 * k,
                blur: 2.0 * k,
                spread: 0.0,
                color: Color::BLACK.alpha(0.25),
                inset: false,
            }],
            Elevation::SelectionGlass => vec![Shadow {
                x: 0.0,
                y: 2.0 * k,
                blur: 4.0 * k,
                spread: 0.0,
                color: Color::BLACK.alpha(if p.dark { 0.32 } else { 0.10 }),
                inset: false,
            }],
        }
    }

    /// Applies this elevation tier's shadows alone.
    pub fn apply(self, mut e: El, p: &Pal, k: f32) -> El {
        for sh in self.shadows(p, k) {
            e = e.box_shadow(sh);
        }
        e
    }

    /// Applies this elevation tier's unified hairline border and shadows in one call.
    pub fn frame(self, e: El, p: &Pal, k: f32) -> El {
        let (bw, bc) = self.border_spec(p);
        self.apply(e.border(bw * k, bc), p, k)
    }

    /// Like [`Self::frame`], with an explicit border colour (for example `border::panel(p)` on a
    /// floating `panel_card` over `p.side`).
    pub fn frame_with_border(self, e: El, p: &Pal, border_color: Color, k: f32) -> El {
        self.apply(e.border(border::HAIRLINE * k, border_color), p, k)
    }
}

/// Side-drawer shadow aligned with Linear's compact shadow spread.
pub fn drawer_shadow(p: &Pal, x: f32) -> Shadow {
    Shadow {
        x: x.signum() * 4.0,
        y: 0.0,
        blur: 16.0,
        spread: 0.0,
        color: Color::BLACK.alpha(if p.dark { 0.45 } else { 0.14 }),
        inset: false,
    }
}

/// Subtle Fey-style diffused outer accent edge glow for unified selection frames.
pub fn selection_glow(stroke: Color, dark: bool, blur: f32, alpha_dark: f32, alpha_light: f32) -> Shadow {
    Shadow {
        x: 0.0,
        y: 0.0,
        blur,
        spread: 0.0,
        color: stroke.alpha(if dark { alpha_dark } else { alpha_light }),
        inset: false,
    }
}

/// Named keyboard focus rings (unified Fey/Linear crisp accent rings).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusRing {
    /// Standard crisp flush accent ring on controls Tab reaches (1.5 wide, flush inside, contrast-verified accent).
    Standard,
    /// Tight flush accent ring for closely spaced controls such as find-bar buttons and task boxes.
    Tight,
    /// Single-line text input focus-within accent ring (1.5 wide, flush inside, contrast-verified accent).
    Input,
    /// Control seated inside a bordered input box, such as search-clear (1.5 wide, flush inside, contrast-verified accent).
    Inset,
}

impl FocusRing {
    pub fn spec(self, p: &Pal) -> (f32, f32, Color) {
        let accent = Roles::readable_on(Roles::readable_on(p.acc, p.bg, 3.1), p.side, 3.1);
        let input_accent = Roles::readable_on(Roles::readable_on(p.acc, p.bg, 4.5), p.side, 4.5);
        let w = border::ACTIVE;
        match self {
            FocusRing::Standard => (w, -w, accent),
            FocusRing::Tight => (w, -w, accent),
            FocusRing::Input => (w, -w, input_accent),
            FocusRing::Inset => (w, -w, accent),
        }
    }

    pub fn apply(self, e: El, p: &Pal) -> El {
        let (w, gap, c) = self.spec(p);
        match self {
            FocusRing::Input => e.focus_within_ring(w, gap, c),
            _ => e.focus_ring(w, gap, c),
        }
    }

    pub fn apply_when(self, e: El, p: &Pal, active: bool) -> El {
        if active { self.apply(e, p) } else { e }
    }
}

/// Background zone that determines hover, selection and contrast-lifted icon inks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    /// Title bar, dialogs, floating bars and welcome screen (`p.bg`).
    Chrome,
    /// Sidebar and outline panels (`p.side`).
    Panel,
    /// Reader page and map canvas (`Roles::new(p).bg`).
    Page,
}

impl Zone {
    pub fn bg(self, p: &Pal) -> Color {
        match self {
            Zone::Chrome | Zone::Page => p.bg,
            Zone::Panel => p.side,
        }
    }

    pub fn hover(self, p: &Pal) -> Color {
        crate::ui::components::Highlight::active_fill(p)
    }

    pub fn selected(self, p: &Pal) -> Color {
        crate::ui::components::Highlight::active_hover_fill(p)
    }

    /// Rest ink for icon buttons on this zone, lifted to at least 3.2:1 graphic contrast on every
    /// theme.
    pub fn icon_rest(self, p: &Pal) -> Color {
        let base = match self {
            Zone::Chrome | Zone::Page => p.mute,
            Zone::Panel => Roles::panel(p).dim,
        };
        Roles::readable_on(base, self.bg(p), 3.2)
    }
}
