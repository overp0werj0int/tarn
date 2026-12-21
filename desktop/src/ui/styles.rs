//! The chrome's text styles (PAGE-09). All UI chrome, Kanban (Board mode), and Map mode share
//! Linear's typography tokens:
//!
//! - Primary UI and heading typeface: `Inter Variable` (`theme::SANS`), with OpenType features
//!   `'cv01' 1, 'ss03' 1, 'zero' 1` (`INTER_FEATURES`, plus `'tnum' 1` via `INTER_FEATURES_TNUM`
//!   for tabular figures such as counts and badges), optical weights `300`, `400`, `510`, `590`
//!   (`weight`), size scale `10..72` (`scale`), and size-banded tracking (`inter_tracking`).
//! - UI monospace typeface (`ui_mono_family`): `Berkeley Mono` when installed locally, falling
//!   back to bundled `JetBrains Mono` (`theme::UI_MONO_FALLBACK`), weight `400`, sizes `12`
//!   (`scale::MONO_SM`) and `14` (`scale::MONO_MD`), line height `1.40–1.71` (`mono_line` =
//!   `1.45×`), tracking `-0.013em` (`mono_tracking`), and OpenType features `'cv01' 1, 'ss03' 1`
//!   (`MONO_FEATURES`, plus `'liga' 0, 'clig' 0, 'calt' 0` via `MONO_CODE_FEATURES` for code
//!   blocks/diffs/inline code). Used for keycaps (`keys`), literal metadata (`literal`), zoom HUD,
//!   and code in Map and Board modes.
//! - The panel family, the settings file's `panel_font` (SB-07): `Inter Variable` by default, or
//!   fontconfig's `monospace` when set to `mono` (decision 0008). Used for navigation (side panels,
//!   menus) and tooltips.
//!
//! Every chrome text takes one of the styles below, and `ui_builders_take_chrome_styles` keeps
//! any other family out of `ui/`. The note's own type (Preview and Source editor) is not chrome:
//! the page has its own looks in `preview/`, and `note` names the rest.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::{Color, El, Family, TextStyle, text};

use crate::roles::Roles;
use crate::theme::{Pal, SANS, normal_lh, px};

/// OpenType features for Inter Variable across UI chrome, Map, and Board.
pub const INTER_FEATURES: &str = "'cv01' 1, 'ss03' 1, 'zero' 1";

/// OpenType features for Inter Variable with tabular numerals (counts, badges).
pub const INTER_FEATURES_TNUM: &str = "'cv01' 1, 'ss03' 1, 'zero' 1, 'tnum' 1";

/// OpenType features for Inter Variable tabular UI counts without a slashed zero.
pub const INTER_FEATURES_COUNT: &str = "'cv01' 1, 'ss03' 1, 'tnum' 1";

/// OpenType features for Linear's monospace token (`Berkeley Mono` / `JetBrains Mono`).
pub const MONO_FEATURES: &str = "'cv01' 1, 'ss03' 1";

/// OpenType features for monospaced code blocks, diffs, and inline code (disables ligatures).
pub const MONO_CODE_FEATURES: &str = "'cv01' 1, 'ss03' 1, 'liga' 0, 'clig' 0, 'calt' 0";

/// OpenType features for monospaced code line numbers (no ligatures + tabular numerals).
pub const MONO_CODE_TNUM: &str = "'cv01' 1, 'ss03' 1, 'tnum' 1, 'liga' 0, 'clig' 0, 'calt' 0";

/// Linear's monospace letter-spacing in `em`.
pub const MONO_TRACKING_EM: f32 = -0.013;

/// Linear's monospace letter-spacing at `size` in logical points.
pub fn mono_tracking(size: f32) -> f32 {
    MONO_TRACKING_EM * size
}

/// Linear's Inter Variable optical weight scale.
#[allow(dead_code)]
pub mod weight {
    pub const LIGHT: f32 = 300.0;
    pub const REGULAR: f32 = 400.0;
    pub const MEDIUM: f32 = 510.0;
    pub const SEMIBOLD: f32 = 590.0;
}

/// Linear's Inter Variable letter-spacing curve, converted from `em` to logical points:
/// - `-0.022em` at `48–72px` (`size >= 48.0`)
/// - `-0.012em` at `20–32px` (`20.0..48.0`)
/// - `-0.011em` at `15px`
/// - `-0.010em` at `13–17px` (other than `15px`)
/// - `0.0` below `13px`
pub fn inter_tracking(size: f32) -> f32 {
    let em = if size >= 48.0 {
        -0.022
    } else if size >= 20.0 {
        -0.012
    } else if (size - 15.0).abs() < 0.5 {
        -0.011
    } else if size >= 13.0 {
        -0.010
    } else {
        0.0
    };
    em * size
}

/// Whether the panel family is the system's monospace, set once from the settings file.
static MONO: AtomicBool = AtomicBool::new(false);

/// Sets the panel family from the settings file's `panel_font`. Any value but `mono` is
/// Inter Variable, the default.
pub fn set_panel_font(id: &str) {
    MONO.store(id == "mono", Ordering::Relaxed);
}

/// The panel family: the settings file's choice (`set_panel_font`).
pub fn panel_family() -> Family {
    panel_family_of(if MONO.load(Ordering::Relaxed) { "mono" } else { "inter" })
}

/// The panel family for a `panel_font` value: `mono` is the system's monospace, any other
/// value (including older `"quattro"` settings) maps to `Inter Variable`.
pub fn panel_family_of(id: &str) -> Family {
    if id == "mono" { system_mono() } else { SANS }
}

/// The family fontconfig's `monospace` resolves to (JetBrains Mono on Omarchy), read once, as
/// omarky reads it. Named rather than `Family::SystemMono`, which loads only the regular face.
fn system_mono() -> Family {
    static F: OnceLock<&'static str> = OnceLock::new();
    Family::Named(F.get_or_init(|| {
        std::process::Command::new("fc-match")
            .args(["-f", "%{family[0]}", "monospace"])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map_or("IBM Plex Mono", |s| Box::leak(s.into_boxed_str()))
    }))
}

/// The panel family's line as Qt sets it for JetBrains Mono: ascent 1.02 em and descent 0.3 em,
/// each rounded.
pub fn panel_line(size: f32) -> f32 {
    px(1.02 * size) + px(0.3 * size)
}

/// Inter Variable with Linear's optical tracking and OpenType features at an explicit line height.
pub fn ui(size: f32, weight: f32, lh: f32) -> TextStyle {
    TextStyle::new(size, weight)
        .family(SANS)
        .lh(lh)
        .tracking(inter_tracking(size))
        .features(INTER_FEATURES)
}

fn panel(size: f32, weight: f32) -> TextStyle {
    let family = panel_family();
    if family == SANS {
        ui(size, weight, panel_line(size))
    } else {
        TextStyle::new(size, weight).family(family).lh(panel_line(size))
    }
}

/// Navigation text: the side panels' rows, captions and footers, and the menus.
pub fn nav(size: f32, bold: bool) -> TextStyle {
    panel(size, if bold { weight::SEMIBOLD } else { weight::REGULAR })
}

/// Navigation text at Linear medium weight (`510`): a folder's name in the tree (SB-55, `TYPOPOLISH`).
pub fn medium(size: f32) -> TextStyle {
    panel(size, weight::MEDIUM)
}

/// The UI monospace typeface: `Berkeley Mono` when installed locally, else bundled `JetBrains Mono`.
pub fn ui_mono_name() -> &'static str {
    static F: OnceLock<&'static str> = OnceLock::new();
    F.get_or_init(|| {
        let matched = std::process::Command::new("fc-match")
            .args(["-f", "%{family[0]}", "Berkeley Mono"])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("Berkeley Mono"));
        if matched { "Berkeley Mono" } else { "JetBrains Mono" }
    })
}

/// The UI monospace `Family` (`Berkeley Mono` if installed locally, else bundled `JetBrains Mono`).
pub fn ui_mono_family() -> Family {
    Family::Named(ui_mono_name())
}

/// Default line height for UI monospace (`1.45×`, centered inside Linear's `1.40–1.71` band).
pub fn mono_line(size: f32) -> f32 {
    px(size * 1.45)
}

/// UI monospace (`Berkeley Mono` / `JetBrains Mono`) at weight `400`, `-0.013em` tracking, and
/// `'cv01' 1, 'ss03' 1`.
pub fn mono(size: f32, lh: f32) -> TextStyle {
    mono_weight(size, weight::REGULAR, lh)
}

/// UI monospace (`Berkeley Mono` / `JetBrains Mono`) at an explicit optical weight, `-0.013em`
/// tracking, and `'cv01' 1, 'ss03' 1`.
pub fn mono_weight(size: f32, weight: f32, lh: f32) -> TextStyle {
    TextStyle::new(size, weight)
        .family(ui_mono_family())
        .lh(lh)
        .tracking(mono_tracking(size))
        .features(MONO_FEATURES)
}

/// Radial board display typeface (`Space Grotesk`, bundled in `assets/fonts/SpaceGrotesk-VF.ttf`).
pub fn radial_display(size: f32, weight: f32, lh: f32) -> TextStyle {
    TextStyle::new(size, weight)
        .family(Family::Named("Space Grotesk"))
        .lh(lh)
}

/// Radial board monospace typeface (`IBM Plex Mono`, bundled in `assets/fonts/IBMPlexMono-*.ttf`).
pub fn radial_mono(size: f32, weight: f32, lh: f32) -> TextStyle {
    TextStyle::new(size, weight)
        .family(Family::Named("IBM Plex Mono"))
        .lh(lh)
}

/// UI monospace for code blocks, diffs, and inline code (disables ligatures so operators like `->`
/// stay literal).
pub fn mono_code(size: f32, lh: f32) -> TextStyle {
    mono(size, lh).features(MONO_CODE_FEATURES)
}

/// A keycap character (`Inter Variable` Medium — symmetric cap-height metrics where
/// `asc - cap == desc = 0.2412 em` so uppercase letters and digits sit dead-centered vertically
/// inside square keycaps alongside the normalized geometric keycap symbols).
pub fn keys(size: f32) -> TextStyle {
    ui(size, weight::REGULAR, px(size * 1.3))
}

/// A tooltip's text: its plain action name on one line in the panel family.
pub fn tooltip() -> TextStyle {
    panel(scale::SMALL, weight::REGULAR)
}

/// A literal value: a path, an address, a token, a name the program reads, configuration.
pub fn literal(size: f32) -> TextStyle {
    mono(size, mono_line(size))
}

/// Inter Variable with CSS `line-height: normal`, Linear tracking, and OpenType features.
pub fn sans(size: f32, weight: f32) -> TextStyle {
    ui(size, weight, normal_lh(SANS, size))
}

/// Canvas node text style for Excalidraw-style font selection (`Hand` / Excalifont, `Sans`, `Serif`, `Mono`).
pub fn canvas_text(font: crate::canvas_app::CanvasFont, size: f32, wt: f32) -> TextStyle {
    match font {
        crate::canvas_app::CanvasFont::Hand => {
            TextStyle::new(size, wt).family(crate::theme::EXCALIFONT).lh((size * 1.25).round())
        }
        crate::canvas_app::CanvasFont::Sans => sans(size, wt),
        crate::canvas_app::CanvasFont::Serif => {
            TextStyle::new(size, wt).family(crate::theme::SERIF).lh(normal_lh(crate::theme::SERIF, size))
        }
        crate::canvas_app::CanvasFont::Mono => mono_weight(size, wt, mono_line(size)),
    }
}

/// A popup's message (RD-98): the toast, its Undo and the notice. Menus are navigation and
/// take `nav`; a tooltip names a key and takes `tooltip`; a key name inside a popup takes `keys`.
pub fn popup() -> TextStyle {
    body()
}

/// Every caption's size, in both families: omarky's caption size.
pub const CAPTION: f32 = scale::CAPTION;

/// Linear's 14-step Inter Variable type scale (`10..72` px) plus UI monospace sizes (`12`, `14`).
#[allow(dead_code)]
pub mod scale {
    pub const CAPTION: f32 = 10.0;
    pub const SMALL: f32 = 11.0;
    pub const CONTROL: f32 = 12.0;
    pub const MONO_SM: f32 = 12.0;
    pub const BODY: f32 = 13.0;
    pub const ROW_TITLE: f32 = 14.0;
    pub const MONO_MD: f32 = 14.0;
    pub const PALETTE_INPUT: f32 = 15.0;
    pub const SUBHEADING: f32 = 16.0;
    pub const TITLE: f32 = 17.0;
    pub const HEADING_SM: f32 = 20.0;
    pub const HEADING_MD: f32 = 24.0;
    pub const HEADING_LG: f32 = 32.0;
    pub const DISPLAY_SM: f32 = 48.0;
    pub const DISPLAY_MD: f32 = 64.0;
    pub const DISPLAY_LG: f32 = 72.0;
}

/// Dialog and section heading (17 pt semibold Inter Variable).
pub fn title() -> TextStyle {
    sans(scale::TITLE, weight::SEMIBOLD)
}

/// Settings row title and command palette row label (14 pt medium Inter Variable).
pub fn row_title() -> TextStyle {
    sans(scale::ROW_TITLE, weight::MEDIUM)
}

/// Dialog body text and toast/notice popup text (13 pt regular Inter Variable).
pub fn body() -> TextStyle {
    sans(scale::BODY, weight::REGULAR)
}

/// Single-line text field content (13 pt regular Inter Variable).
pub fn field() -> TextStyle {
    sans(scale::BODY, weight::REGULAR)
}

/// Command palette search input (15 pt regular Inter Variable).
pub fn palette_input() -> TextStyle {
    sans(scale::PALETTE_INPUT, weight::REGULAR)
}

/// Controls and buttons (12 pt regular or medium Inter Variable).
pub fn control() -> TextStyle {
    sans(scale::CONTROL, weight::REGULAR)
}

pub fn control_medium() -> TextStyle {
    sans(scale::CONTROL, weight::MEDIUM)
}

/// Secondary descriptions under row titles and dialog headings (12 pt at 1.45 leading).
pub fn desc() -> TextStyle {
    sans(scale::CONTROL, weight::REGULAR).lh(scale::CONTROL * 1.45)
}

/// Small UI labels, hints, badges and secondary metadata (11 pt regular Inter Variable).
pub fn small() -> TextStyle {
    sans(scale::SMALL, weight::REGULAR)
}

/// Editorial Latin Modern Roman Caps style for Preview `Typeset` tags and colophon labels.
pub fn typeset_caps(size: f32) -> TextStyle {
    TextStyle::new(size, weight::REGULAR)
        .family(crate::theme::LATIN_MODERN_CAPS)
        .lh(crate::page::line(size, 1.35))
        .tracking(0.6)
}

/// Editorial Latin Modern Roman Italic style for Preview `Typeset` inline metadata actions.
pub fn typeset_italic(size: f32) -> TextStyle {
    TextStyle::new(size, weight::REGULAR)
        .family(crate::theme::LATIN_MODERN)
        .italic()
        .lh(crate::page::line(size, 1.35))
}

/// Enables tabular numerals (`INTER_FEATURES_TNUM`) on a chrome text style so changing counts
/// never shift horizontally.
pub fn tabular(style: TextStyle) -> TextStyle {
    style.features(INTER_FEATURES_TNUM)
}

/// Readable error text colour on `p.bg` (`>= 5.0:1` across every theme, LK-09).
pub fn error_ink(p: &Pal) -> Color {
    Roles::new(p).readable_err()
}

/// A caption's capitals: semibold, 1 px apart, at `CAPTION`, in the panel family in navigation
/// (`nav`) and in Inter Variable elsewhere, with no colour. The panel tabs take it with their
/// own colours; a section label takes `caption`.
pub fn caps(t: &str, nav_: bool) -> El {
    let style = if nav_ { nav(CAPTION, true) } else { sans(CAPTION, weight::SEMIBOLD) };
    text(t.to_uppercase()).font(style.tracking(1.0))
}

/// A section label (C15, HC): `caps` in the caption ink. Every section label takes it.
pub fn caption(t: &str, nav_: bool, p: &Pal) -> El {
    caps(t, nav_).color(caption_ink(p))
}

/// The ink of every section label: the side panels' faint, which reaches 4.5:1 on the window,
/// the sidebar and the outline's wash, the fills every panel and dialog sits on.
pub fn caption_ink(p: &Pal) -> Color {
    Roles::panel(p).faint
}

/// The ink of text field placeholders across panels, bars and dialogs: reaches 4.5:1 on the
/// window, sidebar and card surfaces in every theme.
pub fn placeholder_ink(p: &Pal) -> Color {
    Roles::panel(p).faint
}

/// The note's own type in `family`, not chrome: the editor's field and Settings' font samples.
pub fn note(family: Family, size: f32, lh: f32) -> TextStyle {
    TextStyle::new(size, 400.0).family(family).lh(lh)
}

/// Whether every ASCII character of `family` is exactly 0.6 em wide, so `components::label` can
/// give a run its CSS width.
pub fn fixed_advance(family: Family) -> bool {
    matches!(family, Family::Named("IBM Plex Mono" | "Courier Prime" | "Spline Sans Mono" | "JetBrains Mono" | "Berkeley Mono"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SB-07: the panel family is the settings file's `panel_font`, Inter Variable by default and
    /// the system's monospace for `mono`; older `"quattro"` or missing values seamlessly map to
    /// Inter Variable.
    #[test]
    fn the_panel_font_is_a_setting() {
        assert_eq!(crate::store::Settings::default().panel_font, "inter");
        assert_eq!(panel_family_of("inter"), SANS);
        assert_eq!(panel_family_of("quattro"), SANS, "older quattro state upgrades to Inter Variable");
        assert_eq!(panel_family_of("anything else"), panel_family_of("inter"), "an unknown value is the default");
        assert_ne!(panel_family_of("mono"), panel_family_of("inter"));
        assert_eq!(panel_family_of("mono"), system_mono());
        let old: crate::store::Settings = serde_json::from_str(r#"{"font":"plex"}"#).unwrap();
        assert_eq!(old.panel_font, "inter", "an older settings file takes the default");
    }

    /// C14: every chrome style uses `Inter Variable`, `ui_mono_family()`, or `panel_family()`
    /// with Linear weights, OpenType features, and tracking.
    #[test]
    fn chrome_styles_use_linear_inter_variable() {
        let ui_mono = ui_mono_family();
        let allowed = [panel_family(), SANS, ui_mono];
        for (name, s) in [
            ("nav", nav(scale::CONTROL, false)),
            ("nav bold", nav(scale::CONTROL, true)),
            ("medium", medium(scale::CONTROL)),
            ("keys", keys(scale::MONO_SM)),
            ("literal", literal(scale::MONO_SM)),
            ("mono", mono(scale::MONO_MD, mono_line(scale::MONO_MD))),
            ("mono_code", mono_code(scale::MONO_SM, mono_line(scale::MONO_SM))),
            ("sans", sans(scale::BODY, weight::REGULAR)),
            ("popup", popup()),
            ("tooltip", tooltip()),
            ("title", title()),
            ("row_title", row_title()),
            ("body", body()),
            ("field", field()),
            ("palette_input", palette_input()),
            ("control", control()),
            ("control_medium", control_medium()),
            ("desc", desc()),
            ("small", small()),
        ] {
            assert!(allowed.contains(&s.family), "{name} is in {:?}, outside chrome families", s.family);
            if s.family == SANS {
                assert_eq!(s.features, INTER_FEATURES, "{name} must carry Inter Variable features");
                assert!((s.tracking - inter_tracking(s.size)).abs() < 1e-4, "{name} tracking mismatch");
            } else if s.family == ui_mono {
                assert_eq!(s.weight, weight::REGULAR, "{name} must use mono weight 400");
                assert!((s.tracking - mono_tracking(s.size)).abs() < 1e-4, "{name} mono tracking mismatch");
                assert!(s.features == MONO_FEATURES || s.features == MONO_CODE_FEATURES, "{name} unexpected mono features: {}", s.features);
            }
        }
        assert_eq!(SANS, Family::Named("Inter Variable"));
        assert!(matches!(ui_mono_name(), "Berkeley Mono" | "JetBrains Mono"));
        assert_eq!(ui_mono_family(), Family::Named(ui_mono_name()));
        assert_eq!(crate::theme::UI_MONO_FALLBACK, Family::Named("JetBrains Mono"));
        assert!(fixed_advance(Family::Named("JetBrains Mono")));
        assert!(fixed_advance(Family::Named("Berkeley Mono")));
        assert_eq!(keys(scale::CAPTION).family, SANS, "keycaps use Inter Variable Regular matching geometric icon strokes");
        assert_eq!(keys(scale::CAPTION).weight, weight::REGULAR);
        assert_eq!(literal(scale::MONO_SM).family, ui_mono, "literals take Linear UI monospace");
        assert_eq!(tooltip().family, panel_family(), "tooltips stay in the panel family (Inter Variable by default)");
        assert_eq!(tooltip().size, scale::SMALL);
        assert_eq!(nav(scale::CONTROL, true).weight, weight::SEMIBOLD);
        assert_eq!(medium(scale::CONTROL).weight, weight::MEDIUM);
        assert_eq!(title().weight, weight::SEMIBOLD);
        assert_eq!(row_title().weight, weight::MEDIUM);
        assert_eq!(control_medium().weight, weight::MEDIUM);
        assert_eq!(tabular(small()).features, INTER_FEATURES_TNUM);
    }

    /// Verifies Linear's Inter Variable and UI monospace tokens (weights, size scale, tracking,
    /// line-height band, OpenType features) and confirms Preview / Source / Code note font tables
    /// remain completely untouched.
    #[test]
    fn linear_typography_tokens_and_note_fonts_preserved() {
        assert_eq!([weight::LIGHT, weight::REGULAR, weight::MEDIUM, weight::SEMIBOLD], [300.0, 400.0, 510.0, 590.0]);
        assert_eq!([scale::MONO_SM, scale::MONO_MD], [12.0, 14.0]);
        assert_eq!(
            [
                scale::CAPTION,
                scale::SMALL,
                scale::CONTROL,
                scale::BODY,
                scale::ROW_TITLE,
                scale::PALETTE_INPUT,
                scale::SUBHEADING,
                scale::TITLE,
                scale::HEADING_SM,
                scale::HEADING_MD,
                scale::HEADING_LG,
                scale::DISPLAY_SM,
                scale::DISPLAY_MD,
                scale::DISPLAY_LG,
            ],
            [10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 17.0, 20.0, 24.0, 32.0, 48.0, 64.0, 72.0]
        );
        // Exact Linear tracking bands (em * size)
        for sz in [10.0, 11.0, 12.0] {
            assert_eq!(inter_tracking(sz), 0.0, "below 13px tracking must be 0");
        }
        for sz in [13.0, 14.0, 16.0, 17.0] {
            assert!((inter_tracking(sz) - (-0.010 * sz)).abs() < 1e-4, "13-17px (non-15) must be -0.010em at {sz}");
        }
        assert!((inter_tracking(15.0) - (-0.011 * 15.0)).abs() < 1e-4, "15px must be -0.011em");
        for sz in [20.0, 24.0, 32.0] {
            assert!((inter_tracking(sz) - (-0.012 * sz)).abs() < 1e-4, "20-32px must be -0.012em at {sz}");
        }
        for sz in [48.0, 64.0, 72.0] {
            assert!((inter_tracking(sz) - (-0.022 * sz)).abs() < 1e-4, "48-72px must be -0.022em at {sz}");
        }
        // Linear monospace tokens: weight 400, sizes 12 & 14, -0.013em tracking, 1.40-1.71 lh, features
        for sz in [scale::MONO_SM, scale::MONO_MD] {
            let m = mono(sz, mono_line(sz));
            assert_eq!(m.family, ui_mono_family());
            assert_eq!(m.weight, weight::REGULAR);
            assert!((m.tracking - (-0.013 * sz)).abs() < 1e-4, "mono tracking must be -0.013em at {sz}");
            assert_eq!(m.features, MONO_FEATURES);
            let ratio = m.line_height / sz;
            assert!((1.40..=1.71).contains(&ratio), "mono line-height ratio {ratio} outside 1.40..=1.71 at {sz}");

            let mc = mono_code(sz, mono_line(sz));
            assert_eq!(mc.family, ui_mono_family());
            assert_eq!(mc.weight, weight::REGULAR);
            assert!((mc.tracking - (-0.013 * sz)).abs() < 1e-4);
            assert_eq!(mc.features, MONO_CODE_FEATURES);

            assert_eq!(literal(sz), m);
        }
        // Preview & Source editor fonts stay untouched
        assert_eq!(
            crate::theme::PROSE_FONTS.iter().map(|f| (f.id, f.name)).collect::<Vec<_>>(),
            [("quattro", "iA Writer Quattro S"), ("serif", "Newsreader"), ("sans", "Instrument Sans")]
        );
        assert_eq!(
            crate::theme::EDITOR_FONTS.iter().map(|f| f.id).collect::<Vec<_>>(),
            ["quattro", "duospace", "ia-mono", "plex", "courier", "spline"]
        );
        assert_eq!(
            crate::theme::CODE_FONTS.iter().map(|f| f.id).collect::<Vec<_>>(),
            ["ia-mono", "plex", "courier", "spline"]
        );
    }

    /// Map mode tiers and Board card labels use Inter Variable with Linear weights, OpenType
    /// features, and optical tracking, while `Tier::Card` uses Linear's UI monospace (`mono_code`).
    #[test]
    fn map_and_board_use_inter_variable_tokens() {
        use crate::map_app::{self, Tier};
        let mono_fam = Family::Named("iA Writer Mono S");
        for (tier, want_w) in [
            (Tier::Root, weight::SEMIBOLD),
            (Tier::Head1, weight::SEMIBOLD),
            (Tier::Head, weight::SEMIBOLD),
            (Tier::Body, weight::REGULAR),
        ] {
            let st = map_app::style(tier, 14.0, SANS, mono_fam);
            assert_eq!(st.family, SANS, "{tier:?} must use Inter Variable");
            assert_eq!(st.weight, want_w, "{tier:?} weight mismatch");
            assert_eq!(st.features, INTER_FEATURES, "{tier:?} features mismatch");
            assert!((st.tracking - inter_tracking(st.size)).abs() < 1e-4, "{tier:?} tracking mismatch");
        }
        let card_tier = map_app::style(Tier::Card, 14.0, SANS, mono_fam);
        assert_eq!(card_tier.family, ui_mono_family(), "Tier::Card must use Linear UI monospace");
        assert_eq!(card_tier.weight, weight::REGULAR);
        assert_eq!(card_tier.features, MONO_CODE_FEATURES);
        assert!((card_tier.tracking - mono_tracking(card_tier.size)).abs() < 1e-4);

        // Non-UI prose (Preview/legacy callers) still preserves passed mono family untouched
        let preview_card = map_app::style(Tier::Card, 14.0, Family::Named("Newsreader"), mono_fam);
        assert_eq!(preview_card.family, mono_fam);

        let chip = map_app::ui_chip_font(14.0);
        assert_eq!(chip.family, SANS);
        assert_eq!(chip.weight, weight::MEDIUM);
        assert_eq!(chip.features, INTER_FEATURES_TNUM);

        let board_card = crate::ui::board::card_text_style(14.0, Family::Named("Newsreader"));
        assert_eq!(board_card.family, SANS, "Board cards must use Inter Variable regardless of prose setting");
        assert_eq!(board_card.weight, weight::REGULAR);
        assert_eq!(board_card.features, INTER_FEATURES);
        assert!((board_card.tracking - inter_tracking(board_card.size)).abs() < 1e-4);
    }

    /// C14: a builder in `ui/` sets chrome text only through the styles above. The page's own
    /// builders (`preview.rs`, `preview/` and the copy chip) take their families from the page's
    /// look.
    #[test]
    fn ui_builders_take_chrome_styles() {
        let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
        let banned = ["TextStyle::new", ".family(", "Family::", "theme::mono", "theme::sans", "theme::serif", "theme::MONO", "theme::SANS", "theme::SERIF"];
        let mut stack = vec![ui.clone()];
        let mut found = Vec::new();
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                let rel = path.strip_prefix(&ui).unwrap().to_string_lossy().to_string();
                if path.is_dir() {
                    if rel != "preview" {
                        stack.push(path);
                    }
                    continue;
                }
                if ["styles.rs", "preview.rs"].contains(&rel.as_str()) {
                    continue;
                }
                let src = std::fs::read_to_string(&path).unwrap();
                for (i, line) in src.lines().enumerate() {
                    if line.trim_start().starts_with("//") {
                        continue;
                    }
                    for b in banned {
                        if line.contains(b) {
                            found.push(format!("ui/{rel}:{} uses {b}", i + 1));
                        }
                    }
                }
            }
        }
        assert!(found.is_empty(), "chrome text outside ui/styles.rs:\n{}", found.join("\n"));
    }
}
