//! Unified desktop design tokens: spacing, corner radii, control heights, elevation shadows,
//! motion durations, interaction states, focus rings and surface roles.
//!
//! Every component under `ui/components/` reads its geometry and interaction style from here so
//! a change in one place updates every screen.

use rune::{Anim, Color, Curve, Edge, Effect, El, Shadow, Spring, SpringPair, Transition};

use crate::roles::Roles;
use crate::theme::{Pal, rgba};

/// Spacing and distancing scale: 4 pt grid with compact desktop half-steps (`6` and `10`) plus
/// `1` and `2` micro steps.
pub mod space {
    pub const PX_1: f32 = 1.0;
    pub const PX_2: f32 = 2.0;
    pub const PX_4: f32 = 4.0;
    pub const PX_6: f32 = 6.0;
    pub const PX_8: f32 = 8.0;
    pub const PX_10: f32 = 10.0;
    pub const PX_12: f32 = 12.0;
    pub const PX_16: f32 = 16.0;
    pub const PX_24: f32 = 24.0;
    pub const PX_32: f32 = 32.0;

    /// Between adjacent list rows or mini-bar icon buttons.
    pub const GAP_MICRO: f32 = PX_1;
    /// Between an icon and its count, or sibling controls in a tight bar.
    pub const GAP_TIGHT: f32 = PX_4;
    /// Between a field label and its input, or a dialog title and description.
    pub const GAP_FIELD: f32 = PX_6;
    /// Between adjacent buttons or inputs in a row.
    pub const GAP_CONTROL: f32 = PX_8;
    /// Between form groups or items in a header.
    pub const GAP_GROUP: f32 = PX_12;
    /// Between sections inside a dialog or settings page.
    pub const GAP_SECTION: f32 = PX_16;

    /// Track inset inside segmented controls, mini-bars and switches.
    pub const PAD_TRACK: f32 = PX_2;
    /// Horizontal padding inside single-line text inputs and menu rows.
    pub const PAD_INPUT_X: f32 = PX_10;
    /// Horizontal padding inside text buttons.
    pub const PAD_BUTTON_X: f32 = PX_12;
    /// Padding inside modal dialogs.
    pub const PAD_DIALOG: f32 = PX_24;
    /// Wide body padding in Settings.
    pub const PAD_DIALOG_WIDE: f32 = PX_32;

    /// Minimum clearance between a modal dialog and one window edge.
    pub const DIALOG_MARGIN: f32 = PX_24;
    /// Total horizontal or vertical window clearance (`2 * DIALOG_MARGIN`).
    pub const DIALOG_MARGIN_BOTH: f32 = DIALOG_MARGIN * 2.0;

    /// Edge fade height for scrolling side panels.
    pub const SCROLL_FADE_PANEL: f32 = 14.0;
    /// Edge fade height for scrolling modal sheets (Settings, Help).
    pub const SCROLL_FADE_DIALOG: f32 = 28.0;
}

/// Concentric corner radius scale: four steps plus pill (`outer = inner + container_pad`).
pub mod radius {
    /// Controls inside a `CONTROL`-radius bar, row or field, key caps, inline tags.
    pub const INNER: f32 = 4.0;
    /// Icon buttons, list rows, floating bars, segments, sidebar search.
    pub const CONTROL: f32 = 6.0;
    /// Text buttons (primary, outline, destructive), dialog inputs, segmented tracks, cards, menus.
    pub const FIELD: f32 = 8.0;
    /// Board columns (BRD-008).
    pub const COLUMN: f32 = 10.0;
    /// Modal dialogs (Settings, Lock, Trash, Palette, Help, Edit sheet).
    pub const DIALOG: f32 = 12.0;
    /// Fully rounded pills (toasts, notices, count pills).
    pub const PILL: f32 = 999.0;
}

/// Interactive control heights (4 pt steps, all `>= 24 pt` pointer targets) and shared layout
/// dimensions.
pub mod size {
    /// Compact buttons inside a bar (title bar, mini-bar, find bar, toast actions, mode pills).
    pub const CONTROL_BAR: f32 = 24.0;
    /// Standalone panel controls (panel icon buttons, row buttons, segments, switch, search box).
    pub const CONTROL_PANEL: f32 = 28.0;
    /// Dialog buttons and single-line dialog inputs.
    pub const CONTROL_DIALOG: f32 = 32.0;

    /// Menu and settings navigation row height.
    pub const MENU_ROW: f32 = 30.0;
    /// Command palette / quick switcher row height.
    /// Legacy command palette row height (palette now shares `MENU_ROW`).
    #[allow(dead_code)]
    pub const PALETTE_ROW: f32 = 36.0;
    /// Window title bar height.
    pub const TITLEBAR_H: f32 = 40.0;
    /// Top inset above the framed main surface when a docked sidebar is visible.
    pub const MAIN_TOP: f32 = super::space::PX_8;
    /// Shared left/right panel footer height (`CONTROL_PANEL` + 6 pt top/bottom pad + 1 pt border).
    pub const FOOTER_H: f32 = CONTROL_PANEL + 2.0 * super::space::PX_6 + 1.0;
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

    /// Switch geometry.
    pub const SWITCH_W: f32 = 50.0;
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
    /// Hover dwell before a Preview footnote/wikilink bloom card opens (120 ms, `P-PRV-05`).
    #[allow(dead_code)]
    pub const BLOOM_DWELL_SECS: f64 = crate::reader::BLOOM_DWELL_SECS;
    /// Exit grace after leaving both marker and bloom card (160 ms, `P-PRV-05`).
    #[allow(dead_code)]
    pub const BLOOM_LEAVE_GRACE_SECS: f64 = crate::reader::BLOOM_LEAVE_GRACE_SECS;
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

/// Theme-aware elevations. Light themes cast warm brown shadows; dark themes cast deep neutral
/// shadows so popups and dialogs separate cleanly on dark backgrounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elevation {
    /// Floating mini-bars, formatting toolbar, toasts and canvas HUDs.
    Toolbar,
    /// Elevated inset panel cards (e.g. sidebar Open tabs card on flat sidebar bg).
    Card,
    /// Menus, find bar and lightweight popups.
    Popup,
    /// Modal dialogs: Settings, Lock, Trash, Palette, Help and Edit sheet.
    Dialog,
    /// Raised active segment inside a segmented track.
    Segment,
    /// Switch knob.
    Knob,
    /// Sliding selection glass lift shadow (`components::SelectionGlass`, `MAP-055`, `BRD-012`).
    SelectionGlass,
}

impl Elevation {
    pub fn shadows(self, p: &Pal, k: f32) -> Vec<Shadow> {
        let ring = if p.dark { Color::BLACK.alpha(0.32) } else { rgba("#1e1405", 0.10) };
        match self {
            Elevation::Toolbar => vec![Shadow {
                x: 0.0,
                y: 2.0 * k,
                blur: 10.0 * k,
                spread: -2.0 * k,
                color: Color::BLACK.alpha(if p.dark { 0.32 } else { 0.10 }),
                inset: false,
            }],
            Elevation::Card => vec![
                Shadow {
                    x: 0.0,
                    y: 3.0 * k,
                    blur: 10.0 * k,
                    spread: 0.0,
                    color: if p.dark { Color::BLACK.alpha(0.38) } else { rgba("#1e1405", 0.085) },
                    inset: false,
                },
                Shadow {
                    x: 0.0,
                    y: 1.0 * k,
                    blur: 2.0 * k,
                    spread: 0.0,
                    color: if p.dark { Color::BLACK.alpha(0.28) } else { rgba("#1e1405", 0.055) },
                    inset: false,
                },
            ],
            Elevation::Popup => vec![
                Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0 * k, color: ring, inset: false },
                Shadow {
                    x: 0.0,
                    y: 14.0 * k,
                    blur: 34.0 * k,
                    spread: -10.0 * k,
                    color: if p.dark { Color::BLACK.alpha(0.55) } else { rgba("#281c0a", 0.30) },
                    inset: false,
                },
            ],
            Elevation::Dialog => vec![
                Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0 * k, color: ring, inset: false },
                Shadow {
                    x: 0.0,
                    y: 24.0 * k,
                    blur: 60.0 * k,
                    spread: -16.0 * k,
                    color: if p.dark { Color::BLACK.alpha(0.65) } else { rgba("#281c0a", 0.38) },
                    inset: false,
                },
            ],
            Elevation::Segment => vec![
                Shadow {
                    x: 0.0,
                    y: 1.0 * k,
                    blur: 2.0 * k,
                    spread: 0.0,
                    color: if p.dark { Color::BLACK.alpha(0.35) } else { rgba("#281c0a", 0.14) },
                    inset: false,
                },
                Shadow {
                    x: 0.0,
                    y: 0.0,
                    blur: 0.0,
                    spread: 1.0 * k,
                    color: if p.dark { Color::BLACK.alpha(0.20) } else { rgba("#281c0a", 0.05) },
                    inset: false,
                },
            ],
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
                blur: 8.0 * k,
                spread: -k,
                color: Color::BLACK.alpha(if p.dark { 0.30 } else { 0.12 }),
                inset: false,
            }],
        }
    }

    pub fn apply(self, mut e: El, p: &Pal, k: f32) -> El {
        for sh in self.shadows(p, k) {
            e = e.box_shadow(sh);
        }
        e
    }
}

/// Side-drawer shadow matching `Elevation::Toolbar` along the horizontal axis.
pub fn drawer_shadow(p: &Pal, x: f32) -> Shadow {
    Shadow {
        x,
        y: 0.0,
        blur: 22.0,
        spread: -4.0,
        color: Color::BLACK.alpha(if p.dark { 0.5 } else { 0.12 }),
        inset: false,
    }
}

/// Subtle Fey-style diffused inner accent edge glow for unified selection frames.
pub fn selection_glow(stroke: Color, dark: bool, blur: f32, alpha_dark: f32, alpha_light: f32) -> Shadow {
    Shadow {
        x: 0.0,
        y: 0.0,
        blur,
        spread: 0.0,
        color: stroke.alpha(if dark { alpha_dark } else { alpha_light }),
        inset: true,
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
        match self {
            FocusRing::Standard => (1.5, -1.5, accent),
            FocusRing::Tight => (1.5, -1.5, accent),
            FocusRing::Input => (1.5, -1.5, input_accent),
            FocusRing::Inset => (1.5, -1.5, accent),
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
