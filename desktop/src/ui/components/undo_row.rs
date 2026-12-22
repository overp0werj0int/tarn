//! Inline no-hole draining-Undo row (`P-MOT-05`).
//!
//! Replaces a deleted or restored list item in place with a slim inline notice and a draining
//! `4 s` hairline (`motion::INLINE_UNDO_SECS`) directly under `Undo`, preventing jarring layout
//! holes and detached toast eye-jumps. Locked to two sizes (`UndoRowSize::Sm` 28 pt for sidebar
//! tree rows; `UndoRowSize::Md` 36 pt for Trash modal rows and Kanban board card slots).

use rune::{El, Tx, el, row, text};

use super::Button;
use crate::app::App;
use crate::roles::Roles;
use crate::theme::Pal;
use crate::ui::styles;
use crate::ui::tokens::{Zone, border, motion, radius, size, space};

/// Height (`1.5 pt`) of the draining countdown hairline under the inline `Undo` button.
pub const DRAIN_H: f32 = 1.5;

/// Row height preset for [`UndoRow`] — locked to 2 sizes maximum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UndoRowSize {
    /// Compact single-line row (`28 pt`, `size::CONTROL_PANEL`, `radius::CONTROL`): sidebar tree.
    Sm,
    /// Slim card/modal row (`36 pt`, `radius::FIELD`): Trash modal rows and Board card slots.
    Md,
}

impl UndoRowSize {
    pub const fn height(self) -> f32 {
        match self {
            UndoRowSize::Sm => size::CONTROL_PANEL,
            UndoRowSize::Md => size::CONTROL_DIALOG + space::PX_4,
        }
    }

    const fn radius(self) -> f32 {
        match self {
            UndoRowSize::Sm => radius::CONTROL,
            UndoRowSize::Md => radius::FIELD,
        }
    }

    const fn px(self) -> f32 {
        match self {
            UndoRowSize::Sm => space::PX_8,
            UndoRowSize::Md => space::PX_12,
        }
    }

    fn font(self, zone: Zone) -> rune::TextStyle {
        match (self, zone) {
            (UndoRowSize::Sm, Zone::Panel) => styles::nav(styles::scale::CONTROL, false),
            _ => styles::control(),
        }
    }
}

/// Computes the remaining width fraction (`0.0..=1.0`) for an inline draining hairline after
/// `elapsed` seconds out of `duration`.
///
/// Under reduced motion (`reduced == true`), keeps a static full-width hairline (`1.0`) until
/// `elapsed >= duration` so the timer stays intact without continuous per-frame drain animation.
pub fn drain_fraction(elapsed: f64, duration: f64, reduced: bool) -> f32 {
    if duration <= 0.0 || elapsed >= duration {
        return 0.0;
    }
    if reduced {
        return 1.0;
    }
    (1.0 - (elapsed.max(0.0) / duration)).clamp(0.0, 1.0) as f32
}

/// Convenience helper computing [`drain_fraction`] against `motion::INLINE_UNDO_SECS` (`4 s`)
/// using the current frame clock `now` and global reduced-motion flag.
pub fn drain_remaining(started_at: f64, now: f64) -> f32 {
    drain_fraction(now - started_at, motion::INLINE_UNDO_SECS, crate::motion::reduced())
}

/// Builder for an inline no-hole draining-Undo row.
pub struct UndoRow<'a> {
    p: &'a Pal,
    key: String,
    undo_key: String,
    message: String,
    action_label: String,
    remaining: f32,
    size: UndoRowSize,
    zone: Zone,
    leading_pad: f32,
    mx: f32,
    focus_stop: bool,
    aria_label: Option<String>,
    help: Option<String>,
}

impl<'a> UndoRow<'a> {
    pub fn new(
        p: &'a Pal,
        key: impl Into<String>,
        undo_key: impl Into<String>,
        message: impl Into<String>,
        remaining: f32,
    ) -> Self {
        Self {
            p,
            key: key.into(),
            undo_key: undo_key.into(),
            message: message.into(),
            action_label: "Undo".to_string(),
            remaining: remaining.clamp(0.0, 1.0),
            size: UndoRowSize::Md,
            zone: Zone::Chrome,
            leading_pad: 0.0,
            mx: 0.0,
            focus_stop: false,
            aria_label: None,
            help: None,
        }
    }

    pub fn sm(mut self) -> Self {
        self.size = UndoRowSize::Sm;
        self
    }

    #[allow(dead_code)]
    pub fn size(mut self, size: UndoRowSize) -> Self {
        self.size = size;
        self
    }

    pub fn zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    /// Custom leading horizontal inset (e.g. matching nested folder depth in the sidebar tree).
    pub fn leading_pad(mut self, px: f32) -> Self {
        self.leading_pad = px;
        self
    }

    /// Optional horizontal outer margin (e.g. `INSET` inside the sidebar list where `w_full()` is omitted).
    pub fn mx(mut self, px: f32) -> Self {
        self.mx = px;
        self
    }

    /// Marks the inline `Undo` button as a pane focus stop (`focus::stop`).
    pub fn focus_stop(mut self) -> Self {
        self.focus_stop = true;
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

    /// Finishes the row with its `Undo` click/Space/Enter handler.
    pub fn on_undo(self, run: impl Fn(&mut App, &mut Tx) + 'static) -> El {
        let p = self.p;
        let zone = self.zone;
        let zone_bg = zone.bg(p);
        let (bg, border, msg_ink) = match zone {
            Zone::Panel => {
                let c = Roles::panel(p);
                (c.hover, c.hairline, c.dim)
            }
            Zone::Chrome | Zone::Page => (zone.hover(p), p.line, Roles::new(p).readable_dim()),
        };
        let accent = Roles::readable_on(p.acc, zone_bg, 4.5);

        let a11y = self.aria_label.unwrap_or_else(|| format!("Undo: {}", self.message));
        let undo_key = self.undo_key;
        let mut undo_btn = Button::ghost_accent(p, undo_key.clone(), self.action_label)
            .sm()
            .zone(zone)
            .aria_label(a11y)
            .keeps_text_selection();
        if self.focus_stop {
            undo_btn = undo_btn.focus_stop();
        }
        if let Some(tip) = self.help {
            undo_btn = undo_btn.help(tip);
        }
        let btn_el = undo_btn.on_press(run);

        let rem = self.remaining;
        let drain_track = el()
            .key(format!("{undo_key}-drain-track"))
            .pin(Some(space::PX_8), None, Some(space::PX_8), Some(space::PX_2))
            .h(DRAIN_H)
            .radius(radius::PILL)
            .fill(accent.alpha(0.18))
            .inert()
            .children((rem > 0.0).then(|| {
                el().key(format!("{undo_key}-drain"))
                    .w_frac(rem)
                    .h(DRAIN_H)
                    .radius(radius::PILL)
                    .fill(accent)
                    .inert()
            }));
        let undo_wrap = el()
            .key(format!("{undo_key}-wrap"))
            .child(btn_el)
            .child(drain_track);

        let pl = if self.leading_pad > 0.0 { self.leading_pad } else { self.size.px() };
        let pr = space::PX_4;
        let mut outer = row()
            .key(self.key)
            .h(self.size.height())
            .pl(pl)
            .pr(pr)
            .gap(space::GAP_FIELD)
            .center_y()
            .radius(self.size.radius())
            .fill(bg)
            .border(border::HAIRLINE, border)
            .border_layout()
            .clip_rounded(self.size.radius())
            .role("status")
            .label(self.message.clone())
            .child(
                text(self.message)
                    .font(self.size.font(zone))
                    .color(msg_ink)
                    .truncate()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            )
            .child(undo_wrap);
        if self.mx > 0.0 {
            outer = outer.mx(self.mx);
        } else {
            outer = outer.w_full();
        }
        outer
    }
}
