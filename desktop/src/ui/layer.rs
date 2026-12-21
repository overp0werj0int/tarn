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

#[cfg(test)]
mod tests {
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    use crate::app::{App, Mode};

    const DT: f64 = 1.0 / 60.0;

    fn opacity_of(rt: &Runtime<App>, key: &str) -> Option<(f32, bool)> {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .map(|e| (e.opacity, e.exiting))
    }

    fn rect_of(rt: &Runtime<App>, key: &str) -> Option<[f32; 4]> {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .map(|e| e.rect)
    }

    fn cmd_mods() -> Mods {
        Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..Mods::default() }
    }

    /// P-MOT-01: keyboard-triggered overlay opens (`Ctrl+K`, `Shift+F10`, narrow-drawer `Ctrl+B`)
    /// and `Esc` dismissals resolve to `Transition::none()`, while pointer clicks keep smooth
    /// `modal_spring()` / `slide_reversible` feedback.
    #[test]
    fn keyboard_opens_and_esc_dismissals_are_instant_while_pointer_animates() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-pmot01-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let vault = dir.join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        std::fs::write(vault.join("Alpha.md"), "# Alpha\n\nBody text.\n").unwrap();
        // SAFETY: serialized by scroll_tests::ENV lock.
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
            std::env::set_var("XDG_STATE_HOME", dir.join("state"));
        }

        let mut rt = Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
        rt.on_key = Some(crate::keys::on_key);
        rt.poll = Some(|s: &mut App, t, tx| s.poll(t, tx));
        rt.frame(DT);
        let v = vault.clone();
        rt.update(move |s, tx| {
            s.open_vault(v, tx);
            s.open_file("Alpha.md", None, tx);
            s.mode = Mode::Source;
        });
        for _ in 0..4 {
            rt.frame(DT);
        }
        rt.update(|s, tx| s.focus_editor(tx));
        rt.frame(DT);
        assert!(rect_of(&rt, "editor").is_some(), "editor must be mounted");

        // 1. Ctrl+K (keyboard) opens Command Palette at full opacity immediately; Esc unmounts it immediately.
        rt.key(KeyEvent { key: Key::Command('k'), mods: cmd_mods() });
        rt.frame(DT);
        assert_eq!(opacity_of(&rt, "pal-layer"), Some((1.0, false)), "Ctrl+K palette must open at opacity 1.0 on frame 1");
        assert_eq!(opacity_of(&rt, "palette-frame"), Some((1.0, false)), "Ctrl+K palette card must open at opacity 1.0 on frame 1, not only its scrim");

        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        rt.frame(DT);
        assert_eq!(opacity_of(&rt, "pal-layer"), None, "Esc must dismiss palette immediately without exiting fade");

        // 2. Shift+F10 (keyboard) opens context menu at full opacity immediately; Esc unmounts it immediately.
        rt.key(KeyEvent { key: Key::Function(10), mods: Mods { shift: true, ..Mods::default() } });
        rt.frame(DT);
        assert_eq!(opacity_of(&rt, "edit-menu"), Some((1.0, false)), "Shift+F10 menu must open at opacity 1.0 on frame 1");

        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        rt.frame(DT);
        assert_eq!(opacity_of(&rt, "edit-menu"), None, "Esc must dismiss context menu immediately");

        let click = |rt: &mut Runtime<App>, r: [f32; 4]| {
            let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
        };

        // 3. Pointer click on Settings animates in (0 < opacity < 1 on frame 1), and pointer close animates out.
        let r = rect_of(&rt, "foot-settings").expect("foot-settings");
        click(&mut rt, r);
        rt.frame(DT);
        let (open_op, open_exit) = opacity_of(&rt, "set-layer").expect("set-layer mounted on pointer click");
        assert!(!open_exit && open_op > 0.0 && open_op < 0.99, "pointer-opened Settings should fade in smoothly, got {open_op}");
        for _ in 0..20 {
            rt.frame(DT);
        }
        assert_eq!(opacity_of(&rt, "set-layer"), Some((1.0, false)), "Settings settles at opacity 1.0");

        let close_r = rect_of(&rt, "set-close").expect("set-close");
        click(&mut rt, close_r);
        rt.frame(DT);
        let (exit_op, is_exiting) = opacity_of(&rt, "set-layer").expect("pointer-closed Settings should animate out");
        assert!(is_exiting && exit_op > 0.0 && exit_op < 0.99, "pointer-closed Settings should fade out smoothly, got ({exit_op}, {is_exiting})");
        for _ in 0..20 {
            rt.frame(DT);
        }
        assert_eq!(opacity_of(&rt, "set-layer"), None, "Settings finishes pointer exit");

        // 4. Pointer-opened Settings dismissed by Esc unmounts immediately (no exiting fade).
        click(&mut rt, r);
        for _ in 0..20 {
            rt.frame(DT);
        }
        assert_eq!(opacity_of(&rt, "set-layer"), Some((1.0, false)));
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        rt.frame(DT);
        assert_eq!(opacity_of(&rt, "set-layer"), None, "Esc must dismiss pointer-opened Settings immediately");

        // 5. Narrow window: keyboard Ctrl+Shift+B opens sidebar drawer + scrim instantly at x == 0,
        // while pointer click on toggle-left slides it in.
        let mut narrow = Runtime::new(crate::app::init(), crate::ui::view, (640.0, 500.0), Env { system_dark: false, scale: 1.0 });
        narrow.on_key = Some(crate::keys::on_key);
        narrow.poll = Some(|s: &mut App, t, tx| s.poll(t, tx));
        narrow.frame(DT);
        let v2 = vault.clone();
        narrow.update(move |s, tx| {
            s.open_vault(v2, tx);
            s.open_file("Alpha.md", None, tx);
            s.mode = Mode::Source;
        });
        for _ in 0..4 {
            narrow.frame(DT);
        }
        narrow.update(|s, tx| s.focus_editor(tx));
        narrow.frame(DT);
        narrow.key(KeyEvent { key: Key::Command('b'), mods: Mods { shift: true, ..cmd_mods() } });
        narrow.frame(DT);
        assert_eq!(opacity_of(&narrow, "drawer-scrim"), Some((1.0, false)), "keyboard drawer scrim must open at opacity 1.0");
        let dr = rect_of(&narrow, "sidebar-over").expect("sidebar-over");
        assert!(dr[0].abs() < 0.5, "keyboard drawer must land at x=0 immediately, got {dr:?}");
        narrow.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        narrow.frame(DT);
        assert_eq!(opacity_of(&narrow, "sidebar-over"), None, "Esc must dismiss drawer immediately");
        assert_eq!(opacity_of(&narrow, "drawer-scrim"), None, "Esc must dismiss drawer scrim immediately");

        let toggle_r = rect_of(&narrow, "toggle-left").expect("toggle-left");
        click(&mut narrow, toggle_r);
        narrow.frame(DT);
        let (scrim_op, scrim_ex) = opacity_of(&narrow, "drawer-scrim").expect("pointer drawer scrim");
        assert!(!scrim_ex && scrim_op > 0.0 && scrim_op < 0.99, "pointer-opened drawer scrim should fade in smoothly, got {scrim_op}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
