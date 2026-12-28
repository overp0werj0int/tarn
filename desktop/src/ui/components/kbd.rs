//! Unified `<kbd>` key cap (`Keycap`, `KeycapVariant`, `KeycapGroup`, `SZ-07`, `LK-01`) — ghost
//! (borderless, backgroundless, `0 pt` split gap) by default across Tarn chrome, with an explicit
//! [`KeycapVariant::Surface`] option for framed `20 × 20 pt` rounded-square caps (`radius::INNER`
//! `4 pt`, `0.5 pt panel.hairline` border, `panel.raised` fill, `4 pt` split gap).
//!
//! Typography and icon geometry are matched optically:
//! - Characters render in `Inter Variable` Regular (`10 pt`), whose OS/2 metrics satisfy
//!   `ascent - capHeight == descent == 0.2412 em` and `capHeight = 0.7275 em` (`7.28 pt` ink,
//!   `~0.92 pt` stem stroke), matching the stroke weight and visual density of the geometric
//!   symbol SVGs while centering uppercase glyphs mathematically inside the `20 pt` cap height.
//! - Symbolic keys (`⌃ ⌘ ⌥ ⇧ ⏎ ⇥ ⎋ ␣ ⌫ ⌦ ↑ ↓ ← → ↖ ↘ ⇞ ⇟`) render as uniform-stroke centered
//!   geometric SVGs (`200/256` outer ink span, `0.96 pt` stroke) at `10.24 pt` (`8.00 pt` exact
//!   ink span, `2.00 pt` horizontal ink margin per side inside `KBD_GHOST_SIDE = 12 pt`).

use rune::{Color, El, icon, row, text};

use super::label;
use crate::roles::Roles;
use crate::theme::Pal;
use crate::ui::icons::keycap_icon;
use crate::ui::styles::{self, keys, scale};
use crate::ui::tokens::{border, radius, space};

/// Canonical keycap height (and square side for [`KeycapVariant::Surface`]).
pub const KBD_SIDE: f32 = 20.0;
/// Width of a single-key or symbolic [`KeycapVariant::Ghost`] cap (`12 pt`, matching `12 pt` menu
/// chevrons and giving `4 pt` optical ink spacing between adjacent `0 pt`-gap ghost keycaps).
pub const KBD_GHOST_SIDE: f32 = space::PX_12;
/// `Inter Variable` Regular at `10 pt` -> `7.28 pt` cap-height ink (`~0.92 pt` stroke, matching
/// the `0.96 pt` stroke of the geometric keycap symbols).
pub const KBD_FONT: f32 = scale::CAPTION;
pub const KBD_LH: f32 = 13.0;
/// Geometric keycap icon box (`10.24 * 200/256 = 8.00 pt` ink span, matching `11 pt` cap-height ink).
pub const KBD_ICON: f32 = 10.24;
/// Horizontal gap between split keycaps in a [`KeycapVariant::Ghost`] chord (`0 pt`).
pub const KBD_GHOST_GAP: f32 = 0.0;
/// Horizontal gap between split keycaps in a [`KeycapVariant::Surface`] chord (`4 pt`).
pub const KBD_SPLIT_GAP: f32 = space::PX_4;
/// Horizontal padding for multi-character [`KeycapVariant::Surface`] caps (`F1`, `Right-click`).
pub const KBD_MULTI_PX: f32 = space::PX_4;
/// Horizontal padding for multi-character [`KeycapVariant::Ghost`] caps (`2 pt`, matching the `2 pt`
/// optical ink margin on single icon ghost caps).
pub const KBD_GHOST_MULTI_PX: f32 = space::PX_2;
/// Horizontal padding around inline text separators (`/`, `–`, `or`, `,`) inside ghost chords and
/// [`KeycapGroup`]s.
pub const KBD_SEP_PX: f32 = space::PX_4;
/// Gap between a keycap and its caption in [`key_hint`] (`6 pt`, keeping keycaps visibly tighter
/// within a chord than between the chord and its description).
pub const KBD_HINT_GAP: f32 = space::PX_6;

/// Visual variant for [`Keycap`] and [`KeycapGroup`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeycapVariant {
    /// Borderless, backgroundless keycap with `0 pt` gap between split keys (default everywhere).
    Ghost,
    /// Framed rounded-square keycap (`c.raised` fill, `0.5 pt` `c.hairline` border, `4 pt` gap).
    Surface,
}

impl KeycapVariant {
    pub const fn split_gap(self) -> f32 {
        match self {
            Self::Ghost => KBD_GHOST_GAP,
            Self::Surface => KBD_SPLIT_GAP,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum KeyPiece {
    Key(String),
    Sep,
}

fn normalize_one(tok: &str) -> String {
    if tok == "↵" {
        return "\u{23CE}".to_string();
    }
    // Single uppercase ASCII letter arriving here is ALREADY formatted (for example from
    // `keymap::label_of("b") -> "B"` or `keymap::label_of("Ctrl+B") -> "⌃ B"`); keep it as-is
    // so normalization is idempotent and never double-prefixes `⇧`.
    if tok.len() == 1 {
        let b = tok.as_bytes()[0];
        if b.is_ascii_uppercase() {
            return tok.to_string();
        }
        if b.is_ascii_lowercase() {
            return (b.to_ascii_uppercase() as char).to_string();
        }
    }
    crate::keymap::label_of(tok)
}

fn tokenize_pieces(raw: &str) -> Vec<KeyPiece> {
    let mut out = Vec::new();
    for tok in raw.split(' ').filter(|t| !t.is_empty()) {
        if tok.contains('/') && tok != "/" && !tok.ends_with("+/") {
            let parts: Vec<&str> = tok.split('/').filter(|s| !s.is_empty()).collect();
            for (idx, part) in parts.into_iter().enumerate() {
                if idx > 0 {
                    out.push(KeyPiece::Sep);
                }
                for sub in normalize_one(part).split(' ').filter(|s| !s.is_empty()) {
                    out.push(KeyPiece::Key(sub.to_string()));
                }
            }
        } else {
            for sub in normalize_one(tok).split(' ').filter(|s| !s.is_empty()) {
                out.push(KeyPiece::Key(sub.to_string()));
            }
        }
    }
    out
}

/// Normalizes any key spec or pre-formatted shortcut label (`"Tab"`, `"Space"`, `"Enter"`,
/// `"Esc"`, `"Ctrl+Shift+K"`, `"↑ ↓"`, `"⌃ K"`, `"↵"`, `"Ctrl+P/Ctrl+N"`) into canonical
/// space-separated symbolic tokens (`"⇥"`, `"␣"`, `"⏎"`, `"⎋"`, `"⌃ ⇧ K"`, `"↑ ↓"`, ...).
pub fn normalize_label(raw: &str) -> String {
    tokenize_pieces(raw)
        .into_iter()
        .map(|p| match p {
            KeyPiece::Key(k) => k,
            KeyPiece::Sep => "/".to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn single_cap_width(tok: &str, variant: KeycapVariant) -> f32 {
    match variant {
        KeycapVariant::Ghost => {
            if keycap_icon(tok).is_some() || tok.chars().count() <= 1 {
                KBD_GHOST_SIDE
            } else {
                let style = keys(KBD_FONT).lh(KBD_LH);
                let text_w = rune::text::measure(tok, &[], style, None).0.ceil();
                (text_w + 2.0 * KBD_GHOST_MULTI_PX).max(KBD_GHOST_SIDE)
            }
        }
        KeycapVariant::Surface => {
            if keycap_icon(tok).is_some() || tok.chars().count() <= 1 {
                KBD_SIDE
            } else {
                let style = keys(KBD_FONT).lh(KBD_LH);
                let text_w = rune::text::measure(tok, &[], style, None).0.ceil();
                (text_w + 2.0 * KBD_MULTI_PX + 2.0).max(KBD_SIDE)
            }
        }
    }
}

/// Measures the rendered width of a split [`Keycap`] badge for a specific [`KeycapVariant`].
pub fn kbd_measure_w_for(label_: &str, variant: KeycapVariant) -> f32 {
    let pieces = tokenize_pieces(label_);
    let min_w = match variant {
        KeycapVariant::Ghost => KBD_GHOST_SIDE,
        KeycapVariant::Surface => KBD_SIDE,
    };
    if pieces.is_empty() {
        return min_w;
    }
    let sep_w = rune::text::measure("/", &[], styles::small(), None).0.ceil()
        + match variant {
            KeycapVariant::Ghost => 2.0 * KBD_SEP_PX,
            KeycapVariant::Surface => 0.0,
        };
    let gap = variant.split_gap();
    let mut w = 0.0f32;
    for (i, piece) in pieces.iter().enumerate() {
        if i > 0 {
            w += gap;
        }
        w += match piece {
            KeyPiece::Key(tok) => single_cap_width(tok, variant),
            KeyPiece::Sep => sep_w,
        };
    }
    w
}

/// Measures the rendered width of a canonical default (ghost) [`Keycap`] badge for layout sizing
/// such as context menu auto-width and toast fitting.
pub fn kbd_measure_w(label_: &str) -> f32 {
    kbd_measure_w_for(label_, KeycapVariant::Ghost)
}

/// Builds one individual keycap box (borderless/backgroundless `12 × 20 pt` for [`KeycapVariant::Ghost`],
/// framed `20 × 20 pt` square for [`KeycapVariant::Surface`]).
fn build_single_cap(p: &Pal, c: &Roles, tok: &str, variant: KeycapVariant, active: bool) -> El {
    match variant {
        KeycapVariant::Ghost => {
            let ink = if active { Roles::readable_on(p.acc, p.bg, 4.5) } else { c.dim };
            let base = row().center();
            if let Some(ic) = keycap_icon(tok) {
                base.size(KBD_GHOST_SIDE, KBD_SIDE).child(icon(ic, KBD_ICON).color(ink))
            } else if tok.chars().count() <= 1 {
                base.size(KBD_GHOST_SIDE, KBD_SIDE)
                    .child(text(tok.to_string()).font(keys(KBD_FONT).lh(KBD_LH)).color(ink))
            } else {
                base.h(KBD_SIDE)
                    .min_w(KBD_GHOST_SIDE)
                    .px(KBD_GHOST_MULTI_PX)
                    .child(text(tok.to_string()).font(keys(KBD_FONT).lh(KBD_LH)).color(ink))
            }
        }
        KeycapVariant::Surface => {
            let (bg, edge, ink) = if active {
                (p.button, p.button, p.on_acc)
            } else {
                (c.raised, c.hairline, c.dim)
            };
            let base = row()
                .radius(radius::INNER)
                .fill(bg)
                .border(border::HAIRLINE, edge)
                .border_layout()
                .center();
            if let Some(ic) = keycap_icon(tok) {
                base.size(KBD_SIDE, KBD_SIDE).child(icon(ic, KBD_ICON).color(ink))
            } else if tok.chars().count() <= 1 {
                base.size(KBD_SIDE, KBD_SIDE)
                    .child(text(tok.to_string()).font(keys(KBD_FONT).lh(KBD_LH)).color(ink))
            } else {
                base.h(KBD_SIDE)
                    .min_w(KBD_SIDE)
                    .px(KBD_MULTI_PX)
                    .child(text(tok.to_string()).font(keys(KBD_FONT).lh(KBD_LH)).color(ink))
            }
        }
    }
}

/// Canonical split `<kbd>` keycap builder across every screen (Command Palette, Tag Picker,
/// Keyboard Help, Settings → Shortcuts, menus, sidebar, sheets, lightbox, layouts, editor
/// autocomplete, formatting toolbar, and toasts). Defaults to [`KeycapVariant::Ghost`].
pub struct Keycap<'a> {
    p: &'a Pal,
    raw: String,
    key: Option<String>,
    variant: KeycapVariant,
    active: bool,
}

impl<'a> Keycap<'a> {
    pub fn new(p: &'a Pal, label_: impl Into<String>) -> Self {
        Self { p, raw: label_.into(), key: None, variant: KeycapVariant::Ghost, active: false }
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    pub fn variant(mut self, variant: KeycapVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Renders without border or background and with `0 pt` split gap between keys.
    pub fn ghost(mut self) -> Self {
        self.variant = KeycapVariant::Ghost;
        self
    }

    /// Renders with framed `20 × 20 pt` rounded-square surface fill and hairline border.
    pub fn surface(mut self) -> Self {
        self.variant = KeycapVariant::Surface;
        self
    }

    /// Marks the keycap active (accent ink in [`KeycapVariant::Ghost`], solid `p.button` fill +
    /// `p.on_acc` ink in [`KeycapVariant::Surface`]).
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn el(self) -> El {
        let c = Roles::panel(self.p);
        let pieces = tokenize_pieces(&self.raw);
        let norm = normalize_label(&self.raw);
        let gap = self.variant.split_gap();
        let mut el = if pieces.len() == 1
            && let KeyPiece::Key(tok) = &pieces[0]
        {
            build_single_cap(self.p, &c, tok, self.variant, self.active).role("kbd").label(norm)
        } else if pieces.is_empty() {
            build_single_cap(self.p, &c, &norm, self.variant, self.active).role("kbd").label(norm)
        } else {
            let mut r = row()
                .h(KBD_SIDE)
                .gap(gap)
                .center_y()
                .role("kbd")
                .label(norm);
            for (i, piece) in pieces.iter().enumerate() {
                r = r.child(match piece {
                    KeyPiece::Key(tok) => {
                        build_single_cap(self.p, &c, tok, self.variant, self.active).key(format!("cap-{i}"))
                    }
                    KeyPiece::Sep => {
                        let sep = text("/").key(format!("sep-{i}")).font(styles::small()).color(c.faint);
                        match self.variant {
                            KeycapVariant::Ghost => sep.px(KBD_SEP_PX),
                            KeycapVariant::Surface => sep,
                        }
                    }
                });
            }
            r
        };
        if let Some(k) = self.key {
            el = el.key(k);
        }
        el
    }
}

/// Groups one or more [`Keycap`] badges and optional inline separators (`/`, `–`, `or`, `,`) on a
/// single baseline with consistent `0 pt` spacing between keycaps themselves (`KBD_GHOST_GAP`) and
/// uniform horizontal padding around text separators (`KBD_SEP_PX`).
pub struct KeycapGroup<'a> {
    p: &'a Pal,
    variant: KeycapVariant,
    row: El,
}

impl<'a> KeycapGroup<'a> {
    pub fn new(p: &'a Pal) -> Self {
        Self { p, variant: KeycapVariant::Ghost, row: row().gap(KBD_GHOST_GAP).center_y() }
    }

    pub fn w(mut self, width: f32) -> Self {
        self.row = self.row.w(width);
        self
    }

    pub fn wrap(mut self) -> Self {
        self.row = self.row.flex_wrap();
        self
    }

    pub fn kbd(mut self, label_: impl Into<String>) -> Self {
        self.row = self.row.child(Keycap::new(self.p, label_).variant(self.variant).el());
        self
    }

    pub fn sep(mut self, sep_text: impl Into<String>, color: Color) -> Self {
        let mut s = text(sep_text.into()).font(styles::small()).color(color);
        if self.variant == KeycapVariant::Ghost {
            s = s.px(KBD_SEP_PX);
        }
        self.row = self.row.child(s);
        self
    }

    pub fn el(self) -> El {
        self.row
    }
}

/// Renders a canonical ghost `<kbd>` keycap (borderless, backgroundless, `0 pt` split gap).
pub fn kbd(p: &Pal, label_: impl Into<String>) -> El {
    Keycap::new(p, label_).el()
}

/// Invisible layout spacer with the exact footprint of `kbd(p, label_)` so rows align without
/// duplicating keycap metrics outside `components/kbd.rs`.
pub fn kbd_spacer(p: &Pal, label_: impl Into<String>) -> El {
    kbd(p, label_).opacity(0.0).role("none")
}

/// Capitalizes the first character of a keycap help caption so every UI hint follows consistent
/// sentence case (`"toggle"` -> `"Toggle"`, `"add and open"` -> `"Add and open"`).
pub fn capitalize_caption(raw: &str) -> String {
    let mut chars = raw.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(raw.len());
    out.extend(first.to_uppercase());
    out.push_str(chars.as_str());
    out
}

/// Canonical `<kbd>` key cap paired with a muted capitalized hint caption (used across ALL modal
/// footers, popovers, help search, lightbox, and sheet footers).
pub fn key_hint(p: &Pal, key_text: impl Into<String>, caption: impl Into<String>, caption_color: Color) -> El {
    let text = capitalize_caption(&caption.into());
    row()
        .gap(KBD_HINT_GAP)
        .center_y()
        .child(Keycap::new(p, key_text).key("kbd").el())
        .child(label(text, styles::small(), caption_color))
}
