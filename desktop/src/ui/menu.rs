//! Quire's in-app menus (WR-193), one layer each (`crate::layer::Menu`): the folder's menu
//! under its name, the tree's, the editor's (WR-135, SHEET-032), the page's block menu (RD-68),
//! the map node menu (MAP-062), and the board card menu (BRD-028).
//!
//! Every menu composes from the desktop design system (`design/system/DESIGN.md`): `popup_frame`
//! (`radius::FIELD`, `Elevation::Popup`, `space::PX_4` outer padding), `size::MENU_ROW` (30 pt)
//! rows with a 14 pt Phosphor icon, `styles::nav(panel::BODY, false)` label, compact `<kbd>`
//! keycap badges (`components::kbd`), 1 px hairline group dividers, destructive error ink, and
//! `tokens::state::DISABLED_CONTENT` opacity when disabled.
//!
//! A menu works from the keyboard as a native one does (Rune's `menu` focus group): Up and
//! Down move through its items and wrap, a letter jumps to the next item it starts, Enter or
//! Space picks, Esc closes. Opened from the keyboard (Enter on the folder's name, the Menu key
//! or Shift+F10), its first item shows marked; the pointer and the keys share one highlight.

use std::borrow::Cow;

use rune::{El, Icon};

use super::V;
use super::icons;
use super::layer::Card;
use super::tokens::motion;
use crate::app::App;
use crate::folders::MenuOn;
use crate::keymap;
use crate::layer::{Menu, MenuOf};
use crate::md;

type Run = Box<dyn Fn(&mut App, &mut rune::Tx)>;

/// A menu entry: an interactive row or a horizontal group divider.
enum Entry {
    Row(Item),
    Sep,
}

/// Child submenu attached to a menu row (`Export ›`, `Move to ›`, `P-MOT-02`).
struct Submenu {
    key: &'static str,
    min_w: f32,
    entries: Vec<Entry>,
}

/// A row of a menu: its icon, name, optional shortcut badge, optional radio/checkbox indicator,
/// optional trigger-aligned submenu, and what it does. `key` names the row where a test or check
/// reaches it; the others are `tm-<index>` (counting rows only, not dividers).
struct Item {
    key: Option<&'static str>,
    dyn_key: Option<String>,
    icon: &'static Icon,
    dot: Option<rune::Color>,
    label: Cow<'static, str>,
    keys: Option<String>,
    check: Option<super::components::MenuCheck>,
    submenu: Option<Submenu>,
    enabled: bool,
    destructive: bool,
    run: Run,
}

fn item(ic: &'static Icon, label: impl Into<Cow<'static, str>>, run: Run) -> Item {
    Item {
        key: None,
        dyn_key: None,
        icon: ic,
        dot: None,
        label: label.into(),
        keys: None,
        check: None,
        submenu: None,
        enabled: true,
        destructive: false,
        run,
    }
}

fn submenu_item(key: &'static str, ic: &'static Icon, label: impl Into<Cow<'static, str>>, sub_key: &'static str, min_w: f32, entries: Vec<Entry>) -> Item {
    Item {
        key: Some(key),
        submenu: Some(Submenu { key: sub_key, min_w, entries }),
        ..item(ic, label, Box::new(|_, _| {}))
    }
}

fn entry(it: Item) -> Entry {
    Entry::Row(it)
}

/// Pushes a group divider only when the previous entry is a row (prevents leading or double dividers).
fn push_sep(entries: &mut Vec<Entry>) {
    if matches!(entries.last(), Some(Entry::Row(_))) {
        entries.push(Entry::Sep);
    }
}

/// The open menu's card, gated by `source`: keyboard opens (`Shift+F10`, `M`, Menu key) appear
/// instantly (`Transition::none()`); pointer clicks keep `modal_spring()` feedback (`P-MOT-01`).
pub(super) fn menu(v: V, m: &Menu, source: motion::InputSource) -> Card {
    let key = m.of.key();
    let scoped_spec = m.view_scope.to_spec();
    let mv = match &scoped_spec {
        Some(sp) => v.with_layer_view(sp),
        None => v,
    };
    let el = match &m.of {
        MenuOf::Folder => folder(v, key, m.at),
        MenuOf::Tree(on) => list(v, key, m.at, 208.0, None, 0.0, tree(v, on, m.at)),
        MenuOf::DeleteFolder(f) => confirm_delete_folder(v, key, f, m.at),
        MenuOf::Edit(_) => list(v, key, m.at, 208.0, None, 0.0, edit(mv)),
        MenuOf::Block(line) => list(v, key, m.at, 208.0, None, 0.0, block(mv, *line)),
        MenuOf::Node(id) => list(v, key, m.at, 224.0, None, 0.0, node(mv, *id)),
        MenuOf::MapMove(id) => map_move(mv, key, *id, m.at),
        MenuOf::BoardCard(id) => list(v, key, m.at, 216.0, None, 0.0, board_card(mv, *id)),
        MenuOf::BoardColumn(id) => list(v, key, m.at, 208.0, None, 0.0, board_column(mv, *id)),
        MenuOf::BoardMove(id) => board_move(mv, key, *id, m.at),
        MenuOf::BoardTags => super::board::tags_menu(mv, key, m.at),
        MenuOf::RecentVault(path) => list(v, key, m.at, 196.0, None, 0.0, recent_vault(path)),
        MenuOf::Tab(t) => list(v, key, m.at, 208.0, None, 0.0, tab_menu(v, t, m.at)),
        MenuOf::TableCopy(line) => list(v, key, m.at, 168.0, None, 0.0, table_copy(*line)),
        MenuOf::NoteSort => list(v, key, m.at, 160.0, None, 0.0, note_sort_menu(v)),
        MenuOf::AttachmentFilter => list(v, key, m.at, 188.0, None, 0.0, attachment_filter_menu(v)),
        MenuOf::AttachmentSort => list(v, key, m.at, 160.0, None, 0.0, attachment_sort_menu(v)),
        MenuOf::Attachment(rel) => list(v, key, m.at, 212.0, None, 0.0, attachment_tile_menu(v, rel)),
        MenuOf::OpenTabs => open_tabs_menu(v, key, m.at),
        MenuOf::CanvasCard(id) => list(v, key, m.at, 212.0, None, 0.0, canvas_card_menu(v, id)),
        MenuOf::CanvasEmpty(world) => list(v, key, m.at, 200.0, None, 0.0, canvas_empty_menu(*world)),
        MenuOf::CanvasEdge(id) => list(v, key, m.at, 196.0, None, 0.0, canvas_edge_menu(v, id)),
        MenuOf::CanvasConnectDrop { from, world } => {
            list(v, key, m.at, 212.0, None, 0.0, canvas_connect_drop_menu(from, *world))
        }
        MenuOf::CanvasLiftPicker(id) => {
            let (head, head_h) = picker_head("Lift block or section", v.p);
            list(v, key, m.at, 260.0, head, head_h, canvas_lift_picker_menu(v, id))
        }
        MenuOf::CanvasMoveBlock { lifted_id, target_id } => {
            confirm_canvas_move_block(v, key, lifted_id, target_id, m.at)
        }
    };
    Card { el: el.transition(motion::modal_fade(source)), plane: None }
}

fn into_component_entries(entries: Vec<Entry>) -> Vec<super::components::MenuEntry> {
    entries
        .into_iter()
        .map(|e| match e {
            Entry::Sep => super::components::MenuEntry::Sep,
            Entry::Row(it) => super::components::MenuEntry::Row(super::components::MenuItem {
                key: it.key,
                dyn_key: it.dyn_key,
                icon: it.icon,
                dot: it.dot,
                label: it.label,
                keys: it.keys,
                check: it.check,
                submenu: it.submenu.map(|sub| super::components::MenuSubmenu {
                    key: sub.key.to_string(),
                    min_w: sub.min_w,
                    entries: into_component_entries(sub.entries),
                }),
                enabled: it.enabled,
                destructive: it.destructive,
                direct: false,
                run: it.run,
            }),
        })
        .collect()
}

/// Delegates to canonical [`super::components::menu_list`].
fn list(v: V, key: &str, at: (f32, f32), min_w: f32, head: Option<El>, head_h: f32, entries: Vec<Entry>) -> El {
    super::components::menu_list(v, key, Some(at), min_w, head, head_h, into_component_entries(entries))
}

/// The folder switcher's menu: up to 3 most recent vaults with the active folder checked,
/// followed by a divider and `More…` (which opens the Welcome screen).
fn folder(v: V, key: &str, at: (f32, f32)) -> El {
    let min_w: f32 = 208.0;
    let mut entries: Vec<Entry> = Vec::new();
    for (i, vault) in v.s.persist.vaults.iter().take(3).enumerate() {
        let is_current = v.s.vault.as_ref().is_some_and(|cur| cur.path == vault.path);
        let path = vault.path.clone();
        entries.push(entry(Item {
            dyn_key: Some(format!("menu-vault-{i}")),
            check: Some(super::components::MenuCheck::Radio(is_current)),
            ..item(
                &icons::FOLDER,
                vault.name.clone(),
                Box::new(move |s, tx| {
                    if !is_current {
                        s.open_vault(path.clone(), tx);
                    }
                }),
            )
        }));
    }
    push_sep(&mut entries);
    entries.push(entry(Item {
        key: Some("menu-more"),
        ..item(&icons::FOLDER_OPEN, "More…", Box::new(|s, tx| s.go_welcome(tx)))
    }));
    list(v, key, at, min_w, None, 0.0, entries)
}

/// Context menu on a canvas card (`MenuOf::CanvasCard`).
fn canvas_card_menu(v: V, id: &str) -> Vec<Entry> {
    let node = v
        .s
        .canvas
        .doc
        .as_ref()
        .and_then(|d| d.nodes.iter().find(|n| n.id == id));
    let mut entries = Vec::new();
    let Some(node) = node else {
        return entries;
    };
    let id1 = id.to_string();
    let id2 = id.to_string();
    let id3 = id.to_string();
    match node.kind.as_str() {
        "file" => {
            if let Some(rel) = node.file.clone()
                && crate::canvas_app::is_note_path(&rel)
            {
                let rel_open = rel.clone();
                let is_lifted = node.blocks().is_some();
                let is_locked = v.s.is_note_locked_file(&rel);
                if is_lifted {
                    let id_edit = id.to_string();
                    let id_put = id.to_string();
                    if !is_locked {
                        entries.push(entry(Item {
                            key: Some("canvas-menu-lift-edit"),
                            keys: Some(keymap::label_of("Enter")),
                            ..item(&icons::PENCIL, "Edit lifted text", Box::new(move |s, tx| {
                                s.canvas_start_lifted_edit(&id_edit, tx);
                            }))
                        }));
                    }
                    entries.push(entry(Item {
                        key: Some("canvas-menu-put-back"),
                        ..item(&icons::CLOSE, "Put back", Box::new(move |s, tx| {
                            s.canvas_put_back(&id_put, tx);
                        }))
                    }));
                    entries.push(entry(Item {
                        key: Some("canvas-menu-open-tab"),
                        keys: Some(keymap::label_of("Ctrl+Shift+Enter")),
                        ..item(&icons::EXTERNAL, "Open source note", Box::new(move |s, tx| {
                            s.open_file(&rel_open, None, tx);
                        }))
                    }));
                } else {
                    let id_peek = id.to_string();
                    let id_beside = id.to_string();
                    let id_lift = id.to_string();
                    entries.push(entry(Item {
                        key: Some("canvas-menu-step-in"),
                        keys: Some(keymap::label_of("Enter")),
                        ..item(&icons::PENCIL, "Step into note", Box::new(move |s, tx| {
                            s.canvas.selected = vec![id1.clone()];
                            s.canvas_step_in(tx);
                        }))
                    }));
                    entries.push(entry(Item {
                        key: Some("canvas-menu-peek"),
                        keys: Some("Space".into()),
                        ..item(&icons::EYE, "Peek", Box::new(move |s, tx| {
                            s.canvas.selected = vec![id_peek.clone()];
                            s.canvas_toggle_peek(tx);
                        }))
                    }));
                    entries.push(entry(Item {
                        key: Some("canvas-menu-beside"),
                        keys: Some(keymap::label_of("Ctrl+Enter")),
                        ..item(&icons::SIDEBAR_RIGHT, "Open beside", Box::new(move |s, tx| {
                            s.canvas.selected = vec![id_beside.clone()];
                            s.canvas_toggle_beside(tx);
                        }))
                    }));
                    if !is_locked {
                        entries.push(entry(Item {
                            key: Some("canvas-menu-lift"),
                            keys: Some(keymap::label_of("Shift+L")),
                            ..item(&icons::EXTERNAL, "Lift block or section…", Box::new(move |s, tx| {
                                s.canvas_open_lift_picker(&id_lift, tx);
                            }))
                        }));
                    }
                    entries.push(entry(Item {
                        key: Some("canvas-menu-layout"),
                        keys: Some("L".into()),
                        ..item(&icons::LAYOUT_RIGHT, "Change view & layout…", Box::new(move |s, tx| {
                            s.canvas_open_layout_picker(&id2, tx);
                        }))
                    }));
                    entries.push(entry(Item {
                        key: Some("canvas-menu-open-tab"),
                        keys: Some(keymap::label_of("Ctrl+Shift+Enter")),
                        ..item(&icons::EXTERNAL, "Open note in tab", Box::new(move |s, tx| {
                            s.open_file(&rel_open, None, tx);
                        }))
                    }));
                }
            } else if let Some(rel) = node.file.clone()
                && let Some(vault) = &v.s.vault
            {
                let url = format!("file://{}", vault.path.join(&rel).display());
                entries.push(entry(Item {
                    key: Some("canvas-menu-open-att"),
                    keys: Some(keymap::label_of("Enter")),
                    ..item(&icons::EXTERNAL, "Open in default app", Box::new(move |_s, tx| {
                        let _ = tx.open_url(&url);
                    }))
                }));
            }
        }
        "text" => {
            entries.push(entry(Item {
                key: Some("canvas-menu-edit"),
                keys: Some(keymap::label_of("Enter")),
                ..item(&icons::PENCIL, "Edit text", Box::new(move |s, tx| {
                    s.canvas_start_text_edit(&id1, tx);
                }))
            }));
            if node.prop_bool("sticky") == Some(true) {
                for (cid, cname) in [("sand", "Sand"), ("sage", "Sage"), ("sky", "Sky"), ("blush", "Blush"), ("lavender", "Lavender")] {
                    let id_c = id.to_string();
                    entries.push(entry(Item {
                        dyn_key: Some(format!("canvas-menu-color-{cid}")),
                        check: Some(super::components::MenuCheck::Radio(node.prop_str("color").unwrap_or("sand") == cid)),
                        ..item(&icons::STICKY, format!("Tint: {cname}"), Box::new(move |s, _| {
                            s.canvas_set_node_color(&id_c, cid);
                        }))
                    }));
                }
            }
            entries.push(entry(Item {
                key: Some("canvas-menu-make-note"),
                ..item(&icons::FILE_PLUS, "Make it a note", Box::new(move |s, tx| {
                    s.canvas_make_card_a_note(&id2, tx);
                }))
            }));
        }
        "shape" | "scene" | "link" => {
            entries.push(entry(Item {
                key: Some("canvas-menu-edit"),
                keys: Some(keymap::label_of("Enter")),
                ..item(&icons::PENCIL, "Edit label", Box::new(move |s, tx| {
                    s.canvas_start_text_edit(&id1, tx);
                }))
            }));
            // S16: allow attaching any vault image to a storyboard scene card directly from its menu.
            if node.kind == "scene"
                && let Some(vault) = &v.s.vault
            {
                let imgs: Vec<String> = crate::images::list(&vault.path)
                    .into_iter()
                    .filter(|r| crate::md::is_image(r))
                    .collect();
                if !imgs.is_empty() {
                    push_sep(&mut entries);
                    for img_rel in imgs {
                        let id_img = id.to_string();
                        let rel_pick = img_rel.clone();
                        let fname = std::path::Path::new(&img_rel)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(&img_rel)
                            .to_string();
                        let active = node.prop_str("image") == Some(img_rel.as_str());
                        entries.push(entry(Item {
                            dyn_key: Some(format!("canvas-menu-scene-img-{fname}")),
                            check: Some(super::components::MenuCheck::Radio(active)),
                            ..item(&icons::IMAGE, format!("Picture: {fname}"), Box::new(move |s, _| {
                                s.canvas_set_scene_image(&id_img, &rel_pick);
                            }))
                        }));
                    }
                }
            }
        }
        "canvas" => {
            if let Some(rel) = node.file.clone() {
                entries.push(entry(Item {
                    key: Some("canvas-menu-enter-canvas"),
                    keys: Some(keymap::label_of("Enter")),
                    ..item(&icons::CANVAS, "Enter canvas", Box::new(move |s, tx| {
                        s.canvas_enter_nested(&rel, tx);
                    }))
                }));
            }
        }
        "pile" => {
            let id_deal = id.to_string();
            let id_gather = id.to_string();
            entries.push(entry(Item {
                key: Some("canvas-menu-deal"),
                ..item(&icons::ROWS, "Deal out", Box::new(move |s, tx| {
                    s.canvas_deal_pile(&id_deal, tx);
                }))
            }));
            entries.push(entry(Item {
                key: Some("canvas-menu-gather"),
                ..item(&icons::FOLDER, "Gather", Box::new(move |s, tx| {
                    s.canvas_gather_pile(&id_gather, tx);
                }))
            }));
        }
        "group" => {
            let id_in = id.to_string();
            let id_fold = id.to_string();
            let id_ren = id.to_string();
            let id_ung = id.to_string();
            let folded = node.prop_bool("folded") == Some(true);
            entries.push(entry(Item {
                key: Some("canvas-menu-group-enter"),
                keys: Some(keymap::label_of("Enter")),
                ..item(&icons::FOLDER_OPEN, "Step inside group", Box::new(move |s, tx| {
                    s.canvas.selected = vec![id_in.clone()];
                    s.canvas_step_in(tx);
                }))
            }));
            entries.push(entry(Item {
                key: Some("canvas-menu-group-fold"),
                ..item(
                    if folded { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_RIGHT },
                    if folded { "Unfold group" } else { "Fold group" },
                    Box::new(move |s, _| {
                        s.canvas_toggle_group_fold(&id_fold);
                    }),
                )
            }));
            entries.push(entry(Item {
                key: Some("canvas-menu-group-rename"),
                ..item(&icons::PENCIL, "Rename group", Box::new(move |s, tx| {
                    s.canvas_start_group_edit(&id_ren, tx);
                }))
            }));
            entries.push(entry(Item {
                key: Some("canvas-menu-ungroup"),
                keys: Some(keymap::label_of("Ctrl+Shift+G")),
                ..item(&icons::CLOSE, "Ungroup", Box::new(move |s, tx| {
                    s.canvas.selected = vec![id_ung.clone()];
                    s.canvas_ungroup_selected(tx);
                }))
            }));
        }
        _ => {}
    }
    let show_unpath = v.s.canvas_node_on_path(id)
        || (v.s.canvas.is_selected(id) && v.s.canvas_selected_has_path());
    if show_unpath {
        let id_unpath = id.to_string();
        push_sep(&mut entries);
        entries.push(entry(Item {
            key: Some("canvas-menu-unpath"),
            ..item(&icons::CLOSE, "Remove from path", Box::new(move |s, tx| {
                s.canvas_remove_node_from_path(&id_unpath, tx);
            }))
        }));
    }
    {
        use crate::canvas_app::CanvasLayerOp;
        let id_front = id.to_string();
        let id_fwd = id.to_string();
        let id_bwd = id.to_string();
        let id_back = id.to_string();
        let layer_entries = vec![
            entry(Item {
                key: Some("canvas-menu-layer-front"),
                keys: Some(keymap::label_of("Ctrl+Shift+]")),
                enabled: v.s.canvas_can_layer_node(id, CanvasLayerOp::ToFront),
                ..item(&icons::LAYER_FRONT, "Bring to front", Box::new(move |s, tx| {
                    s.canvas_layer_node(&id_front, CanvasLayerOp::ToFront, tx);
                }))
            }),
            entry(Item {
                key: Some("canvas-menu-layer-forward"),
                keys: Some(keymap::label_of("Ctrl+]")),
                enabled: v.s.canvas_can_layer_node(id, CanvasLayerOp::Forward),
                ..item(&icons::LAYER_FORWARD, "Bring forward", Box::new(move |s, tx| {
                    s.canvas_layer_node(&id_fwd, CanvasLayerOp::Forward, tx);
                }))
            }),
            entry(Item {
                key: Some("canvas-menu-layer-backward"),
                keys: Some(keymap::label_of("Ctrl+[")),
                enabled: v.s.canvas_can_layer_node(id, CanvasLayerOp::Backward),
                ..item(&icons::LAYER_BACKWARD, "Send backward", Box::new(move |s, tx| {
                    s.canvas_layer_node(&id_bwd, CanvasLayerOp::Backward, tx);
                }))
            }),
            entry(Item {
                key: Some("canvas-menu-layer-back"),
                keys: Some(keymap::label_of("Ctrl+Shift+[")),
                enabled: v.s.canvas_can_layer_node(id, CanvasLayerOp::ToBack),
                ..item(&icons::LAYER_BACK, "Send to back", Box::new(move |s, tx| {
                    s.canvas_layer_node(&id_back, CanvasLayerOp::ToBack, tx);
                }))
            }),
        ];
        push_sep(&mut entries);
        entries.push(entry(submenu_item(
            "canvas-menu-layers",
            &icons::LAYERS,
            "Layers",
            "canvas-menu-layers-sub",
            224.0,
            layer_entries,
        )));
    }
    push_sep(&mut entries);
    entries.push(entry(Item {
        key: Some("canvas-menu-remove"),
        keys: Some(keymap::label_of("Delete")),
        destructive: true,
        ..item(&icons::TRASH, "Remove from canvas", Box::new(move |s, tx| {
            s.canvas_remove_card(&id3, tx);
        }))
    }));
    entries
}

/// Context menu on a drawn canvas edge (`MenuOf::CanvasEdge`).
fn canvas_edge_menu(v: V, id: &str) -> Vec<Entry> {
    let is_path = v
        .s
        .canvas
        .doc
        .as_ref()
        .and_then(|d| d.edges.iter().find(|e| e.id == id))
        .is_some_and(|e| e.is_path());
    let id1 = id.to_string();
    let id2 = id.to_string();
    let id3 = id.to_string();
    let id4 = id.to_string();
    vec![
        entry(Item {
            key: Some("canvas-edge-menu-label"),
            ..item(&icons::PENCIL, "Edit label", Box::new(move |s, tx| {
                s.canvas_start_edge_edit(&id1, tx);
            }))
        }),
        entry(Item {
            key: Some("canvas-edge-menu-path"),
            ..item(
                &icons::PLAY,
                if is_path { "Turn off path" } else { "Make a path" },
                Box::new(move |s, _| {
                    s.canvas_toggle_edge_path(&id4);
                }),
            )
        }),
        entry(Item {
            key: Some("canvas-edge-menu-reverse"),
            ..item(&icons::ARROW_RIGHT, "Reverse direction", Box::new(move |s, tx| {
                s.canvas_reverse_edge(&id2, tx);
            }))
        }),
        Entry::Sep,
        entry(Item {
            key: Some("canvas-edge-menu-delete"),
            keys: Some(keymap::label_of("Delete")),
            destructive: true,
            ..item(&icons::TRASH, "Delete line", Box::new(move |s, tx| {
                s.canvas_delete_edge(&id3, tx);
            }))
        }),
    ]
}

/// Picker listing every block and heading section of note card `id` to lift onto the canvas.
fn canvas_lift_picker_menu(v: V, id: &str) -> Vec<Entry> {
    let mut entries = Vec::new();
    let Some(rel) = v
        .s
        .canvas
        .doc
        .as_ref()
        .and_then(|d| d.nodes.iter().find(|n| n.id == id))
        .and_then(|n| n.file.clone())
    else {
        return entries;
    };
    if v.s.is_note_locked_file(&rel) {
        return entries;
    }
    let blocks = crate::canvas::index_note_blocks(v.s.note_text_for(&rel));
    for (idx, ib) in blocks.into_iter().enumerate() {
        let src_id = id.to_string();
        let bref = ib.block_ref.clone();
        let icon = if ib.block_ref.kind == "heading" { &icons::ROWS } else { &icons::FILE_TEXT };
        let label = if ib.block_ref.kind == "heading" {
            format!("Section: {}", ib.excerpt)
        } else {
            ib.excerpt.clone()
        };
        entries.push(entry(Item {
            dyn_key: Some(format!("canvas-lift-pick:{idx}")),
            ..item(icon, label, Box::new(move |s, tx| {
                s.canvas_lift_block(&src_id, bref.clone(), tx);
            }))
        }));
    }
    entries
}

/// Confirmation popover when dropping a lifted block card onto another note card (`Behaviour`).
fn confirm_canvas_move_block(v: V, key: &str, lifted_id: &str, target_id: &str, at: (f32, f32)) -> El {
    let target_name = v
        .s
        .canvas
        .doc
        .as_ref()
        .and_then(|d| d.nodes.iter().find(|n| n.id == target_id))
        .and_then(|n| n.file.as_deref())
        .map(crate::md::base)
        .unwrap_or("target note")
        .to_string();
    let msg = format!("Move text to {target_name}?");
    let lid = lifted_id.to_string();
    let tid = target_id.to_string();
    super::components::confirm_popover(v, key, at, msg, "canvas-move-cancel", "canvas-move-confirm", "Move", move |s: &mut App, tx| {
        s.close_layer(tx);
        s.canvas_move_lifted_to_note(&lid, &tid, tx);
    })
}

/// Quick menu when dragging a line into empty canvas space (`Behaviour` board).
fn canvas_connect_drop_menu(from: &str, world: [f32; 2]) -> Vec<Entry> {
    let f1 = from.to_string();
    let f2 = from.to_string();
    let f3 = from.to_string();
    vec![
        entry(Item {
            key: Some("canvas-drop-text"),
            ..item(&icons::FILE_TEXT, "New text card", Box::new(move |s, tx| {
                if let Some(tid) = s.canvas_new_text_card(world, "", true, tx) {
                    s.canvas_add_edge(&f1, &tid, "", false, tx);
                }
            }))
        }),
        entry(Item {
            key: Some("canvas-drop-note"),
            ..item(&icons::FILE_PLUS, "New note", Box::new(move |s, tx| {
                s.canvas.pending_connect_from = Some(f2.clone());
                s.canvas_new_note_at(world, tx);
            }))
        }),
        entry(Item {
            key: Some("canvas-drop-insert"),
            ..item(&icons::PLUS, "Existing note…", Box::new(move |s, tx| {
                s.canvas.pending_connect_from = Some(f3.clone());
                s.canvas.pending_insert_world = Some(world);
                s.canvas_open_insert(tx);
            }))
        }),
    ]
}

/// Context menu on empty canvas table space (`MenuOf::CanvasEmpty`).
fn canvas_empty_menu(world: [f32; 2]) -> Vec<Entry> {
    vec![
        entry(Item {
            key: Some("canvas-menu-insert"),
            keys: Some("I".into()),
            ..item(&icons::PLUS, "Insert note or attachment…", Box::new(|s, tx| {
                s.canvas_open_insert(tx);
            }))
        }),
        entry(Item {
            key: Some("canvas-menu-new-text"),
            keys: Some("T".into()),
            ..item(&icons::FILE_TEXT, "New text card", Box::new(move |s, tx| {
                s.canvas_new_text_card(world, "", true, tx);
            }))
        }),
        entry(Item {
            key: Some("canvas-menu-new-sticky"),
            keys: Some("S".into()),
            ..item(&icons::STICKY, "New sticky note", Box::new(move |s, tx| {
                s.canvas_new_sticky(world, "sand", true, tx);
            }))
        }),
        entry(Item {
            key: Some("canvas-menu-new-scene"),
            ..item(&icons::IMAGE, "New scene", Box::new(move |s, tx| {
                s.canvas_new_scene(world, "", None, tx);
            }))
        }),
        entry(Item {
            key: Some("canvas-menu-new-rect"),
            keys: Some("R".into()),
            ..item(&icons::RECTANGLE, "New rectangle", Box::new(move |s, tx| {
                s.canvas_new_shape("rect", world, tx);
            }))
        }),
        entry(Item {
            key: Some("canvas-menu-new-line"),
            ..item(&icons::LINE_SEGMENT, "New line shape", Box::new(move |s, tx| {
                s.canvas_new_shape("line", world, tx);
            }))
        }),
        entry(Item {
            key: Some("canvas-menu-new-note"),
            keys: Some("N".into()),
            ..item(&icons::FILE_PLUS, "New note here", Box::new(|s, tx| {
                s.canvas_new_note(tx);
            }))
        }),
        Entry::Sep,
        entry(Item {
            key: Some("canvas-menu-export-png"),
            ..item(&icons::IMAGE, "Export canvas as PNG", Box::new(|s, tx| {
                let dark = s.is_dark(s.sys_dark.get());
                s.canvas_export_png(dark, tx);
            }))
        }),
        Entry::Sep,
        entry(Item {
            key: Some("canvas-menu-fit"),
            keys: Some("F".into()),
            ..item(&icons::FIT, "Fit to view", Box::new(|s, tx| {
                s.canvas_fit_glide(false, tx);
            }))
        }),
    ]
}

/// A recent folder row's context menu on the welcome screen.
fn recent_vault(path: &std::path::Path) -> Vec<Entry> {
    let p = path.to_path_buf();
    vec![entry(Item {
        key: Some("menu-forget"),
        destructive: true,
        ..item(&icons::CLOSE, "Remove from recent", Box::new(move |s, tx| s.forget_vault(&p, tx)))
    })]
}

/// Shared lock actions for a note path in the file tree or Open shelf tab menu.
fn lock_menu_items(v: V, path: &str) -> Vec<Item> {
    let mut items = Vec::new();
    let lock_key = Some(v.s.keymap.label("note.lock")).filter(|k| !k.is_empty());
    if v.s.note_unlocked(path) {
        let (p1, p2, p3) = (path.to_string(), path.to_string(), path.to_string());
        items.push(Item {
            key: Some("menu-lock-now"),
            keys: lock_key,
            ..item(&icons::LOCK, "Lock now", Box::new(move |s, tx| s.relock_path(&p1, tx)))
        });
        items.push(Item {
            key: Some("menu-change-pass"),
            ..item(&icons::KEY, "Change password…", Box::new(move |s, tx| {
                if s.active.as_deref() != Some(p2.as_str()) {
                    s.open_file(&p2, None, tx);
                }
                s.ask_change_password(tx);
            }))
        });
        items.push(Item {
            key: Some("menu-remove-pass"),
            ..item(&icons::LOCK_OPEN, "Remove password", Box::new(move |s, tx| {
                if s.active.as_deref() != Some(p3.as_str()) {
                    s.open_file(&p3, None, tx);
                }
                s.ask_remove_password(tx);
            }))
        });
    } else if !v.s.note_locked(path) {
        let p1 = path.to_string();
        items.push(Item {
            key: Some("menu-lock"),
            keys: lock_key,
            ..item(&icons::LOCK, "Lock with password…", Box::new(move |s, tx| {
                if s.active.as_deref() != Some(p1.as_str()) {
                    s.open_file(&p1, None, tx);
                }
                s.ask_lock(tx);
            }))
        });
    }
    items
}

/// Shared `Move to ›` destination folder rows (`1..9` shortcuts on the first 9, full list scrolls
/// cleanly under `vh - 32` via native `El::scroll_fade`).
fn move_to_entries(v: V, note_path: &str, key_prefix: &str) -> Vec<Entry> {
    let cur_dir = md::dir(note_path);
    let mut folders: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    folders.insert(String::new());
    if let Some(vault) = &v.s.vault {
        for f in &vault.folders {
            if !f.is_empty() && !crate::folders::is_special_folder(f) {
                folders.insert(f.clone());
            }
        }
        for path in vault.files().keys() {
            let mut d = md::dir(path).to_string();
            while !d.is_empty() {
                folders.insert(d.clone());
                d = md::dir(&d).to_string();
            }
        }
    }
    let dests: Vec<String> = folders.into_iter().filter(|f| f.as_str() != cur_dir).collect();
    if dests.is_empty() {
        return vec![entry(Item {
            enabled: false,
            ..item(&icons::FOLDER, "No other folders", Box::new(|_, _| {}))
        })];
    }
    dests
        .into_iter()
        .enumerate()
        .map(|(idx, folder)| {
            let from = note_path.to_string();
            let target = folder.clone();
            let display = if folder.is_empty() { "Folder root".to_string() } else { folder };
            entry(Item {
                dyn_key: Some(format!("{key_prefix}-{idx}")),
                keys: (idx < 9).then(|| (idx + 1).to_string()),
                ..item(&icons::FOLDER, display, Box::new(move |s, tx| s.move_note(&from, &target, tx)))
            })
        })
        .collect()
}

/// Shared `Export ›` submenu rows (`Markdown` / `HTML`).
fn export_entries(note_path: &str, key_prefix: &str) -> Vec<Entry> {
    let p_md = note_path.to_string();
    let p_html = note_path.to_string();
    vec![
        entry(Item {
            dyn_key: Some(format!("{key_prefix}-markdown")),
            ..item(&icons::FILE_TEXT, "Markdown", Box::new(move |s, tx| s.export_note_markdown(&p_md, tx)))
        }),
        entry(Item {
            dyn_key: Some(format!("{key_prefix}-html")),
            ..item(&icons::CODE, "HTML", Box::new(move |s, tx| s.export_note_html(&p_html, tx)))
        }),
    ]
}

/// An Open shelf tab's context menu: note actions, `Move to ›` & `Export ›` submenus, lock actions,
/// then tab close actions.
fn tab_menu(v: V, t: &crate::app::Shelved, _at: (f32, f32)) -> Vec<Entry> {
    let mut entries = Vec::new();
    if let crate::app::Shelved::Tab(p) = t {
        let p1 = p.clone();
        entries.push(entry(Item {
            key: Some("menu-tab-rename"),
            ..item(&icons::PENCIL, "Rename", Box::new(move |s, tx| s.rename_note_path(&p1, tx)))
        }));
        entries.push(entry(submenu_item(
            "menu-tab-move",
            &icons::ARROW_RIGHT,
            "Move to",
            "menu-tab-move-sub",
            184.0,
            move_to_entries(v, p, "menu-tab-move-dir"),
        )));
        entries.push(entry(Item {
            enabled: !v.s.note_locked(p),
            ..submenu_item(
                "menu-tab-export",
                &icons::EXTERNAL,
                "Export",
                "menu-tab-export-sub",
                168.0,
                export_entries(p, "menu-tab-export"),
            )
        }));
    } else if let crate::app::Shelved::File(f) = t
        && v.s.note_path().as_deref() == Some(f.as_path())
        && let Some(a) = v.s.active.as_deref()
    {
        entries.push(entry(Item {
            enabled: !v.s.note_locked(a),
            ..submenu_item(
                "menu-tab-export",
                &icons::EXTERNAL,
                "Export",
                "menu-tab-export-sub",
                168.0,
                export_entries(a, "menu-tab-export"),
            )
        }));
    }
    let (t1, t2, t3) = (t.clone(), t.clone(), t.clone());
    entries.push(entry(Item {
        key: Some("menu-tab-copy-path"),
        ..item(&icons::COPY, "Copy path", Box::new(move |s, tx| s.copy_shelved_path(&t1, tx)))
    }));
    if let crate::app::Shelved::Tab(p) = t {
        let pinned = v.s.is_pinned(p);
        let pin_path = p.clone();
        entries.push(entry(Item {
            key: Some("menu-tab-pin"),
            ..item(
                &icons::PIN,
                if pinned { "Unpin note" } else { "Pin note" },
                Box::new(move |s, _| s.toggle_pin(&pin_path)),
            )
        }));
    }
    let lock_items = match t {
        crate::app::Shelved::Tab(p) => lock_menu_items(v, p),
        crate::app::Shelved::Canvas(_) | crate::app::Shelved::Attachments => Vec::new(),
        crate::app::Shelved::File(f) => {
            if v.s.note_path().as_deref() == Some(f.as_path())
                && let Some(a) = v.s.active.as_deref()
            {
                lock_menu_items(v, a)
            } else {
                Vec::new()
            }
        }
    };
    if !lock_items.is_empty() {
        push_sep(&mut entries);
        entries.extend(lock_items.into_iter().map(entry));
    }
    push_sep(&mut entries);
    let close_key = Some(v.s.keymap.label("app.close-tab")).filter(|k| !k.is_empty());
    entries.push(entry(Item {
        key: Some("menu-tab-close"),
        keys: close_key,
        ..item(&icons::CLOSE, "Close", Box::new(move |s, tx| {
            s.close_shelved(&t2);
            s.keys_to_note(tx);
        }))
    }));
    entries.push(entry(Item {
        key: Some("menu-tab-close-others"),
        enabled: v.s.shelf().len() > 1,
        ..item(&icons::CLOSE, "Close others", Box::new(move |s, tx| s.close_other_shelved(&t3, tx)))
    }));
    entries.push(entry(Item {
        key: Some("menu-tab-close-all"),
        enabled: !v.s.shelf().is_empty(),
        ..item(&icons::CLOSE, "Close all tabs", Box::new(|s, tx| s.close_all_tabs(tx)))
    }));
    entries
}

/// The tree's menu: grouped into create, organise/lock, and destructive actions.
fn tree(v: V, on: &MenuOn, at: (f32, f32)) -> Vec<Entry> {
    match on.clone() {
        MenuOn::Folder(f) if f == crate::images::ATTACHMENTS => vec![
            entry(Item {
                key: Some("menu-open-gallery"),
                ..item(&icons::IMAGE, "Open gallery", Box::new(|s, tx| s.open_attachments(tx)))
            }),
            entry(Item {
                key: Some("menu-copy-attachments-path"),
                ..item(
                    &icons::COPY,
                    "Copy path",
                    Box::new(|s, tx| s.copy_shelved_path(&crate::app::Shelved::Attachments, tx)),
                )
            }),
        ],
        MenuOn::Folder(f) if f == crate::canvas::CANVASES_DIR => vec![
            entry(Item {
                key: Some("menu-new-canvas"),
                ..item(&icons::CANVAS, "New canvas", Box::new(|s, tx| s.new_canvas(None, tx)))
            }),
        ],
        MenuOn::Folder(f) => {
            let (f2, f3, f4) = (f.clone(), f.clone(), f.clone());
            vec![
                entry(item(&icons::FILE_PLUS, "New note here", Box::new(move |s, tx| s.new_note_in(Some(&f), None, tx)))),
                entry(item(&icons::FOLDER_PLUS, "New folder here", Box::new(move |s, tx| s.start_new_folder(&f2, tx)))),
                Entry::Sep,
                entry(Item {
                    key: Some("menu-rename-folder"),
                    ..item(&icons::PENCIL, "Rename folder", Box::new(move |s, tx| s.start_rename_folder(&f3, tx)))
                }),
                Entry::Sep,
                entry(Item {
                    destructive: true,
                    ..item(&icons::TRASH, "Delete folder", Box::new(move |s, tx| s.ask_delete_folder(&f4, at, tx)))
                }),
            ]
        }
        MenuOn::Note(n) => {
            let (n1, n2) = (n.clone(), n.clone());
            let mut entries = vec![
                entry(item(&icons::FILE_PLUS, "New note here", Box::new(move |s, tx| s.new_note_in(Some(md::dir(&n1)), None, tx)))),
                Entry::Sep,
                entry(item(&icons::PENCIL, "Rename", Box::new(move |s, tx| {
                    s.open_file(&n2, None, tx);
                    s.start_rename(tx);
                }))),
                entry(submenu_item(
                    "menu-move-folder",
                    &icons::ARROW_RIGHT,
                    "Move to",
                    "menu-move-folder-sub",
                    184.0,
                    move_to_entries(v, &n, "menu-move-dir"),
                )),
                entry(Item {
                    enabled: !v.s.note_locked(&n),
                    ..submenu_item(
                        "menu-export",
                        &icons::EXTERNAL,
                        "Export",
                        "menu-export-sub",
                        168.0,
                        export_entries(&n, "menu-export"),
                    )
                }),
                {
                    let pinned = v.s.is_pinned(&n);
                    let pin_path = n.clone();
                    entry(Item {
                        key: Some("menu-pin-note"),
                        ..item(
                            &icons::PIN,
                            if pinned { "Unpin note" } else { "Pin note" },
                            Box::new(move |s, _| s.toggle_pin(&pin_path)),
                        )
                    })
                },
            ];
            let lock_items = lock_menu_items(v, &n);
            if !lock_items.is_empty() {
                push_sep(&mut entries);
                entries.extend(lock_items.into_iter().map(entry));
            }
            push_sep(&mut entries);
            entries.push(entry(Item {
                key: Some("menu-delete-note"),
                destructive: true,
                ..item(&icons::TRASH, "Delete note", Box::new(move |s, tx| {
                    s.delete_path(&n);
                    s.row_deleted(tx);
                }))
            }));
            entries
        }
        MenuOn::Canvas(rel) => {
            let (p_open, p_ren, p_copy, p_del) = (rel.clone(), rel.clone(), rel.clone(), rel.clone());
            vec![
                entry(Item {
                    key: Some("menu-open-canvas"),
                    ..item(&icons::CANVAS, "Open canvas", Box::new(move |s, tx| s.open_canvas(&p_open, tx)))
                }),
                entry(Item {
                    key: Some("menu-rename-canvas"),
                    ..item(&icons::PENCIL, "Rename", Box::new(move |s, tx| s.rename_canvas_path(&p_ren, tx)))
                }),
                entry(Item {
                    key: Some("menu-copy-canvas-path"),
                    ..item(
                        &icons::COPY,
                        "Copy path",
                        Box::new(move |s, tx| s.copy_shelved_path(&crate::app::Shelved::Canvas(p_copy.clone()), tx)),
                    )
                }),
                Entry::Sep,
                entry(Item {
                    key: Some("menu-delete-canvas"),
                    destructive: true,
                    ..item(&icons::TRASH, "Move to trash", Box::new(move |s, tx| {
                        s.delete_canvas(&p_del);
                        s.row_deleted(tx);
                    }))
                }),
            ]
        }
        MenuOn::Root => vec![
            entry(item(&icons::FILE_PLUS, "New note", Box::new(|s, tx| s.new_note_in(Some(""), None, tx)))),
            entry(item(&icons::CANVAS, "New canvas", Box::new(|s, tx| s.new_canvas(None, tx)))),
            entry(item(&icons::FOLDER_PLUS, "New folder", Box::new(|s, tx| s.start_new_folder("", tx)))),
        ],
    }
}

/// The editor's menu (WR-135, SHEET-032): Clipboard (Cut, Copy, Paste), History & selection
/// (Undo, Redo, Select all), and Follow link when over a link in Source. Cut/Copy/Paste stay
/// first so Paste remains `tm-2`.
fn edit(v: V) -> Vec<Entry> {
    let selected = v.s.edit_menu_selected();
    let send = |c: char, shift: bool| -> Run {
        // As Rune's own field menu sends them.
        let mods = rune::Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), shift, ..rune::Mods::default() };
        Box::new(move |_, tx| tx.send_key(rune::KeyEvent { key: rune::Key::Command(c), mods }))
    };
    let mut entries = vec![
        entry(Item { keys: Some(keymap::cmd_label('x')), enabled: selected, ..item(&icons::SCISSORS, "Cut", send('x', false)) }),
        entry(Item { keys: Some(keymap::cmd_label('c')), enabled: selected, ..item(&icons::COPY, "Copy", send('c', false)) }),
        entry(Item { keys: Some(keymap::cmd_label('v')), ..item(&icons::CLIPBOARD, "Paste", send('v', false)) }),
    ];
    if v.s.writing() {
        entries.push(entry(Item {
            key: Some("menu-copy-html"),
            ..item(&icons::CODE, "Copy as rich text / HTML", Box::new(App::copy_selection_or_note_rich_html))
        }));
    }
    entries.extend([
        Entry::Sep,
        entry(Item { keys: Some(keymap::cmd_label('z')), ..item(&icons::RESET, "Undo", send('z', false)) }),
        entry(Item { keys: Some(keymap::label_of("Ctrl+Shift+Z")), ..item(&icons::REDO, "Redo", send('z', true)) }),
        entry(Item { keys: Some(keymap::cmd_label('a')), ..item(&icons::SELECTION_ALL, "Select all", send('a', false)) }),
    ]);
    let in_source_editor = v.s.sheet().is_none()
        && v.view.map_or(v.s.mode, |sp| sp.mode) == crate::app::Mode::Source;
    if in_source_editor {
        let key_of = |id: &str| Some(v.s.keymap.label(id)).filter(|k| !k.is_empty());
        let st = v.s.settings();
        entries.push(Entry::Sep);
        entries.push(entry(Item {
            key: Some("menu-paragraph-focus"),
            keys: key_of("writer.paragraph-focus"),
            check: Some(super::components::MenuCheck::Checkbox(st.paragraph_focus)),
            ..item(&icons::FOCUS, "Paragraph focus", Box::new(App::toggle_paragraph_focus))
        }));
        entries.push(entry(Item {
            key: Some("menu-typewriter"),
            keys: key_of("writer.typewriter"),
            check: Some(super::components::MenuCheck::Checkbox(st.typewriter_scroll)),
            ..item(&icons::TYPEWRITER, "Typewriter scrolling", Box::new(App::toggle_typewriter))
        }));
    }
    let has_link = in_source_editor
        && v.note().and_then(|a| v.s.edits.get(a)).is_some_and(|e| {
            crate::writer::link_at_caret(&e.text, e.focus.min(e.text.len())).is_some()
        });
    if has_link {
        let follow_key = Some(v.s.keymap.label("writer.follow-link")).filter(|k| !k.is_empty());
        entries.push(Entry::Sep);
        entries.push(entry(Item {
            key: Some("menu-follow-link"),
            keys: follow_key,
            ..item(&icons::EXTERNAL, "Follow link", Box::new(App::follow_link_at_caret))
        }));
    }
    entries
}

/// The block menu (RD-68): Copy group, block-specific actions (code copy/wrap, diff copy,
/// mermaid diagram/source toggle & expand, table copy formats & expand), then Edit group when unlocked.
/// Each row names its key from the active keymap where it has one.
fn canvas_card_id_of(v: V) -> Option<String> {
    v.view
        .and_then(|sp| match &sp.id {
            crate::note_view::ViewId::Card(cid) => Some(cid.clone()),
            _ => None,
        })
        .or_else(|| v.s.is_canvas_tab().then(|| v.s.canvas.stepped_in.clone()).flatten())
}

fn slice_lines(text: &str, range: std::ops::Range<usize>) -> String {
    text.lines()
        .enumerate()
        .filter(|(idx, _)| *idx >= range.start && *idx < range.end)
        .map(|(_, l)| l)
        .collect::<Vec<_>>()
        .join("\n")
}

fn canvas_open_link_entry(nid: &str, markdown_slice: &str) -> Option<Entry> {
    let links = crate::canvas_app::extract_markdown_links(markdown_slice);
    if links.is_empty() {
        return None;
    }
    if links.len() == 1 {
        let (label, target) = links.into_iter().next()?;
        let nid = nid.to_string();
        return Some(entry(Item {
            key: Some("canvas-menu-open-link"),
            ..item(
                &icons::LINK,
                format!("Open {label} on canvas"),
                Box::new(move |s, tx| {
                    let _ = s.canvas_open_link_on_canvas(&nid, target.clone(), tx);
                }),
            )
        }));
    }
    let sub: Vec<Entry> = links
        .into_iter()
        .enumerate()
        .map(|(idx, (label, target))| {
            let nid = nid.to_string();
            entry(Item {
                dyn_key: Some(format!("canvas-menu-open-link-{idx}")),
                ..item(
                    &icons::LINK,
                    label,
                    Box::new(move |s, tx| {
                        let _ = s.canvas_open_link_on_canvas(&nid, target.clone(), tx);
                    }),
                )
            })
        })
        .collect();
    Some(entry(submenu_item(
        "canvas-menu-open-links",
        &icons::LINK,
        "Open link on canvas",
        "canvas-menu-open-links-sub",
        220.0,
        sub,
    )))
}

fn block(v: V, line: usize) -> Vec<Entry> {
    use crate::blocks::Kind;
    use crate::sheet::Scope;
    let keys = |id: &str| Some(v.s.keymap.label(id)).filter(|k| !k.is_empty());
    let with = |ic: &'static Icon, label: &'static str, keys: Option<String>, run: Run| entry(Item { keys, ..item(ic, label, run) });
    let mut entries = vec![
        with(&icons::COPY, "Copy Markdown", keys("reader.copy-block-under-pointer"), Box::new(move |s, tx| s.copy_block(line, tx))),
        with(&icons::FILE_TEXT, "Copy text", None, Box::new(move |s, tx| s.copy_block_text(line, tx))),
    ];
    let doc = v.doc();
    let block_lines = doc
        .blocks
        .iter()
        .find(|b| b.lines.start == line)
        .map(|b| b.lines.clone())
        .unwrap_or(line..line + 1);
    if let Some(nid) = canvas_card_id_of(v) {
        if let Some(rel) = v.note() {
            let slice = slice_lines(v.s.note_text_for(rel), block_lines);
            if let Some(link_entry) = canvas_open_link_entry(&nid, &slice) {
                entries.insert(0, link_entry);
            }
        }
        if v.note().is_some_and(|rel| !v.s.is_note_locked_file(rel)) {
            let has_sel = v.s.canvas_has_card_selection(&nid);
            let nid_lift = nid.clone();
            entries.insert(
                0,
                entry(Item {
                    key: Some("canvas-block-lift"),
                    keys: Some("P".into()),
                    ..item(
                        &icons::EXTERNAL,
                        if has_sel { "Lift selection onto canvas" } else { "Lift onto canvas" },
                        Box::new(move |s, tx| {
                            if s.canvas_lift_selection(&nid_lift, tx).is_none() {
                                let _ = s.canvas_lift_line(&nid_lift, line, tx);
                            }
                        }),
                    )
                }),
            );
        }
    }
    let kind = doc.blocks.iter().find(|b| b.lines.start == line).map(|b| &b.kind);
    match kind {
        Some(Kind::Heading { slug, .. }) => {
            let slug = slug.clone();
            entries.push(with(&icons::LINK, "Copy link", None, Box::new(move |s, tx| s.copy_heading_link(&slug, tx))));
        }
        Some(Kind::Code { lang, text }) => {
            let src = super::preview::code::expand_tabs(text);
            let is_mermaid = super::preview::mermaid::is_mermaid(lang);
            let show_source = is_mermaid
                && v.note().is_some_and(|a| v.reader().mermaid_source.contains(&(a.to_string(), line)));
            entries.push(entry(Item {
                key: Some("menu-copy-code"),
                ..item(
                    &icons::COPY,
                    if is_mermaid { "Copy source" } else { "Copy code" },
                    Box::new(move |s, tx| s.copy_code(&src, line, tx)),
                )
            }));
            if is_mermaid {
                push_sep(&mut entries);
                entries.push(entry(Item {
                    key: Some("menu-mermaid-toggle"),
                    ..item(
                        if show_source { &icons::EYE } else { &icons::CODE },
                        if show_source { "Show diagram" } else { "Show source" },
                        Box::new(move |s, _| s.toggle_mermaid_source(line)),
                    )
                }));
                entries.push(entry(Item {
                    key: Some("menu-mermaid-expand"),
                    ..item(&icons::EXPAND, "Expand diagram", Box::new(move |s, tx| s.open_mermaid_modal(line, tx)))
                }));
            }
            if !is_mermaid || show_source {
                let wrapped = v.note().is_some_and(|a| v.reader().code_wrapped.contains(&(a.to_string(), line)));
                if !is_mermaid {
                    push_sep(&mut entries);
                }
                entries.push(entry(Item {
                    key: Some("menu-code-wrap"),
                    check: Some(super::components::MenuCheck::Checkbox(wrapped)),
                    ..item(
                        &icons::WRAP,
                        if wrapped { "Unwrap lines" } else { "Wrap lines" },
                        Box::new(move |s, _| s.toggle_code_wrap(line)),
                    )
                }));
            }
        }
        Some(Kind::Diff { text, .. }) => {
            let src = super::preview::code::expand_tabs(text);
            entries.push(entry(Item {
                key: Some("menu-copy-code"),
                ..item(&icons::COPY, "Copy diff", Box::new(move |s, tx| s.copy_code(&src, line, tx)))
            }));
        }
        Some(Kind::Table(_)) => {
            entries.push(entry(submenu_item(
                "menu-table-copy",
                &icons::COPY,
                "Copy table",
                "menu-table-copy-sub",
                168.0,
                table_copy(line),
            )));
            push_sep(&mut entries);
            entries.push(entry(Item {
                key: Some("menu-table-expand"),
                ..item(&icons::EXPAND, "Expand table", Box::new(move |s, tx| s.open_table_modal(line, tx)))
            }));
        }
        _ => {}
    }
    if v.note().is_some_and(|a| !v.s.note_locked(a)) {
        push_sep(&mut entries);
        entries.push(with(&icons::PENCIL, "Edit block", keys("reader.edit-block"), Box::new(move |s, tx| s.edit_block_at(line, Scope::Block, tx))));
        entries.push(with(&icons::EXPAND, "Edit section", keys("reader.edit-section"), Box::new(move |s, tx| s.edit_block_at(line, Scope::Section, tx))));
        push_sep(&mut entries);
        entries.push(entry(Item {
            key: Some("menu-copy-block-html"),
            ..item(&icons::CODE, "Copy as rich text / HTML", Box::new(move |s, tx| s.copy_block_html(line, tx)))
        }));
    }
    entries
}

/// The Preview table `Copy ⌄` menu (`P-PRV-04`): Markdown, CSV, and TSV.
fn table_copy(line: usize) -> Vec<Entry> {
    use crate::blocks::TableFormat;
    vec![
        entry(Item {
            key: Some("menu-table-copy-md"),
            ..item(&icons::FILE_TEXT, "Markdown", Box::new(move |s, tx| s.copy_table(line, TableFormat::Markdown, tx)))
        }),
        entry(Item {
            key: Some("menu-table-copy-csv"),
            ..item(&icons::ROWS, "CSV", Box::new(move |s, tx| s.copy_table(line, TableFormat::Csv, tx)))
        }),
        entry(Item {
            key: Some("menu-table-copy-tsv"),
            ..item(&icons::ROWS, "TSV", Box::new(move |s, tx| s.copy_table(line, TableFormat::Tsv, tx)))
        }),
    ]
}

/// The sidebar note tree sort menu (`P-SIDE-03`): A–Z, Modified, and Created with radio indicators.
fn note_sort_menu(v: V) -> Vec<Entry> {
    use super::components::MenuCheck;
    use crate::sidebar::NoteSort;
    let cur = v.s.note_sort;
    vec![
        entry(Item {
            key: Some("menu-sort-name"),
            check: Some(MenuCheck::Radio(cur == NoteSort::Name)),
            ..item(&icons::SORT, NoteSort::Name.label(), Box::new(|s, _| s.set_note_sort(NoteSort::Name)))
        }),
        entry(Item {
            key: Some("menu-sort-modified"),
            check: Some(MenuCheck::Radio(cur == NoteSort::Modified)),
            ..item(&icons::CLOCK, NoteSort::Modified.label(), Box::new(|s, _| s.set_note_sort(NoteSort::Modified)))
        }),
        entry(Item {
            key: Some("menu-sort-created"),
            check: Some(MenuCheck::Radio(cur == NoteSort::Created)),
            ..item(&icons::CALENDAR, NoteSort::Created.label(), Box::new(|s, _| s.set_note_sort(NoteSort::Created)))
        }),
    ]
}

fn attachment_filter_menu(v: V) -> Vec<Entry> {
    use super::components::MenuCheck;
    use crate::attachments::AttachmentFilter;
    let cur = v.s.attachments.filter;
    let inv = v.s.attachments_inventory();
    let unlinked_lbl = format!("Unlinked ({})", inv.unlinked_count);
    vec![
        entry(Item {
            key: Some(AttachmentFilter::All.key()),
            check: Some(MenuCheck::Radio(cur == AttachmentFilter::All)),
            ..item(&icons::FUNNEL, "All", Box::new(|s, tx| {
                s.set_attachment_filter(AttachmentFilter::All);
                s.keys_to_note(tx);
            }))
        }),
        entry(Item {
            key: Some(AttachmentFilter::Images.key()),
            check: Some(MenuCheck::Radio(cur == AttachmentFilter::Images)),
            ..item(&icons::IMAGE, "Images", Box::new(|s, tx| {
                s.set_attachment_filter(AttachmentFilter::Images);
                s.keys_to_note(tx);
            }))
        }),
        entry(Item {
            key: Some(AttachmentFilter::Files.key()),
            check: Some(MenuCheck::Radio(cur == AttachmentFilter::Files)),
            ..item(&icons::FILE_TEXT, "Files", Box::new(|s, tx| {
                s.set_attachment_filter(AttachmentFilter::Files);
                s.keys_to_note(tx);
            }))
        }),
        entry(Item {
            key: Some(AttachmentFilter::Unlinked.key()),
            check: Some(MenuCheck::Radio(cur == AttachmentFilter::Unlinked)),
            ..item(&icons::CIRCLE_DASHED, unlinked_lbl, Box::new(|s, tx| {
                s.set_attachment_filter(AttachmentFilter::Unlinked);
                s.keys_to_note(tx);
            }))
        }),
    ]
}

fn attachment_sort_menu(v: V) -> Vec<Entry> {
    use super::components::MenuCheck;
    use crate::attachments::AttachmentSort;
    let cur = v.s.attachments.sort;
    vec![
        entry(Item {
            key: Some(AttachmentSort::Name.key()),
            check: Some(MenuCheck::Radio(cur == AttachmentSort::Name)),
            ..item(&icons::SORT, AttachmentSort::Name.label(), Box::new(|s, tx| {
                s.set_attachment_sort(AttachmentSort::Name);
                s.keys_to_note(tx);
            }))
        }),
        entry(Item {
            key: Some(AttachmentSort::Modified.key()),
            check: Some(MenuCheck::Radio(cur == AttachmentSort::Modified)),
            ..item(&icons::CLOCK, AttachmentSort::Modified.label(), Box::new(|s, tx| {
                s.set_attachment_sort(AttachmentSort::Modified);
                s.keys_to_note(tx);
            }))
        }),
        entry(Item {
            key: Some(AttachmentSort::Size.key()),
            check: Some(MenuCheck::Radio(cur == AttachmentSort::Size)),
            ..item(&icons::FILE_TEXT, AttachmentSort::Size.label(), Box::new(|s, tx| {
                s.set_attachment_sort(AttachmentSort::Size);
                s.keys_to_note(tx);
            }))
        }),
    ]
}

fn attachment_tile_menu(v: V, rel: &str) -> Vec<Entry> {
    let item_opt = v
        .s
        .attachments_inventory()
        .items
        .iter()
        .find(|i| i.rel == rel)
        .cloned();
    let Some(att) = item_opt else {
        return Vec::new();
    };
    let rel_open = att.rel.clone();
    let rel_jump = att.rel.clone();
    let rel_copy = att.rel.clone();
    let rel_reveal = att.rel.clone();
    let rel_del = att.rel.clone();
    let mut entries = Vec::new();
    if att.is_image {
        entries.push(entry(Item {
            key: Some("menu-att-open"),
            keys: Some("Space".into()),
            ..item(&icons::EYE, "Preview", Box::new(move |s, tx| {
                s.attachments.selected = Some(rel_open.clone());
                s.attachments_open_lightbox(tx);
            }))
        }));
    }
    if !att.backlinks.is_empty() {
        entries.push(entry(Item {
            key: Some("menu-att-jump"),
            keys: Some("↵".into()),
            ..item(&icons::ARROW_RIGHT, "Open linking note", Box::new(move |s, tx| {
                s.attachments.selected = Some(rel_jump.clone());
                s.attachments_jump_primary_note(tx);
            }))
        }));
    }
    push_sep(&mut entries);
    entries.push(entry(Item {
        key: Some("menu-att-copy"),
        keys: Some(keymap::cmd_label('c')),
        ..item(&icons::COPY, "Copy link", Box::new(move |s, tx| {
            s.attachments.selected = Some(rel_copy.clone());
            s.attachments_copy_link(tx);
        }))
    }));
    entries.push(entry(Item {
        key: Some("menu-att-reveal"),
        ..item(&icons::EXTERNAL, "Show in folder", Box::new(move |s, tx| {
            s.attachments.selected = Some(rel_reveal.clone());
            s.attachments_reveal_in_folder(tx);
        }))
    }));
    push_sep(&mut entries);
    entries.push(entry(Item {
        key: Some("menu-att-delete"),
        keys: Some(keymap::label_of("Delete")),
        destructive: true,
        ..item(&icons::TRASH, "Move to trash", Box::new(move |s, tx| {
            s.attachments.selected = Some(rel_del.clone());
            s.attachments_delete_selected(tx);
        }))
    }));
    entries
}

/// A map node's menu (MAP-062): grouped into Structure & Edit, Convert, Clipboard, and Delete.
/// The footnotes group folds and copies; a footnote edits and copies.
fn node(v: V, id: crate::map::NodeId) -> Vec<Entry> {
    use crate::map::NodeKind;
    use crate::map_app::Place;
    let t = v.s.map_tree_of(v.view);
    let Some(i) = t.find(id) else { return Vec::new() };
    let n = &t.nodes[i];
    let locked = v.note().is_some_and(|a| v.s.note_locked(a));
    let mv = v.note().and_then(|a| v.map().views.get(a));
    let on = |key: &'static str, ic: &'static Icon, label: &'static str, keymap_id: &str, enabled: bool, destructive: bool, run: fn(&mut App, usize, &mut rune::Tx)| Item {
        key: Some(key),
        keys: Some(v.s.keymap.label(keymap_id)).filter(|k| !k.is_empty()),
        enabled,
        destructive,
        ..item(ic, label, Box::new(move |s, tx| if let Some(i) = s.map_pick(id, tx) { run(s, i, tx) }))
    };
    let in_multi = mv.is_some_and(|m| m.multi_sel.contains(&id));
    let folded = mv.is_some_and(|m| m.folds.whole(id));
    let fold_icon = if folded { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_RIGHT };
    let fold = (!n.children.is_empty()).then(|| {
        if in_multi {
            on("menu-fold", fold_icon, if folded { "Unfold" } else { "Fold" }, "map.toggle-fold", true, false, |s, _, tx| s.map_toggle_selected(false, tx))
        } else {
            on("menu-fold", fold_icon, if folded { "Unfold" } else { "Fold" }, "map.toggle-fold", true, false, |s, i, tx| s.map_toggle(i, None, false, tx))
        }
    });
    let copy = on("menu-copy", &icons::COPY, "Copy Markdown", "map.copy-node", true, false, |s, _, tx| s.map_copy(false, tx));
    let is_media = matches!(&n.body, crate::map::Body::Card(bl) if matches!(bl.kind, crate::blocks::Kind::Image { .. } | crate::blocks::Kind::Gallery { .. }));
    let preview = on("menu-preview", &icons::EYE, "Preview", "map.preview", true, false, |s, i, tx| s.map_preview_node(i, tx));
    let edit = if is_media {
        on("menu-edit", &icons::PENCIL, "Edit", "map.edit", true, false, |s, _, tx| s.map_edit_sheet(tx))
    } else {
        on("menu-edit", &icons::PENCIL, "Edit", "map.edit", true, false, |s, i, tx| s.map_edit_node(i, tx))
    };
    match n.kind {
        NodeKind::Footnotes => fold.into_iter().chain([preview, copy]).map(entry).collect(),
        NodeKind::Footnote { .. } => vec![entry(preview), entry(edit), entry(copy)],
        _ => {
            let root = i == crate::map::ROOT;
            let virtual_root = n.kind == NodeKind::Root;
            let mut entries = vec![entry(on("menu-add-child", &icons::PLUS, "Add child", "map.add-child", crate::map::takes_children(&t, i), false, |s, _, tx| s.map_add(Place::Child, tx)))];
            if !root {
                entries.push(entry(on("menu-add-sibling", &icons::PLUS, "Add sibling", "map.add-sibling", true, false, |s, _, tx| s.map_add(Place::After, tx))));
            }
            entries.push(entry(preview));
            entries.push(entry(edit));
            if !virtual_root {
                entries.push(entry(on("menu-edit-branch", &icons::MAP, "Edit branch in sheet", "map.edit-subtree", true, false, |s, i, tx| s.map_edit_branch_node(i, tx))));
            }
            if let Some(cid) = canvas_card_id_of(v) {
                if !virtual_root && !locked {
                    let cid_pull = cid.clone();
                    let line = n.own.start;
                    entries.push(entry(Item {
                        key: Some("canvas-map-lift-branch"),
                        keys: Some("P".into()),
                        ..item(&icons::MAP, "Pull branch onto canvas as map", Box::new(move |s, tx| {
                            let _ = s.canvas_lift_map_branch(&cid_pull, line, None, tx);
                        }))
                    }));
                }
                if let Some(rel) = v.note() {
                    let slice = slice_lines(v.s.note_text_for(rel), n.own.clone());
                    if let Some(link_entry) = canvas_open_link_entry(&cid, &slice) {
                        entries.push(link_entry);
                    }
                }
            }
            if let NodeKind::Item { task, .. } = n.kind
                && task != crate::blocks::Task::None
                && !locked
            {
                let done = task == crate::blocks::Task::Done;
                entries.push(entry(on(
                    "menu-toggle-task",
                    if done { &icons::CIRCLE_DASHED } else { &icons::CHECK },
                    if done { "Mark not done" } else { "Mark done" },
                    "map.toggle-task",
                    true,
                    false,
                    |s, i, tx| s.map_task_click(i, tx),
                )));
            }
            if let crate::map::Body::Card(bl) = &n.body {
                let at = n.own.start;
                match &bl.kind {
                    crate::blocks::Kind::Image { .. } => {
                        entries.push(entry(on("menu-map-expand", &icons::EXPAND, "Expand image", "", true, false, |s, i, tx| s.map_lightbox(i, 0, tx))));
                    }
                    crate::blocks::Kind::Code { lang, text } => {
                        let is_mermaid = super::preview::mermaid::is_mermaid(lang);
                        if !is_mermaid {
                            let wrapped = v.note().is_some_and(|a| v.reader().code_wrapped.contains(&(a.to_string(), at)));
                            entries.push(entry(Item {
                                key: Some("menu-code-wrap"),
                                check: Some(super::components::MenuCheck::Checkbox(wrapped)),
                                ..item(
                                    &icons::WRAP,
                                    if wrapped { "Unwrap lines" } else { "Wrap lines" },
                                    Box::new(move |s, _| s.toggle_code_wrap(at)),
                                )
                            }));
                        }
                        let src = super::preview::code::expand_tabs(text);
                        entries.push(entry(Item {
                            key: Some("menu-copy-code"),
                            ..item(
                                &icons::COPY,
                                if is_mermaid { "Copy source" } else { "Copy code" },
                                Box::new(move |s, tx| s.copy_code(&src, at, tx)),
                            )
                        }));
                    }
                    crate::blocks::Kind::Diff { text, .. } => {
                        let src = super::preview::code::expand_tabs(text);
                        entries.push(entry(Item {
                            key: Some("menu-copy-code"),
                            ..item(&icons::COPY, "Copy diff", Box::new(move |s, tx| s.copy_code(&src, at, tx)))
                        }));
                    }
                    _ => {}
                }
            }
            if root && t.props > 0 {
                entries.push(entry(Item {
                    key: Some("menu-properties"),
                    ..item(&icons::GEAR, "Edit properties", Box::new(|s, tx| s.map_props(tx)))
                }));
            }
            if let Some(f) = fold {
                entries.push(entry(f));
            }
            if !root {
                let is_isolated_here = v.s.map_branch_root() == Some(i);
                if is_isolated_here {
                    entries.push(entry(on(
                        "menu-branch-only",
                        &icons::FOCUS,
                        "Show full map",
                        "map.branch-only",
                        true,
                        false,
                        |s, _, tx| s.map_exit_branch_only(tx),
                    )));
                } else {
                    entries.push(entry(on(
                        "menu-branch-only",
                        &icons::FOCUS,
                        "Show branch only",
                        "map.branch-only",
                        true,
                        false,
                        |s, i, tx| s.map_show_branch_only(i, tx),
                    )));
                }
            }
            if !root && !locked && crate::map::can_convert(&t, i) {
                use crate::blocks::Task;
                use crate::map::{BlockKind, NewKind};
                let mut conv = Vec::new();
                if !matches!(n.kind, NodeKind::Block(BlockKind::Paragraph)) {
                    conv.push(on("menu-convert-para", &icons::PARAGRAPH, "Convert to paragraph", "map.paragraph", true, false, |s, _, tx| s.map_convert(NewKind::Paragraph, tx)));
                }
                if !matches!(n.kind, NodeKind::Heading { .. }) {
                    conv.push(on("menu-convert-heading", &icons::HEADING, "Convert to heading", "map.heading-2", true, false, |s, _, tx| s.map_convert(NewKind::Heading(2), tx)));
                }
                if !matches!(n.kind, NodeKind::Item { ordered: false, task, .. } if task != Task::None) {
                    conv.push(on("menu-convert-task", &icons::TASK, "Convert to task", "map.task", true, false, |s, _, tx| s.map_convert(NewKind::Task, tx)));
                }
                if !matches!(n.kind, NodeKind::Item { ordered: false, task: Task::None, .. }) {
                    conv.push(on("menu-convert-bullet", &icons::BULLETS, "Convert to bulleted list", "map.bulleted", true, false, |s, _, tx| s.map_convert(NewKind::Bullet, tx)));
                }
                if !matches!(n.kind, NodeKind::Item { ordered: true, .. }) {
                    conv.push(on("menu-convert-number", &icons::NUMBERS, "Convert to numbered list", "map.numbered", true, false, |s, _, tx| s.map_convert(NewKind::Number, tx)));
                }
                if !conv.is_empty() {
                    push_sep(&mut entries);
                    entries.extend(conv.into_iter().map(entry));
                }
            }
            push_sep(&mut entries);
            if !root && !locked {
                entries.push(entry(on("menu-cut", &icons::SCISSORS, "Cut", "map.cut", true, false, |s, _, tx| s.map_cut(tx))));
            }
            entries.push(entry(copy));
            entries.push(entry(on("menu-copy-branch", &icons::MAP, "Copy branch", "map.copy-subtree", true, false, |s, _, tx| s.map_copy(true, tx))));
            if !locked {
                entries.push(entry(on("menu-paste", &icons::CLIPBOARD, "Paste", "map.paste", true, false, |s, _, tx| s.map_paste_menu(tx))));
            }
            if !root {
                push_sep(&mut entries);
                entries.push(entry(on("menu-delete", &icons::TRASH, "Delete", "map.delete", true, true, |s, _, tx| s.map_delete(tx))));
            }
            entries
        }
    }
}

/// A board card's menu (BRD-028, decision 0016): View & Edit (single-card on `id`), Tags, a
/// `Move to ›` submenu of columns, Copy, and Delete (batch-aware when `id` is in `multi_sel`).
fn board_card(v: V, id: crate::map::NodeId) -> Vec<Entry> {
    let (t, model) = v.s.board_model_of(v.view);
    let Some(i) = t.find(id) else { return Vec::new() };
    let Some(card) = model.card(i) else { return Vec::new() };
    let b = v.board();
    let in_multi = b.multi_sel.contains(&id);
    let targets: Vec<usize> = if in_multi {
        let sel: Vec<usize> = b.multi_sel.iter().filter_map(|&mid| t.find(mid)).filter(|&ti| model.card(ti).is_some()).collect();
        if sel.is_empty() { vec![i] } else { sel }
    } else {
        vec![i]
    };
    let key_of = |act: &str| Some(v.s.keymap.label(act)).filter(|k| !k.is_empty());

    let mut entries = vec![
        entry(Item {
            key: Some("menu-board-open"),
            keys: key_of("board.open"),
            ..item(&icons::EYE, "Open", Box::new(move |s, tx| s.board_open_card(id, false, tx)))
        }),
        entry(Item {
            key: Some("menu-board-edit"),
            keys: key_of("board.edit"),
            ..item(&icons::PENCIL, "Edit", Box::new(move |s, tx| s.board_open_card(id, true, tx)))
        }),
    ];
    if let Some(cid) = canvas_card_id_of(v) {
        if v.note().is_some_and(|rel| !v.s.is_note_locked_file(rel)) {
            let cid_pull = cid.clone();
            let lines: Vec<usize> = targets.iter().map(|&ti| t.nodes[ti].own.start).collect();
            entries.push(entry(Item {
                key: Some("canvas-board-lift"),
                keys: Some("P".into()),
                ..item(&icons::EXTERNAL, "Pull onto canvas", Box::new(move |s, tx| {
                    let _ = s.canvas_lift_lines_at(&cid_pull, &lines, None, tx);
                }))
            }));
        }
        if let Some(rel) = v.note() {
            let slice = slice_lines(v.s.note_text_for(rel), t.nodes[i].own.clone());
            if let Some(link_entry) = canvas_open_link_entry(&cid, &slice) {
                entries.push(link_entry);
            }
        }
    }
    entries.extend([
        {
            let done = crate::board::task_state(&t, i) == Some(crate::blocks::Task::Done);
            entry(Item {
                key: Some("menu-board-toggle"),
                keys: key_of("board.toggle-task"),
                ..item(
                    if done { &icons::CIRCLE_DASHED } else { &icons::CHECK },
                    if done { "Mark not done" } else { "Mark done" },
                    Box::new(move |s, tx| {
                        if in_multi {
                            s.board_toggle_selected_task(tx);
                        } else {
                            s.board_toggle_task(id, tx);
                        }
                    }),
                )
            })
        },
        entry(Item {
            key: Some("menu-board-tags"),
            keys: key_of("board.tags"),
            ..item(&icons::TAG, "Tags…", Box::new(move |s, tx| {
                if in_multi {
                    s.board_open_tag_picker(tx);
                } else {
                    s.board_clear_multi();
                    s.board_select(id);
                    s.board_open_tag_picker_for(vec![id], tx);
                }
            }))
        }),
    ]);
    if !card.subtasks.is_empty() {
        let expanded = v.note().and_then(|a| b.expanded.get(a)).is_some_and(|set| set.contains(&id));
        let ic = if expanded { &icons::CHEVRON_RIGHT } else { &icons::CHEVRON_DOWN };
        entries.push(entry(Item {
            key: Some("menu-board-fold"),
            keys: key_of("board.toggle-fold"),
            ..item(
                ic,
                if expanded { "Fold subtasks" } else { "Unfold subtasks" },
                Box::new(move |s, tx| {
                    if in_multi {
                        s.board_toggle_selected_fold(tx);
                    } else {
                        s.board_toggle_fold(id, tx);
                    }
                }),
            )
        }));
    }
    push_sep(&mut entries);
    let moves = board_move_entries(v, id, &targets, "menu-board-move");
    if !moves.is_empty() {
        entries.push(entry(Item {
            keys: key_of("board.move-to-column"),
            ..submenu_item("menu-board-move", &icons::ARROW_RIGHT, "Move to", "menu-board-move-sub", 184.0, moves)
        }));
    }
    entries.push(entry(Item {
        key: Some("menu-board-copy"),
        keys: key_of("board.copy"),
        ..item(&icons::COPY, "Copy", Box::new(move |s, tx| {
            if !in_multi {
                s.board_clear_multi();
                s.board_select(id);
            }
            s.board_copy(tx);
        }))
    }));

    push_sep(&mut entries);
    entries.push(entry(Item {
        key: Some("menu-board-delete"),
        keys: key_of("board.delete"),
        destructive: true,
        ..item(&icons::TRASH, "Delete", Box::new(move |s, tx| {
            if !in_multi {
                s.board_clear_multi();
                s.board_select(id);
            }
            s.board_delete(tx);
        }))
    }));
    entries
}

/// A board column header's (or folded rail's) right-click context menu: New task, Open, Edit
/// column, Fold/Unfold column, and Delete column (batch-aware when `id` is in `multi_sel`).
fn board_column(v: V, id: crate::map::NodeId) -> Vec<Entry> {
    let (t, model) = v.s.board_model_of(v.view);
    let Some(i) = t.find(id) else { return Vec::new() };
    if !model.columns.iter().any(|c| c.heading == i) {
        return Vec::new();
    }
    let b = v.board();
    let folded = v.s.board_is_col_folded_of(v.view, id);
    let in_multi = b.multi_sel.contains(&id);
    let targets: Vec<crate::map::NodeId> = if in_multi {
        let mut cols: Vec<_> = model
            .columns
            .iter()
            .map(|c| t.nodes[c.heading].id)
            .filter(|cid| b.multi_sel.contains(cid))
            .collect();
        if cols.is_empty() {
            cols.push(id);
        }
        cols
    } else {
        vec![id]
    };
    let key_of = |act: &str| Some(v.s.keymap.label(act)).filter(|k| !k.is_empty());
    let fold_targets = targets.clone();
    let del_targets = targets;
    let fold_ic = if folded { &icons::CHEVRON_RIGHT } else { &icons::CHEVRON_DOWN };
    vec![
        entry(Item {
            key: Some("menu-board-col-add"),
            keys: key_of("board.new-task"),
            ..item(&icons::PLUS, "New task", Box::new(move |s, tx| s.board_new_card(id, tx)))
        }),
        entry(Item {
            key: Some("menu-board-col-open"),
            keys: key_of("board.open"),
            ..item(&icons::EYE, "Open", Box::new(move |s, tx| s.board_open_column(id, false, tx)))
        }),
        entry(Item {
            key: Some("menu-board-col-edit"),
            keys: key_of("board.edit"),
            ..item(&icons::PENCIL, "Edit column", Box::new(move |s, tx| s.board_open_column(id, true, tx)))
        }),
        entry(Item {
            key: Some("menu-board-col-fold"),
            keys: key_of("board.toggle-fold"),
            ..item(
                fold_ic,
                if folded { "Unfold column" } else { "Fold column" },
                Box::new(move |s, tx| {
                    if in_multi {
                        s.board_set_columns_folded(&fold_targets, !folded, tx);
                    } else {
                        s.board_toggle_fold_column(id, tx);
                    }
                }),
            )
        }),
        Entry::Sep,
        entry(Item {
            key: Some("menu-board-col-delete"),
            keys: key_of("board.delete"),
            destructive: true,
            ..item(&icons::TRASH, "Delete column", Box::new(move |s, tx| s.board_delete_columns(&del_targets, tx)))
        }),
    ]
}

/// Shared uppercase caption header + hairline divider for lightweight quick-picker popups.
fn picker_head(title: &str, p: &crate::theme::Pal) -> (Option<El>, f32) {
    super::components::picker_head(title, p)
}

/// The columns the cards `targets` can move to, for the `M` picker and the card menu's `Move to ›`:
/// each with its column's colour bar and a `1`..`9` key. A column every target already sits in
/// is left out; one no target may enter shows disabled.
fn board_move_entries(v: V, id: crate::map::NodeId, targets: &[usize], key_prefix: &str) -> Vec<Entry> {
    let c = crate::roles::Roles::new(v.p);
    let (t, model) = v.s.board_model_of(v.view);
    let mut entries = Vec::new();
    for (ci, col_data) in model.columns.iter().enumerate() {
        let any_movable = targets.iter().any(|&ti| {
            !(model.find_card_column(ti) == Some(ci)
                && model.find_card_slot(ti).is_some_and(|(p, _)| p == crate::board::SlotParent::Column(ci)))
        });
        if !any_movable {
            continue;
        }
        let target_slot = crate::board::Slot {
            parent: crate::board::SlotParent::Column(ci),
            index: col_data.cards.len(),
        };
        let allowed = targets
            .iter()
            .any(|&ti| crate::board::nearest_allowed(&model, &t, ti, target_slot).is_some());
        let target_key = col_data.key_id(&t);
        let col_name = t.nodes[col_data.heading].label.clone();
        let branch = t.nodes[col_data.heading].branch;
        let bar_col = crate::roles::Roles::readable_on(super::map::branch_color(&c, branch), c.bg, 3.1);
        let slot_num = entries.len() + 1;
        entries.push(entry(Item {
            dyn_key: Some(format!("{key_prefix}-{target_key}")),
            dot: Some(bar_col),
            keys: (slot_num <= 9).then(|| slot_num.to_string()),
            enabled: allowed,
            ..item(
                &icons::ARROW_RIGHT,
                col_name,
                Box::new(move |s, tx| s.board_move_card_to_column(id, target_key, tx)),
            )
        }));
    }
    entries
}

/// Quick-move column picker popup (`M` in Board mode): lists destination columns with each
/// column's branch-colour bar and `1`..`9` single-key shortcuts.
fn board_move(v: V, key: &str, id: crate::map::NodeId, at: (f32, f32)) -> El {
    let p = v.p;
    let (t, model) = v.s.board_model_of(v.view);
    let b = v.board();
    let targets: Vec<usize> = if !b.multi_sel.is_empty() && b.multi_sel.contains(&id) {
        b.multi_sel.iter().filter_map(|&mid| t.find(mid)).filter(|&ti| model.card(ti).is_some()).collect()
    } else {
        t.find(id).filter(|&i| model.card(i).is_some()).into_iter().collect()
    };
    let entries = board_move_entries(v, id, &targets, "board-move-col");
    let title = if targets.len() > 1 {
        format!("Move {} cards to column", targets.len())
    } else {
        "Move to column".to_string()
    };
    let (head, head_h) = picker_head(&title, p);
    list(v, key, at, 208.0, head, head_h, entries)
}

/// Quick-move heading picker popup (`M` in Map mode): lists valid destination headings with each
/// branch's `3 × 12` colour bar and `1`..`9` single-key shortcuts.
fn map_move(v: V, key: &str, id: crate::map::NodeId, at: (f32, f32)) -> El {
    let p = v.p;
    let c = crate::roles::Roles::new(p);
    let t = v.s.map_tree_of(v.view);
    let mv = v.note().and_then(|a| v.map().views.get(a));
    let targets: Vec<usize> = if let Some(mv) = mv
        && !mv.multi_sel.is_empty()
        && mv.multi_sel.contains(&id)
    {
        mv.multi_sel.iter().filter_map(|&mid| t.find(mid)).collect()
    } else {
        t.find(id).into_iter().collect()
    };
    let mut entries = Vec::new();
    if !targets.is_empty() {
        let mut slot_num = 1usize;
        for (h, n) in t.nodes.iter().enumerate() {
            if !matches!(n.kind, crate::map::NodeKind::Heading { .. })
                || targets.iter().any(|&g| h >= g && h < t.nodes[g].end)
                || !targets.iter().any(|&g| t.nodes[g].parent != Some(h))
                || !targets.iter().all(|&g| crate::map::zone(&t, g, crate::map::Add::Child(h)).is_ok())
            {
                continue;
            }
            let target_id = n.id;
            let bar_col = crate::roles::Roles::readable_on(super::map::branch_color(&c, n.branch), c.bg, 3.1);
            let shortcut = (slot_num <= 9).then(|| slot_num.to_string());
            slot_num += 1;
            let name = if n.label.is_empty() { "Untitled".to_string() } else { n.label.clone() };
            entries.push(entry(Item {
                dyn_key: Some(format!("map-move-head-{target_id}")),
                dot: Some(bar_col),
                keys: shortcut,
                ..item(
                    &icons::ARROW_RIGHT,
                    name,
                    Box::new(move |s, tx| s.map_move_node_to_heading(id, target_id, tx)),
                )
            }));
        }
    }
    let title = if targets.len() > 1 {
        format!("Move {} nodes to heading", targets.len())
    } else {
        "Move to heading".to_string()
    };
    let (head, head_h) = picker_head(&title, p);
    list(v, key, at, 208.0, head, head_h, entries)
}

/// The tree menu's second step for a folder with notes: what moves to the trash, and two
/// buttons. Tab moves between them, Enter or Space presses the focused one, Esc cancels.
fn confirm_delete_folder(v: V, key: &str, folder: &str, at: (f32, f32)) -> El {
    let n = v.s.notes_in(folder).len();
    let name = folder.rsplit('/').next().unwrap_or(folder);
    let msg = format!("Move {name} and its {n} {} to the trash?", if n == 1 { "note" } else { "notes" });
    let f = folder.to_string();
    super::components::confirm_popover(v, key, at, msg, "tm-cancel", "tm-delete", "Delete", move |s: &mut App, tx| {
        s.close_layer(tx);
        s.delete_folder(&f);
        s.row_deleted(tx);
    })
}

/// Top-bar open tabs dropdown (`MenuOf::OpenTabs`) anchored beneath `tabs-menu-btn`.
/// Formats each open tab just like the top bar's breadcrumb (`folder / filename`), with
/// active indicator, hover-revealed close button, top-right "Close other tabs" icon button,
/// `Alt+Up`/`Alt+Down` reorder, `Delete`/`Backspace` close, and `1..9` direct tab switching.
fn open_tabs_menu(v: V, key: &str, at: (f32, f32)) -> El {
    use rune::{Cursor, Key, KeyEvent, Mods, PointerButton, col, icon, row, text};

    use super::components::{
        Highlight, IconButton, IconButtonSize, MENU_PAD, active_bar, label, menu_pos, name_tip, note_status_icons,
        popup_frame, popup_max_h, popup_scroll,
    };
    use super::styles;
    use super::tokens::{radius, size, space};
    use crate::app::Shelved;
    use crate::roles::Roles;

    let p = v.p;
    let s = v.s;
    let quiet = Roles::panel(p);
    let shelf = s.shelf();
    let active = s.shelved();
    let style = styles::control();
    let active_style = styles::sans(styles::scale::CONTROL, styles::weight::SEMIBOLD);
    let slash_w = rune::text::measure("/", &[], style, None).0;

    let mut natural_w: f32 = 220.0;
    let head = if shelf.len() > 1
        && let Some(keep) = active.clone()
    {
        let close_others = IconButton::new(p, "tabs-close-others", &icons::X_CIRCLE, "Close other tabs")
            .size(IconButtonSize::Sm)
            .inner_radius()
            .aria_label("Close other tabs")
            .on_press(move |s: &mut App, tx| {
                s.close_other_shelved(&keep, tx);
                s.close_layer(tx);
            });
        Some(
            col()
                .w_full()
                .child(
                    row()
                        .key("tabs-menu-head")
                        .w_full()
                        .h(size::CONTROL_BAR)
                        .pl(space::PX_8)
                        .pr(space::PX_2)
                        .center_y()
                        .child(styles::caption("Open tabs", true, p))
                        .child(rune::el().grow(1.0))
                        .child(close_others),
                )
                .child(super::components::menu_sep(p)),
        )
    } else {
        None
    };
    let head_h = if head.is_some() { size::CONTROL_BAR + super::components::MENU_SEP_H } else { 0.0 };

    let mut items_col = col().w_full().gap(space::GAP_MICRO);
    for (i, t) in shelf.iter().enumerate() {
        let is_active = active.as_ref() == Some(t);
        let name_style = if is_active { active_style } else { style };
        let name_ink = if is_active { p.ink } else { p.ink2 };

        let lock_state = match t {
            Shelved::Tab(path) if s.is_locked(path) => Some((path.clone(), s.note_unlocked(path))),
            Shelved::File(_) if is_active => {
                s.active.as_deref().filter(|a| s.is_locked(a)).map(|a| (a.to_string(), s.note_unlocked(a)))
            }
            _ => None,
        };
        let conflict_path = match t {
            Shelved::Tab(path) if md::conflict_origin(path).is_some() => Some(path.clone()),
            Shelved::File(_) if is_active => {
                s.active.as_deref().filter(|a| md::conflict_origin(a).is_some()).map(str::to_string)
            }
            _ => None,
        };
        let status_path = conflict_path.as_deref().or_else(|| lock_state.as_ref().map(|(path, _)| path.as_str()));
        let status_count = usize::from(conflict_path.is_some()) + usize::from(lock_state.is_some());
        let status_w = if status_count > 0 { status_count as f32 * 16.0 + space::PX_4 } else { 0.0 };

        let (content, row_label, content_w) = match t {
            Shelved::Tab(_) | Shelved::File(_) => {
                let (dir, name, tip) = match t {
                    Shelved::Tab(p) => (md::dir(p).to_string(), md::base(p).to_string(), p.clone()),
                    Shelved::File(f) => {
                        let fname = f.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                        (
                            f.parent().map_or_else(String::new, crate::store::tilde),
                            md::base(&fname).to_string(),
                            crate::store::tilde(f),
                        )
                    }
                    Shelved::Canvas(_) | Shelved::Attachments => unreachable!(),
                };
                let mut c = row().grow(1.0).shrink().min_w(0.0).gap(space::PX_6).center_y();
                let mut w = 0.0;
                if !dir.is_empty() {
                    w += rune::text::measure(&dir, &[], style, None).0 + space::PX_6 + slash_w + space::PX_6;
                    c = c
                        .child(text(dir.clone()).font(style).color(quiet.faint).truncate_head().shrink().min_w(0.0))
                        .child(label("/", style, quiet.faint));
                }
                w += rune::text::measure(&name, &[], name_style, None).0 + status_w;
                let file_el = text(name.clone())
                    .font(name_style)
                    .color(name_ink)
                    .truncate()
                    .shrink()
                    .min_w(0.0)
                    .help_when_truncated(name_tip(&tip));
                c = c.child(file_el);
                if let Some(sp) = status_path {
                    c = c.children(note_status_icons(p, "tabs", sp, conflict_path.is_some(), lock_state.as_ref().map(|(_, u)| *u)));
                }
                let lbl = if dir.is_empty() { name } else { format!("{dir} / {name}") };
                (c, lbl, w)
            }
            Shelved::Canvas(path) => {
                let name = crate::canvas::canvas_name(path).to_string();
                let w = 14.0 + space::PX_6 + rune::text::measure(&name, &[], name_style, None).0;
                let c = row()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(space::PX_6)
                    .center_y()
                    .child(icon(&icons::CANVAS, 14.0).color(name_ink))
                    .child(text(name.clone()).font(name_style).color(name_ink).truncate().shrink().min_w(0.0));
                (c, format!("Canvases / {name}"), w)
            }
            Shelved::Attachments => {
                let w = 14.0 + space::PX_6 + rune::text::measure(crate::attachments::ATTACHMENTS_TAB, &[], name_style, None).0;
                let c = row()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(space::PX_6)
                    .center_y()
                    .child(icon(&icons::IMAGE, 14.0).color(name_ink))
                    .child(text(crate::attachments::ATTACHMENTS_TAB).font(name_style).color(name_ink).truncate().shrink().min_w(0.0));
                (c, crate::attachments::ATTACHMENTS_TAB.to_string(), w)
            }
        };

        let row_need = 2.0 * MENU_PAD + 2.0 * space::PX_8 + content_w + space::PX_6 + 24.0 + 4.0;
        natural_w = natural_w.max(row_need);

        let close_t = t.clone();
        let close_btn = IconButton::new(p, format!("tabs-close:{}", t.key()), &icons::CLOSE, "Close tab")
            .size(IconButtonSize::Sm)
            .inner_radius()
            .group_opacity(0.0, 1.0)
            .on_press_pointer(move |s: &mut App, tx| s.close_tab_in_dropdown(&close_t, false, tx));

        let (press_t, key_t) = (t.clone(), t.clone());
        let mut r = row()
            .key(format!("tabs-item:{}", t.key()))
            .w_full()
            .h(size::MENU_ROW)
            .pl(space::PX_8)
            .pr(space::PX_2)
            .gap(space::PX_6)
            .center_y()
            .radius(radius::CONTROL)
            .role("listitem")
            .checked(is_active)
            .label(row_label)
            .focusable(true)
            .focus_selected(is_active || (active.is_none() && i == 0))
            .hover_group()
            .cursor(Cursor::Pointer)
            .pointer_buttons([PointerButton::Primary, PointerButton::Middle])
            .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                if tx.button() == PointerButton::Middle {
                    s.close_tab_in_dropdown(&press_t, false, tx);
                    return;
                }
                s.close_layer(tx);
                s.activate_shelved(&press_t, tx);
            })
            .on_key(move |s: &mut App, ev: &KeyEvent, tx| {
                let alt = Mods { alt: true, ..Mods::default() };
                match (&ev.key, ev.mods) {
                    (Key::Enter, m) if m == Mods::default() => {
                        s.close_layer(tx);
                        s.activate_shelved(&key_t, tx);
                        true
                    }
                    (Key::Text(ch), m) if m == Mods::default() && ch == " " => {
                        s.close_layer(tx);
                        s.activate_shelved(&key_t, tx);
                        true
                    }
                    (Key::Delete | Key::Backspace, m) if m == Mods::default() => {
                        s.close_tab_in_dropdown(&key_t, true, tx);
                        true
                    }
                    (Key::Up | Key::Down, m) if m == alt => {
                        let cur = s.shelf();
                        if let Some(cur_i) = cur.iter().position(|x| x == &key_t) {
                            let to = if ev.key == Key::Up {
                                cur_i.checked_sub(1)
                            } else {
                                Some(cur_i + 1).filter(|&n| n < cur.len())
                            };
                            if let Some(to) = to {
                                s.move_shelved(cur_i, to);
                            }
                        }
                        true
                    }
                    _ => false,
                }
            })
            .child(content)
            .child(close_btn);
        if is_active {
            r = r.fill(Highlight::active_fill(p)).child(active_bar("tabs-active-bar", p.acc, 6.0));
        }
        items_col = items_col.child(Highlight::menu(p).apply(r));
    }

    let max_w = (v.vw - space::PX_16).min(460.0).max(220.0);
    let menu_w = natural_w.clamp(220.0, max_w).ceil();
    let rows_h = shelf.len() as f32 * size::MENU_ROW + shelf.len().saturating_sub(1) as f32 * space::GAP_MICRO;
    let head_gap = if head.is_some() && !shelf.is_empty() { space::GAP_MICRO } else { 0.0 };
    let natural_h = (2.0 * MENU_PAD + head_h + head_gap + rows_h).ceil();
    let max_h = popup_max_h(v.vh);
    let overflows = natural_h > max_h;
    let menu_h = natural_h.min(max_h);
    let (x, y) = if overflows {
        (at.0.min(v.vw - menu_w - space::PX_8).max(space::PX_8), space::PX_16)
    } else {
        menu_pos(v.vw, v.vh, at, menu_w, menu_h)
    };

    let body = if overflows {
        let scroll_max_h = (max_h - 2.0 * MENU_PAD - head_h - head_gap).max(size::MENU_ROW);
        popup_scroll("tabs-menu-scroll", scroll_max_h, items_col)
    } else {
        items_col
    };

    let tabs_for_digits = shelf;
    let mut panel = popup_frame(col(), p)
        .key(key)
        .w(menu_w)
        .padding(MENU_PAD)
        .gap(space::GAP_MICRO)
        .radius(radius::FIELD)
        .role("menu")
        .label("Open tabs")
        .focus_group()
        .children(head)
        .child(body)
        .on_key(move |s: &mut App, ev: &KeyEvent, tx| {
            if ev.mods == Mods::default()
                && let Key::Text(ch) = &ev.key
                && ch.len() == 1
                && let Some(d) = ch.chars().next().filter(|c| ('1'..='9').contains(c))
            {
                let idx = (d as usize) - ('1' as usize);
                if let Some(target) = tabs_for_digits.get(idx) {
                    s.close_layer(tx);
                    s.activate_shelved(target, tx);
                    return true;
                }
            }
            false
        });
    if overflows {
        panel = panel.max_h(max_h);
    }
    panel.absolute(x, y)
}

#[cfg(test)]
mod tests {
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    use crate::app::{App, Mode};
    use crate::layer::point_in_safe_triangle;
    use crate::ui::components::{MENU_PAD, MENU_SUB_GAP, MENU_TRAILING_SLOT, popup_max_h, submenu_pos};

    const DT: f64 = 1.0 / 60.0;

    fn rect_of(rt: &Runtime<App>, key: &str) -> Option<[f32; 4]> {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .map(|e| e.rect)
    }

    fn opacity_of(rt: &Runtime<App>, key: &str) -> Option<(f32, bool)> {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .map(|e| (e.opacity, e.exiting))
    }

    fn focused(rt: &Runtime<App>) -> Option<(String, bool)> {
        rt.elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key.map(|k| (k, e.focus_visible)))
    }

    fn setup_runtime(dir: &std::path::Path, size: (f32, f32), folders: usize) -> Runtime<App> {
        let _ = std::fs::remove_dir_all(dir);
        let vault = dir.join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        std::fs::write(vault.join("Alpha.md"), "# Alpha\n\nSome **bold** text.\n").unwrap();
        for i in 1..=folders {
            let sub = vault.join(format!("Folder-{i:02}"));
            std::fs::create_dir_all(&sub).unwrap();
            std::fs::write(sub.join("item.md"), "# Item\n").unwrap();
        }
        // SAFETY: callers hold `crate::scroll_tests::ENV`.
        unsafe {
            std::env::set_var("HOME", dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
            std::env::set_var("XDG_STATE_HOME", dir.join("state"));
        }
        let mut rt = Runtime::new(crate::app::init(), crate::ui::view, size, Env { system_dark: false, scale: 1.0 });
        rt.on_key = Some(crate::keys::on_key);
        rt.poll = Some(|s: &mut App, t, tx| s.poll(t, tx));
        rt.frame(DT);
        let v = vault.clone();
        rt.update(move |s, tx| {
            s.open_vault(v, tx);
            s.open_file("Alpha.md", None, tx);
            s.mode = Mode::Source;
        });
        for _ in 0..4 {
            rt.frame(DT);
        }
        rt
    }

    #[test]
    fn submenu_pos_aligns_first_item_and_flips_near_edge() {
        let parent = [100.0, 80.0, 208.0, 220.0];
        let trigger = [104.0, 146.0, 200.0, 30.0];
        let (sx, sy) = submenu_pos(1280.0, 800.0, parent, trigger, 168.0, 70.0);
        assert_eq!(sx, 100.0 + 208.0 + MENU_SUB_GAP);
        assert_eq!(sy, trigger[1] - MENU_PAD, "submenu top must satisfy y_sub = y_trigger - pad");
        assert_eq!(sy + MENU_PAD, trigger[1], "first submenu item must align horizontally with parent trigger");

        // Near right edge: flips cleanly to left side of parent.
        let near_right = [1040.0, 80.0, 208.0, 220.0];
        let (lx, ly) = submenu_pos(1280.0, 800.0, near_right, trigger, 168.0, 70.0);
        assert_eq!(lx, 1040.0 - MENU_SUB_GAP - 168.0);
        assert_eq!(ly, trigger[1] - MENU_PAD);

        // Tall submenu capped at vh - 32 sits cleanly at y = 16.
        let cap = popup_max_h(320.0);
        assert_eq!(cap, 288.0);
        let (_, ty) = submenu_pos(640.0, 320.0, parent, trigger, 184.0, cap);
        assert_eq!(ty, 16.0);
    }

    #[test]
    fn safe_triangle_hover_intent_geometry() {
        let sub_right = [310.0, 142.0, 184.0, 200.0];
        let origin = (220.0, 160.0);
        assert!(point_in_safe_triangle((265.0, 195.0), origin, sub_right, true), "diagonal toward lower submenu stays in corridor");
        assert!(point_in_safe_triangle((265.0, 155.0), origin, sub_right, true), "straight right stays in corridor");
        assert!(!point_in_safe_triangle((210.0, 200.0), origin, sub_right, true), "moving back left exits corridor");
        assert!(!point_in_safe_triangle((240.0, 380.0), origin, sub_right, true), "steep vertical move below submenu exits corridor");

        let sub_left = [60.0, 142.0, 184.0, 200.0];
        let origin_l = (300.0, 160.0);
        assert!(point_in_safe_triangle((265.0, 195.0), origin_l, sub_left, false), "left-flipped diagonal stays in corridor");
        assert!(!point_in_safe_triangle((315.0, 195.0), origin_l, sub_left, false), "moving right away from left submenu exits corridor");
    }

    #[test]
    fn export_html_converts_markdown_cleanly() {
        let doc = crate::blocks::build("---\ntitle: T\n---\n# Title\n\nHello **world** & `code` <x>.\n");
        let opts = crate::export_html::ExportOpts {
            title: "T",
            pal: crate::theme::theme_pal("paper", false),
            prose_font: "iA Writer Quattro S",
            code_font: "iA Writer Mono S",
            font_size: 16,
            vault_root: None,
            note_dir: "",
            embed_images: false,
        };
        let html = crate::export_html::render_document(&doc, &opts);
        assert!(html.contains("<h1 id=\"title\">Title</h1>"), "got: {html}");
        assert!(html.contains("<strong>world</strong>"), "got: {html}");
        assert!(html.contains("<code>code</code>"), "got: {html}");
        assert!(html.contains("&amp;"), "got: {html}");
    }

    /// P-MOT-02 (1): checkable/radio menu rows reserve a fixed `16 pt` trailing indicator slot so
    /// toggling never shifts labels or menu width horizontally.
    #[test]
    fn reserved_trailing_check_slot_never_shifts_labels_on_toggle() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("quire-pmot02-slot-{}", std::process::id()));
        let mut rt = setup_runtime(&dir, (1280.0, 800.0), 1);

        rt.update(|s, tx| s.focus_editor(tx));
        rt.frame(DT);
        rt.key(KeyEvent { key: Key::Function(10), mods: Mods { shift: true, ..Mods::default() } });
        rt.frame(DT);

        let menu_before = rect_of(&rt, "edit-menu").expect("edit-menu mounted");
        let slot_before = rect_of(&rt, "slot:menu-paragraph-focus").expect("16 pt trailing slot");
        let lbl_before = rect_of(&rt, "lbl:menu-paragraph-focus").expect("label rect");
        let cut_before = rect_of(&rt, "lbl:tm-0").expect("Cut label rect");
        assert!((slot_before[2] - MENU_TRAILING_SLOT).abs() < 0.01, "slot must be 16 pt wide, got {slot_before:?}");

        // Toggle Paragraph focus ON by clicking it.
        let pf = rect_of(&rt, "menu-paragraph-focus").expect("menu-paragraph-focus");
        let (px, py) = (pf[0] + pf[2] / 2.0, pf[1] + pf[3] / 2.0);
        rt.pointer_move(px, py);
        rt.frame(DT);
        rt.pointer_down(px, py);
        rt.pointer_up(px, py);
        rt.frame(DT);
        assert!(rt.state.settings().paragraph_focus, "clicking checkbox menu row toggles setting on");

        // Re-open edit-menu and verify zero horizontal shift on menu width, label, and slot.
        rt.key(KeyEvent { key: Key::Function(10), mods: Mods { shift: true, ..Mods::default() } });
        rt.frame(DT);
        let menu_after = rect_of(&rt, "edit-menu").expect("edit-menu re-opened");
        let slot_after = rect_of(&rt, "slot:menu-paragraph-focus").expect("16 pt trailing slot checked");
        let lbl_after = rect_of(&rt, "lbl:menu-paragraph-focus").expect("label rect checked");
        let cut_after = rect_of(&rt, "lbl:tm-0").expect("Cut label rect after");
        assert!((menu_after[2] - menu_before[2]).abs() < 0.01, "menu width must not shift: {menu_before:?} vs {menu_after:?}");
        assert!((slot_after[2] - MENU_TRAILING_SLOT).abs() < 0.01, "checked slot must stay 16 pt: {slot_after:?}");
        assert!((lbl_after[0] - lbl_before[0]).abs() < 0.01 && (lbl_after[2] - lbl_before[2]).abs() < 0.01, "checkbox label must not shift horizontally: {lbl_before:?} vs {lbl_after:?}");
        assert!((cut_after[0] - cut_before[0]).abs() < 0.01 && (cut_after[2] - cut_before[2]).abs() < 0.01, "sibling action row label must not shift: {cut_before:?} vs {cut_after:?}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P-MOT-02 (2): trigger-aligned submenus (`Export › Markdown / HTML`, `Move to ›`) align
    /// `y_sub = y_trigger - pad`, support `ArrowRight`/`ArrowLeft` with keyboard-instant motion
    /// (`P-MOT-01`), and preserve hover-intent safe-triangle grace across sibling rows.
    #[test]
    fn trigger_aligned_submenus_arrows_and_hover_intent_grace() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("quire-pmot02-sub-{}", std::process::id()));
        let mut rt = setup_runtime(&dir, (1280.0, 800.0), 3);

        // Open tree-menu on Alpha.md via keyboard Shift+F10.
        rt.update(|_, tx| tx.focus("file:Alpha.md", true));
        rt.frame(DT);
        rt.key(KeyEvent { key: Key::Function(10), mods: Mods { shift: true, ..Mods::default() } });
        rt.frame(DT);
        assert!(rect_of(&rt, "tree-menu").is_some(), "tree-menu must open");

        // Move focus to Export and open submenu with ArrowRight (instant, opacity 1.0 on frame 1).
        rt.update(|_, tx| tx.focus("menu-export", true));
        rt.frame(DT);
        rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
        rt.frame(DT);

        assert_eq!(opacity_of(&rt, "menu-export-sub"), Some((1.0, false)), "ArrowRight submenu opens at opacity 1.0 on frame 1");
        let trig = rect_of(&rt, "menu-export").expect("menu-export trigger");
        let sub = rect_of(&rt, "menu-export-sub").expect("menu-export-sub panel");
        let first = rect_of(&rt, "menu-export-markdown").expect("first submenu row");
        assert!((sub[1] - (trig[1] - MENU_PAD)).abs() < 0.5, "y_sub must equal y_trigger - pad: sub={sub:?} trig={trig:?}");
        assert!((first[1] - trig[1]).abs() < 0.5, "first submenu item must align horizontally with trigger row: first={first:?} trig={trig:?}");
        assert_eq!(focused(&rt), Some(("menu-export-markdown".into(), true)), "ArrowRight focuses first submenu item");

        // ArrowDown steps to HTML; ArrowLeft closes submenu instantly and refocuses trigger row.
        rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
        rt.frame(DT);
        assert_eq!(focused(&rt), Some(("menu-export-html".into(), true)));
        rt.key(KeyEvent { key: Key::Left, mods: Mods::default() });
        rt.frame(DT);
        assert_eq!(opacity_of(&rt, "menu-export-sub"), None, "ArrowLeft closes submenu immediately");
        assert_eq!(focused(&rt), Some(("menu-export".into(), true)), "ArrowLeft returns focus to trigger row");

        // Re-open Export › and pick HTML via keyboard Enter -> save dialog writes standalone HTML
        // and toast confirms HTML export.
        rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
        rt.frame(DT);
        rt.key(KeyEvent { key: Key::Down, mods: Mods::default() });
        rt.frame(DT);
        rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        rt.frame(DT);
        assert!(rt.file_dialog().is_some(), "Export › HTML opens save dialog");
        let out_html = dir.join("Alpha.html");
        rt.resolve_file_dialog(Some(out_html.clone())).unwrap();
        rt.frame(DT);
        assert_eq!(rt.state.reader.toast.as_ref().map(|t| t.0.as_str()), Some("Exported HTML"));
        let exported = std::fs::read_to_string(&out_html).expect("exported HTML file written");
        assert!(exported.starts_with("<!DOCTYPE html>"), "standalone HTML exported");

        // Pointer hover + hover-intent safe-triangle grace: hover Move to ›, then move diagonally
        // across Export › inside the triangle -> Move to › stays open while crossing!
        let row_r = rect_of(&rt, "file:Alpha.md").expect("file:Alpha.md");
        let (rx, ry) = (row_r[0] + row_r[2] / 2.0, row_r[1] + row_r[3] / 2.0);
        rt.secondary_down(rx, ry);
        rt.secondary_up(rx, ry);
        for _ in 0..4 {
            rt.frame(DT);
        }
        let mv = rect_of(&rt, "menu-move-folder").expect("menu-move-folder");
        rt.pointer_move(mv[0] + mv[2] * 0.4, mv[1] + mv[3] * 0.5);
        for _ in 0..10 {
            rt.frame(DT);
        }
        let mv_sub = rect_of(&rt, "menu-move-folder-sub").expect("Move to submenu opens on hover");
        let exp = rect_of(&rt, "menu-export").expect("Export sibling row");
        // Move diagonally down-right across Export row (inside safe triangle toward bottom of mv_sub).
        rt.pointer_move(exp[0] + exp[2] * 0.85, exp[1] + exp[3] * 0.5);
        rt.frame(DT);
        assert!(rect_of(&rt, "menu-move-folder-sub").is_some(), "diagonal hover inside safe triangle must keep Move to submenu open");
        assert!(rect_of(&rt, "menu-export-sub").is_none(), "sibling submenu must not preempt while inside safe triangle");

        // Continuing into Move to submenu clears grace and keeps it open past 0.4 s.
        rt.pointer_move(mv_sub[0] + 24.0, mv_sub[1] + mv_sub[3] * 0.6);
        for _ in 0..30 {
            rt.frame(DT);
        }
        assert!(rect_of(&rt, "menu-move-folder-sub").is_some(), "entering submenu locks it open");

        // Moving left back onto Export and resting past SUBMENU_INTENT_GRACE_SECS switches cleanly.
        rt.pointer_move(exp[0] + 20.0, exp[1] + exp[3] * 0.5);
        for _ in 0..30 {
            rt.frame(DT);
        }
        assert!(rect_of(&rt, "menu-export-sub").is_some(), "resting on Export row switches to Export submenu");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P-MOT-02 (3): tall menus and tall submenus cap height at `vh - 32` with native
    /// `El::scroll_fade` vertical scrolling.
    #[test]
    fn tall_menus_cap_at_vh_minus_32_and_scroll() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("quire-pmot02-scroll-{}", std::process::id()));
        let mut rt = setup_runtime(&dir, (640.0, 320.0), 16);

        // Open tree-menu on Alpha.md and open Move to › (16 folder rows > 480 pt tall on 320 pt viewport).
        rt.update(|s, tx| {
            s.open_menu(
                crate::layer::MenuOf::Tree(crate::folders::MenuOn::Note("Alpha.md".into())),
                (40.0, 60.0),
                tx,
            );
            tx.focus("menu-move-folder", true);
        });
        rt.frame(DT);
        rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
        rt.frame(DT);

        let sub = rect_of(&rt, "menu-move-folder-sub").expect("Move to submenu mounted");
        let cap = 320.0 - 32.0;
        assert!(sub[3] <= cap + 0.5, "tall submenu must cap at vh - 32 ({cap}), got {sub:?}");
        let scroll_r = rect_of(&rt, "menu-move-folder-sub-scroll").expect("tall submenu mounts scroll viewport");
        let first_before = rect_of(&rt, "menu-move-dir-0").expect("first folder row");
        rt.wheel(scroll_r[0] + scroll_r[2] / 2.0, scroll_r[1] + scroll_r[3] / 2.0, -160.0);
        for _ in 0..8 {
            rt.frame(DT);
        }
        let first_after = rect_of(&rt, "menu-move-dir-0").expect("first folder row after scroll");
        assert!(first_after[1] < first_before[1] - 20.0, "tall submenu must scroll vertically: before={first_before:?} after={first_after:?}");

        // Tall parent menu (edit-menu on very short 640x220 viewport -> cap = 188 pt).
        let dir2 = std::env::temp_dir().join(format!("quire-pmot02-scroll-parent-{}", std::process::id()));
        let mut short_rt = setup_runtime(&dir2, (640.0, 220.0), 1);
        short_rt.update(|s, tx| s.focus_editor(tx));
        short_rt.frame(DT);
        short_rt.key(KeyEvent { key: Key::Function(10), mods: Mods { shift: true, ..Mods::default() } });
        short_rt.frame(DT);
        let edit_r = rect_of(&short_rt, "edit-menu").expect("edit-menu mounted on short window");
        assert!(edit_r[3] <= (220.0 - 32.0) + 0.5, "tall parent menu must cap at vh - 32 (188), got {edit_r:?}");
        assert!(rect_of(&short_rt, "edit-menu-scroll").is_some(), "tall parent menu mounts scroll viewport");

        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn folder_mode_sidebar_omits_open_shelf_and_topbar_tabs_dropdown_manages_open_tabs() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("quire-open-tabs-menu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let vault = dir.join("vault");
        std::fs::create_dir_all(vault.join("Docs/Guides")).unwrap();
        std::fs::create_dir_all(vault.join("Attachments")).unwrap();
        std::fs::write(vault.join("Alpha.md"), "# Alpha\n\nBody.\n").unwrap();
        std::fs::write(vault.join("Docs/Guides/Beta.md"), "# Beta\n\nNested.\n").unwrap();
        let long_file = "A Very Long Note Filename That Must Truncate Before The Topbar Open Tabs Button.md";
        std::fs::write(vault.join(long_file), "# Long\n").unwrap();
        // SAFETY: serialized by scroll_tests::ENV.
        unsafe {
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
            std::env::set_var("XDG_DATA_HOME", dir.join("data"));
            std::env::set_var("XDG_STATE_HOME", dir.join("state"));
        }

        let mut rt = Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
        rt.on_key = Some(crate::keys::on_key);
        rt.poll = Some(|s: &mut App, t, tx| s.poll(t, tx));
        rt.frame(DT);
        let v = vault.clone();
        let long_c = long_file.to_string();
        rt.update(move |s, tx| {
            s.open_vault(v, tx);
            s.open_file("Alpha.md", None, tx);
            s.open_file("Docs/Guides/Beta.md", None, tx);
            s.open_file(&long_c, None, tx);
            s.open_file("Alpha.md", None, tx);
            s.mode = Mode::Source;
        });
        for _ in 0..10 {
            rt.frame(DT);
        }

        // 1. Folder-mode sidebar with 3 open notes has NO shelf/label-shelf/handle/open-notes;
        //    vault sits directly below side-head.
        for absent in ["shelf", "label-shelf", "handle", "open-notes"] {
            assert!(rect_of(&rt, absent).is_none(), "Folder mode sidebar must not mount `{absent}`");
        }
        let head = rect_of(&rt, "side-head").expect("side-head");
        let vault_r = rect_of(&rt, "vault").expect("vault");
        assert!(
            (vault_r[1] - (head[1] + head[3])).abs() < 4.0,
            "vault sits directly below side-head: head={head:?} vault={vault_r:?}"
        );

        // 2. `tabs-menu-btn` sits immediately beside `crumb-file` and stays visible even with a
        //    very long filename in a narrow window.
        let crumb_file = rect_of(&rt, "crumb-file").expect("crumb-file");
        let btn = rect_of(&rt, "tabs-menu-btn").expect("tabs-menu-btn");
        assert!(btn[0] >= crumb_file[0] + crumb_file[2] - 1.0, "tabs-menu-btn sits right of crumb-file: {crumb_file:?} {btn:?}");
        rt.update(move |s, tx| s.open_file(long_file, None, tx));
        rt.set_viewport((760.0, 600.0), 1.0);
        for _ in 0..10 {
            rt.frame(DT);
        }
        let title_r = rect_of(&rt, "title").expect("title");
        let btn_long = rect_of(&rt, "tabs-menu-btn").expect("tabs-menu-btn on long filename");
        assert!(
            btn_long[0] + btn_long[2] <= title_r[0] + title_r[2] + 0.5,
            "tabs-menu-btn stays inside title clip on long filename: btn={btn_long:?} title={title_r:?}"
        );

        // Restore wide window on Alpha.md.
        rt.set_viewport((1280.0, 800.0), 1.0);
        rt.update(|s, tx| s.open_file("Alpha.md", None, tx));
        for _ in 0..10 {
            rt.frame(DT);
        }

        // 3. Pointer click on `tabs-menu-btn` opens `tabs-menu` directly below it with smooth
        //    fade-in (P-MOT-01), showing `dir / name.md` formatting.
        let btn = rect_of(&rt, "tabs-menu-btn").expect("tabs-menu-btn");
        let (bx, by) = (btn[0] + btn[2] * 0.5, btn[1] + btn[3] * 0.5);
        rt.pointer_move(bx, by);
        rt.pointer_down(bx, by);
        rt.pointer_up(bx, by);
        rt.frame(DT);
        let (op1, ex1) = opacity_of(&rt, "tabs-menu").expect("tabs-menu mounted on pointer click");
        assert!(!ex1 && op1 > 0.0 && op1 < 0.99, "pointer open animates in (P-MOT-01): ({op1}, {ex1})");
        for _ in 0..20 {
            rt.frame(DT);
        }
        let menu_r = rect_of(&rt, "tabs-menu").expect("tabs-menu settled");
        assert!(menu_r[1] >= btn[1] + btn[3] - 0.5, "tabs-menu opens below tabs-menu-btn: btn={btn:?} menu={menu_r:?}");

        let row_texts = |rt: &Runtime<App>, item_key: &str| -> Vec<String> {
            let mut parts: Vec<_> = rt
                .elements()
                .into_iter()
                .filter(|e| !e.exiting && e.text.is_some() && e.path.split('/').any(|s| s == item_key))
                .collect();
            parts.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
            parts.into_iter().filter_map(|e| e.text).collect()
        };
        assert_eq!(row_texts(&rt, "tabs-item:tab:Alpha.md"), ["Alpha"]);
        assert_eq!(row_texts(&rt, "tabs-item:tab:Docs|Guides|Beta.md"), ["Docs/Guides", "/", "Beta"]);
        assert_eq!(
            row_texts(&rt, "tabs-menu-head"),
            ["OPEN TABS"],
            "tabs-menu-head shows section caption without count"
        );
        assert!(rect_of(&rt, "tabs-active-bar").is_some(), "active tab row shows accent bar");

        // 4. Clicking Beta switches to Beta and closes `tabs-menu`.
        let beta_r = rect_of(&rt, "tabs-item:tab:Docs|Guides|Beta.md").expect("Beta row");
        let (rx, ry) = (beta_r[0] + 24.0, beta_r[1] + beta_r[3] * 0.5);
        rt.pointer_move(rx, ry);
        rt.pointer_down(rx, ry);
        rt.pointer_up(rx, ry);
        for _ in 0..10 {
            rt.frame(DT);
        }
        assert_eq!(rt.state.active.as_deref(), Some("Docs/Guides/Beta.md"));
        assert!(rect_of(&rt, "tabs-menu").is_none(), "clicking a tab closes tabs-menu");

        // 5. Keyboard open (Enter on `tabs-menu-btn`) opens instantaneously at opacity 1.0 (P-MOT-01);
        //    `Alt+Up` reorders; `Delete` closes a tab keeping menu open; `Esc` closes instantaneously
        //    and returns focus to `tabs-menu-btn`.
        rt.update(|_, tx| tx.focus("tabs-menu-btn", true));
        rt.frame(DT);
        rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        rt.frame(DT);
        assert_eq!(opacity_of(&rt, "tabs-menu"), Some((1.0, false)), "keyboard open is instant at opacity 1.0");
        assert_eq!(focused(&rt).map(|(k, _)| k), Some("tabs-item:tab:Docs|Guides|Beta.md".into()));

        // Alt+Up moves Beta (index 1) to index 0.
        rt.key(KeyEvent { key: Key::Up, mods: Mods { alt: true, ..Mods::default() } });
        rt.frame(DT);
        assert_eq!(rt.state.tabs[0], "Docs/Guides/Beta.md", "Alt+Up reorders open tabs");

        // Delete closes Beta (the active tab!) and keeps tabs-menu open with Alpha focused.
        rt.key(KeyEvent { key: Key::Delete, mods: Mods::default() });
        rt.frame(DT);
        assert!(rect_of(&rt, "tabs-menu").is_some(), "closing active tab keeps tabs-menu open while others remain");
        assert_eq!(rt.state.tabs.len(), 2);
        assert_eq!(focused(&rt).map(|(k, _)| k), Some("tabs-item:tab:Alpha.md".into()));

        // Esc closes instantaneously (P-MOT-01) and returns focus to `tabs-menu-btn`.
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        rt.frame(DT);
        assert_eq!(opacity_of(&rt, "tabs-menu"), None, "Esc dismisses tabs-menu immediately");
        assert_eq!(focused(&rt).map(|(k, _)| k), Some("tabs-menu-btn".into()));

        // 6. Re-open with 3 tabs, test `1..9` direct switching, middle-click close, × close, and "Close others".
        rt.update(|s, tx| {
            s.open_file("Docs/Guides/Beta.md", None, tx);
            s.open_file("Alpha.md", None, tx);
        });
        for _ in 0..6 {
            rt.frame(DT);
        }
        rt.update(|_, tx| tx.focus("tabs-menu-btn", true));
        rt.frame(DT);
        rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        rt.frame(DT);
        // Press '2' to switch directly to the 2nd tab (long_file).
        rt.key(KeyEvent { key: Key::Text("2".into()), mods: Mods::default() });
        rt.frame(DT);
        assert_eq!(rt.state.active.as_deref(), Some(long_file), "digit '2' switches to 2nd tab");
        assert!(rect_of(&rt, "tabs-menu").is_none(), "digit switch closes tabs-menu");

        // Re-open, middle-click Beta to close it while keeping menu open.
        rt.update(|s, tx| s.open_menu(crate::layer::MenuOf::OpenTabs, (100.0, 44.0), tx));
        for _ in 0..10 {
            rt.frame(DT);
        }
        let beta_r = rect_of(&rt, "tabs-item:tab:Docs|Guides|Beta.md").expect("Beta row");
        let (mx, my) = (beta_r[0] + 20.0, beta_r[1] + beta_r[3] * 0.5);
        rt.pointer_move(mx, my);
        rt.button_down(mx, my, rune::PointerButton::Middle);
        rt.button_up(mx, my, rune::PointerButton::Middle);
        for _ in 0..6 {
            rt.frame(DT);
        }
        assert!(rect_of(&rt, "tabs-menu").is_some(), "middle-click close keeps tabs-menu open");
        assert_eq!(rt.state.tabs.len(), 2);

        // Re-open Beta, then test `×` close button and "Close others".
        rt.update(|s, tx| {
            s.close_layers(tx);
            s.open_file("Docs/Guides/Beta.md", None, tx);
            s.open_menu(crate::layer::MenuOf::OpenTabs, (100.0, 44.0), tx);
        });
        for _ in 0..10 {
            rt.frame(DT);
        }
        let x_r = rect_of(&rt, "tabs-close:tab:Alpha.md").expect("Alpha close button");
        rt.pointer_move(x_r[0] + x_r[2] * 0.5, x_r[1] + x_r[3] * 0.5);
        rt.pointer_down(x_r[0] + x_r[2] * 0.5, x_r[1] + x_r[3] * 0.5);
        rt.pointer_up(x_r[0] + x_r[2] * 0.5, x_r[1] + x_r[3] * 0.5);
        for _ in 0..6 {
            rt.frame(DT);
        }
        assert!(rect_of(&rt, "tabs-menu").is_some(), "clicking × keeps tabs-menu open while tabs remain");
        assert!(!rt.state.tabs.iter().any(|t| t == "Alpha.md"));

        let close_others = rect_of(&rt, "tabs-close-others").expect("Close others button");
        rt.pointer_move(close_others[0] + close_others[2] * 0.5, close_others[1] + close_others[3] * 0.5);
        rt.pointer_down(close_others[0] + close_others[2] * 0.5, close_others[1] + close_others[3] * 0.5);
        rt.pointer_up(close_others[0] + close_others[2] * 0.5, close_others[1] + close_others[3] * 0.5);
        for _ in 0..10 {
            rt.frame(DT);
        }
        assert_eq!(rt.state.tabs, vec!["Docs/Guides/Beta.md"], "Close others leaves only active tab");
        assert!(rect_of(&rt, "tabs-menu").is_none(), "Close others closes tabs-menu");

        // 7. Attachments tab also mounts `tabs-menu-btn` inside `att-crumb` and lists `attachments/`.
        rt.update(|s, tx| s.open_attachments(tx));
        for _ in 0..10 {
            rt.frame(DT);
        }
        assert!(rect_of(&rt, "att-crumb").is_some(), "att-crumb mounts on Attachments tab");
        let att_btn = rect_of(&rt, "tabs-menu-btn").expect("tabs-menu-btn in att-crumb");
        rt.pointer_move(att_btn[0] + att_btn[2] * 0.5, att_btn[1] + att_btn[3] * 0.5);
        rt.pointer_down(att_btn[0] + att_btn[2] * 0.5, att_btn[1] + att_btn[3] * 0.5);
        rt.pointer_up(att_btn[0] + att_btn[2] * 0.5, att_btn[1] + att_btn[3] * 0.5);
        for _ in 0..10 {
            rt.frame(DT);
        }
        assert_eq!(row_texts(&rt, "tabs-item:tab:attachments"), ["Attachments/"]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
