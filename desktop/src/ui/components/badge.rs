//! Unified badges, tags, count pills, status/progress dots, and error lines (`SZ-09`, `LK-09`).
//!
//! `TagBadge` is the single canonical tag/chip component across the entire application (Board
//! cards, swimlanes, Board Tags dropdown, map node labels and prose (`TagBadge::slot`), Tag Picker
//! removable chips, Palette mode chip, Preview tag lines and YAML frontmatter, and Settings
//! capability/custom badges).

use rune::{Color, Cursor, El, Icon, InlineAlign, InlineBox, Tx, el, icon, row, text};

use super::{Control, Highlight, label};
use crate::app::App;
use crate::roles::Roles;
use crate::theme::Pal;
use crate::ui::icons::{CLOSE, LOCK, WARNING};
use crate::ui::styles::{self, error_ink, nav};
use crate::ui::tokens::{Zone, border, motion, radius, space};

/// Unified numeric count pill (11 pt panel font, `SZ-09`).
pub fn count_pill(p: &Pal, key: impl Into<String>, count: usize) -> El {
    count_pill_on(p, key, count, false)
}

/// Numeric count pill aware of whether it sits on a selected row (`selected = true`), lifting its
/// ink to maintain `>= 4.8:1` WCAG AA contrast on dark and light selected rows alike.
pub fn count_pill_on(p: &Pal, key: impl Into<String>, count: usize, selected: bool) -> El {
    let c = Roles::panel(p);
    let over = |under: Color, fg: Color| crate::roles::mix(under, Color { a: 1.0, ..fg }, fg.a);
    let base = if selected { super::Highlight::active_fill_on(p, p.side) } else { p.side };
    let fill = if selected { p.ink.alpha(if p.dark { 0.14 } else { 0.10 }) } else { c.hover };
    let pill_bg = over(base, fill);
    let ink = if selected { Roles::readable_on(c.dim, pill_bg, 5.0) } else { Roles::readable_on(c.faint, pill_bg, 4.8) };
    row()
        .key(key.into())
        .h(16.0)
        .px(space::PX_6)
        .center()
        .radius(radius::PILL)
        .fill(fill)
        .child(text(count.to_string()).font(nav(styles::scale::SMALL, false).features(styles::INTER_FEATURES_TNUM)).color(ink))
}

/// High-contrast accent count badge pinned to dragged multi-selection stacks (Board & Map).
pub fn drag_stack_badge(p: &Pal, key: impl Into<String>, count: usize) -> El {
    row()
        .key(key.into())
        .pin(None, Some(-8.0), Some(-8.0), None)
        .h(20.0)
        .min_w(20.0)
        .px(space::PX_6)
        .center()
        .radius(radius::PILL)
        .fill(p.acc)
        .child(text(count.to_string()).font(styles::small().features(styles::INTER_FEATURES_TNUM)).color(p.bg))
}

/// Semantic tone of a canonical [`TagBadge`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TagTone {
    /// Accent wash (`p.soft` in light themes, the page 14% toward the accent in dark ones) with
    /// `p.acc` ink lifted to 4.8:1 on it (mode badges, capability chips).
    Accent,
    /// Neutral subtle wash (`c.hover`) with readable panel ink (e.g. "Untagged", neutral metadata).
    Neutral,
    /// Custom semantic tint (e.g. frontmatter status `active` / `done` / `blocked`).
    Tinted(Color),
    /// Unified `#tag` pill across Tarn (except Preview `Typeset` layout): rounded pill
    /// (`radius::PILL`), `0.5 pt` hairline border, deterministic 6 pt color dot, clean name with
    /// no `#` prefix and no tag icon.
    Tag,
}

/// Six-slot semantic hue palette matching Tarn's workflow status and tag color order:
/// green, orange, magenta, cyan, yellow, blue.
fn semantic_palette(c: &Roles) -> [Color; 6] {
    [c.green, c.orange, c.magenta, c.cyan, c.yellow, c.blue]
}

/// Deterministic color for a tag across the entire application, contrast-lifted (`>= 3.2:1`) on `bg`.
pub fn tag_hue_color(c: &Roles, tag: &str, bg: Color) -> Color {
    let pal = semantic_palette(c);
    let clean = tag.trim_start_matches('#');
    let raw = pal[crate::board::tag_hue_index(clean) % pal.len()];
    Roles::readable_on(raw, bg, 3.2)
}

/// Canonical height of a [`TagBadge`] pill/chip (`20 pt`, matching `Keycap` and `drag_stack_badge`
/// on Tarn's 4 pt grid so static, clickable, and removable chips share identical height).
pub const TAG_PILL_H: f32 = 20.0;

/// Builder for Tarn's single canonical tag/chip badge (`TagBadge::tag` for unified rounded tag
/// pills with `0.5 pt` border and deterministic hue dot; `TagBadge::new` for mode/status/neutral
/// chips). Supports tones, optional `#` prefix (non-tag tones), leading icon (non-tag tones),
/// clickable link/button actions, and inline `×` remove action.
pub struct TagBadge<'a> {
    p: &'a Pal,
    label: String,
    key: Option<String>,
    tone: TagTone,
    leading: Option<&'static Icon>,
    scale: f32,
    aria_label: Option<String>,
    help: Option<String>,
    typeset_size: Option<f32>,
    surface_bg: Option<Color>,
    dimmed: bool,
    find_match: bool,
    focusable: bool,
    max_w: Option<f32>,
}

impl<'a> TagBadge<'a> {
    pub fn new(p: &'a Pal, label: impl Into<String>) -> Self {
        Self {
            p,
            label: label.into(),
            key: None,
            tone: TagTone::Accent,
            leading: None,
            scale: 1.0,
            aria_label: None,
            help: None,
            typeset_size: None,
            surface_bg: None,
            dimmed: false,
            find_match: false,
            focusable: true,
            max_w: None,
        }
    }

    /// Unified tag pill across Tarn: strips any leading `#`, uses `TagTone::Tag` (rounded pill,
    /// `0.5 pt` hairline border, deterministic hue dot, no `#` symbol, no tag icon).
    pub fn tag(p: &'a Pal, tag: impl Into<String>) -> Self {
        let raw = tag.into();
        let clean = raw.trim_start_matches('#').to_string();
        Self {
            p,
            label: clean,
            key: None,
            tone: TagTone::Tag,
            leading: None,
            scale: 1.0,
            aria_label: None,
            help: None,
            typeset_size: None,
            surface_bg: None,
            dimmed: false,
            find_match: false,
            focusable: true,
            max_w: None,
        }
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    pub fn tone(mut self, tone: TagTone) -> Self {
        self.tone = tone;
        self
    }

    pub fn leading_icon(mut self, ic: &'static Icon) -> Self {
        self.leading = Some(ic);
        self
    }

    /// Zoom scale multiplier for canvas-embedded tags (defaults to `1.0`).
    pub fn scale(mut self, k: f32) -> Self {
        self.scale = k;
        self
    }

    pub fn aria_label(mut self, lbl: impl Into<String>) -> Self {
        self.aria_label = Some(lbl.into());
        self
    }

    pub fn help(mut self, tip: impl Into<String>) -> Self {
        self.help = Some(tip.into());
        self
    }

    /// Surface colour this pill sits on (`c.bg`, `c.panel`, `p.side`) for contrast-safe dot & ink.
    pub fn on_surface(mut self, bg: Color) -> Self {
        self.surface_bg = Some(bg);
        self
    }

    /// Muted styling for completed/done items (keeps dot contrast-safe `>= 3.2:1` and text readable).
    pub fn dimmed(mut self, dimmed: bool) -> Self {
        self.dimmed = dimmed;
        self
    }

    /// Highlights the tag pill as a Find match (`fill(c.find)`, `border(1.0, c.accent)`, `c.strong` ink).
    #[allow(dead_code)]
    pub fn find_match(mut self, matched: bool) -> Self {
        self.find_match = matched;
        self
    }

    /// Controls whether clickable `on_press` pills join the Tab focus ring (default `true`; board
    /// cards set `false` so Tab stays on `board-columns`).
    #[allow(dead_code)]
    pub fn focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
        self
    }

    /// Ends a longer `#tag`'s name in `…` where it is set in a line of text (`Self::slot`).
    pub fn max_w(mut self, w: Option<f32>) -> Self {
        self.max_w = w;
        self
    }

    /// Editorial LaTeX small-caps rendering for Preview `Typeset` layout: borderless on bare paper
    /// in `Latin Modern Roman Caps` (`size` pt) with quiet hover wash instead of a tinted UI pill.
    pub fn typeset(mut self, size: f32) -> Self {
        self.typeset_size = Some(size);
        self
    }

    /// Fill, ink, dot, border color, and border width for `TagTone::Tag`.
    fn tag_pill_colors(&self) -> (Color, Color, Color, Color, f32) {
        let p = self.p;
        let c = Roles::new(p);
        let surf = self.surface_bg.unwrap_or(c.bg);
        let clean = self.label.trim_start_matches('#');
        let (fill, border_col, border_w) = if self.find_match {
            (c.find, c.accent, border::CONTROL)
        } else {
            (
                p.ink.alpha(if p.dark { 0.04 } else { 0.025 }),
                p.ink.alpha(if p.dark { 0.18 } else { 0.15 }),
                border::HAIRLINE,
            )
        };
        let pill_bg = crate::roles::mix(surf, Color { a: 1.0, ..fill }, fill.a);
        let dot_col = if self.dimmed && !self.find_match {
            Roles::readable_on(c.faint, pill_bg, 3.2)
        } else {
            tag_hue_color(&c, clean, pill_bg)
        };
        let ink = if self.find_match {
            Roles::readable_on(c.strong, pill_bg, 4.8)
        } else if self.dimmed {
            Roles::readable_on(c.faint, pill_bg, 4.5)
        } else {
            Roles::readable_on(c.dim, pill_bg, 4.8)
        };
        (fill, ink, dot_col, border_col, border_w)
    }

    /// Fill and ink. A tinted chip is the page 14% toward its colour in dark themes (a stronger
    /// wash made the tags the loudest thing on a board) and 12% in light ones, the accent's light
    /// wash being `p.soft`. The ink is the colour lifted to 4.8:1 on that fill, so it still reads
    /// 4.5:1 once drawn in 8-bit colour.
    fn colors(&self) -> (Color, Color) {
        let p = self.p;
        let wash = |col: Color| crate::roles::mix(p.bg, col, if p.dark { 0.14 } else { 0.12 });
        let (fill, col) = match self.tone {
            TagTone::Tag => {
                let (fill, ink, ..) = self.tag_pill_colors();
                return (fill, ink);
            }
            TagTone::Neutral => {
                let c = Roles::panel(p);
                return (c.hover, c.dim);
            }
            TagTone::Accent if !p.dark => (p.soft, p.acc),
            TagTone::Accent => (wash(p.acc), p.acc),
            TagTone::Tinted(col) => (wash(col), col),
        };
        (fill, Roles::readable_on(col, fill, 4.8))
    }

    /// The room a `#tag` pill takes inside a line of text (`El::inline`), where it wraps whole
    /// with the words around it (a map node's label, MAP-053, or Preview's prose, PAGE-76),
    /// centred on their small letters. `less` is the width something else in the line takes.
    pub fn slot(&self, less: f32) -> InlineBox {
        let k = self.scale;
        let border_w = if self.find_match { border::CONTROL } else { border::HAIRLINE };
        let w = tag_pill_w(&self.label, k, border_w);
        InlineBox::new(self.max_w.map_or(w, |max| w.min(max)) - less, TAG_PILL_H * k)
            .align(InlineAlign::Middle)
            .keep_with_next(true)
    }

    fn display_text(&self) -> String {
        if self.tone == TagTone::Tag {
            return self.label.trim_start_matches('#').to_string();
        }
        self.label.clone()
    }

    /// Builds a static (non-interactive) tag badge.
    pub fn el(self) -> El {
        if let Some(ts) = self.typeset_size {
            let c = Roles::new(self.p);
            let ink = match self.tone {
                TagTone::Tinted(col) => Roles::readable_on(col, self.p.bg, 4.5),
                TagTone::Accent | TagTone::Neutral | TagTone::Tag => c.readable_dim(),
            };
            let style = styles::typeset_caps(ts);
            let mut chip = row()
                .px(space::PX_2)
                .py(1.0)
                .center_y()
                .child(label(self.display_text(), style, ink));
            if let Some(k_id) = self.key {
                chip = chip.key(k_id);
            }
            if let Some(lbl) = self.aria_label {
                chip = chip.label(lbl);
            }
            if let Some(tip) = self.help {
                chip = chip.help(tip);
            }
            return chip;
        }
        let k = self.scale;
        if self.tone == TagTone::Tag {
            let (fill, ink, dot_col, border_col, border_w) = self.tag_pill_colors();
            let text_str = self.display_text();
            let style = styles::sans(styles::scale::SMALL * k, styles::weight::REGULAR);
            let dot = el()
                .size(space::PX_6 * k, space::PX_6 * k)
                .radius(radius::PILL)
                .fill(dot_col);
            let mut chip = row()
                .h(TAG_PILL_H * k)
                .pl(space::PX_6 * k)
                .pr(space::PX_8 * k)
                .gap(space::PX_4 * k)
                .center_y()
                .shrink()
                .min_w(0.0)
                .radius(radius::PILL)
                .fill(fill)
                .border(border_w * k, border_col)
                .border_layout()
                .child(dot)
                .child(label(text_str, style, ink).pb(2.0 * k).truncate().shrink().min_w(0.0));
            if let Some(k_id) = self.key {
                chip = chip.key(k_id);
            }
            if let Some(lbl) = self.aria_label {
                chip = chip.label(lbl);
            }
            if let Some(tip) = self.help {
                chip = chip.help(tip);
            }
            return chip;
        }
        let (fill, ink) = self.colors();
        let text_str = self.display_text();
        let style = styles::sans(styles::scale::CONTROL * k, styles::weight::REGULAR);
        let mut chip = row()
            .h(TAG_PILL_H * k)
            .px(space::PX_6 * k)
            .gap(space::PX_4 * k)
            .center_y()
            .shrink()
            .min_w(0.0)
            .radius(radius::INNER * k)
            .fill(fill);
        if let Some(ic) = self.leading {
            chip = chip.child(icon(ic, 10.0 * k).color(ink));
        }
        chip = chip.child(label(text_str, style, ink).pb(1.5 * k).truncate().shrink().min_w(0.0));
        if let Some(k_id) = self.key {
            chip = chip.key(k_id);
        }
        if let Some(lbl) = self.aria_label {
            chip = chip.label(lbl);
        }
        if let Some(tip) = self.help {
            chip = chip.help(tip);
        }
        chip
    }

    /// Builds a clickable tag chip (for example tag links in Board/Preview/Frontmatter, or
    /// the Palette mode dropdown chip).
    pub fn on_press(self, role: &'static str, run: impl Fn(&mut App, &mut Tx) + 'static) -> El {
        if let Some(ts) = self.typeset_size {
            let p = self.p;
            let c = Roles::new(p);
            let ink = match self.tone {
                TagTone::Tinted(col) => Roles::readable_on(col, p.bg, 4.5),
                TagTone::Accent | TagTone::Neutral | TagTone::Tag => c.readable_dim(),
            };
            let text_str = self.display_text();
            let a11y = self.aria_label.unwrap_or_else(|| text_str.clone());
            let style = styles::typeset_caps(ts);
            let key = self.key.clone().unwrap_or_else(|| format!("tag-badge:{text_str}"));
            let mut r = row()
                .key(key.clone())
                .px(space::PX_4)
                .py(1.0)
                .center_y()
                .radius(2.0)
                .cursor(Cursor::Pointer)
                .role(role)
                .label(a11y)
                .child(label(text_str, style, ink));
            if let Some(tip) = self.help {
                r = r.help(tip);
            }
            let hl = Highlight::chrome(p, Zone::Page).key(key).apply(r);
            return hl.control(run);
        }
        let p = self.p;
        let k = self.scale;
        let focusable = self.focusable;
        if self.tone == TagTone::Tag {
            let c = Roles::new(p);
            let (fill, ink, dot_col, border_col, border_w) = self.tag_pill_colors();
            let text_str = self.display_text();
            let a11y = self.aria_label.unwrap_or_else(|| text_str.clone());
            let style = styles::sans(styles::scale::SMALL * k, styles::weight::REGULAR);
            let key = self.key.clone().unwrap_or_else(|| format!("tag-badge:{text_str}"));
            let dot = el()
                .size(space::PX_6 * k, space::PX_6 * k)
                .radius(radius::PILL)
                .fill(dot_col);
            let mut r = row()
                .key(key.clone())
                .h(TAG_PILL_H * k)
                .pl(space::PX_6 * k)
                .pr(space::PX_8 * k)
                .gap(space::PX_4 * k)
                .center_y()
                .radius(radius::PILL)
                .fill(fill)
                .border(border_w * k, border_col)
                .border_layout()
                .hover_motion(motion::hover_fade(), motion::hover_fade())
                .cursor(Cursor::Pointer)
                .role(role)
                .label(a11y)
                .child(dot);
            let long = self.max_w.is_some_and(|max| tag_pill_w(&text_str, k, border_w) > max);
            let name = label(text_str, style, ink).pb(2.0 * k);
            r = r.child(if long { name.truncate().shrink().min_w(0.0) } else { name });
            if let Some(tip) = self.help {
                r = r.help(tip);
            }
            let hl = Highlight::chrome(p, Zone::Chrome).hover_fill(c.hover).key(key).apply(r);
            return if focusable {
                hl.control(run)
            } else {
                hl.on_press(move |s: &mut App, tx: &mut Tx| {
                    s.touch_activity();
                    run(s, tx);
                })
                .focusable(false)
                .no_focus_ring()
            };
        }
        let (fill, ink) = self.colors();
        let text_str = self.display_text();
        let a11y = self.aria_label.unwrap_or_else(|| text_str.clone());
        let style = styles::sans(styles::scale::CONTROL * k, styles::weight::REGULAR);
        let key = self.key.clone().unwrap_or_else(|| format!("tag-badge:{text_str}"));
        let mut r = row()
            .key(key.clone())
            .h(TAG_PILL_H * k)
            .px(space::PX_6 * k)
            .gap(space::PX_4 * k)
            .center_y()
            .radius(radius::INNER * k)
            .fill(fill)
            .cursor(Cursor::Pointer)
            .role(role)
            .label(a11y);
        if let Some(tip) = self.help {
            r = r.help(tip);
        }
        if let Some(ic) = self.leading {
            r = r.child(icon(ic, 10.0 * k).color(ink));
        }
        r = r.child(label(text_str, style, ink).pb(1.5 * k));
        let hl = Highlight::chrome(p, Zone::Chrome).key(key).apply(r);
        if focusable {
            hl.control(run)
        } else {
            hl.on_press(move |s: &mut App, tx: &mut Tx| {
                s.touch_activity();
                run(s, tx);
            })
            .focusable(false)
            .no_focus_ring()
        }
    }

    /// Builds a removable tag chip with an inline `×` dismiss control (Tag Picker header).
    pub fn removable(
        self,
        rm_key: impl Into<String>,
        rm_aria: impl Into<String>,
        on_remove: impl Fn(&mut App, &mut Tx) + 'static,
    ) -> El {
        let p = self.p;
        let k = self.scale;
        let rm_k = rm_key.into();
        if self.tone == TagTone::Tag {
            let (fill, ink, dot_col, border_col, border_w) = self.tag_pill_colors();
            let text_str = self.display_text();
            let style = styles::sans(styles::scale::SMALL * k, styles::weight::REGULAR);
            let dot = el()
                .size(space::PX_6 * k, space::PX_6 * k)
                .radius(radius::PILL)
                .fill(dot_col);
            let rm_btn = Highlight::chrome(p, Zone::Chrome)
                .key(rm_k.clone())
                .apply(
                    row()
                        .key(rm_k)
                        .size(16.0 * k, 16.0 * k)
                        .center()
                        .radius(radius::PILL)
                        .cursor(Cursor::Pointer)
                        .role("button")
                        .label(rm_aria.into())
                        .child(icon(&CLOSE, 10.0 * k).color(ink)),
                )
                .on_press(on_remove);
            let content = row()
                .gap(space::PX_4 * k)
                .center_y()
                .child(dot)
                .child(label(text_str, style, ink).pb(2.0 * k));
            let mut r = row()
                .h(TAG_PILL_H * k)
                .pl(space::PX_6 * k)
                .pr(1.5 * k)
                .gap(space::PX_2 * k)
                .center_y()
                .radius(radius::PILL)
                .fill(fill)
                .border(border_w * k, border_col)
                .border_layout()
                .child(content)
                .child(rm_btn);
            if let Some(k_id) = self.key {
                r = r.key(k_id);
            }
            return r;
        }
        let (fill, ink) = self.colors();
        let text_str = self.display_text();
        let style = styles::sans(styles::scale::CONTROL * k, styles::weight::REGULAR);
        let rm_btn = Highlight::chrome(p, Zone::Chrome)
            .key(rm_k.clone())
            .apply(
                row()
                    .key(rm_k)
                    .size(16.0 * k, 16.0 * k)
                    .center()
                    .radius(radius::INNER * k)
                    .cursor(Cursor::Pointer)
                    .role("button")
                    .label(rm_aria.into())
                    .child(icon(&CLOSE, 10.0 * k).color(ink)),
            )
            .on_press(on_remove);
        let mut r = row()
            .h(TAG_PILL_H * k)
            .pl(space::PX_6 * k)
            .pr(space::PX_2 * k)
            .gap(space::PX_2 * k)
            .center_y()
            .radius(radius::INNER * k)
            .fill(fill)
            .child(label(text_str, style, ink).pb(1.5 * k))
            .child(rm_btn);
        if let Some(k_id) = self.key {
            r = r.key(k_id);
        }
        r
    }
}

/// Canonical accent-tinted badge (`radius::INNER`, [`TagTone::Accent`], 12 pt ink) for non-tag
/// labels (mode chips, capability badges).
pub fn tag_badge(p: &Pal, label_: impl Into<String>) -> El {
    TagBadge::new(p, label_).el()
}

/// Unified `#tag` pill (`radius::PILL`, `0.5 pt` border, deterministic hue dot, no `#`).
pub fn tag_pill(p: &Pal, tag: impl Into<String>) -> El {
    TagBadge::tag(p, tag).el()
}

/// Accurate width of a [`TagBadge::tag`] pill for single-line `+N` overflow fitting:
/// `PX_6` left pad + `PX_6` dot + `PX_4` gap + text width + `PX_8` right pad + `1.0` (`2 * 0.5 pt` borders).
pub fn tag_pill_measure_w(tag: &str) -> f32 {
    tag_pill_w(tag, 1.0, border::HAIRLINE)
}

/// What a [`TagBadge::tag`] pill has before its name (border, pad, dot and gap) and after it.
pub const TAG_PILL_SIDES: (f32, f32) =
    (border::HAIRLINE + space::PX_6 + space::PX_6 + space::PX_4, space::PX_8 + border::HAIRLINE);

fn tag_pill_w(tag: &str, k: f32, border_w: f32) -> f32 {
    let clean = tag.trim_start_matches('#');
    let style = styles::sans(styles::scale::SMALL * k, styles::weight::REGULAR);
    let text_w = rune::text::measure(clean, &[], style, None).0.ceil();
    (TAG_PILL_SIDES.0 + TAG_PILL_SIDES.1 + 2.0 * (border_w - border::HAIRLINE)) * k + text_w
}

/// Compact stage progress pips: passed stages filled in `c.faint`, current stage filled in
/// `cur_hue`, upcoming stages outlined `1.0 pt` in `c.faint`.
pub fn stage_pips(c: &Roles, col_idx: usize, col_count: usize, cur_hue: Color) -> El {
    let mut pips = row().gap(space::PX_4).center_y().inert();
    for i in 0..col_count {
        let pip = el().size(space::PX_6, space::PX_6).radius(1.5);
        let pip = if i < col_idx {
            pip.fill(c.faint)
        } else if i == col_idx {
            pip.fill(cur_hue)
        } else {
            pip.border(1.0, c.faint).border_layout()
        };
        pips = pips.child(pip);
    }
    pips
}

/// Crisp hairline card border on `c.bg`.
#[allow(dead_code)]
pub fn card_hairline_border(p: &Pal) -> Color {
    p.ink.alpha(if p.dark { 0.14 } else { 0.13 })
}

/// Slightly stronger hairline card border on hover.
#[allow(dead_code)]
pub fn card_hairline_border_hover(p: &Pal) -> Color {
    p.ink.alpha(if p.dark { 0.22 } else { 0.20 })
}

/// Small 6 pt circular status indicator dot.
pub fn status_dot(color: Color) -> El {
    el().size(space::PX_6, space::PX_6).radius(radius::PILL).fill(color)
}

/// Maximum individual subtask dots before collapsing to a compact segmented hairline rail.
pub const MAX_SUBTASK_DOTS: usize = 5;

/// Maximum discrete segments in a [`segmented_progress_rail`] before collapsing smoothly into a
/// continuous `2 pt` hairline bar (`P-BRD-06`).
pub const MAX_RAIL_SEGMENTS: usize = 24;

/// Height of a segmented hairline progress rail (`2 pt`, `P-BRD-06`).
pub const PROGRESS_RAIL_H: f32 = 2.0;

/// Gap between discrete segments in a segmented hairline progress rail (`2 pt`, `P-BRD-06`).
pub const PROGRESS_RAIL_GAP: f32 = space::PX_2;

/// Width presets for [`segmented_progress_rail`] (locked to 2 sizes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgressRailSize {
    /// Compact `72 × 2 pt` rail (Card Mini-Editor footer `> 5` subtasks, board cards).
    Sm,
    /// Standard `96 × 2 pt` rail (Board header `board-progress`).
    Md,
}

impl ProgressRailSize {
    pub const fn width(self) -> f32 {
        match self {
            ProgressRailSize::Sm => 72.0,
            ProgressRailSize::Md => 96.0,
        }
    }
}

/// Hairline `2 pt` progress rail (`P-BRD-06`): renders one discrete segment per item (`2 pt` gaps)
/// up to [`MAX_RAIL_SEGMENTS`] (24) and collapses cleanly to a continuous `2 pt` hairline above 24.
/// Completed units paint in `p.ink` and pending units in `Roles::new(p).faint` (no accent fill).
pub fn segmented_progress_rail(
    p: &Pal,
    key: impl Into<String>,
    done: usize,
    total: usize,
    size: ProgressRailSize,
) -> El {
    let key_str = key.into();
    let w = size.width();
    let done = done.min(total);
    let done_col = p.ink;
    let pending_col = Roles::new(p).faint;

    if total == 0 {
        return el().key(key_str).size(w, PROGRESS_RAIL_H).radius(radius::PILL).fill(pending_col);
    }

    if total <= MAX_RAIL_SEGMENTS {
        let mut rail = row().key(key_str.clone()).size(w, PROGRESS_RAIL_H).gap(PROGRESS_RAIL_GAP);
        for i in 0..total {
            let fill = if i < done { done_col } else { pending_col };
            rail = rail.child(
                el().key(format!("{key_str}-seg:{i}")).mount_whole().transition(rune::Transition::none())
                    .grow(1.0)
                    .min_w(1.0)
                    .h(PROGRESS_RAIL_H)
                    .radius(radius::PILL)
                    .fill(fill),
            );
        }
        return rail;
    }

    let frac = (done as f32 / total as f32).clamp(0.0, 1.0);
    let fill_w = if done == 0 { 0.0 } else { (w * frac).round().max(2.0).min(w) };
    let mut track = el().key(key_str.clone()).size(w, PROGRESS_RAIL_H).radius(radius::PILL).fill(pending_col);
    if fill_w > 0.0 {
        track = track.child(
            el().key(format!("{key_str}-fill")).mount_whole().transition(rune::Transition::none())
                .size(fill_w, PROGRESS_RAIL_H)
                .radius(radius::PILL)
                .fill(done_col),
        );
    }
    track
}

/// Full-width `2 pt` segmented progress rail sharing the exact tokens of [`segmented_progress_rail`]
/// (`PROGRESS_RAIL_H`, `PROGRESS_RAIL_GAP`, `MAX_RAIL_SEGMENTS`, `p.ink` done / `Roles::new(p).faint`
/// pending), expanding to `.w_full()`.
pub fn segmented_progress_rail_full(
    p: &Pal,
    key: impl Into<String>,
    done: usize,
    total: usize,
    track_w: f32,
) -> El {
    let key_str = key.into();
    let done = done.min(total);
    let done_col = p.ink;
    let pending_col = Roles::new(p).faint;

    if total == 0 {
        return el()
            .key(key_str)
            .w_full()
            .h(PROGRESS_RAIL_H)
            .radius(radius::PILL)
            .fill(pending_col);
    }

    if total <= MAX_RAIL_SEGMENTS {
        let mut rail = row()
            .key(key_str.clone())
            .w_full()
            .h(PROGRESS_RAIL_H)
            .gap(PROGRESS_RAIL_GAP);
        for i in 0..total {
            let fill = if i < done { done_col } else { pending_col };
            rail = rail.child(
                el().key(format!("{key_str}-seg:{i}")).mount_whole().transition(rune::Transition::none())
                    .grow(1.0)
                    .min_w(1.0)
                    .h(PROGRESS_RAIL_H)
                    .radius(radius::PILL)
                    .fill(fill),
            );
        }
        return rail;
    }

    let frac = (done as f32 / total as f32).clamp(0.0, 1.0);
    let w = track_w.max(24.0);
    let fill_w = if done == 0 { 0.0 } else { (w * frac).round().max(2.0).min(w) };
    let mut track = el()
        .key(key_str.clone())
        .w_full()
        .h(PROGRESS_RAIL_H)
        .radius(radius::PILL)
        .fill(pending_col);
    if fill_w > 0.0 {
        track = track.child(
            el().key(format!("{key_str}-fill")).mount_whole().transition(rune::Transition::none())
                .size(fill_w, PROGRESS_RAIL_H)
                .radius(radius::PILL)
                .fill(done_col),
        );
    }
    track
}

/// Fixed width reserved for the right-aligned `{done}/{total}` count in [`compact_progress_bar`].
pub const COMPACT_PROGRESS_COUNT_W: f32 = 34.0;

/// Fixed total width of [`compact_progress_bar`] (`34 + 8 + 72 = 114 pt`) so rows and headers
/// grid-align vertically.
pub const COMPACT_PROGRESS_W: f32 =
    COMPACT_PROGRESS_COUNT_W + space::PX_8 + ProgressRailSize::Sm.width();

/// Unified fixed-width compact progress bar (`COMPACT_PROGRESS_W = 114 pt`): right-aligned tabular
/// `{done}/{total}` on the left + `8 pt` gap + `72 pt` [`segmented_progress_rail`] (`Sm`) on the right.
pub fn compact_progress_bar(
    p: &Pal,
    key: impl Into<String>,
    done: usize,
    total: usize,
    text_color: Color,
    aria_label: impl Into<String>,
) -> El {
    compact_progress_bar_with_key(p, key, None, done, total, text_color, aria_label)
}

/// Like [`compact_progress_bar`], with an optional explicit element key on the tabular count text
/// (for example `board-dots:{cid}`).
pub fn compact_progress_bar_with_key(
    p: &Pal,
    key: impl Into<String>,
    count_key: Option<String>,
    done: usize,
    total: usize,
    text_color: Color,
    aria_label: impl Into<String>,
) -> El {
    let key_str = key.into();
    let done = done.min(total);
    let mut count_el = text(format!("{done}/{total}"))
        .font(styles::tabular(styles::small()))
        .color(text_color);
    if let Some(ck) = count_key {
        count_el = count_el.key(ck);
    }
    row()
        .key(key_str.clone())
        .w(COMPACT_PROGRESS_W)
        .center_y()
        .gap(space::PX_8)
        .label(aria_label.into())
        .child(
            row()
                .w(COMPACT_PROGRESS_COUNT_W)
                .justify_end()
                .center_y()
                .child(count_el),
        )
        .child(segmented_progress_rail(
            p,
            format!("{key_str}-rail"),
            done,
            total,
            ProgressRailSize::Sm,
        ))
}

/// Compact progress bar (`{done}/{total}` + `72 × 2 pt` `Sm` rail) sized tightly to its text
/// and rail so clickable hover pills (e.g. Strips subtask disclosure `board-fold:{cid}`) wrap the
/// visible readout with symmetric internal padding while staying right-aligned to the same grid
/// column as [`compact_progress_bar`].
pub fn compact_progress_inline(
    p: &Pal,
    key: impl Into<String>,
    count_key: Option<String>,
    done: usize,
    total: usize,
    text_color: Color,
    aria_label: impl Into<String>,
) -> El {
    let key_str = key.into();
    let done = done.min(total);
    let mut count_el = text(format!("{done}/{total}"))
        .font(styles::tabular(styles::small()))
        .color(text_color);
    if let Some(ck) = count_key {
        count_el = count_el.key(ck);
    }
    row()
        .key(key_str.clone())
        .center_y()
        .gap(space::PX_8)
        .label(aria_label.into())
        .child(count_el)
        .child(segmented_progress_rail(
            p,
            format!("{key_str}-rail"),
            done,
            total,
            ProgressRailSize::Sm,
        ))
}

/// Paired tabular count and [`segmented_progress_rail`] (`P-BRD-06`): `done of total done` at
/// `Md` (the board header, which names what it counts), `done of total` at `Sm` (a card's
/// subtasks, beside their own handle).
pub fn progress_summary(
    p: &Pal,
    key: impl Into<String>,
    done: usize,
    total: usize,
    text_color: Color,
    size: ProgressRailSize,
    aria_label: impl Into<String>,
) -> El {
    let key_str = key.into();
    let done = done.min(total);
    let (gap, count) = match size {
        ProgressRailSize::Sm => (space::PX_6, format!("{done} of {total}")),
        ProgressRailSize::Md => (space::PX_8, format!("{done} of {total} done")),
    };
    row()
        .key(key_str.clone())
        .center_y()
        .gap(gap)
        .label(aria_label.into())
        .child(text(count).font(styles::tabular(styles::small())).color(text_color))
        .child(segmented_progress_rail(p, format!("{key_str}-rail"), done, total, size))
}

/// Subtask progress indicator dot (6 pt circle): solid fill when `done`, 1.5 pt outlined circle
/// when incomplete.
pub fn progress_dot(color: Color, done: bool) -> El {
    let dot = el().size(space::PX_6, space::PX_6).radius(radius::PILL);
    if done {
        dot.fill(color)
    } else {
        dot.border(1.5, color).border_layout()
    }
}

/// Shared subtask progress summary (Board cards and Card Mini Window): renders individual
/// [`progress_dot`] circles up to [`MAX_SUBTASK_DOTS`] (5), then upgrades to tabular `done of total`
/// paired with a compact [`segmented_progress_rail`] (`ProgressRailSize::Sm`, `P-BRD-06`).
pub fn subtask_progress(p: &Pal, dots: &[bool], color: Color, faint: Color, key: impl Into<String>) -> El {
    let done_n = dots.iter().filter(|&&d| d).count();
    let total_n = dots.len();
    let key_str = key.into();
    let aria = format!("{done_n} of {total_n} subtasks done");
    if total_n <= MAX_SUBTASK_DOTS {
        let mut wrap = row()
            .key(key_str)
            .flex_wrap()
            .gap(space::GAP_TIGHT)
            .center_y()
            .label(aria);
        for &done in dots {
            wrap = wrap.child(progress_dot(color, done));
        }
        wrap
    } else {
        progress_summary(p, key_str, done_n, total_n, faint, ProgressRailSize::Sm, aria)
    }
}

/// Shared sync-conflict and lock status icons appended to sidebar tab and tree rows.
///
/// `lock_state`: `None` = unlocked/normal note, `Some(false)` = locked, `Some(true)` = unlocked in
/// this session.
pub fn note_status_icons(p: &Pal, kind: &str, path: &str, conflict: bool, lock_state: Option<bool>) -> Vec<El> {
    let c = Roles::panel(p);
    let mut out = Vec::new();
    if conflict {
        out.push(
            icon(&WARNING, 12.0)
                .key(format!("conflict-{kind}:{path}"))
                .color(p.err)
                .label("Sync conflict copy")
                .help("Sync conflict copy"),
        );
    }
    if let Some(unlocked) = lock_state {
        let tip = if unlocked { "Unlocked in this session" } else { "Locked note" };
        out.push(
            icon(&LOCK, 12.0)
                .key(format!("lock-{kind}:{path}"))
                .color(if unlocked { p.acc } else { c.faint })
                .label(tip)
                .help(tip),
        );
    }
    out
}

/// Maximum vertical task tick bars shown on a folded column or distant Lens rail.
pub const MAX_RAIL_TICKS: usize = 16;

/// One task bar in a [`rail_ticks`] stack.
pub struct RailTick {
    pub key: String,
    pub done: bool,
    pub selected: bool,
}

/// Width/height presets for [`rail_ticks`] (locked to 2 sizes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailTicksSize {
    /// Compact `12 × 2 pt` bars (`3 pt` gap) for Dense `32 pt` folded rails.
    Sm,
    /// Standard `16 × 3 pt` bars (`4 pt` gap) for Columns `40 pt` folded rails and Lens `52 pt` distant rails.
    Md,
}

impl RailTicksSize {
    const fn metrics(self) -> (f32, f32, f32, f32, f32) {
        match self {
            // (w, h, radius, gap, py)
            RailTicksSize::Sm => (12.0, 2.0, 1.0, 3.0, space::PX_2),
            RailTicksSize::Md => (16.0, 3.0, 1.5, space::PX_4, space::PX_4),
        }
    }
}

/// Vertical stack of task tick bars shown on folded column rails (Columns, Dense) and distant
/// workflow rails (Lens). Returns `None` when `ticks` is empty.
pub fn rail_ticks(c: &Roles, key: impl Into<String>, ticks: &[RailTick], size: RailTicksSize) -> Option<El> {
    if ticks.is_empty() {
        return None;
    }
    let (w, h, rad, gap, py) = size.metrics();
    let mut stack = rune::col()
        .key(key.into())
        .gap(gap)
        .py(py)
        .items_center()
        .inert();
    for tk in ticks.iter().take(MAX_RAIL_TICKS) {
        let fill = if tk.selected {
            c.accent
        } else if tk.done {
            c.faint
        } else {
            c.dim
        };
        stack = stack.child(el().key(tk.key.clone()).size(w, h).radius(rad).fill(fill));
    }
    Some(stack)
}

/// Unified readable error line (`LK-09`): `styles::control()` (12 pt) in `error_ink(p)`
/// (`>= 5.0:1` across all 15 themes), wrapped.
pub fn error_line(p: &Pal, msg: impl Into<String>) -> El {
    text(msg.into())
        .font(styles::control())
        .color(error_ink(p))
        .wrap()
        .shrink()
        .min_w(0.0)
}
