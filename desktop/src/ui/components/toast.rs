//! Unified bottom-center floating toast / notice pill (`toast_bar`).
//!
//! Shared by `reader::toast`, `reader::undo_toast`, and `reader::notice`: pinned at the bottom
//! centre of the note area with `toolbar_surface`, `radius::PILL` (or wrapped half-pill radius),
//! and `Button` actions.

use rune::{El, row};

use super::toolbar_surface;
use crate::theme::Pal;
use crate::ui::tokens::{motion, space};

/// Bottom-pinned floating pill row used by toasts, undo toasts, and outside-change notices.
///
/// The pill centres in the part of the note area no drawer covers (`left_inset..right_inset`),
/// 16 pt clear of the drawer's edge and of the window's.
#[allow(clippy::too_many_arguments)]
pub fn toast_bar(
    p: &Pal,
    row_key: &'static str,
    pill_key: &'static str,
    left_inset: f32,
    right_inset: f32,
    bottom_px: f32,
    radius_px: f32,
    pad_l: f32,
    pad_r: f32,
    pad_y: f32,
    content: El,
) -> El {
    let pill = toolbar_surface(
        content
            .key(pill_key)
            .radius(radius_px)
            .pl(pad_l)
            .pr(pad_r)
            .py(pad_y),
        p,
        1.0,
    )
    .shrink()
    .min_w(0.0);
    motion::toast().on(row()
        .key(row_key)
        .modal_exempt(true)
        .pin(Some(left_inset), None, Some(right_inset), Some(bottom_px))
        .px(space::PX_16)
        .justify_center()
        .raise()
        .child(pill))
}
