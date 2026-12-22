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
