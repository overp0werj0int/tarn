//! The plane each open layer sits on (`crate::layer`). One wrapper for every layer: it makes
//! the layer's card modal, so the keyboard moves into it, Tab stays in it and nothing behind
//! takes a key, a press or the wheel; a press outside the card, with either button, or Esc
//! dismisses it (`App::dismiss`); and the plane under the card dims the page.
//!
//! The toast and the notice are not layers: they paint over every layer (`El::raise`) and stay
//! live to the pointer while one is open.

use rune::El;

use super::V;
use super::tokens::motion::{self, InputSource};
use crate::app::App;
use crate::layer::{Kind, Layer, Open};

/// What a layer's builder gives the plane.
pub(super) struct Card {
    /// The layer itself, which takes the modal.
    pub el: El,
    /// The plane laid out to hold the card, which the wrapper keys, pins over the window and
    /// dims; `None` for a card that places itself in the window.
    pub plane: Option<El>,
}

/// Every open layer, bottom first.
pub(super) fn layers(v: V) -> Vec<El> {
    let mut out = Vec::new();
    for open in v.s.open_entries() {
        layer(v, open, &mut out);
    }
    out
}

fn layer(v: V, open: &Open, out: &mut Vec<El>) {
    let l = &open.layer;
    let source = open.opened_by;
    let kind = l.kind();
    let scoped_spec = open.view_scope.to_spec();
    let sv = match &scoped_spec {
        Some(sp) => v.with_layer_view(sp),
        None => v,
    };
    let card = match l {
        Layer::Palette(pal) => super::palette::palette(v, pal),
        Layer::TagPicker(tp) => Some(super::tag_picker::tag_picker(sv, tp)),
        Layer::Settings => Some(super::settings::settings(v)),
        Layer::Lock(dlg) => Some(super::lock::dialog(v, dlg)),
        Layer::Trash(m) => Some(super::trash::dialog(v, m)),
        Layer::Help(_) => Some(super::reader::help_sheet(v)),
        Layer::Sheet(sh) => Some(super::sheet::sheet(sv, sh)),
        Layer::Drawer(_) => super::drawer(v, source),
        Layer::Menu(m) => Some(super::menu::menu(v, m, source)),
        Layer::Lightbox(lb) => Some(super::map::lightbox(sv, lb)),
        Layer::Table(et) => Some(super::preview::table::expanded_card(sv, et)),
        Layer::Mermaid(em) => Some(super::preview::mermaid::expanded_card(sv, em)),
        Layer::Layouts => Some(super::layouts::layouts(v, source)),
    };
    let Some(card) = card else { return };
    // A press outside any layer routes through `App::dismiss` (for the edit sheet, `sheet_escape`:
    // closes a clean sheet at once, and arms/confirms discard on a dirty sheet, SHEET-015).
    // As it closes, focus goes back where it was (`App::give_back`); when that is gone, such as
    // the row a menu deleted, the note has the keyboard, as for any stop that goes away.
    let mut el = card.el.modal_tx(true, |s: &mut App, tx| s.dismiss(tx)).modal_keeps(keeps(kind)).focus_return(crate::focus::NOTE);
    if matches!(kind, Kind::Drawer(_)) {
        // In a drawer the first Esc takes a showing notice and the keyboard stays where it was
        // (`App::esc_takes_notice`). This hears it from any stop inside before Rune's modal
        // does, which would clear focus and close the drawer; a field asks for itself. Esc with
        // Shift, Ctrl or Alt is Esc here too: the modal takes Shift+Esc from a button before
        // `keys::esc_again` can send it round.
        el = el.on_key(|s: &mut App, ev: &rune::KeyEvent, _| ev.key == rune::Key::Escape && !ev.mods.logo && s.esc_takes_notice());
    }
    let (key, paint) = plane(kind);
    match card.plane {
        Some(plane) => {
            // Crisp modal entrance/exit fade on pointer opens (`modal_spring()`); instant
            // (`Transition::none()`) on keyboard opens (`Ctrl+K`, `Ctrl+,`, `?`, `t`) and reduced motion.
            let fade = motion::modal_fade(source);
            out.push(plane.key(key).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).paint_order(paint).fill(v.p.scrim).transition(fade).child(el));
        }
        None => {
            if matches!(kind, Kind::Drawer(_)) {
                out.push(page_scrim(v, paint - 1, source));
            }
            out.push(el.paint_order(paint));
        }
    }
}

/// The scrim behind a drawer: the layers' colour over the page, under the title bar, which
/// stays live. It fades in and out with the drawer's slide on pointer opens, and snaps on
/// keyboard opens.
fn page_scrim(v: V, paint: i16, source: InputSource) -> El {
    let fade = motion::overlay_fade(motion::drawer_spring(), source);
    rune::el()
        .key("drawer-scrim")
        .pin(Some(0.0), Some(v.shell_frame().bar_bottom()), Some(0.0), Some(0.0))
        .paint_order(paint)
        .fill(v.p.scrim)
        .transition(fade)
}

/// The plane's key and paint order.
fn plane(kind: Kind) -> (&'static str, i16) {
    match kind {
        Kind::Palette => ("pal-layer", 50),
        Kind::TagPicker => ("tag-picker-layer", 50),
        Kind::Settings => ("set-layer", 50),
        Kind::Lock => ("lock-layer", 50),
        Kind::Trash => ("trash-layer", 50),
        Kind::Help => ("help-scrim", 50),
        Kind::Sheet => ("sheet-scrim", 50),
        Kind::Drawer(_) => ("", 35),
        Kind::Menu => ("", 80),
        Kind::Lightbox => ("lightbox-scrim", 50),
        Kind::Table => ("table-scrim", 50),
        Kind::Mermaid => ("mermaid-scrim", 50),
        Kind::Layouts => ("", 80),
    }
}

/// What stays live to the pointer outside the card: the toast and the notice; over a drawer
/// the title bar and the window corner.
fn keeps(kind: Kind) -> Vec<&'static str> {
    let mut keys = vec!["toast-row", "notice"];
    if matches!(kind, Kind::Drawer(_)) {
        keys.extend(["titlebar", "left-zone"]);
    } else if kind == Kind::Sheet {
        keys.extend(["sheet-drag", "ac-pop"]);
    }
    keys
}
