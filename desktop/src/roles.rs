//! The page's colour roles and code colours, derived from the active palette with omarky's
//! factors (`docs/reader-writer/behavior/page-and-typography.md`, sections 4 and 5, and
//! decision 0005). Tarn's chrome keeps the palette's own tones; only the page uses these.
//!
//! omarky mixes colours per sRGB channel, as Qt and CSS do, so `mix` here works on encoded
//! channels, not in linear light as `Color::mix` does. Roles are cheap to derive, so views
//! derive them from the current palette and a theme switch recolours the page at once.

use rune::Color;
use rune::color::{srgb_decode, srgb_encode};

use crate::theme::{Pal, contrast};

/// The least contrast of the side panels' faintest text against the panel (4.75 nominal so
/// 8-bit sRGB quantization and subpixel rasterization stay comfortably above WCAG AA 4.5:1).
pub const PANEL_FAINT: f32 = 4.75;
/// How much more contrast the panels' rows (dim) have than their faintest text, on every fill:
/// 1.4, and a little over so 8-bit colour keeps it.
pub const PANEL_STEP: f32 = 1.43;
/// How much more contrast the panels' text (the current row, headings) has than their rows.
pub const PANEL_TEXT: f32 = 1.15;

fn enc(c: Color) -> [f32; 3] {
    [srgb_encode(c.r), srgb_encode(c.g), srgb_encode(c.b)]
}

fn dec([r, g, b]: [f32; 3], a: f32) -> Color {
    Color { r: srgb_decode(r), g: srgb_decode(g), b: srgb_decode(b), a }
}

/// Linear sRGB (`Color`'s `.r`, `.g`, `.b`) to Björn Ottosson's OKLab `[L, a, b]`.
#[allow(clippy::excessive_precision)]
pub fn linear_to_oklab(c: Color) -> [f32; 3] {
    let l = 0.4122214708 * c.r + 0.5363325363 * c.g + 0.0514459929 * c.b;
    let m = 0.2119034982 * c.r + 0.6806995451 * c.g + 0.1073969566 * c.b;
    let s = 0.0883024619 * c.r + 0.2817188376 * c.g + 0.6299787005 * c.b;
    let l_ = l.cbrt();
    let m_ = m.cbrt();
    let s_ = s.cbrt();
    [
        0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_,
        1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_,
        0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_,
    ]
}

/// OKLab `[L, a, b]` to linear sRGB `[r, g, b]` (unclamped).
#[allow(clippy::excessive_precision)]
pub fn oklab_to_linear([l, a, b]: [f32; 3]) -> [f32; 3] {
    let l_ = l + 0.3963377774 * a + 0.2158037573 * b;
    let m_ = l - 0.1055613458 * a - 0.0638541728 * b;
    let s_ = l - 0.0894841775 * a - 1.2914855480 * b;
    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;
    [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
    ]
}

fn in_srgb_gamut([r, g, b]: [f32; 3]) -> bool {
    (0.0..=1.0).contains(&r) && (0.0..=1.0).contains(&g) && (0.0..=1.0).contains(&b)
}

/// Converts OKLab `(l, a, b)` to an in-gamut sRGB `Color`, keeping `l` and OKLab hue intact while
/// bisecting chroma back to the sRGB gamut boundary only when needed (`P-MD-08`).
fn oklab_gamut_clip(l: f32, a: f32, b: f32, alpha: f32) -> Color {
    if l <= 0.0 {
        return Color { r: 0.0, g: 0.0, b: 0.0, a: alpha };
    }
    if l >= 1.0 {
        return Color { r: 1.0, g: 1.0, b: 1.0, a: alpha };
    }
    let rgb = oklab_to_linear([l, a, b]);
    if in_srgb_gamut(rgb) {
        return Color { r: rgb[0], g: rgb[1], b: rgb[2], a: alpha };
    }
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    for _ in 0..16 {
        let mid = (lo + hi) * 0.5;
        if in_srgb_gamut(oklab_to_linear([l, a * mid, b * mid])) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let [r, g, b] = oklab_to_linear([l, a * lo, b * lo]);
    Color { r: r.clamp(0.0, 1.0), g: g.clamp(0.0, 1.0), b: b.clamp(0.0, 1.0), a: alpha }
}

/// `a + (b - a) × t` per sRGB channel.
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let (x, y) = (enc(a), enc(b));
    dec([0, 1, 2].map(|i| x[i] + (y[i] - x[i]) * t), a.a + (b.a - a.a) * t)
}

/// Qt's `darker(f)`: the HSV value divided by `f`. Hue and saturation stay, so every channel
/// scales alike.
fn darker(c: Color, f: f32) -> Color {
    dec(enc(c).map(|v| v / f), c.a)
}

/// RGB Euclidean distance in 0–255 sRGB units.
fn distance(a: Color, b: Color) -> f32 {
    let (x, y) = (enc(a), enc(b));
    (0..3).map(|i| ((x[i] - y[i]) * 255.0).powi(2)).sum::<f32>().sqrt()
}

/// An accent within RGB distance 24 of the text reads as text, so it marks nothing (PAGE-43).
pub(crate) fn reads_as_text(accent: Color, fg: Color) -> bool {
    distance(accent, fg) <= 24.0
}

#[derive(Clone, Copy, Debug)]
pub struct Roles {
    pub bg: Color,
    pub accent: Color,
    pub text: Color,
    pub strong: Color,
    pub dim: Color,
    pub faint: Color,
    pub ghost: Color,
    pub raised: Color,
    /// The fill of code and diff blocks.
    pub panel: Color,
    pub card: Color,
    /// The side panel's fill, a faint wash of the text colour (decision 0008).
    pub wash: Color,
    /// The colour of a panel row under the pointer.
    pub hover: Color,
    /// The sidebar's Open shelf and its search field, opaque: the sunken tone over the sidebar,
    /// darker than the sidebar in both themes (SB-02).
    pub shelf: Color,
    /// The one filled row of the sidebar: the active tab, the result Enter opens (SB-03).
    pub selected: Color,
    /// The accent used as text (SB-06). Equal to the accent here; `panel` lifts it to 4.5:1.
    pub accent_text: Color,
    pub hairline: Color,
    pub hairline_soft: Color,
    /// Panel-surface-derived guide stroke (tree and inline outline guides) guaranteed visible
    /// over `p.side` and `c.shelf` in every light and dark theme (fixes 1.01–1.02:1 light guides).
    pub guide: Color,
    /// Active-branch guide stroke tinted with the theme accent and readable over `p.side`.
    pub guide_active: Color,
    pub selection: Color,
    pub chip_fill: Color,
    pub chip_edge: Color,
    pub green: Color,
    pub red: Color,
    pub yellow: Color,
    pub blue: Color,
    pub magenta: Color,
    pub cyan: Color,
    pub orange: Color,
    pub link: Color,
    /// List markers, quote marks, task boxes, footnotes and tags in the source (WR-205).
    pub mark: Color,
    /// The paragraph focus fade in the source (WR-201).
    pub editor_ghost: Color,
    pub code_text: Color,
    pub code_bg: Color,
    /// Code's own dim and faint, a little stronger than the page's (PAGE-51).
    pub code_dim: Color,
    pub code_faint: Color,
    pub find: Color,
    pub find_current: Color,
    pub find_current_text: Color,
}

impl Roles {
    /// `c` flattened over the page. Rune draws a border over the box's own fill, where Qt draws
    /// it beside the fill, over what is behind; a filled box on the page gets omarky's border
    /// pixels from its border colour flattened so.
    pub fn on_page(&self, c: Color) -> Color {
        mix(self.bg, Color { a: 1.0, ..c }, c.a)
    }

    /// `fg`, adjusted in OKLab lightness toward white on a dark surface or black on a light one
    /// only when needed so it reaches at least `min` WCAG contrast against `bg` while preserving
    /// OKLab hue and maximizing vivid sRGB chroma (`CONTRAST4`, `P-MD-08`).
    pub fn readable_on(fg: Color, bg: Color, min: f32) -> Color {
        if contrast(fg, bg) >= min {
            return fg;
        }
        let [l0, a0, b0] = linear_to_oklab(fg);
        let l0 = l0.clamp(0.0, 1.0);
        let bg_lum = bg.luminance();
        let lighter = contrast(Color::WHITE, bg) > contrast(Color::BLACK, bg);
        if lighter {
            let mut lo = l0;
            let mut hi = 1.0f32;
            for _ in 0..18 {
                let mid = (lo + hi) * 0.5;
                let cand = oklab_gamut_clip(mid, a0, b0, fg.a);
                if cand.luminance() >= bg_lum && contrast(cand, bg) >= min {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            oklab_gamut_clip(hi, a0, b0, fg.a)
        } else {
            let mut lo = 0.0f32;
            let mut hi = l0;
            for _ in 0..18 {
                let mid = (lo + hi) * 0.5;
                let cand = oklab_gamut_clip(mid, a0, b0, fg.a);
                if cand.luminance() <= bg_lum && contrast(cand, bg) >= min {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            oklab_gamut_clip(lo, a0, b0, fg.a)
        }
    }

    /// `self.dim`, nudged toward `self.text` only when needed so small markers on the page
    /// or code panel (ordered-list numerals, language badges, unresolved wiki links) reach
    /// WCAG AA with anti-aliasing headroom (`>= 5.4:1` nominal so 10 pt 1× glyphs rasterize >= 4.5:1).
    pub fn readable_dim(&self) -> Color {
        let fills = [self.bg, self.panel];
        let mut out = self.dim;
        let mut t = 0.0;
        while fills.iter().any(|&f| contrast(out, f) < 5.4) && t < 1.0 {
            t += 0.02;
            out = mix(self.dim, self.text, t);
        }
        out
    }

    /// Page link ink (`self.link`) lifted only when needed to reach `>= 6.8:1` on `self.bg` so
    /// resolved wikilinks and web links rasterize >= 4.5:1 even at 3× zoom-out and 1× DPI while
    /// keeping Ink's native accent untouched (`CONTRAST4`, `RASTERCR`).
    pub fn readable_link(&self) -> Color {
        Self::readable_on(self.link, self.bg, 6.8)
    }

    /// Error / "No matches" ink (`self.red`) lifted only when needed to reach `>= 5.0:1` on
    /// `self.bg` across every theme, keeping Find zero-match labels and error notices WCAG AA on
    /// floating popups (`RASTERCR`).
    pub fn readable_err(&self) -> Color {
        Self::readable_on(self.red, self.bg, 5.0)
    }

    /// Diff addition total ink (`self.green`) lifted only when needed to reach `>= 4.8:1` on
    /// `self.panel` across every theme so 8-bit quantization clears >= 4.60:1 (`CONTRAST4`, `RASTERCR`).
    pub fn readable_green(&self) -> Color {
        Self::readable_on(self.green, self.panel, 4.8)
    }

    /// Diff deletion total ink (`self.red`) lifted only when needed to reach `>= 4.8:1` on
    /// `self.panel` across every theme so 8-bit quantization clears >= 4.60:1 (`CONTRAST4`, `RASTERCR`).
    pub fn readable_red(&self) -> Color {
        Self::readable_on(self.red, self.panel, 4.8)
    }

    pub fn new(p: &Pal) -> Roles {
        thread_local! {
            static CACHE: std::cell::RefCell<Vec<(Pal, Roles)>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        CACHE.with(|c| {
            let mut cache = c.borrow_mut();
            if let Some((_, r)) = cache.iter().find(|(k, _)| k == p) {
                return *r;
            }
            let r = Self::compute_new(p);
            if cache.len() >= 8 {
                cache.remove(0);
            }
            cache.push((*p, r));
            r
        })
    }

    fn compute_new(p: &Pal) -> Roles {
        if crate::theme::wireframe() {
            return Self::wireframe();
        }
        let (fg, bg, accent, dark, n) = (p.ink, p.bg, p.acc, p.dark, p.named);
        let ld = |light: f32, dark_v: f32| if dark { dark_v } else { light };
        let flat = |c: Color, a: f32| mix(bg, c, a);
        let named = |c: Option<Color>| c.unwrap_or(accent);
        let blue = named(n.blue);
        let sunken = (if dark { Color::BLACK } else { fg }).alpha(ld(0.035, 0.22));
        Roles {
            bg,
            accent,
            text: fg,
            strong: n.strong.unwrap_or(fg),
            dim: mix(fg, bg, 0.34),
            faint: mix(fg, bg, 0.58),
            ghost: mix(fg, bg, 0.8),
            raised: fg.alpha(ld(0.045, 0.04)),
            panel: n.panel.unwrap_or_else(|| darker(bg, ld(1.04, 1.2))),
            card: fg.alpha(0.035),
            wash: fg.alpha(ld(0.025, 0.02)),
            hover: fg.alpha(0.06),
            shelf: mix(p.side, Color { a: 1.0, ..sunken }, sunken.a),
            selected: fg.alpha(0.1),
            accent_text: accent,
            hairline: fg.alpha(ld(0.14, 0.12)),
            hairline_soft: fg.alpha(ld(0.09, 0.075)),
            guide: fg.alpha(ld(0.18, 0.14)),
            guide_active: accent,
            selection: accent.alpha(ld(0.22, 0.3)),
            chip_fill: fg.alpha(ld(0.07, 0.085)),
            chip_edge: fg.alpha(ld(0.07, 0.06)),
            green: named(n.green),
            red: n.red.unwrap_or(p.err),
            yellow: named(n.yellow),
            blue,
            magenta: named(n.magenta),
            cyan: named(n.cyan),
            orange: n.orange.unwrap_or(p.err),
            link: if reads_as_text(accent, fg) { blue } else { accent },
            mark: mix(accent, bg, 0.15),
            editor_ghost: mix(fg, bg, 0.72),
            code_text: mix(fg, accent, 0.12),
            code_bg: flat(fg, ld(0.07, 0.085)),
            code_dim: mix(fg, bg, 0.3),
            code_faint: mix(fg, bg, 0.52),
            find: flat(accent, ld(0.22, 0.3)),
            find_current: accent,
            find_current_text: bg,
        }
    }

    /// The side panels' roles. Their text is small, so dim and faint move toward the text
    /// until they read on every fill a panel sits on: the window, the sidebar and the outline's
    /// wash. Faint reaches 4.5:1 (WCAG AA), and dim, the rows, has 1.4 times faint's contrast on
    /// each fill (`PANEL_STEP`), so rows and hints read as two levels. Where the theme's text leaves no room
    /// for that step and one more above it (Catppuccin Latte, Rosé Pine Dawn), the text first
    /// moves toward black or white. The panels have no fainter level: ghost is faint, so the
    /// title bar's "/" reads at 4.5:1 too.
    pub fn panel(p: &Pal) -> Roles {
        thread_local! {
            static CACHE: std::cell::RefCell<Vec<(Pal, Roles)>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        CACHE.with(|c| {
            let mut cache = c.borrow_mut();
            if let Some((_, r)) = cache.iter().find(|(k, _)| k == p) {
                return *r;
            }
            let r = Self::compute_panel(p);
            if cache.len() >= 8 {
                cache.remove(0);
            }
            cache.push((*p, r));
            r
        })
    }

    fn compute_panel(p: &Pal) -> Roles {
        if crate::theme::wireframe() {
            return Self::wireframe();
        }
        let mut r = Roles::new(p);
        // The sidebar's four surface steps (shelf, panel, hover, selected) stay clearly apart in
        // every theme so only the active tab or filled result reads as filled (SB-02, SB-03) while
        // hover remains perceptibly legible (>= 1.13:1 on every light and dark theme).
        r.shelf = if p.dark { mix(p.side, Color::BLACK, 0.32) } else { mix(p.side, p.ink, 0.045) };
        let over = |under: Color, a: f32| mix(under, p.ink, a);
        let mut hov_a = if p.dark { 0.072 } else { 0.068 };
        while (contrast(over(p.side, hov_a), p.side) < 1.13 || contrast(over(r.shelf, hov_a), r.shelf) < 1.13) && hov_a < 0.14 {
            hov_a += 0.006;
        }
        r.hover = p.ink.alpha(hov_a);
        r.selected = p.ink.alpha((hov_a * 2.25).max(if p.dark { 0.15 } else { 0.135 }).min(0.24));
        // Derive panel structural hairlines and tree/outline guides directly from `p.side` so light
        // themes never inherit `p.line` (which can measure 1.01–1.02:1 against `p.side`).
        let panel_stroke = |min_cr: f32, base_t: f32| {
            let mut t = base_t;
            let mut out = mix(p.side, p.ink, t);
            while (contrast(out, p.side) < min_cr || contrast(out, r.shelf) < min_cr * 0.92) && t < 0.6 {
                t += 0.015;
                out = mix(p.side, p.ink, t);
            }
            out
        };
        r.hairline = panel_stroke(if p.dark { 1.32 } else { 1.28 }, if p.dark { 0.11 } else { 0.12 });
        r.hairline_soft = panel_stroke(if p.dark { 1.20 } else { 1.18 }, if p.dark { 0.08 } else { 0.085 });
        r.guide = panel_stroke(if p.dark { 1.55 } else { 1.52 }, if p.dark { 0.16 } else { 0.18 });
        r.guide_active = r.accent;
        let fills = r.panel_fills(p);
        let lift = |c: Color, toward: Color, min: &dyn Fn(Color) -> f32| {
            let mut out = c;
            let mut t = 0.0;
            while fills.iter().any(|f| contrast(out, *f) < min(*f)) && t < 1.0 {
                t += 0.02;
                out = mix(c, toward, t);
            }
            out
        };
        let extreme = if p.dark { Color::WHITE } else { Color::BLACK };
        r.faint = lift(r.faint, r.text, &|_| PANEL_FAINT);
        r.faint = lift(r.faint, extreme, &|_| PANEL_FAINT);
        r.ghost = r.faint;
        let faint = r.faint;
        r.text = lift(r.text, extreme, &|f| contrast(faint, f) * PANEL_STEP * PANEL_TEXT);
        r.dim = lift(r.dim, r.text, &|f| contrast(faint, f) * PANEL_STEP);
        let dim = r.dim;
        r.text = lift(r.text, extreme, &|f| contrast(dim, f) * PANEL_TEXT);
        r.accent_text = lift(r.accent, r.text, &|_| PANEL_FAINT);
        r
    }

    fn wireframe() -> Roles {
        Roles {
            bg: Color::WHITE,
            accent: Color::BLACK,
            text: Color::BLACK,
            strong: Color::BLACK,
            dim: Color::BLACK,
            faint: Color::BLACK,
            ghost: Color::BLACK,
            raised: Color::WHITE,
            panel: Color::WHITE,
            card: Color::WHITE,
            wash: Color::TRANSPARENT,
            hover: Color::TRANSPARENT,
            shelf: Color::WHITE,
            selected: Color::TRANSPARENT,
            accent_text: Color::BLACK,
            hairline: Color::BLACK,
            hairline_soft: Color::BLACK,
            guide: Color::BLACK,
            guide_active: Color::BLACK,
            selection: Color::TRANSPARENT,
            chip_fill: Color::WHITE,
            chip_edge: Color::BLACK,
            green: Color::BLACK,
            red: Color::BLACK,
            yellow: Color::BLACK,
            blue: Color::BLACK,
            magenta: Color::BLACK,
            cyan: Color::BLACK,
            orange: Color::BLACK,
            link: Color::BLACK,
            mark: Color::BLACK,
            editor_ghost: Color::BLACK,
            code_text: Color::BLACK,
            code_bg: Color::WHITE,
            code_dim: Color::BLACK,
            code_faint: Color::BLACK,
            find: Color::WHITE,
            find_current: Color::WHITE,
            find_current_text: Color::BLACK,
        }
    }

    /// Every fill the side panels' text sits on: the window, the sidebar, the outline's wash,
    /// the shelf, and the selected fill on the shelf and on the sidebar.
    pub fn panel_fills(&self, p: &Pal) -> [Color; 6] {
        let over = |under: Color, c: Color| mix(under, Color { a: 1.0, ..c }, c.a);
        [p.bg, p.side, self.on_page(self.wash), self.shelf, over(self.shelf, self.selected), over(p.side, self.selected)]
    }

    /// The colour and face of one highlighter style (PAGE-50).
    pub fn code(&self, s: Style) -> Ink {
        use Style::*;
        let plain = |color| Ink { color, italic: false, bold: false, underline: false };
        match s {
            Normal | Variable => plain(self.text),
            Keyword | ControlFlow | Import => plain(self.magenta),
            Function | Extension | Information => plain(self.blue),
            String | VerbatimString => plain(self.green),
            SpecialString | BuiltIn | Others => plain(self.cyan),
            DecVal | BaseN | Float | Constant | Char | SpecialChar | Preprocessor => plain(self.orange),
            DataType | Attribute | Warning => plain(self.yellow),
            Operator | Annotation => plain(self.code_dim),
            Comment | Documentation => Ink { italic: true, ..plain(self.code_faint) },
            CommentVar => Ink { italic: true, ..plain(self.code_dim) },
            RegionMarker => plain(self.code_faint),
            Alert => Ink { bold: true, ..plain(self.red) },
            Error => Ink { underline: true, ..plain(self.red) },
        }
    }
}

/// The highlighter's style names, as KSyntaxHighlighting, which omarky uses, calls them. The
/// highlighter Tarn picks maps its own token kinds onto these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(dead_code)]
pub enum Style {
    Normal,
    Keyword,
    Function,
    Variable,
    ControlFlow,
    Operator,
    BuiltIn,
    Extension,
    Preprocessor,
    Attribute,
    Char,
    SpecialChar,
    String,
    VerbatimString,
    SpecialString,
    Import,
    DataType,
    DecVal,
    BaseN,
    Float,
    Constant,
    Comment,
    Documentation,
    Annotation,
    CommentVar,
    RegionMarker,
    Information,
    Warning,
    Alert,
    Error,
    Others,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    pub color: Color,
    pub italic: bool,
    pub bold: bool,
    pub underline: bool,
}

/// APCA-W3 (0.0.98G-4g) estimated screen luminance `Y` from an sRGB-encoded `Color`.
fn apca_y(c: Color) -> f32 {
    let [r, g, b] = enc(c);
    let mut y = 0.2126729 * r.clamp(0.0, 1.0).powf(2.4)
        + 0.7151522 * g.clamp(0.0, 1.0).powf(2.4)
        + 0.0721750 * b.clamp(0.0, 1.0).powf(2.4);
    if y < 0.022 {
        y += (0.022 - y).powf(1.414);
    }
    y
}

/// Signed APCA-W3 (0.0.98G-4g) Lightness Contrast (`Lc`): positive for dark text on a light
/// background, negative for light text on a dark background (range roughly `-108..+106`).
pub fn apca_lc(text: Color, bg: Color) -> f32 {
    let yt = apca_y(text);
    let yb = apca_y(bg);
    if (yb - yt).abs() < 0.0005 {
        return 0.0;
    }
    if yb > yt {
        let sapc = (yb.powf(0.56) - yt.powf(0.57)) * 1.14;
        if sapc < 0.1 { 0.0 } else { (sapc - 0.027) * 100.0 }
    } else {
        let sapc = (yb.powf(0.65) - yt.powf(0.62)) * 1.14;
        if sapc > -0.1 { 0.0 } else { (sapc + 0.027) * 100.0 }
    }
}

/// Bisects `mix(src, end, t)` until `|apca_lc(c, bg)|` reaches `target_lc`.
fn apca_reach(src: Color, end: Color, bg: Color, target_lc: f32, higher: bool) -> Color {
    let cur = apca_lc(src, bg).abs();
    if (higher && cur >= target_lc) || (!higher && cur <= target_lc) {
        return src;
    }
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..20 {
        let mid = 0.5 * (lo + hi);
        let v = apca_lc(mix(src, end, mid), bg).abs();
        if (higher && v < target_lc) || (!higher && v > target_lc) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    mix(src, end, if higher { hi } else { lo })
}

/// Polarity-aware APCA-W3 `(body_text, heading_strong)` pair for Preview prose (`Default` and
/// `Typeset`). Keeps headings at `>= Lc 93` (dark) / `>= Lc 96` (light) and places body prose
/// inside APCA's fluent long-form band (`75..78` dark / `76..80` light for Default's uniform
/// strokes; `82..88` dark / `84..90` light for Typeset's finer Latin Modern serif stems) so both
/// views match optically and never fall below `Lc 75` or exceed `Lc 90` on any theme.
pub fn preview_prose_pair(text: Color, strong: Color, bg: Color, typeset: bool) -> (Color, Color) {
    let dark = bg.luminance() < 0.25;
    let extreme = if dark { Color::WHITE } else { Color::BLACK };
    let head_min = if dark { 93.0 } else { 96.0 };
    let (step, body_min, body_max) = match (typeset, dark) {
        (false, true) => (18.0, 75.0, 78.0),
        (false, false) => (18.0, 76.0, 80.0),
        (true, true) => (10.0, 82.0, 88.0),
        (true, false) => (10.0, 84.0, 90.0),
    };

    let heading = apca_reach(strong, extreme, bg, head_min, true);
    let h_lc = apca_lc(heading, bg).abs();
    let target_body = (h_lc - step).clamp(body_min, body_max);
    let mut body = apca_reach(text, bg, bg, target_body, false);
    if apca_lc(body, bg).abs() < body_min {
        body = apca_reach(text, extreme, bg, body_min, true);
    }
    (body, heading)
}
