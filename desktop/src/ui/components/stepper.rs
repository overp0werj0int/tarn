//! Compact numeric stepper control (`−  value  +`) composed from [`IconButton::text`].
//!
//! Replaces Settings Editor's hand-rolled font-size stepper with unified `Highlight::chrome`,
//! `IconButtonSize::Sm` (`24 × 24`), and `p.side` track tokens matching [`super::segmented`].

use rune::{El, Tx, row};

use super::{IconButton, IconButtonSize, label};
use crate::app::App;
use crate::theme::Pal;
use crate::ui::styles;
use crate::ui::tokens::{Zone, radius, space};

/// Numeric stepper (`−` / value readout / `+`) seated inside a `p.side` track (`radius::FIELD`).
#[allow(clippy::too_many_arguments)]
pub fn stepper(
    p: &Pal,
    key: impl Into<String>,
    dec_key: impl Into<String>,
    inc_key: impl Into<String>,
    value_key: impl Into<String>,
    value_text: impl Into<String>,
    dec_aria: impl Into<String>,
    inc_aria: impl Into<String>,
    can_dec: bool,
    can_inc: bool,
    on_dec: impl Fn(&mut App, &mut Tx) + 'static,
    on_inc: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let dec = IconButton::text(p, dec_key, "−", dec_aria)
        .size(IconButtonSize::Sm)
        .inner_radius()
        .zone(Zone::Chrome)
        .disabled(!can_dec)
        .on_press(on_dec);
    let inc = IconButton::text(p, inc_key, "+", inc_aria)
        .size(IconButtonSize::Sm)
        .inner_radius()
        .zone(Zone::Chrome)
        .disabled(!can_inc)
        .on_press(on_inc);
    let readout = label(
        value_text,
        styles::control_medium().features(styles::INTER_FEATURES_TNUM),
        p.ink,
    )
    .key(value_key.into())
    .min_w(46.0)
    .center();

    row()
        .key(key.into())
        .padding(space::PAD_TRACK)
        .gap(space::PAD_TRACK)
        .center_y()
        .radius(radius::FIELD)
        .fill(p.side)
        .child(dec)
        .child(readout)
        .child(inc)
}
