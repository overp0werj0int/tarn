//! Tarn: a plain editor for folders of Markdown files.
// On Windows the app opens no console window. `tarn mcp` still talks over the pipes its
// client gives it.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
#[cfg(test)]
mod arch_tests;
mod attachments;
#[cfg(test)]
mod bench;
pub(crate) use tarn_core::blocks;
pub(crate) use tarn_core::board;
pub(crate) use tarn_core::board_radial;
pub(crate) use tarn_core::disk_sync;
mod board_app;
mod board_drag;
mod canvas;
mod canvas_app;
mod cli;
mod commands;
mod crash;
mod export_html;
mod focus;
mod folders;
pub(crate) use tarn_core::format;
pub(crate) use tarn_core::front_matter;
#[cfg(test)]
mod fuzz_tests;
mod help;
mod images;
mod keymap;
mod keys;
mod layer;
mod layout;
pub(crate) use tarn_core::lock;
mod lock_app;
pub(crate) use tarn_core::map;
mod map_app;
mod map_drag;
mod map_find;
pub(crate) use tarn_core::map_fold;
pub(crate) use tarn_core::map_geom;
mod map_layout;
mod map_motion;
mod map_throw;
mod mcp;
mod highlight;
mod motion;
mod note_view;
mod page;
mod reader;
mod reveal;
mod writer;
mod writer_app;
mod wysiwym;
pub(crate) use tarn_core::md;
mod roles;
mod sample;
mod search;
mod sheet;
mod sidebar;
mod store;
mod sync;
mod theme;
#[cfg(test)]
mod throw_tests;
mod ui;
mod vault;
mod watch;

use rune::AppSpec;

use app::App;

fn scene_welcome(s: &mut App) {
    s.screen = app::Screen::Welcome;
    s.refresh_counts();
}
fn scene_preview(s: &mut App) {
    s.mode = app::Mode::Preview;
}
fn scene_board(s: &mut App) {
    s.mode = app::Mode::Board;
}
fn scene_dark(s: &mut App) {
    s.persist.settings.theme = "dark".into();
}
fn scene_focus(s: &mut App) {
    s.focus = true;
}
fn scene_settings(s: &mut App) {
    s.show_layer(layer::Layer::Settings);
}
/// The reader as omarky's screenshots show it, for the parity pass (VER-30): preview mode, body
/// size 14, the Omarchy theme under `HOME`, no side panels. With `TARN_FOLDER` and `TARN_NOTE`.
fn scene_parity(s: &mut App) {
    s.mode = app::Mode::Preview;
    let set = &mut s.persist.settings;
    set.theme = "system".into();
    set.light_theme = None;
    set.dark_theme = None;
    set.size = 14;
    s.persist.left_open = false;
    s.persist.right_open = false;
}
/// Note mode (decision 0011): the open note, opened again as a file of its own, with the
/// sidebar Note mode starts without.
fn scene_note(s: &mut App) {
    let file = s.vault.as_ref().zip(s.active.as_ref()).map(|(v, a)| v.path.join(a));
    if let Some(f) = file {
        s.open_note(&f);
        s.persist.left_open = true;
    }
}
fn scene_keys(s: &mut App) {
    s.show_layer(layer::Layer::Settings);
    s.set_sec = app::Sec::Keys;
}
fn scene_components(s: &mut App) {
    s.screen = app::Screen::Components;
}

/// Text rasterization. `TARN_SMOOTHING` picks another mode, for comparing renders.
pub(crate) fn smoothing() -> rune::FontSmoothing {
    use rune::FontSmoothing as F;
    match std::env::var("TARN_SMOOTHING").as_deref() {
        Ok("windfoil-chromium") => F::WindfoilChromium,
        Ok("hinted") => F::Hinted,
        Ok("hinted-gpu") => F::HintedGpu,
        Ok("slug") => F::Slug,
        Ok("windfoil") => F::Windfoil,
        Ok("off") => F::Off,
        Ok("on") => F::On,
        _ => default_smoothing(),
    }
}

fn default_smoothing() -> rune::FontSmoothing {
    // Each platform's browser text, since the design is drawn in a browser.
    if cfg!(target_os = "macos") {
        rune::FontSmoothing::On
    } else if cfg!(target_os = "windows") {
        rune::FontSmoothing::DirectWrite
    } else {
        rune::FontSmoothing::HintedGpu
    }
}

fn main() {
    crash::install_panic_hook();
    store::migrate_legacy_config();
    if cli::run_subcommand() {
        return;
    }
    rune::prewarm_gpu();
    rune::set_app_id("tarn");
    // The Dock icon on macOS, and the title bar and taskbar icon on Windows. Linux takes the
    // icon from the launcher entry.
    if !cfg!(target_os = "linux") {
        let _ = rune::set_app_icon(&include_bytes!("../packaging/tarn-512.png")[..]);
    }
    let spec = AppSpec {
        min_size: Some((520.0, 400.0)),
        fonts: theme::fonts(),
        families: ("Inter Variable", ui::styles::ui_mono_name()),
        on_key: Some(keys::on_key),
        poll: Some(|s: &mut App, t, tx| s.poll(t, tx)),
        setup: Some(|s: &mut App, waker| s.set_waker(waker)),
        scenes: &[("welcome", scene_welcome), ("preview", scene_preview), ("board", scene_board), ("dark", scene_dark), ("focus", scene_focus), ("settings", scene_settings), ("keys", scene_keys), ("parity", scene_parity), ("note", scene_note), ("components", scene_components)],
        ..AppSpec::new("Tarn", (1280.0, 800.0), app::init, ui::view)
    };
    rune::App::new(spec)
        .font_smoothing(smoothing())
        .trackpad_momentum(false)
        .chrome(rune::Chrome { full_size_content: true, traffic_lights: Some((14.0, 13.0)), drag_regions: true })
        .titlebar(rune::Titlebar::new(ui::titlebar::BAR_H))
        .on_close(|s: &mut App, _tx| s.flush_all())
        .on_touchpad_hold(|s: &mut App| {
            s.touchpad_hold();
            s.board_touchpad_hold();
        })
        .on_key_capture(keys::on_key_capture)
        .on_key_up_capture(keys::on_key_up_capture)
        .run();
}

#[cfg(test)]
mod gui_tests;
#[cfg(test)]
pub(crate) use gui_tests::scroll_tests;
