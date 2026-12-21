//! Shared layout picker (`Layer::Layouts`) used by both Map and Board modes.

use rune::{El, Tx, col, el, icon, row, text};

use crate::app::{App, Mode};
use crate::board::Layout as BoardLayout;
use crate::front_matter::PreviewLayout;
use crate::keymap;
use crate::layer::{board_tile_key, preview_tile_key, tile_key};
use crate::map::Layout as MapLayout;
use crate::roles::Roles;
use crate::ui::V;
use crate::ui::components::{Button, choice_card, kbd, popup_frame, seg, segmented_sm};
use crate::ui::icons::CHECK;
use crate::ui::layer::Card;
use crate::ui::styles::{sans, scale, weight};
use crate::ui::tokens::{motion, radius};

const PAD: f32 = 12.0;
const GAP: f32 = 8.0;
const TILE_W: f32 = 112.0;
const TILE_H: f32 = 99.0;
pub(in crate::ui) const THUMB: [f32; 2] = [100.0, 66.0];
const TILE_PAD: f32 = 5.0;
const EDGE: f32 = 8.0;

type PickFn = Box<dyn Fn(&mut App, &mut Tx) + 'static>;

struct LayoutTile {
    key: String,
    name: &'static str,
    current: bool,
    plate: El,
    pick: PickFn,
}

pub(in crate::ui) fn layouts(v: V, source: motion::InputSource) -> Card {
    if v.s.is_canvas_tab()
        && let Some(card_id) = v.s.canvas.picker_node.clone()
    {
        return canvas_layouts(v, &card_id, source);
    }
    let c = Roles::new(v.p);
    let mode = v.s.mode;
    let (tiles, foot_text): (Vec<LayoutTile>, &'static str) = match mode {
        Mode::Preview => {
            let now = v.s.preview_layout();
            let tiles = PreviewLayout::ALL
                .into_iter()
                .map(|l| LayoutTile {
                    key: preview_tile_key(l),
                    name: l.name(),
                    current: l == now,
                    plate: super::preview::layout_schematic(v.p, l),
                    pick: Box::new(move |s: &mut App, tx: &mut Tx| s.preview_set_layout(l, tx)),
                })
                .collect();
            (tiles, "Saved in this note, under preview-layout")
        }
        Mode::Board => {
            let now = v.s.board_layout();
            let tiles = BoardLayout::ALL
                .into_iter()
                .map(|l| LayoutTile {
                    key: board_tile_key(l),
                    name: l.name(),
                    current: l == now,
                    plate: super::board::layout_schematic(v.p, l),
                    pick: Box::new(move |s: &mut App, tx: &mut Tx| s.board_set_layout(l, tx)),
                })
                .collect();
            (tiles, "Saved in this note, under kanban-layout")
        }
        _ => {
            let now = v.s.map_tree().opts.layout;
            let tiles = MapLayout::ALL
                .into_iter()
                .map(|l| LayoutTile {
                    key: tile_key(l),
                    name: l.name(),
                    current: l == now,
                    plate: super::map::layout_schematic(v.p, l),
                    pick: Box::new(move |s: &mut App, tx: &mut Tx| s.map_set_layout(l, tx)),
                })
                .collect();
            (tiles, "Saved in this note, under markmap")
        }
    };

    let count = tiles.len();
    let max_cols = count.min(5) as f32;
    let across = ((v.vw - 2.0 * EDGE - 2.0 * PAD + GAP) / (TILE_W + GAP))
        .floor()
        .clamp(1.0, max_cols) as usize;
    let per = if across >= count { count } else { across.min(3) };

    let mut grid = col()
        .key("layout-tiles")
        .gap(GAP)
        .role("group")
        .label("Layout")
        .focus_group();
    let mut tile_iter = tiles.into_iter().enumerate();
    let mut remaining = count;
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
    }

    let w = per as f32 * TILE_W + (per - 1) as f32 * GAP + 2.0 * PAD;
    let x = (v.s.layout_button_right - w).max(EDGE);
    let esc = keymap::label_of("Esc");
    let header = row()
        .key("layouts-header")
        .h(crate::ui::tokens::size::CONTROL_BAR)
        .gap(crate::ui::tokens::space::GAP_CONTROL)
        .center_y()
        .child(text("Layout").font(sans(scale::CONTROL, weight::SEMIBOLD)).color(c.text))
        .child(el().grow(1.0))
        .child(kbd(v.p, esc));
    let foot = text(foot_text).font(sans(scale::SMALL, weight::REGULAR)).color(v.p.mute);
    let card = popup_frame(col(), v.p)
        .key("layouts")
        .role("dialog")
        .label("Layout")
        .absolute(x, v.shell_frame().bar_bottom() + 6.0)
        .w(w)
        .padding(PAD)
        .gap(10.0)
        .radius(radius::FIELD)
        .child(header)
        .child(grid)
        .child(foot)
        .on_key(move |s: &mut App, ev: &rune::KeyEvent, tx| {
            let rune::Key::Text(t) = &ev.key else { return false };
            if ev.mods != rune::Mods::default() {
                return false;
            }
            let Ok(n) = t.parse::<usize>() else { return false };
            let Some(idx) = n.checked_sub(1) else { return false };
            match mode {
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
                _ => {
                    let Some(&l) = MapLayout::ALL.get(idx) else { return false };
                    s.map_set_layout(l, tx);
                    true
                }
            }
        });
    Card { el: card.transition(motion::modal_fade(source)), plane: None }
}

/// Canvas mode extension of the shared layout picker (`SPEC.md` decision 2 & `shot-placing.png`):
/// lets the user choose any of the 5 real views (`Source | Edit | Preview | Map | Board`) and any
/// of that view's real layouts while the placed card updates live behind the picker.
fn canvas_layouts(v: V, card_id: &str, source: motion::InputSource) -> Card {
    use crate::canvas_app::node_view_and_layout;
    use crate::note_view::ViewLayout;

    let c = Roles::new(v.p);
    let node_opt = v
        .s
        .canvas
        .doc
        .as_ref()
        .and_then(|d| d.nodes.iter().find(|n| n.id == card_id));
    let (note_name, cur_mode, cur_layout, note_text) = match node_opt {
        Some(n) => {
            let rel = n.file.as_deref().unwrap_or("");
            let (m, l) = node_view_and_layout(n);
            (crate::md::base(rel).to_string(), m, l, v.s.note_text_for(rel))
        }
        None => ("Note".to_string(), Mode::Preview, None, ""),
    };

    let modes = [
        (Mode::Source, "Source", "canvas-pick-view-source"),
        (Mode::Edit, "Edit", "canvas-pick-view-edit"),
        (Mode::Preview, "Preview", "canvas-pick-view-preview"),
        (Mode::Map, "Map", "canvas-pick-view-map"),
        (Mode::Board, "Board", "canvas-pick-view-board"),
    ];
    let cid_seg = card_id.to_string();
    let view_segs: Vec<_> = modes
        .into_iter()
        .map(|(m, lbl, key)| {
            let cid = cid_seg.clone();
            seg(lbl, m == cur_mode, move |s: &mut App, tx: &mut Tx| {
                s.canvas_set_card_view(&cid, m, None, tx);
            })
            .key(key)
        })
        .collect();
    let view_bar = segmented_sm(v.p, "canvas-view-tabs", "View", view_segs);

    let cid_tile = card_id.to_string();
    let tiles: Vec<LayoutTile> = match cur_mode {
        Mode::Preview => {
            let now = match cur_layout {
                Some(ViewLayout::Preview(l)) => l,
                _ => crate::front_matter::preview_layout_of(note_text),
            };
            PreviewLayout::ALL
                .into_iter()
                .map(|l| {
                    let cid = cid_tile.clone();
                    LayoutTile {
                        key: preview_tile_key(l),
                        name: l.name(),
                        current: l == now,
                        plate: super::preview::layout_schematic(v.p, l),
                        pick: Box::new(move |s: &mut App, tx: &mut Tx| {
                            s.canvas_set_card_view(&cid, Mode::Preview, Some(ViewLayout::Preview(l)), tx);
                        }),
                    }
                })
                .collect()
        }
        Mode::Board => {
            let now = match cur_layout {
                Some(ViewLayout::Board(l)) => l,
                _ => crate::board::layout_of(note_text),
            };
            BoardLayout::ALL
                .into_iter()
                .map(|l| {
                    let cid = cid_tile.clone();
                    LayoutTile {
                        key: board_tile_key(l),
                        name: l.name(),
                        current: l == now,
                        plate: super::board::layout_schematic(v.p, l),
                        pick: Box::new(move |s: &mut App, tx: &mut Tx| {
                            s.canvas_set_card_view(&cid, Mode::Board, Some(ViewLayout::Board(l)), tx);
                        }),
                    }
                })
                .collect()
        }
        Mode::Map => {
            let now = match cur_layout {
                Some(ViewLayout::Map(l)) => l,
                _ => MapLayout::Both,
            };
            MapLayout::ALL
                .into_iter()
                .map(|l| {
                    let cid = cid_tile.clone();
                    LayoutTile {
                        key: tile_key(l),
                        name: l.name(),
                        current: l == now,
                        plate: super::map::layout_schematic(v.p, l),
                        pick: Box::new(move |s: &mut App, tx: &mut Tx| {
                            s.canvas_set_card_view(&cid, Mode::Map, Some(ViewLayout::Map(l)), tx);
                        }),
                    }
                })
                .collect()
        }
        Mode::Source | Mode::Edit => Vec::new(),
    };

    let count = tiles.len();
    let per = count.clamp(1, 3);
    let mut grid = col()
        .key("layout-tiles")
        .gap(GAP)
        .role("group")
        .label("Layout")
        .focus_group();
    if count > 0 {
        let mut tile_iter = tiles.into_iter().enumerate();
        let mut remaining = count;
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
        }
    } else {
        grid = grid.child(
            text(if cur_mode == Mode::Source {
                "Plain Markdown source editor inside this card."
            } else {
                "Live formatted Markdown editor inside this card."
            })
            .font(sans(scale::SMALL, weight::REGULAR))
            .color(c.dim),
        );
    }

    let w = (per.max(3) as f32 * TILE_W + (per.max(3) - 1) as f32 * GAP + 2.0 * PAD).max(368.0);
    let anchor = v.s.canvas.picker_anchor.unwrap_or([v.vw * 0.5 - w * 0.5, v.shell_frame().bar_bottom() + 24.0]);
    let x = anchor[0].clamp(EDGE, (v.vw - w - EDGE).max(EDGE));
    let y = anchor[1].clamp(v.shell_frame().bar_bottom() + EDGE, (v.vh - 280.0).max(EDGE));

    let header = row()
        .key("layouts-header")
        .h(crate::ui::tokens::size::CONTROL_BAR)
        .gap(crate::ui::tokens::space::GAP_CONTROL)
        .center_y()
        .child(
            text(format!("Open {note_name} as"))
                .font(sans(scale::CONTROL, weight::SEMIBOLD))
                .color(c.text)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            Button::ghost(v.p, "layouts-done", "Done")
                .sm()
                .on_press(|s: &mut App, tx: &mut Tx| {
                    s.canvas.picker_node = None;
                    s.close_layers(tx);
                }),
        );
    let foot = text("Keys 1 to 5 or arrows pick the layout. This canvas remembers it.")
        .font(sans(scale::SMALL, weight::REGULAR))
        .color(v.p.mute)
        .wrap();

    let cid_key = card_id.to_string();
    let card = popup_frame(col(), v.p)
        .key("layouts")
        .role("dialog")
        .label("Choose view and layout")
        .absolute(x, y)
        .w(w)
        .padding(PAD)
        .gap(10.0)
        .radius(radius::FIELD)
        .child(header)
        .child(view_bar)
        .child(grid)
        .child(foot)
        .on_key(move |s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx| {
            if ev.mods != rune::Mods::default() {
                return false;
            }
            match &ev.key {
                rune::Key::Enter | rune::Key::Escape => {
                    s.canvas.picker_node = None;
                    s.close_layers(tx);
                    true
                }
                rune::Key::Text(t) => {
                    let Ok(n) = t.parse::<usize>() else { return false };
                    let Some(idx) = n.checked_sub(1) else { return false };
                    let cur = s
                        .canvas
                        .doc
                        .as_ref()
                        .and_then(|d| d.nodes.iter().find(|nd| nd.id == cid_key))
                        .map(node_view_and_layout);
                    let Some((m, _)) = cur else { return false };
                    match m {
                        Mode::Preview => {
                            let Some(&l) = PreviewLayout::ALL.get(idx) else { return false };
                            s.canvas_set_card_view(&cid_key, Mode::Preview, Some(ViewLayout::Preview(l)), tx);
                            true
                        }
                        Mode::Map => {
                            let Some(&l) = MapLayout::ALL.get(idx) else { return false };
                            s.canvas_set_card_view(&cid_key, Mode::Map, Some(ViewLayout::Map(l)), tx);
                            true
                        }
                        Mode::Board => {
                            let Some(&l) = BoardLayout::ALL.get(idx) else { return false };
                            s.canvas_set_card_view(&cid_key, Mode::Board, Some(ViewLayout::Board(l)), tx);
                            true
                        }
                        _ => false,
                    }
                }
                rune::Key::Left | rune::Key::Right => {
                    let dir: i32 = if ev.key == rune::Key::Right { 1 } else { -1 };
                    let cur = s
                        .canvas
                        .doc
                        .as_ref()
                        .and_then(|d| d.nodes.iter().find(|n| n.id == cid_key))
                        .map(node_view_and_layout);
                    let Some((m, l)) = cur else { return false };
                    match m {
                        Mode::Preview => {
                            let all = PreviewLayout::ALL;
                            let idx = match l {
                                Some(ViewLayout::Preview(p)) => all.iter().position(|&x| x == p).unwrap_or(0),
                                _ => 0,
                            };
                            let next = all[(idx as i32 + dir).rem_euclid(all.len() as i32) as usize];
                            s.canvas_set_card_view(&cid_key, Mode::Preview, Some(ViewLayout::Preview(next)), tx);
                            true
                        }
                        Mode::Map => {
                            let all = MapLayout::ALL;
                            let idx = match l {
                                Some(ViewLayout::Map(ml)) => all.iter().position(|&x| x == ml).unwrap_or(0),
                                _ => 0,
                            };
                            let next = all[(idx as i32 + dir).rem_euclid(all.len() as i32) as usize];
                            s.canvas_set_card_view(&cid_key, Mode::Map, Some(ViewLayout::Map(next)), tx);
                            true
                        }
                        Mode::Board => {
                            let all = BoardLayout::ALL;
                            let idx = match l {
                                Some(ViewLayout::Board(bl)) => all.iter().position(|&x| x == bl).unwrap_or(0),
                                _ => 0,
                            };
                            let next = all[(idx as i32 + dir).rem_euclid(all.len() as i32) as usize];
                            s.canvas_set_card_view(&cid_key, Mode::Board, Some(ViewLayout::Board(next)), tx);
                            true
                        }
                        _ => false,
                    }
                }
                _ => false,
            }
        });
    Card { el: card.transition(motion::modal_fade(source)), plane: None }
}

fn tile(v: V, c: &Roles, item: LayoutTile, idx: usize) -> El {
    let plate = el()
        .w(THUMB[0])
        .h(THUMB[1])
        .radius(radius::CONTROL)
        .clip_rounded(radius::CONTROL)
        .fill(c.sunken)
        .child(item.plate);
    let digit = idx + 1;
    let key_badge = kbd(v.p, digit.to_string()).key(format!("layout-key-{digit}"));
    let mut name = row()
        .gap(5.0)
        .center_y()
        .child(key_badge)
        .child(
            text(item.name)
                .font(sans(scale::CONTROL, if item.current { weight::SEMIBOLD } else { weight::REGULAR }))
                .color(if item.current { c.text } else { v.p.mute }),
        );
    if item.current {
        name = name.child(icon(&CHECK, 10.0).color(c.accent_text));
    }
    let pick = item.pick;
    choice_card(v.p, item.key, item.name, item.current, None, move |s: &mut App, tx| pick(s, tx))
        .role("button")
        .size(TILE_W, TILE_H)
        .padding(TILE_PAD)
        .gap(6.0)
        .items_center()
        .justify_center()
        .cursor(rune::Cursor::Pointer)
        .help(item.name)
        .child(plate)
        .child(name)
}
