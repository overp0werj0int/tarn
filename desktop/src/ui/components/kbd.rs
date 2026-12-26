//! Unified `<kbd>` key cap (`Keycap`, `SZ-07`, `LK-01`) — split square rounded keycaps across
//! the entire application (`20 × 20 pt` rounded squares for every single-key and symbol cap,
//! `radius::INNER` `4 pt`, `1 pt panel.hairline` border, `panel.raised` fill, `panel.dim` ink
//! `>= 4.5:1`, `3 pt` gap between split keys in a chord).
//!
//! Typography and icon geometry are matched optically:
//! - Characters render in `Inter Variable` Regular (`10 pt`), whose OS/2 metrics satisfy
//!   `ascent - capHeight == descent == 0.2412 em` and `capHeight = 0.7275 em` (`7.28 pt` ink,
//!   `~0.92 pt` stem stroke), matching the stroke weight and visual density of the geometric
//!   symbol SVGs while centering uppercase glyphs mathematically inside the `18 × 18 pt` inner box.
//! - Symbolic keys (`⌃ ⌘ ⌥ ⇧ ⏎ ⇥ ⎋ ␣ ⌫ ⌦ ↑ ↓ ← → ↖ ↘ ⇞ ⇟`) render as uniform-stroke centered
//!   geometric SVGs (`200/256` outer ink span, `0.96 pt` stroke) at `10.24 pt` (`8.00 pt` exact
//!   ink span, `5.00 pt` clearance from the square sides).

use rune::{Color, El, icon, row, text};

use super::label;
use crate::roles::Roles;
use crate::theme::Pal;
use crate::ui::icons::keycap_icon;
use crate::ui::styles::{self, keys, scale};
use crate::ui::tokens::{border, radius, space};

/// Canonical square keycap side (including `1 pt` border on each side -> `18 × 18 pt` inner box).
pub const KBD_SIDE: f32 = 20.0;
/// `Inter Variable` Regular at `10 pt` -> `7.28 pt` cap-height ink (`~0.92 pt` stroke, matching
/// the `0.96 pt` stroke of the geometric keycap symbols).
pub const KBD_FONT: f32 = scale::CAPTION;
pub const KBD_LH: f32 = 13.0;
/// Geometric keycap icon box (`10.24 * 200/256 = 8.00 pt` ink span, matching `11 pt` cap-height ink).
pub const KBD_ICON: f32 = 10.24;
/// Horizontal gap between split keycaps in a chord (`[⌃] [⇧] [K]`, `4 pt` on Linear's 4 pt grid).
pub const KBD_SPLIT_GAP: f32 = space::PX_4;
/// Horizontal padding for multi-character keycaps (`F1`, `Right-click`) that extend past `KBD_SIDE`.
pub const KBD_MULTI_PX: f32 = space::PX_4;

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

fn single_cap_width(tok: &str) -> f32 {
    if keycap_icon(tok).is_some() || tok.chars().count() <= 1 {
        KBD_SIDE
    } else {
        let style = keys(KBD_FONT).lh(KBD_LH);
        let text_w = rune::text::measure(tok, &[], style, None).0.ceil();
        (text_w + 2.0 * KBD_MULTI_PX + 2.0).max(KBD_SIDE)
    }
}

/// Measures the rendered width of a canonical split [`Keycap`] badge for layout sizing such as
/// context menu auto-width.
pub fn kbd_measure_w(label_: &str) -> f32 {
    let pieces = tokenize_pieces(label_);
    if pieces.is_empty() {
        return KBD_SIDE;
    }
    let sep_w = rune::text::measure("/", &[], styles::small(), None).0.ceil();
    let mut w = 0.0f32;
    for (i, piece) in pieces.iter().enumerate() {
        if i > 0 {
            w += KBD_SPLIT_GAP;
        }
        w += match piece {
            KeyPiece::Key(tok) => single_cap_width(tok),
            KeyPiece::Sep => sep_w,
        };
    }
    w
}

/// Builds one individual rounded keycap box (`20 × 20 pt` exact square for single keys/symbols,
/// `20 pt` tall with horizontal padding for multi-char key names).
fn build_single_cap(p: &Pal, c: &Roles, tok: &str, active: bool) -> El {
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

/// Canonical split `<kbd>` keycap builder across every screen (Command Palette, Tag Picker,
/// Keyboard Help, Settings → Shortcuts, menus, sidebar, sheets, lightbox, layouts, editor
/// autocomplete, formatting toolbar, and toasts).
pub struct Keycap<'a> {
    p: &'a Pal,
    raw: String,
    key: Option<String>,
    active: bool,
}

impl<'a> Keycap<'a> {
    pub fn new(p: &'a Pal, label_: impl Into<String>) -> Self {
        Self { p, raw: label_.into(), key: None, active: false }
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// Renders the cap with solid accent fill (`p.button`) and high-contrast `p.on_acc` glyph/text
    /// for active shortcut badges (e.g. the active tile inside `Layer::Layouts`).
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn el(self) -> El {
        let c = Roles::panel(self.p);
        let pieces = tokenize_pieces(&self.raw);
        let norm = normalize_label(&self.raw);
        let mut el = if pieces.len() == 1
            && let KeyPiece::Key(tok) = &pieces[0]
        {
            build_single_cap(self.p, &c, tok, self.active).role("kbd").label(norm)
        } else if pieces.is_empty() {
            build_single_cap(self.p, &c, &norm, self.active).role("kbd").label(norm)
        } else {
            let mut r = row()
                .h(KBD_SIDE)
                .gap(KBD_SPLIT_GAP)
                .center_y()
                .role("kbd")
                .label(norm);
            for (i, piece) in pieces.iter().enumerate() {
                r = r.child(match piece {
                    KeyPiece::Key(tok) => build_single_cap(self.p, &c, tok, self.active).key(format!("cap-{i}")),
                    KeyPiece::Sep => text("/").key(format!("sep-{i}")).font(styles::small()).color(c.faint),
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

/// Renders a canonical `<kbd>` keycap (split into individual square caps for multi-key chords).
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
        .gap(space::PX_4)
        .center_y()
        .child(Keycap::new(p, key_text).key("kbd").el())
        .child(label(text, styles::small(), caption_color))
}
