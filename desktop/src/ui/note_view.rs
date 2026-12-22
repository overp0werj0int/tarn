//! Unified renderer for any live note view (`NoteViewSpec`), used by canvas cards, Peek, and
//! Open-beside. Dispatches directly to Tarn's five real views (`Source`, `Edit`, `Preview`,
//! `Map`, `Board`) and renders a locked-note placeholder when the note is encrypted and locked.

use rune::{El, col, el, icon, text};

use super::components::{Button, EmptyState};
use super::tokens::space;
use super::{V, board, editor, icons, map, preview, styles, wysiwym};
use crate::app::{App, Mode};
use crate::note_view::NoteViewSpec;
use crate::roles::Roles;

/// Renders the live view described by `spec` inside a box of `spec.size`.
/// Never reveals locked note content: if the note is locked, shows a locked card with an Unlock
/// action.
pub(crate) fn render(v: V, spec: &NoteViewSpec) -> El {
    let s = v.s;
    let c = Roles::new(v.p);

    if s.note_locked(&spec.note) {
        let title = crate::md::base(&spec.note).to_string();
        let rel = spec.note.clone();
        return col()
            .key(spec.id.key("locked-card"))
            .w_full()
            .h_full()
            .fill(c.bg)
            .center()
            .gap(space::PX_8)
            .px(space::PX_16)
            .child(icon(&icons::LOCK, 20.0).color(c.faint))
            .child(
                text(title)
                    .font(styles::ui(13.5, styles::weight::SEMIBOLD, 18.0))
                    .color(c.strong)
                    .truncate(),
            )
            .child(
                text("Locked note")
                    .font(styles::ui(12.0, styles::weight::REGULAR, 16.0))
                    .color(c.dim),
            )
            .children(spec.interactive.then(|| {
                Button::outline(v.p, spec.id.key("unlock-btn"), "Unlock")
                    .on_press(move |s: &mut App, tx: &mut rune::Tx| s.open_unlock_dialog(&rel, tx))
            }));
    }

    if !s.files().contains_key(&spec.note) {
        let title = crate::md::base(&spec.note).to_string();
        return el()
            .key(spec.id.key("missing-card"))
            .w_full()
            .h_full()
            .fill(c.bg)
            .center()
            .child(
                EmptyState::new(v.p, spec.id.key("missing-empty"), format!("{title} not found"))
                    .subtitle("This note was moved or deleted.")
                    .el(),
            );
    }

    let cv = v.with_view(spec);
    let body = match spec.mode {
        Mode::Source => {
            // m4: leave enough room for hanging `#` heading marks plus a 12 pt left margin.
            let pad_x = (spec.size[0] * 0.11).clamp(36.0, 46.0);
            let width = (spec.size[0] - 2.0 * pad_x).max(80.0);
            editor::source(cv, width, pad_x)
        }
        Mode::Edit => wysiwym::wysiwym(cv),
        Mode::Preview => preview::preview(cv),
        Mode::Map => map::canvas(cv),
        Mode::Board => board::board(cv),
    };

    // Real per-view keyboard & pointer-barrier container (`cv:<id>:note-keys`, `peek:note-keys`,
    // `beside:note-keys`), wrapping `body` so clicks/drags on plain text or blank space inside a
    // stepped-in card, Peek, or Open-beside focus this view (never bubbling to `canvas-stage`),
    // preserve native Rune `selection_group` drag-selection in Preview (no `.on_drag`), and route
    // every key through `App::in_view` until Esc (`MF3`, `S2`).
    let anchor_key = spec.id.key(crate::focus::NOTE);
    let sc_key = spec.scope();
    let sc_drop = spec.scope();
    let vid_key = spec.id.clone();
    let mut root = el()
        .key(anchor_key.clone())
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .clip_rounded(0.0)
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring()
        .focus_return(anchor_key)
        .label("Note")
        .on_press(|s: &mut App| {
            s.touch_activity();
            s.canvas.space_opened_peek = false;
        });
    // S6: Dropping an image file onto a stepped-in card, Peek, or Open-beside inserts it directly
    // into that note through `App::insert_images`, identically to a normal note tab.
    // Mouse Ctrl+wheel and pinch inside an interactive text-based view zoom only that element
    // (Map and Radial Board consume wheel/magnify inside their own canvas before bubbling here).
    if spec.interactive {
        let sc_whl = spec.scope();
        let sc_mag = spec.scope();
        root = root
            .accepts_extensions(&crate::md::IMAGE_EXT)
            .on_drop_files(move |s: &mut App, files, tx| {
                s.in_view(&sc_drop, |s| {
                    s.insert_images(files, tx);
                });
            })
            .on_wheel(move |s: &mut App, ev: rune::WheelEvent, tx: &mut rune::Tx| {
                if !(ev.mods.ctrl || ev.mods.cmd) {
                    return false;
                }
                s.touch_activity();
                let factor = crate::viewport::ctrl_wheel_factor(ev.dy).clamp(0.75, 1.33);
                s.in_view(&sc_whl, |s| s.canvas_zoom_mounted_text(Some(factor), tx));
                true
            })
            .on_magnify(move |s: &mut App, ev: rune::MagnifyEvent, tx: &mut rune::Tx| {
                s.touch_activity();
                let factor = (1.0 + ev.delta).clamp(0.75, 1.33);
                s.in_view(&sc_mag, |s| s.canvas_zoom_mounted_text(Some(factor), tx));
                true
            });
    }
    root
        .on_key(move |s: &mut App, ev: &rune::KeyEvent, tx: &mut rune::Tx| {
            let is_esc = matches!(ev.key, rune::Key::Escape) && ev.mods == rune::Mods::default();
            if matches!(vid_key, crate::note_view::ViewId::Peek)
                && matches!(&ev.key, rune::Key::Text(t) if t == " ")
                && ev.mods == rune::Mods::default()
                && !matches!(sc_key, crate::note_view::ViewScope::Mounted { mode: Mode::Map | Mode::Board, .. })
            {
                s.canvas_close_peek(tx);
                return true;
            }
            // Shift+L inside a stepped-in Preview card lifts selected lines (S2) or opens the lift picker.
            if let crate::note_view::ViewId::Card(ref cid) = vid_key
                && ev.mods.shift
                && !ev.mods.ctrl
                && !ev.mods.cmd
                && !ev.mods.alt
                && !ev.mods.logo
                && matches!(&ev.key, rune::Key::Text(t) if t.eq_ignore_ascii_case("l"))
                && matches!(sc_key, crate::note_view::ViewScope::Mounted { mode: Mode::Preview, .. })
            {
                s.canvas_lift_selected_or_picker(cid, tx);
                return true;
            }
            // `p` inside a stepped-in Board, Map, or Preview card pulls the active element onto the canvas.
            if let crate::note_view::ViewId::Card(ref cid) = vid_key
                && s.layer().is_none()
                && !tx.focused().is_some_and(crate::focus::field)
                && ev.mods == rune::Mods::default()
                && matches!(&ev.key, rune::Key::Text(t) if t == "p")
                && matches!(
                    sc_key,
                    crate::note_view::ViewScope::Mounted {
                        mode: Mode::Board | Mode::Map | Mode::Preview,
                        ..
                    }
                )
                && s.canvas_pull_active_from_card(cid, tx)
            {
                return true;
            }
            let consumed = s.in_view(&sc_key, |s| crate::keys::on_key(s, ev, tx));
            s.flush_pending_view_nav(tx);
            if consumed {
                return true;
            }
            if is_esc {
                match &vid_key {
                    crate::note_view::ViewId::Peek => {
                        s.canvas_close_peek(tx);
                        return true;
                    }
                    crate::note_view::ViewId::Beside => {
                        s.canvas_close_beside(tx);
                        return true;
                    }
                    crate::note_view::ViewId::Card(_) => {
                        if s.canvas_esc(tx) {
                            return true;
                        }
                    }
                    crate::note_view::ViewId::Primary => {}
                }
            }
            // Never leak plain/shifted keys (e.g. `n`, `t`, `Delete`, `Backspace`) to `canvas-stage`
            // while focused inside a stepped-in card, Peek, or Open-beside (`MF3`, `S7`).
            !ev.mods.cmd
                && !ev.mods.ctrl
                && !ev.mods.alt
                && !ev.mods.logo
                && !matches!(ev.key, rune::Key::Tab)
        })
        .child(body)
}
