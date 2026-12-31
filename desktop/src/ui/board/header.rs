use super::*;

const TITLE_ROW_H: f32 = 32.0;

/// How far a board's content is from the sides of its pane in each layout, at rest.
pub(super) fn board_side(rc: &RenderCtx, model: &board::Board, outer_pad: f32) -> f32 {
    // The width the pane is going to, not the last one laid out: a side that came a frame late would
    // cut a sliding panel's motion short.
    let view_w = match rc.v.view {
        Some(sp) => sp.size[0],
        None => super::super::editor::doc_width(rc.v),
    };
    match rc.v.s.board_layout_of(rc.v.view) {
        board::Layout::Strips => ((view_w - strips_max_w(rc.cx.look.b)) * 0.5).min(page::BOARD_INSET_MAX).max(outer_pad),
        _ => page::board_inset(view_w, model.columns.len(), outer_pad),
    }
}

/// The room over a board's header, or over its columns without one, so its ink is `side` from the
/// pane's top edge too (BRD-007). `ink` is how far under the room the ink starts. The title bar's
/// height counts as room where the board has one.
pub(super) fn board_top_pad(rc: &RenderCtx, side: f32, outer_pad: f32, ink: f32) -> f32 {
    if rc.v.is_primary() && !rc.v.focus() {
        (side - super::super::titlebar::BAR_H - ink).max(outer_pad).ceil()
    } else {
        (side - ink).max(0.0).ceil()
    }
}

/// From the top of a row `h` tall to the capitals of the text of `size` centred in it. Inter's
/// capitals stand in the middle of their line.
fn caps_in(h: f32, size: f32) -> f32 {
    const CAP: f32 = 0.7275;
    (h - CAP * size) * 0.5
}

/// Collapsible H1 board title displayed at the top of the Kanban canvas, paired with the quiet
/// progress summary on the right. For boards without an H1 heading, displays the quiet summary
/// alone when the board has tasks.
pub(super) fn board_header_el(
    rc: &RenderCtx,
    doc: &crate::blocks::Doc,
    model: &board::Board,
    col_w: f32,
    col_gap: f32,
    outer_pad: f32,
    side: f32,
) -> Option<El> {
    // Lens and Strips centre their content, and the header with it. The others hold it at the side.
    let (header_cap, px) = match rc.v.s.board_layout_of(rc.v.view) {
        board::Layout::Strips => (Some(strips_max_w(rc.cx.look.b)), outer_pad),
        board::Layout::Lens if model.has_headings() => (Some(super::lens::lens_header_max_w(rc, model, outer_pad)), outer_pad),
        _ => (None, side),
    };
    let controls = board_controls_el(rc, model);
    let Some(h_node) = model.header else {
        let count = styles::small();
        let count_h = rune::text::measure("0", &[], count, None).1;
        return controls.map(|ctrl| {
            let mut inner = row().w_full().center_y().child(el().grow(1.0)).child(ctrl);
            if let Some(mw) = header_cap {
                inner = inner.max_w(mw);
            }
            col().key(rc.key("board-header"))
                .w_full()
                .items_center()
                .px(px)
                .pt(board_top_pad(rc, side, outer_pad, caps_in(count_h, count.size)))
                .pb(space::PX_8)
                .child(inner)
        });
    };
    let (_, preamble) = board::header_preamble(doc, rc.t, model)?;
    let c = &rc.cx.look.c;
    let b = rc.cx.look.b;
    let n = &rc.t.nodes[h_node];
    let has_preamble = !preamble.is_empty();
    let is_expanded = has_preamble && rc.v.s.board_header_expanded_of(rc.v.view);
    let max_body_w = header_cap.unwrap_or(3.0 * col_w + 2.0 * col_gap);
    let view = rc.v.board().layout.borrow().view;
    let avail_w = if view[2] > 0.0 {
        (view[2] - 2.0 * px).max(160.0)
    } else {
        (rc.v.vw - 2.0 * px).max(160.0)
    };
    let body_w = avail_w.min(max_body_w);
    let hover_anim = rc.hover_anim();

    let title_st = map_app::style(Tier::Root, b, rc.cx.look.family, rc.cx.look.mono);
    let mut rich = ui_map::label(rc.cx, n, title_st, c.strong);
    if let Some(f) = rc.find {
        rich.marks = find_marks(c, &rich.text, f, h_node);
    }
    let title_el = rich
        .el(title_st, c.strong, None)
        .key(rc.key("board-title"))
        .focusable(false)
        .wrap_anywhere()
        .shrink()
        .min_w(0.0);

    let title_h = rune::text::measure("0", &[], title_st, None).1 + if has_preamble { 2.0 * space::PX_2 } else { 0.0 };
    let top_pad = board_top_pad(rc, side, outer_pad, caps_in(title_h.max(TITLE_ROW_H), title_st.size));

    let mut title_row = row()
        .key(rc.key("board-title-row"))
        .self_start()
        .min_h(TITLE_ROW_H)
        .max_w(max_body_w)
        .gap(space::PX_6)
        .center_y()
        .radius(radius::CONTROL);

    if has_preamble {
        let fold_lbl = if is_expanded { "Fold board notes" } else { "Unfold board notes" };
        let sc_p = rc.scope();
        let sc_k = rc.scope();
        let sc_r = rc.scope();
        let fold_btn = super::super::components::IconButton::disclosure(rc.v.p, rc.key("board-title-fold"), is_expanded, fold_lbl)
            .zone(crate::ui::tokens::Zone::Page)
            .tint(c.readable_dim(), c.text)
            .cursor_pointer(true)
            .focus_stop()
            .on_press(move |s: &mut App, tx| s.in_view(&sc_p, |s| s.board_toggle_header_fold(tx)))
            .on_key(move |s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx| {
                if ev.mods != rune::Mods::default() {
                    return false;
                }
                s.in_view(&sc_k, |s| match &ev.key {
                    rune::Key::Right | rune::Key::Text(_) if matches!(&ev.key, rune::Key::Right) || matches!(&ev.key, rune::Key::Text(t) if t == "]") => {
                        s.board_set_header_expanded(true);
                        true
                    }
                    rune::Key::Left | rune::Key::Text(_) if matches!(&ev.key, rune::Key::Left) || matches!(&ev.key, rune::Key::Text(t) if t == "[") => {
                        s.board_set_header_expanded(false);
                        true
                    }
                    rune::Key::Up | rune::Key::Down | rune::Key::Enter => {
                        s.board_toggle_header_fold(tx);
                        true
                    }
                    rune::Key::Text(t) if t == "f" => {
                        s.board_toggle_header_fold(tx);
                        true
                    }
                    _ => false,
                })
            });
        // Shift the 24 pt chevron target left by 6 pt so its 12 pt glyph sits flush on `px`
        // (the column container edge) and the title starts at `px + 20 pt` (flush with the
        // column header bar and card title text).
        title_row = title_row
            .ml(-space::PX_6)
            .py(space::PX_2)
            .pr(space::PX_8)
            .gap(space::PX_2)
            .cursor(rune::Cursor::Pointer)
            .hover(c.hover)
            .hover_motion(hover_anim, hover_anim)
            .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_r, |s| s.board_toggle_header_fold(tx)))
            .child(fold_btn)
            .child(title_el);
    } else {
        title_row = title_row.child(title_el);
    }

    let mut head_line = row()
        .w_full()
        .center_y()
        .flex_wrap()
        .gap(space::PX_12)
        .child(title_row);
    if let Some(ctrl) = controls {
        head_line = head_line.child(el().grow(1.0)).child(ctrl);
    }

    let sub_t = rc.sub_transition();
    let indent_x = size::CONTROL_BAR - space::PX_6 + space::PX_2;
    let body_inner_w = (body_w - indent_x).max(120.0);
    let max_body_h = if view[3] > 0.0 {
        (view[3] * 0.45).max(140.0)
    } else {
        (rc.v.vh * 0.40).max(140.0)
    };
    let body_wrap = is_expanded.then(|| {
        let rendered = super::super::preview::render_blocks_ui(rc.v, doc, &preamble, body_inner_w);
        col()
            .key(rc.key("board-title-body"))
            .w(body_w)
            .max_w(max_body_w)
            .pl(indent_x)
            .pt(space::PX_8)
            .pb(space::PX_8)
            .max_h(max_body_h)
            .scroll(ScrollSpec { stick_bottom: false })
            .scroll_fade(super::super::main_edge_scroll_fade())
            .scroll_margin(COL_FADE)
            .transition(sub_t)
            .child(rendered)
    });

    let body_clip = el()
        .key(rc.key("board-title-clip"))
        .w_full()
        .clip_soft(0.0)
        .motion(rc.glide_spring())
        .child_exit(sub_t)
        .children(body_wrap);

    let mut inner = col()
        .w_full()
        .child_exit(Transition::none())
        .child(head_line)
        .child(body_clip);
    if let Some(mw) = header_cap {
        inner = inner.max_w(mw);
    }

    Some(
        col()
            .key(rc.key("board-header"))
            .w_full()
            .items_center()
            .pt(top_pad)
            .px(px)
            .pb(space::PX_8)
            .child_exit(Transition::none())
            .child(inner),
    )
}

