//! Unified 2D infinite-viewport base shared by Map mode, Canvas mode, and Radial Board.
//!
//! Owns the 2D affine camera math (`Camera2D`), ease-out cubic camera glides (`CameraGlide`),
//! touchpad fling/throw physics (`Throw`: Chromium's `PhysicsBasedFlingCurve` + `FlingBooster` +
//! Wayland `touchpad_hold`, matching Rune's built-in scroll views), and unified wheel / magnify /
//! per-frame step orchestration (`ViewportMotion`).

use std::collections::VecDeque;
use std::time::Duration;

use rune::{GesturePhase, Mods, Tx, WheelEvent};

/// Platforms whose trackpads coast by themselves (macOS reports momentum as wheel deltas).
const THROWS: bool = !cfg!(target_os = "macos");
/// Scroll frames the release velocity is fitted to (`kPointerScrollDataSetMaxSize`).
const FRAMES: usize = 3;
/// A lift more than this long after the last frame throws nothing (`kFlingStartTimeoutMs`), s.
const START_TIMEOUT: f64 = 0.2;
/// A second swipe adds to a fling when it begins within this of the stop, and keeps each of its
/// movements within this of the last (`kFlingBoostTimeoutDelay`), seconds.
const BOOST_WINDOW: f64 = 0.05;
/// Both flings move at least this fast to add up (`kMinBoostFlingSpeedSquare`), points a second.
const BOOST_FLING_SPEED: f64 = 350.0;
/// The second swipe moves at least this fast between its movements
/// (`kMinBoostTouchScrollSpeedSquare`), points a second.
const BOOST_SCROLL_SPEED: f64 = 150.0;
/// Chromium's `kDefaultPhysicalDeceleration` at 96 points an inch, points per s².
const DECELERATION: f64 = 2.7559e-5 * 96.0 * 1e6;
/// Deceleration that sets the duration (`kDefaultPixelDeceleration`), points per s².
const DURATION_DECELERATION: f64 = 2300.0;
/// The longest a fling runs (`kMaxCurveDurationForFling`), seconds.
const MAX_DURATION: f64 = 2.0;
/// How many viewport extents a fling may travel at most, before boost (`kDefaultBoundsMultiplier`).
const BOUNDS: f64 = 3.0;
const P1: (f64, f64) = (0.2, 1.0);
const P2: (f64, f64) = (0.55, 1.0);
/// First-step timestamp clamp matching Chromium's `kMaxMicrosecondsFromFlingTimestampToFirstProgress`.
const FRAME: f64 = 1.0 / 60.0;

type V2 = (f64, f64);

fn dot(a: V2, b: V2) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

fn len2(a: V2) -> f64 {
    dot(a, a)
}

/// 2D affine viewport camera (`screen = pan + world * zoom`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera2D {
    pub pan: [f32; 2],
    pub zoom: f32,
}

impl Camera2D {
    pub const fn new(pan: [f32; 2], zoom: f32) -> Self {
        Self { pan, zoom }
    }

    pub fn pan_by(self, d: [f32; 2]) -> Self {
        Self { pan: [self.pan[0] + d[0], self.pan[1] + d[1]], zoom: self.zoom }
    }

    /// Zooms by `factor` keeping the world point under local screen point `anchor` fixed.
    pub fn zoom_about(self, anchor: [f32; 2], factor: f32, bounds: (f32, f32)) -> Self {
        let nz = (self.zoom * factor).clamp(bounds.0, bounds.1);
        let wx = (anchor[0] - self.pan[0]) / self.zoom;
        let wy = (anchor[1] - self.pan[1]) / self.zoom;
        Self { pan: [anchor[0] - wx * nz, anchor[1] - wy * nz], zoom: nz }
    }

    pub fn lerp(from: Self, to: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self {
            pan: [mix(from.pan[0], to.pan[0]), mix(from.pan[1], to.pan[1])],
            zoom: mix(from.zoom, to.zoom),
        }
    }

    /// Maps a viewport-local point `[lx, ly]` into world coordinates.
    pub fn local_to_world(self, local: [f32; 2]) -> [f32; 2] {
        let z = self.zoom.max(0.05);
        [(local[0] - self.pan[0]) / z, (local[1] - self.pan[1]) / z]
    }

    /// Maps a world point `[wx, wy]` into viewport-local coordinates.
    pub fn world_to_local(self, world: [f32; 2]) -> [f32; 2] {
        [self.pan[0] + world[0] * self.zoom, self.pan[1] + world[1] * self.zoom]
    }
}

/// Container geometry for a rendered view in both unscaled layout space and post-transform
/// window space.
///
/// Every view — whether mounted as the full main area (`ViewId::Primary`), a Canvas card
/// (`ViewId::Card`), Peek, Beside, or the outer Canvas stage itself — sizes and virtualizes
/// against `local` (unscaled Taffy layout rect `[x, y, w, h]` from `El::on_layout_tx`) while
/// converting pointer coordinates and outer-viewport clipping against `drawn` (post-transform
/// window-space rect `[dx, dy, dw, dh]` from `El::on_drawn_layout_tx`, updated live even on
/// live-only outer pan/zoom frames).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ViewportBounds {
    pub local: [f32; 4],
    pub drawn: [f32; 4],
}

impl ViewportBounds {
    /// Records an unscaled layout rect `[x, y, w, h]` from `El::on_layout_tx`.
    pub fn record_layout(&mut self, rect: [f32; 4]) {
        self.local = rect;
        if self.drawn[2] <= 0.5 || self.drawn[3] <= 0.5 {
            self.drawn = rect;
        }
    }

    /// Records a post-transform window-space rect `[dx, dy, dw, dh]` from `El::on_drawn_layout_tx`.
    pub fn record_drawn(&mut self, rect: [f32; 4]) {
        self.drawn = rect;
    }

    /// Seeds local width/height before the first layout callback (e.g. window fallback).
    pub fn set_fallback_size(&mut self, size: [f32; 2]) {
        self.local[2] = size[0];
        self.local[3] = size[1];
    }

    pub fn has_size(&self) -> bool {
        self.local[2] > 0.0 && self.local[3] > 0.0
    }

    /// Unscaled local container size `[w, h]` (zero before first layout).
    pub fn size(&self) -> [f32; 2] {
        [self.local[2], self.local[3]]
    }

    /// Unscaled local container size `[w, h]`, falling back to `fallback` before first layout.
    pub fn size_or(&self, fallback: [f32; 2]) -> [f32; 2] {
        if self.has_size() {
            [self.local[2], self.local[3]]
        } else {
            [fallback[0].max(1.0), fallback[1].max(1.0)]
        }
    }

    /// Unscaled top-left layout origin `[x, y]`.
    pub fn local_origin(&self) -> [f32; 2] {
        [self.local[0], self.local[1]]
    }

    /// Post-transform window-space rect `[dx, dy, dw, dh]`, falling back to `local` when unmeasured.
    pub fn drawn_rect(&self) -> [f32; 4] {
        if self.drawn[2] > 0.5 && self.drawn[3] > 0.5 {
            self.drawn
        } else {
            self.local
        }
    }

    /// Live window-points-per-local-point scale (`drawn.w / local.w`), falling back to `fallback_zoom`.
    pub fn screen_scale(&self, fallback_zoom: f32) -> f32 {
        if self.local[2] > 1.0 && self.drawn[2] > 0.5 {
            (self.drawn[2] / self.local[2]).max(0.05)
        } else {
            fallback_zoom.max(0.05)
        }
    }

    /// Converts a window-space pointer coordinate into container-local coordinates.
    pub fn window_to_local(&self, win: [f32; 2], fallback_zoom: f32) -> [f32; 2] {
        let d = self.drawn_rect();
        let scale = self.screen_scale(fallback_zoom);
        [(win[0] - d[0]) / scale, (win[1] - d[1]) / scale]
    }

    /// Converts a container-local point into window-space coordinates (e.g. for popup/menu anchoring).
    pub fn local_to_window(&self, local: [f32; 2], fallback_zoom: f32) -> [f32; 2] {
        let d = self.drawn_rect();
        let scale = self.screen_scale(fallback_zoom);
        [d[0] + local[0] * scale, d[1] + local[1] * scale]
    }

    /// Returns the unobstructed, on-screen portion of this viewport in local coordinates
    /// `[x0, y0, x1, y1]`:
    /// - Starts from the container's true unscaled `[0, 0, w, h]`.
    /// - When nested inside an outer viewport (`outer_clip_win = Some([ox, oy, ow, oh])`),
    ///   intersects `drawn` with the outer stage rect so partially off-screen cards keep focus/cursor
    ///   inside the visible slice of the card.
    /// - Subtracts local chrome `insets = [left, top, right, bottom]` (drawers, find bar, foot pill).
    pub fn visible_local_rect(
        &self,
        outer_clip_win: Option<[f32; 4]>,
        insets: [f32; 4],
        fallback_size: [f32; 2],
        fallback_zoom: f32,
    ) -> [f32; 4] {
        let [w, h] = self.size_or(fallback_size);
        let (mut x0, mut y0, mut x1, mut y1) = (0.0f32, 0.0f32, w, h);
        if let Some([ox, oy, ow, oh]) = outer_clip_win
            && ow > 1.0
            && oh > 1.0
            && self.drawn[2] > 0.5
            && self.drawn[3] > 0.5
        {
            let [dx, dy, dw, dh] = self.drawn;
            let ix0 = dx.max(ox);
            let iy0 = dy.max(oy);
            let ix1 = (dx + dw).min(ox + ow);
            let iy1 = (dy + dh).min(oy + oh);
            if ix1 > ix0 + 1.0 && iy1 > iy0 + 1.0 {
                let scale = self.screen_scale(fallback_zoom);
                x0 = ((ix0 - dx) / scale).clamp(0.0, w);
                y0 = ((iy0 - dy) / scale).clamp(0.0, h);
                x1 = ((ix1 - dx) / scale).clamp(x0, w);
                y1 = ((iy1 - dy) / scale).clamp(y0, h);
            }
        }
        let cx = (x0 + x1) * 0.5;
        let cy = (y0 + y1) * 0.5;
        [
            (x0 + insets[0]).min(cx),
            (y0 + insets[1]).min(cy),
            (x1 - insets[2]).max(cx),
            (y1 - insets[3]).max(cy),
        ]
    }

    /// Least local-space pan delta `[dx, dy]` that brings `item_local` (`[x0, y0, x1, y1]`)
    /// `margin` points inside `free_local` (`[fx0, fy0, fx1, fy1]`), scaling `margin` down
    /// proportionally on small/clipped containers so the margin never swallows the viewport.
    pub fn keep_rect_visible(item_local: [f32; 4], free_local: [f32; 4], margin: f32) -> [f32; 2] {
        let axis = |lo: f32, hi: f32, a: f32, b: f32| {
            let span = (b - a).max(0.0);
            let m = if span >= 3.0 * margin { margin } else { (span * 0.15).min(margin).max(0.0) };
            if hi - lo > span - 2.0 * m || lo < a + m {
                a + m - lo
            } else if hi > b - m {
                b - m - hi
            } else {
                0.0
            }
        };
        [
            axis(item_local[0], item_local[2], free_local[0], free_local[2]),
            axis(item_local[1], item_local[3], free_local[1], free_local[3]),
        ]
    }

    /// Like `keep_rect_visible`, but returns `0.0` on any axis where the item is already strictly
    /// inside `[a, b]` (only nudging when actually clipped by the viewport edge).
    pub fn keep_rect_visible_soft(item_local: [f32; 4], free_local: [f32; 4], margin: f32) -> [f32; 2] {
        let axis = |lo: f32, hi: f32, a: f32, b: f32| {
            if lo >= a && hi <= b {
                return 0.0;
            }
            let span = (b - a).max(0.0);
            let m = if span >= 3.0 * margin { margin } else { (span * 0.15).min(margin).max(0.0) };
            if hi - lo > span - 2.0 * m || lo < a {
                (a + m).min(b - (hi - lo)).max(a) - lo
            } else {
                (b - m).max(a + (hi - lo)).min(b) - hi
            }
        };
        [
            axis(item_local[0], item_local[2], free_local[0], free_local[2]),
            axis(item_local[1], item_local[3], free_local[1], free_local[3]),
        ]
    }
}

/// Axis-aligned world-space virtualization cull window `[x0, y0, x1, y1]` shared by Canvas and Map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CullWindow {
    pub rect: [f32; 4],
}

impl CullWindow {
    pub const fn from_xyxy(rect: [f32; 4]) -> Self {
        Self { rect }
    }

    /// Exact visible world rectangle for `cam` in a container of local size `size`.
    pub fn visible_world(cam: Camera2D, size: [f32; 2]) -> Self {
        Self::from_camera(cam, size, [0.0, 0.0])
    }

    /// Visible world rectangle expanded by `pad_local` (`[px, py]` in local viewport points).
    pub fn from_camera(cam: Camera2D, size: [f32; 2], pad_local: [f32; 2]) -> Self {
        let z = cam.zoom.max(0.05);
        Self {
            rect: [
                (-cam.pan[0] - pad_local[0]) / z,
                (-cam.pan[1] - pad_local[1]) / z,
                (size[0] - cam.pan[0] + pad_local[0]) / z,
                (size[1] - cam.pan[1] + pad_local[1]) / z,
            ],
        }
    }

    /// True when `inner` lies completely inside `self`.
    pub fn contains(&self, inner: Self) -> bool {
        self.rect[0] <= inner.rect[0]
            && self.rect[1] <= inner.rect[1]
            && self.rect[2] >= inner.rect[2]
            && self.rect[3] >= inner.rect[3]
    }

    /// True when world-space `[x0, y0, x1, y1]` overlaps `self`.
    pub fn intersects_xyxy(&self, r: [f32; 4]) -> bool {
        r[2] >= self.rect[0] && r[0] <= self.rect[2] && r[3] >= self.rect[1] && r[1] <= self.rect[3]
    }

    /// True when world-space `[x, y, w, h]` overlaps `self`.
    pub fn intersects_xywh(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        self.intersects_xyxy([x, y, x + w, y + h])
    }

    /// Returns `[x, y, w, h]` in world coordinates.
    pub fn xywh(&self) -> [f32; 4] {
        [self.rect[0], self.rect[1], self.rect[2] - self.rect[0], self.rect[3] - self.rect[1]]
    }

    /// Center `[cx, cy]` in world coordinates.
    pub fn center(&self) -> [f32; 2] {
        [(self.rect[0] + self.rect[2]) * 0.5, (self.rect[1] + self.rect[3]) * 0.5]
    }
}

/// Converts a `Ctrl+wheel` vertical delta into a zoom multiplier consistent across all 2D views.
pub fn ctrl_wheel_factor(dy: f32) -> f32 {
    (1.0 - dy / 200.0).clamp(0.5, 2.0)
}

/// Ease-out cubic camera glide shared by Map and Canvas (snaps under reduced motion).
#[derive(Clone, Copy, Debug)]
pub struct CameraGlide {
    pub from: Camera2D,
    pub to: Camera2D,
    pub start: f64,
    pub duration: f64,
}

impl CameraGlide {
    /// Shifts both endpoints by a world-space displacement (used when Map's anchor moves during fold).
    pub fn shift_world(&mut self, delta: [f32; 2]) {
        self.from.pan[0] -= delta[0] * self.from.zoom;
        self.from.pan[1] -= delta[1] * self.from.zoom;
        self.to.pan[0] -= delta[0] * self.to.zoom;
        self.to.pan[1] -= delta[1] * self.to.zoom;
    }

    /// Shifts both endpoints by a screen-space displacement (used when a sidebar shifts origin).
    pub fn shift_screen(&mut self, delta: [f32; 2]) {
        self.from.pan[0] += delta[0];
        self.from.pan[1] += delta[1];
        self.to.pan[0] += delta[0];
        self.to.pan[1] += delta[1];
    }

    fn sample(&self, now: f64) -> (Camera2D, bool) {
        if crate::motion::reduced() || self.duration <= 0.0 {
            return (self.to, false);
        }
        let u = ((now - self.start) / self.duration).clamp(0.0, 1.0) as f32;
        let e = 1.0 - (1.0 - u).powi(3);
        (Camera2D::lerp(self.from, self.to, e), u < 1.0)
    }
}

/// Outcome of routing a `WheelEvent` through `ViewportMotion::handle_wheel`.
#[derive(Clone, Copy, Debug)]
pub enum WheelOutcome {
    /// `Ctrl`/`Cmd` + wheel: caller zooms about `(x, y)` by `factor`.
    Zoom { x: f32, y: f32, factor: f32 },
    /// Wheel or trackpad scroll delta in viewport coordinates: caller pans by `[dx, dy]`.
    Pan([f32; 2]),
    /// Trackpad lift (`GesturePhase::Ended` with zero delta): any fling wake is already scheduled.
    Ended,
}

/// Result of advancing `ViewportMotion::step` on a frame.
#[derive(Clone, Copy, Debug)]
pub struct ViewportStep {
    pub camera: Camera2D,
    pub from_glide: bool,
    pub glide_finished: bool,
}

/// Shared pan/throw/glide controller embedded in Map, Canvas, and Radial Board state.
#[derive(Default)]
pub struct ViewportMotion {
    throw: Throw,
    pub glide: Option<CameraGlide>,
}

impl ViewportMotion {
    pub fn is_gliding(&self) -> bool {
        self.glide.is_some()
    }

    /// Target camera if a glide is in flight, else `current`.
    pub fn target(&self, current: Camera2D) -> Camera2D {
        self.glide.map_or(current, |g| g.to)
    }

    /// Stops any active fling coast and camera glide (e.g. on drag, zoom, or view reset).
    pub fn stop(&mut self) {
        self.throw.stop();
        self.glide = None;
    }

    /// Stops any running fling coast without cancelling an explicit glide.
    pub fn stop_throw(&mut self) {
        self.throw.stop();
    }

    /// Cancels any active glide without disturbing throw tracking.
    pub fn clear_glide(&mut self) {
        self.glide = None;
    }

    /// Wayland `touchpad_hold`: stops a running coast in place and opens the 50 ms boost window.
    pub fn touchpad_hold(&mut self, app_now: f64) {
        self.throw.hold(app_now);
    }

    /// Starts a smooth camera glide from `from` to `to`, stopping any active throw.
    /// Returns `Some(to)` when reduced motion is active or the delta is within `(min_pan, min_zoom)`
    /// so the caller snaps immediately; returns `None` when a glide was armed.
    #[allow(clippy::too_many_arguments)]
    pub fn start_glide(
        &mut self,
        from: Camera2D,
        to: Camera2D,
        now: f64,
        duration: f64,
        min_pan: f32,
        min_zoom: f32,
        tx: Option<&mut Tx>,
    ) -> Option<Camera2D> {
        self.throw.stop();
        let dp = (from.pan[0] - to.pan[0]).abs() + (from.pan[1] - to.pan[1]).abs();
        let dz = (from.zoom - to.zoom).abs();
        if crate::motion::reduced() || from == to || (dp < min_pan && dz < min_zoom) {
            self.glide = None;
            return Some(to);
        }
        self.glide = Some(CameraGlide { from, to, start: now, duration });
        if let Some(tx) = tx {
            tx.wake_after(Duration::from_millis(16));
        }
        None
    }

    /// Handles a wheel or trackpad swipe event for any 2D infinite viewport: `Ctrl/Cmd+wheel`
    /// zooms, `Shift+wheel` pans horizontally, trackpad frames feed `Throw`, and finger lift
    /// starts a Chrome-physics coast.
    pub fn handle_wheel(
        &mut self,
        e: &WheelEvent,
        now: f64,
        extent: [f32; 2],
        parent_scale: f32,
        tx: &mut Tx,
    ) -> WheelOutcome {
        if e.mods.cmd || e.mods.ctrl {
            self.stop();
            return WheelOutcome::Zoom { x: e.x, y: e.y, factor: ctrl_wheel_factor(e.dy) };
        }
        let t = e.time.unwrap_or(now);
        let cz = parent_scale.max(0.05);
        let (dx, dy) = if e.mods.shift && e.dx == 0.0 {
            (e.dy / cz, 0.0)
        } else {
            (e.dx / cz, e.dy / cz)
        };
        if e.phase == GesturePhase::Ended && (dx, dy) == (0.0, 0.0) {
            if self.throw.released(t, now, extent, e.mods) {
                tx.wake_after(Duration::ZERO);
            }
            return WheelOutcome::Ended;
        }
        self.glide = None;
        if e.precise {
            self.throw.moved((dx, dy), e.phase, t);
        } else {
            self.throw.stepped();
        }
        WheelOutcome::Pan([dx, dy])
    }

    /// Steps any active fling coast or camera glide at app time `now`, scheduling the next wake
    /// when motion continues.
    pub fn step(&mut self, current: Camera2D, now: f64, tx: &mut Tx) -> Option<ViewportStep> {
        if let Some(([dx, dy], running)) = self.throw.step(now) {
            if running {
                tx.wake_after(Duration::ZERO);
            }
            return Some(ViewportStep {
                camera: current.pan_by([dx, dy]),
                from_glide: false,
                glide_finished: false,
            });
        }
        let g = self.glide?;
        let (camera, running) = g.sample(now);
        if running {
            tx.wake_after(Duration::from_millis(16));
        } else {
            self.glide = None;
        }
        Some(ViewportStep { camera, from_glide: true, glide_finished: !running })
    }
}

#[derive(Clone, Copy)]
struct Frame {
    d: V2,
    /// Seconds since the frame before.
    dt: f64,
}

/// Whether a fling can still be added to, matching Chromium's `FlingBooster` and Rune's
/// `runtime/input/throw.rs`.
#[derive(Clone, Copy, Default, PartialEq)]
enum Boost {
    #[default]
    Off,
    /// A fling runs that left at `start` (pan points a second) with `mods` held.
    Running { start: V2, mods: Mods },
    /// A fling stopped while moving at `now`: a release in `start`'s direction by `until` adds
    /// `start` to its own. `last` is when the swipe since last moved.
    Open { start: V2, now: V2, mods: Mods, until: f64, last: Option<f64> },
}

impl Boost {
    fn at(self, t: f64) -> Self {
        match self {
            Boost::Open { until, .. } if t > until => Boost::Off,
            boost => boost,
        }
    }

    fn stopped(self, t: f64, now: V2) -> Self {
        match self.at(t) {
            Boost::Running { start, mods } => Boost::Open { start, now, mods, until: t + BOOST_WINDOW, last: None },
            Boost::Open { start, now, mods, .. } => Boost::Open { start, now, mods, until: t + BOOST_WINDOW, last: None },
            Boost::Off => Boost::Off,
        }
    }

    fn began(self, t: f64) -> Self {
        match self.at(t) {
            Boost::Open { start, now, mods, last, .. } => Boost::Open { start, now, mods, until: t + BOOST_WINDOW, last },
            boost => boost,
        }
    }

    fn moved(self, t: f64, d: V2) -> Self {
        let Boost::Open { start, now, mods, last, .. } = self.at(t) else {
            return self.at(t);
        };
        if dot(start, d) <= 0.0 {
            return Boost::Off;
        }
        if let Some(last) = last {
            let gap = t - last;
            if gap >= 0.001 && len2((d.0 / gap, d.1 / gap)) < BOOST_SCROLL_SPEED * BOOST_SCROLL_SPEED {
                return Boost::Off;
            }
        }
        Boost::Open { start, now, mods, until: t + BOOST_WINDOW, last: Some(t) }
    }

    fn released(self, t: f64, v: V2, mods: Mods) -> (V2, f64, Self) {
        let min = BOOST_FLING_SPEED * BOOST_FLING_SPEED;
        let boosted = match self.at(t) {
            Boost::Open { start, now, mods: held, .. } if held == mods && dot(start, v) > 0.0 && len2(now) >= min && len2(v) >= min => {
                (v.0 + start.0, v.1 + start.1)
            }
            _ => v,
        };
        let peak = |v: V2| v.0.abs().max(v.1.abs());
        let boost = if peak(v) > 0.0 { peak(boosted) / peak(v) } else { 1.0 };
        (boosted, boost, if len2(boosted) > 0.0 { Boost::Running { start: boosted, mods } } else { Boost::Off })
    }
}

/// What a viewport's swipes know between frames, and the coast running now.
#[derive(Default)]
struct Throw {
    /// The latest finger frames, newest first.
    frames: VecDeque<Frame>,
    /// Platform time of the last frame, and of the last that moved.
    last: Option<f64>,
    moved: f64,
    boost: Boost,
    coast: Option<Coast>,
}

struct Coast {
    /// The unit direction the camera's pan travels.
    dir: V2,
    fling: Fling,
    /// App time of the last step, app time at start, and platform time at start.
    at: f64,
    started_at: f64,
    started_plat: f64,
}

impl Coast {
    fn velocity(&self) -> V2 {
        let v = self.fling.velocity();
        (self.dir.0 * v, self.dir.1 * v)
    }
}

impl Throw {
    /// A finger frame `d` (pan points) at platform time `t`. It stops any running coast first,
    /// opening the boost window if one was active.
    fn moved(&mut self, d: (f32, f32), phase: GesturePhase, t: f64) {
        if !THROWS {
            return;
        }
        if phase == GesturePhase::Began && self.frames.is_empty() {
            self.last = None;
        }
        let dt = self.gap(t);
        if let Some(c) = self.coast.take() {
            self.boost = self.boost.stopped(t, c.velocity());
        } else if matches!(self.boost, Boost::Running { .. }) {
            self.boost = Boost::Off;
        }
        if phase == GesturePhase::Began {
            self.boost = self.boost.began(t);
        }
        let d = (f64::from(d.0), f64::from(d.1));
        if d != (0.0, 0.0) {
            self.boost = self.boost.moved(t, d);
            self.moved = t;
        }
        if self.frames.len() == FRAMES {
            self.frames.pop_back();
        }
        self.frames.push_front(Frame { d, dt });
    }

    /// A wheel step that is no finger (a mouse notch): it throws nothing.
    fn stepped(&mut self) {
        self.frames.clear();
        self.last = None;
        self.coast = None;
        self.boost = Boost::Off;
    }

    /// The fingers lifted at platform time `t`: the coast starts at app time `now`, in a viewport
    /// `extent` points along the swipe's longer axis. False when it would not move.
    fn released(&mut self, t: f64, now: f64, extent: [f32; 2], mods: Mods) -> bool {
        if !THROWS {
            return false;
        }
        let stop = self.gap(t);
        let raw = self.velocity(stop);
        self.last = None;
        let (v, boost, state) = self.boost.released(t, raw, mods);
        self.boost = state;
        let speed = v.0.hypot(v.1);
        if speed <= 0.0 {
            self.coast = None;
            return false;
        }
        let along = if v.0.abs() > v.1.abs() { extent[0] } else { extent[1] };
        self.coast = Fling::new(speed, f64::from(along), boost, t - self.moved).map(|fling| Coast {
            dir: (v.0 / speed, v.1 / speed),
            fling,
            at: now,
            started_at: now,
            started_plat: t,
        });
        if self.coast.is_none() {
            self.boost = Boost::Off;
        }
        self.coast.is_some()
    }

    /// Fingers landed on the trackpad (Wayland hold gesture) at app time `app_now`: stops a
    /// running coast where it is and opens the 50 ms boost window, matching Rune's `touchpad_hold`.
    fn hold(&mut self, app_now: f64) {
        if !THROWS {
            return;
        }
        let Some(c) = self.coast.take() else {
            if matches!(self.boost, Boost::Running { .. }) {
                self.boost = Boost::Off;
            }
            return;
        };
        let t = c.started_plat + (app_now - c.started_at).max(0.0);
        self.frames.clear();
        self.last = None;
        self.boost = self.boost.stopped(t, c.velocity());
    }

    /// Hard stop from a drag, pinch, or camera glide: ends coast and boost state.
    fn stop(&mut self) {
        self.coast = None;
        self.boost = Boost::Off;
    }

    /// The pan the coast adds by app time `now`, and whether it runs on; None when none runs.
    fn step(&mut self, now: f64) -> Option<([f32; 2], bool)> {
        let c = self.coast.as_mut()?;
        let (d, running) = c.fling.step((now - c.at).max(0.0));
        c.at = now;
        let pan = [(c.dir.0 * d) as f32, (c.dir.1 * d) as f32];
        if !running {
            self.coast = None;
            if matches!(self.boost, Boost::Running { .. }) {
                self.boost = Boost::Off;
            }
        }
        Some((pan, running))
    }

    fn gap(&mut self, t: f64) -> f64 {
        let dt = self.last.map_or(0.0, |last| (t - last).max(0.0));
        self.last = Some(t);
        dt
    }

    /// The fingers' velocity when they left `stop` seconds after the last frame: a least-squares
    /// fit to the last three frames, as Chromium fits it.
    fn velocity(&mut self, stop: f64) -> V2 {
        let frames: Vec<Frame> = self.frames.drain(..).collect();
        if frames.is_empty() || stop > START_TIMEOUT {
            return (0.0, 0.0);
        }
        if let [f] = frames[..] {
            // Chromium's own: a product, not a quotient, so a single frame barely throws.
            let dt = f.dt + stop;
            return (f.d.0 * dt, f.d.1 * dt);
        }
        let (mut time, mut x, mut y) = (stop, 0.0, 0.0);
        let (mut tt, mut ts, mut tx, mut ty, mut xs, mut ys) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for f in &frames {
            time += f.dt;
            x += f.d.0;
            y += f.d.1;
            tt += time * time;
            ts += time;
            tx += time * x;
            ty += time * y;
            xs += x;
            ys += y;
        }
        let n = frames.len() as f64;
        let det = n * tt - ts * ts;
        if det == 0.0 {
            return if ts != 0.0 { (x / ts, y / ts) } else { (0.0, 0.0) };
        }
        ((n * tx - ts * xs) / det, (n * ty - ts * ys) / det)
    }
}

/// Chromium's `PhysicsBasedFlingCurve` on one axis, matching `rune/src/runtime/scroll/fling.rs`.
struct Fling {
    distance: f64,
    duration: f64,
    ease: Bezier,
    t: f64,
    at: f64,
    stepped: bool,
}

impl Fling {
    /// A fling released at `speed` points a second in an `extent` point window, boosted `boost`
    /// times, whose last movement came `lead` seconds before the lift.
    fn new(speed: f64, extent: f64, boost: f64, lead: f64) -> Option<Self> {
        let bound = (extent * boost * BOUNDS).floor();
        if !(speed > 0.0 && bound > 0.0) {
            return None;
        }
        let to_stop = speed / DECELERATION;
        let reach = ((speed - DECELERATION * to_stop * 0.5) * to_stop).min(bound);
        let duration = MAX_DURATION.min(speed / DURATION_DECELERATION);
        let slope = speed * duration / reach;
        let p1 = if slope * P1.0 < 1.0 { (P1.0, P1.0 * slope) } else { (P1.1 / slope, P1.1) };
        Some(Fling { distance: reach, duration, ease: Bezier::new(p1, P2), t: lead.max(0.0), at: 0.0, stepped: false })
    }

    fn step(&mut self, dt: f64) -> (f64, bool) {
        self.t += dt;
        if !self.stepped {
            self.stepped = true;
            if self.t >= 2.0 * FRAME {
                self.t = FRAME;
            }
        }
        let running = self.t < self.duration;
        let to = if running { self.distance * self.ease.solve(self.t / self.duration) } else { self.distance };
        let d = to - self.at;
        self.at = to;
        (d, running)
    }

    fn velocity(&self) -> f64 {
        if self.t >= self.duration {
            return 0.0;
        }
        self.distance / self.duration * self.ease.slope(self.t / self.duration)
    }
}

/// A CSS cubic Bézier easing from (0, 0) to (1, 1), solved as Chromium's `gfx::CubicBezier`.
struct Bezier {
    a: V2,
    b: V2,
    c: V2,
}

impl Bezier {
    fn new(p1: V2, p2: V2) -> Self {
        let c = (3.0 * p1.0, 3.0 * p1.1);
        let b = (3.0 * (p2.0 - p1.0) - c.0, 3.0 * (p2.1 - p1.1) - c.1);
        Bezier { a: (1.0 - c.0 - b.0, 1.0 - c.1 - b.1), b, c }
    }

    fn x(&self, t: f64) -> f64 {
        ((self.a.0 * t + self.b.0) * t + self.c.0) * t
    }

    fn y(&self, t: f64) -> f64 {
        ((self.a.1 * t + self.b.1) * t + self.c.1) * t
    }

    fn dx(&self, t: f64) -> f64 {
        (3.0 * self.a.0 * t + 2.0 * self.b.0) * t + self.c.0
    }

    fn dy(&self, t: f64) -> f64 {
        (3.0 * self.a.1 * t + 2.0 * self.b.1) * t + self.c.1
    }

    fn t_at(&self, x: f64) -> f64 {
        const EPSILON: f64 = 1e-7;
        let mut t = x;
        for _ in 0..4 {
            let off = self.x(t) - x;
            if off.abs() < EPSILON {
                return t;
            }
            let d = self.dx(t);
            if d.abs() < EPSILON {
                break;
            }
            t -= off / d;
        }
        let (mut lo, mut hi) = (0.0, 1.0);
        t = x;
        while lo < hi {
            let at = self.x(t);
            if (at - x).abs() < EPSILON {
                return t;
            }
            if x > at { lo = t } else { hi = t }
            t = (lo + hi) * 0.5;
        }
        t
    }

    fn solve(&self, x: f64) -> f64 {
        self.y(self.t_at(x.clamp(0.0, 1.0)))
    }

    fn slope(&self, x: f64) -> f64 {
        let t = self.t_at(x.clamp(0.0, 1.0));
        let dx = self.dx(t);
        if dx.abs() < 1e-12 { 0.0 } else { self.dy(t) / dx }
    }
}
