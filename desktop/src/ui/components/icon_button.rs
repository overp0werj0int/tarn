//! Unified icon and toggle buttons (`SZ-02`, `SZ-03`, `LK-10`, `LK-13`, `IX-12`).
//!
//! Strictly two sizes (`IconButtonSize::Sm` 24 × 24, `IconButtonSize::Md` 28 × 28), optional
//! zoom scaling for canvas bars (`scale`), optional short text glyphs (such as Find bar `Aa`/`W`
//! or stepper `−`/`+`), optional hover-group opacity reveal, and rotating disclosure chevron
//! support.

use rune::{Color, Cursor, El, Icon, LiveText, Spring, Tx, icon, row, text};

use super::{Control, Highlight, Selectable, label};
use crate::app::App;
use crate::roles::Roles;
use crate::theme::Pal;
use crate::ui::focus;
use crate::ui::styles::{self, nav};
use crate::ui::tokens::{Zone, motion, radius, size, space, state};

/// Coupled target size, glyph size and corner radius — locked to 2 sizes maximum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconButtonSize {
    /// Compact bar, titlebar, mini-bar, find-bar, and row-action icon button: 24 × 24, 14 pt icon.
    Sm,
    /// Formatting toolbar and modal dialog header icon button: 28 × 28, 16 pt icon.
    Md,
}

impl IconButtonSize {
    pub const fn target(self) -> f32 {
        match self {
            IconButtonSize::Sm => size::CONTROL_BAR,
            IconButtonSize::Md => size::CONTROL_PANEL,
        }
    }

    pub const fn icon(self) -> f32 {
        match self {
            IconButtonSize::Sm => 14.0,
            IconButtonSize::Md => 16.0,
        }
    }

    pub const fn radius(self) -> f32 {
        radius::CONTROL
    }

    /// Where a button of this size rests, from its drawn rect. A press handler reads that rect
    /// while the button is still sunk, and a menu hung from it would sit off by the difference.
    /// An empty rect, from a button not drawn yet, stays empty.
    pub fn rest_rect(self, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
        if w <= 0.0 || h <= 0.0 {
            return [x, y, w, h];
        }
        let side = self.target();
        [x + (w - side) / 2.0, y + (h - side) / 2.0, side, side]
    }
}

/// Active-state visual treatment and accessibility role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggleKind {
    /// Plain push button (`role="button"`).
    Button,
    /// Chrome/panel toggle (`role="switch"`), ink when active: unified active-control fill and hairline.
    Switch(bool),
    /// Panel push button with open-layer highlight (`role="button"`): panel `selected` fill when active.
    PanelActive(bool),
    /// Accent switch (`role="switch"`): active wash + accent hairline + accent ink (toolbar, find toggles).
    AccentSwitch(bool),
    /// Radio toggle inside a toolbar group (`role="radio"`): active wash + accent ink.
    Radio(bool),
}

enum GlyphContent {
    Icon(&'static Icon),
    Text(String),
}

/// Builder for Tarn's unified icon button, icon toggle, and compact text-glyph button.
pub struct IconButton<'a> {
    p: &'a Pal,
    key: String,
    glyph: GlyphContent,
    live_text: Option<&'a LiveText>,
    help: String,
    aria_label: Option<String>,
    size: IconButtonSize,
    zone: Zone,
    toggle: ToggleKind,
    disabled: bool,
    tint: Option<(Color, Color)>,
    outlined: bool,
    inner_radius: bool,
    count: Option<usize>,
    scale: f32,
    rotate: Option<(f32, Option<Spring>)>,
    expanded: Option<bool>,
    group_opacity: Option<(f32, f32)>,
    cursor_pointer: bool,
    focus_stop: bool,
    keeps_selection: bool,
    no_window_drag: bool,
}

impl<'a> IconButton<'a> {
    pub fn new(p: &'a Pal, key: impl Into<String>, glyph: &'static Icon, help: impl Into<String>) -> Self {
        Self {
            p,
            key: key.into(),
            glyph: GlyphContent::Icon(glyph),
            live_text: None,
            help: help.into(),
            aria_label: None,
            size: IconButtonSize::Md,
            zone: Zone::Chrome,
            toggle: ToggleKind::Button,
            disabled: false,
            tint: None,
            outlined: false,
            inner_radius: false,
            count: None,
            scale: 1.0,
            rotate: None,
            expanded: None,
            group_opacity: None,
            cursor_pointer: false,
            focus_stop: false,
            keeps_selection: false,
            no_window_drag: false,
        }
    }

    /// Compact button showing a short text glyph (`"Aa"`, `"W"`, `"−"`, `"+"`) inside the unified
    /// `IconButton` geometry and interaction model.
    pub fn text(p: &'a Pal, key: impl Into<String>, glyph: impl Into<String>, help: impl Into<String>) -> Self {
        Self {
            p,
            key: key.into(),
            glyph: GlyphContent::Text(glyph.into()),
            live_text: None,
            help: help.into(),
            aria_label: None,
            size: IconButtonSize::Sm,
            zone: Zone::Chrome,
            toggle: ToggleKind::Button,
            disabled: false,
            tint: None,
            outlined: false,
            inner_radius: false,
            count: None,
            scale: 1.0,
            rotate: None,
            expanded: None,
            group_opacity: None,
            cursor_pointer: false,
            focus_stop: false,
            keeps_selection: false,
            no_window_drag: false,
        }
    }

    /// Standard modal dialog close button (`SZ-02`, `SZ-08`): 28 × 28 (`IconButtonSize::Md`).
    pub fn close(p: &'a Pal, key: impl Into<String>, help: impl Into<String>) -> Self {
        Self::new(p, key, &crate::ui::icons::CLOSE, help)
            .size(IconButtonSize::Md)
            .aria_label("Close")
    }

    /// Standard disclosure chevron button (`24 × 24`, rotating `CHEVRON_RIGHT`, `expanded` state).
    pub fn disclosure(p: &'a Pal, key: impl Into<String>, open: bool, help: impl Into<String>) -> Self {
        let angle = if open { std::f32::consts::FRAC_PI_2 } else { 0.0 };
        let spring = if crate::motion::reduced() { None } else { Some(motion::drawer_spring()) };
        Self::new(p, key, &crate::ui::icons::CHEVRON_RIGHT, help)
            .size(IconButtonSize::Sm)
            .inner_radius()
            .expanded(open)
            .rotate(angle, spring)
    }

    pub fn size(mut self, size: IconButtonSize) -> Self {
        self.size = size;
        self
    }

    pub fn zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    pub fn toggle(mut self, kind: ToggleKind) -> Self {
        self.toggle = kind;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Overrides `(rest, hover)` icon colours (for example, accent tint on an unlocked lock icon).
    pub fn tint(mut self, rest: Color, hot: Color) -> Self {
        self.tint = Some((rest, hot));
        self
    }

    /// Renders a bordered surface button.
    pub fn outlined(mut self) -> Self {
        self.outlined = true;
        self
    }

    /// Uses concentric `radius::INNER` (4 pt) when seated inside a 2 pt-padded `radius::CONTROL`
    /// track (mini-bar, search input, find bar).
    pub fn inner_radius(mut self) -> Self {
        self.inner_radius = true;
        self
    }

    /// Zoom scale multiplier for world-space canvas bars (defaults to `1.0`).
    pub fn scale(mut self, k: f32) -> Self {
        self.scale = k;
        self
    }

    /// Rotates the inner glyph by `radians` with an optional spring.
    pub fn rotate(mut self, radians: f32, spring: Option<Spring>) -> Self {
        self.rotate = Some((radians, spring));
        self
    }

    /// Marks `aria-expanded` on disclosure / dropdown icon buttons.
    pub fn expanded(mut self, open: bool) -> Self {
        self.expanded = Some(open);
        self
    }

    /// Hover-group opacity reveal (`(rest, hover)`) for inline row action buttons.
    pub fn group_opacity(mut self, rest: f32, hot: f32) -> Self {
        self.group_opacity = Some((rest, hot));
        self
    }

    pub fn cursor_pointer(mut self, on: bool) -> Self {
        self.cursor_pointer = on;
        self
    }

    /// Optional numeric count shown beside the icon (11 pt panel font, `SZ-09`).
    #[allow(dead_code)]
    pub fn count(mut self, count: Option<usize>) -> Self {
        self.count = count.filter(|&n| n > 0);
        self
    }

    pub fn aria_label(mut self, label: impl Into<String>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    pub fn focus_stop(mut self) -> Self {
        self.focus_stop = true;
        self
    }

    pub fn keeps_text_selection(mut self) -> Self {
        self.keeps_selection = true;
        self
    }

    pub fn no_window_drag(mut self) -> Self {
        self.no_window_drag = true;
        self
    }

    /// Binds a GPU `LiveText` source to an `IconButton::text` glyph so rapid updates (such as
    /// canvas zoom percentage) repaint without triggering a full view rebuild.
    pub fn live_text(mut self, live: &'a LiveText) -> Self {
        self.live_text = Some(live);
        self
    }

    fn render_glyph(&self, color: Color, hot: Option<Color>) -> El {
        let k = self.scale;
        let glyph_sz = if self.inner_radius && self.size == IconButtonSize::Sm {
            size::MINI_ICON * k
        } else {
            self.size.icon() * k
        };
        let mut g = match &self.glyph {
            GlyphContent::Icon(ic) => {
                let el = icon(ic, glyph_sz).color(color);
                if let Some(h) = hot { el.group_color(h) } else { el }
            }
            GlyphContent::Text(s) => {
                let mut st = styles::sans(styles::scale::SMALL * k, styles::weight::MEDIUM);
                if self.live_text.is_some() {
                    st = st.features(styles::INTER_FEATURES_TNUM);
                }
                let mut el = label(s.clone(), st, color);
                if let Some(live) = self.live_text {
                    el = el.live_text(live);
                }
                if let Some(h) = hot { el.group_color(h) } else { el }
            }
        };
        if let Some((angle, spring)) = self.rotate {
            g = if let Some(sp) = spring {
                g.rotate(angle).rotate_motion(sp)
            } else {
                g.rotate(angle)
            };
        }
        g
    }

    fn build_shell(self, focusable: bool) -> (El, bool) {
        let p = self.p;
        let c = Roles::panel(p);
        let k = self.scale;
        let interactive = !self.disabled;
        let target = self.size.target() * k;
        let rad = (if self.inner_radius { radius::INNER } else { self.size.radius() }) * k;
        let a11y = self.aria_label.clone().unwrap_or_else(|| self.help.clone());
        let hover_bg = self.zone.hover(p);
        let (rest_ink, hot_ink) = self.tint.unwrap_or_else(|| {
            let hot = match self.zone {
                Zone::Panel => c.text,
                Zone::Chrome | Zone::Page => p.ink,
            };
            (self.zone.icon_rest(p), hot)
        });

        let key = self.key.clone();
        let base = if self.focus_stop && interactive { focus::stop(row()) } else { row() };
        let mut e = base.key(key.clone()).center().radius(rad).label(a11y).transition(rune::Transition::none());
        if !self.help.is_empty() {
            e = e.help(self.help.clone());
        }
        if let Some(open) = self.expanded {
            e = e.expanded(open);
        }
        if self.count.is_some() {
            e = e.min_w(target).h(target).px(space::PX_6 * k).gap(space::GAP_TIGHT * k);
        } else {
            e = e.size(target, target);
        }
        if self.no_window_drag {
            e = e.no_window_drag();
        }
        if self.cursor_pointer && interactive {
            e = e.cursor(Cursor::Pointer);
        }
        if let Some((rest_op, hot_op)) = self.group_opacity {
            e = e.group_opacity(rest_op, hot_op);
        }

        let edge = if matches!(self.zone, Zone::Panel) { c.hairline } else { p.line };
        if self.disabled {
            if self.outlined {
                e = e.border(1.0 * k, edge.alpha(0.45)).border_layout();
            }
            let g = self.render_glyph(rest_ink.alpha(state::DISABLED_CONTENT), None);
            return (e.disabled(true).child(g.mount_whole()), false);
        }

        let sel_bg = self.zone.selected(p);
        let (icon_el, count_ink, hl_fill) = match self.toggle {
            ToggleKind::Button => {
                e = e.role("button");
                if self.outlined {
                    e = e.fill(hover_bg).border(1.0 * k, edge).border_layout();
                    (self.render_glyph(hot_ink, None), c.faint, sel_bg)
                } else {
                    e = e.hover_group();
                    (self.render_glyph(rest_ink, Some(hot_ink)), c.faint, hover_bg)
                }
            }
            ToggleKind::Switch(on) => {
                e = e.role("switch").checked(on);
                if on {
                    e = Highlight::apply_active_control(e, p, k);
                    (self.render_glyph(hot_ink, None), hot_ink, sel_bg)
                } else {
                    e = e.hover_group();
                    (self.render_glyph(rest_ink, Some(hot_ink)), c.faint, hover_bg)
                }
            }
            ToggleKind::PanelActive(on) => {
                e = e.role("button");
                if on {
                    e = Highlight::apply_active_control(e, p, k);
                    (self.render_glyph(hot_ink, None), c.text, sel_bg)
                } else {
                    e = e.hover_group();
                    (self.render_glyph(rest_ink, Some(hot_ink)), c.faint, hover_bg)
                }
            }
            ToggleKind::AccentSwitch(on) => {
                e = e.role("switch").checked(on);
                if on {
                    e = Highlight::apply_active_control(e, p, k);
                    (self.render_glyph(p.acc, None), p.acc, sel_bg)
                } else {
                    e = e.hover_group();
                    (self.render_glyph(rest_ink, Some(hot_ink)), c.faint, hover_bg)
                }
            }
            ToggleKind::Radio(on) => {
                e = e.role("radio").checked(on);
                if on {
                    e = Highlight::apply_active_control(e, p, k);
                    (self.render_glyph(p.acc, None), p.acc, sel_bg)
                } else if self.outlined {
                    e = e.fill(hover_bg).border(1.0 * k, edge).border_layout().hover_group();
                    (self.render_glyph(rest_ink, Some(hot_ink)), c.faint, sel_bg)
                } else {
                    e = e.hover_group();
                    (self.render_glyph(rest_ink, Some(hot_ink)), c.faint, hover_bg)
                }
            }
        };

        e = e.hover(hl_fill);
        if focusable {
            e = e.selection(p, self.zone);
        }
        if self.keeps_selection {
            e = e.keeps_text_selection();
        }
        // Whole with the button, which carries any entrance of its own.
        e = e.child(icon_el.mount_whole());
        if let Some(n) = self.count {
            e = e.child(
                text(n.to_string())
                    .mount_whole()
                    .font(nav(styles::scale::SMALL, false).features(styles::INTER_FEATURES_TNUM))
                    .color(count_ink),
            );
        }
        (e, true)
    }

    pub fn on_press(self, run: impl Fn(&mut App, &mut Tx) + 'static) -> El {
        let (e, interactive) = self.build_shell(true);
        if interactive { motion::pressable(e, motion::PRESS_SCALE_ICON).control(run) } else { e }
    }

    /// Pointer-only activation (no Tab stop / `focusable(true)`), for hover-revealed inline row
    /// buttons whose parent list item already handles keyboard shortcuts (e.g. sidebar close `×`,
    /// folder `+`, note pin, outline chevron). Suppresses any focus ring so the icon never draws
    /// a nested outline inside its enclosing focused row.
    pub fn on_press_pointer(self, run: impl Fn(&mut App, &mut Tx) + 'static) -> El {
        let (e, interactive) = self.build_shell(false);
        if interactive { motion::pressable(e, motion::PRESS_SCALE_ICON).no_focus_ring().on_press(run) } else { e }
    }

    pub fn el(self) -> El {
        self.build_shell(false).0
    }
}
