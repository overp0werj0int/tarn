//! The edit sheet (`behavior/edit-sheet.md`, SHEET-015 to SHEET-031) and Board card mini window:
//! one shared modal layer (`Layer::Sheet`) built with `components::MiniCard`.
//!
//! - Standard Edit Sheet (`sh.card.is_none()`): opens directly in editing mode on one block, with
//!   the blocks before and after it faint until the caret is in them, and a hover-revealed
//!   top-right icon mini-bar (header & footer hover).
//! - Board Card Mini Window (`sh.card.is_some()`): opens on a card click / `Enter` in Preview mode
//!   showing the rendered content under the task node (`ui::preview::render_blocks`), or directly in
//!   Edit mode via `e`/`F2`, sharing the exact same `MiniCard` chrome, editor, and save pipeline.
//!
//! Both edit in Tarn's Edit view (`super::wysiwym`) and show Markdown source on Ctrl+E (SHEET-051),
//! with the formatting mini-bar at the header's left (SHEET-052).

use std::ops::Range;

use rune::text::Span;
use rune::{Color, El, Key, KeyEvent, ScrollFade, ScrollSpec, TextHighlight, Tx, col, el, icon, row, text, text_input};

use super::V;
use super::components::{
    Button, Control, MAX_SUBTASK_DOTS, MINI_BAR_GAP, MINI_BAR_PX, MINI_CARD_BAR_INSET, MINI_CARD_FOOTER_H,
    MINI_CARD_HEADER_H, MINI_CARD_PAD, MiniCard, ProgressRailSize, TagBadge, branch_bar, dots, key_hint, mini_bar, mini_button, progress_summary, status_toggle,
    subtask_progress, task_progress_color,
};
use super::icons;
use super::layer::Card;
use super::map as ui_map;
use super::preview::{Cx, look_ui_at};
use super::styles;
use super::tokens::{size, space};
use crate::app::App;
use crate::blocks::Task;
use crate::board;
use crate::keymap::Ctx;
use crate::layer::MenuOf;
use crate::map_app::{self, Tier};
use crate::page::r;
use crate::roles::Roles;
use crate::sheet::{CardView, EDITOR, FOCUS_TOP, Scope, Sheet};
use crate::theme;

const PAD_X: f32 = MINI_CARD_PAD;
const HEADER_H: f32 = MINI_CARD_HEADER_H;
const BODY_PY: f32 = space::PX_4;
/// How faint the blocks beside the one the sheet was opened for are (SHEET-026).
pub(super) const NEIGHBOUR: f32 = 0.55;
/// The room over and under the text inside the scroll area.
const TEXT_PY: f32 = space::PX_12;
const FOOTER_H: f32 = MINI_CARD_FOOTER_H;
const FADE: f32 = space::SCROLL_FADE_DIALOG;
/// Matches the 20 pt height of the footer's `kbd` key caps.
const KEY_ROW: f32 = 20.0;

/// The edit sheet or Board card mini window, a modal card in the middle of the window (`super::layer`).
pub(super) fn sheet(v: V, sh: &Sheet) -> Card {
    if let Some(card) = sh.card {
        return card_sheet(v, sh, card);
    }
    edit_sheet(v, sh)
}

/// The editor of the edit sheet and the card window, in its scroll area: Tarn's Edit view on the
/// draft, or the draft's Markdown source (SHEET-051).
fn sheet_editor(v: V, sh: &Sheet, measure: f32, gutter: f32, limit: f32) -> El {
    let limit = limit.min(focus_height(v, sh)).max(90.0);
    let input = if sh.source {
        source_field(v, sh, measure, gutter)
    } else {
        super::wysiwym::wysiwym(v.with_view(&sh.edit_view([measure, limit]))).w(measure).max_w_full()
    };
    let scroll_state = sh.scroll.clone();
    let opened = sh.opened.clone();
    let mut area = col()
        .key("sheet-scroll")
        // A table's handles stand half outside the text (WR-232), and the scroll area clips.
        .mx(-PAD_X)
        .px(PAD_X)
        .min_h(90.0)
        .max_h(limit)
        .scroll(ScrollSpec { stick_bottom: false })
        .scroll_fade(ScrollFade::strength(FADE).full_at(0.5).linear())
        .scroll_margin(FADE)
        .on_scroll_offset(move |at| {
            let (by_hand, _, t) = rune::scroll_watch_state();
            if by_hand {
                opened.set(None);
            }
            let mut st = scroll_state.get();
            st.on_offset([at.offset[1], at.max[1], at.viewport[1], at.viewport[0]], by_hand, t);
            scroll_state.set(st);
        });
    if !sh.source {
        area = area.on_press(|s: &mut App, tx: &mut Tx| s.sheet_press_below(tx));
    }
    let mut pad = el().key("sheet-pad").w_full().py(TEXT_PY).child(input);
    if sh.focus().is_some() {
        pad = pad.on_layout_tx(|s: &mut App, [_, y, _, h], tx| {
            s.sheet_placed(|p| (p.start, p.all) = (y, h), tx);
        });
    }
    area.child(pad)
}

/// The tallest the scroll area gets: room for the blocks the sheet was opened for and about three
/// lines of the ones beside them, which scroll (SHEET-019, SHEET-023).
fn focus_height(v: V, sh: &Sheet) -> f32 {
    let p = sh.place.get();
    if sh.source || sh.focus().is_none() || p.all <= 0.0 || p.end <= p.top {
        return f32::INFINITY;
    }
    let peek = v.s.sheet_peek();
    // One that would lose only a line shows whole.
    let room = |h: f32| if h <= 1.4 * peek { h } else { peek };
    r(room(p.top - p.start) + (p.end - p.top) + room(p.start + p.all - p.end))
}

/// Marks where the blocks the sheet was opened for start in its Edit view, `gap` above their text.
pub(super) fn focus_top(gap: f32) -> El {
    el().w_full().h(0.0).child(
        el().key(FOCUS_TOP)
            .pin(Some(0.0), Some(gap), Some(0.0), None)
            .h(0.0)
            .inert()
            .on_layout_tx(|s: &mut App, [_, y, ..], tx| s.sheet_placed(|p| p.top = y, tx)),
    )
}

/// Marks where they end.
pub(super) fn focus_end() -> El {
    el().key("sheet-focus-end")
        .w_full()
        .h(0.0)
        .inert()
        .on_layout_tx(|s: &mut App, [_, y, ..], tx| s.sheet_placed(|p| p.end = y, tx))
}

/// The page's formatting toolbar as a mini-bar at the left of the header, for both of the sheet's
/// views (SHEET-052). Its buttons scroll sideways in a card too narrow for them.
fn format_bar(v: V) -> Option<El> {
    if !v.s.settings().toolbar {
        return None;
    }
    let (doc, caret) = v.s.sheet_field_ref().map_or(("", 0), |e| (e.text.as_str(), e.focus));
    let buttons = row()
        .key("sheet-toolbar-room")
        .shrink()
        .min_w(0.0)
        .gap(MINI_BAR_GAP)
        .center_y()
        .scroll_x()
        .scroll_fade(ScrollFade::strength(FADE).full_at(0.5).linear())
        .children(super::editor::format_buttons(v, "sheet-", true, doc, caret));
    Some(
        super::focus::stop(mini_bar(v.p, "sheet-toolbar"))
            .on_press(|_: &mut App| {})
            .label("Formatting")
            .keeps_text_selection()
            .shrink()
            .min_w(0.0)
            .child(buttons),
    )
}

/// The draft as Markdown source, styled as the writer's Source mode.
fn source_field(v: V, sh: &Sheet, measure: f32, gutter: f32) -> El {
    let s = v.s;
    let c = Roles::new(v.p);
    let style = super::editor::ed_style(v);
    let e = style.size;
    let ink = crate::writer::Ink::new(&c);
    let (spans, strikes, hangs) = s.sheet_spans(&sh.edit.text, e, &ink);
    let layouts = super::editor::line_layouts(&sh.edit.text, &hangs, gutter, style, &spans);
    let spans = match sh.focus() {
        Some(at) => stand_back(spans, &sh.edit.text, &[at, caret_block(&sh.edit)], ink.text),
        None => spans,
    };
    let input = text_input(&sh.edit, style)
        .key(EDITOR)
        .w(measure + gutter)
        .color(ink.text);
    let input = super::editor::writer_caret(input, &c)
        .label("Edit the block")
        .spellcheck(s.settings().spellcheck)
        .spans(spans)
        .strikes(strikes)
        .text_highlights(Vec::<TextHighlight>::new())
        .on_edit(|s: &mut App| s.sheet_field())
        .on_input_change(|s: &mut App, _| s.ac_after_edit(true))
        .on_input_paste(|s: &mut App, content, tx| s.sheet_paste(content, tx))
        .on_input_key(on_sheet_key);
    super::editor::with_edit_menu(input, EDITOR).line_layouts(layouts)
}

/// The bytes between the blank lines around the caret: the block it is in, near enough, so the
/// words being typed are never the faint ones.
fn caret_block(edit: &rune::TextEdit) -> Range<usize> {
    let (text, at) = (edit.text.as_str(), edit.focus.min(edit.text.len()));
    text[..at].rfind("\n\n").map_or(0, |i| i + 2)..text[at..].find("\n\n").map_or(text.len(), |i| at + i)
}

/// `spans` with the text outside `keep` as faint as a neighbour in the Edit view (SHEET-026).
fn stand_back(spans: Vec<Span>, text: &str, keep: &[Range<usize>], ink: Color) -> Vec<Span> {
    let faint = |c: Color| c.alpha(c.a * NEIGHBOUR);
    let mut cuts: Vec<usize> = keep.iter().flat_map(|k| [k.start, k.end]).collect();
    cuts.sort_unstable();
    let mut out = Vec::with_capacity(spans.len() * 2);
    let mut put = |sp: Span| {
        let (mut a, end) = (sp.start as usize, sp.end as usize);
        while a < end {
            let b = cuts.iter().copied().find(|&c| c > a).map_or(end, |c| c.min(end));
            let mut part = Span { start: a as u32, end: b as u32, ..sp.clone() };
            if !keep.iter().any(|k| k.start <= a && b <= k.end) {
                part.color = Some(faint(part.color.unwrap_or(ink)));
            }
            out.push(part);
            a = b;
        }
    };
    let mut at = 0;
    for sp in spans {
        put(Span::new(at, (sp.start as usize).max(at)));
        at = at.max(sp.end as usize);
        put(sp);
    }
    put(Span::new(at, text.len()));
    out
}

/// Shared edit-mode footer: the keys, and Modified at the right.
fn edit_footer(v: V, sh: &Sheet, dirty: bool) -> El {
    let c = Roles::new(v.p);
    let key_of = |id: &str| v.s.keymap.label(id);
    let (id, name) = if sh.source { ("app.mode-edit", "Edit") } else { ("app.mode-source", "Source") };
    let mut hints = row()
        .key("sheet-keys")
        .min_h(KEY_ROW)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(space::PX_12)
        .center_y()
        .child(key_hint(v.p, key_of("sheet.save"), "Save", c.faint))
        .child(key_hint(v.p, key_of(id), name, c.faint));
    if dirty {
        hints = hints.child(el().grow(1.0)).child(
            text("Modified")
                .key("sheet-dirty")
                .font(styles::sans(styles::scale::SMALL, styles::weight::MEDIUM))
                .color(c.accent),
        );
    }
    hints
}

/// Shared icon-only mini-bar actions for edit mode: `(leading, close)` so `×` is always rightmost
/// (`[✓ Save] [× Cancel/Discard]` normally, `[Copy] [× Close]` on conflict).
fn edit_actions(v: V, dirty: bool, armed: bool) -> (El, El) {
    let c = Roles::new(v.p);
    let refused = v.s.sheet_refused();
    let cancel_lbl = if armed {
        "Discard"
    } else if refused {
        "Close"
    } else {
        "Cancel"
    };
    let cancel_tint = armed.then_some((c.readable_err(), c.readable_err()));
    let close_btn = mini_button(v.p, "sheet-btn-cancel", &icons::CLOSE, cancel_lbl, cancel_tint)
        .control(|s, tx| s.sheet_escape(tx));
    let leading_btn = if refused {
        mini_button(v.p, "sheet-btn-copy", &icons::COPY, "Copy text", None).control(|s, tx| s.sheet_copy(tx))
    } else {
        let save_tint = dirty.then_some((c.accent, c.accent));
        let mut save_btn = mini_button(v.p, "sheet-btn-save", &icons::CHECK, "Save", save_tint)
            .control(|s, tx| s.sheet_save(tx));
        if !dirty {
            save_btn = save_btn.opacity(super::tokens::state::DISABLED_CONTENT);
        }
        save_btn
    };
    (leading_btn, close_btn)
}

/// Board Card Mini Window: Preview or Edit mode built on the shared `MiniCard` component with
/// hover-revealed top-right icon actions (`[✎] [×]` in Preview, `[✓] [×]` in Edit).
fn card_sheet(v: V, sh: &Sheet, card: CardView) -> Card {
    let s = v.s;
    let c = Roles::new(v.p);
    let style = super::editor::ed_style(v);
    let e = style.size;
    let gutter = 0.0;
    let w = (v.vw - space::DIALOG_MARGIN_BOTH).clamp(360.0, 660.0);
    let inner = (w - 2.0 * PAD_X).max(120.0);
    let avg = crate::page::avg_char(theme::resolve_editor_font(&s.settings().font).family);
    let measure = inner.min(r(avg * e * 66.0)).max(0.0);

    let doc = v.doc();
    let is_map = v.view.map_or(s.mode, |sp| sp.mode) == crate::app::Mode::Map;
    let (tree, model) = if is_map {
        (s.map_tree_of(v.view), None)
    } else {
        let (t, m) = s.board_model_of(v.view);
        (t, Some(m))
    };
    let is_new = card.new_in_column.is_some();
    let node_idx = (!is_new).then(|| tree.find(card.node)).flatten();
    let is_heading_branch = node_idx.is_some_and(|i| {
        matches!(tree.nodes[i].kind, crate::map::NodeKind::Heading { .. } | crate::map::NodeKind::Root)
    });
    let is_col = !is_map && node_idx.is_some_and(|i| !board::is_task(&tree, i) && board::is_heading(&tree, i));
    let is_task = node_idx.is_some_and(|i| board::is_task(&tree, i));
    let is_block_node = is_map
        && node_idx.is_some_and(|i| {
            matches!(
                tree.nodes[i].kind,
                crate::map::NodeKind::Block(_) | crate::map::NodeKind::Footnote { .. } | crate::map::NodeKind::Footnotes
            )
        });
    let show_status_pill = if is_map { is_task } else { !is_col };
    let done = show_status_pill && node_idx.and_then(|i| board::task_state(&tree, i)) == Some(Task::Done);
    let col_info = if let Some(col_id) = card.new_in_column {
        tree.find(col_id).map(|hi| {
            let hn = &tree.nodes[hi];
            (hn.label.clone(), ui_map::branch_color(&c, hn.branch))
        })
    } else if is_map {
        node_idx.map(|i| {
            let n = &tree.nodes[i];
            let branch_col = ui_map::branch_color(&c, n.branch);
            let lbl = if is_heading_branch && !n.children.is_empty() {
                let k = n.children.len();
                if k == 1 { "1 item".to_string() } else { format!("{k} items") }
            } else if let Some(pi) = n.parent {
                let pl = tree.nodes[pi].label.trim();
                if pl.is_empty() {
                    crate::md::base(&sh.rel).to_string()
                } else {
                    pl.to_string()
                }
            } else {
                crate::md::base(&sh.rel).to_string()
            };
            (lbl, branch_col)
        })
    } else if is_col {
        node_idx
            .and_then(|i| model.as_ref().and_then(|m| m.find_column(i).map(|ci| (m, ci))))
            .map(|(m, ci)| {
                let col = &m.columns[ci];
                let hn = &tree.nodes[col.heading];
                let n = col.cards.len();
                let lbl = if n == 1 { "1 card".to_string() } else { format!("{n} cards") };
                (lbl, ui_map::branch_color(&c, hn.branch))
            })
    } else {
        node_idx
            .and_then(|i| {
                model
                    .as_ref()
                    .and_then(|m| m.find_card_column(i).and_then(|ci| m.columns.get(ci)))
            })
            .map(|col| {
                let hn = &tree.nodes[col.heading];
                (hn.label.clone(), ui_map::branch_color(&c, hn.branch))
            })
    };
    let subtask_dots = model
        .as_ref()
        .and_then(|m| node_idx.and_then(|i| m.card(i)))
        .map(|bc| bc.subtask_dots(&tree))
        .unwrap_or_default();

    let dirty = sh.edit.text != sh.orig;
    let armed = sh.armed.as_ref().is_some_and(|(_, txt)| *txt == sh.edit.text);

    let look = look_ui_at(v, inner);
    let cx = Cx::map(v, &look, None);
    let title_st = map_app::style(Tier::Head, look.b, look.family, look.mono);
    let title_ink = if done { c.readable_dim() } else { c.strong };
    // When a tight task card puts an image inside its opening paragraph without a blank line,
    // keep the clean title text before the first image in the header and render the image (plus
    // any trailing lines) in the preview body below.
    let inline_img_split: Option<(Vec<crate::blocks::Run>, crate::blocks::Block)> = (!is_col)
        .then(|| node_idx.and_then(|i| crate::blocks::item_first_paragraph(&doc.blocks, tree.nodes[i].own.start)))
        .flatten()
        .and_then(|bl| {
            let crate::blocks::Kind::Paragraph { runs } = &bl.kind else { return None };
            let first_img = runs.iter().position(|r| r.img.is_some())?;
            let mut head = runs[..first_img].to_vec();
            while head
                .last()
                .is_some_and(|r| r.soft || r.br || (r.img.is_none() && r.link.is_none() && r.t.trim().is_empty()))
            {
                head.pop();
            }
            if let Some(last) = head.last_mut()
                && last.img.is_none()
                && last.link.is_none()
            {
                last.t = last.t.trim_end().to_string();
            }
            head.retain(|r| r.img.is_some() || r.br || !r.t.is_empty());
            let tail = crate::blocks::Block {
                kind: crate::blocks::Kind::Paragraph { runs: runs[first_img..].to_vec() },
                lines: bl.lines.clone(),
                key: bl.key,
                pid: None,
            };
            Some((head, tail))
        });
    // A board card reads as it does on the board (BRD-010): its first source line is the title,
    // the lines after it a body in the text style, and the `#tag`s at either end leave the text
    // for the header's tag chips.
    let face = (!is_map && is_task && !is_new)
        .then(|| match inline_img_split.as_ref() {
            Some((head, _)) => Some(head.clone()),
            None => node_idx.and_then(|i| match &tree.nodes[i].body {
                crate::map::Body::Runs(runs) => Some(runs.clone()),
                _ => None,
            }),
        })
        .flatten()
        .map(|runs| {
            let (first, rest) = match runs.iter().position(|r| r.soft || r.br) {
                Some(k) => (&runs[..k], &runs[k + 1..]),
                None => (&runs[..], &[][..]),
            };
            let (title, mut tags) = board::split_card_edge_tags(first);
            let (body, more) = board::split_card_edge_tags(rest);
            tags.extend(more);
            let mut seen = std::collections::HashSet::new();
            tags.retain(|tg| seen.insert(tg.to_ascii_lowercase()));
            (title, body, tags)
        });
    let title_el = if let Some((title, ..)) = face.as_ref().filter(|(t, ..)| !t.is_empty()) {
        cx.rich(title, super::preview::Tone::top(title_ink, title_st.size, 1.45))
            .el(title_st, title_ink, None)
            .key("card-sheet-title")
            .wrap_anywhere()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
    } else if let Some((head_runs, _)) = inline_img_split.as_ref().filter(|(h, _)| !h.is_empty()) {
        cx.rich(head_runs, super::preview::Tone::top(title_ink, title_st.size, 1.45))
            .el(title_st, title_ink, None)
            .wrap_anywhere()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
    } else if let Some(i) = node_idx {
        ui_map::label(&cx, &tree.nodes[i], title_st, title_ink)
            .el(title_st, title_ink, None)
            .wrap_anywhere()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
    } else {
        text(crate::md::base(&sh.rel).to_string())
            .font(styles::title())
            .color(c.strong)
            .truncate()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
    };

    let nid = card.node;
    let sub_done = subtask_dots.iter().filter(|&&d| d).count();
    let sub_total = subtask_dots.len();
    let card_frac = board::card_progress_fraction(done, sub_done, sub_total);
    let circle_col = task_progress_color(&c, card_frac, c.bg);
    let status_text_col = if done { circle_col } else { c.readable_dim() };
    let sc_status = v.scope();
    let status_pill = status_toggle(
        v.p,
        "card-sheet-task",
        done,
        card_frac,
        is_new.then_some("New task"),
        card.editing,
        circle_col,
        status_text_col,
        move |s: &mut App, tx| {
            s.in_view(&sc_status, |s| {
                if is_map {
                    s.map_toggle_task_id(nid, tx);
                } else {
                    s.board_toggle_task(nid, tx);
                }
            });
        },
    );

    // Hover-revealed top-right icon mini-bar (never text buttons or always-visible close `×`).
    let (leading_btn, close_btn) = if !card.editing {
        let edit_lbl = if is_col {
            "Edit column"
        } else if is_map {
            "Edit node"
        } else {
            "Edit card"
        };
        let edit_btn = mini_button(v.p, "card-sheet-edit", &icons::PENCIL, edit_lbl, None)
            .control(|s: &mut App, tx| s.sheet_enter_edit(tx));
        let close_btn = mini_button(v.p, "sheet-btn-cancel", &icons::CLOSE, "Close", None)
            .control(|s: &mut App, tx| s.close_layer(tx));
        (edit_btn, close_btn)
    } else {
        edit_actions(v, dirty, armed)
    };

    // A task's properties are live (BRD-027): its column (on the map, where it sits) is a pill
    // that opens Move to, its state the status toggle, and on the board its tags are chips with a
    // way into the Tag Picker. Each changes the note and the window shows the result. The row
    // keeps clear of the top-right 2-icon mini-bar.
    let movable = is_task && !is_new;
    let mut meta = row()
        .key("card-sheet-meta")
        .w_full()
        .min_h(size::CONTROL_BAR)
        .flex_wrap()
        .gap(space::PX_10)
        .pr(MiniCard::actions_reserve(2))
        .center_y();
    if let Some((col_name, branch_col)) = col_info {
        let dot_col = Roles::readable_on(branch_col, c.bg, 3.1);
        let place = if movable {
            let open = s.menu().is_some_and(|m| matches!(m.of, MenuOf::BoardMove(id) | MenuOf::MapMove(id) if id == card.node));
            let what = if is_map { "Move to heading" } else { "Move to column" };
            Button::pill(v.p, "card-sheet-column", col_name.clone())
                .sm()
                .fill_bg(v.p.bg)
                .leading(branch_bar(dot_col, 12.0))
                .trailing(icon(&icons::CHEVRON_DOWN, 10.0).color(c.readable_dim()))
                .expanded(open)
                .aria_label(format!("{col_name}, {}", what.to_lowercase()))
                .help(what)
                .disabled(card.editing)
                .truncate()
                .on_press(|s: &mut App, tx| s.sheet_move_menu(tx))
                .shrink()
                .min_w(0.0)
                .drawn_rect_into(&sh.pill)
        } else {
            row()
                .gap(space::PX_6)
                .center_y()
                .shrink()
                .min_w(0.0)
                .child(branch_bar(dot_col, 12.0))
                .child(text(col_name).font(styles::small()).color(c.readable_dim()).truncate())
        };
        meta = meta.child(place);
        if !subtask_dots.is_empty() && subtask_dots.len() <= MAX_SUBTASK_DOTS {
            meta = meta.child(subtask_progress(v.p, &subtask_dots, dot_col, c.readable_dim(), "card-sheet-dots"));
        }
    }
    if show_status_pill {
        meta = meta.child(status_pill);
    }
    if let Some((_, _, tags)) = face.as_ref() {
        for (k, tg) in tags.iter().enumerate() {
            meta = meta.child(TagBadge::tag(v.p, tg.clone()).key(format!("card-sheet-tag:{k}")).el());
        }
        meta = meta.child(
            Button::ghost(v.p, "card-sheet-tags", "Tag")
                .sm()
                .leading(icon(&icons::PLUS, 10.0).color(c.readable_dim()))
                .aria_label("Edit tags")
                .help("Edit tags")
                .disabled(card.editing)
                .on_press(|s: &mut App, tx| s.sheet_tag_picker(tx)),
        );
    }

    // Hidden keyboard focus anchor in Preview mode: `no_focus_ring` prevents the corner square
    // outline artefact when opened via keyboard (`Space`).
    let focus_anchor = el()
        .key("card-sheet-focus")
        .pin(Some(0.0), Some(0.0), None, None)
        .size(1.0, 1.0)
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring();

    let mut owned_blocks: Option<Vec<crate::blocks::Block>> = None;
    let extra_blocks: &[crate::blocks::Block] = if !card.editing {
        if is_col || (is_map && is_heading_branch) {
            if let Some(i) = node_idx {
                let head_end = tree.nodes[i].own.end;
                let span_end = tree.nodes[i].span.end;
                let first = doc.blocks.iter().position(|b| b.lines.start >= head_end && b.lines.start < span_end);
                let last = doc.blocks.iter().rposition(|b| b.lines.start >= head_end && b.lines.start < span_end);
                match (first, last) {
                    (Some(a), Some(b)) if a <= b => &doc.blocks[a..=b],
                    _ => &[],
                }
            } else {
                &[]
            }
        } else if is_block_node {
            if let Some(i) = node_idx {
                if let crate::map::Body::Card(bl) = &tree.nodes[i].body {
                    std::slice::from_ref(bl)
                } else {
                    let found = crate::blocks::find_blocks_in_span(&doc.blocks, &tree.nodes[i].span);
                    if !found.is_empty() {
                        owned_blocks = Some(found);
                    }
                    owned_blocks.as_deref().unwrap_or(&[])
                }
            } else {
                &[]
            }
        } else {
            node_idx
                .and_then(|i| crate::blocks::item_content_blocks(&doc.blocks, tree.nodes[i].own.start))
                .unwrap_or(&[])
        }
    } else {
        &[]
    };
    // In Map mode, a standalone leaf list/task item with no child blocks or inline images reads
    // best as full body prose inside the scrollable preview pane rather than a giant bold header.
    let map_leaf_para = (is_map && !card.editing && !is_heading_branch && !is_block_node && inline_img_split.is_none() && extra_blocks.is_empty())
        .then(|| node_idx.and_then(|i| crate::blocks::item_first_paragraph(&doc.blocks, tree.nodes[i].own.start)))
        .flatten();
    let show_header_title = !card.editing && !is_block_node && map_leaf_para.is_none();

    let body_ink = if done { c.readable_dim() } else { c.text };
    let body_st = map_app::style(Tier::Body, look.b, look.family, look.mono);
    let body_el = face.as_ref().filter(|(_, b, _)| !b.is_empty()).map(|(_, body, _)| {
        cx.rich(body, super::preview::Tone::top(body_ink, body_st.size, 1.45))
            .el(body_st, body_ink, None)
            .key("card-sheet-body")
            .wrap_anywhere()
            .w_full()
    });
    let header = col()
        .key("card-sheet-header")
        .w_full()
        .px(PAD_X)
        .pt(PAD_X)
        .pb(space::PX_8)
        .gap(space::PX_12)
        .child(meta)
        .children(card.editing.then(|| format_bar(v)).flatten().map(|bar| row().ml(-MINI_BAR_PX).child(bar)))
        .children(show_header_title.then_some(title_el))
        .children(show_header_title.then_some(body_el).flatten());

    // Body: switches smoothly with `ui::swap()` between Preview (`ui::preview::render_blocks`)
    // and Edit (`sheet_editor`), using `edit_sheet`'s open, divider-free breathing room.
    let chrome = 96.0 + FOOTER_H + 2.0 * space::PX_16;
    let limit = (r(0.72 * v.vh) - chrome).max(120.0);
    let body = if !card.editing {
        let combined_blocks: Option<Vec<crate::blocks::Block>> = if let Some((_, tail)) = inline_img_split {
            let mut out = Vec::with_capacity(1 + extra_blocks.len());
            out.push(tail);
            out.extend_from_slice(extra_blocks);
            Some(out)
        } else {
            map_leaf_para.map(|p| vec![p.clone()])
        };
        let blocks: &[crate::blocks::Block] = combined_blocks.as_deref().unwrap_or(extra_blocks);
        let content = if blocks.is_empty() {
            let empty_msg = if is_col {
                "No cards in this column yet. Press e to edit its markdown."
            } else if is_map {
                "No nested items under this node yet. Press e to edit."
            } else {
                "No details under this card yet. Press e to add notes or subtasks."
            };
            el().key("card-sheet-empty")
                .w_full()
                .py(space::PX_8)
                .child(
                    text(empty_msg)
                        .font(styles::desc())
                        .color(c.readable_dim())
                        .wrap(),
                )
        } else {
            super::preview::render_blocks_ui(v, &doc, blocks, inner)
        };
        let scroll_state = sh.scroll.clone();
        col()
            .key("card-sheet-preview")
            .w_full()
            .min_h(100.0)
            .max_h(limit)
            .px(PAD_X)
            .pt(space::PX_8)
            .pb(space::PX_16)
            .scroll(ScrollSpec { stick_bottom: false })
            .scroll_fade(ScrollFade::strength(FADE).full_at(0.5).linear())
            .scroll_margin(FADE)
            .on_scroll_offset(move |at| {
                let (by_hand, _, t) = rune::scroll_watch_state();
                let mut st = scroll_state.get();
                st.on_offset([at.offset[1], at.max[1], at.viewport[1], at.viewport[0]], by_hand, t);
                scroll_state.set(st);
            })
            .transition(super::swap())
            .child(content)
    } else {
        col()
            .key("card-sheet-editor")
            .w_full()
            .px(PAD_X)
            .py(space::PX_12)
            .transition(super::swap())
            .child(sheet_editor(v, sh, measure, gutter, limit))
    };

    let show_subtask_rail = subtask_dots.len() > MAX_SUBTASK_DOTS;
    let subtask_footer = show_subtask_rail.then(|| {
        let done_n = subtask_dots.iter().filter(|&&d| d).count();
        let total_n = subtask_dots.len();
        progress_summary(
            v.p,
            "card-sheet-subtask-progress",
            done_n,
            total_n,
            Roles::panel(v.p).faint,
            ProgressRailSize::Sm,
            format!("{done_n} of {total_n} subtasks done"),
        )
    });

    let foot = if !card.editing {
        let mut r = row()
            .key("card-sheet-keys")
            .min_h(KEY_ROW)
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(space::PX_12)
            .center_y()
            .child(key_hint(v.p, "e", "Edit", c.faint));
        if show_status_pill {
            r = r.child(key_hint(v.p, "x", "Toggle task", c.faint));
        }
        if face.is_some() {
            r = r.child(key_hint(v.p, s.keymap.label("board.tags"), "Tags", c.faint));
        }
        if movable {
            let id = if is_map { "map.move-to-heading" } else { "board.move-to-column" };
            r = r.child(key_hint(v.p, s.keymap.label(id), "Move", c.faint));
        }
        r
    } else {
        edit_footer(v, sh, dirty)
    };

    let footer = row()
        .key("sheet-footer")
        .w_full()
        .min_h(FOOTER_H)
        .px(PAD_X)
        .py(PAD_X)
        .gap(space::PX_12)
        .center_y()
        .child(foot)
        .children(subtask_footer);

    let aria = if is_new {
        "New task".to_string()
    } else {
        node_idx.map_or_else(|| "Card details".to_string(), |i| tree.nodes[i].label.clone())
    };
    let sc_drop = v.scope();
    let sc_paste = sc_drop.clone();
    let mut frame = MiniCard::new(v.p, "sheet-pop", "sheet-chrome", aria)
        .card_key("card-sheet")
        .width(w)
        .pin_actions(card.editing && (armed || s.sheet_refused()))
        .anchor(focus_anchor)
        .action(leading_btn)
        .close(close_btn)
        .build(header, body, footer)
        .on_drop_files(move |s: &mut App, files, tx| {
            s.drop_over = false;
            s.in_view(&sc_drop, |s| {
                s.insert_images(files, tx);
            });
        })
        .accepts_extensions(&crate::md::IMAGE_EXT);
    if !card.editing {
        frame = frame.on_paste_content(move |s: &mut App, content: &rune::ClipboardContent, tx: &mut rune::Tx| {
            s.in_view(&sc_paste, |s| s.paste_content(content, tx));
        });
    }

    let ac_pop = card.editing.then(|| super::editor::ac_popover_for(v, crate::writer::AcTarget::Sheet, None)).flatten();
    Card { el: frame, plane: Some(col().center().child(sheet_drag(v)).children(ac_pop)) }
}

/// Shared window-drag strip for both `card_sheet` and `edit_sheet` (`SHEET-015`).
fn sheet_drag(v: V) -> El {
    row()
        .key("sheet-drag")
        .modal_exempt(v.s.layer_is(crate::layer::Kind::Sheet))
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
        .h(super::titlebar::BAR_H)
        .window_drag()
        .child(dots(v.p).ml(14.0).mt(super::titlebar::BAR_H / 2.0 - 6.0))
}

/// Standard Edit Sheet over the reader, map, or board column heading (`SHEET-015` to `SHEET-031`).
fn edit_sheet(v: V, sh: &Sheet) -> Card {
    let s = v.s;
    let style = super::editor::ed_style(v);
    let e = style.size;
    // Align the text directly on the MiniCard's PAD_X axis so header, body, and footer share one
    // clean left/right vertical edge.
    let gutter = 0.0;
    let colw = super::preview::column(v).width;
    let w = (v.vw - space::DIALOG_MARGIN_BOTH).min(colw + 2.0 * PAD_X);
    let inner = w - 2.0 * PAD_X;
    let avg = crate::page::avg_char(theme::resolve_editor_font(&s.settings().font).family);
    let measure = inner.min(r(avg * e * 66.0)).max(0.0);
    let dirty = sh.edit.text != sh.orig;
    // SHEET-019: the card grows with its text to 70% of the window, then the editor scrolls.
    let chrome = HEADER_H + FOOTER_H + 2.0 * BODY_PY;
    let limit = (r(0.7 * v.vh) - chrome).max(90.0);
    let editor = sheet_editor(v, sh, measure, gutter, limit);

    // SHEET-030: keyboard hints in the footer; icon mini-bar floats
    // top-right on header or footer hover (`[✓ Save] [× Cancel/Discard]`, `×` rightmost).
    let armed = sh.armed.as_ref().is_some_and(|(_, txt)| *txt == sh.edit.text);
    let (leading_btn, close_btn) = edit_actions(v, dirty, armed);
    let foot = edit_footer(v, sh, dirty);

    let header = row()
        .key("sheet-header")
        .w_full()
        .h(HEADER_H)
        .pl(MINI_CARD_BAR_INSET)
        .pr(PAD_X + MiniCard::actions_reserve(2))
        .center_y()
        .children(format_bar(v));
    let body = col().key("sheet-body").w_full().px(PAD_X).py(BODY_PY).child(editor);
    let footer = row()
        .key("sheet-footer")
        .w_full()
        .min_h(FOOTER_H)
        .px(PAD_X)
        .py(PAD_X)
        .center_y()
        .child(foot);

    let label = if sh.scope == Scope::Section { "Edit the section" } else { "Edit the block" };
    let card = MiniCard::new(v.p, "sheet-pop", "sheet-chrome", label)
        .card_key("sheet-card")
        .width(w)
        .pin_actions(armed || s.sheet_refused())
        .action(leading_btn)
        .close(close_btn)
        .build(header, body, footer)
        .on_drop_files(|s: &mut App, files, tx| {
            s.drop_over = false;
            s.insert_images(files, tx);
        })
        .accepts_extensions(&crate::md::IMAGE_EXT);

    // SHEET-015: the scrim takes every click and wheel, and only moving the window stays live.
    let ac_pop = super::editor::ac_popover_for(v, crate::writer::AcTarget::Sheet, None);
    Card { el: card, plane: Some(col().center().child(sheet_drag(v)).children(ac_pop)) }
}

/// Keys in the sheet's editor (SHEET-033 to SHEET-037): autocomplete first, then the sheet's own,
/// then the writer's editing keys; every other key is the field's. The Edit view takes what the
/// sheet leaves.
pub(super) fn on_sheet_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if crate::keys::esc_again(ev, tx) {
        return true;
    }
    if matches!(ev.key, Key::Escape) {
        if s.ac_dismiss() {
            return true;
        }
        s.sheet_escape(tx);
        return true;
    }
    if (ev.mods.cmd || ev.mods.ctrl)
        && ev.mods.shift
        && !ev.mods.alt
        && !ev.mods.logo
        && (matches!(&ev.key, Key::Command('v')) || matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("v")))
    {
        s.paste_plain(tx);
        return true;
    }
    if s.sheet_mode_key(ev, tx) {
        return true;
    }
    let m = ev.mods;
    let plain = m == rune::Mods::default();
    let shift_only = m == rune::Mods { shift: true, ..Default::default() };
    if s.ac_key(ev, tx) {
        return true;
    }
    if (plain || shift_only)
        && ev.key == Key::Tab
        && !s.target_in_table()
        && s.ac_tab_slot(crate::writer::AcTarget::Sheet, shift_only, tx)
    {
        return true;
    }
    if !m.ctrl
        && !m.cmd
        && !m.alt
        && !m.shift
        && !m.logo
        && matches!(ev.key, Key::PageUp | Key::PageDown)
        && s.scroll_sheet(ev.key.clone(), true, tx)
    {
        return true;
    }
    if (m.cmd || m.ctrl) && !m.alt && !m.shift && !m.logo && matches!(ev.key, Key::Home | Key::End) {
        s.sheet_caret_to_end(matches!(ev.key, Key::End), tx);
        s.scroll_sheet(ev.key.clone(), false, tx);
        return true;
    }
    if s.keymap.lookup(Ctx::Global, ev).iter().any(|a| a.id == "app.insert-image") {
        s.pick_image(tx);
        return true;
    }
    let own = s.keymap.lookup(Ctx::Sheet, ev).iter().find(|a| a.id.starts_with("sheet.")).and_then(|a| crate::keys::handler(a.id));
    if let Some(run) = own {
        run(s, tx);
        return true;
    }
    if (m.cmd || m.ctrl) && !m.alt && !m.shift && !m.logo && ev.key == Key::Command('a') {
        return s.sheet_select_all(tx);
    }
    if s.sheet().is_some_and(|sh| !sh.source) {
        if !matches!(ev.key, Key::Text(_)) {
            s.sheet_settle_selection();
        }
        return false;
    }
    if shift_only && ev.key == Key::Enter {
        s.writer_shift_enter(tx);
        return true;
    }
    if s.writer_auto_pair_key(ev, tx) {
        return true;
    }
    match s.keymap.lookup(Ctx::Sheet, ev).iter().find_map(|a| crate::keys::handler(a.id)) {
        Some(run) => {
            run(s, tx);
            true
        }
        None => false,
    }
}
