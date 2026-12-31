//! Selectable choice cards, toggle/radio pills, and unified checkboxes composed from shared tokens.
//!
//! Used by Settings (theme cards, font cards, sync provider cards, accent theme pill, MCP tool
//! checkboxes and folder toggles), Map Layout Picker, Preview task lists, Board Tags dropdown,
//! Tag Picker, and Mind Map task nodes.

use rune::{Color, Cursor, El, Tx, col, icon, row};

use super::{Control, Highlight, Selectable};
use crate::app::App;
use crate::roles::Roles;
use crate::theme::Pal;
use crate::ui::focus;
use crate::ui::icons::CHECK;
use crate::ui::tokens::{Zone, border, motion, radius, size, space};

/// Uniform border stroke width for every checkbox box (1 pt hairline = 1 px at 1x, 2 px at 2x DPI).
pub const CHECKBOX_STROKE_W: f32 = 1.0;

/// Checkbox size preset — locked to 2 sizes maximum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckboxSize {
    /// Inline prose / compact task checkbox (14 × 14 pt).
    Sm,
    /// Standard UI list / form checkbox (16 × 16 pt).
    Md,
}

impl CheckboxSize {
    pub const fn box_px(self) -> f32 {
        match self {
            CheckboxSize::Sm => 14.0,
            CheckboxSize::Md => space::PX_16,
        }
    }

    pub const fn check_px(self) -> f32 {
        match self {
            CheckboxSize::Sm => 10.0,
            CheckboxSize::Md => 11.0,
        }
    }
}

/// Selectable bordered card (`radius::FIELD`, `role("radio")` inside a `radiogroup`
/// `focus_group`). Uses the unified [`Highlight`] codepath (`p.soft` fill + `1.5 pt` `p.acc`
/// border when selected). The focus ring stands `2 pt` off: flush, it would cover the selected
/// card's accent border, and the focused card is nearly always the selected one.
pub fn choice_card(
    p: &Pal,
    key: impl Into<String>,
    aria_label: impl Into<String>,
    selected: bool,
    border_idle: Option<Color>,
    run: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let mut card = col()
        .key(key)
        .radius(radius::FIELD)
        .fill(if selected { Highlight::active_fill_on(p, p.bg) } else { p.bg })
        .border(if selected { 1.5 } else { 1.0 }, if selected { p.acc } else { border_idle.unwrap_or(p.line) })
        .border_layout()
        .label(aria_label.into())
        .choice(selected, run);
    if !selected {
        card = card.hover(Highlight::active_fill(p));
    }
    motion::pressable(card, motion::PRESS_SCALE_CARD).selection_outset(p, Zone::Chrome)
}

/// Opaque theme-aware tonal card surface for compact grid pickers (`Layer::Layouts`): lifts
/// subtly above `p.bg` on dark/OLED themes and recesses subtly on light themes, with a clean
/// accent-tinted wash when `selected`.
pub fn tonal_card_bg(p: &Pal, selected: bool) -> Color {
    let idle = crate::roles::mix(p.bg, p.ink, if p.dark { 0.06 } else { 0.04 });
    if selected {
        crate::roles::mix(idle, p.acc, if p.dark { 0.16 } else { 0.12 })
    } else {
        idle
    }
}

/// Borderless tonal choice card (`radius::CONTROL`) for compact grid pickers such as the unified
/// mode & layout popover (`Layer::Layouts`). Idle cards sit on [`tonal_card_bg`] with no resting
/// border; active cards take a subtle accent-tinted wash with a crisp flush `1.5 pt` readable
/// accent border without shifting inner geometry.
pub fn tonal_choice_card(
    p: &Pal,
    key: impl Into<String>,
    aria_label: impl Into<String>,
    selected: bool,
    run: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let c = Roles::new(p);
    let idle = tonal_card_bg(p, false);
    let bg = tonal_card_bg(p, selected);
    let mut card = col()
        .key(key.into())
        .radius(radius::CONTROL)
        .fill(bg)
        .label(aria_label.into())
        .choice(selected, run);
    if selected {
        let stroke = Roles::readable_on(p.acc, c.bg, 3.1);
        card = card.border(border::ACTIVE, stroke);
    } else {
        card = card.hover(Highlight::active_fill_on(p, idle));
    }
    motion::pressable(card, motion::PRESS_SCALE_CARD).selection_outset(p, Zone::Chrome)
}

/// Compact `28 pt` selectable pill (`radius::CONTROL`, `space::PAD_INPUT_X`), used for radio
/// option chips (`is_radio = true`) and multi-select toggle chips (`is_radio = false`). Active
/// pills carry `p.soft` fill + `p.acc` border, matching [`choice_card`].
pub fn choice_pill(
    p: &Pal,
    key: impl Into<String>,
    aria_label: impl Into<String>,
    selected: bool,
    is_radio: bool,
    run: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let mut base = row()
        .key(key)
        .h(size::CONTROL_PANEL)
        .px(space::PAD_INPUT_X)
        .gap(space::PX_6)
        .center()
        .radius(radius::CONTROL)
        .border(1.0, if selected { p.acc } else { p.line })
        .border_layout()
        .label(aria_label.into());
    if selected {
        base = base.fill(Highlight::active_fill_on(p, p.bg));
    } else {
        base = base.hover(Highlight::active_fill(p));
    }
    let base = motion::pressable(base, motion::PRESS_SCALE).selection_outset(p, Zone::Chrome);
    if is_radio {
        base.choice(selected, run)
    } else {
        base.role("checkbox").checked(selected).control(run)
    }
}

/// Compact `14 × 14` checkbox visual box (`CheckboxSize::Sm`, `radius::INNER`,
/// `CHECKBOX_STROKE_W` border, accent fill + `CHECK` glyph when checked).
pub fn checkbox_box(p: &Pal, checked: bool) -> El {
    checkbox_box_sized(p, checked, CheckboxSize::Sm, 1.0)
}

/// Sized & optionally zoom-scaled checkbox visual box (`CheckboxSize::Sm` 14 pt or `Md` 16 pt).
pub fn checkbox_box_sized(p: &Pal, checked: bool, sz: CheckboxSize, scale: f32) -> El {
    let k = scale.max(0.25);
    let side = sz.box_px() * k;
    let check_sz = sz.check_px() * k;
    let rad = (radius::INNER * k).max(2.0);
    let bw = CHECKBOX_STROKE_W;
    let mut bx = row()
        .key("box")
        .size(side, side)
        .center()
        .radius(rad)
        .border(bw, if checked { p.button } else { checkbox_outline(p) })
        .border_layout();
    if checked {
        bx = bx.fill(p.button).child(icon(&CHECK, check_sz).color(p.on_acc));
    } else {
        // Immediate accent hover edge (`BLK-30`) when inside a `.hover_group()` hit target.
        bx = bx.child(
            rune::el()
                .key("hot")
                // Over the resting border, not inside it.
                .pin(Some(-bw), Some(-bw), Some(-bw), Some(-bw))
                .radius(rad)
                .border(bw, p.acc)
                .group_opacity(0.0, 1.0),
        );
    }
    bx
}

/// Onyx / LaTeX-style monochrome hairline square checkbox (`0 pt` corners, `1 pt` ink frame,
/// crisp inset solid fill when checked) for Preview `Typeset` layout.
pub fn checkbox_box_typeset(p: &Pal, checked: bool, side: f32) -> El {
    let c = Roles::new(p);
    let edge = c.strong.alpha(if checked { 0.88 } else { 0.72 });
    let mut bx = row()
        .key("box")
        .size(side, side)
        .center()
        .border(1.0, edge)
        .border_layout();
    if checked {
        let inset = (side - 6.0).max(3.0);
        bx = bx.child(rune::el().key("ink").size(inset, inset).fill(c.strong));
    } else {
        bx = bx.child(
            rune::el()
                .key("hot")
                .pin(Some(-1.0), Some(-1.0), Some(-1.0), Some(-1.0))
                .border(1.0, c.strong)
                .group_opacity(0.0, 1.0),
        );
    }
    bx
}

/// An open box is drawn by its outline alone, so the outline is the control: `p.mark` lifted to
/// 3.2:1 on the page and the sidebar, as icons are (`Zone::icon_rest`).
fn checkbox_outline(p: &Pal) -> Color {
    Roles::readable_on(Roles::readable_on(p.mark, p.bg, 3.2), p.side, 3.2)
}

/// Standalone interactive checkbox control (`>= 24 × 24` pointer target, `role("checkbox")`,
/// `Highlight::chrome`, `focus::stop`, keyboard activation) wrapping [`checkbox_box_sized`].
#[allow(clippy::too_many_arguments)]
pub fn checkbox_control(
    p: &Pal,
    key: impl Into<String>,
    aria_label: impl Into<String>,
    checked: bool,
    sz: CheckboxSize,
    scale: f32,
    zone: Zone,
    run: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let k = scale.max(0.25);
    let target = size::CONTROL_BAR.max(size::CONTROL_BAR * k).max(sz.box_px() * k);
    let key = key.into();
    let hit = focus::stop(row())
        .key(key)
        .size(target, target)
        .center()
        .radius(radius::INNER * k)
        .cursor(Cursor::Pointer)
        .hover(zone.hover(p))
        .role("checkbox")
        .checked(checked)
        .label(aria_label.into())
        .child(checkbox_box_sized(p, checked, sz, k));
    hit.selection(p, zone).control(run)
}
