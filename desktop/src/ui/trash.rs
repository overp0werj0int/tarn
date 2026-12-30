//! Live Trash Special Folder view (`TabKind::Trash`, `FolderLayout::Trash`):
//!
//! - Responsive scrollable card grid (`col` viewport with native throw/fling and floating scroll
//!   thumb matching Attachments and Preview): `220 pt` Canvas-style preview cards (`4:3`,
//!   `220 × 165`) over `c.bg` with hairline border and rounded dialog corners, plus a middle-elided
//!   title pill and quiet folder/age subtitle beneath.
//! - Markdown notes render real scaled preview blocks (`preview::render_blocks_preview_for`),
//!   locked notes show the sealed placeholder, canvases show miniature layouts, images show
//!   fitted thumbnails, and folders/other files show clean typed badges.
//! - Hovering any card reveals a top-right `mini_bar` with `Restore` and `Delete` actions.
//! - Right-clicking any card opens `MenuOf::Tree(MenuOn::TrashItem)` with `Restore` and `Delete`.

use std::hash::{Hash, Hasher};

use rune::{Cursor, El, ScrollSpec, Shape, Transition, col, el, icon, row, text};

use super::V;
use super::components::{
    Control, EmptyState, Highlight, IconButton, IconButtonSize, TagBadge, TagTone, mini_bar,
    mini_button,
};
use super::icons::{CANVAS, FILE_TEXT, FOLDER_FILL, IMAGE, LOCK, RESET, TRASH};
use super::styles::{control, control_medium, small};
use super::tokens::{border, motion, radius, space};
use crate::app::App;
use crate::attachments::{elide_middle, grid_cols};
use crate::folders::TRASH_DIR;
use crate::roles::Roles;
use crate::trash::{
    TrashCardPreview, card_preview_key, delete_btn_key, display_name, format_deleted_age,
    minibar_key, original_folder, restore_btn_key, tile_key,
};
use crate::vault::TrashEntry;

/// Card width in logical points (`220 pt`).
pub const CARD_W: f32 = 220.0;
/// Canvas-style preview frame height (`4:3` aspect ratio -> `165 pt`).
pub const PREVIEW_H: f32 = 165.0;
/// Gap between adjacent cards horizontally and vertically (`24 pt`).
pub const GRID_GAP: f32 = space::PX_24;
/// Outer padding around the grid (`24 pt`; Zen mode adds `BAR_H`).
pub const GRID_PAD: f32 = space::PX_24;
/// Vertical gap between preview card and title pill (`6 pt`).
pub const LABEL_GAP: f32 = space::PX_6;
/// Title pill height beneath each card (`22 pt`).
pub const NAME_H: f32 = 22.0;
/// Subtitle height beneath the title pill (`16 pt`).
pub const META_H: f32 = 16.0;
/// Total uniform cell height (`209 pt`: preview + gap + title + subtitle).
pub const CELL_H: f32 = PREVIEW_H + LABEL_GAP + NAME_H + META_H;

/// Virtual page width for scaled Markdown preview cards (matching `ui/tabs.rs` card proportions).
const VIRTUAL_W: f32 = 520.0;
const VIRTUAL_H: f32 = 390.0;

/// Layout-specific Section 1 tools for the Trash layout (`Empty Trash` icon button when non-empty).
pub(super) fn layout_tools(v: V, r: El) -> El {
    if v.s.trash_entries.is_empty() {
        return r;
    }
    let p = v.p;
    let c = Roles::new(p);
    let btn = IconButton::new(p, "trash-empty-btn", &TRASH, "Empty Trash")
        .size(IconButtonSize::Sm)
        .tint(c.dim, c.red)
        .focus_stop()
        .keeps_text_selection()
        .no_window_drag()
        .on_press(|s: &mut App, tx| s.empty_trash_now(tx));
    r.child(btn)
}

/// Builds the canonical Canvas-style rounded card surface shared by Trash and Attachments.
pub(super) fn card_surface(c: &Roles, card_bg: rune::Color, body: El) -> El {
    el().w_full()
        .h_full()
        .radius(radius::DIALOG)
        .clip_rounded(radius::DIALOG)
        .fill(card_bg)
        .border(border::HAIRLINE, c.hairline)
        .border_layout()
        .child(body)
}

/// Renders an aspect-preserving cover image preview (`SurfaceFit::Fill`) sized to fill its
/// `CARD_W × PREVIEW_H` card, or a legible format-badged fallback when the image is loading or
/// cannot be decoded.
pub(super) fn card_image_body(
    p: &crate::theme::Pal,
    img: Option<rune::Image>,
    alt: String,
    ext_label: String,
    c: &Roles,
) -> El {
    match img.and_then(|im| im.size().filter(|[w, h]| *w > 0 && *h > 0).map(|_| im)) {
        Some(im) => el()
            .w_full()
            .h_full()
            .pixels_fit(im.pixels(), rune::SurfaceFit::Fill)
            .inert()
            .role("img")
            .label(alt),
        None => col()
            .w_full()
            .h_full()
            .center()
            .gap(space::PX_6)
            .inert()
            .role("img")
            .label(alt)
            .child(icon(&IMAGE, 24.0).color(c.dim))
            .child(TagBadge::new(p, ext_label).tone(TagTone::Neutral).el()),
    }
}

/// Renders a non-image file badge body inside a `CARD_W × PREVIEW_H` Canvas-style card.
pub(super) fn card_file_body(p: &crate::theme::Pal, c: &Roles, alt: String, ext_label: String) -> El {
    col()
        .w_full()
        .h_full()
        .center()
        .gap(space::PX_6)
        .inert()
        .role("img")
        .label(alt)
        .child(icon(&FILE_TEXT, 24.0).color(c.dim))
        .child(TagBadge::new(p, ext_label).tone(TagTone::Neutral).el())
}

/// Shared centered, scrollable Canvas-card grid container with `Highlight::spatial` filename-pill
/// selection and native fling/floating scroll thumb, used by both Trash and Attachments.
#[allow(clippy::too_many_arguments)]
pub(super) fn canvas_card_grid_scroll(
    v: V,
    c: &Roles,
    scroll_key: &'static str,
    gallery_key: &'static str,
    grid_inner_key: &'static str,
    sel_scope: &'static str,
    sel_rim_key: &'static str,
    sel_layer_key: &'static str,
    aria_label: &'static str,
    rows_col: El,
    item_count: usize,
    cols: usize,
    sel_idx: usize,
    cell_h: f32,
    pad_x: f32,
) -> El {
    let p = v.p;
    let s = v.s;
    let [sx, sy, _, _] = Highlight::grid_item_rect(sel_idx, cols, CARD_W, cell_h, GRID_GAP, GRID_GAP);
    let sel_rect = [sx, sy + PREVIEW_H + LABEL_GAP, CARD_W, NAME_H];
    let lit = if s.layer().is_none() { 1.0 } else { 0.6 };
    let glide = if crate::motion::reduced() {
        rune::Spring::NONE
    } else {
        motion::layout_glide_spring()
    };
    let sel_rim = Highlight::spatial(sel_scope, p, c, sel_rect)
        .rim_key(sel_rim_key)
        .radius(radius::CONTROL)
        .lit(lit)
        .rim_el();
    let sel_layer = el()
        .key(sel_layer_key)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .motion(glide)
        .child_exit(Transition::none())
        .paint_order(25)
        .inert()
        .child(sel_rim);

    let shown_cols = item_count.min(cols).max(1);
    let grid_w = shown_cols as f32 * CARD_W + shown_cols.saturating_sub(1) as f32 * GRID_GAP;
    let grid_inner = col()
        .key(grid_inner_key)
        .w(grid_w)
        .child(rows_col)
        .child(sel_layer);

    let pad_t = if v.focus() { super::titlebar::BAR_H + GRID_PAD } else { GRID_PAD };
    let content = col()
        .key(gallery_key)
        .w_full()
        .items_center()
        .px(pad_x)
        .pt(pad_t)
        .pb(pad_x + 48.0)
        .child(grid_inner);

    let live = s.reader.scroll.clone();
    let activity = s.last_activity.clone();
    let (thumb, shown) = (s.reader.thumb.clone(), s.reader.thumb_shown.clone());
    col()
        .key(scroll_key)
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .w_full()
        .transition(Transition::none())
        .scroll(ScrollSpec { stick_bottom: false })
        .scroll_fade(super::main_edge_scroll_fade())
        .on_scroll_offset(move |at| {
            let now = [at.offset[1], at.max[1], at.viewport[1], at.viewport[0]];
            let moved = (live.get()[0] - now[0]).abs() > 0.01;
            live.set(now);
            let (_, _, t) = rune::scroll_watch_state();
            if moved && t > activity.get() {
                activity.set(t);
            }
            thumb.set(super::editor::thumb_rect(now));
            if moved {
                shown.pulse(0.5, 0.0, std::time::Duration::from_millis(700));
            }
        })
        .role("grid")
        .label(aria_label)
        .child(content)
}

/// Shared middle-elided title pill beneath a Canvas-style preview card.
pub(super) fn card_title_row(
    p: &crate::theme::Pal,
    c: &Roles,
    wrap_key: String,
    text_key: String,
    title: &str,
    selected: bool,
    full_tooltip: Option<String>,
) -> El {
    let name_style = if selected { control_medium() } else { control() };
    let name_max_w = CARD_W - 2.0 * space::PX_8;
    let elided = elide_middle(title, name_max_w, |t| rune::text::measure(t, &[], name_style, None).0);
    let mut lbl = text(elided)
        .key(text_key)
        .font(name_style)
        .color(if selected { p.ink } else { c.text })
        .truncate()
        .shrink()
        .min_w(0.0);
    if let Some(tip) = full_tooltip {
        lbl = lbl.help_when_truncated(tip);
    }
    row()
        .key(wrap_key)
        .w_full()
        .h(NAME_H)
        .px(space::PX_8)
        .radius(radius::CONTROL)
        .clip_rounded(radius::CONTROL)
        .center()
        .child(lbl)
}

/// Main Trash Tab body: responsive scrollable grid of Canvas-style preview cards with hover
/// Restore/Delete mini-bars and right-click context menus.
pub(super) fn gallery(v: V) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let entries = &s.trash_entries;
    let avail_w = super::editor::doc_width(v);
    let pad_x = if v.focus() { super::titlebar::BAR_H + GRID_PAD } else { GRID_PAD };
    let cols = grid_cols(avail_w, pad_x, CARD_W, GRID_GAP);
    s.trash.grid_cols.set(cols);

    if entries.is_empty() {
        let empty = EmptyState::new(p, "trash-empty", "Trash is empty")
            .icon(&TRASH)
            .subtitle("Deleted notes, canvases, and folders appear here.")
            .el();
        return col()
            .key("trash-gallery")
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .w_full()
            .h_full()
            .center()
            .child(empty);
    }

    let sel_idx = s
        .trash
        .selected
        .as_deref()
        .and_then(|sel| entries.iter().position(|e| e.name == sel))
        .unwrap_or(0);
    let find_hits: Option<std::collections::HashSet<String>> =
        s.find_query().map(|_| s.trash_hits().into_iter().collect());
    let now_ns = crate::vault::now_ns_epoch() as u128;

    let mut rows_col = col().key("trash-grid-rows").gap(GRID_GAP);
    for (row_i, chunk) in entries.chunks(cols).enumerate() {
        let mut line = row().key(format!("trash-row:{row_i}")).gap(GRID_GAP);
        for (col_i, entry) in chunk.iter().enumerate() {
            let idx = row_i * cols + col_i;
            let dimmed = find_hits.as_ref().is_some_and(|hits| !hits.contains(&entry.name));
            line = line.child(tile(v, &c, entry, idx, idx == sel_idx, dimmed, now_ns));
        }
        rows_col = rows_col.child(line);
    }

    canvas_card_grid_scroll(
        v,
        &c,
        "trash-scroll",
        "trash-gallery",
        "trash-grid-inner",
        "trash",
        "trash-selection",
        "trash-selection-layer",
        "Trash",
        rows_col,
        entries.len(),
        cols,
        sel_idx,
        CELL_H,
        pad_x,
    )
}

/// One `220 pt` Trash preview card: `4:3` (`220 × 165`) Canvas-style preview frame with hover
/// Restore/Delete `mini_bar`, plus title pill and quiet folder/age subtitle beneath.
fn tile(
    v: V,
    c: &Roles,
    entry: &TrashEntry,
    idx: usize,
    selected: bool,
    dimmed: bool,
    now_ns: u128,
) -> El {
    let p = v.p;
    let s = v.s;
    let name_sel = entry.name.clone();
    let name_ctx = entry.name.clone();
    let name_restore = entry.name.clone();
    let name_delete = entry.name.clone();
    let title = display_name(entry);
    let preview = s.trash_card_preview(entry);
    let inner_w = CARD_W - 2.0;
    let inner_h = PREVIEW_H - 2.0;

    let (card_bg, body) = match preview.as_ref() {
        TrashCardPreview::Markdown(doc) => {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            std::ptr::from_ref(p).hash(&mut h);
            entry.name.hash(&mut h);
            entry.deleted_at.hash(&mut h);
            s.settings().size.hash(&mut h);
            s.settings().preview_size.hash(&mut h);
            s.settings().font.hash(&mut h);
            s.settings().code_font.hash(&mut h);
            let memo_key = format!("trash-doc:{}", entry.name);
            let rendered = rune::memo(memo_key.clone(), h.finish(), || {
                let cap = doc.blocks.len().min(16);
                let scale = inner_w / VIRTUAL_W;
                let blocks = super::preview::render_blocks_preview_for(
                    v,
                    doc,
                    &doc.blocks[..cap],
                    VIRTUAL_W - 48.0,
                    None,
                );
                el().key(memo_key)
                    .size(VIRTUAL_W, VIRTUAL_H)
                    .px(24.0)
                    .py(20.0)
                    .scale(scale)
                    .origin(0.0, 0.0)
                    .inert()
                    .child(blocks)
            });
            let fade = el()
                .pin(Some(0.0), None, Some(0.0), Some(0.0))
                .h(28.0)
                .linear_gradient(std::f32::consts::PI, [(0.0, c.bg.alpha(0.0)), (1.0, c.bg)])
                .inert();
            (
                c.bg,
                el().w_full()
                    .h_full()
                    .child(rendered)
                    .child(fade),
            )
        }
        TrashCardPreview::Locked => (
            c.bg,
            col()
                .w_full()
                .h_full()
                .center()
                .gap(space::PX_6)
                .inert()
                .child(icon(&LOCK, 20.0).color(c.faint))
                .child(text("Locked note").font(small()).color(c.dim)),
        ),
        TrashCardPreview::Canvas(rects) => {
            let bg = crate::roles::mix(p.bg, p.ink, if p.dark { 0.07 } else { 0.04 });
            let body = if rects.is_empty() {
                col()
                    .w_full()
                    .h_full()
                    .center()
                    .gap(space::PX_6)
                    .inert()
                    .child(icon(&CANVAS, 24.0).color(c.dim))
                    .child(TagBadge::new(p, "CANVAS").tone(TagTone::Neutral).el())
            } else {
                let mut sh = Shape::new();
                let mut min_x = f32::MAX;
                let mut min_y = f32::MAX;
                let mut max_x = f32::MIN;
                let mut max_y = f32::MIN;
                for sn in rects {
                    min_x = min_x.min(sn.rect[0]);
                    min_y = min_y.min(sn.rect[1]);
                    max_x = max_x.max(sn.rect[0] + sn.rect[2]);
                    max_y = max_y.max(sn.rect[1] + sn.rect[3]);
                }
                let pad = 14.0f32;
                let span_w = (max_x - min_x).max(120.0);
                let span_h = (max_y - min_y).max(80.0);
                let scale_f = ((inner_w - pad * 2.0) / span_w).min((inner_h - pad * 2.0) / span_h);
                let ox = (inner_w - span_w * scale_f) * 0.5 - min_x * scale_f;
                let oy = (inner_h - span_h * scale_f) * 0.5 - min_y * scale_f;
                for sn in rects.iter().filter(|sn| !sn.is_group) {
                    let x = ox + sn.rect[0] * scale_f;
                    let y = oy + sn.rect[1] * scale_f;
                    let w = (sn.rect[2] * scale_f).max(4.0);
                    let h = (sn.rect[3] * scale_f).max(4.0);
                    sh = sh.rounded_rect([x, y, w, h], 2.0, p.bg);
                }
                rune::canvas(sh).size(inner_w, inner_h).inert()
            };
            (bg, body)
        }
        TrashCardPreview::Image => {
            let abs = s.vault.as_ref().map(|vt| vt.path.join(TRASH_DIR).join(&entry.name));
            let img = abs.as_deref().and_then(|path| s.images.thumb(path, entry.deleted_at));
            let ext_label = std::path::Path::new(&entry.original_rel)
                .extension()
                .and_then(|e| e.to_str())
                .filter(|e| !e.is_empty())
                .map(|e| e.to_ascii_uppercase())
                .unwrap_or_else(|| "IMAGE".to_string());
            (c.panel, card_image_body(p, img, title.clone(), ext_label, c))
        }
        TrashCardPreview::Folder { notes, items } => {
            let count_txt = if *notes > 0 {
                format!("{notes} {}", if *notes == 1 { "note" } else { "notes" })
            } else if *items > 0 {
                format!("{items} {}", if *items == 1 { "item" } else { "items" })
            } else {
                "Empty folder".to_string()
            };
            (
                c.panel,
                col()
                    .w_full()
                    .h_full()
                    .center()
                    .gap(space::PX_6)
                    .inert()
                    .child(icon(&FOLDER_FILL, 26.0).color(c.dim))
                    .child(TagBadge::new(p, count_txt).tone(TagTone::Neutral).el()),
            )
        }
        TrashCardPreview::File { ext } => (c.panel, card_file_body(p, c, title.clone(), ext.clone())),
    };

    let surface = card_surface(c, card_bg, body);

    let hover = motion::hover_reveal();
    let actions = mini_bar(p, &minibar_key(&entry.name))
        .child(
            mini_button(p, &restore_btn_key(&entry.name), &RESET, "Restore", None)
                .control(move |s: &mut App, tx| s.restore_trash(&name_restore, tx)),
        )
        .child(
            mini_button(
                p,
                &delete_btn_key(&entry.name),
                &TRASH,
                "Delete",
                Some((c.dim, c.red)),
            )
            .control(move |s: &mut App, tx| s.delete_trash_item_now(&name_delete, tx)),
        )
        .pin(None, Some(space::PX_8), Some(space::PX_8), None)
        .hover_motion(hover, hover)
        .group_opacity(0.0, 1.0)
        .paint_order(10);

    let frame = el()
        .key(card_preview_key(&entry.name))
        .size(CARD_W, PREVIEW_H)
        .child(surface)
        .child(actions);

    let name_row = card_title_row(
        p,
        c,
        format!("trash-name-wrap:{idx}"),
        format!("trash-name:{idx}"),
        &title,
        selected,
        Some(entry.original_rel.clone()),
    );

    let folder = original_folder(entry);
    let age = format_deleted_age(entry.deleted_at, now_ns);
    let subtitle = if folder.is_empty() { age } else { format!("{folder} · {age}") };
    let meta_row = row()
        .key(format!("trash-meta:{idx}"))
        .w_full()
        .h(META_H)
        .px(space::PX_8)
        .center()
        .child(
            text(subtitle)
                .font(small())
                .color(c.faint)
                .truncate()
                .shrink()
                .min_w(0.0),
        );

    let card = col()
        .key(tile_key(&entry.name))
        .size(CARD_W, CELL_H)
        .hover_group()
        .cursor(Cursor::Pointer)
        .role("gridcell")
        .label(title)
        .on_press(move |s: &mut App, tx: &mut rune::Tx| s.trash_select(&name_sel, tx))
        .on_secondary_press(move |s: &mut App, at, tx| {
            s.open_trash_item_menu(&name_ctx, (at.x, at.y), tx)
        })
        .child(frame)
        .child(el().h(LABEL_GAP))
        .child(name_row)
        .child(meta_row);

    if dimmed { card.opacity(0.32) } else { card }
}
