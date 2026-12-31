//! Unified text button (`SZ-01`, `SP-04`, `LK-02`, `LK-10`).
//!
//! Strictly two sizes (`ButtonSize::Sm` 24 pt, `ButtonSize::Md` 32 pt), zone-aware hover and
//! border tokens, and typed variants covering primary, outline, ghost, pill, destructive, and busy
//! states.

use rune::{Color, El, Tx, row};

use super::{Control, Selectable, label};
use crate::app::App;
use crate::roles::Roles;
use crate::theme::Pal;
use crate::ui::focus;
use crate::ui::styles::{self, error_ink};
use crate::ui::tokens::{Elevation, Zone, border, motion, radius, size, space, state};

/// Visual intent of a text button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVariant {
    /// Solid accent fill (`p.button`) with high-contrast `p.on_acc` label.
    Primary,
    /// Hairline border (`p.line` / panel hairline) with `p.ink` label.
    Outline,
    /// Accent border and readable accent label (for highlighted secondary actions).
    AccentOutline,
    /// Borderless inline text action (`p.ink` label, zone hover fill).
    Ghost,
    /// Borderless inline accent action (`p.acc` label, zone hover fill; e.g. "Show all", "Undo").
    GhostAccent,
    /// Rounded-full pill action (`p.soft` fill + hairline border; e.g. "Single file", sync status).
    Pill,
    /// Rounded-full error pill (`p.err` wash + error border/ink; e.g. failed sync retry).
    PillError,
    /// Red outline (`p.err`) with WCAG-readable error ink.
    Destructive,
    /// Armed two-step destructive confirmation: solid `p.err` fill with `p.bg` label.
    ArmedDestructive,
}

/// Height preset of a text button — locked to 2 sizes maximum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonSize {
    /// Compact inline, row, banner, toast, or bar button (24 pt, aligned with `IconButtonSize::Sm`).
    Sm,
    /// Dialog footer or standalone page action button (32 pt).
    Md,
}

impl ButtonSize {
    pub const fn height(self) -> f32 {
        match self {
            ButtonSize::Sm => size::CONTROL_BAR,
            ButtonSize::Md => size::CONTROL_DIALOG,
        }
    }

    const fn px(self, variant: ButtonVariant) -> f32 {
        match variant {
            ButtonVariant::Primary => match self {
                ButtonSize::Sm => space::PX_12,
                ButtonSize::Md => space::PX_16,
            },
            ButtonVariant::Ghost | ButtonVariant::GhostAccent | ButtonVariant::Pill | ButtonVariant::PillError => match self {
                ButtonSize::Sm => space::PX_8,
                ButtonSize::Md => space::PX_12,
            },
            _ => match self {
                ButtonSize::Sm => space::PX_8,
                ButtonSize::Md => space::PAD_BUTTON_X,
            },
        }
    }

    const fn radius(self, variant: ButtonVariant) -> f32 {
        match variant {
            ButtonVariant::Pill | ButtonVariant::PillError => radius::PILL,
            _ => radius::CONTROL,
        }
    }
}

/// Builder for Tarn's unified text button.
pub struct Button<'a> {
    p: &'a Pal,
    key: String,
    text: String,
    variant: ButtonVariant,
    size: ButtonSize,
    zone: Zone,
    disabled: bool,
    busy: bool,
    busy_label_key: Option<&'static str>,
    aria_label: Option<String>,
    help: Option<String>,
    leading: Option<El>,
    trailing: Option<El>,
    fill_override: Option<Color>,
    text_color_override: Option<Color>,
    medium_weight: bool,
    px_override: Option<f32>,
    inner_radius: bool,
    focus_stop: bool,
    keeps_selection: bool,
    autofocus: bool,
    expanded: Option<bool>,
    truncate: bool,
    typeset_size: Option<f32>,
}

impl<'a> Button<'a> {
    pub fn new(p: &'a Pal, key: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            p,
            key: key.into(),
            text: text.into(),
            variant: ButtonVariant::Outline,
            size: ButtonSize::Md,
            zone: Zone::Chrome,
            disabled: false,
            busy: false,
            busy_label_key: None,
            aria_label: None,
            help: None,
            leading: None,
            trailing: None,
            fill_override: None,
            text_color_override: None,
            medium_weight: false,
            px_override: None,
            inner_radius: false,
            focus_stop: false,
            keeps_selection: false,
            autofocus: false,
            expanded: None,
            truncate: false,
            typeset_size: None,
        }
    }

    pub fn primary(p: &'a Pal, key: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(p, key, text).variant(ButtonVariant::Primary)
    }

    pub fn outline(p: &'a Pal, key: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(p, key, text).variant(ButtonVariant::Outline)
    }

    pub fn ghost(p: &'a Pal, key: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(p, key, text).variant(ButtonVariant::Ghost)
    }

    pub fn ghost_accent(p: &'a Pal, key: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(p, key, text).variant(ButtonVariant::GhostAccent)
    }

    pub fn pill(p: &'a Pal, key: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(p, key, text).variant(ButtonVariant::Pill)
    }

    pub fn destructive(p: &'a Pal, key: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(p, key, text).variant(ButtonVariant::Destructive)
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    #[allow(dead_code)]
    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    pub fn sm(mut self) -> Self {
        self.size = ButtonSize::Sm;
        self
    }

    pub fn zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// Optional element key attached to the inner label while `busy` is true.
    pub fn busy_label_key(mut self, key: &'static str) -> Self {
        self.busy_label_key = Some(key);
        self
    }

    pub fn aria_label(mut self, lbl: impl Into<String>) -> Self {
        self.aria_label = Some(lbl.into());
        self
    }

    pub fn help(mut self, tip: impl Into<String>) -> Self {
        self.help = Some(tip.into());
        self
    }

    pub fn leading(mut self, el: El) -> Self {
        self.leading = Some(el);
        self
    }

    pub fn trailing(mut self, el: El) -> Self {
        self.trailing = Some(el);
        self
    }

    /// Explicit background fill for outline buttons sitting on tinted banners.
    pub fn fill_bg(mut self, fill: Color) -> Self {
        self.fill_override = Some(fill);
        self
    }

    /// Overrides the button label ink (e.g. muted folder name or folder-tinted segment in a tab).
    pub fn text_color(mut self, color: Color) -> Self {
        self.text_color_override = Some(color);
        self
    }

    /// Uses medium optical weight (`510`) for compact ghost/pill labels.
    pub fn medium(mut self) -> Self {
        self.medium_weight = true;
        self
    }

    /// Uses compact horizontal padding (e.g. `space::PX_4` inside a fixed-width tab pill).
    pub fn compact_px(mut self, px: f32) -> Self {
        self.px_override = Some(px);
        self
    }

    /// Uses concentric `radius::INNER` (4 pt) when nested inside a rounded pill or track.
    pub fn inner_radius(mut self) -> Self {
        self.inner_radius = true;
        self
    }

    /// Marks the button as a page/pane focus stop (`focus::stop`) with a visible focus ring.
    pub fn focus_stop(mut self) -> Self {
        self.focus_stop = true;
        self
    }

    pub fn keeps_text_selection(mut self) -> Self {
        self.keeps_selection = true;
        self
    }

    pub fn autofocus(mut self) -> Self {
        self.autofocus = true;
        self
    }

    pub fn expanded(mut self, open: bool) -> Self {
        self.expanded = Some(open);
        self
    }

    pub fn truncate(mut self) -> Self {
        self.truncate = true;
        self
    }

    /// Editorial italic Latin Modern styling for inline ghost actions inside Preview `Typeset`.
    pub fn typeset(mut self, size: f32) -> Self {
        self.typeset_size = Some(size);
        self
    }

    fn build_shell(self, focusable: bool) -> (El, bool) {
        let p = self.p;
        let c = Roles::panel(p);
        let interactive = !self.disabled && !self.busy;
        let ring = interactive && focusable;
        let a11y = self.aria_label.unwrap_or_else(|| self.text.clone());
        let zone_bg = self.zone.bg(p);
        let zone_edge = if matches!(self.zone, Zone::Panel) { c.hairline } else { p.line };
        let zone_ink = if matches!(self.zone, Zone::Panel) { c.text } else { p.ink };

        let (mut text_style, mut text_color) = if let Some(ts) = self.typeset_size {
            let rc = Roles::new(p);
            (
                styles::typeset_italic(ts),
                if self.disabled { p.mute } else { rc.readable_dim() },
            )
        } else {
            let is_md = matches!(self.size, ButtonSize::Md);
            match self.variant {
                ButtonVariant::Primary => (
                    styles::sans(
                        if is_md { styles::scale::ROW_TITLE } else { styles::scale::CONTROL },
                        styles::weight::MEDIUM,
                    ),
                    p.on_acc,
                ),
                ButtonVariant::Outline | ButtonVariant::Ghost => (
                    if is_md { styles::body() } else { styles::control() },
                    if self.disabled { p.mute } else { zone_ink },
                ),
                ButtonVariant::AccentOutline | ButtonVariant::GhostAccent => (
                    if is_md {
                        styles::sans(styles::scale::BODY, styles::weight::MEDIUM)
                    } else {
                        styles::control_medium()
                    },
                    if self.disabled { p.mute } else { Roles::readable_on(p.acc, zone_bg, 4.5) },
                ),
                ButtonVariant::Pill => (
                    if is_md { styles::body() } else { styles::control() },
                    if self.disabled { p.mute } else { zone_ink },
                ),
                ButtonVariant::PillError => (
                    if is_md { styles::body() } else { styles::control() },
                    if self.disabled { p.mute } else { error_ink(p) },
                ),
                ButtonVariant::Destructive => (
                    if is_md {
                        styles::sans(styles::scale::BODY, styles::weight::MEDIUM)
                    } else {
                        styles::control_medium()
                    },
                    if self.disabled { p.mute } else { error_ink(p) },
                ),
                ButtonVariant::ArmedDestructive => (
                    styles::sans(
                        if is_md { styles::scale::BODY } else { styles::scale::CONTROL },
                        styles::weight::SEMIBOLD,
                    ),
                    p.bg,
                ),
            }
        };

        if self.medium_weight && self.typeset_size.is_none() {
            text_style = styles::sans(text_style.size, styles::weight::MEDIUM);
        }
        if let Some(ink) = self.text_color_override
            && !self.disabled
        {
            text_color = ink;
        }
        let has_text = !self.text.is_empty();
        let mut text_el = label(self.text, text_style, text_color);
        if self.truncate {
            text_el = text_el.truncate().shrink().min_w(0.0);
        }
        if self.busy
            && let Some(k) = self.busy_label_key
        {
            text_el = text_el.key(k);
        }

        let key = self.key;
        let base = if self.focus_stop { focus::stop(row()) } else { row() };
        let px_val = self.px_override.unwrap_or_else(|| {
            if self.typeset_size.is_some() { space::PX_4 } else { self.size.px(self.variant) }
        });
        let rad = if self.typeset_size.is_some() {
            2.0
        } else if self.inner_radius {
            radius::INNER
        } else {
            self.size.radius(self.variant)
        };
        let mut e = base
            .key(key.clone())
            .transition(rune::Transition::none())
            .h(self.size.height())
            .px(px_val)
            .gap(space::GAP_CONTROL)
            .center()
            .radius(rad)
            .role("button")
            .label(a11y);

        if let Some(open) = self.expanded {
            e = e.expanded(open);
        }
        if let Some(tip) = self.help {
            e = e.help(tip);
        }

        e = match self.variant {
            ButtonVariant::Primary => {
                let fill = if self.busy { p.button.alpha(state::BUSY) } else { p.button };
                let e = e.fill(fill);
                if interactive {
                    let e = Elevation::Segment.apply(e, p, 1.0).hover(p.button_hover);
                    if ring { e.selection_outset(p, self.zone) } else { e.no_focus_ring() }
                } else {
                    e
                }
            }
            ButtonVariant::Outline => {
                let mut e = e.border(border::CONTROL, zone_edge).border_layout();
                if let Some(bg) = self.fill_override {
                    e = e.fill(bg);
                }
                if interactive {
                    let e = e.hover(self.zone.hover(p));
                    if ring { e.selection(p, self.zone) } else { e.no_focus_ring() }
                } else {
                    e
                }
            }
            ButtonVariant::AccentOutline => {
                let bcol = if self.disabled { zone_edge } else { p.acc.alpha(0.55) };
                let mut e = e.border(border::CONTROL, bcol).border_layout();
                if let Some(bg) = self.fill_override {
                    e = e.fill(bg);
                }
                if interactive {
                    let e = e.hover(self.zone.hover(p));
                    if ring { e.selection(p, self.zone) } else { e.no_focus_ring() }
                } else {
                    e
                }
            }
            ButtonVariant::Ghost | ButtonVariant::GhostAccent => {
                let mut e = e;
                if let Some(bg) = self.fill_override {
                    e = e.fill(bg);
                }
                if interactive {
                    let e = e.hover(self.zone.hover(p));
                    if ring { e.selection(p, self.zone) } else { e.no_focus_ring() }
                } else {
                    e
                }
            }
            ButtonVariant::Pill => {
                let bg = self.fill_override.unwrap_or(p.soft);
                let e = e.fill(bg).border(border::HAIRLINE, zone_edge).border_layout();
                if interactive {
                    let e = e.hover(self.zone.hover(p));
                    if ring { e.selection(p, self.zone) } else { e.no_focus_ring() }
                } else {
                    e
                }
            }
            ButtonVariant::PillError => {
                let bg = self.fill_override.unwrap_or_else(|| p.err.alpha(0.10));
                let e = e.fill(bg).border(border::HAIRLINE, p.err.alpha(0.35)).border_layout();
                if interactive {
                    let e = e.hover(self.zone.hover(p));
                    if ring { e.selection(p, self.zone) } else { e.no_focus_ring() }
                } else {
                    e
                }
            }
            ButtonVariant::Destructive => {
                let bcol = if self.disabled { zone_edge } else { p.err.alpha(0.65) };
                let mut e = e.border(border::CONTROL, bcol).border_layout();
                if let Some(bg) = self.fill_override {
                    e = e.fill(bg);
                }
                if interactive {
                    let e = e.hover(self.zone.hover(p));
                    if ring { e.selection(p, self.zone) } else { e.no_focus_ring() }
                } else {
                    e
                }
            }
            ButtonVariant::ArmedDestructive => {
                let e = e.fill(p.err);
                if interactive {
                    if ring { e.selection_outset(p, self.zone) } else { e.no_focus_ring() }
                } else {
                    e
                }
            }
        };

        if self.disabled {
            let alpha = match self.variant {
                ButtonVariant::Primary
                | ButtonVariant::ArmedDestructive
                | ButtonVariant::Ghost
                | ButtonVariant::GhostAccent => state::DISABLED_CONTENT,
                ButtonVariant::Outline
                | ButtonVariant::AccentOutline
                | ButtonVariant::Pill
                | ButtonVariant::PillError
                | ButtonVariant::Destructive => state::DISABLED_BORDERED,
            };
            e = e.disabled(true).opacity(alpha);
        } else if self.busy {
            e = e.disabled(true);
        }

        if self.keeps_selection {
            e = e.keeps_text_selection();
        }
        if self.autofocus {
            e = e.autofocus();
        }

        let has_lead = self.leading.is_some();
        if let Some(lead) = self.leading {
            e = e.child(lead.mount_whole());
        }
        if has_text || !has_lead {
            e = e.child(text_el.mount_whole());
        }
        if let Some(tail) = self.trailing {
            e = e.child(tail.mount_whole());
        }
        (e, interactive)
    }

    /// Finishes an interactive button with its click/Space/Enter handler.
    pub fn on_press(self, run: impl Fn(&mut App, &mut Tx) + 'static) -> El {
        let (e, interactive) = self.build_shell(true);
        if interactive { motion::pressable(e, motion::PRESS_SCALE).control(run) } else { e }
    }

    /// Finishes a non-interactive (disabled or busy) button.
    pub fn el(self) -> El {
        self.build_shell(false).0
    }
}
