//! Unified tooltip surface (`HelpLook`): matches Tarn's floating pill surface (opaque `p.bg`,
//! 1 pt `p.line` border, `Elevation::Toolbar`), `radius::CONTROL` (6 pt), `8 × 4` padding,
//! `styles::tooltip()` (11 pt panel family) in `p.ink`. Tooltips show plain action/label text
//! with no keycaps; shortcuts live in menus, Keyboard Help, Settings → Shortcuts, and Palette.

use crate::theme::Pal;
use crate::ui::styles;
use crate::ui::tokens::{Elevation, radius, space};

/// Builds Tarn's `HelpLook` for the active palette `p`, reading its hairline border and shadow
/// directly from `Elevation::Toolbar`.
pub fn tooltip_look(p: &Pal) -> rune::HelpLook {
    let (bw, bc) = Elevation::Toolbar.border_spec(p);
    rune::HelpLook::system(p.dark)
        .fill(p.bg)
        .ink(p.ink)
        .ring(bw, bc)
        .radius(radius::CONTROL)
        .padding(space::PX_8, space::PX_4)
        .font(styles::tooltip())
        .max_width(Some(super::chrome::TIP_WRAP))
        .shadows(Elevation::Toolbar.shadows(p, 1.0))
}
