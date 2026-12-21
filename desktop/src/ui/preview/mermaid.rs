//! Native Mermaid diagram rendering in Preview (`rune-mermaid`, `P-MD-06`):
//! - Renders ```` ```mermaid ```` fences with Rune shapes and text derived from Tarn's active `Roles`.
//! - Hover/focus top-right `mini_bar` toggles `Source` / `Diagram`, copies source, opens Edit Sheet,
//!   and expands into a zoomable `MiniCard` modal (`Layer::Mermaid`).
//! - Off the page (Card Mini Window, Edit Sheet context) the diagram draws on its panel without the bar.
//! - Invalid or unsupported Mermaid syntax falls back cleanly to the normal code block without crashing.

use rune::{El, ScrollFade, ScrollSpec, col, el, row, text};

use super::code::{badge, copied, top_clearance};
use super::{Cx, Look};
use crate::app::App;
use crate::keymap;
use crate::layer::ExpandedMermaid;
use crate::page::r;
use crate::roles::{Roles, mix};
use crate::ui::V;
use crate::ui::components::{Control, MiniCard, key_hint, mini_button};
use crate::ui::icons;
use crate::ui::layer::Card;
use crate::ui::styles::{self, sans};
use crate::ui::tokens::space;

/// Whether a fenced code block language tag selects Mermaid rendering.
pub(crate) fn is_mermaid(lang: &str) -> bool {
    lang.trim().eq_ignore_ascii_case("mermaid")
}

/// Builds a Tarn-themed `rune_mermaid::DiagramStyle` from the active page `Look` at `max_width`.
pub(in crate::ui) fn diagram_style(look: &Look, max_width: f32) -> rune_mermaid::DiagramStyle {
    let c = &look.c;
    let font_sz = r(look.b * 0.9).clamp(11.0, 15.0);
    let mut s = rune_mermaid::DiagramStyle::neutral(look.dark);
    s.text = c.text;
    s.muted = c.readable_dim();
    if look.typeset {
        s.surface = c.bg;
        s.surface_border = c.hairline;
        s.node_fill = c.bg;
        s.node_border = c.strong.alpha(0.75);
        s.line = c.strong.alpha(0.75);
        s.cluster_fill = c.bg;
        s.note_fill = c.bg;
        s.note_border = c.strong.alpha(0.55);
        s.font = look.prose(font_sz, 1.3);
    } else {
        s.surface = c.on_page(c.panel);
        s.surface_border = c.on_page(c.hairline);
        s.node_fill = c.on_page(c.raised);
        s.node_border = Roles::readable_on(c.hairline, s.surface, 3.0);
        s.line = Roles::readable_on(c.dim, s.surface, 3.1);
        s.cluster_fill = c.text.alpha(look.ld(0.03, 0.04));
        s.note_fill = mix(s.surface, c.yellow, look.ld(0.14, 0.16));
        s.note_border = Roles::readable_on(c.yellow, s.surface, 3.0);
        s.font = look.prose(font_sz, 1.35);
    }
    s.max_width = max_width.max(160.0);
    s.min_scale(0.55)
}

/// Renders a ```` ```mermaid ```` fence in Preview: live `rune-mermaid` diagram by default, toggleable
/// to syntax-highlighted source, with an `Expand` zoomable `MiniCard` modal. Falls back cleanly to
/// the normal code block if `rune-mermaid` returns an error for invalid/unsupported syntax.
pub(super) fn block(cx: &Cx, src: &str, pid: Option<usize>, at: usize) -> El {
    let look = cx.look;
    let c = &look.c;
    let b = look.b;
    let pad_x = r(b * 1.1);
    let (top, pad_top) = top_clearance(b);
    let inner_w = (look.width - 2.0 * pad_x - 2.0).max(160.0);
    let style = diagram_style(look, inner_w + 34.0);

    let Ok(drawing) = rune_mermaid::try_render_drawing(src, &style, rune_mermaid::Hover::Edges, c.accent) else {
        // Invalid or unsupported Mermaid syntax: render cleanly as a standard code block.
        return super::code::code_raw(cx, "mermaid", src, pid, at);
    };
    if !cx.page_chrome {
        // Off the page (the Card Mini Window, the Edit Sheet's context) the diagram stands alone.
        return panel(cx, drawing, inner_w, r(b * 1.1), at);
    }

    if cx.v.s.mermaid_shows_source_of(cx.v.view, at) {
        return super::code::code_raw(cx, "mermaid", src, pid, at);
    }

    let pad_r = r(pad_x * 0.4) + r(pad_x * 0.5);
    let card = panel(cx, drawing, inner_w, pad_top, at)
        .child(badge(cx, "mermaid").pin(None, Some(top), Some(pad_r), None));
    el().w_full().child(card)
}

/// The drawn diagram on its panel, `pad_top` below the panel's top edge: centred, or scrolling
/// sideways with a fade at the end when wider than `inner_w`.
fn panel(cx: &Cx, drawing: rune_mermaid::Drawing, inner_w: f32, pad_top: f32, at: usize) -> El {
    let c = &cx.look.c;
    let b = cx.look.b;
    let diagram_el = el().key(format!("mermaid-drawing:{at}")).child(drawing.el);
    let body = if drawing.size[0] > inner_w + 1.0 {
        let fade = ScrollFade::strength(r(b * 2.4)).full_at(1.0).linear().end_only();
        el().key("scroll")
            .w_full()
            .scroll_x()
            .scroll_fade(fade)
            .child(diagram_el)
    } else {
        row().w_full().justify_center().child(diagram_el)
    };
    let mut card = el().key(format!("mermaid-card:{at}")).w_full();
    if cx.look.typeset {
        card = card.border_sides([0.85, 0.0, 0.85, 0.0], c.hairline);
    } else {
        card = card.radius(4.0).fill(c.panel).border(1.0, c.on_page(c.hairline));
    }
    card.child(
        el().w_full()
            .pt(pad_top)
            .pb(r(b * 1.1))
            .px(r(b * 1.1))
            .child(body),
    )
}

/// Zoomable Mermaid diagram modal inside the shared `MiniCard` (`Layer::Mermaid`, `P-MD-06`).
pub(in crate::ui) fn expanded_card(v: V, em: &ExpandedMermaid) -> Card {
    const PAD_X: f32 = space::PAD_DIALOG;
    const HEADER_H: f32 = 48.0;
    const FOOTER_H: f32 = 44.0;

    let sc = v.scope();
    let doc = v.doc();
    let Some((_, lang, src)) = crate::blocks::find_code_at(&doc.blocks, em.line) else {
        return Card { el: el(), plane: None };
    };
    if !is_mermaid(lang) {
        return Card { el: el(), plane: None };
    }
    let line_at = em.line;
    let zoom = em.zoom.clamp(0.5, 3.0);
    let c = Roles::new(v.p);

    let max_card_w = MiniCard::max_width_in(v.vw);
    let inner_max = (max_card_w - 2.0 * PAD_X).max(200.0);
    let look = Look { width: inner_max, ..super::look(v) };
    let cx = Cx::modal(v, &look, &doc);
    let style = diagram_style(&look, inner_max);

    let chrome = HEADER_H + FOOTER_H + space::PX_16;
    let body_max_h = (r(v.vh * 0.78) - chrome).max(180.0);

    let (diagram_body, natural_w) = match rune_mermaid::try_render_drawing(src, &style, rune_mermaid::Hover::Edges, c.accent) {
        Ok(drawing) => {
            let [dw, dh] = drawing.size;
            let scaled_w = (dw * zoom).ceil().max(1.0);
            let scaled_h = (dh * zoom).ceil().max(1.0);
            let scaled_el = el()
                .size(scaled_w, scaled_h)
                .child(drawing.el.scale(zoom).origin(0.0, 0.0));
            let content = el()
                .key("mermaid-modal-drawing")
                .padding(space::PX_16)
                .child(scaled_el);
            let total_w = scaled_w + 2.0 * space::PX_16;
            let total_h = scaled_h + 2.0 * space::PX_16;
            let scrolls_x = total_w > inner_max - 2.0;
            let scrolls_y = total_h > body_max_h - 2.0;
            let fade = ScrollFade::strength(20.0).full_at(1.0).linear();
            let viewport = match (scrolls_x, scrolls_y) {
                (true, true) => col()
                    .key("mermaid-modal-scroll")
                    .w_full()
                    .min_h(0.0)
                    .max_h(body_max_h)
                    .scroll_xy()
                    .scroll_fade(fade)
                    .child(content),
                (true, false) => el()
                    .key("mermaid-modal-scroll")
                    .w_full()
                    .scroll_x()
                    .scroll_fade(fade)
                    .child(content),
                (false, true) => col()
                    .key("mermaid-modal-scroll")
                    .w_full()
                    .min_h(0.0)
                    .max_h(body_max_h)
                    .scroll(ScrollSpec { stick_bottom: false })
                    .scroll_fade(fade)
                    .items_center()
                    .child(content),
                (false, false) => row()
                    .key("mermaid-modal-scroll")
                    .w_full()
                    .justify_center()
                    .child(content),
            };
            (
                el().key("mermaid-modal-frame")
                    .w_full()
                    .radius(4.0)
                    .clip_rounded(4.0)
                    .fill(c.panel)
                    .border(1.0, c.hairline)
                    .child(viewport),
                total_w + 2.0,
            )
        }
        Err(err) => (
            el().key("mermaid-modal-error")
                .w_full()
                .padding(space::PX_16)
                .radius(4.0)
                .fill(c.panel)
                .border(1.0, c.hairline)
                .child(text(format!("Diagram could not be rendered: {err}")).font(styles::body()).color(c.readable_dim()).wrap()),
            480.0,
        ),
    };

    let card_w = (natural_w + 2.0 * PAD_X).max(520.0).min(max_card_w);
    let is_copied = copied(&cx, line_at);
    let can_edit = !v.note().is_some_and(|n| v.s.is_locked(n));
    let total_btns = if can_edit { 6 } else { 5 };

    let zoom_pct = format!("{}%", (zoom * 100.0).round() as i32);
    let header = row()
        .key("mermaid-modal-header")
        .w_full()
        .h(HEADER_H)
        .pl(PAD_X)
        .pr(PAD_X + MiniCard::actions_reserve(total_btns))
        .gap(space::PX_8)
        .center_y()
        .child(text("Diagram").font(sans(styles::scale::CONTROL, styles::weight::SEMIBOLD)).color(c.text))
        .child(
            text(zoom_pct)
                .key("mermaid-modal-zoom")
                .font(sans(styles::scale::SMALL, styles::weight::MEDIUM).features(styles::INTER_FEATURES_TNUM))
                .color(c.dim),
        );

    let body = el()
        .key("mermaid-modal-body")
        .w_full()
        .px(PAD_X)
        .py(space::PX_8)
        .child(diagram_body);

    let esc_lbl = keymap::label_of("Esc");
    let footer = row()
        .key("mermaid-modal-footer")
        .w_full()
        .min_h(FOOTER_H)
        .px(PAD_X)
        .py(space::PX_12)
        .gap(space::PX_12)
        .center_y()
        .child(key_hint(v.p, "+", "Zoom in", c.faint))
        .child(key_hint(v.p, "-", "Zoom out", c.faint))
        .child(key_hint(v.p, "0", "Reset", c.faint))
        .child(el().grow(1.0))
        .child(key_hint(v.p, esc_lbl, "Closes", c.faint));

    let focus_anchor = el()
        .key("mermaid-modal-focus")
        .pin(Some(0.0), Some(0.0), None, None)
        .size(1.0, 1.0)
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring();

    let zoom_out_btn = mini_button(v.p, "mermaid-modal-zoom-out", &icons::MINUS, "Zoom out · −", None)
        .control(|s: &mut App, _| s.mermaid_modal_zoom(-0.25));
    let zoom_reset_btn = mini_button(v.p, "mermaid-modal-zoom-reset", &icons::RESET, "Reset zoom · 0", None)
        .control(|s: &mut App, _| s.mermaid_modal_zoom_reset());
    let zoom_in_btn = mini_button(v.p, "mermaid-modal-zoom-in", &icons::PLUS, "Zoom in · +", None)
        .control(|s: &mut App, _| s.mermaid_modal_zoom(0.25));

    let (copy_glyph, copy_tip, copy_tint) = if is_copied {
        (&icons::CHECK, "Copied", Some((c.readable_green(), c.readable_green())))
    } else {
        (&icons::COPY, "Copy source", None)
    };
    let copy_src = super::code::expand_tabs(src);
    let sc_copy = sc.clone();
    let copy_btn = mini_button(v.p, "mermaid-modal-copy", copy_glyph, copy_tip, copy_tint)
        .control(move |s: &mut App, tx| s.in_view(&sc_copy, |s| s.copy_code(&copy_src, line_at, tx)));

    let close_btn = mini_button(v.p, "mermaid-modal-close", &icons::CLOSE, "Close", None)
        .control(|s: &mut App, tx| s.close_layer(tx));

    let mut card = MiniCard::new(v.p, "mermaid-modal", "mermaid-modal-chrome", "Expanded diagram")
        .card_key("mermaid-modal-card")
        .actions_keys("mermaid-modal-actions", "mermaid-modal-actions-zone")
        .width(card_w)
        .pin_actions(is_copied)
        .anchor(focus_anchor)
        .action(zoom_out_btn)
        .action(zoom_reset_btn)
        .action(zoom_in_btn)
        .action(copy_btn);
    if can_edit {
        let edit_btn = mini_button(v.p, "mermaid-modal-edit", &icons::PENCIL, "Edit block", None)
            .control(move |s: &mut App, tx| s.in_view(&sc, |s| s.open_sheet_at(Some(line_at), crate::sheet::Scope::Block, tx)));
        card = card.action(edit_btn);
    }
    let card = card.close(close_btn).build(header, body, footer);
    Card { el: card, plane: Some(col().center()) }
}

#[cfg(test)]
mod tests {
    use rune::{Key, KeyEvent, Mods};

    const DT: f64 = 1.0 / 60.0;

    #[test]
    fn mermaid_renders_toggles_source_expands_zoomable_modal_and_falls_back_on_invalid() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-pmd06-mermaid-{}", std::process::id()));
        let md = "\
# Diagrams

```mermaid
flowchart LR
  A[Write] --> B[Preview]
```

```mermaid
not_a_valid_diagram_type
  hello ???
```
";
        let (mut rt, _) = crate::bench::open(&dir, md, crate::app::Mode::Preview);
        rt.on_key = Some(crate::keys::on_key);
        rt.poll = Some(|s, t, tx| s.poll(t, tx));
        rt.set_viewport((1280.0, 800.0), 1.0);
        rt.set_full_keyboard_access(true);
        for _ in 0..12 {
            rt.frame(DT);
        }

        // 1. Valid mermaid block renders diagram card + drawing with no floating mini_bar; invalid mermaid falls back to plain code block.
        let els = rt.elements();
        assert!(els.iter().any(|e| e.key.as_deref() == Some("mermaid-card:2")), "valid mermaid renders diagram card");
        assert!(els.iter().any(|e| e.key.as_deref() == Some("mermaid-drawing:2")), "valid mermaid renders drawing");
        assert!(els.iter().all(|e| e.key.as_deref() != Some("mermaid-actions:2")), "no floating mini_bar on mermaid diagram");
        assert!(els.iter().all(|e| e.key.as_deref() != Some("mermaid-card:7")), "invalid mermaid falls back cleanly to code block");

        // 2. Toggle to source view via right-click block menu (`menu-mermaid-toggle`).
        rt.update(|s, tx| s.open_menu(crate::layer::MenuOf::Block(2), (300.0, 200.0), tx));
        for _ in 0..4 {
            rt.frame(DT);
        }
        let toggle_pt = rt.find("menu-mermaid-toggle").expect("menu-mermaid-toggle in right-click menu");
        rt.pointer_move(toggle_pt.0, toggle_pt.1);
        rt.pointer_down(toggle_pt.0, toggle_pt.1);
        rt.pointer_up(toggle_pt.0, toggle_pt.1);
        for _ in 0..6 {
            rt.frame(DT);
        }
        let shows_src = rt.state.mermaid_shows_source(2);
        assert!(shows_src, "menu-mermaid-toggle must set mermaid_shows_source(2)");
        let els_src = rt.elements();
        assert!(
            els_src.iter().all(|e| e.exiting || e.key.as_deref() != Some("mermaid-drawing:2")),
            "source toggle hides drawing"
        );

        // 3. Toggle back to diagram view via right-click block menu.
        rt.update(|s, tx| s.open_menu(crate::layer::MenuOf::Block(2), (300.0, 200.0), tx));
        for _ in 0..4 {
            rt.frame(DT);
        }
        let toggle_back = rt.find("menu-mermaid-toggle").expect("menu-mermaid-toggle Show diagram");
        rt.pointer_move(toggle_back.0, toggle_back.1);
        rt.pointer_down(toggle_back.0, toggle_back.1);
        rt.pointer_up(toggle_back.0, toggle_back.1);
        for _ in 0..6 {
            rt.frame(DT);
        }
        assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("mermaid-drawing:2")), "toggle returns to diagram");

        // 4. Expand into zoomable MiniCard modal via right-click block menu (`menu-mermaid-expand`).
        rt.update(|s, tx| s.open_menu(crate::layer::MenuOf::Block(2), (300.0, 200.0), tx));
        for _ in 0..4 {
            rt.frame(DT);
        }
        let exp_pt = rt.find("menu-mermaid-expand").expect("menu-mermaid-expand");
        rt.pointer_move(exp_pt.0, exp_pt.1);
        rt.pointer_down(exp_pt.0, exp_pt.1);
        rt.pointer_up(exp_pt.0, exp_pt.1);
        for _ in 0..16 {
            rt.frame(DT);
        }
        let els_modal = rt.elements();
        assert!(els_modal.iter().any(|e| !e.exiting && e.key.as_deref() == Some("mermaid-scrim")), "mermaid-scrim");
        let zoom0 = els_modal.iter().find(|e| e.key.as_deref() == Some("mermaid-modal-zoom")).and_then(|e| e.text.clone());
        assert_eq!(zoom0.as_deref(), Some("100%"));
        let draw0 = els_modal.iter().find(|e| e.key.as_deref() == Some("mermaid-modal-drawing")).expect("modal drawing").rect;

        // 5. Press `+` to zoom in to 125% and verify drawing grows, then `0` to reset to 100%.
        rt.key(KeyEvent { key: Key::Text("+".into()), mods: Mods::default() });
        for _ in 0..24 {
            rt.frame(DT);
        }
        let els_z1 = rt.elements();
        let zoom1 = els_z1.iter().find(|e| e.key.as_deref() == Some("mermaid-modal-zoom")).and_then(|e| e.text.clone());
        assert_eq!(zoom1.as_deref(), Some("125%"));
        let draw1 = els_z1.iter().find(|e| e.key.as_deref() == Some("mermaid-modal-drawing")).expect("modal drawing zoomed").rect;
        assert!(draw1[2] > draw0[2] + 30.0, "zooming in enlarges vector diagram: {} -> {}", draw0[2], draw1[2]);

        rt.key(KeyEvent { key: Key::Text("0".into()), mods: Mods::default() });
        rt.frame(DT);
        let zoom2 = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("mermaid-modal-zoom")).and_then(|e| e.text);
        assert_eq!(zoom2.as_deref(), Some("100%"));

        // 6. Esc dismisses immediately.
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        rt.frame(DT);
        assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("mermaid-scrim")));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
