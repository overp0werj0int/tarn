//! Tarn: a plain editor for folders of Markdown files.
// On Windows the app opens no console window. `tarn mcp` still talks over the pipes its
// client gives it.
#![recursion_limit = "256"]
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod attachments;
pub(crate) use tarn_core::blocks;
pub(crate) use tarn_core::board;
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
mod mcp;
mod viewport;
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
mod table_edit;
mod tabs;
mod theme;
mod trash;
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
    // Each platform's browser text; on Linux use Rune's default `WindfoilChromium` (exact 2D box
    // coverage with Chromium text gamma), avoiding both FreeType autohint monospace clipping and
    // `outline_slug` vertical-ray divergence on Apple Silicon Aurora Vulkan.
    if cfg!(target_os = "macos") {
        rune::FontSmoothing::On
    } else if cfg!(target_os = "windows") {
        rune::FontSmoothing::DirectWrite
    } else {
        rune::FontSmoothing::WindfoilChromium
    }
}

fn build_app() -> rune::App<App> {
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
        .on_touchpad_hold(|s: &mut App| s.touchpad_hold())
        .on_key_capture(keys::on_key_capture)
        .on_key_up_capture(keys::on_key_up_capture)
}

fn has_headless_flag() -> bool {
    std::env::args().skip(1).any(|a| {
        matches!(
            a.as_str(),
            "--script" | "--tree" | "--snap" | "--html" | "--video" | "--plan" | "--list-scenes" | "--list-windows" | "--help" | "-h"
        )
    })
}

use std::sync::atomic::{AtomicBool, Ordering};

static IN_PROBE_WORKER: AtomicBool = AtomicBool::new(false);

pub(crate) fn is_headless() -> bool {
    IN_PROBE_WORKER.load(Ordering::Relaxed) || rune::is_headless()
}

/// Persistent headless worker (`tarn probe-worker`): initializes one headless GPU, font table,
/// and pipeline cache, then executes newline-delimited JSON requests `{argv, env}` sequentially.
fn run_probe_worker() {
    use std::collections::{BTreeMap, HashMap};
    use std::io::{BufRead, Write};

    IN_PROBE_WORKER.store(true, Ordering::Relaxed);

    #[derive(serde::Deserialize)]
    struct Req {
        argv: Vec<String>,
        #[serde(default)]
        env: BTreeMap<String, String>,
    }

    rune::set_pipeline_cache(true);
    let _ = theme::fonts();
    let _ = ui::styles::ui_mono_name();
    let base_gpu = rune::render::Gpu::headless();

    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(stdout, "TARN-WORKER-READY:{{\"ready\":true}}");
    let _ = stdout.flush();

    let mut saved_env: HashMap<String, Option<String>> = HashMap::new();
    let mut touched_keys: Vec<String> = Vec::new();
    let stdin = std::io::stdin();

    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Req = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let msg = serde_json::json!({"ok": false, "error": format!("bad worker request: {e}")});
                let _ = writeln!(stdout, "TARN-WORKER-RES:{msg}");
                let _ = stdout.flush();
                continue;
            }
        };

        // Restore any env vars changed by the previous case before applying this case's env.
        // Safe: worker executes cases sequentially with no concurrent env readers between runs.
        for k in touched_keys.drain(..) {
            unsafe {
                match saved_env.get(&k).and_then(|v| v.as_deref()) {
                    Some(orig) => std::env::set_var(&k, orig),
                    None => std::env::remove_var(&k),
                }
            }
        }
        for (k, v) in &req.env {
            saved_env.entry(k.clone()).or_insert_with(|| std::env::var(k).ok());
            unsafe {
                std::env::set_var(k, v);
            }
            touched_keys.push(k.clone());
        }
        motion::set(false);
        theme::refresh_wireframe();

        let result = rune::render::Gpu::try_from_wgpu(
            base_gpu.instance.clone(),
            base_gpu.adapter.clone(),
            base_gpu.device.clone(),
            base_gpu.queue.clone(),
        )
        .and_then(|gpu| build_app().args(req.argv).with_gpu(gpu).try_run());

        let resp = match result {
            Ok(()) => serde_json::json!({"ok": true}),
            Err(err) => serde_json::json!({"ok": false, "error": err}),
        };
        let _ = writeln!(stdout, "TARN-WORKER-RES:{resp}");
        let _ = stdout.flush();
    }
}

fn main() {
    crash::install_panic_hook();
    theme::refresh_wireframe();
    if std::env::args().nth(1).as_deref() == Some("probe-worker") {
        run_probe_worker();
        return;
    }
    store::migrate_legacy_config();
    if cli::run_subcommand() {
        return;
    }
    if !has_headless_flag() {
        rune::prewarm_gpu();
    }
    rune::set_app_id("tarn");
    // The Dock icon on macOS, and the title bar and taskbar icon on Windows. Linux takes the
    // icon from the launcher entry.
    if !cfg!(target_os = "linux") {
        let _ = rune::set_app_icon(&include_bytes!("../packaging/tarn-512.png")[..]);
    }
    build_app().run();
}
