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
use crate::ui::tokens::{radius, space};

/// Canonical square keycap side (including `1 pt` border on each side -> `18 × 18 pt` inner box).
pub const KBD_SIDE: f32 = 20.0;
/// `Inter Variable` Regular at `10 pt` -> `7.28 pt` cap-height ink (`~0.92 pt` stroke, matching
/// the `0.96 pt` stroke of the geometric keycap symbols).
pub const KBD_FONT: f32 = scale::CAPTION;
pub const KBD_LH: f32 = 13.0;
/// Geometric keycap icon box (`10.24 * 200/256 = 8.00 pt` ink span, matching `11 pt` cap-height ink).
pub const KBD_ICON: f32 = 10.24;
/// Horizontal gap between split keycaps in a chord (`[⌃] [⇧] [K]`).
pub const KBD_SPLIT_GAP: f32 = 3.0;
/// Horizontal padding for multi-character keycaps (`F1`, `Right-click`) that extend past `KBD_SIDE`.
pub const KBD_MULTI_PX: f32 = 5.0;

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
fn build_single_cap(c: &Roles, tok: &str) -> El {
    let base = row()
        .radius(radius::INNER)
        .fill(c.raised)
        .border(1.0, c.hairline)
        .border_layout()
        .center();
    if let Some(ic) = keycap_icon(tok) {
        base.size(KBD_SIDE, KBD_SIDE).child(icon(ic, KBD_ICON).color(c.dim))
    } else if tok.chars().count() <= 1 {
        base.size(KBD_SIDE, KBD_SIDE)
            .child(text(tok.to_string()).font(keys(KBD_FONT).lh(KBD_LH)).color(c.dim))
    } else {
        base.h(KBD_SIDE)
            .min_w(KBD_SIDE)
            .px(KBD_MULTI_PX)
            .child(text(tok.to_string()).font(keys(KBD_FONT).lh(KBD_LH)).color(c.dim))
    }
}

/// Canonical split `<kbd>` keycap builder across every screen (Command Palette, Tag Picker,
/// Keyboard Help, Settings → Shortcuts, menus, sidebar, sheets, lightbox, layouts, editor
/// autocomplete, formatting toolbar, and toasts).
pub struct Keycap<'a> {
    p: &'a Pal,
    raw: String,
    key: Option<String>,
}

impl<'a> Keycap<'a> {
    pub fn new(p: &'a Pal, label_: impl Into<String>) -> Self {
        Self { p, raw: label_.into(), key: None }
    }

    /// Builds a keycap directly from a raw keymap chord spec (e.g. `"B"` -> `⇧ B`, `"b"` -> `B`,
    /// `"Ctrl+Shift+K"` -> `⌃ ⇧ K`).
    #[allow(dead_code)]
    pub fn chord(p: &'a Pal, spec: &str) -> Self {
        Self { p, raw: crate::keymap::label_of(spec), key: None }
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    pub fn el(self) -> El {
        let c = Roles::panel(self.p);
        let pieces = tokenize_pieces(&self.raw);
        let norm = normalize_label(&self.raw);
        let mut el = if pieces.len() == 1
            && let KeyPiece::Key(tok) = &pieces[0]
        {
            build_single_cap(&c, tok).role("kbd").label(norm)
        } else if pieces.is_empty() {
            build_single_cap(&c, &norm).role("kbd").label(norm)
        } else {
            let mut r = row()
                .h(KBD_SIDE)
                .gap(KBD_SPLIT_GAP)
                .center_y()
                .role("kbd")
                .label(norm);
            for (i, piece) in pieces.iter().enumerate() {
                r = r.child(match piece {
                    KeyPiece::Key(tok) => build_single_cap(&c, tok).key(format!("cap-{i}")),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_label_turns_key_names_into_golden_standard_icons() {
        assert_eq!(normalize_label("Tab"), "⇥");
        assert_eq!(normalize_label("Space"), "␣");
        assert_eq!(normalize_label("Enter"), "⏎");
        assert_eq!(normalize_label("↵"), "⏎");
        assert_eq!(normalize_label("Esc"), "⎋");
        assert_eq!(normalize_label("Up Down"), "↑ ↓");
        assert_eq!(normalize_label("← →"), "← →");
        assert_eq!(normalize_label("Tab Enter"), "⇥ ⏎");
        assert_eq!(normalize_label("Ctrl+/"), format!("{} /", crate::keymap::label_of("Ctrl")));
        assert_eq!(normalize_label("Ctrl++"), format!("{} +", crate::keymap::label_of("Ctrl")));
        assert_eq!(normalize_label("Right-click"), "Right-click");
        // Split tokenization preserves `/` as a real keycap in `Ctrl+/` and as a separator in `Ctrl+P/Ctrl+N`.
        assert_eq!(
            tokenize_pieces("Ctrl+/"),
            vec![KeyPiece::Key(crate::keymap::label_of("Ctrl")), KeyPiece::Key("/".into())]
        );
        assert_eq!(
            tokenize_pieces("Ctrl+P/Ctrl+N"),
            vec![
                KeyPiece::Key(crate::keymap::label_of("Ctrl")),
                KeyPiece::Key("P".into()),
                KeyPiece::Sep,
                KeyPiece::Key(crate::keymap::label_of("Ctrl")),
                KeyPiece::Key("N".into()),
            ]
        );
        assert_eq!(kbd_measure_w("K"), KBD_SIDE);
        assert_eq!(kbd_measure_w("Ctrl+K"), 2.0 * KBD_SIDE + KBD_SPLIT_GAP);
        assert_eq!(kbd_measure_w("Ctrl+Shift+K"), 3.0 * KBD_SIDE + 2.0 * KBD_SPLIT_GAP);
        // All single-letter keycaps display uppercase; normalization is idempotent on `keymap::label_of`.
        assert_eq!(normalize_label("b"), "B");
        assert_eq!(normalize_label("e"), "E");
        assert_eq!(normalize_label("x"), "X");
        assert_eq!(normalize_label(&crate::keymap::label_of("b")), "B");
        assert_eq!(normalize_label(&crate::keymap::label_of("B")), "⇧ B");
        assert_eq!(normalize_label(&crate::keymap::label_of("Ctrl+B")), format!("{} B", crate::keymap::label_of("Ctrl")));
        assert_eq!(normalize_label(&crate::keymap::label_of("g g")), "G G");
        for sym in ["⇥", "␣", "⏎", "⎋", "↑", "↓", "←", "→", "⇧", "⌃", "⌘", "⌥", "⌫", "⌦", "↖", "↘", "⇞", "⇟"] {
            assert!(keycap_icon(sym).is_some(), "missing keycap icon for {sym}");
        }
        assert_eq!(capitalize_caption("toggle"), "Toggle");
        assert_eq!(capitalize_caption("add and open"), "Add and open");
        assert_eq!(capitalize_caption("Navigate"), "Navigate");
        assert_eq!(capitalize_caption(""), "");
    }

    #[test]
    fn keycap_icons_are_centered_with_identical_ink_margins() {
        let all = ["⌃", "⌘", "⌥", "⇧", "⏎", "⇥", "⎋", "␣", "⌫", "⌦", "↑", "↓", "←", "→", "↖", "↘", "⇞", "⇟"];
        let sz = 64u32;
        let center = (sz as f32 - 1.0) / 2.0;
        let mut max_extents = Vec::new();
        for sym in all {
            let ic = keycap_icon(sym).unwrap_or_else(|| panic!("missing icon for {sym}"));
            let cov = rune::text::icon_coverage(ic, sz);
            let (mut min_x, mut max_x, mut min_y, mut max_y) = (sz, 0u32, sz, 0u32);
            for y in 0..sz {
                for x in 0..sz {
                    if cov[(y * sz + x) as usize] >= 32 {
                        min_x = min_x.min(x);
                        max_x = max_x.max(x);
                        min_y = min_y.min(y);
                        max_y = max_y.max(y);
                    }
                }
            }
            assert!(min_x <= max_x && min_y <= max_y, "{sym} ({}) rasterized empty", ic.name);
            let cx = (min_x as f32 + max_x as f32) / 2.0;
            let cy = (min_y as f32 + max_y as f32) / 2.0;
            let ink_w = (max_x - min_x + 1) as f32;
            let ink_h = (max_y - min_y + 1) as f32;
            assert!(
                (cx - center).abs() <= 1.25 && (cy - center).abs() <= 1.25,
                "{sym} ({}) ink center ({cx:.2}, {cy:.2}) must match box center ({center:.2}, {center:.2}) (bounds x={min_x}..={max_x} y={min_y}..={max_y})",
                ic.name
            );
            let dom = ink_w.max(ink_h);
            assert!(
                (48.0..=53.0).contains(&dom),
                "{sym} ({}) dominant ink extent {dom:.1}px on {sz}x{sz} outside uniform [48..=53] target (w={ink_w}, h={ink_h})",
                ic.name
            );
            max_extents.push((ic.name, dom));
        }
        let lo = max_extents.iter().map(|(_, d)| *d).fold(f32::INFINITY, f32::min);
        let hi = max_extents.iter().map(|(_, d)| *d).fold(f32::NEG_INFINITY, f32::max);
        assert!(
            hi - lo <= 3.0,
            "all keycap icons must share identical outer ink margin: range {lo:.1}..={hi:.1} ({max_extents:?})"
        );
    }

    #[test]
    fn keycaps_match_ctrl_k_golden_standard_across_palette_tag_picker_help_and_settings() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-kbd-parity-{}", std::process::id()));
        let mut rt = crate::scroll_tests::vault(
            &dir,
            &[("Board.md", "---\nkanban-plugin: list\n---\n\n# Board\n\n## Todo\n\n- [ ] Ship unified keycaps #ui\n")],
            crate::watch::EVERY,
        );
        rt.on_key = Some(crate::keys::on_key);
        rt.update(|s, tx| s.open_palette(crate::app::PalMode::Commands, tx));
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }

        // Golden standard from Ctrl+K: every keycap is 20 pt tall, and single-key caps are exact 20×20 squares.
        let pal_els = rt.elements();
        let pal_foot_kbds: Vec<_> = pal_els
            .iter()
            .filter(|e| !e.exiting && e.role == "kbd" && e.path.contains("/pal-foot/"))
            .collect();
        assert!(pal_foot_kbds.len() >= 4, "Ctrl+K footer renders >= 4 keycaps");
        let golden_h = KBD_SIDE;
        for k in &pal_foot_kbds {
            assert!((k.rect[3] - golden_h).abs() < 0.5, "Ctrl+K footer keycap {:?} height {} != {golden_h}", k.label, k.rect[3]);
        }
        // Verify split keys on a multi-key chord in Ctrl+K command rows (each sub-cap is a 20×20 square).
        let split_caps: Vec<_> = pal_els
            .iter()
            .filter(|e| !e.exiting && e.path.contains("/pal-items/") && e.key.as_deref().is_some_and(|k| k.starts_with("cap-")))
            .collect();
        assert!(!split_caps.is_empty(), "Ctrl+K multi-key shortcuts split into separate cap-N square elements");
        for cap in &split_caps {
            assert!((cap.rect[3] - KBD_SIDE).abs() < 0.5, "split cap height {} != {KBD_SIDE}", cap.rect[3]);
            assert!(cap.rect[2] >= KBD_SIDE - 0.5, "split cap width {} < {KBD_SIDE}", cap.rect[2]);
        }

        // 1. Tag Picker footer: every single-symbol keycap is an exact 20×20 square with no raw words.
        rt.update(|s, tx| {
            s.dismiss(tx);
            crate::commands::show(crate::app::Mode::Board)(s, tx);
        });
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }
        rt.update(|s, tx| s.board_open_tag_picker(tx));
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.state.layer_is(crate::layer::Kind::TagPicker), "Tag Picker layer is open");
        let tp_els = rt.elements();
        let tp_kbds: Vec<_> = tp_els
            .iter()
            .filter(|e| !e.exiting && e.role == "kbd" && e.path.contains("/tag-picker-foot/"))
            .collect();
        assert_eq!(tp_kbds.len(), 4, "Tag Picker footer renders 4 canonical square keycaps");
        for k in &tp_kbds {
            assert!(
                (k.rect[2] - KBD_SIDE).abs() < 0.5 && (k.rect[3] - KBD_SIDE).abs() < 0.5,
                "Tag Picker single keycap {:?} size {:?} must be an exact {KBD_SIDE}x{KBD_SIDE} square",
                k.label,
                [k.rect[2], k.rect[3]]
            );
        }
        let tp_labels: Vec<&str> = tp_kbds.iter().filter_map(|e| e.label.as_deref()).collect();
        assert_eq!(tp_labels, vec!["⇥", "␣", "⏎", "⎋"], "Tag Picker uses canonical keycap symbols");
        let raw_word_leak = tp_els.iter().any(|e| {
            !e.exiting
                && e.path.contains("/tag-picker-foot/")
                && e.path.contains("/kbd/")
                && matches!(e.text.as_deref(), Some("Tab" | "Space" | "Enter" | "Esc"))
        });
        assert!(!raw_word_leak, "Tag Picker keycaps must render geometric icons, never raw ASCII key names");

        // 2. Keyboard Help: every keycap matches the exact 20 pt golden height.
        rt.update(|s, tx| {
            s.dismiss(tx);
            s.toggle_help(tx);
        });
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }
        let help_els = rt.elements();
        let help_kbds: Vec<_> = help_els
            .iter()
            .filter(|e| !e.exiting && e.role == "kbd" && e.path.contains("/help-body/"))
            .collect();
        assert!(help_kbds.len() >= 10, "Keyboard Help renders keycaps");
        for k in &help_kbds {
            assert!(
                (k.rect[3] - golden_h).abs() < 0.5,
                "Help keycap {:?} height {} must match golden standard {golden_h}",
                k.label,
                k.rect[3],
            );
            if let Some(lbl) = &k.label {
                for tok in lbl.split(' ') {
                    assert!(
                        !(tok.len() == 1 && tok.as_bytes()[0].is_ascii_lowercase()),
                        "Help keycap {lbl:?} must display uppercase letters, never lowercase {tok:?}"
                    );
                }
            }
        }
        // Shifted chords (e.g. Move card `M` / Previous match `N`) always display `⇧` explicitly.
        let help_labels: Vec<&str> = help_kbds.iter().filter_map(|e| e.label.as_deref()).collect();
        assert!(help_labels.contains(&"B"), "Sidebar displays B: {help_labels:?}");
        assert!(help_labels.contains(&"⇧ M"), "Move card to column displays ⇧ M: {help_labels:?}");
        assert!(help_labels.contains(&"⇧ N"), "Previous match displays ⇧ N: {help_labels:?}");

        // 3. Settings -> Shortcuts: every keycap matches the exact 20 pt golden height.
        rt.update(|s, tx| {
            s.dismiss(tx);
            s.open_settings(tx);
            s.set_sec = crate::app::Sec::Keys;
        });
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }
        let set_els = rt.elements();
        let set_kbds: Vec<_> = set_els
            .iter()
            .filter(|e| !e.exiting && e.role == "kbd" && e.path.contains("/settings/"))
            .collect();
        assert!(set_kbds.len() >= 10, "Settings Shortcuts renders keycaps");
        for k in &set_kbds {
            assert!(
                (k.rect[3] - golden_h).abs() < 0.5,
                "Settings keycap {:?} height {} must match golden standard {golden_h}",
                k.label,
                k.rect[3],
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
