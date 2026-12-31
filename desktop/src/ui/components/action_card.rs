//! Clickable bordered action card (`ActionCard`) for primary entry actions such as Welcome's
//! "Create folder" and "Open folder" cards.
//!
//! Distinct from [`super::choice_card`] (`role("radio")` selection): an `ActionCard` is a
//! push-button card (`role("button")`) using unified `Highlight::chrome` and `Control::control`.

use rune::{El, Icon, Tx, col, icon, row, text};

use super::{Control, Selectable, label};
use crate::app::App;
use crate::theme::Pal;
use crate::ui::styles;
use crate::ui::tokens::{Zone, border, motion, radius, space};

/// Clickable bordered action card with optional leading icon, title, muted description, and
/// trailing arrow cue.
pub fn action_card(
    p: &Pal,
    key: impl Into<String>,
    glyph: Option<&'static Icon>,
    title: impl Into<String>,
    desc: impl Into<String>,
    run: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let title_str = title.into();
    let mut card = row()
        .key(key.clone())
        .w_full()
        .padding(space::PX_16)
        .gap(space::GAP_SECTION)
        .center_y()
        .radius(radius::DIALOG)
        .fill(p.bg)
        .border(border::HAIRLINE, border::surface(p))
        .border_layout()
        .role("button")
        .label(title_str.clone());
    if let Some(ic) = glyph {
        card = card.child(icon(ic, 18.0).color(p.acc));
    }
    card = card
        .child(
            col()
                .gap(space::GAP_MICRO)
                .grow(1.0)
                .min_w(0.0)
                .child(label(title_str, styles::row_title(), p.ink))
                .child(text(desc.into()).font(styles::desc()).color(p.mute).wrap()),
        )
        .child(label("→", styles::sans(styles::scale::PALETTE_INPUT, styles::weight::REGULAR), p.mute));
    motion::pressable(card, motion::PRESS_SCALE_CARD).hover(p.hover).selection(p, Zone::Chrome).control(run)
}
