//! Reduced motion: one gate for every animation (PAGE-84). The view hands it to Rune, which
//! snaps its springs, flights and scroll glides, and lands every entrance, exit and opacity
//! change in the window at once (`ui::view` sets `El::instant_changes` on the root, since Rune
//! alone would still fade them). Timers (toast hold, chord timeout, debounces) are not animations
//! and never pass through here.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(false);

/// Layout-glide spring duration (seconds) shared by board drag settle, fold/unfold, and UI springs.
pub const LAYOUT_GLIDE_SPRING_SECS: f32 = 0.18;

/// One key step of a scrolled page, sheet or column (160 ms): held keys keep retargeting it.
pub const SCROLL_STEP: rune::Spring = rune::Spring::new(0.16, 0.0);

/// A jump across a page: Home, End, a heading, a find match, a restored place (240 ms).
pub const SCROLL_JUMP: rune::Spring = rune::Spring::new(0.24, 0.0);

/// A side panel sliding in or out (400 ms) on the curve of an iOS sheet: most of the way in the
/// first frames, then a long soft landing. Turned back halfway, it returns from where it is.
pub const PANEL_SLIDE: rune::Anim = rune::Curve::tween_proportional(0.4, rune::Easing::cubic(0.32, 0.72, 0.0, 1.0));

/// This change opens or closes a side panel, from a key or the pointer alike. The page, the title
/// bar and all that moves with them take the panel's own curve, so their shared edge stays shut.
pub fn slide_panels(tx: &mut rune::Tx) {
    tx.motion_curve(PANEL_SLIDE);
}

/// A change of page, tab or mode lands at once when the keyboard asked for it (`P-MOT-01`):
/// those keys are pressed many times a day, and the eye already knows what comes. Pointer changes
/// keep their motion.
pub fn land_if_keyed(tx: &mut rune::Tx) {
    if tx.by_keys() {
        tx.instant();
    }
}

/// Seconds before an armed destructive action (`Delete` / `Esc`) disarms automatically.
pub const ARMED_LAPSE_SECS: u64 = 2;

/// Seconds an inline no-hole draining [`UndoRow`] stays visible after a list deletion or restore (`P-MOT-05`).
pub const INLINE_UNDO_SECS: f64 = 4.0;

/// Input modality that triggered an overlay open, switch, or dismissal (`P-MOT-01`).
///
/// Keyboard-triggered opens and dismissals resolve to `Transition::none()` for immediate
/// crispness; pointer-triggered popovers and dialogs keep smooth spring feedback.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum InputSource {
    #[default]
    Pointer,
    Keyboard,
}

impl InputSource {
    /// Classifies the active Rune transaction as keyboard- or pointer-triggered.
    pub fn from_tx(tx: &rune::Tx) -> Self {
        if tx.by_keys() { Self::Keyboard } else { Self::Pointer }
    }

    pub const fn is_keyboard(self) -> bool {
        matches!(self, Self::Keyboard)
    }
}

/// Tarn's own reasons, read once in windowed runs (or per call in headless workers so
/// `TARN_REDUCED_MOTION` can vary across cases): `TARN_REDUCED_MOTION=1`, or Hyprland with
/// `animations:enabled` off. The system setting comes from Rune, per frame.
pub fn forced() -> bool {
    if crate::is_headless() {
        return env_says(std::env::var("TARN_REDUCED_MOTION").ok().as_deref());
    }
    static F: OnceLock<bool> = OnceLock::new();
    *F.get_or_init(|| env_says(std::env::var("TARN_REDUCED_MOTION").ok().as_deref()) || hyprland_off())
}

fn env_says(v: Option<&str>) -> bool {
    matches!(v.map(str::trim), Some("1" | "true" | "yes" | "on"))
}

fn hyprland_off() -> bool {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
        return false;
    }
    std::process::Command::new("hyprctl")
        .args(["getoption", "animations:enabled", "-j"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .is_some_and(|s| hyprland_json_off(&s))
}

/// `hyprctl getoption -j` prints `{"option": "animations:enabled", "int": 0, ...}`.
fn hyprland_json_off(s: &str) -> bool {
    s.split_once("\"int\"").and_then(|(_, r)| r.trim_start().strip_prefix(':')).is_some_and(|r| r.trim_start().starts_with('0'))
}

/// Records this frame's answer, which the view takes from Rune and `forced`.
pub fn set(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn reduced() -> bool {
    ON.load(Ordering::Relaxed)
}
