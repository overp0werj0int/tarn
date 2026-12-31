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
/// `1.5 pt` marks a selection at rest and `2 pt` the keyboard focus ring.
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
    /// Selection at rest: selected cards, columns and nodes the keyboard is not on, drop zones.
    pub const ACTIVE: f32 = 1.5;
    /// The keyboard focus ring (WCAG 2.4.13 asks for 2). Rune rounds strokes down to whole pixels,
    /// so 1.5 drew a 1 px ring at 1x and 1.25x; 2 draws 2, 2, 3 and 4 px at 1x, 1.25x, 1.5x and 2x.
    pub const FOCUS: f32 = 2.0;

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

    /// Unified edge/corner margin for floating HUDs, bars, minimaps, selection bars, and find
    /// bars across all modes (`12 pt`, matching `map-zoom-hud` on the 4 pt grid).
    pub const FLOAT_EDGE: f32 = PX_12;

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

    /// Strong ease-out for everything that arrives or leaves: most of the travel happens in the
    /// first frames, so a press is answered at once.
    pub const EASE_OUT: rune::Easing = rune::Easing::cubic(0.23, 1.0, 0.32, 1.0);
    /// Menus, popovers and floating bars growing from what opened them (150 ms in, 100 ms out).
    pub const POPUP_IN: f32 = 0.15;
    pub const POPUP_OUT: f32 = 0.10;
    /// A tooltip's fade (125 ms in, 80 ms out), and how long after one hides the next shows at
    /// once, with no wait, as the pointer goes along a toolbar.
    pub const TIP_IN: f64 = 0.125;
    pub const TIP_OUT: f64 = 0.08;
    pub const TIP_SKIP: f64 = 0.3;
    /// Dialogs and the scrim behind them (200 ms in, 140 ms out).
    pub const DIALOG_IN: f32 = 0.20;
    pub const DIALOG_OUT: f32 = 0.14;
    /// Toasts and notices rising into the foot of the page (160 ms in, 140 ms out, RD-98).
    pub const TOAST_IN: f32 = 0.16;
    pub const TOAST_OUT: f32 = 0.14;
    /// How far a toast rises, in points: a nudge, since copying shows one many times a day.
    pub const TOAST_RISE: f32 = 8.0;
    /// The scale a popup or dialog grows from.
    pub const POP_SCALE: f32 = 0.97;
    /// The scale a held button shrinks to. A small icon button goes further, since 3 % of 28 pt
    /// would not show, and a card less, since 3 % of its width is a lurch.
    pub const PRESS_SCALE: f32 = 0.97;
    pub const PRESS_SCALE_ICON: f32 = 0.95;
    pub const PRESS_SCALE_CARD: f32 = 0.985;
    /// A press sinks in 100 ms and comes back in 160 ms.
    pub const PRESS_DOWN: f32 = 0.10;
    pub const PRESS_UP: f32 = 0.16;
    /// Hover colour fade duration in seconds (100 ms).
    pub const HOVER_FADE: f32 = 0.1;
    /// Hover-revealed block and map-card controls fade-in duration in seconds (120 ms).
    pub const HOVER_REVEAL: f32 = 0.12;
    /// Board drop-slot fade spring.
    pub const SLOT_SPRING: f32 = 0.08;
    /// Held board card/column tilt spring (120 ms, BRD-015).
    pub const TILT_SPRING: f32 = 0.12;
    /// In-place swap transition spring (160 ms).
    pub const SWAP_SPRING: f32 = 0.16;
    /// Sidebar and outline drawer slide spring (160 ms).
    pub const DRAWER_SPRING: f32 = 0.16;
    /// Tab and rail pill hover expansion duration in seconds (200 ms, Emil Kowalski ease-out).
    pub const TAB_EXPAND_DURATION: f32 = 0.20;
    /// Tab switch slide spring (180 ms).
    pub const TAB_SLIDE_SPRING: f32 = 0.18;
    /// Board card/column layout glide and settle duration (180 ms, BRD-016, BRD-019).
    pub const LAYOUT_GLIDE_SPRING: f32 = crate::motion::LAYOUT_GLIDE_SPRING_SECS;
    /// Chrome recession while typing (250 ms).
    pub const QUIET_CHROME_SPRING: f32 = 0.25;
    /// Active typing duration before non-focused chrome fades to `0%` opacity (800 ms, `P-ZEN-04`).
    pub const QUIET_TYPING_DELAY_SECS: f64 = 0.80;
    /// Cumulative pointer travel in points required to wake receded chrome (`> 12 px`, `P-ZEN-04`).
    pub const QUIET_TYPING_WAKE_PX: f32 = 12.0;
    /// Draining hairline duration for inline no-hole `UndoRow` list deletions (4 s, `P-MOT-05`).
    pub const INLINE_UNDO_SECS: f64 = crate::motion::INLINE_UNDO_SECS;

    /// A tween on [`EASE_OUT`] that turns back from where it is when reversed mid-flight.
    fn ease_out(secs: f32) -> Anim {
        Curve::tween_proportional(secs, EASE_OUT)
    }

    /// Tab pill and rail expansion under the pointer (200 ms [`EASE_OUT`]), interruptible, and
    /// instant under reduced motion.
    pub fn tab_expand_anim() -> Anim {
        if crate::motion::reduced() {
            Anim::INSTANT
        } else {
            ease_out(TAB_EXPAND_DURATION)
        }
    }

    /// Hover colour fade duration helper, gated by [`hover`].
    pub fn hover_fade() -> Anim {
        hover(Curve::tween(HOVER_FADE, rune::Easing::EASE))
    }

    /// The fade of controls a hover reveals (block actions, code and table bars, map cards, the
    /// zen bars), gated by [`hover`].
    pub fn hover_reveal() -> Anim {
        hover(Curve::tween(HOVER_REVEAL, rune::Easing::EASE))
    }

    /// Curve for a hover group's `hover_motion` (`P-MOT-01`): `anim`, or `Anim::INSTANT` under
    /// reduced motion, so hover controls appear and leave at once. Rune shortens only long
    /// curves under reduced motion, so a short hover fade must be gated here.
    pub fn hover(anim: impl Into<Anim>) -> Anim {
        if crate::motion::reduced() { Anim::INSTANT } else { anim.into() }
    }

    pub fn slot_spring() -> Spring {
        Spring::new(SLOT_SPRING, 0.0)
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

    pub fn quiet_chrome_spring() -> Spring {
        Spring::new(QUIET_CHROME_SPRING, 0.0)
    }

    /// How an element arrives and leaves: the shape it comes from and goes back to, and the curve
    /// of each way. Set it with [`Presence::on`]: an element with no presence of its own takes
    /// Rune's 300 ms fade, which nothing in Tarn wants.
    #[derive(Clone, Copy, Debug)]
    pub struct Presence {
        shape: Transition,
        curves: Option<(Anim, Anim)>,
    }

    impl Presence {
        /// Shows whole and goes in one frame.
        pub fn none() -> Self {
            Self { shape: Transition::none(), curves: None }
        }

        fn new(shape: Transition, enter: f32, exit: f32) -> Self {
            let leave = if exit > 0.0 { ease_out(exit) } else { Anim::INSTANT };
            Self { shape, curves: Some((ease_out(enter), leave)) }
        }

        fn gated(self, source: InputSource) -> Self {
            if source.is_keyboard() || crate::motion::reduced() { Self::none() } else { self }
        }

        pub fn on(self, e: El) -> El {
            let e = e.transition(self.shape);
            match self.curves {
                Some((enter, exit)) => e.transition_motion(enter, exit),
                // What it holds would still fade in on its own.
                None => e.mount_whole(),
            }
        }
    }

    /// A menu, popover or floating bar: it grows from `anchor`, the point of its own box (`0..1`
    /// each way) nearest what opened it, and shrinks back there. Instant from the keyboard
    /// (`P-MOT-01`) and under reduced motion, as are [`dialog`] and [`scrim`].
    pub fn popup(source: InputSource, anchor: [f32; 2]) -> Presence {
        let anchor = rune::Vec2::new(anchor[0], anchor[1]);
        Presence::new(Transition::scale_anchor(POP_SCALE, anchor), POPUP_IN, POPUP_OUT).gated(source)
    }

    /// The point of a popup's box `[x, y, w, h]` nearest `at`, for [`popup`].
    pub fn anchor_in(at: (f32, f32), [x, y, w, h]: [f32; 4]) -> [f32; 2] {
        let near = |at: f32, from: f32, len: f32| if len > 0.0 { ((at - from) / len).clamp(0.0, 1.0) } else { 0.0 };
        [near(at.0, x, w), near(at.1, y, h)]
    }

    /// A dialog, which belongs to no one place, so it grows about its middle.
    pub fn dialog(source: InputSource) -> Presence {
        Presence::new(Transition::scale(POP_SCALE), DIALOG_IN, DIALOG_OUT).gated(source)
    }

    /// The dim behind a dialog, in step with it.
    pub fn scrim(source: InputSource) -> Presence {
        Presence::new(fade_shape(), DIALOG_IN, DIALOG_OUT).gated(source)
    }

    /// A toast or notice: it rises into place and sinks back.
    pub fn toast() -> Presence {
        let rise = Transition::offset(0.0, TOAST_RISE).combined(fade_shape());
        Presence::new(rise, TOAST_IN, TOAST_OUT).gated(InputSource::Pointer)
    }

    /// A row or card joining a list its neighbours are making room in: it fades in on their glide.
    /// One that leaves goes at once, so its neighbours close over an empty place, not over it.
    pub fn arrive() -> Presence {
        Presence::new(fade_shape(), SWAP_SPRING, 0.0).gated(InputSource::Pointer)
    }

    /// A control that mounts under the pointer, such as a tab's close button.
    pub fn hover_mount() -> Presence {
        Presence::new(fade_shape(), HOVER_REVEAL, HOVER_FADE).gated(InputSource::Pointer)
    }

    /// Opacity alone. [`Presence`] brings the curves, so the springs here never run.
    fn fade_shape() -> Transition {
        Transition::opacity().springs(SpringPair::NONE)
    }

    /// Whatever `parent` loses in this change goes at once. The curve has to be overridden as well
    /// as the shape: a child keeps its own [`Presence`] curve otherwise and lingers for its length.
    pub fn drop_at_once(parent: El) -> El {
        parent.child_exit(Transition::none()).child_exit_motion(Anim::INSTANT)
    }

    /// Press feedback: `e` sinks to `scale` while held. Rune keeps it off under reduced motion.
    pub fn pressable(e: El, scale: f32) -> El {
        e.press_scale(scale).press_motion(Curve::tween(PRESS_DOWN, EASE_OUT), Curve::tween(PRESS_UP, EASE_OUT))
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

    /// The last share of a slide over which it may fade. Rune fades every exit across its whole
    /// travel otherwise, so a panel or page would dissolve while it slides away.
    const OPAQUE_EXIT: f32 = 0.01;

    /// Reversible directional slide: enters moving in `enter_travel`, and exits moving back in
    /// `enter_travel.opposite()` (for drawers, disclosures, and items moving between two regions).
    pub fn slide_reversible(enter_travel: Travel, spring: Spring, fade: bool) -> Transition {
        if spring == Spring::NONE {
            return Transition::none();
        }
        let mut t = Transition::move_edge(enter_travel.enter_edge()).springs(SpringPair::new(spring, spring));
        if fade {
            t.insertion.opacity = 0.0;
            t
        } else {
            t.fade_last(OPAQUE_EXIT)
        }
    }

    /// A side panel's slide in from its edge, moving in `enter_travel`, and back out the same way.
    /// `App`'s toggles put the page on the same curve (`crate::motion::slide_panels`).
    pub fn panel(e: El, enter_travel: Travel) -> El {
        if crate::motion::reduced() {
            return Presence::none().on(e);
        }
        let slide = slide_reversible(enter_travel, drawer_spring(), false);
        e.transition(slide).transition_motion(crate::motion::PANEL_SLIDE, crate::motion::PANEL_SLIDE)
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
        (enter.fade_last(OPAQUE_EXIT), exit.fade_last(OPAQUE_EXIT))
    }

    /// Overlay opacity transition gated by input source and reduced motion (`P-MOT-01`).
    ///
    /// Keyboard-triggered opens and dismissals (`Ctrl+K`, quick-move pickers, `Shift+F10`, `Esc`)
    /// and reduced-motion frames resolve to `Transition::none()`. Pointer-triggered overlays fade
    /// with `spring` (for example `drawer_spring()`).
    pub fn overlay_fade(spring: Spring, source: InputSource) -> Transition {
        if source.is_keyboard() || crate::motion::reduced() || spring == Spring::NONE {
            return Transition::none();
        }
        Transition::opacity().springs(SpringPair::new(spring, spring))
    }

    /// Continuous directional overlay swap pair gated by `source` (`slide_pair` on pointer,
    /// instant on keyboard or reduced motion), preserving directional continuity (`Travel`).
    pub fn overlay_slide_pair(travel: Travel, spring: Spring, source: InputSource) -> (Transition, Transition) {
        if source.is_keyboard() || crate::motion::reduced() {
            return (Transition::none(), Transition::none());
        }
        slide_pair(travel, spring)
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
    /// smooth `quiet_chrome_spring()` (250 ms) under normal motion, `Anim::INSTANT` under reduced motion
    /// or keyboard (`Esc`) wake (`P-MOT-01`).
    pub fn quiet_chrome_anim(instant: bool) -> Anim {
        if instant || crate::motion::reduced() {
            Anim::INSTANT
        } else {
            quiet_chrome_spring().into()
        }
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
        if crate::theme::wireframe() {
            return Vec::new();
        }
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
    if crate::theme::wireframe() {
        return Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 0.0, color: Color::TRANSPARENT, inset: false };
    }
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
    if crate::theme::wireframe() {
        return Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 0.0, color: Color::TRANSPARENT, inset: false };
    }
    Shadow {
        x: 0.0,
        y: 0.0,
        blur,
        spread: 0.0,
        color: stroke.alpha(if dark { alpha_dark } else { alpha_light }),
        inset: false,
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
    /// theme. Unified across chrome, panel, and page zones so topbar, sidebar, and footer icons
    /// share identical weight and visual tone.
    pub fn icon_rest(self, p: &Pal) -> Color {
        Roles::readable_on(p.mute, self.bg(p), 3.2)
    }
}
