//! The vault's tree of folders and notes, with the new folder row and
//! a note being dragged. The rows come from `App::vault_tree`.

use rune::{El, Shape, col, el, icon, row, text, text_input};

use super::super::V;
use super::super::lists::{self, Branch};
use super::super::panel;
use super::super::styles::{medium, nav};
use super::super::icons::{
    CANVAS_FILL, CLOSE, FILE_TEXT, FOLDER_FILL, FOLDER_OPEN_FILL, IMAGE_FILL, PEN_FILL, PIN, PLUS,
    TRASH_FILL, folder_theme_ink,
};
use super::super::components::{
    Hint, Button, EmptyState, Highlight, IconButton, IconButtonSize, UndoRow, drain_remaining, input_focus_ring,
    label, name_tip, note_status_icons, popup_frame,
};
use super::super::tokens::{Zone, border, motion, space};
use super::parts::{COL, END_TEXT, GAP, ICON_IN, INNER_RADIUS, INSET, RADIUS, ROW_H, ROW_PX, ROW_TEXT, TEXT_X};
use super::ICON;
use crate::app::App;
use crate::folders::{Folder, FolderKind, MenuOn, TRASH_DIR, folder_kind, row_key};
use crate::layer::MenuOf;
use crate::md;
use crate::roles::Roles;

/// The size of a folder's "+": the smallest pointer target. The drawn icon stays 14 pt.
const TARGET: f32 = 24.0;

/// The tree: every folder and note, one Tab stop. Memoized while idle so typing, saving, mode
/// switches, and palette opens skip rebuilding the vault tree (`LIVEPACE`).
pub(super) fn tree(v: V) -> El {
    let s = v.s;
    let live_edit = s.new_folder.is_some()
        || s.renaming_folder.is_some()
        || s.sidebar_inline_undo().is_some()
        || s.dragging.as_ref().is_some_and(|d| d.active);
    if live_edit {
        return build_tree(v, true);
    }
    let Some(vault) = &s.vault else { return col() };
    let time_gen = match s.note_sort {
        crate::sidebar::NoteSort::Name => 0,
        crate::sidebar::NoteSort::Modified => vault.modified_gen(),
        crate::sidebar::NoteSort::Created => vault.born_gen(),
    };
    let version = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (
            vault.id(),
            vault.paths(),
            &vault.folders,
            &s.expanded,
            &s.pinned,
            (s.note_sort, s.note_sort_dir),
            time_gen,
            s.active.as_deref(),
            s.attachments.scan_gen,
            v.p as *const crate::theme::Pal as usize,
            &s.settings().panel_font,
        )
            .hash(&mut h);
        vault.canvas_paths().hash(&mut h);
        s.is_canvas_tab().then(|| vault.canvas_writes()).hash(&mut h);
        for (p, t) in vault.files() {
            if crate::lock::is_locked(t) {
                p.hash(&mut h);
            }
        }
        for k in s.unlocked.keys() {
            k.hash(&mut h);
        }
        h.finish()
    };
    rune::memo("tree", version, || build_tree(v, false))
}

fn build_tree(v: V, keyed: bool) -> El {
    let p = v.p;
    let s = v.s;
    let Some(root) = s.vault_tree() else { return col() };
    let mut rows = Vec::new();
    let mut ancestors = Vec::new();
    walk(v, &root, 0, &mut ancestors, &mut rows);
    append_trash(v, &mut rows);
    let rows = guides(v, rows);
    let base = if keyed { col().key("tree") } else { col() };
    let mut c = lists::list(base.w_full().gap(GAP).motion(motion::layout_glide_spring()), "tree")
        .on_secondary_press(|s: &mut App, at, tx| s.open_menu(MenuOf::Tree(MenuOn::Root), (at.x, at.y), tx));
    if root.count == 0 && root.folders.is_empty() && s.new_folder.is_none() && s.sidebar_inline_undo().is_none() {
        let new_btn = Button::outline(p, "empty-new-note", "New note")
            .sm()
            .zone(Zone::Panel)
            .focus_stop()
            .on_press(|s: &mut App, tx| s.new_note(None, tx));
        let empty = EmptyState::new(p, "side-empty-vault", "No notes yet")
            .zone(Zone::Panel)
            .icon(&FILE_TEXT)
            .subtitle("Create a note to start writing.")
            .action(new_btn)
            .el();
        c = c.child(empty);
    }
    c.children(rows)
}

/// The key of a folder's first row inside it, where Right moves to.
fn first_row(f: &Folder) -> Option<String> {
    match f.folders.first() {
        Some(sub) => Some(row_key("dir", &sub.path)),
        None => f.notes.first().map(|n| row_key("file", n)),
    }
}

struct TreeRow {
    depth: usize,
    ancestors: Vec<String>,
    folder_path: Option<String>,
    active: bool,
    el: El,
    overlay: Option<El>,
}

/// Wraps a sidebar tree/pinned row in [`lists::opener`]. Active rows already carry the full
/// selected-element fill (`Highlight::active_hover_fill`) at rest, so clear the pointer hover
/// overlay on active rows to prevent double-compositing alpha on hover.
fn tree_opener(row_el: El, p: &crate::theme::Pal, on: bool, run: impl Fn(&mut App, &mut rune::Tx) + 'static) -> El {
    let e = lists::opener(row_el, p, on, run);
    if on { e.hover(rune::Color::TRANSPARENT) } else { e }
}

/// The rows of `n`'s folders and notes, each with its depth, ancestor paths, active flag, and
/// row element, the open folders' rows under them.
fn walk(v: V, n: &Folder, depth: usize, ancestors: &mut Vec<String>, rows: &mut Vec<TreeRow>) {
    let s = v.s;
    if let Some(nf) = &s.new_folder
        && nf.parent == n.path
    {
        rows.push(TreeRow { depth, ancestors: ancestors.clone(), folder_path: None, active: false, el: new_folder_row(v, depth, &nf.edit), overlay: None });
    }
    let parent = (!n.path.is_empty()).then(|| row_key("dir", &n.path));
    for f in &n.folders {
        match folder_kind(&f.path) {
            FolderKind::Canvases => {
                let canvases = s.sorted_canvases();
                let open = s.expanded.contains(&f.path);
                let first = canvases.first().map(|p| row_key("canvas", p));
                let path = f.path.clone();
                let menu_path = f.path.clone();
                let branch = Branch::Folder { path: f.path.clone(), open, first, special: true };
                let r = lists::item(canvases_folder_row(v, f, depth, open), v.p, false, move |s: &mut App, tx| {
                    s.toggle_folder(&path, tx);
                });
                rows.push(TreeRow {
                    depth,
                    ancestors: ancestors.clone(),
                    folder_path: Some(f.path.clone()),
                    active: false,
                    el: lists::tree_arrows(r, branch, parent.clone()).on_secondary_press(move |s: &mut App, at, tx| {
                        s.open_menu(MenuOf::Tree(MenuOn::Folder(menu_path.clone())), (at.x, at.y), tx)
                    }),
                    overlay: None,
                });
                if open {
                    ancestors.push(f.path.clone());
                    let canvas_parent = Some(row_key("dir", &f.path));
                    for cpath in &canvases {
                        let on = s.active.as_deref() == Some(cpath.as_str());
                        let open_path = cpath.clone();
                        let drag_path = cpath.clone();
                        let menu_path = cpath.clone();
                        let branch_path = cpath.clone();
                        let r = tree_opener(canvas_row(v, cpath, depth + 1, on), v.p, on, move |s: &mut App, tx| {
                            s.open_canvas(&open_path, tx);
                        });
                        rows.push(TreeRow {
                            depth: depth + 1,
                            ancestors: ancestors.clone(),
                            folder_path: None,
                            active: on,
                            el: lists::tree_arrows(r, Branch::Canvas { path: branch_path }, canvas_parent.clone())
                                .on_drag(move |s: &mut App, d: &mut rune::Drag, tx| s.drag_note(&drag_path, d, tx))
                                .on_secondary_press(
                                    move |s: &mut App, at, tx| {
                                        s.open_menu(MenuOf::Tree(MenuOn::Canvas(menu_path.clone())), (at.x, at.y), tx)
                                    },
                                ),
                            overlay: None,
                        });
                    }
                    ancestors.pop();
                }
            }
            FolderKind::Attachments => {
                let on = s.is_attachments_tab();
                let menu_path = f.path.clone();
                let r = tree_opener(attachments_folder_row(v, f, depth, on), v.p, on, |s: &mut App, tx| {
                    s.open_attachments(tx);
                });
                rows.push(TreeRow {
                    depth,
                    ancestors: ancestors.clone(),
                    folder_path: Some(f.path.clone()),
                    active: on,
                    el: r.on_secondary_press(move |s: &mut App, at, tx| {
                        s.open_menu(MenuOf::Tree(MenuOn::Folder(menu_path.clone())), (at.x, at.y), tx)
                    }),
                    overlay: None,
                });
            }
            FolderKind::Trash => {}
            kind @ (FolderKind::Regular | FolderKind::Journal) => {
                let open = s.expanded.contains(&f.path);
                let holds_active = !open
                    && s.active
                        .as_deref()
                        .is_some_and(|a| a.starts_with(&format!("{}/", f.path)));
                if let Some(rf) = s.renaming_folder.as_ref().filter(|rf| rf.path == f.path) {
                    rows.push(TreeRow { depth, ancestors: ancestors.clone(), folder_path: Some(f.path.clone()), active: holds_active, el: rename_folder_row(v, depth, kind, open, &rf.edit), overlay: None });
                } else {
                    let path = f.path.clone();
                    let drag_path = f.path.clone();
                    let menu_path = f.path.clone();
                    let branch = Branch::Folder { path: f.path.clone(), open, first: first_row(f), special: false };
                    let r = lists::item(folder_row(v, f, depth, open), v.p, false, move |s: &mut App, tx| s.toggle_folder(&path, tx));
                    rows.push(TreeRow {
                        depth,
                        ancestors: ancestors.clone(),
                        folder_path: Some(f.path.clone()),
                        active: holds_active,
                        el: lists::tree_arrows(r, branch, parent.clone())
                            .on_drag(move |s: &mut App, d: &mut rune::Drag, tx| s.drag_folder(&drag_path, d, tx))
                            .on_secondary_press(move |s: &mut App, at, tx| s.open_menu(MenuOf::Tree(MenuOn::Folder(menu_path.clone())), (at.x, at.y), tx)),
                        overlay: None,
                    });
                }
                if open {
                    ancestors.push(f.path.clone());
                    walk(v, f, depth + 1, ancestors, rows);
                    ancestors.pop();
                }
            }
        }
    }
    let inline_undo = s.sidebar_inline_undo().filter(|(parent, _, _, _)| *parent == n.path);
    let mut undo_placed = false;
    for (idx, f) in n.notes.iter().enumerate() {
        if let Some((_, slot, name, started_at)) = inline_undo
            && !undo_placed
            && idx == slot.min(n.notes.len())
        {
            rows.push(TreeRow { depth, ancestors: ancestors.clone(), folder_path: None, active: false, el: inline_undo_row(v, depth, name, started_at), overlay: None });
            undo_placed = true;
        }
        let on = s.active.as_deref() == Some(f.as_str());
        let path = f.clone();
        let drag_path = f.clone();
        let menu_path = f.clone();
        let rename_path = f.clone();
        let (row_el, dot) = note_row(v, f, depth, on);
        let r = tree_opener(row_el, v.p, on, move |s: &mut App, tx| s.open_file(&path, None, tx));
        rows.push(TreeRow {
            depth,
            ancestors: ancestors.clone(),
            folder_path: None,
            active: on,
            el: lists::tree_arrows(r, Branch::Note { path: rename_path }, parent.clone())
                .on_drag(move |s: &mut App, d: &mut rune::Drag, tx| s.drag_note(&drag_path, d, tx))
                .on_secondary_press(move |s: &mut App, at, tx| s.open_menu(MenuOf::Tree(MenuOn::Note(menu_path.clone())), (at.x, at.y), tx)),
            overlay: dot,
        });
    }
    if let Some((_, _, name, started_at)) = inline_undo
        && !undo_placed
    {
        rows.push(TreeRow { depth, ancestors: ancestors.clone(), folder_path: None, active: false, el: inline_undo_row(v, depth, name, started_at), overlay: None });
    }
}

/// Appends the special `Trash` folder always last in the sidebar tree; clicking opens the live
/// Trash gallery tab (`TabKind::Trash`) instead of expanding a nested tree.
fn append_trash(v: V, rows: &mut Vec<TreeRow>) {
    let on = v.s.is_trash_tab();
    let r = tree_opener(trash_folder_row(v, on), v.p, on, |s: &mut App, tx| {
        s.open_trash(tx);
    });
    rows.push(TreeRow {
        depth: 0,
        ancestors: Vec::new(),
        folder_path: Some(TRASH_DIR.to_string()),
        active: on,
        el: r.on_secondary_press(|s: &mut App, at, tx| {
            s.open_menu(MenuOf::Tree(MenuOn::TrashFolder), (at.x, at.y), tx)
        }),
        overlay: None,
    });
}

/// The special `Trash` folder row always placed last in the vault tree: opens the live Trash
/// gallery tab (`TabKind::Trash`), styled identically to `Attachments/`.
fn trash_folder_row(v: V, on: bool) -> El {
    let p = v.p;
    let c = Roles::panel(p);
    let key = row_key("dir", TRASH_DIR);
    let mut r = shade(v, &key).role("treeitem").label("Trash");
    if on {
        r = r.fill(Highlight::active_hover_fill(p));
    }
    let head = row()
        .key("head")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .center_y()
        .clip_rounded(0.0)
        .child(el().w(lead(0) - ICON_IN - INSET))
        .child(
            icon(&TRASH_FILL, ICON)
                .key("folder-trash")
                .color(folder_theme_ink(p, p.side, &TRASH_FILL, if on { c.text } else { c.dim }, on)),
        )
        .child(
            name("Trash", "Trash", if on { nav(ROW_TEXT, true) } else { medium(ROW_TEXT) }, c.text)
                .ml(ICON_GAP),
        );
    r.child(head)
}

/// Inline no-hole `4 s` draining-Undo row placed in a deleted note's exact tree slot (`P-MOT-05`).
fn inline_undo_row(v: V, depth: usize, name: &str, started_at: f64) -> El {
    let rem = drain_remaining(started_at, v.s.now.get());
    UndoRow::new(v.p, "side-undo-row", "side-undo-btn", format!("Deleted “{name}”"), rem)
        .sm()
        .zone(Zone::Panel)
        .leading_pad(lead(depth) - INSET)
        .mx(INSET)
        .focus_stop()
        .aria_label(format!("Undo delete {name}"))
        .help(format!("Restore {name}"))
        .on_undo(|s: &mut App, tx| s.undo_delete(tx))
}

/// The room a cut folder keeps: "…" and its last part, up to 72 pt, so a long folder shows
/// where the note is rather than a bare "…".
pub(super) fn last_part(dir: &str, style: rune::TextStyle) -> f32 {
    match dir.rsplit_once('/') {
        Some((_, last)) => rune::text::measure(&format!("…/{last}"), &[], style, None).0.min(72.0),
        None => rune::text::measure(dir, &[], style, None).0.min(72.0),
    }
}

/// One level's indent: one grid column, so a folder's notes start under its name (SB-50).
const STEP: f32 = COL;
/// Deepest indented level: past depth 5 (116 pt left edge in the 248 pt sidebar), deeper rows
/// stay at this indent so folder and note names always keep readable room (SB-129).
const MAX_DEPTH: usize = 5;
/// Room between a folder's 14 pt icon and its name, which starts one column past the text edge.
const ICON_GAP: f32 = COL - ICON + ICON_IN;

/// The left edge of a row's name at `depth`, with no icon before it: the rows' text edge at the
/// root, one step in for each level up to `MAX_DEPTH` (SB-50, SB-129). A row's icon starts
/// `ICON_IN` before it.
fn lead(depth: usize) -> f32 {
    TEXT_X + depth.min(MAX_DEPTH) as f32 * STEP
}

/// A tree row keyed `key`: the hover fill under the pointer, cut names offering their whole
/// path, and the drag's marks.
fn shade(v: V, key: &str) -> El {
    let c = Roles::panel(v.p);
    row().key(key.to_string()).h(ROW_H).mx(INSET).pr(ROW_PX).center_y().radius(RADIUS).hover(c.hover)
}

/// Stroke width of inactive tree connecting lines (`0.5 px`).
pub(in crate::ui) const GUIDE_W: f32 = 0.5;
/// Stroke width of the active connecting path from top folder to open file (`1.0 px`).
const GUIDE_ACTIVE_W: f32 = 1.0;
/// Smooth quarter-circle bend radius where a vertical trunk turns into a child row.
pub(in crate::ui) const GUIDE_BEND_R: f32 = 6.0;
/// Horizontal reach from a parent folder's icon centre toward its child row.
pub(in crate::ui) const GUIDE_REACH: f32 = 10.5;

/// True when the ancestor folder at level `k` still has another direct child below row `i`.
fn has_next_sibling_at(depths: &[usize], i: usize, k: usize) -> bool {
    for &d in &depths[i + 1..] {
        if d <= k {
            return false;
        }
        if d == k + 1 {
            return true;
        }
    }
    false
}

/// Polyline for a smooth circular elbow from `(x, start_y)` curving right to `(x + reach, mid_y)`.
pub(in crate::ui) fn curved_branch(x: f32, start_y: f32, mid_y: f32, bend_r: f32, reach: f32) -> Vec<[f32; 2]> {
    const ARC_STEPS: usize = 8;
    let mut pts = Vec::with_capacity(ARC_STEPS + 3);
    let bend_top = mid_y - bend_r;
    if start_y < bend_top {
        pts.push([x, start_y]);
    }
    let cx = x + bend_r;
    let cy = bend_top;
    for step in 0..=ARC_STEPS {
        let t = step as f32 / ARC_STEPS as f32;
        let a = std::f32::consts::PI - t * std::f32::consts::FRAC_PI_2;
        pts.push([cx + bend_r * a.cos(), cy + bend_r * a.sin()]);
    }
    if reach > bend_r {
        pts.push([x + reach, mid_y]);
    }
    pts
}

/// Treelike connecting lines with smooth circular bends (Linear style): inactive lines render at
/// `0.5 px` in `c.guide`, while the path from the top folder down to the active nested row renders
/// at `1.0 px` in `c.guide_active` (replacing the left accent bar on nested rows).
fn guides(v: V, rows: Vec<TreeRow>) -> Vec<El> {
    let c = Roles::panel(v.p);
    let depths: Vec<usize> = rows.iter().map(|r| r.depth.min(MAX_DEPTH)).collect();
    let active_idx = rows.iter().position(|r| r.active);
    let active_spans: Vec<(usize, usize)> = if let Some(ai) = active_idx {
        let anc = &rows[ai].ancestors;
        let levels = anc.len().min(MAX_DEPTH);
        (0..levels)
            .filter_map(|k| {
                let start = rows[..ai]
                    .iter()
                    .rposition(|r| r.folder_path.as_deref() == Some(anc[k].as_str()))?;
                let target = if k + 1 < levels {
                    rows[start + 1..ai]
                        .iter()
                        .position(|r| r.folder_path.as_deref() == Some(anc[k + 1].as_str()))
                        .map_or(ai, |off| start + 1 + off)
                } else {
                    ai
                };
                Some((start, target))
            })
            .collect()
    } else {
        Vec::new()
    };
    rows.into_iter()
        .enumerate()
        .map(|(i, row)| {
            let vis_depth = depths[i];
            let row_el = motion::arrive().on(row.el);
            if vis_depth == 0 {
                return row_el.children(row.overlay);
            }
            let first_child = i > 0 && depths[i - 1] < vis_depth;
            let mid_y = ROW_H * 0.5;
            let bottom_y = ROW_H + GAP;
            let guide_w = (lead(vis_depth) - INSET).max(1.0);
            let mut shape = Shape::new();
            for k in 0..vis_depth {
                // At the parent folder icon's horizontal centre.
                let x = lead(k) - ICON_IN + ICON / 2.0 - INSET;
                let has_more = has_next_sibling_at(&depths, i, k);
                let trunk_active = active_spans.get(k).is_some_and(|&(s, t)| i > s && i < t);
                let branch_active = active_spans.get(k).is_some_and(|&(_, t)| i == t);
                if k + 1 < vis_depth {
                    if has_more {
                        let (w, stroke) = if trunk_active { (GUIDE_ACTIVE_W, c.guide_active) } else { (GUIDE_W, c.guide) };
                        shape = shape.stroke(vec![[x, 0.0], [x, bottom_y]], w, stroke);
                    }
                    continue;
                }
                // For a first child, start inside the row highlight bound so vertical and
                // horizontal spans of the elbow are equal (`GUIDE_REACH × GUIDE_REACH`).
                let start_y = if first_child { (mid_y - GUIDE_REACH).max(0.0) } else { 0.0 };
                if has_more {
                    if trunk_active {
                        shape = shape.stroke(curved_branch(x, mid_y - GUIDE_BEND_R, mid_y, GUIDE_BEND_R, GUIDE_REACH), GUIDE_W, c.guide);
                        shape = shape.stroke(vec![[x, start_y], [x, bottom_y]], GUIDE_ACTIVE_W, c.guide_active);
                    } else {
                        shape = shape.stroke(vec![[x, mid_y - GUIDE_BEND_R], [x, bottom_y]], GUIDE_W, c.guide);
                        let (w, stroke) = if branch_active { (GUIDE_ACTIVE_W, c.guide_active) } else { (GUIDE_W, c.guide) };
                        shape = shape.stroke(curved_branch(x, start_y, mid_y, GUIDE_BEND_R, GUIDE_REACH), w, stroke);
                    }
                } else {
                    let (w, stroke) = if branch_active { (GUIDE_ACTIVE_W, c.guide_active) } else { (GUIDE_W, c.guide) };
                    shape = shape.stroke(curved_branch(x, start_y, mid_y, GUIDE_BEND_R, GUIDE_REACH), w, stroke);
                }
            }
            let canvas = rune::canvas(shape)
                .key("tree-guides")
                .pin(Some(0.0), Some(0.0), None, Some(-GAP))
                .w(guide_w)
                .inert();
            row_el.child(canvas).children(row.overlay)
        })
        .collect()
}

/// A folder's row: a neutral folder icon (reserving accent strictly for "you are here"), open or
/// closed, and its name in strong at medium weight 510 (SB-49, SB-55). The indented icon and name
/// live in a clipped flex box so deep levels cut cleanly and never overlap the count (SB-129).
fn folder_row(v: V, f: &Folder, depth: usize, open: bool) -> El {
    let p = v.p;
    let c = Roles::panel(p);
    let key = row_key("dir", &f.path);
    let target = v.s.dragging.as_ref().is_some_and(|d| d.active && d.target.as_deref() == Some(f.path.as_str()));
    let mut r = shade(v, &key).pr(0.0).gap(4.0).hover_group().role("treeitem").label(f.name().to_string()).expanded(open);
    if target {
        r = r.fill(p.soft).border(1.0, p.acc.alpha(0.45));
    }
    let is_journal = folder_kind(&f.path) == FolderKind::Journal;
    let (glyph, icon_key) = if is_journal {
        (&PEN_FILL, "folder-journal")
    } else if open {
        (&FOLDER_OPEN_FILL, "folder-open")
    } else {
        (&FOLDER_FILL, "folder-shut")
    };
    let head = row()
        .key("head")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .center_y()
        .clip_rounded(0.0)
        .child_exit(rune::Transition::none())
        .child(el().w(lead(depth) - ICON_IN - INSET))
        .child(icon(glyph, ICON).key(icon_key).mount_whole().transition(rune::Transition::none()).color(folder_theme_ink(p, p.side, glyph, if open { c.dim } else { c.faint }, open)))
        .child(name(f.name(), &f.path, medium(ROW_TEXT), c.text).ml(ICON_GAP));
    let trailing = if is_journal {
        add_on_hover(
            v,
            "new-journal",
            "Open today's journal entry",
            |s: &mut App, tx| s.open_today(tx),
        )
    } else {
        let path = f.path.clone();
        add_on_hover(
            v,
            "add",
            "New note in this folder",
            move |s: &mut App, tx| s.new_note_in(Some(&path), None, tx),
        )
    };
    r.child(head).child(trailing)
}

/// The `Canvases/` folder row in the vault tree: uses the `&CANVAS` icon, expands to list canvases
/// underneath, shows an active tick while collapsed on an open canvas, and reveals a `"new-canvas"`
/// `+` button on hover.
fn canvases_folder_row(v: V, f: &Folder, depth: usize, open: bool) -> El {
    let p = v.p;
    let c = Roles::panel(p);
    let key = row_key("dir", &f.path);
    let r = shade(v, &key).pr(0.0).gap(4.0).hover_group().role("treeitem").label(f.name().to_string()).expanded(open);
    let head = row()
        .key("head")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .center_y()
        .clip_rounded(0.0)
        .child(el().w(lead(depth) - ICON_IN - INSET))
        .child(icon(&CANVAS_FILL, ICON).key("folder-canvases").color(folder_theme_ink(p, p.side, &CANVAS_FILL, if open { c.dim } else { c.faint }, open)))
        .child(name(f.name(), &f.path, medium(ROW_TEXT), c.text).ml(ICON_GAP));
    r.child(head).child(add_on_hover(
        v,
        "new-canvas",
        "New canvas",
        |s: &mut App, tx| s.new_canvas(None, tx),
    ))
}

/// A canvas row under the `Canvases` folder in the vault tree: matches `note_row`'s alignment and
/// active highlight at `depth`, preserving the `"canvas:<path>"` element key.
fn canvas_row(v: V, path: &str, depth: usize, on: bool) -> El {
    let c = Roles::panel(v.p);
    let key = row_key("canvas", path);
    let title = crate::canvas::canvas_name(path);
    let mut r = shade(v, &key).role("treeitem").label(title.to_string());
    if on {
        r = r.fill(Highlight::active_hover_fill(v.p));
    }
    let head = row()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .center_y()
        .clip_rounded(0.0)
        .child(el().w(lead(depth) - INSET))
        .child(name(title, path, nav(ROW_TEXT, on), if on { c.text } else { c.dim }));
    r.child(head)
}

/// A folder's hover "+" button at the row's right: a 24 pt target that runs `on_add` and leaves
/// the folder as it was (SB-51, SB-53, SB-08).
fn add_on_hover(
    v: V,
    add_key: &'static str,
    add_tip: &'static str,
    on_add: impl Fn(&mut App, &mut rune::Tx) + 'static,
) -> El {
    let c = Roles::panel(v.p);
    let add = IconButton::new(v.p, add_key, &PLUS, add_tip)
        .size(IconButtonSize::Sm)
        .zone(Zone::Panel)
        .inner_radius()
        .tint(c.dim, c.text)
        .group_opacity(0.0, 1.0)
        .on_press_pointer(on_add)
        .pin(None, Some(0.0), Some(0.0), None);
    row().min_w(TARGET).h(TARGET).center_y().justify_end().pr(END_TEXT).child(add)
}

/// The `Attachments/` folder row in the vault tree: opens the live Gallery Tab (`TabKind::Attachments`)
/// instead of expanding a flat list of opaque filenames, showing an image glyph.
fn attachments_folder_row(v: V, f: &Folder, depth: usize, on: bool) -> El {
    let c = Roles::panel(v.p);
    let key = row_key("dir", &f.path);
    let mut r = shade(v, &key)
        .role("treeitem")
        .label(f.name().to_string());
    if on {
        r = r.fill(Highlight::active_hover_fill(v.p));
    }
    let head = row()
        .key("head")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .center_y()
        .clip_rounded(0.0)
        .child(el().w(lead(depth) - ICON_IN - INSET))
        .child(icon(&IMAGE_FILL, ICON).key("folder-attachments").color(folder_theme_ink(v.p, v.p.side, &IMAGE_FILL, if on { c.text } else { c.dim }, on)))
        .child(name(f.name(), &f.path, if on { nav(ROW_TEXT, true) } else { medium(ROW_TEXT) }, c.text).ml(ICON_GAP));
    r.child(head)
}

/// Soft right-edge fade veil revealed alongside a row's hover-only pin/unpin button so long note
/// titles dissolve into the hovered row fill instead of colliding with the icon. Inset inside the
/// row's focus ring, with that ring's inner corners.
fn hover_action_veil(surf: rune::Color, pin_right: f32) -> El {
    let ring = border::FOCUS;
    let (inset_right, cover_w, end) = if pin_right == 0.0 { (ring, TARGET - ring, RADIUS - ring) } else { (pin_right, TARGET, 0.0) };
    row()
        .pin(None, Some(ring), Some(inset_right), Some(ring))
        .group_opacity(0.0, 1.0)
        .inert()
        .child(
            el().w(space::PX_24)
                .h_full()
                .linear_gradient(std::f32::consts::FRAC_PI_2, [(0.0, surf.alpha(0.0)), (1.0, surf)]),
        )
        .child(el().w(cover_w).h_full().corners([0.0, end, end, 0.0]).fill(surf))
}

/// The `PINNED · N` list rendered cleanly between the Open shelf and the vault tree (`P-SIDE-03`).
/// Pinned rows show zero clutter at rest; hovering reveals a quiet unpin button and right-click
/// opens the note's context menu with `Unpin note`.
pub(super) fn pinned_list(v: V, paths: &[&str]) -> El {
    let rows = paths.iter().map(|path| pinned_row(v, path));
    lists::list(col().key("pinned-notes").w_full().gap(GAP), "list").children(rows)
}

fn pinned_row(v: V, path: &str) -> El {
    let c = Roles::panel(v.p);
    let on = v.s.active.as_deref() == Some(path);
    let key = row_key("pin", path);
    let mut r = shade(v, &key).hover_group().role("listitem").label(md::base(path).to_string());
    if on {
        r = r.fill(Highlight::active_hover_fill(v.p));
    }
    let locked = v.s.is_locked(path);
    let unlocked = v.s.note_unlocked(path);
    let conflict = md::conflict_origin(path).is_some();
    let head = row()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .center_y()
        .clip_rounded(0.0)
        .child(el().w(TEXT_X - INSET))
        .child(name(md::base(path), path, nav(ROW_TEXT, on), if on { c.text } else { c.dim }));
    let unpin_path = path.to_string();
    let unpin_right = if locked || conflict { 20.0 } else { 0.0 };
    let surf = if on {
        Highlight::active_hover_fill_on(v.p, v.p.side)
    } else {
        Highlight::active_fill_on(v.p, v.p.side)
    };
    let unpin_veil = hover_action_veil(surf, unpin_right);
    let unpin_btn = IconButton::new(v.p, row_key("unpin-btn", path), &CLOSE, "Unpin note")
        .size(IconButtonSize::Sm)
        .zone(Zone::Panel)
        .inner_radius()
        .tint(c.faint, c.text)
        .group_opacity(0.0, 1.0)
        .on_press_pointer(move |s: &mut App, _| s.toggle_pin(&unpin_path))
        .pin(None, Some((ROW_H - TARGET) / 2.0), Some(unpin_right), None);
    let row_el = if locked || conflict {
        r.gap(6.0)
            .child(head)
            .children(note_status_icons(v.p, "pin", path, conflict, locked.then_some(unlocked)))
            .child(unpin_veil)
            .child(unpin_btn)
    } else {
        r.child(head).child(unpin_veil).child(unpin_btn)
    };
    let open_path = path.to_string();
    let drag_path = path.to_string();
    let menu_path = path.to_string();
    tree_opener(row_el, v.p, on, move |s: &mut App, tx| s.open_file(&open_path, None, tx))
        .on_drag(move |s: &mut App, d: &mut rune::Drag, tx| s.drag_note(&drag_path, d, tx))
        .on_secondary_press(move |s: &mut App, at, tx| s.open_menu(MenuOf::Tree(MenuOn::Note(menu_path.clone())), (at.x, at.y), tx))
}

/// A note's row: its name, where a folder's icon starts at its level, in Text. The active tab's
/// note is semibold in strong with the unified selected-element highlight fill, while nested notes
/// (`depth > 0`) also highlight their curved tree path from the top folder in `1.0 px` accent color
/// (SB-03, SB-55). Unpinned rows reveal a faint outline pin icon strictly on hover (`P-SIDE-03`)
/// behind a matching right-edge fade veil, while pinned rows stay clutter-free at rest and on hover.
fn note_row(v: V, path: &str, depth: usize, on: bool) -> (El, Option<El>) {
    let c = Roles::panel(v.p);
    let key = row_key("file", path);
    let pinned = v.s.is_pinned(path);
    let mut r = shade(v, &key).role("treeitem").label(md::base(path).to_string());
    if on {
        r = r.fill(Highlight::active_hover_fill(v.p));
    }
    if !pinned {
        r = r.hover_group();
    }
    if v.s.dragging.as_ref().is_some_and(|d| d.active && d.path == path) {
        r = r.opacity(0.5);
    }
    let locked = v.s.is_locked(path);
    let unlocked = v.s.note_unlocked(path);
    let conflict = md::conflict_origin(path).is_some();
    let head = row()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .center_y()
        .clip_rounded(0.0)
        .child(el().w(lead(depth) - INSET))
        .child(name(md::base(path), path, nav(ROW_TEXT, on), if on { c.text } else { c.dim }));
    let pin_right = if locked || conflict { 20.0 } else { 0.0 };
    let pin_veil = (!pinned).then(|| {
        let surf = if on {
            Highlight::active_hover_fill_on(v.p, v.p.side)
        } else {
            Highlight::active_fill_on(v.p, v.p.side)
        };
        hover_action_veil(surf, pin_right)
    });
    let pin_btn = (!pinned).then(|| {
        let pin_path = path.to_string();
        IconButton::new(v.p, row_key("pin-btn", path), &PIN, "Pin note")
            .size(IconButtonSize::Sm)
            .zone(Zone::Panel)
            .inner_radius()
            .tint(c.faint, c.text)
            .group_opacity(0.0, 1.0)
            .on_press_pointer(move |s: &mut App, _| s.toggle_pin(&pin_path))
            .pin(None, Some((ROW_H - TARGET) / 2.0), Some(pin_right), None)
    });
    let on_canvas = v.s.is_canvas_tab()
        && v.s
            .canvas
            .doc
            .as_ref()
            .is_some_and(|d| d.nodes.iter().any(|n| n.file.as_deref() == Some(path)));
    let canvas_dot = on_canvas.then(|| {
        const DOT: f32 = 5.0;
        let vis_depth = depth.min(MAX_DEPTH);
        let cx = if vis_depth > 0 {
            lead(vis_depth - 1) - ICON_IN + ICON / 2.0 - INSET + GUIDE_REACH
        } else {
            (lead(0) - INSET - (STEP - (-ICON_IN + ICON / 2.0 + GUIDE_REACH))).max(DOT * 0.5)
        };
        let cy = ROW_H * 0.5;
        el().key(row_key("on-canvas-dot", path))
            .size(DOT, DOT)
            .radius(DOT * 0.5)
            .fill(c.accent)
            .pin(Some(cx - DOT * 0.5), Some(cy - DOT * 0.5), None, None)
            .inert()
    });
    let row_el = if locked || conflict {
        r.gap(6.0)
            .child(head)
            .children(note_status_icons(v.p, "tree", path, conflict, locked.then_some(unlocked)))
            .children(pin_veil)
            .children(pin_btn)
    } else {
        r.child(head).children(pin_veil).children(pin_btn)
    };
    (row_el, canvas_dot)
}

/// A row's name, cut at its end. One that shows in full needs no tooltip; one cut short offers
/// it whole, with its folder (C7, SB-117).
fn name(name: &str, whole: &str, font: rune::TextStyle, color: rune::Color) -> El {
    text(name).font(font).color(color).truncate().shrink().min_w(0.0).help_when_truncated(name_tip(whole))
}

/// The room inside the new folder's field before its text.
const FIELD_PAD: f32 = 4.0;

/// Shared inline folder-name input row used by both new-folder creation and folder renaming.
#[allow(clippy::too_many_arguments)]
fn inline_folder_row(
    v: V,
    depth: usize,
    glyph: &'static rune::Icon,
    row_key: &'static str,
    box_key: &'static str,
    input_key: &'static str,
    aria_label: &'static str,
    edit: &rune::TextEdit,
    on_edit: fn(&mut App) -> &mut rune::TextEdit,
    on_end: fn(&mut App, bool, &mut rune::Tx),
) -> El {
    let p = v.p;
    let c = Roles::panel(p);
    shade(v, row_key)
        .pl(lead(depth) - ICON_IN - INSET)
        .gap(ICON_GAP - FIELD_PAD)
        .child(icon(glyph, ICON).color(folder_theme_ink(p, p.side, glyph, c.dim, false)))
        .child(
            input_focus_ring(
                el().key(box_key).grow(1.0).min_w(0.0).px(FIELD_PAD).py(1.0).radius(INNER_RADIUS).fill(c.hover),
                p,
            )
            .child(
                super::super::focus::stop(text_input(edit, medium(ROW_TEXT)))
                    .key(input_key)
                    .single_line()
                    .w_full()
                    .color(p.ink)
                    .hint("Folder name", c.faint)
                    .caret(p.ink, p.sel)
                    .label(aria_label)
                    .on_edit(on_edit)
                    .on_input_key(move |s: &mut App, ev: &rune::KeyEvent, tx| {
                        for a in s.keymap.lookup(crate::keymap::Ctx::Field, ev) {
                            match a.id {
                                "field.submit" => {
                                    on_end(s, true, tx);
                                    return true;
                                }
                                "field.cancel" => {
                                    if !s.esc_takes_notice() {
                                        on_end(s, false, tx);
                                    }
                                    return true;
                                }
                                _ => {}
                            }
                        }
                        if ev.key == rune::Key::Escape && !ev.mods.logo && s.keymap.chords("field.cancel").contains(&"Esc") {
                            if !s.esc_takes_notice() {
                                on_end(s, false, tx);
                            }
                            return true;
                        }
                        false
                    }),
            ),
        )
}

/// The row where a new folder gets its name.
fn new_folder_row(v: V, depth: usize, edit: &rune::TextEdit) -> El {
    inline_folder_row(
        v,
        depth,
        &FOLDER_FILL,
        "new-folder-row",
        "new-folder-box",
        "new-folder",
        "New folder name",
        edit,
        |s| &mut s.new_folder.get_or_insert_with(|| crate::folders::NewFolder { parent: String::new(), edit: rune::TextEdit::new("") }).edit,
        App::end_new_folder,
    )
}

/// The inline input row for renaming an existing folder in the tree (`F2` or folder menu).
fn rename_folder_row(v: V, depth: usize, kind: FolderKind, open: bool, edit: &rune::TextEdit) -> El {
    let glyph = if kind == FolderKind::Journal {
        &PEN_FILL
    } else if open {
        &FOLDER_OPEN_FILL
    } else {
        &FOLDER_FILL
    };
    inline_folder_row(
        v,
        depth,
        glyph,
        "rename-folder-row",
        "rename-folder-box",
        "rename-folder",
        "Rename folder",
        edit,
        |s| &mut s.renaming_folder.get_or_insert_with(|| crate::folders::RenameFolder { path: String::new(), edit: rune::TextEdit::new("") }).edit,
        App::end_rename_folder,
    )
}

/// The note under the pointer while it is dragged to a folder.
pub fn drag_ghost(v: V) -> El {
    let p = v.p;
    let Some(d) = v.s.dragging.as_ref().filter(|d| d.active) else { return el() };
    let hint = if v.s.canvas.drop_hover.is_some() {
        "Add to canvas".to_string()
    } else {
        match &d.target {
            Some(t) if t.is_empty() => "to the folder root".to_string(),
            Some(t) => format!("to {t}/"),
            None => String::new(),
        }
    };
    let name = if crate::canvas::is_canvas(&d.path) {
        crate::canvas::canvas_name(&d.path)
    } else {
        md::base(&d.path)
    };
    let mut r = popup_frame(row(), p)
        .key("drag-ghost")
        .absolute(d.x + 14.0, d.y + 10.0)
        .gap(8.0)
        .px(10.0)
        .h(28.0)
        .center_y()
        .radius(RADIUS)
        .paint_order(70)
        .inert()
        .child(label(name, nav(panel::BODY, true), p.ink));
    if !hint.is_empty() {
        r = r.child(label(hint, nav(panel::BODY_SMALL, false), p.acc));
    }
    r
}
