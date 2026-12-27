//! Board mode view (`docs/reader-writer/behavior/board.md`, decision 0015):
//! heading columns of task cards with recursive subtask folding, colored subtask progress dots,
//! tilted drag/settle overlays, and Map-grade polish and animations, composed strictly from
//! `ui/tokens.rs`, `ui/styles.rs`, `ui/components/`, and the reader's inline runs.

use std::collections::HashSet;

use rune::{Anim, Drag, El, ScrollSpec, Spring, SpringPair, TextHighlight, Transition, Tx, col, el, icon, row, text};

mod column;
mod dense;
mod drag;
mod header;
mod lens;
mod radial;
mod strips;
mod swimlanes;
mod tags;

use column::{column_el, new_column_el, rail_el};
use drag::{col_slot_el, col_slot_space_el, hold_overlay, slot_el};
use header::board_header_el;
use swimlanes::{SwimlaneDrag, SwimlaneMetrics, swimlanes_board_row};
use tags::board_controls_el;
pub(super) use tags::tags_menu;

use super::components::{
    BarAction, Button, EmptyState, Highlight, ProgressRailSize, checkbox_box, popup_frame,
    TagBadge, progress_summary,
};
use super::icons;
use super::map as ui_map;
use super::preview::{Cx, Look, look_ui_at};
use super::tokens::{Elevation, motion, radius, size, space};
use super::{V, styles};
use crate::app::App;
use crate::blocks::Task;
use crate::board::{self, Card, Column, Slot, SlotParent, Swimlane};
use crate::board_app::{LANES_SCROLL_ID, card_key, col_key, head_key};
use crate::board_drag::{Held, Hold, SETTLE_SECS, ease_out};
use crate::map::{NodeId, Tree};
use crate::map_app::{self, Tier};
use crate::page;
use crate::roles::Roles;

/// Column inner padding (BRD-008).
pub(super) const COL_PAD: f32 = crate::page::BOARD_COL_PAD;
/// Gap between cards inside a column (A1 Hairline: 6 pt tight rhythm).
pub(super) const CARD_GAP: f32 = space::PX_6;
/// Card padding: A1 Hairline `10 pt` vertical × `12 pt` horizontal.
pub(super) const CARD_PY: f32 = space::PX_10;
pub(super) const CARD_PX: f32 = space::PX_12;
/// Maximum visible lines on a board card before clipping with triple dots (scrollable on Find).
pub(super) const CARD_MAX_LINES: f32 = 3.0;
/// Scroll-edge fade height inside columns (matching Edit Sheet / panels).
pub(super) const COL_FADE: f32 = space::SCROLL_FADE_PANEL;
/// Controlled reading measure for B3 Strips (`66 × B`, `924 pt` at default `B = 14`).
pub(super) fn strips_max_w(b: f32) -> f32 {
    page::r(b * 66.0).max(760.0)
}
/// Subtle scale boost on a lifted card, matching Map mode's glass lift.
pub(super) const LIFT_SCALE: f32 = 1.02;

/// Card label style: Inter Variable scaled with `B` at `round(B × 0.94)` with tight
/// `1.35` leading, Linear tracking, and OpenType features.
pub(super) fn card_text_style(b: f32, _prose: rune::Family) -> rune::TextStyle {
    let sz = page::r(b * 0.94);
    styles::ui(sz, styles::weight::REGULAR, page::line(sz, 1.35))
}

/// A card's title on the board (A1 Hairline): Inter Variable Medium (`510`) at `round(B × 0.94)`
/// so titles clearly separate from `12 pt / 400` excerpts.
pub(super) fn card_title_style(b: f32) -> rune::TextStyle {
    let sz = page::r(b * 0.94);
    styles::ui(sz, styles::weight::MEDIUM, page::line(sz, 1.38))
}

/// A card's excerpt/body text on the board (A1 Hairline): Inter Variable Regular (`400`) at
/// `round(B × 0.86)` (`12 pt` at default `B = 14`), quieter than the title.
pub(super) fn card_body_style(b: f32) -> rune::TextStyle {
    let sz = page::r(b * 0.86);
    styles::ui(sz, styles::weight::REGULAR, page::line(sz, 1.4))
}

/// Lines a card's body shows before clipping with triple dots.
pub(super) const CARD_BODY_LINES: f32 = 2.0;

/// Board's UI look at `width` (Inter Variable), with `dim` and `faint` lifted to readable contrast
/// as Map does.
fn board_look(v: V, width: f32) -> Look {
    let mut look = look_ui_at(v, width);
    look.c.dim = look.c.readable_dim();
    let bg_card = look.c.on_page(look.c.card);
    let panel = look.c.on_page(look.c.panel);
    let mut faint = look.c.faint;
    for surf in [look.c.bg, bg_card, panel] {
        faint = Roles::readable_on(faint, surf, 4.8);
    }
    look.c.faint = faint;
    look
}

/// Active Board Find query, compiled matcher, and current match, for painting match highlights (BRD-030).
#[derive(Clone, Copy)]
pub(super) struct BoardFind<'a> {
    q: &'a str,
    matcher: &'a std::rc::Rc<crate::md::FindMatcher>,
    cur: Option<crate::map_find::Hit>,
}

pub(super) fn find_marks(c: &Roles, text: &str, f: BoardFind, node: usize) -> Vec<TextHighlight> {
    find_marks_from(c, text, f, node, 0)
}

/// `find_marks` for a later piece of a node's text whose first match is the node's `k0`th.
pub(super) fn find_marks_from(c: &Roles, text: &str, f: BoardFind, node: usize, k0: usize) -> Vec<TextHighlight> {
    let cur_k = f.cur.filter(|h| h.node == node && h.pid.is_none()).map(|h| h.k);
    f.matcher
        .find_ranges(text)
        .into_iter()
        .enumerate()
        .filter(|(_, r)| !r.is_empty())
        .map(|(k, r)| {
            if Some(k0 + k) == cur_k {
                TextHighlight::new(r, c.find_current).color(c.find_current_text).key(crate::reader::FIND_CUR)
            } else {
                TextHighlight::new(r, c.find)
            }
        })
        .collect()
}

/// The spring rows and slots glide on, none under reduced motion.
fn glide_spring(reduced: bool) -> Spring {
    if reduced { Spring::NONE } else { motion::layout_glide_spring() }
}

/// A drop slot's fade in and out, none under reduced motion.
fn slot_transition(reduced: bool) -> Transition {
    if reduced {
        Transition::none()
    } else {
        let s = motion::modal_spring();
        Transition::opacity().springs(SpringPair::new(s, s))
    }
}

/// Shared rendering parameters threaded down column and recursive card builders.
pub(super) struct RenderCtx<'a> {
    v: V<'a>,
    cx: &'a Cx<'a>,
    t: &'a Tree,
    expanded: &'a HashSet<NodeId>,
    sel: Option<NodeId>,
    holding: bool,
    held_card: Option<NodeId>,
    settling_card: Option<NodeId>,
    slot: Option<Slot>,
    slot_h: f32,
    find: Option<BoardFind<'a>>,
    reduced: bool,
    card_inner_w: f32,
    filters: board::BoardFilters<'a>,
    target_lane: Option<Option<String>>,
    editable: bool,
    done_col_heading: Option<NodeId>,
}

impl RenderCtx<'_> {
    pub(super) fn key(&self, base: &str) -> String {
        self.v.key(base)
    }

    pub(super) fn scope(&self) -> crate::note_view::ViewScope {
        self.v.scope()
    }

    fn hover_anim(&self) -> Anim {
        motion::hover_fade()
    }

    fn glide_spring(&self) -> Spring {
        glide_spring(self.reduced)
    }

    fn slot_transition(&self) -> Transition {
        slot_transition(self.reduced)
    }

    fn sub_transition(&self) -> Transition {
        motion::slide_reversible(motion::Travel::Down, self.glide_spring(), true)
    }

    /// Whether column `id`'s host is gliding between rail and open column, when it clips to its
    /// gliding frame (`BoardState::fold_glide`).
    fn fold_gliding(&self, id: NodeId) -> bool {
        self.v.board().fold_glide.as_ref().is_some_and(|(ids, _)| ids.contains(&id))
    }
}

/// Builds the full Board viewport filling the note area or canvas card (BRD-007 to BRD-023).
pub(super) fn board(v: V) -> El {
    let s = v.s;
    let board = v.board();
    let board_layout = s.board_layout_of(v.view);
    let b = v.view.and_then(|sp| sp.size_override).unwrap_or(s.settings().size as f32);
    let col_w = match board_layout {
        board::Layout::Dense => page::r(b * 16.5),
        board::Layout::Columns => page::r(b * 272.0 / 14.0),
        _ => page::r(b * 20.0),
    };
    let col_gap = match board_layout {
        board::Layout::Columns => page::r(b * 20.0 / 14.0),
        board::Layout::Dense => 0.0,
        _ => page::r(b * 12.0 / 14.0),
    };
    let outer_pad = page::r(b * 16.0 / 14.0);
    let card_inner_w = match board_layout {
        board::Layout::Columns => (col_w - 2.0 * CARD_PX - 2.0).max(60.0),
        board::Layout::Dense => (col_w - 2.0 * space::PX_12 - 22.0).max(60.0),
        _ => (col_w - 2.0 * COL_PAD - 2.0 * CARD_PX - 2.0).max(60.0),
    };
    let look = board_look(v, card_inner_w);
    let cx = match v.note() {
        Some(rel) if !v.is_primary() => Cx::map(v, &look, None).with_note(rel),
        _ => Cx::map(v, &look, None),
    };
    let c = &look.c;
    let doc = v.doc();
    let (t, model) = s.board_model_of(v.view);
    let expanded = s.board_expanded_ref_of(v.view);
    let folded_cols = s.board_folded_cols_ref_of(v.view);
    // While a draft field (a new column or card) has the keyboard nothing shows as selected:
    // no glass, and no selected card without its border.
    let drafting = board.new_column.is_some() || s.board_composer_col_of(v.view).is_some();
    let sel = s.board_selected_of(v.view).filter(|_| !drafting);
    let filters = s.board_filters_of(v.view);
    let ordered_tags = s.board_ordered_tags_of(v.view, &t, &model);
    let swimlanes_on = s.board_swimlanes_of(v.view);
    let is_card = matches!(v.view.map(|sp| &sp.id), Some(crate::note_view::ViewId::Card(_)));
    let matcher = if v.is_primary() {
        s.find_matcher().ok().flatten()
    } else if is_card {
        s.canvas_find_matcher()
    } else {
        None
    };
    let find = if v.is_primary() {
        s.find_query().zip(matcher.as_ref()).map(|(q, m)| BoardFind {
            q,
            matcher: m,
            cur: s.board_hits().get(s.reader.find.cur).copied(),
        })
    } else if is_card {
        s.canvas_find_query().zip(matcher.as_ref()).map(|(q, m)| BoardFind {
            q,
            matcher: m,
            cur: sel.and_then(|id| t.find(id)).map(|node| crate::map_find::Hit { node, pid: None, k: 0 }),
        })
    } else {
        None
    };
    let editable = if v.is_primary() {
        s.board_editable()
    } else {
        v.note().is_some_and(|rel| !s.note_locked(rel))
    };
    let hold = &board.hold;
    let holding = hold.active();
    let held_card = hold.held_card();
    let settling_card = hold.settling_card();
    let held_col = hold.held_column();
    let settling_col = hold.settling_column();
    let slot = hold.slot();
    let target_lane = hold.target_lane().cloned();
    let col_drag_slot = hold.col_slot();
    // The held item's size: a card slot is as tall as the card, a column slot as wide and tall
    // as the column or rail.
    let [slot_w, slot_h] = match hold {
        Hold::Held { size, .. } => *size,
        _ => [col_w, 40.0],
    };
    let reduced = crate::motion::reduced();
    let done_col_heading = board::done_column_index(v.text(), &t, &model)
        .map(|ci| model.columns[ci].key_id(&t));
    let rc = RenderCtx {
        v,
        cx: &cx,
        t: &t,
        expanded,
        sel,
        holding,
        held_card,
        settling_card,
        slot,
        slot_h,
        find,
        reduced,
        card_inner_w,
        filters,
        target_lane,
        editable,
        done_col_heading,
    };

    if model.has_headings()
        && let Some(kind) = crate::board_radial::RadialKind::from_layout(board_layout)
    {
        return radial::radial_board(&rc, &doc, &model, kind);
    }

    let lanes = swimlanes_on
        .then(|| model.swimlanes(&t, filters, &ordered_tags))
        .filter(|l| !l.is_empty());
    let folded_lanes = s.board_folded_lanes_ref_of(v.view);

    if board_layout == board::Layout::Strips {
        return strips::strips_board(
            &rc,
            &doc,
            &model,
            lanes.as_deref(),
            folded_cols,
            folded_lanes,
            col_w,
            col_gap,
            outer_pad,
        );
    }

    let header_el = board_header_el(&rc, &doc, &model, col_w, col_gap, outer_pad);
    let top_pad = if header_el.is_some() {
        space::PX_8
    } else if v.is_primary() && v.focus() {
        super::titlebar::BAR_H + space::PX_8
    } else {
        outer_pad
    };

    let cols_row = if board_layout == board::Layout::Dense {
        dense::dense_board_row(
            &rc,
            &model,
            lanes.as_deref(),
            folded_cols,
            folded_lanes,
            SwimlaneDrag { held_col, settling_col, col_drag_slot, slot_w },
            SwimlaneMetrics { col_w, col_gap, outer_pad, top_pad },
        )
    } else if board_layout == board::Layout::Lens {
        lens::lens_board_row(
            &rc,
            &model,
            lanes.as_deref(),
            folded_cols,
            folded_lanes,
            SwimlaneDrag { held_col, settling_col, col_drag_slot, slot_w },
            SwimlaneMetrics { col_w, col_gap, outer_pad, top_pad },
        )
    } else if let Some(ref lanes) = lanes {
        swimlanes_board_row(
            &rc,
            &model,
            lanes,
            folded_cols,
            folded_lanes,
            SwimlaneDrag { held_col, settling_col, col_drag_slot, slot_w },
            SwimlaneMetrics { col_w, col_gap, outer_pad, top_pad },
        )
    } else {
        let sc_row = rc.scope();
        let mut cols_row = row()
            .key(rc.key("board-row"))
            .items_start()
            .gap(col_gap)
            .pt(top_pad)
            .pb(outer_pad)
            .px(outer_pad)
            .h_full()
            .motion(rc.glide_spring())
            .child_exit(Transition::none())
            .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_row, |s| s.board_row_laid_out(r, tx)));

        // Every column keeps its place in the row: a folded one as its rail (BRD-033).
        let mut col_slot_placed = false;
        let mut heading_k = 0usize;
        for (ci, col_data) in model.columns.iter().enumerate() {
            let hid = col_data.key_id(&t);
            if held_col == Some(hid) {
                cols_row = cols_row.child(held_col_host(&rc, hid));
                continue;
            }
            if board.hold.stacked_column(hid) {
                continue;
            }
            if col_drag_slot == Some(heading_k) {
                cols_row = cols_row.child(col_slot_space_el(&rc, slot_w, slot_h));
                col_slot_placed = true;
            }
            heading_k += 1;
            let col_settling = settling_col == Some(hid);
            cols_row = cols_row.child(if folded_cols.contains(&hid) {
                rail_el(&rc, ci, col_data, col_settling, None)
            } else {
                column_el(&rc, ci, col_data, col_w, top_pad, col_settling)
            });
        }
        if col_drag_slot.is_some() && !col_slot_placed {
            cols_row = cols_row.child(col_slot_space_el(&rc, slot_w, slot_h));
        }

        if let Some(nc) = &board.new_column {
            cols_row = cols_row.child(new_column_el(&rc, model.columns.len(), col_w, &nc.edit));
        } else if !model.has_headings() {
            cols_row = cols_row.child(empty_board(&rc));
        }

        // Single persistent dashed dropzone overlays pinned inside `board-row` (which has
        // `.motion(rc.glide_spring())`), so both card dropzones (within and across columns) and
        // column dropzones slide smoothly on the exact same spring as cards.
        let slot_in_folded = slot.is_some_and(|sl| match sl.parent {
            SlotParent::Column(ci) => model.columns.get(ci).is_some_and(|col| folded_cols.contains(&col.key_id(&t))),
            SlotParent::Card(_) => false,
        });
        if slot.is_some()
            && !slot_in_folded
            && let Some(sr) = board.layout.borrow().card_slot_rel
        {
            cols_row = cols_row.child(slot_el(&rc, sr));
        }
        if col_drag_slot.is_some()
            && let Some(sr) = board.layout.borrow().col_slot_rel
        {
            cols_row = cols_row.child(col_slot_el(&rc, sr));
        }
        cols_row
    };
    let cols_row = match board.row_hold {
        Some(h) => cols_row.min_w(h.w),
        None => cols_row,
    };

    let sel_layer = board_selection_layer(&rc, folded_cols);

    // Native Rune horizontal scroll viewport: touchpad swipes, inertial throw, fling boost,
    // touchpad hold stop, and Shift+wheel all flow through Rune's single built-in scroll/throw
    // engine — identical to Preview, Source, wide code blocks, and tables (decision 0012).
    // Wrapped as one composite Tab stop (`board-columns`): Tab enters the columns, arrows walk
    // columns, rails and cards, and Tab leaves for the outline.
    let sc_fc = rc.scope();
    let sc_k = rc.scope();
    let sc_sv = rc.scope();
    let scroll = super::focus::stop(el())
        .key(rc.key("board-columns"))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .min_h(0.0)
        .w_full()
        .focusable(true)
        .no_focus_ring()
        .role("group")
        .label("Kanban columns")
        .on_focus_change(move |s: &mut App, focused, tx| {
            if focused {
                s.in_view(&sc_fc, |s| s.board_focus_columns(tx));
            } else {
                tx.live_only();
            }
        })
        .on_key(move |s: &mut App, ev: &rune::KeyEvent, tx| s.in_view(&sc_k, |s| s.board_columns_key(ev, tx)))
        .child(
            el().key(rc.key("board-scroll"))
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .min_h(0.0)
                .w_full()
                .h_full()
                .scroll_x()
                .scroll_fade(super::main_edge_scroll_fade())
                .scroll_margin(outer_pad + COL_PAD)
                .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_sv, |s| s.board_scroll_view_laid_out(r, tx)))
                .on_scroll_offset({
                    let sx = board.scroll_x.clone();
                    let col_map = board.col_scroll.clone();
                    let anchor = board.sel_col_anchor.clone();
                    let sel_off = board.sel_scroll_offset.clone();
                    let sel_vis = board.sel_scroll_opacity.clone();
                    move |at| {
                        let off_x = at.offset[0];
                        sx.set(off_x);
                        if let Some(a) = anchor.get() {
                            let dx = a.base_offset_x - (off_x - a.base_scroll_x);
                            let dy = a.col_id.map_or(0.0, |cid| {
                                let cur_y = col_map.borrow().get(&cid).copied().unwrap_or(a.base_scroll);
                                -(cur_y - a.base_scroll)
                            });
                            sel_off.set([dx, a.base_offset_y + dy]);
                            if a.col_id.is_some() {
                                sel_vis.set(sel_card_alpha(a.vis_top + dy, a.card_h, a.col_h));
                            }
                        }
                    }
                })
                .child(cols_row),
        );

    let overlay = hold_overlay(&rc, &model, hold);

    let sc_vl = rc.scope();
    let sc_vd = rc.scope();
    let sc_pan = rc.scope();
    let mut canvas = col()
        .key(rc.key("board-canvas"))
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .w_full()
        .h_full()
        .fill(c.bg)
        .clip_soft(0.0)
        .transition(if v.is_primary() && s.mode_swapped { super::swap() } else { Transition::none() })
        .role("region")
        .label("Board")
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_vl, |s| s.board_view_laid_out(r, tx)))
        .on_drawn_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_vd, |s| s.board_view_drawn_laid_out(r, tx)))
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc_pan, |s| s.board_pan_drag(d, tx)))
        .children(header_el)
        .child(scroll)
        .child(sel_layer);
    if let Some(bar) = board_multi_bar(&rc, &model) {
        canvas = canvas.child(bar);
    }
    canvas
        .children(overlay)
        .children(super::editor::ac_popover_for(v, crate::writer::AcTarget::BoardComposer, None))
}

/// Single persistent sliding selection outline layer (`board-selection-layer`), shared by
/// `Columns`, `Dense`, `Strips`, and `Lens` layouts.
pub(super) fn board_selection_layer(rc: &RenderCtx, folded_cols: &HashSet<NodeId>) -> El {
    let board = rc.v.board();
    let c = &rc.cx.look.c;
    let settling_col = board.hold.settling_column();
    let sel_rim = if !rc.holding
        && let Some(sid) = rc.sel
        && rc.settling_card != Some(sid)
        && settling_col != Some(sid)
        && let Some((glass_r, glass_rad, anchor, alpha)) = selection_glass_rect(board, sid, folded_cols)
    {
        board.sel_col_anchor.set(anchor);
        board.sel_scroll_opacity.set(alpha);
        let lit = if rc.v.s.layer().is_none() { 1.0 } else { 0.6 };
        Some(
            Highlight::spatial("board", rc.v.p, c, glass_r)
                .rim_key(rc.key("board-selection"))
                .radius(glass_rad)
                .lit(lit)
                .rim_el()
                .live_offset(&board.sel_scroll_offset)
                .live_opacity(&board.sel_scroll_opacity),
        )
    } else {
        board.sel_scroll_offset.set([0.0, 0.0]);
        board.sel_col_anchor.set(None);
        board.sel_scroll_opacity.set(1.0);
        None
    };
    el()
        .key(rc.key("board-selection-layer"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .motion(rc.glide_spring())
        .child_exit(Transition::none())
        .paint_order(25)
        .inert()
        .children(sel_rim)
}

/// Floating bottom-center batch selection pill (`board-multi-bar`, decision 0016) shown whenever
/// 1+ cards or columns are explicitly selected (`!multi_sel.is_empty()`).
pub(super) fn board_multi_bar(rc: &RenderCtx, model: &board::Board) -> Option<El> {
    if rc.holding || rc.v.board().multi_sel.is_empty() {
        return None;
    }
    let s = rc.v.s;
    let p = rc.v.p;
    let cards = s.board_selected_cards_of(rc.v.view, rc.t, model);
    let cols = s.board_selected_columns_of(rc.v.view, rc.t, model);
    let (is_cards, count) = if !cards.is_empty() {
        (true, cards.len())
    } else if !cols.is_empty() {
        (false, cols.len())
    } else {
        return None;
    };
    let summary = if is_cards {
        if count == 1 {
            "1 card selected".to_string()
        } else {
            format!("{count} cards selected")
        }
    } else if count == 1 {
        "1 column selected".to_string()
    } else {
        format!("{count} columns selected")
    };
    let keys = |id: &str| s.keymap.label(id);
    let (labelled, quiet) = if is_cards {
        let sc_m = rc.scope();
        let sc_t = rc.scope();
        let sc_d = rc.scope();
        let sc_x = rc.scope();
        (
            vec![
                BarAction::new(rc.key("board-multi-move"), &icons::ARROW_RIGHT, "Move", keys("board.move-to-column"), move |s, tx| {
                    s.in_view(&sc_m, |s| s.board_move_menu(tx))
                }),
                BarAction::new(rc.key("board-multi-tags"), &icons::TAG, "Tags", keys("board.tags"), move |s, tx| {
                    s.in_view(&sc_t, |s| s.board_open_tag_picker(tx))
                }),
                BarAction::new(rc.key("board-multi-done"), &icons::CHECK, "Done", keys("board.toggle-task"), move |s, tx| {
                    s.in_view(&sc_d, |s| s.board_toggle_selected_task(tx))
                }),
            ],
            vec![BarAction::quiet(rc.key("board-multi-del"), &icons::TRASH, "Delete cards", move |s, tx| {
                s.in_view(&sc_x, |s| s.board_delete(tx))
            })],
        )
    } else if rc.v.s.board_layout_of(rc.v.view).supports_col_fold() {
        let sc_f = rc.scope();
        let sc_u = rc.scope();
        (
            vec![
                BarAction::new(rc.key("board-multi-fold"), &icons::CHEVRON_DOWN, "Fold", keys("board.fold"), move |s, tx| {
                    s.in_view(&sc_f, |s| s.board_set_selected_fold(true, tx))
                }),
                BarAction::new(rc.key("board-multi-unfold"), &icons::CHEVRON_UP, "Unfold", keys("board.unfold"), move |s, tx| {
                    s.in_view(&sc_u, |s| s.board_set_selected_fold(false, tx))
                }),
            ],
            Vec::new(),
        )
    } else {
        (Vec::new(), Vec::new())
    };
    let sc_c = rc.scope();
    Some(super::components::selection_bar(
        p,
        rc.key("board-multi-bar"),
        summary,
        labelled,
        quiet,
        rc.key("board-multi-clear"),
        move |s: &mut App, _| {
            s.in_view(&sc_c, |s| {
                s.board_clear_multi();
            });
        },
    ))
}

/// Opacity of a card's selection glass relative to its column's scroll viewport so it fades out
/// strictly inside `[0.0, col_h]` and stays at `1.0` on the first and last cards.
pub(super) fn sel_card_alpha(vis_top: f32, card_h: f32, col_h: f32) -> f32 {
    const EDGE_FADE: f32 = 6.0;
    let top_a = (vis_top / EDGE_FADE).clamp(0.0, 1.0);
    let bot_a = ((col_h - (vis_top + card_h)) / EDGE_FADE).clamp(0.0, 1.0);
    top_a.min(bot_a)
}

/// Computes the `board-canvas`-local rect, corner radius, scroll anchor, and current opacity for
/// the single persistent sliding selection glass around the selected card, header or rail `sid`.
fn selection_glass_rect(
    board: &crate::board_app::BoardState,
    sid: NodeId,
    folded_cols: &std::collections::HashSet<NodeId>,
) -> Option<([f32; 4], f32, Option<crate::board_app::SelColAnchor>, f32)> {
    let layout = board.layout.borrow();
    let view = layout.view;
    if view[2] <= 0.0 {
        return None;
    }
    let [off_x, off_y] = board.sel_scroll_offset.get();
    if layout.row_w <= 0.0 {
        return None;
    }
    let cur_sx = board.scroll_x.get();
    let sv_x = if layout.scroll_view[2] > 0.0 { layout.scroll_view[0] } else { view[0] };
    if let Some(&r) = layout.cards.get(&sid)
        && let Some(&rel) = layout.card_rel.get(&sid)
    {
        let x = (sv_x - view[0]) + rel[0] - cur_sx;
        let mut y_win = r[1];
        let mut col_id = None;
        let mut base_scroll = 0.0;
        let mut col_view = None;
        if let Some(&(cid, laid_scroll)) = layout.card_scroll.get(&sid) {
            let cur_scroll = board.col_scroll.borrow().get(&cid).copied().unwrap_or(0.0);
            y_win -= cur_scroll - laid_scroll;
            if let Some(&cv) = layout.col_views.get(&cid) {
                col_id = Some(cid);
                base_scroll = cur_scroll;
                col_view = Some(cv);
            }
        }
        let mut rect = [x, y_win - view[1], r[2], r[3]];
        let (vis_top, col_h, alpha) = if let Some(cv) = col_view {
            let vt = (rect[1] + view[1]) - cv[1];
            (vt, cv[3], sel_card_alpha(vt, rect[3], cv[3]))
        } else {
            (0.0, 0.0, 1.0)
        };
        let sel_h = rect[3];
        let rad = radius::FIELD.min(sel_h * 0.5);
        rect[0] -= off_x;
        rect[1] -= off_y;
        let anchor = crate::board_app::SelColAnchor {
            base_offset_x: off_x,
            base_offset_y: off_y,
            base_scroll_x: cur_sx,
            col_id,
            base_scroll,
            vis_top,
            card_h: sel_h,
            col_h,
        };
        return Some((rect, rad, Some(anchor), alpha));
    }
    if let Some(&rel) = layout.head_rel.get(&sid) {
        if let Some(&(cid, laid_scroll)) = layout.head_scroll.get(&sid)
            && let Some(&r) = layout.heads.get(&sid)
        {
            let x = (sv_x - view[0]) + rel[0] - cur_sx;
            let cur_scroll = board.col_scroll.borrow().get(&cid).copied().unwrap_or(0.0);
            let y_win = r[1] - (cur_scroll - laid_scroll);
            let mut rect = [x, y_win - view[1], r[2], r[3]];
            let (vis_top, col_h, alpha) = if let Some(&cv) = layout.col_views.get(&cid) {
                let vt = (rect[1] + view[1]) - cv[1];
                (vt, cv[3], sel_card_alpha(vt, rect[3], cv[3]))
            } else {
                (0.0, 0.0, 1.0)
            };
            let rad = radius::FIELD.min(rect[3] * 0.5).min(rect[2] * 0.5);
            rect[0] -= off_x;
            rect[1] -= off_y;
            let anchor = crate::board_app::SelColAnchor {
                base_offset_x: off_x,
                base_offset_y: off_y,
                base_scroll_x: cur_sx,
                col_id: Some(cid),
                base_scroll: cur_scroll,
                vis_top,
                card_h: rect[3],
                col_h,
            };
            return Some((rect, rad, Some(anchor), alpha));
        }
        let x = (sv_x - view[0]) + rel[0] - cur_sx;
        let y = (layout.row_origin[1] - view[1]) + rel[1];
        let mut rect = [x, y, rel[2], rel[3]];
        // A rail is its whole column, so the outline takes the column's corners.
        let corner = if folded_cols.contains(&sid) { radius::COLUMN } else { radius::FIELD };
        let rad = corner.min(rect[3] * 0.5).min(rect[2] * 0.5);
        rect[0] -= off_x;
        rect[1] -= off_y;
        let anchor = crate::board_app::SelColAnchor {
            base_offset_x: off_x,
            base_offset_y: off_y,
            base_scroll_x: cur_sx,
            col_id: None,
            base_scroll: 0.0,
            vis_top: 0.0,
            card_h: 0.0,
            col_h: 0.0,
        };
        return Some((rect, rad, Some(anchor), 1.0));
    }
    None
}

/// The board of a note with no columns yet (BRD-006): an `EmptyState` whose one action
/// starts the first column, after which the new-card composer takes over (BRD-032).
pub(super) fn empty_board(rc: &RenderCtx) -> El {
    let p = rc.v.p;
    let mut empty = EmptyState::new(p, rc.key("board-empty"), "No columns yet")
        .icon(&icons::KANBAN)
        .subtitle("Each heading is a column. Each task under it is a card.");
    if rc.editable {
        let sc = rc.scope();
        empty = empty.action(
            Button::primary(p, rc.key("board-empty-add"), "Add a column")
                .leading(icon(&icons::PLUS, 13.0).color(p.on_acc))
                .focus_stop()
                .on_press(move |s: &mut App, tx| s.in_view(&sc, |s| s.board_start_add_column(tx))),
        );
    }
    col().grow(1.0).h_full().center().child(empty.el().max_w(380.0))
}


/// Keeps a held column header's drag host alive out of flow so Rune retains drag capture while
/// the column's original slot collapses.
pub(super) fn held_col_host(rc: &RenderCtx, hid: NodeId) -> El {
    let sc = rc.scope();
    el().key(rc.key(&format!("board-col-host:{hid}")))
        .pin(Some(0.0), Some(0.0), None, None)
        .size(0.0, 0.0)
        .child(
            el().key(rc.key(&format!("board-head-host:{hid}")))
                .size(0.0, 0.0)
                .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc, |s| s.board_col_drag(hid, d, tx))),
        )
}

/// Attaches the vertical scroll offset listener that keeps `board-selection` synced to its
/// column or swimlanes container with zero view commits.
pub(super) fn bind_col_scroll(e: El, rc: &RenderCtx, scroll_id: u64) -> El {
    let board = rc.v.board();
    let map = board.col_scroll.clone();
    let sx = board.scroll_x.clone();
    let anchor = board.sel_col_anchor.clone();
    let sel_off = board.sel_scroll_offset.clone();
    let sel_vis = board.sel_scroll_opacity.clone();
    e.on_scroll_offset(move |at| {
        let off = at.offset[1];
        map.borrow_mut().insert(scroll_id, off);
        if let Some(a) = anchor.get()
            && a.col_id == Some(scroll_id)
        {
            let dx = a.base_offset_x - (sx.get() - a.base_scroll_x);
            let dy = -(off - a.base_scroll);
            sel_off.set([dx, a.base_offset_y + dy]);
            sel_vis.set(sel_card_alpha(a.vis_top + dy, a.card_h, a.col_h));
        }
    })
}

pub(in crate::ui) fn layout_schematic(p: &'static crate::theme::Pal, l: board::Layout) -> El {
    let key = (l, std::ptr::from_ref(p) as usize);
    rune::memo(format!("board-layout-thumb:{}", l.word()), key, move || {
        use rune::{LineCap, Shape};
        let c = Roles::new(p);
        let [pw, ph] = super::layouts::THUMB;
        let sx = pw / 100.0;
        let sy = ph / 66.0;
        let sw = sx.min(sy);
        let accent = Roles::readable_on(c.accent, super::components::tonal_card_bg(p, false), 3.1);
        let ink = c.strong;
        let muted = c.dim;
        let panel = c.on_page(c.panel);
        let hairline = ink.alpha(0.24);
        let mut shape = Shape::new();
        match l {
            board::Layout::Columns => {
                // A1 Hairline: open ground columns, crisp status dots, hairline-outlined cards.
                let col_w = 24.0 * sx;
                let gap = 6.0 * sx;
                let x0 = (pw - (3.0 * col_w + 2.0 * gap)) * 0.5;
                let card_counts = [3usize, 2, 2];
                for i in 0..3 {
                    let cx = x0 + i as f32 * (col_w + gap);
                    let cy = 9.0 * sy;
                    let dot_col = if i == 1 { accent } else { muted.alpha(0.75) };
                    shape = shape.rounded_rect([cx + 1.0 * sx, cy + 1.0 * sy, 3.2 * sw, 3.2 * sw], 1.6 * sw, dot_col);
                    shape = shape.rounded_rect([cx + 6.0 * sx, cy + 1.3 * sy, 12.0 * sx, 2.5 * sy], 1.2 * sw, ink.alpha(0.8));
                    shape = shape.line([cx, cy + 7.5 * sy], [cx + col_w, cy + 7.5 * sy], 0.75, LineCap::Butt, hairline);
                    for j in 0..card_counts[i] {
                        let card_y = cy + (10.5 + j as f32 * 12.0) * sy;
                        let card_h = 9.2 * sy;
                        let border = if i == 1 && j == 0 { accent } else { hairline };
                        let fill = if i == 1 && j == 0 { accent.alpha(0.14) } else { panel.alpha(0.35) };
                        shape = shape.rounded_rect([cx, card_y, col_w, card_h], 2.2 * sw, fill);
                        let pts = vec![
                            [cx, card_y],
                            [cx + col_w, card_y],
                            [cx + col_w, card_y + card_h],
                            [cx, card_y + card_h],
                        ];
                        shape = shape.stroke_with(pts, true, 0.85, LineCap::Round, border);
                        let bar = if i == 1 && j == 0 { accent } else { muted.alpha(0.6) };
                        shape = shape.rounded_rect([cx + 3.0 * sx, card_y + 3.4 * sy, col_w - 8.0 * sx, 2.2 * sy], 1.0 * sw, bar);
                    }
                }
            }
            board::Layout::Dither => {
                let spec = crate::board_radial::RadialSpec::new(crate::board_radial::RadialKind::Dither, 4, 5);
                let scale = (ph - 8.0) / (spec.rings[0] * 2.0);
                let map_pt = |[x, y]: [f32; 2]| [pw * 0.5 + (x - spec.cx) * scale, ph * 0.5 + (y - spec.cy) * scale];
                for (r_idx, &r) in spec.rings.iter().take(4).enumerate() {
                    let rv = r * scale;
                    let segs = (24 - r_idx * 4).max(10);
                    let col_ink = if r_idx == 0 { ink.alpha(0.75) } else { muted.alpha(0.65) };
                    for k in 0..segs {
                        let a0 = (k as f32 / segs as f32) * std::f32::consts::TAU;
                        let a1 = ((k as f32 + 0.45) / segs as f32) * std::f32::consts::TAU;
                        shape = shape.line(
                            [pw * 0.5 + rv * a0.cos(), ph * 0.5 + rv * a0.sin()],
                            [pw * 0.5 + rv * a1.cos(), ph * 0.5 + rv * a1.sin()],
                            1.0,
                            LineCap::Butt,
                            col_ink,
                        );
                    }
                }
                for (a, b) in spec.spokes() {
                    shape = shape.line(map_pt(a), map_pt(b), 0.85, LineCap::Butt, muted.alpha(0.5));
                }
                let core: Vec<[f32; 2]> = spec.ring_contour(4, 24).into_iter().map(map_pt).collect();
                shape = shape.fill(core, ink);
                for (idx, (ring, sec)) in [(0, 0), (0, 2), (1, 1), (1, 4), (2, 3)].into_iter().enumerate() {
                    let pt = map_pt(spec.slot_pos(ring, sec, 0, 1));
                    let fill = if idx == 2 { accent } else { ink };
                    shape = shape.rect([pt[0] - 3.5 * sw, pt[1] - 1.8 * sw, 7.0 * sw, 3.6 * sw], fill);
                }
            }
            board::Layout::Amoeba => {
                let spec = crate::board_radial::RadialSpec::new(crate::board_radial::RadialKind::Amoeba, 4, 5);
                let scale = (ph - 8.0) / (spec.rings[0] * 2.25);
                let map_pt = |[x, y]: [f32; 2]| [pw * 0.5 + (x - spec.cx) * scale, ph * 0.5 + (y - spec.cy) * scale];
                for r_idx in 0..4 {
                    let contour: Vec<[f32; 2]> = spec.ring_contour(r_idx, 32).into_iter().map(map_pt).collect();
                    let dot_ink = if r_idx == 0 { ink.alpha(0.8) } else { muted.alpha(0.7) };
                    for pt in contour {
                        shape = shape.line(pt, [pt[0] + 0.01, pt[1]], 1.3, LineCap::Round, dot_ink);
                    }
                }
                for (a, b) in spec.spokes() {
                    shape = shape.line(map_pt(a), map_pt(b), 0.75, LineCap::Round, muted.alpha(0.45));
                }
                let core: Vec<[f32; 2]> = spec.ring_contour(4, 28).into_iter().map(map_pt).collect();
                shape = shape.fill(core, accent);
                for (ring, sec) in [(0, 0), (0, 3), (1, 1), (2, 2)] {
                    let pt = map_pt(spec.slot_pos(ring, sec, 0, 1));
                    shape = shape.rounded_rect(
                        [pt[0] - 4.0 * sw, pt[1] - 2.0 * sw, 8.0 * sw, 4.0 * sw],
                        2.0 * sw,
                        ink,
                    );
                }
            }
            board::Layout::Dense => {
                // A4 Dense: 4 compact narrow columns with tight 1-line rows.
                let col_w = 18.5 * sx;
                let gap = 3.5 * sx;
                let x0 = (pw - (4.0 * col_w + 3.0 * gap)) * 0.5;
                let counts = [5usize, 4, 5, 3];
                for i in 0..4 {
                    let cx = x0 + i as f32 * (col_w + gap);
                    let cy = 8.0 * sy;
                    shape = shape.rounded_rect([cx, cy, col_w, 3.0 * sy], 1.2 * sw, ink.alpha(0.75));
                    for j in 0..counts[i] {
                        let ry = cy + (6.5 + j as f32 * 8.2) * sy;
                        let fill = if i == 1 && j == 1 { accent } else { muted.alpha(0.45) };
                        shape = shape.rounded_rect([cx, ry, col_w, 5.6 * sy], 1.5 * sw, fill);
                    }
                }
            }
            board::Layout::Strips => {
                // B3 Strips: full-width horizontal stage groups with hairline row dividers.
                let x0 = 10.0 * sx;
                let w = pw - 20.0 * sx;
                let groups: &[(f32, usize, Option<usize>)] = &[(9.0, 2, None), (33.0, 2, Some(0))];
                for &(gy, rows, active) in groups {
                    let y0 = gy * sy;
                    shape = shape.rounded_rect([x0, y0, 3.2 * sw, 3.2 * sw], 1.6 * sw, if active.is_some() { accent } else { muted });
                    shape = shape.rounded_rect([x0 + 5.5 * sx, y0 + 0.4 * sy, 22.0 * sx, 2.6 * sy], 1.2 * sw, ink.alpha(0.8));
                    for r in 0..rows {
                        let ry = y0 + (6.5 + r as f32 * 7.8) * sy;
                        shape = shape.line([x0, ry], [x0 + w, ry], 0.7, LineCap::Butt, hairline);
                        let is_act = active == Some(r);
                        let bar = if is_act { accent } else { muted.alpha(0.55) };
                        shape = shape.rounded_rect([x0 + 2.0 * sx, ry + 2.2 * sy, if is_act { w * 0.55 } else { w * 0.44 }, 2.6 * sy], 1.1 * sw, bar);
                        shape = shape.rounded_rect([x0 + w - 12.0 * sx, ry + 2.2 * sy, 10.0 * sx, 2.4 * sy], 1.1 * sw, muted.alpha(0.35));
                    }
                }
            }
            board::Layout::Lens => {
                // B4 Lens: narrow side rails + medium neighbors + wide highlighted center stage.
                let widths = [7.0 * sx, 15.0 * sx, 34.0 * sx, 15.0 * sx, 7.0 * sx];
                let gap = 3.0 * sx;
                let total_w: f32 = widths.iter().sum::<f32>() + 4.0 * gap;
                let mut cx = (pw - total_w) * 0.5;
                let cy = 9.0 * sy;
                let h = 48.0 * sy;
                for (i, &w) in widths.iter().enumerate() {
                    if i == 0 || i == 4 {
                        // Collapsed flanking rail
                        shape = shape.rounded_rect([cx, cy, w, h], 2.0 * sw, panel.alpha(0.8));
                        shape = shape.rounded_rect([cx + w * 0.3, cy + 6.0 * sy, w * 0.4, 18.0 * sy], 1.0 * sw, muted.alpha(0.45));
                    } else if i == 2 {
                        // Focused center stage
                        shape = shape.rounded_rect([cx, cy, w, h], 3.0 * sw, accent.alpha(0.12));
                        let pts = vec![[cx, cy], [cx + w, cy], [cx + w, cy + h], [cx, cy + h]];
                        shape = shape.stroke_with(pts, true, 1.0, LineCap::Round, accent);
                        shape = shape.rounded_rect([cx + 4.0 * sx, cy + 4.0 * sy, 16.0 * sx, 3.0 * sy], 1.2 * sw, accent);
                        for j in 0..3 {
                            let ry = cy + (11.0 + j as f32 * 11.5) * sy;
                            let fill = if j == 0 { accent } else { muted.alpha(0.6) };
                            shape = shape.rounded_rect([cx + 3.5 * sx, ry, w - 7.0 * sx, 8.5 * sy], 2.0 * sw, fill);
                        }
                    } else {
                        // Adjacent medium stage
                        shape = shape.rounded_rect([cx, cy, w, h], 2.5 * sw, panel);
                        shape = shape.rounded_rect([cx + 2.5 * sx, cy + 4.0 * sy, w - 5.0 * sx, 2.5 * sy], 1.0 * sw, ink.alpha(0.65));
                        for j in 0..3 {
                            let ry = cy + (10.5 + j as f32 * 10.5) * sy;
                            shape = shape.rounded_rect([cx + 2.0 * sx, ry, w - 4.0 * sx, 7.2 * sy], 1.5 * sw, muted.alpha(0.45));
                        }
                    }
                    cx += w + gap;
                }
            }
        }
        rune::canvas(shape).size(pw, ph).inert()
    })
}
