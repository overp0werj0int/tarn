//! Unified display mode & contextual layout popover (`Layer::Layouts`), shared by both note
//! mode (anchored below the titlebar `mode-menu-btn` pill) and Canvas card mode (anchored beside
//! the selected canvas file card).

use rune::{El, Tx, col, el, row, text};

use crate::app::{App, Mode};
use crate::board::Layout as BoardLayout;
use crate::canvas_app::node_view_and_layout;
use crate::front_matter::PreviewLayout;
use crate::layer::{LayoutsPane, board_tile_key, preview_tile_key, tile_key};
use crate::map::Layout as MapLayout;
use crate::note_view::ViewLayout;
use crate::roles::Roles;
use crate::ui::V;
use crate::ui::components::{
    Keycap, MENU_PAD, MenuCheck, MenuEntry, MenuItem, menu_item, menu_row, menu_rows, menu_rows_width, popup_frame,
    tonal_card_bg, tonal_choice_card,
};
use crate::ui::layer::Card;
use crate::ui::styles::{sans, scale, weight};
use crate::ui::tokens::{motion, radius, size, space};

const GAP: f32 = space::PX_8;
const CARD_GAP: f32 = space::PX_6;
const TILE_W: f32 = 120.0;
const TILE_H: f32 = 90.0;
pub(in crate::ui) const THUMB: [f32; 2] = [96.0, 50.0];
const MODE_MIN_W: f32 = 196.0;
const EDGE: f32 = space::PX_8;

type PickFn = Box<dyn Fn(&mut App, &mut Tx) + 'static>;

struct LayoutTile {
    key: String,
    name: &'static str,
    current: bool,
    plate: El,
    pick: PickFn,
}

enum PickerTarget {
    Note {
        mode: Mode,
        is_kanban: bool,
        preview_layout: PreviewLayout,
        map_layout: MapLayout,
        board_layout: BoardLayout,
    },
    CanvasCard {
        card_id: String,
        mode: Mode,
        preview_layout: PreviewLayout,
        map_layout: MapLayout,
        board_layout: BoardLayout,
    },
}

impl PickerTarget {
    fn from_view(v: V) -> Self {
        if v.s.is_canvas_tab()
            && let Some(card_id) = v.s.canvas.picker_node.clone()
        {
            let node_opt = v
                .s
                .canvas
                .doc
                .as_ref()
                .and_then(|d| d.nodes.iter().find(|n| n.id == card_id));
            let (mode, cur_layout, note_text) = match node_opt {
                Some(n) => {
                    let rel = n.file.as_deref().unwrap_or("");
                    let (m, l) = node_view_and_layout(n);
                    (m, l, v.s.note_text_for(rel))
                }
                None => (Mode::Preview, None, ""),
            };
            let preview_layout = match cur_layout {
                Some(ViewLayout::Preview(l)) => l,
                _ => crate::front_matter::preview_layout_of(note_text),
            };
            let map_layout = match cur_layout {
                Some(ViewLayout::Map(l)) => l,
                _ => MapLayout::Both,
            };
            let board_layout = match cur_layout {
                Some(ViewLayout::Board(l)) => l,
                _ => crate::board::layout_of(note_text),
            };
            return Self::CanvasCard {
                card_id,
                mode,
                preview_layout,
                map_layout,
                board_layout,
            };
        }
        Self::Note {
            mode: v.s.mode,
            is_kanban: v.s.active_is_kanban(),
            preview_layout: v.s.preview_layout(),
            map_layout: v.s.map_tree().opts.layout,
            board_layout: v.s.board_layout(),
        }
    }

    fn mode(&self) -> Mode {
        match self {
            Self::Note { mode, .. } | Self::CanvasCard { mode, .. } => *mode,
        }
    }

    fn show_board(&self) -> bool {
        match self {
            Self::Note { is_kanban, .. } => *is_kanban,
            Self::CanvasCard { .. } => true,
        }
    }

    fn mode_entries(&self, v: V) -> Vec<MenuEntry> {
        let active_mode = self.mode();
        let show_board = self.show_board();
        let show_shortcuts = matches!(self, Self::Note { .. });
        let mut entries = Vec::with_capacity(5);
        for (m, key, glyph, name) in super::titlebar::MODES {
            if m == Mode::Board && !show_board {
                continue;
            }
            let keys = if show_shortcuts {
                let action_id = if m == Mode::Board && !matches!(active_mode, Mode::Source | Mode::Edit) {
                    let global = v.s.keymap.label(crate::commands::mode_action(m));
                    if global.is_empty() { "reader.mode-board" } else { crate::commands::mode_action(m) }
                } else {
                    crate::commands::mode_action(m)
                };
                Some(v.s.keymap.label(action_id)).filter(|k| !k.is_empty())
            } else {
                None
            };
            let run: Box<dyn Fn(&mut App, &mut Tx)> = match self {
                Self::Note { .. } => Box::new(move |s: &mut App, tx: &mut Tx| s.pick_mode_in_popover(m, tx)),
                Self::CanvasCard { card_id, .. } => {
                    let cid = card_id.clone();
                    Box::new(move |s: &mut App, tx: &mut Tx| s.canvas_set_card_view(&cid, m, None, tx))
                }
            };
            entries.push(menu_row(MenuItem {
                key: Some(key),
                keys,
                check: Some(MenuCheck::Active(m == active_mode)),
                direct: true,
                ..menu_item(glyph, name, run)
            }));
        }
        entries
    }

    fn layout_tiles(&self, v: V) -> (Vec<LayoutTile>, usize) {
        match self {
            Self::Note {
                mode,
                preview_layout,
                map_layout,
                board_layout,
                ..
            } => match mode {
                Mode::Preview => (
                    PreviewLayout::ALL
                        .into_iter()
                        .map(|l| LayoutTile {
                            key: preview_tile_key(l),
                            name: l.name(),
                            current: l == *preview_layout,
                            plate: super::preview::layout_schematic(v.p, l),
                            pick: Box::new(move |s: &mut App, tx: &mut Tx| s.preview_set_layout(l, tx)),
                        })
                        .collect(),
                    2,
                ),
                Mode::Board => (
                    BoardLayout::ALL
                        .into_iter()
                        .map(|l| LayoutTile {
                            key: board_tile_key(l),
                            name: l.name(),
                            current: l == *board_layout,
                            plate: super::board::layout_schematic(v.p, l),
                            pick: Box::new(move |s: &mut App, tx: &mut Tx| s.board_set_layout(l, tx)),
                        })
                        .collect(),
                    2,
                ),
                Mode::Map => (
                    MapLayout::ALL
                        .into_iter()
                        .map(|l| LayoutTile {
                            key: tile_key(l),
                            name: l.name(),
                            current: l == *map_layout,
                            plate: super::map::layout_schematic(v.p, l),
                            pick: Box::new(move |s: &mut App, tx: &mut Tx| s.map_set_layout(l, tx)),
                        })
                        .collect(),
                    3,
                ),
                Mode::Source | Mode::Edit => (Vec::new(), 0),
            },
            Self::CanvasCard {
                card_id,
                mode,
                preview_layout,
                map_layout,
                board_layout,
            } => match mode {
                Mode::Preview => (
                    PreviewLayout::ALL
                        .into_iter()
                        .map(|l| {
                            let cid = card_id.clone();
                            LayoutTile {
                                key: preview_tile_key(l),
                                name: l.name(),
                                current: l == *preview_layout,
                                plate: super::preview::layout_schematic(v.p, l),
                                pick: Box::new(move |s: &mut App, tx: &mut Tx| {
                                    s.canvas_set_card_view(&cid, Mode::Preview, Some(ViewLayout::Preview(l)), tx);
                                }),
                            }
                        })
                        .collect(),
                    2,
                ),
                Mode::Board => (
                    BoardLayout::ALL
                        .into_iter()
                        .map(|l| {
                            let cid = card_id.clone();
                            LayoutTile {
                                key: board_tile_key(l),
                                name: l.name(),
                                current: l == *board_layout,
                                plate: super::board::layout_schematic(v.p, l),
                                pick: Box::new(move |s: &mut App, tx: &mut Tx| {
                                    s.canvas_set_card_view(&cid, Mode::Board, Some(ViewLayout::Board(l)), tx);
                                }),
                            }
                        })
                        .collect(),
                    2,
                ),
                Mode::Map => (
                    MapLayout::ALL
                        .into_iter()
                        .map(|l| {
                            let cid = card_id.clone();
                            LayoutTile {
                                key: tile_key(l),
                                name: l.name(),
                                current: l == *map_layout,
                                plate: super::map::layout_schematic(v.p, l),
                                pick: Box::new(move |s: &mut App, tx: &mut Tx| {
                                    s.canvas_set_card_view(&cid, Mode::Map, Some(ViewLayout::Map(l)), tx);
                                }),
                            }
                        })
                        .collect(),
                    3,
                ),
                Mode::Source | Mode::Edit => (Vec::new(), 0),
            },
        }
    }
}

pub(in crate::ui) fn layouts(v: V, pane: LayoutsPane, source: motion::InputSource) -> Card {
    let c = Roles::new(v.p);
    let target = PickerTarget::from_view(v);
    let show_modes = matches!(pane, LayoutsPane::Mode | LayoutsPane::Both);
    let show_layouts = matches!(pane, LayoutsPane::Layout | LayoutsPane::Both);

    let mode_spec = if show_modes {
        let mode_entries = target.mode_entries(v);
        let n_modes = mode_entries.len();
        let mode_w = menu_rows_width(v, MODE_MIN_W, &mode_entries);
        let mode_h =
            2.0 * MENU_PAD + n_modes as f32 * size::MENU_ROW + n_modes.saturating_sub(1) as f32 * space::GAP_MICRO;
        let mode_list = menu_rows(v, "mode-menu", mode_entries);
        Some((mode_list, mode_w, mode_h))
    } else {
        None
    };

    let grid_spec = if show_layouts {
        let (tiles, target_cols) = target.layout_tiles(v);
        let count = tiles.len();
        if count > 0 {
            let across = ((v.vw - 2.0 * EDGE - 2.0 * MENU_PAD + GAP) / (TILE_W + GAP))
                .floor()
                .clamp(1.0, 3.0) as usize;
            let per = across.min(target_cols).max(1);
            let mut grid = col()
                .key("layout-tiles")
                .gap(GAP)
                .role("group")
                .label("Layout")
                .focus_group();
            let mut tile_iter = tiles.into_iter().enumerate();
            let mut remaining = count;
            let mut rows = 0usize;
            while remaining > 0 {
                let take = remaining.min(per);
                let mut line = row().gap(GAP);
                for _ in 0..take {
                    if let Some((idx, item)) = tile_iter.next() {
                        line = line.child(tile(v, &c, item, idx));
                    }
                }
                grid = grid.child(line);
                remaining -= take;
                rows += 1;
            }
            let grid_w = per as f32 * TILE_W + (per - 1) as f32 * GAP + 2.0 * MENU_PAD;
            let grid_h = 2.0 * MENU_PAD + rows as f32 * TILE_H + rows.saturating_sub(1) as f32 * GAP;
            Some((grid, grid_w, grid_h))
        } else {
            None
        }
    } else {
        None
    };

    let note_y = if v.s.layout_button_bottom > 0.0 {
        v.s.layout_button_bottom + space::PX_4
    } else {
        v.shell_frame().bar_bottom() + space::PX_6
    };

    let canvas_card_id = match &target {
        PickerTarget::CanvasCard { card_id, .. } => Some(card_id.clone()),
        PickerTarget::Note { .. } => None,
    };

    let mut card = match (mode_spec, grid_spec) {
        // Standalone layout selector (right half `layout-menu-btn` or `L`).
        (None, Some((grid, grid_w, _))) => {
            let right = v.s.layout_button_right;
            let gx = (right - grid_w).clamp(EDGE, (v.vw - grid_w - EDGE).max(EDGE));
            popup_frame(col(), v.p)
                .key("layouts")
                .role("dialog")
                .label("Layout")
                .absolute(gx, note_y)
                .w(grid_w)
                .padding(MENU_PAD)
                .radius(radius::DIALOG)
                .child(grid)
        }
        // Standalone mode menu (left half `mode-menu-btn`) or unified Canvas card picker (`Both`).
        (Some((mode_list, mode_w, mode_h)), grid_opt) => {
            let (mode_x, mode_y, grid_dx) = match &target {
                PickerTarget::Note { .. } => {
                    let left = v.s.mode_button_left;
                    let mx = if left > 0.0 {
                        left.clamp(EDGE, (v.vw - mode_w - EDGE).max(EDGE))
                    } else {
                        (v.s.layout_button_right - mode_w).clamp(EDGE, (v.vw - mode_w - EDGE).max(EDGE))
                    };
                    let dx = grid_opt.as_ref().map_or(0.0, |&(_, gw, _)| {
                        (v.s.layout_button_right - gw).clamp(EDGE, (v.vw - gw - EDGE).max(EDGE)) - mx
                    });
                    (mx, note_y, dx)
                }
                PickerTarget::CanvasCard { .. } => {
                    let max_w = grid_opt.as_ref().map_or(mode_w, |&(_, gw, _)| mode_w.max(gw));
                    let total_h = grid_opt.as_ref().map_or(mode_h, |&(_, _, gh)| mode_h + CARD_GAP + gh);
                    let min_y = v.shell_frame().bar_bottom() + EDGE;
                    let max_y = (v.vh - total_h - EDGE).max(min_y);
                    match v.s.canvas.picker_anchor {
                        Some(crate::canvas_app::CanvasPickerAnchor::RightEdge([right, y])) => {
                            let mx = (right - mode_w).clamp(EDGE, (v.vw - mode_w - EDGE).max(EDGE));
                            let my = y.clamp(min_y, max_y);
                            let dx = grid_opt.as_ref().map_or(0.0, |&(_, gw, _)| {
                                (right - gw).clamp(EDGE, (v.vw - gw - EDGE).max(EDGE)) - mx
                            });
                            (mx, my, dx)
                        }
                        Some(crate::canvas_app::CanvasPickerAnchor::LeftEdge([x, y])) => {
                            let mx = x.clamp(EDGE, (v.vw - max_w - EDGE).max(EDGE));
                            let my = y.clamp(min_y, max_y);
                            (mx, my, 0.0)
                        }
                        None => {
                            let mx = (v.vw * 0.5 - max_w * 0.5).clamp(EDGE, (v.vw - max_w - EDGE).max(EDGE));
                            let my = (v.shell_frame().bar_bottom() + 24.0).clamp(min_y, max_y);
                            (mx, my, 0.0)
                        }
                    }
                }
            };
            let aria = if grid_opt.is_some() { "Display mode and layout" } else { "Display mode" };
            let mut base = popup_frame(col(), v.p)
                .key("layouts")
                .role("dialog")
                .label(aria)
                .absolute(mode_x, mode_y)
                .w(mode_w)
                .padding(MENU_PAD)
                .radius(radius::DIALOG)
                .child(mode_list);
            if let Some((grid, grid_w, _)) = grid_opt {
                let layout_card = popup_frame(col(), v.p)
                    .key("layout-card")
                    .absolute(grid_dx, mode_h + CARD_GAP)
                    .w(grid_w)
                    .padding(MENU_PAD)
                    .radius(radius::DIALOG)
                    .child(grid);
                base = base.child(layout_card);
            }
            base
        }
        (None, None) => popup_frame(col(), v.p).key("layouts").absolute(EDGE, note_y),
    };

    if show_layouts {
        card = card.on_key(move |s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx| {
            let rune::Key::Text(t) = &ev.key else { return false };
            if ev.mods != rune::Mods::default() {
                return false;
            }
            let Ok(n) = t.parse::<usize>() else { return false };
            let Some(idx) = n.checked_sub(1) else { return false };
            if let Some(cid) = canvas_card_id.as_deref() {
                let Some((m, _)) = s
                    .canvas
                    .doc
                    .as_ref()
                    .and_then(|d| d.nodes.iter().find(|nd| nd.id == cid))
                    .map(node_view_and_layout)
                else {
                    return false;
                };
                let picked = match m {
                    Mode::Preview => PreviewLayout::ALL.get(idx).copied().map(ViewLayout::Preview),
                    Mode::Board => BoardLayout::ALL.get(idx).copied().map(ViewLayout::Board),
                    Mode::Map => MapLayout::ALL.get(idx).copied().map(ViewLayout::Map),
                    Mode::Source | Mode::Edit => None,
                };
                let Some(next) = picked else { return false };
                s.canvas_set_card_view(cid, m, Some(next), tx);
                true
            } else {
                match s.mode {
                    Mode::Preview => {
                        let Some(&l) = PreviewLayout::ALL.get(idx) else { return false };
                        s.preview_set_layout(l, tx);
                        true
                    }
                    Mode::Board => {
                        let Some(&l) = BoardLayout::ALL.get(idx) else { return false };
                        s.board_set_layout(l, tx);
                        true
                    }
                    Mode::Map => {
                        let Some(&l) = MapLayout::ALL.get(idx) else { return false };
                        s.map_set_layout(l, tx);
                        true
                    }
                    Mode::Source | Mode::Edit => false,
                }
            }
        });
    }

    // It grows from the button it hangs under: the one half of the title bar's control, or the
    // canvas card's edge.
    let from = match (&target, show_modes) {
        (PickerTarget::Note { .. }, true) if v.s.mode_button_left > 0.0 => [0.0, 0.0],
        (PickerTarget::Note { .. }, _) => [1.0, 0.0],
        (PickerTarget::CanvasCard { .. }, _) => match v.s.canvas.picker_anchor {
            Some(crate::canvas_app::CanvasPickerAnchor::RightEdge(_)) => [1.0, 0.0],
            Some(crate::canvas_app::CanvasPickerAnchor::LeftEdge(_)) => [0.0, 0.0],
            None => [0.5, 0.0],
        },
    };
    Card { el: motion::popup(source, from).on(card), plane: None }
}

fn tile(v: V, c: &Roles, item: LayoutTile, idx: usize) -> El {
    let digit = idx + 1;
    let key_badge = Keycap::new(v.p, digit.to_string())
        .key(format!("layout-key-{digit}"))
        .active(item.current)
        .el()
        .pin(Some(0.0), Some(0.0), None, None)
        .paint_order(2);
    let idle_ink = Roles::readable_on(v.p.mute, tonal_card_bg(v.p, false), 4.5);
    let name = text(item.name)
        .font(sans(scale::CONTROL, if item.current { weight::MEDIUM } else { weight::REGULAR }))
        .color(if item.current { c.text } else { idle_ink })
        .truncate()
        .min_w(0.0);
    let header = el()
        .w_full()
        .h(crate::ui::components::kbd::KBD_SIDE)
        .child(key_badge)
        .child(row().w_full().h(crate::ui::components::kbd::KBD_SIDE).center().child(name));
    let plate = el()
        .w(THUMB[0])
        .h(THUMB[1])
        .clip_rounded(radius::SMALL)
        .child(item.plate);
    let pick = item.pick;
    tonal_choice_card(v.p, item.key, item.name, item.current, move |s: &mut App, tx| pick(s, tx))
        .role("button")
        .size(TILE_W, TILE_H)
        .padding(space::PX_6)
        .gap(space::PX_4)
        .items_center()
        .cursor(rune::Cursor::Pointer)
        .help(item.name)
        .child(header)
        .child(plate)
}
