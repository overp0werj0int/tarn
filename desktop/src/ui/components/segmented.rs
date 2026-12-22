//! Unified segmented controls (`SZ-06`, `LK-01`, `LK-14`, `P-MOT-04`).
//!
//! Locked to 2 sizes maximum (`SegmentedSize::Sm` 24 pt for compact headers/toolbars such as
//! titlebar mode switchers, Help mode tabs, and Attachments filters; `SegmentedSize::Md` 28 pt
//! for Settings). Standalone `segmented` / `segmented_sm` / `settings_seg` groups use a raised
//! active pill (`p.bg` + `Elevation::Segment`) on a tinted track (`p.side`), while toolbar mode
//! groups (`segmented_toolbar`) sit flush on the title bar (`p.bg`, inside `main`, with no sunken
//! track) with the same quiet toggled surface as the sidebar toggle (`raised_on_bar`: `c.hover`
//! composited opaquely onto `p.bg` in sRGB plus a `1 pt` `c.hairline` border). A
//! toolbar segment shows its name beside its icon when the bar has the room (`segmented_toolbar_width`),
//! and is then named by it (disabled too, its reason as the tooltip).
//! Both variants share the clipped active-ink sweep that glides smoothly on pointer
//! clicks (`motion::TAB_SLIDE_SPRING`) and snaps instantaneously on keyboard switches (`P-MOT-01`)
//! or reduced motion.

use rune::{Color, El, Icon, Key, KeyEvent, Mods, TextStyle, Tx, el, icon, row};

use super::icon_button::raised_on_bar;
use super::{Control, Selectable, label};
use crate::app::App;
use crate::theme::Pal;
use crate::ui::V;
use crate::ui::focus;
use crate::ui::styles::{self, fixed_advance, literal};
use crate::ui::tokens::{Elevation, Zone, motion, radius, size, space, state};

/// Callback invoked when a segmented control item is activated.
pub type SegAction = Box<dyn Fn(&mut App, &mut Tx)>;

/// Height preset of a segmented control — locked to 2 sizes maximum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentedSize {
    /// Compact header/bar segmented control (24 pt pill inside 28 pt track).
    Sm,
    /// Settings segmented control (28 pt pill inside 32 pt track).
    Md,
}

impl SegmentedSize {
    pub const fn height(self) -> f32 {
        match self {
            SegmentedSize::Sm => size::CONTROL_BAR,
            SegmentedSize::Md => size::CONTROL_PANEL,
        }
    }

    pub const fn default_pad_x(self) -> f32 {
        match self {
            SegmentedSize::Sm => space::PX_8,
            SegmentedSize::Md => space::PX_12,
        }
    }

    pub const fn icon_size(self) -> f32 {
        match self {
            SegmentedSize::Sm => 14.0,
            SegmentedSize::Md => 16.0,
        }
    }
}

/// One button of a segmented control.
pub struct Seg {
    pub key: Option<&'static str>,
    pub label: String,
    pub icon: Option<&'static Icon>,
    pub aria_label: Option<String>,
    pub help: Option<String>,
    pub disabled_reason: Option<String>,
    pub on: bool,
    pub run: SegAction,
    /// Optional follow-up action run after `run` when the user presses Enter on the segment
    /// (for example, dropping focus from the Help mode selector into the search field).
    pub on_enter: Option<SegAction>,
}

impl Seg {
    pub fn key(mut self, key: &'static str) -> Self {
        self.key = Some(key);
        self
    }

    /// Shows `text` beside the segment's icon, and names the segment by it.
    pub fn label(mut self, text: impl Into<String>) -> Self {
        self.label = text.into();
        self
    }

    pub fn aria_label(mut self, aria: impl Into<String>) -> Self {
        self.aria_label = Some(aria.into());
        self
    }

    pub fn help(mut self, tip: impl Into<String>) -> Self {
        self.help = Some(tip.into());
        self
    }

    /// Disables this segment with an explanatory tooltip reason (e.g. locked note mode buttons).
    pub fn disabled_reason(mut self, reason: Option<&str>) -> Self {
        self.disabled_reason = reason.map(String::from);
        self
    }

    pub fn on_enter(mut self, f: impl Fn(&mut App, &mut Tx) + 'static) -> Self {
        self.on_enter = Some(Box::new(f));
        self
    }
}

pub fn seg(label: impl Into<String>, on: bool, run: impl Fn(&mut App, &mut Tx) + 'static) -> Seg {
    Seg {
        key: None,
        label: label.into(),
        icon: None,
        aria_label: None,
        help: None,
        disabled_reason: None,
        on,
        run: Box::new(run),
        on_enter: None,
    }
}

/// Icon segment for compact toolbar switchers such as the titlebar mode selector; add
/// [`Seg::label`] to show its name beside the icon.
pub fn seg_icon(glyph: &'static Icon, on: bool, run: impl Fn(&mut App, &mut Tx) + 'static) -> Seg {
    Seg {
        key: None,
        label: String::new(),
        icon: Some(glyph),
        aria_label: None,
        help: None,
        disabled_reason: None,
        on,
        run: Box::new(run),
        on_enter: None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SegBehavior {
    /// Standalone `role="radiogroup"` with its own `focus_group()` and `role="radio"` items.
    RadioGroup,
    /// Toolbar `role="group"` whose items participate in the parent toolbar's `focus_group()`
    /// as `role="switch"` buttons (Left/Right navigate without auto-switching; Enter/Space/click
    /// activates), sitting flush on the bar (`track`) with no sunken track and a raised active
    /// surface.
    ToolbarGroup,
}

struct SweepItem {
    label: String,
    icon: Option<&'static Icon>,
    disabled: bool,
}

fn measure_label_w(text: &str, style: TextStyle) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let mono = fixed_advance(style.family);
    let n = text.chars().count();
    let ascii = text.chars().all(|c| c.is_ascii() || "↑↓←→↵·…“”‘’".contains(c));
    if mono && n > 0 && ascii {
        n as f32 * 0.6 * style.size
    } else {
        rune::text::measure(text, &[], style, None).0.ceil()
    }
}

fn seg_width(has_icon: bool, label: &str, sz: SegmentedSize, pad_x: f32, style: TextStyle) -> f32 {
    let h = sz.height();
    if has_icon && label.is_empty() {
        return h;
    }
    let mut inner = measure_label_w(label, style);
    if has_icon {
        inner += sz.icon_size() + space::GAP_TIGHT;
    }
    (inner + 2.0 * pad_x).ceil().max(h)
}

fn render_visual(
    p: &Pal,
    bg: Color,
    glyph: Option<&'static Icon>,
    text: String,
    sz: SegmentedSize,
    style: TextStyle,
    ink: Color,
    hot: Option<Color>,
    disabled: bool,
) -> El {
    let icon_el = glyph.map(|ic| {
        let (ic_ink, ic_hot) = if disabled {
            (ink, None)
        } else if let Some(h) = hot {
            let (r, hi) = crate::ui::icons::themed_tint(p, bg, ic, ink, h);
            (r, Some(hi))
        } else {
            (crate::ui::icons::themed_icon_ink(p, bg, ic, ink, true), None)
        };
        let g = icon(ic, sz.icon_size()).color(ic_ink);
        if let Some(h) = ic_hot { g.group_color(h) } else { g }
    });
    let text_el = (!text.is_empty()).then(|| {
        let t = label(text, style, ink).truncate();
        if let Some(h) = hot { t.group_color(h) } else { t }
    });
    match (icon_el, text_el) {
        (Some(ic), None) => ic,
        (None, Some(tx)) => tx,
        (Some(ic), Some(tx)) => row().gap(space::GAP_TIGHT).center().child(ic).child(tx),
        (None, None) => el(),
    }
}

/// Horizontal padding inside labelled `segmented_toolbar` items (`6 pt`, paired with `2 pt`
/// gap so adjacent unselected labels sit `14 pt` apart, matching `IconButton` icon-to-icon spacing).
const TOOLBAR_LABEL_PAD_X: f32 = space::PX_6;
/// Gap between labelled `segmented_toolbar` items (`2 pt`, matching `RadioGroup` track spacing).
const TOOLBAR_LABEL_GAP: f32 = space::PAD_TRACK;

#[allow(clippy::too_many_arguments)]
fn build_segmented(
    p: &Pal,
    key: &str,
    aria_label: Option<&str>,
    segs: Vec<Seg>,
    sz: SegmentedSize,
    pad_x: f32,
    style: TextStyle,
    track: Color,
    behavior: SegBehavior,
    source: motion::InputSource,
) -> El {
    let h = sz.height();
    let has_labels = segs.iter().any(|sg| !sg.label.is_empty());
    let (track_pad, gap) = match behavior {
        SegBehavior::RadioGroup => (space::PAD_TRACK, space::PAD_TRACK),
        SegBehavior::ToolbarGroup => (0.0, if has_labels { TOOLBAR_LABEL_GAP } else { space::GAP_TIGHT }),
    };

    let widths: Vec<f32> = segs.iter().map(|sg| seg_width(sg.icon.is_some(), &sg.label, sz, pad_x, style)).collect();
    let mut xs = Vec::with_capacity(widths.len());
    let mut cursor = 0.0f32;
    for &w in &widths {
        xs.push(cursor);
        cursor += w + gap;
    }
    let strip_w = if widths.is_empty() { 0.0 } else { (cursor - gap).max(0.0) };
    let active_idx = segs.iter().position(|sg| sg.on && sg.disabled_reason.is_none());

    let mut r = match behavior {
        SegBehavior::RadioGroup => row()
            .key(key)
            .gap(gap)
            .padding(track_pad)
            .radius(radius::FIELD)
            .fill(track)
            .role("radiogroup")
            .focus_group(),
        SegBehavior::ToolbarGroup => row()
            .key(key)
            .h(h)
            .gap(gap)
            .center_y()
            .role("group"),
    };
    if let Some(lbl) = aria_label {
        r = r.label(lbl);
    }

    let item_rad = match behavior {
        SegBehavior::RadioGroup => radius::INNER,
        SegBehavior::ToolbarGroup => radius::CONTROL,
    };
    let mut sweep_items = Vec::with_capacity(segs.len());
    for (i, sg) in segs.into_iter().enumerate() {
        let on = sg.on && sg.disabled_reason.is_none();
        let w = widths[i];
        let seg_key = sg.key.map(String::from).unwrap_or_else(|| format!("{key}-{i}"));
        let is_icon_only = sg.icon.is_some() && sg.label.is_empty();
        let rest_ink = if is_icon_only { Zone::Chrome.icon_rest(p) } else { p.mute };

        sweep_items.push(SweepItem {
            label: sg.label.clone(),
            icon: sg.icon,
            disabled: sg.disabled_reason.is_some(),
        });

        if let Some(reason) = sg.disabled_reason {
            // A segment that shows its name is named by it; the reason describes it.
            let shown = (!sg.label.is_empty()).then(|| sg.label.clone());
            let a11y = sg.aria_label.or(shown).unwrap_or_else(|| reason.clone());
            let mut b = row()
                .key(seg_key)
                .size(w, h)
                .center()
                .radius(item_rad)
                .label(a11y)
                .help(reason)
                .disabled(true)
                .child(render_visual(p, track, sg.icon, sg.label, sz, style, rest_ink.alpha(state::DISABLED_CONTENT), None, true));
            if behavior == SegBehavior::ToolbarGroup {
                b = b.no_window_drag();
            }
            r = r.child(b);
            continue;
        }

        let a11y = sg
            .aria_label
            .or_else(|| sg.help.clone())
            .unwrap_or_else(|| sg.label.clone());
        let base = if behavior == SegBehavior::ToolbarGroup { focus::stop(row()) } else { row() };
        let mut b = base
            .key(seg_key.clone())
            .size(w, h)
            .center()
            .radius(item_rad)
            .fill(Color::TRANSPARENT)
            .hover_group()
            .label(a11y)
            .child(render_visual(p, track, sg.icon, sg.label, sz, style, rest_ink, (!on).then_some(p.ink), false));
        if let Some(tip) = sg.help {
            b = b.help(tip);
        }
        if behavior == SegBehavior::ToolbarGroup {
            b = b.keeps_text_selection().no_window_drag();
        }
        if !on {
            b = b.hover(p.hover);
        }
        b = b.selection(p, Zone::Chrome);

        let item = match behavior {
            SegBehavior::ToolbarGroup => {
                let run = sg.run;
                b.role("switch").checked(on).control(move |s, tx| run(s, tx))
            }
            SegBehavior::RadioGroup => {
                if let Some(on_enter) = sg.on_enter {
                    let run = std::rc::Rc::new(sg.run);
                    let run_enter = run.clone();
                    b.role("radio")
                        .checked(on)
                        .focusable(true)
                        .focus_selected(on)
                        .on_press(move |s: &mut App, tx: &mut Tx| {
                            s.touch_activity();
                            if tx.by_keys() {
                                tx.instant();
                            }
                            run(s, tx);
                        })
                        .on_key(move |s: &mut App, ev: &KeyEvent, tx| {
                            let enter = ev.key == Key::Enter && ev.mods == Mods::default();
                            if enter {
                                s.touch_activity();
                                tx.instant();
                                run_enter(s, tx);
                                on_enter(s, tx);
                            }
                            enter
                        })
                } else {
                    let run = sg.run;
                    b.choice(on, move |s, tx| {
                        if tx.by_keys() {
                            tx.instant();
                        }
                        run(s, tx);
                    })
                }
            }
        };
        r = r.child(item);
    }

    if let Some(active) = active_idx {
        let active_x = xs[active];
        let active_w = widths[active];
        let pill_anim = motion::segment_indicator_anim(source);

        // Active-ink sweep layer: identical segment widths and gaps in active ink (`p.ink`),
        // pinned at `-active_x` inside the moving rounded clip window with the same `pill_anim`.
        // At every frame `t`, `pill_x(t) + (-pill_x(t)) == 0`, so active-ink glyphs stay locked
        // over their base glyphs while the pill's rounded clip sweeps cleanly across them.
        let mut sweep_row = row()
            .key(format!("{key}-sweep"))
            .pin(Some(-active_x), Some(0.0), None, None)
            .size(strip_w, h)
            .gap(gap)
            .center_y()
            .frame_motion(pill_anim)
            .inert();
        for (i, meta) in sweep_items.into_iter().enumerate() {
            let is_icon_only = meta.icon.is_some() && meta.label.is_empty();
            let ink = if meta.disabled {
                let base_ink = if is_icon_only { Zone::Chrome.icon_rest(p) } else { p.mute };
                base_ink.alpha(state::DISABLED_CONTENT)
            } else {
                p.ink
            };
            sweep_row = sweep_row.child(
                row()
                    .size(widths[i], h)
                    .center()
                    .child(render_visual(p, p.bg, meta.icon, meta.label, sz, style, ink, None, meta.disabled)),
            );
        }

        let sweep_clip = el()
            .key(format!("{key}-indicator-clip"))
            .pin(Some(0.0), Some(0.0), None, None)
            .size(active_w, h)
            .radius(item_rad)
            .clip_rounded(item_rad)
            .frame_motion(pill_anim)
            .inert()
            .child(sweep_row);

        let indicator = match behavior {
            SegBehavior::RadioGroup => Elevation::Segment.apply(
                el().key(format!("{key}-indicator"))
                    .pin(Some(track_pad + active_x), Some(track_pad), None, None)
                    .size(active_w, h)
                    .radius(item_rad)
                    .fill(p.bg)
                    .paint_order(1)
                    .frame_motion(pill_anim)
                    .inert()
                    .child(sweep_clip),
                p,
                1.0,
            ),
            // The bar's raised surface (`track`), as on its toggles, opaque so the rest-ink glyph
            // never bleeds under the active-ink sweep.
            SegBehavior::ToolbarGroup => raised_on_bar(
                el().key(format!("{key}-indicator"))
                    .pin(Some(track_pad + active_x), Some(track_pad), None, None)
                    .size(active_w, h)
                    .radius(item_rad)
                    .paint_order(1)
                    .frame_motion(pill_anim)
                    .inert()
                    .child(sweep_clip),
                p,
                track,
                1.0,
            ),
        };
        r = r.child(indicator);
    }

    r
}

/// Raised segmented control on a tinted track (`role="radiogroup"`), locked to [`SegmentedSize`].
#[allow(clippy::too_many_arguments)]
pub fn segmented(
    p: &Pal,
    key: &str,
    aria_label: Option<&str>,
    segs: Vec<Seg>,
    sz: SegmentedSize,
    pad_x: f32,
    style: TextStyle,
    track: Color,
) -> El {
    build_segmented(
        p,
        key,
        aria_label,
        segs,
        sz,
        pad_x,
        style,
        track,
        SegBehavior::RadioGroup,
        motion::InputSource::Pointer,
    )
}

/// Compact raised segmented control (24 pt, `SegmentedSize::Sm`) for headers and bars (Help modes,
/// Attachments filter/sort).
pub fn segmented_sm(p: &Pal, key: &str, aria_label: &str, segs: Vec<Seg>) -> El {
    segmented(
        p,
        key,
        Some(aria_label),
        segs,
        SegmentedSize::Sm,
        SegmentedSize::Sm.default_pad_x(),
        styles::small(),
        p.side,
    )
}

/// Compact toolbar mode switcher (`SegmentedSize::Sm`, 24 pt icon buttons, each with its name
/// beside the icon where [`Seg::label`] gives one; see [`segmented_toolbar_width`]) participating in the
/// parent toolbar's `focus_group()` (`role="group"` + `role="switch"`), sitting flush on the title
/// bar (`p.bg`, raised active surface with a hairline, no sunken track) while gliding the indicator
/// + clipped active-ink sweep on pointer clicks (`TAB_SLIDE_SPRING`) and snapping instantaneously on
///   keyboard mode switches (`source == InputSource::Keyboard`).
pub fn segmented_toolbar(
    p: &Pal,
    key: &str,
    aria_label: &str,
    segs: Vec<Seg>,
    source: motion::InputSource,
) -> El {
    build_segmented(
        p,
        key,
        Some(aria_label),
        segs,
        SegmentedSize::Sm,
        TOOLBAR_LABEL_PAD_X,
        styles::small(),
        p.bg,
        SegBehavior::ToolbarGroup,
        source,
    )
}

/// The width `segmented_toolbar` takes for icon segments named `names`, with each name shown
/// beside its icon or with the icons alone, so a bar can tell whether the names fit.
pub fn segmented_toolbar_width(names: &[&str], labels: bool) -> f32 {
    let sz = SegmentedSize::Sm;
    let gap = if labels { TOOLBAR_LABEL_GAP } else { space::GAP_TIGHT };
    let segs = names.iter().map(|name| seg_width(true, if labels { name } else { "" }, sz, TOOLBAR_LABEL_PAD_X, styles::small()));
    segs.sum::<f32>() + names.len().saturating_sub(1) as f32 * gap
}

/// Settings segmented control (28 pt tall, `SegmentedSize::Md`, 12 pt Inter Variable).
pub fn settings_seg(v: V, key: &str, segs: Vec<Seg>) -> El {
    segmented(v.p, key, None, segs, SegmentedSize::Md, settings_seg_pad(v), styles::control(), v.p.side)
}

/// Settings segmented control for literal names (such as MCP transport).
pub fn settings_seg_literal(v: V, key: &str, segs: Vec<Seg>) -> El {
    segmented(
        v.p,
        key,
        None,
        segs,
        SegmentedSize::Md,
        settings_seg_pad(v),
        literal(styles::scale::MONO_SM),
        v.p.side,
    )
}

fn settings_seg_pad(v: V) -> f32 {
    if crate::ui::settings::stacked(v) { space::PX_8 } else { SegmentedSize::Md.default_pad_x() }
}
