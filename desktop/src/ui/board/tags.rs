use super::*;

/// Quiet board progress summary (tabular `done of total done` + `96 × 2 pt` segmented hairline
/// rail, `P-BRD-06`) in the right side of the board header, led by the soloed tag as a chip whose
/// `×` shows every card again (BRD-009). Board view controls (`Hide done`, `Swimlanes`, `Tags`)
/// live in the top bar's mode-specific section (`ui::titlebar`).
pub(super) fn board_controls_el(rc: &RenderCtx, model: &board::Board) -> Option<El> {
    let (done, total) = model.stats(rc.t);
    if total == 0 {
        return None;
    }
    let c = &rc.cx.look.c;
    let summary = progress_summary(
        rc.v.p,
        rc.key("board-progress"),
        done,
        total,
        c.faint,
        ProgressRailSize::Md,
        format!("{done} of {total} tasks done"),
    );
    let Some(solo) = rc.v.s.board_filters_of(rc.v.view).tag_filter.map(str::to_string) else { return Some(summary) };
    let sc = rc.scope();
    let chip = TagBadge::tag(rc.v.p, solo.clone())
        .key(rc.key("board-solo-tag"))
        .on_surface(c.bg)
        .removable(rc.key("board-solo-clear"), format!("Show all tags, not only {solo}"), move |s: &mut App, tx| {
            s.in_view(&sc, |s| s.board_toggle_tag_filter(&solo, tx))
        });
    Some(row().gap(space::PX_12).center_y().child(chip).child(summary))
}

/// The board's Tags menu (`MenuOf::BoardTags`, BRD-009), a 1-column menu layer hanging under
/// the top bar's `board-tags-btn` with its right edge on `at`, the button's bottom-right corner:
/// it shows or hides each tag (controlling displayed cards and swimlanes) and sets the swimlane
/// order (by dragging a row's grip, or Alt+Up and Alt+Down on the focused row). As a menu it
/// takes the keyboard when it opens, with the first tag row focused; Up and Down move through
/// its rows, Space or Enter toggles one, and a footer names those keys.
pub(in crate::ui) fn tags_menu(v: V, key: &str, at: (f32, f32)) -> El {
    let p = v.p;
    let s = v.s;
    let sc = v.scope();
    let b = v.board();
    let look = super::board_look(v, v.vw);
    let c = &look.c;
    let (t, model) = s.board_model_of(v.view);
    let ordered_tags = s.board_ordered_tags_of(v.view, &t, &model);
    let filters = s.board_filters_of(v.view);
    let reduced = crate::motion::reduced();
    let glide = glide_spring(reduced);
    let base_px = v.view.and_then(|sp| sp.size_override).unwrap_or(s.settings().size as f32);
    let outer_pad = page::r(base_px * 16.0 / 14.0);
    let menu_w: f32 = 252.0;

    // Kept inside the board's view (or window for non-Primary canvas/peek/beside views).
    let (left, top, max_h) = {
        let view = b.layout.borrow().view;
        let (vx, vy, vw, vh) = if v.is_primary() && view[2] > 0.0 {
            (view[0], view[1], view[2], view[3])
        } else {
            (0.0, 0.0, v.vw, v.vh)
        };
        let x = (at.0 - menu_w).clamp(vx + outer_pad, (vx + vw - menu_w - outer_pad).max(vx + outer_pad));
        let y = (at.1 + space::PX_8).max(vy + space::PX_4);
        (x, y, (vy + vh - y - outer_pad).max(140.0))
    };

    let mut head_row = row()
        .w_full()
        .h(size::CONTROL_BAR)
        .pl(space::PX_8)
        .pr(0.0)
        .center_y()
        .child(styles::caption("Tags", true, p))
        .child(el().grow(1.0));
    if filters.has_tag_filtering()
        && let Some(first) = ordered_tags.first()
    {
        let first_row = format!("board-tag-host:{first}");
        let sc_reset = sc.clone();
        head_row = head_row.child(
            super::super::components::Button::ghost_accent(p, "board-tags-reset", "Show all")
                .sm()
                .aria_label("Show all tags")
                .on_press(move |s: &mut App, tx| {
                    s.in_view(&sc_reset, |s| s.board_reset_tag_filters());
                    // The button goes as the filters clear: the first row keeps the keyboard.
                    tx.focus(first_row.clone(), tx.focus_visible());
                }),
        );
    }

    let active_drag = b.tag_drag.as_ref().filter(|td| td.moved);
    let dragging_any = active_drag.is_some();

    let sc_list = sc.clone();
    let mut order_list = col()
        .key("board-tags-order")
        .w_full()
        .gap(space::GAP_MICRO)
        .motion(glide)
        .child_exit(Transition::none())
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_list, |s| s.board_tags_list_laid_out(r, tx)));

    let sc_slot = sc.clone();
    let tag_slot_space = |h: f32| {
        let sc_s = sc_slot.clone();
        el().key("board-tag-slot-space")
            .w_full()
            .h(h.max(size::MENU_ROW))
            .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_s, |s| s.board_tag_slot_laid_out(r, tx)))
            .inert()
    };

    let mut slot_placed = false;
    let mut rest_k = 0usize;
    let mut held_overlay: Option<El> = None;

    for (idx, tag) in ordered_tags.iter().enumerate() {
        let checked = s.board_tag_is_visible_of(v.view, tag);
        let card_n = model.tag_card_count(&t, Some(tag), filters.hide_done);
        let is_held = active_drag.is_some_and(|td| td.tag.eq_ignore_ascii_case(tag));
        let tg_drag = tag.clone();

        if is_held {
            let td = active_drag.expect("checked above");
            let sc_hdrag = sc.clone();
            // Keep drag capture alive out of flow while the row lifts into the floating overlay.
            order_list = order_list.child(
                el().key(format!("board-tag-host:{tag}"))
                    .focusable(true)
                    .pin(Some(0.0), Some(0.0), None, None)
                    .size(0.0, 0.0)
                    .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
                        s.in_view(&sc_hdrag, |s| s.board_tag_row_drag(&tg_drag, d, tx))
                    }),
            );

            let origin_y = b.layout.borrow().tag_list_origin[1];
            let base_y = td.start_y - td.grab_y - origin_y;
            let lifted = row()
                .key("board-tag-held")
                .pin(Some(0.0), Some(base_y), None, None)
                .w(td.row_w.max(120.0))
                .h(td.row_h.max(size::MENU_ROW))
                .px(space::PX_8)
                .gap(space::PX_6)
                .center_y()
                .radius(radius::CONTROL)
                .fill(p.bg)
                .border(1.5, c.accent)
                .border_layout()
                .live_offset(&b.tag_drag_offset)
                .paint_order(20)
                .inert()
                .child(icon(&icons::GRIP, 12.0).color(c.accent))
                .child(checkbox_box(p, checked))
                .child(TagBadge::tag(p, tag.clone()).el())
                .child(el().grow(1.0))
                .child(text(card_n.to_string()).font(styles::small().features(styles::INTER_FEATURES_TNUM)).color(c.faint));
            held_overlay = Some(Elevation::Popup.apply(lifted, p, 1.0));
            continue;
        }

        if let Some(td) = active_drag
            && td.target_idx == rest_k
        {
            order_list = order_list.child(tag_slot_space(td.row_h));
            slot_placed = true;
        }
        rest_k += 1;

        let tg_toggle = tag.clone();
        let tg_layout = tag.clone();
        let tg_keys = tag.clone();

        let toggle_area = row()
            .key(format!("board-tag-toggle:{tag}"))
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .h_full()
            .center_y()
            .gap(space::PX_8)
            .cursor(rune::Cursor::Pointer)
            .child(checkbox_box(p, checked))
            .child(TagBadge::tag(p, tag.clone()).el())
            .child(el().grow(1.0))
            .child(text(card_n.to_string()).font(styles::small().features(styles::INTER_FEATURES_TNUM)).color(c.faint));

        let drag_area = row()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .h_full()
            .center_y()
            .gap(space::PX_6)
            .child(
                el().key(format!("board-tag-grip:{tag}"))
                    .cursor(rune::Cursor::Grab)
                    .child(icon(&icons::GRIP, 12.0).color(c.faint)),
            )
            .child(toggle_area);

        let sc_row = sc.clone();
        let sc_tog = sc.clone();
        let sc_drg = sc.clone();
        let sc_key = sc.clone();
        let row_el = row()
            .key(format!("board-tag-row:{tag}"))
            .w_full()
            .h(size::MENU_ROW)
            .px(space::PX_8)
            .gap(space::PX_6)
            .center_y()
            .radius(radius::CONTROL)
            .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_row, |s| s.board_tag_row_laid_out(&tg_layout, r, tx)))
            .child(drag_area);

        // The host is the menu item: it takes the keyboard (the first one as the menu opens),
        // Space or Enter toggles it, and Alt+Up or Alt+Down moves it one place.
        let mut host = el()
            .key(format!("board-tag-host:{tag}"))
            .w_full()
            .radius(radius::CONTROL)
            .focusable(true)
            .role("checkbox")
            .checked(checked)
            .label(format!("Toggle {tag} tag"))
            .on_press(move |s: &mut App| s.in_view(&sc_tog, |s| s.board_toggle_tag_visible(&tg_toggle)))
            .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc_drg, |s| s.board_tag_row_drag(&tg_drag, d, tx)))
            .on_key(move |s: &mut App, ev: &rune::KeyEvent, _| {
                let dir = match ev.key {
                    rune::Key::Up => -1,
                    rune::Key::Down => 1,
                    _ => return false,
                };
                if ev.mods != (rune::Mods { alt: true, ..rune::Mods::default() }) {
                    return false;
                }
                s.in_view(&sc_key, |s| s.board_move_tag_order(&tg_keys, dir));
                true
            })
            .child(row_el);
        if idx == 0 {
            host = host.autofocus();
        }
        if !dragging_any {
            host = Highlight::menu(p).apply(host);
        }
        order_list = order_list.child(host);
    }

    if let Some(td) = active_drag {
        if !slot_placed {
            order_list = order_list.child(tag_slot_space(td.row_h));
        }
        if let Some(sr) = b.layout.borrow().tag_slot_rel {
            order_list = order_list.child(
                super::super::components::drop_zone(p, "board-tag-slot", radius::CONTROL, 0.10, 0.55)
                    .pin(Some(sr[0]), Some(sr[1]), None, None)
                    .size(sr[2], sr[3].max(size::MENU_ROW))
                    .live_rect(b.tag_slot_live.smooth(glide))
                    .transition(slot_transition(reduced))
                    .paint_order(6),
            );
        }
        if let Some(held) = held_overlay {
            order_list = order_list.child(held);
        }
    }

    let mut list = col()
        .key("board-tags-list")
        .w_full()
        .gap(space::GAP_MICRO)
        .child(order_list);

    if model.has_untagged(&t) {
        let untagged_checked = s.board_untagged_is_visible_of(v.view);
        let untagged_n = model.tag_card_count(&t, None, filters.hide_done);
        let untagged_badge = super::super::components::TagBadge::new(p, "Untagged")
            .tone(super::super::components::TagTone::Neutral)
            .el();
        let sc_untagged = sc.clone();
        list = list
            .child(el().w_full().h(super::super::tokens::border::HAIRLINE).my(space::PX_4).fill(c.hairline))
            .child(Highlight::menu(p).apply(
                row()
                    .key("board-tag-toggle:untagged")
                    .w_full()
                    .h(size::MENU_ROW)
                    .px(space::PX_8)
                    .gap(space::PX_6)
                    .center_y()
                    .radius(radius::CONTROL)
                    .focusable(true)
                    .cursor(rune::Cursor::Pointer)
                    .role("checkbox")
                    .checked(untagged_checked)
                    .label("Toggle untagged cards")
                    .on_press(move |s: &mut App| s.in_view(&sc_untagged, |s| s.board_toggle_untagged_visible()))
                    .child(el().w(12.0))
                    .child(
                        row()
                            .grow(1.0)
                            .min_w(0.0)
                            .center_y()
                            .gap(space::PX_8)
                            .child(checkbox_box(p, untagged_checked))
                            .child(untagged_badge)
                            .child(el().grow(1.0))
                            .child(text(untagged_n.to_string()).font(styles::small().features(styles::INTER_FEATURES_TNUM)).color(c.faint)),
                    ),
            ));
    }

    let list_scroll = col()
        .w_full()
        .max_h((max_h - 68.0).max(80.0))
        .scroll(ScrollSpec { stick_bottom: false })
        .child(list);

    // The keys the rows take: Space toggles, Alt+Up and Alt+Down move the focused tag.
    let mut foot = row()
        .key("board-tags-foot")
        .w_full()
        .px(0.0)
        .pt(space::PX_8)
        .pb(0.0)
        .gap(space::PX_12)
        .center_y()
        .child(super::super::components::key_hint(p, "Space", "Toggle", p.mute));
    if ordered_tags.len() > 1 {
        foot = foot.child(
            row()
                .gap(space::PX_4)
                .center_y()
                .child(super::super::components::kbd(p, "Alt+Up"))
                .child(super::super::components::key_hint(p, "Alt+Down", "Reorder", p.mute)),
        );
    }

    popup_frame(
        col()
            .key(key)
            .w(menu_w)
            .padding(space::PAD_CARD_COMPACT)
            .radius(radius::DIALOG)
            .role("menu")
            .label("Board tags")
            .focus_group()
            .child(head_row)
            .child(el().w_full().h(super::super::tokens::border::HAIRLINE).my(space::PX_4).fill(c.hairline))
            .child(list_scroll)
            .child(foot),
        p,
    )
    .absolute(left, top)
}

