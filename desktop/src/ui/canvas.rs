//! Canvas workspace view (Stages 1 & 3: breadcrumb, read-only parse error display, infinite
//! dotted table with GPU pan/zoom, LOD culling, live note cards in all 5 views & layouts,
//! Markdown text cards, image cards, select/marquee/move/resize/snap, `CanvasToolbar`,
//! `CanvasOverview`, and zoom HUD).

use rune::{
    Color, Cursor, Drag, El, Key, KeyEvent, MagnifyEvent, Mods, PointerButton, Shape, Tx,
    WheelEvent, col, el, icon, row, text, text_input,
};

use super::V;
use super::components::{
    BarAction, Button, CanvasOverview, CanvasOverviewSize, ConnectionDot, Hint, IconButton,
    IconButtonSize, InputSize, OverviewItem, TOOLBAR_H, ToggleKind, bar_sep, checkbox_box,
    choice_pill, dialog_frame, input_focus_ring_when, input_frame, mini_bar, popup_frame,
    section_header, selection_bar, selection_overlay, toolbar_bar, toolbar_bar_w, toolbar_sep,
};
use super::icons::{
    ALIGN_CENTER, ALIGN_LEFT, ALIGN_RIGHT, ARROW_CURVED, ARROW_ELBOW, ARROW_SHARP, CANVAS,
    CHEVRON_DOWN, CHEVRON_RIGHT, CHEVRON_UP, CIRCLE, CLOSE, CODE, COPY, CURSOR, DIAMOND,
    DOTS_THREE, DRAW_TO_SHAPE, EDGE_ROUND, EDGE_SHARP, EXTERNAL, FILE_PLUS, FILE_TEXT,
    FILL_CROSSHATCH, FILL_HACHURE, FILL_SOLID, FIT, FOLDER, FONT, FONT_SERIF, FRAME_OFF, FRAME_ON,
    HAND, HEAD_ARROW, HEAD_BAR, HEAD_DOT, HEAD_NONE, LAYER_BACK, LAYER_BACKWARD, LAYER_FORWARD,
    LAYER_FRONT, LINE_SEGMENT, MINIMAP, MINUS, PENCIL, PLAY, PLUS, POLYLINE, RECTANGLE, RESET,
    ROUGH_ARCHITECT, ROUGH_ARTIST, ROUGH_CARTOONIST, ROWS, SCRIBBLE, SEARCH, SIDEBAR_RIGHT,
    SLIDERS, STICKY, STROKE_BOLD, STROKE_DASHED, STROKE_DOTTED, STROKE_EXTRA, STROKE_THIN, TRASH,
};
use super::styles::{self, medium, mono, mono_line, sans, scale, weight};
use super::tokens::{Elevation, Zone, radius, size, space};
use crate::app::{App, Mode};
use crate::canvas::{self, CanvasEdge, CanvasNode};
use crate::canvas_app::{
    CanvasArrowType, CanvasArrowhead, CanvasDrag, CanvasEdgeStyle, CanvasEdges, CanvasFillColor,
    CanvasFillStyle, CanvasFont, CanvasFontSize, CanvasFormatSub, CanvasInkColor, CanvasLayerOp,
    CanvasNodeStyle, CanvasRoughness, CanvasStrokeStyle, CanvasStrokeWidth, CanvasTextAlign,
    CanvasTool, PortSide, RecognizedShape, ResizeHandle, WORLD_HALF, in_group_scope, is_note_path,
    line_node_points, mode_label, node_text, node_view_and_layout, recognize_drawn_shape,
};
use crate::md;
use crate::note_view::NoteViewSpec;
use crate::roles::Roles;

/// Height of the quiet filename header strip on a note/image card.
const CARD_HEADER_H: f32 = 28.0;

/// Title bar breadcrumb for an open canvas (`Canvases / <name>`), reusing the shared inline
/// titlebar rename field (`"rename"`).
pub(super) fn crumb(v: V) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let Some(rel) = s.active_canvas() else {
        return el().key("crumb");
    };
    let name = canvas::canvas_name(rel).to_string();
    let copy_btn = IconButton::new(p, "copy-path", &COPY, "Copy path")
        .size(IconButtonSize::Sm)
        .focus_stop()
        .keeps_text_selection()
        .no_window_drag()
        .on_press(super::titlebar::act(|s, tx| s.copy_path(tx)));
    let folder = text("Canvases")
        .key("crumb-folder")
        .font(styles::control())
        .color(c.faint);
    let sep = text("/").font(styles::control()).color(c.faint);
    let title = if let Some(ed) = &s.renaming {
        let field = super::focus::stop(text_input(ed, styles::control()))
            .key("rename")
            .single_line()
            .w(200.0)
            .px(space::PX_6)
            .py(2.0)
            .color(p.ink)
            .hint("Canvas name", c.faint)
            .caret(p.ink, p.sel)
            .on_edit(|s: &mut App| s.renaming.as_mut().expect("renaming"))
            .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
                if crate::keys::esc_again(ev, tx) {
                    return true;
                }
                if ev.mods != Mods::default() {
                    return false;
                }
                match ev.key {
                    Key::Enter => {
                        s.commit_rename(tx);
                        true
                    }
                    Key::Escape => {
                        s.cancel_rename(tx);
                        true
                    }
                    _ => false,
                }
            })
            .on_focus_change(|s: &mut App, focused, _| {
                if !focused {
                    s.commit_rename_inline();
                }
            });
        input_focus_ring_when(
            row()
                .key("rename-wrap")
                .h(size::CONTROL_BAR)
                .center_y()
                .radius(radius::CONTROL)
                .fill(p.bg)
                .border(1.0, p.line)
                .child(field),
            p,
            ed.focused,
        )
        .no_window_drag()
    } else {
        Button::ghost(p, "crumb-file", name)
            .sm()
            .zone(Zone::Chrome)
            .leading(icon(&CANVAS, 13.0).color(c.dim))
            .focus_stop()
            .keeps_text_selection()
            .on_press(|s: &mut App, tx| s.start_rename(tx))
            .no_window_drag()
    };
    let mut crumb_row = row()
        .key("crumb")
        .gap(space::PX_4)
        .center_y()
        .role("toolbar")
        .label("Canvas path")
        .focus_group()
        .child(copy_btn)
        .child(folder)
        .child(sep);
    // Stage 8: clickable ancestor trail when zoomed/stepped inside a nested canvas.
    for (depth, (anc_rel, _)) in s.canvas.canvas_stack.iter().enumerate() {
        let anc_name = canvas::canvas_name(anc_rel).to_string();
        crumb_row = crumb_row
            .child(
                Button::ghost(p, format!("crumb-anc-{depth}"), anc_name)
                    .sm()
                    .zone(Zone::Chrome)
                    .on_press(move |s: &mut App, tx: &mut Tx| s.canvas_leave_nested(Some(depth), tx))
                    .no_window_drag(),
            )
            .child(text("/").font(styles::control()).color(c.faint));
    }
    crumb_row.child(title)
}

/// Top-bar tools for a canvas tab (`Play` when a path exists, `Undo` when history is non-empty).
pub(super) fn layout_tools(v: V, mut r: El) -> El {
    let p = v.p;
    let s = v.s;
    if s.canvas.parse_error.is_none() && !s.canvas_path_order().is_empty() {
        let playing = s.canvas.play.is_some();
        r = r.child(
            IconButton::new(
                p,
                "canvas-play-btn",
                &PLAY,
                if playing { "Stop path (Esc)" } else { "Play path (Ctrl+Shift+P)" },
            )
            .size(IconButtonSize::Sm)
            .zone(Zone::Chrome)
            .toggle(ToggleKind::AccentSwitch(playing))
            .no_window_drag()
            .on_press(|s: &mut App, tx: &mut Tx| {
                if s.canvas.play.is_some() {
                    s.canvas_play_stop(tx);
                } else {
                    s.canvas_play_start(tx);
                }
            }),
        );
    }
    if s.canvas.parse_error.is_none() && s.canvas.doc.is_some() {
        let show_minimap = s.persist.canvas_minimap;
        r = r.child(
            IconButton::new(
                p,
                "canvas-minimap-toggle",
                &MINIMAP,
                if show_minimap { "Hide minimap" } else { "Show minimap" },
            )
            .size(IconButtonSize::Sm)
            .zone(Zone::Chrome)
            .toggle(ToggleKind::AccentSwitch(show_minimap))
            .no_window_drag()
            .on_press(|s: &mut App, _| s.canvas_toggle_minimap()),
        );
        let autofit = s.canvas.autofit;
        r = r.child(
            IconButton::new(
                p,
                "canvas-autofit",
                &FIT,
                if autofit { "Turn off autofit on navigate" } else { "Autofit and center on navigate" },
            )
            .size(IconButtonSize::Sm)
            .zone(Zone::Chrome)
            .toggle(ToggleKind::AccentSwitch(autofit))
            .no_window_drag()
            .on_press(|s: &mut App, tx: &mut Tx| s.canvas_toggle_autofit(tx)),
        );
        let dark = v.dark;
        r = r.child(
            IconButton::new(p, "canvas-export-png", &EXTERNAL, "Export PNG")
                .size(IconButtonSize::Sm)
                .zone(Zone::Chrome)
                .no_window_drag()
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    s.canvas_export_png(dark, tx);
                }),
        );
    }
    if s.canvas.parse_error.is_none() && s.canvas_can_undo() {
        r = r.child(
            IconButton::new(p, "canvas-undo", &RESET, "Undo (Ctrl+Z)")
                .size(IconButtonSize::Sm)
                .zone(Zone::Chrome)
                .no_window_drag()
                .on_press(|s: &mut App, tx: &mut Tx| {
                    s.canvas_undo(tx);
                }),
        );
    }
    r
}

/// Builds (and caches) a tiny single-dot RGBA alpha mask for 1-quad GPU hardware tiling via
/// `El::pixels_tile` + `El::pixels_tint`. Eliminates ~2,000–5,000 CPU `Shape::rounded_rect`
/// instances per frame while keeping crisp device-pixel antialiasing at every zoom and DPI.
fn canvas_dot_tile(cache: &std::cell::RefCell<Option<(u32, u32, rune::Pixels)>>, step: f32) -> rune::Pixels {
    let scale = crate::theme::scale().clamp(1.0, 4.0);
    let tile_px = (step.max(12.0) * scale).round().clamp(16.0, 256.0) as u32;
    let scale_bits = scale.to_bits();
    if let Some((cached_px, cached_scale, ref px)) = *cache.borrow()
        && cached_px == tile_px
        && cached_scale == scale_bits
    {
        return px.clone();
    }
    let r = 1.25 * scale;
    let center = tile_px as f32 * 0.5;
    let mut rgba = vec![0u8; (tile_px * tile_px * 4) as usize];
    for y in 0..tile_px {
        let dy = (y as f32 + 0.5) - center;
        for x in 0..tile_px {
            let dx = (x as f32 + 0.5) - center;
            let cov = (r + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0);
            if cov > 0.0 {
                let i = ((y * tile_px + x) * 4) as usize;
                rgba[i] = 255;
                rgba[i + 1] = 255;
                rgba[i + 2] = 255;
                rgba[i + 3] = (cov * 255.0).round() as u8;
            }
        }
    }
    let px = rune::Pixels::from_rgba(tile_px, tile_px, rgba);
    *cache.borrow_mut() = Some((tile_px, scale_bits, px.clone()));
    px
}

/// Clean chrome-free canvas view used by offscreen PNG export (`M12`): draws the exact same
/// live cards (Preview, Map, Board, Source, Edit, stickies, shapes, ink, scenes, links, PDFs,
/// nested canvases, piles), groups, edges, labels, and dot grid as the live window, without
/// toolbar, minimap, zoom HUD, sidebar, or titlebar.
pub(crate) fn export_view(s: &App, cx: &mut rune::Cx<App>) -> El {
    crate::theme::set_scale(cx.env().scale);
    let p = s.palette(cx.system_dark());
    let sr = s.canvas.stage_rect.get();
    let vw = sr[2].max(320.0);
    let vh = sr[3].max(240.0);
    let v = V {
        s,
        p,
        dark: p.dark,
        vw,
        vh,
        trailing: 0.0,
        caret: None,
        caret_view: None,
        find_at: None,
        place_at: None,
        sel_bar: None,
        view: None,
    };
    let Some(doc) = &s.canvas.doc else {
        return el().w_full().h_full().fill(p.bg);
    };
    let cam = s.canvas_camera();
    let bg = crate::roles::mix(p.bg, p.ink, if p.dark { 0.03 } else { 0.025 });
    let dot_col = if p.dark {
        crate::roles::mix(p.bg, p.ink, 0.24)
    } else {
        crate::roles::mix(p.bg, p.ink, 0.22)
    };
    let step = App::canvas_dot_step(cam.zoom);
    let dot_tile = canvas_dot_tile(&s.canvas.dot_tile_cache, step);
    let ox = (cam.pan[0] - 0.5 * step).rem_euclid(step);
    let oy = (cam.pan[1] - 0.5 * step).rem_euclid(step);
    let dots = el()
        .key("canvas-export-dots")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .pixels_wrap(&dot_tile, [ox, oy, step, step], rune::PixelsWrap::Repeat)
        .pixels_tint(dot_col)
        .inert();

    let mut world = el()
        .key("canvas-export-world")
        .pin(Some(-WORLD_HALF), Some(-WORLD_HALF), None, None)
        .size(WORLD_HALF * 2.0, WORLD_HALF * 2.0)
        .live_offset(&s.canvas.live_pan)
        .live_scale(&s.canvas.live_zoom);

    let folded_hidden = s.canvas_folded_member_ids();
    let node_map: std::collections::HashMap<&str, &CanvasNode> =
        doc.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let base_hash = canvas_base_visual_hash(v);
    for node in doc.nodes.iter().filter(|n| n.kind == "group") {
        if folded_hidden.contains(&node.id) {
            continue;
        }
        world = world.child(group_el(v, node, doc));
    }
    let path_order = s.canvas_path_order();
    for node in doc.nodes.iter().filter(|n| n.kind != "group") {
        if folded_hidden.contains(&node.id) {
            continue;
        }
        let is_drawing = matches!(node.kind.as_str(), "shape" | "ink")
            || (node.kind == "text" && node.prop_bool("sticky") == Some(true));
        if is_drawing && !s.canvas.show.shapes_stickies {
            continue;
        }
        let step_num = path_order.iter().position(|id| id == &node.id).map(|i| i + 1);
        world = world.child(card_el(v, node, doc, cam.zoom, step_num, base_hash));
    }
    let (lines_el, edge_labels) = build_edges_layer(v, doc, &folded_hidden, &node_map, base_hash, "canvas-export-lines");
    world = world.child(lines_el);
    for lbl_el in edge_labels {
        world = world.child(lbl_el);
    }

    el().key("canvas-export-stage")
        .w(vw)
        .h(vh)
        .fill(bg)
        .clip_rounded(0.0)
        .child(dots)
        .child(world)
}

/// Main canvas viewport. When the `.canvas` file cannot be parsed, renders a read-only text view
/// with the failing line named (and never overwrites disk). Otherwise renders the infinite dotted
/// table with live cards, toolbar, overview minimap, and zoom HUD.
pub(super) fn view(v: V) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let Some(rel) = s.active_canvas() else {
        return el().key("canvas-empty").grow(1.0);
    };
    if let Some(err) = &s.canvas.parse_error {
        return parse_error_view(v, rel, err);
    }
    let Some(doc) = &s.canvas.doc else {
        return el().key("canvas-empty").grow(1.0);
    };

    let cam = s.canvas_camera();
    let sr = s.canvas.stage_rect.get();
    let sw = if sr[2] > 1.0 { sr[2] } else { v.vw }.max(320.0);
    let sh = if sr[3] > 1.0 { sr[3] } else { v.vh }.max(240.0);

    // Dot grid renders as a single hardware-tiled GPU quad (`pixels_tile` + `pixels_tint`)
    // centered at `(0, 0)` with an integer multiple of `step` on each half-axis so `live_scale`
    // and `live_offset` shift and zoom the grid on the GPU with 1 instance and zero rebuilds (`N1`).
    // Reuse the existing anchor `step` while `canvas_pan_can_live_only()` holds so `check_live_only`
    // and incremental commits never observe a spurious dot-grid rect change.
    let live_ok = s.canvas_pan_can_live_only();
    let step = if live_ok {
        s.canvas.dot_anchor_step.get().max(12.0)
    } else {
        let st = App::canvas_dot_step(cam.zoom);
        s.canvas.dot_anchor_step.set(st);
        s.sync_canvas_live(cam);
        st
    };
    let bg = crate::roles::mix(p.bg, p.ink, if p.dark { 0.03 } else { 0.025 });
    let dot_col = if p.dark {
        p.line.alpha(0.55)
    } else {
        crate::roles::mix(p.bg, p.ink, 0.22)
    };
    let half_w = ((sw * 2.0 + step * 2.0) / step).ceil() * step;
    let half_h = ((sh * 2.0 + step * 2.0) / step).ceil() * step;
    let dot_tile = canvas_dot_tile(&s.canvas.dot_tile_cache, step);
    let dots = el()
        .key("canvas-dots")
        .pin(Some(-half_w), Some(-half_h), None, None)
        .size(half_w * 2.0, half_h * 2.0)
        .pixels_tile(&dot_tile, [step, step])
        .pixels_tint(dot_col)
        .live_offset(&s.canvas.live_dot_pan)
        .live_scale(&s.canvas.live_dot_scale)
        .inert();

    // Visible world bounding box + cull margin (`N1`, `S1`, `MF4`):
    // Cull at EVERY card count ("Only cards near the visible area and large enough to read are
    // live"), keeping a viewport margin reused across live-only pan frames until
    // `canvas_pan_can_live_only()` detects the camera reaching the margin edge and triggers one
    // rebuild to shift the window.
    let vis = s.canvas_visible_world();
    let existing = live_ok.then(|| s.canvas.cull_bounds.get()).flatten();
    let cull_rect = Some(existing.unwrap_or_else(|| {
        let sr = s.canvas.stage_rect.get();
        let size = [sr[2].max(320.0), sr[3].max(240.0)];
        let px = (size[0] * 0.25).clamp(200.0, 360.0);
        let py = (size[1] * 0.25).clamp(200.0, 360.0);
        let nb = crate::viewport::CullWindow::from_camera(cam.as_2d(), size, [px, py]).rect;
        s.canvas.cull_bounds.set(Some(nb));
        nb
    }));

    let mut world = el()
        .key("canvas-world")
        .pin(Some(-WORLD_HALF), Some(-WORLD_HALF), None, None)
        .size(WORLD_HALF * 2.0, WORLD_HALF * 2.0)
        .live_offset(&s.canvas.live_pan)
        .live_scale(&s.canvas.live_zoom);
    if s.canvas.drag.is_some() || s.canvas.viewport.is_gliding() {
        world = world.instant_changes();
    }

    // 1. Groups (behind cards); S12: folded groups hide their members.
    let folded_hidden = s.canvas_folded_member_ids();
    let node_map: std::collections::HashMap<&str, &CanvasNode> =
        doc.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let base_hash = canvas_base_visual_hash(v);
    for node in doc.nodes.iter().filter(|n| n.kind == "group") {
        if folded_hidden.contains(&node.id) {
            continue;
        }
        let nx0 = node.x as f32;
        let ny0 = node.y as f32;
        let folded = node.prop_bool("folded") == Some(true);
        let nw = (node.width as f32).max(40.0);
        let nh = if folded { 36.0 } else { (node.height as f32).max(40.0) };
        if let Some([vx0, vy0, vx1, vy1]) = cull_rect
            && (nx0 + nw < vx0 || nx0 > vx1 || ny0 + nh < vy0 || ny0 > vy1)
        {
            continue;
        }
        world = world.child(group_el(v, node, doc));
    }

    // 2. Non-group cards (respecting `Show -> Shapes and stickies`, folded groups, and Stage 8 path numbering).
    let path_order = s.canvas_path_order();
    for node in doc.nodes.iter().filter(|n| n.kind != "group") {
        if folded_hidden.contains(&node.id) {
            continue;
        }
        let is_drawing = matches!(node.kind.as_str(), "shape" | "ink")
            || (node.kind == "text" && node.prop_bool("sticky") == Some(true));
        if is_drawing && !s.canvas.show.shapes_stickies {
            continue;
        }
        let nx0 = node.x as f32;
        let ny0 = node.y as f32;
        let nw = (node.width as f32).max(28.0);
        let nh = (node.height as f32).max(28.0);
        if let Some([vx0, vy0, vx1, vy1]) = cull_rect
            && (nx0 + nw < vx0 || nx0 > vx1 || ny0 + nh < vy0 || ny0 > vy1)
        {
            continue;
        }
        let step_num = path_order.iter().position(|id| id == &node.id).map(|i| i + 1);
        world = world.child(card_el(v, node, doc, cam.zoom, step_num, base_hash));
    }

    // 2b. Live freehand pen stroke preview while dragging with Pen (`P`) tool.
    if let Some(CanvasDrag::Pen { points }) = &s.canvas.drag
        && points.len() >= 2
    {
        let pts: Vec<[f32; 2]> = points.iter().map(|pt| [pt[0] + WORLD_HALF, pt[1] + WORLD_HALF]).collect();
        let pen_shape = Shape::new().stroke(pts, 2.2, c.accent);
        world = world.child(
            rune::canvas(pen_shape)
                .key("canvas-pen-live")
                .pin(Some(0.0), Some(0.0), None, None)
                .size(WORLD_HALF * 2.0, WORLD_HALF * 2.0)
                .paint_order(24)
                .inert(),
        );
    }

    // 2b-ii. Live Draw-to-Shape (`Alt+V`) preview: raw stroke + real-time recognized shape ghost.
    if let Some(CanvasDrag::AutoShape { points }) = &s.canvas.drag
        && points.len() >= 2
    {
        let raw_pts: Vec<[f32; 2]> = points.iter().map(|pt| [pt[0] + WORLD_HALF, pt[1] + WORLD_HALF]).collect();
        let mut live = Shape::new().stroke(raw_pts, 1.8, c.dim.alpha(0.65));
        if points.len() >= 8 {
            match recognize_drawn_shape(points) {
                RecognizedShape::Rect { x, y, w, h } => {
                    let (x0, y0, x1, y1) = (x + WORLD_HALF, y + WORLD_HALF, x + w + WORLD_HALF, y + h + WORLD_HALF);
                    live = stroke_styled_polyline(
                        live,
                        vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]],
                        1.8,
                        c.accent,
                        CanvasStrokeStyle::Dashed,
                    );
                }
                RecognizedShape::Ellipse { x, y, w, h } => {
                    let (cx, cy, rx, ry) = (x + w * 0.5 + WORLD_HALF, y + h * 0.5 + WORLD_HALF, w * 0.5, h * 0.5);
                    let pts: Vec<[f32; 2]> = (0..=36)
                        .map(|i| {
                            let a = (i as f32 / 36.0) * std::f32::consts::TAU;
                            [cx + rx * a.cos(), cy + ry * a.sin()]
                        })
                        .collect();
                    live = stroke_styled_polyline(live, pts, 1.8, c.accent, CanvasStrokeStyle::Dashed);
                }
                RecognizedShape::Diamond { x, y, w, h } => {
                    let (x0, y0, x1, y1) = (x + WORLD_HALF, y + WORLD_HALF, x + w + WORLD_HALF, y + h + WORLD_HALF);
                    let (cx, cy) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
                    live = stroke_styled_polyline(
                        live,
                        vec![[cx, y0], [x1, cy], [cx, y1], [x0, cy], [cx, y0]],
                        1.8,
                        c.accent,
                        CanvasStrokeStyle::Dashed,
                    );
                }
                RecognizedShape::Line { points: lpts, closed, arrow } => {
                    let mut gp: Vec<[f32; 2]> = lpts.iter().map(|p| [p[0] + WORLD_HALF, p[1] + WORLD_HALF]).collect();
                    if closed && let Some(&first) = gp.first() {
                        gp.push(first);
                    }
                    live = stroke_styled_polyline(live, gp.clone(), 1.8, c.accent, CanvasStrokeStyle::Dashed);
                    if arrow && gp.len() >= 2 {
                        let a = gp[gp.len() - 2];
                        let b = gp[gp.len() - 1];
                        let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-4);
                        let mut rng = RoughRng::new(7);
                        live = push_arrowhead(
                            live,
                            b,
                            (b[0] - a[0]) / len,
                            (b[1] - a[1]) / len,
                            CanvasArrowhead::Arrow,
                            1.8,
                            c.accent,
                            0.0,
                            &mut rng,
                        );
                    }
                }
                RecognizedShape::Ink => {}
            }
        }
        world = world.child(
            rune::canvas(live)
                .key("canvas-autoshape-live")
                .pin(Some(0.0), Some(0.0), None, None)
                .size(WORLD_HALF * 2.0, WORLD_HALF * 2.0)
                .paint_order(24)
                .inert(),
        );
    }

    // 2b-iii. Live Line / Multiline preview (click-drag straight segment OR multi-point rubber-band + snap-close ring).
    if let Some(CanvasDrag::LineDrag { start_world, cur_world, dragging: true }) = &s.canvas.drag {
        let a = [start_world[0] + WORLD_HALF, start_world[1] + WORLD_HALF];
        let b = [cur_world[0] + WORLD_HALF, cur_world[1] + WORLD_HALF];
        let mut live = Shape::new().stroke(vec![a, b], 2.0, c.accent);
        let r = 3.5 / cam.zoom.max(0.25);
        live = live
            .rounded_rect([a[0] - r, a[1] - r, r * 2.0, r * 2.0], r, c.accent)
            .rounded_rect([b[0] - r, b[1] - r, r * 2.0, r * 2.0], r, c.accent);
        world = world.child(
            rune::canvas(live)
                .key("canvas-line-live")
                .pin(Some(0.0), Some(0.0), None, None)
                .size(WORLD_HALF * 2.0, WORLD_HALF * 2.0)
                .paint_order(24)
                .inert(),
        );
    } else if let Some(draft) = &s.canvas.line_draft
        && !draft.points.is_empty()
    {
        let mut live = Shape::new();
        let placed: Vec<[f32; 2]> = draft
            .points
            .iter()
            .map(|pt| [pt[0] + WORLD_HALF, pt[1] + WORLD_HALF])
            .collect();
        if placed.len() >= 2 {
            live = live.stroke(placed.clone(), 2.0, c.accent);
        }
        let last = *placed.last().unwrap();
        let cur = [draft.cursor[0] + WORLD_HALF, draft.cursor[1] + WORLD_HALF];
        live = stroke_styled_polyline(live, vec![last, cur], 1.6, c.accent.alpha(0.85), CanvasStrokeStyle::Dashed);
        let r = 4.0 / cam.zoom.max(0.25);
        for &pt in &placed {
            live = live.rounded_rect([pt[0] - r, pt[1] - r, r * 2.0, r * 2.0], r, c.accent);
        }
        if draft.snap_close {
            let p0 = placed[0];
            let ring_r = 9.0 / cam.zoom.max(0.25);
            let ring_pts: Vec<[f32; 2]> = (0..=24)
                .map(|i| {
                    let a = (i as f32 / 24.0) * std::f32::consts::TAU;
                    [p0[0] + ring_r * a.cos(), p0[1] + ring_r * a.sin()]
                })
                .collect();
            live = live.stroke(ring_pts, 1.8 / cam.zoom.max(0.25), c.accent);
        }
        world = world.child(
            rune::canvas(live)
                .key("canvas-line-live")
                .pin(Some(0.0), Some(0.0), None, None)
                .size(WORLD_HALF * 2.0, WORLD_HALF * 2.0)
                .paint_order(24)
                .inert(),
        );
    }

    // 2b-iv. Excalidraw Line Editor handles (`Ctrl+Enter` or double-click on a line/polygon):
    // draggable white vertex dots + clickable midpoint insertion dots.
    if let Some(ed) = &s.canvas.editing_line
        && let Some(node) = doc.nodes.iter().find(|n| n.id == ed.node_id && n.kind == "shape" && n.prop_str("shape") == Some("line"))
    {
        let pts = line_node_points(node);
        let closed = node.prop_bool("closed") == Some(true);
        let nx = node.x as f32;
        let ny = node.y as f32;
        let inv_z = 1.0 / cam.zoom.max(0.25);
        let pt_d = (10.0 * inv_z).clamp(8.0, 22.0);
        let mid_d = (8.0 * inv_z).clamp(6.0, 18.0);
        let seg_count = if closed { pts.len() } else { pts.len().saturating_sub(1) };

        for seg_i in 0..seg_count {
            let a = pts[seg_i];
            let b = pts[(seg_i + 1) % pts.len()];
            let mx = nx + (a[0] + b[0]) * 0.5 + WORLD_HALF;
            let my = ny + (a[1] + b[1]) * 0.5 + WORLD_HALF;
            let nid = node.id.clone();
            world = world.child(
                el().key(format!("canvas-line-mid:{}:{seg_i}", node.id))
                    .label("Add point")
                    .pin(Some(mx - mid_d * 0.5), Some(my - mid_d * 0.5), None, None)
                    .size(mid_d, mid_d)
                    .radius(mid_d * 0.5)
                    .fill(c.accent.alpha(0.35))
                    .border(1.2 * inv_z.min(2.0), c.accent)
                    .cursor(Cursor::Pointer)
                    .paint_order(34)
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        s.canvas_line_insert_midpoint(&nid, seg_i, tx);
                    }),
            );
        }

        for (i, pt) in pts.iter().enumerate() {
            let wx = nx + pt[0] + WORLD_HALF;
            let wy = ny + pt[1] + WORLD_HALF;
            let active = ed.active_point == Some(i);
            let nid = node.id.clone();
            world = world.child(
                el().key(format!("canvas-line-pt:{}:{i}", node.id))
                    .label(format!("Point {}", i + 1))
                    .pin(Some(wx - pt_d * 0.5), Some(wy - pt_d * 0.5), None, None)
                    .size(pt_d, pt_d)
                    .radius(pt_d * 0.5)
                    .fill(if active { c.accent } else { p.bg })
                    .border(1.6 * inv_z.min(2.0), c.accent)
                    .cursor(Cursor::Grab)
                    .paint_order(35)
                    .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
                        s.canvas_line_point_drag(&nid, i, d, tx);
                    }),
            );
        }
    }

    // 2c. S7: Live drag-to-draw shape preview (`R`/`O`/`D`/`line`).
    if let Some(CanvasDrag::Shape { kind, start_world, cur_world }) = &s.canvas.drag {
        let x0 = start_world[0].min(cur_world[0]) + WORLD_HALF;
        let y0 = start_world[1].min(cur_world[1]) + WORLD_HALF;
        let x1 = start_world[0].max(cur_world[0]) + WORLD_HALF;
        let y1 = start_world[1].max(cur_world[1]) + WORLD_HALF;
        if (x1 - x0).abs() >= 4.0 || (y1 - y0).abs() >= 4.0 {
            let cx = (x0 + x1) * 0.5;
            let cy = (y0 + y1) * 0.5;
            let pts: Vec<[f32; 2]> = match *kind {
                "diamond" => vec![[cx, y0], [x1, cy], [cx, y1], [x0, cy], [cx, y0]],
                "ellipse" => {
                    let rx = (x1 - x0) * 0.5;
                    let ry = (y1 - y0) * 0.5;
                    (0..=32)
                        .map(|i| {
                            let a = (i as f32 / 32.0) * std::f32::consts::TAU;
                            [cx + rx * a.cos(), cy + ry * a.sin()]
                        })
                        .collect()
                }
                "line" => vec![[start_world[0] + WORLD_HALF, start_world[1] + WORLD_HALF], [cur_world[0] + WORLD_HALF, cur_world[1] + WORLD_HALF]],
                _ => vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]],
            };
            let prev_shape = Shape::new().stroke(pts, 1.5, c.accent);
            world = world.child(
                rune::canvas(prev_shape)
                    .key("canvas-shape-live")
                    .pin(Some(0.0), Some(0.0), None, None)
                    .size(WORLD_HALF * 2.0, WORLD_HALF * 2.0)
                    .paint_order(24)
                    .inert(),
            );
        }
    }

    // 3. Lines layer: auto-drawn [[wikilinks]], user-drawn edges + labels, and live connect rubber-band.
    // Lines render behind cards (`paint_order(8)` < card `paint_order(10)`), while edge labels sit above.
    let (lines_el, edge_labels) = build_edges_layer(v, doc, &folded_hidden, &node_map, base_hash, "canvas-lines");
    world = world.child(lines_el);
    for lbl_el in edge_labels {
        world = world.child(lbl_el);
    }

    // Alignment snap guides (thin accent hairlines while dragging or resizing).
    if !s.canvas.snap_guides.is_empty() {
        let mut gshape = Shape::new();
        let gw = 1.0 / cam.zoom.max(0.25);
        for g in &s.canvas.snap_guides {
            let (a, b) = if g.vertical {
                ([g.at + WORLD_HALF, g.lo + WORLD_HALF], [g.at + WORLD_HALF, g.hi + WORLD_HALF])
            } else {
                ([g.lo + WORLD_HALF, g.at + WORLD_HALF], [g.hi + WORLD_HALF, g.at + WORLD_HALF])
            };
            gshape = gshape.stroke(vec![a, b], gw, c.accent.alpha(0.85));
        }
        world = world.child(
            rune::canvas(gshape)
                .key("canvas-snap-guides")
                .pin(Some(0.0), Some(0.0), None, None)
                .size(WORLD_HALF * 2.0, WORLD_HALF * 2.0)
                .paint_order(40)
                .inert(),
        );
    }

    let cursor = if s.canvas.tool == CanvasTool::Hand || s.canvas.space_held {
        Cursor::Grab
    } else if s.canvas.hovered_edge.is_some() {
        Cursor::Pointer
    } else {
        Cursor::Default
    };
    let mut stage = el()
        .key("canvas-stage")
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring()
        .on_key(|s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx| crate::keys::on_key(s, ev, tx))
        .grow(1.0)
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .fill(bg)
        .clip_rounded(0.0)
        .cursor(cursor)
        .on_layout_tx(|s: &mut App, r, tx| s.canvas_stage_laid_out(r, tx))
        .on_wheel(|s: &mut App, ev: WheelEvent, tx: &mut Tx| {
            s.touch_activity();
            s.canvas_wheel(&ev, tx)
        })
        .on_magnify(|s: &mut App, ev: MagnifyEvent, tx: &mut Tx| {
            s.touch_activity();
            s.canvas_magnify(&ev, tx);
            true
        })
        .pointer_buttons([PointerButton::Middle])
        .on_drag(|s: &mut App, d: &mut Drag, tx: &mut Tx| {
            s.canvas_stage_drag(d, false, tx);
        })
        .on_double_press(|s: &mut App, tx: &mut Tx| {
            s.canvas_stage_double_press(tx);
        })
        .on_secondary_press(|s: &mut App, at, tx: &mut Tx| {
            s.canvas_open_empty_menu((at.x, at.y), tx);
        })
        .on_drop_files(|s: &mut App, files, tx: &mut Tx| {
            s.canvas_drop_files(files, None, tx);
        })
        .child(super::clip_main_edge_fade(
            el().key("canvas-viewport")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .child(dots)
                .child(world),
        ));
    // Attach `on_pointer_move_local` only when live polyline drafting or drawn-edge hover
    // hit-testing is active, avoiding unnecessary per-pixel redraw wakeups on edge-free canvases.
    if s.canvas.line_draft.is_some()
        || (s.canvas.show.drawn_lines && !doc.edges.is_empty() && s.canvas.tool == CanvasTool::Select)
    {
        stage = stage.on_pointer_move_local(|s: &mut App, ev, tx| {
            s.canvas_stage_pointer_move(ev.window_x, ev.window_y, ev.pressing, tx);
        });
    }

    // Empty-canvas quiet help line (`SPEC.md` decision 6).
    if doc.nodes.is_empty() {
        stage = stage.child(
            row()
                .key("canvas-empty-help")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .justify_center()
                .center_y()
                .inert()
                .child(
                    text("Drop notes here, or press I to insert.")
                        .font(sans(scale::BODY, weight::REGULAR))
                        .color(c.faint),
                ),
        );
    }

    // Marquee selection rectangle in stage-local coordinates.
    if let Some(CanvasDrag::Marquee { start, cur, .. }) = &s.canvas.drag {
        let x0 = start[0].min(cur[0]) - sr[0];
        let y0 = start[1].min(cur[1]) - sr[1];
        let mw = (start[0] - cur[0]).abs();
        let mh = (start[1] - cur[1]).abs();
        if mw > 2.0 || mh > 2.0 {
            stage = stage.child(
                selection_overlay(p, "canvas-marquee", radius::INNER, 1.5, 0.75)
                    .pin(Some(x0), Some(y0), None, None)
                    .size(mw, mh)
                    .paint_order(45),
            );
        }
    }

    // Sidebar drop target subtle highlight border while dragging a note over the canvas.
    if s.canvas.drop_hover.is_some() {
        stage = stage.child(
            selection_overlay(p, "canvas-drop-ring", radius::INNER, 2.0, 0.8)
                .pin(Some(4.0), Some(4.0), Some(4.0), Some(4.0))
                .paint_order(48),
        );
    }

    // Primary 40 pt floating toolbar — same component, height (`TITLEBAR_H`), `IconButtonSize::Md`
    // controls, and separator rhythm as the Edit/Source formatting toolbar.
    let tool_btn = |key: &'static str, glyph: &'static rune::Icon, help: &'static str, active: bool, run: fn(&mut App, &mut Tx)| {
        IconButton::new(p, key, glyph, help)
            .size(IconButtonSize::Md)
            .toggle(ToggleKind::Radio(active))
            .cursor_pointer(true)
            .focus_stop()
            .on_press(run)
    };
    let act_btn = |key: &'static str, glyph: &'static rune::Icon, help: &'static str, run: fn(&mut App, &mut Tx)| {
        IconButton::new(p, key, glyph, help)
            .size(IconButtonSize::Md)
            .cursor_pointer(true)
            .focus_stop()
            .on_press(run)
    };
    let toolbar = toolbar_bar(p, "canvas-toolbar")
        .label("Canvas tools")
        .on_press(|_: &mut App| {})
        .child(tool_btn("canvas-tool-select", &CURSOR, "Select (V)", s.canvas.tool == CanvasTool::Select, |s, _| {
            s.canvas.tool = CanvasTool::Select;
            s.canvas.connect_from = None;
        }))
        .child(tool_btn("canvas-tool-hand", &HAND, "Move canvas (H)", s.canvas.tool == CanvasTool::Hand, |s, _| {
            s.canvas.tool = CanvasTool::Hand;
            s.canvas.connect_from = None;
        }))
        .child(toolbar_sep(p, "canvas-tb-sep-1"))
        .child(act_btn("canvas-tool-note", &FILE_PLUS, "New note (N)", |s, tx| s.canvas_new_note(tx)))
        .child(act_btn("canvas-tool-text", &FILE_TEXT, "Text card (T)", |s, tx| {
            let center = s.canvas_view_center_world();
            s.canvas_new_text_card(center, "", true, tx);
        }))
        .child(act_btn("canvas-tool-sticky", &STICKY, "Sticky note (S)", |s, tx| {
            let center = s.canvas_view_center_world();
            s.canvas_new_sticky(center, "sand", true, tx);
        }))
        .child(toolbar_sep(p, "canvas-tb-sep-2"))
        .child(tool_btn("canvas-tool-rect", &RECTANGLE, "Rectangle (R)", s.canvas.tool == CanvasTool::Shape("rect"), |s, _| {
            s.canvas.tool = CanvasTool::Shape("rect");
            s.canvas.connect_from = None;
        }))
        .child(tool_btn("canvas-tool-ellipse", &CIRCLE, "Ellipse (O)", s.canvas.tool == CanvasTool::Shape("ellipse"), |s, _| {
            s.canvas.tool = CanvasTool::Shape("ellipse");
            s.canvas.connect_from = None;
        }))
        .child(tool_btn("canvas-tool-diamond", &DIAMOND, "Diamond (D)", s.canvas.tool == CanvasTool::Shape("diamond"), |s, _| {
            s.canvas.tool = CanvasTool::Shape("diamond");
            s.canvas.line_draft = None;
            s.canvas.connect_from = None;
        }))
        .child(tool_btn("canvas-tool-line", &POLYLINE, "Line / Multiline (L)", s.canvas.tool == CanvasTool::Line, |s, _| {
            s.canvas_commit_line_edit();
            s.canvas.line_draft = None;
            s.canvas.tool = CanvasTool::Line;
            s.canvas.connect_from = None;
        }))
        .child(tool_btn("canvas-tool-pen", &SCRIBBLE, "Freehand pen (P)", s.canvas.tool == CanvasTool::Pen, |s, _| {
            s.canvas_commit_line_edit();
            s.canvas.line_draft = None;
            s.canvas.tool = CanvasTool::Pen;
            s.canvas.connect_from = None;
        }))
        .child(tool_btn("canvas-tool-autoshape", &DRAW_TO_SHAPE, "Draw to shape (Alt+V)", s.canvas.tool == CanvasTool::AutoShape, |s, _| {
            s.canvas_commit_line_edit();
            s.canvas.line_draft = None;
            s.canvas.tool = CanvasTool::AutoShape;
            s.canvas.connect_from = None;
        }))
        .child(tool_btn("canvas-tool-connect", &LINE_SEGMENT, "Connect (C)", s.canvas.tool == CanvasTool::Connect, |s, _| {
            s.canvas_commit_line_edit();
            s.canvas.line_draft = None;
            s.canvas.tool = CanvasTool::Connect;
            s.canvas.connect_from = s.canvas.selected.last().cloned();
        }))
        .child(toolbar_sep(p, "canvas-tb-sep-3"))
        .child(act_btn("canvas-tool-insert", &PLUS, "Insert (I)", |s, tx| s.canvas_open_insert(tx)));
    let tb_w = toolbar_bar_w(13, 3);
    let narrow_bottom = sw < 420.0 + tb_w;
    let stack_zoom_hud = sw < tb_w + 196.0;

    // Floating Overview minimap (bottom-left; stacks cleanly above the bottom bar on narrow windows).
    if s.persist.canvas_minimap && !doc.nodes.is_empty() {
        let items: Vec<OverviewItem> = doc
            .nodes
            .iter()
            .map(|n| OverviewItem {
                rect: [n.x as f32, n.y as f32, n.width as f32, n.height as f32],
                is_group: n.kind == "group",
                selected: s.canvas.is_selected(&n.id),
            })
            .collect();
        let ov_size = if narrow_bottom {
            CanvasOverviewSize::Sm
        } else {
            CanvasOverviewSize::Md
        };
        let ov_bottom = if narrow_bottom { space::FLOAT_EDGE + TOOLBAR_H + space::PX_8 } else { space::FLOAT_EDGE };
        let overview = CanvasOverview::new(p, "canvas-overview", items, vis)
            .size(ov_size)
            .live_viewport(&s.canvas.live_ov_rect, |xf| {
                s.canvas.ov_xform.set(Some(xf));
                s.sync_canvas_live(cam);
            })
            .on_pan(|s: &mut App, world, tx: &mut Tx| s.canvas_center_on_world(world, tx))
            .el();
        stage = stage.child(
            el().key("canvas-overview-wrap")
                .pin(Some(space::FLOAT_EDGE), None, None, Some(ov_bottom))
                .paint_order(50)
                .child(overview),
        );
    }

    // Context-aware floating selection bar when 2+ cards are selected (`Threads.dc.html`),
    // raised cleanly above the bottom toolbar so they never overlap.
    if s.canvas.selected.len() >= 2 && s.canvas.drag.is_none() {
        let count = s.canvas.selected.len();
        let mut actions = vec![
            BarAction::new(
                "canvas-sel-group",
                &FOLDER,
                "Group",
                crate::keymap::label_of("Ctrl+G"),
                |s, tx| s.canvas_group_selected(tx),
            ),
            BarAction::new("canvas-sel-lineup", &ROWS, "Line up", String::new(), |s, tx| {
                s.canvas_line_up_selected(tx)
            }),
            BarAction::new("canvas-sel-connect", &LINE_SEGMENT, "Connect", String::new(), |s, tx| {
                s.canvas_connect_selected(tx)
            }),
            BarAction::new("canvas-sel-path", &PLAY, "Path", String::new(), |s, tx| {
                s.canvas_path_selected(tx)
            }),
        ];
        if s.canvas_selected_has_path() {
            actions.push(BarAction::new(
                "canvas-sel-unpath",
                &CLOSE,
                "Remove path",
                String::new(),
                |s, tx| s.canvas_remove_path_selected(tx),
            ));
        }
        let bar = selection_bar(
            p,
            "canvas-selection-bar",
            format!("{count} selected"),
            actions,
            vec![BarAction::quiet("canvas-sel-remove", &TRASH, "Remove", |s, tx| {
                s.canvas_delete_selected(tx)
            })],
            "canvas-sel-clear",
            |s, _| s.canvas.selected.clear(),
        );
        stage = stage.child(
            el().key("canvas-selection-bar-wrap")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(space::FLOAT_EDGE + TOOLBAR_H + space::PX_8))
                .paint_order(52)
                .child(bar),
        );
    }

    if let Some((fmt_rail, fmt_popout)) = format_minibar(v, doc, sw, sh) {
        stage = stage.child(fmt_rail);
        if let Some(pop) = fmt_popout {
            stage = stage.child(pop);
        }
    }

    // Stage 8: Floating Play HUD (`← N of M →` + close) when playing a path (`Ctrl+Shift+P`).
    if let Some(play) = &s.canvas.play {
        let label = format!("{} of {}", play.idx + 1, play.steps.len());
        let hud = popup_frame(row(), p)
            .key("canvas-play-hud")
            .px(space::PX_8)
            .py(space::PX_4)
            .gap(space::PX_6)
            .center_y()
            .radius(radius::PILL)
            .child(
                Button::ghost(p, "canvas-play-prev", "←")
                    .sm()
                    .on_press(|s: &mut App, tx: &mut Tx| s.canvas_play_step(-1, tx)),
            )
            .child(
                text(label)
                    .key("canvas-play-counter")
                    .font(sans(scale::CONTROL, weight::MEDIUM).features(styles::INTER_FEATURES_TNUM))
                    .color(c.strong),
            )
            .child(
                Button::ghost(p, "canvas-play-next", "→")
                    .sm()
                    .on_press(|s: &mut App, tx: &mut Tx| s.canvas_play_step(1, tx)),
            )
            .child(
                IconButton::close(p, "canvas-play-stop", "Exit play (Esc)")
                    .size(IconButtonSize::Sm)
                    .on_press(|s: &mut App, tx: &mut Tx| s.canvas_play_stop(tx)),
            );
        stage = stage.child(
            row()
                .key("canvas-play-hud-wrap")
                .pin(Some(0.0), None, Some(0.0), Some(space::FLOAT_EDGE))
                .justify_center()
                .paint_order(60)
                .child(hud),
        );
    } else if narrow_bottom {
        stage = stage.child(
            el().key("canvas-toolbar-wrap")
                .pin(Some(space::FLOAT_EDGE), None, None, Some(space::FLOAT_EDGE))
                .paint_order(50)
                .child(toolbar),
        );
    } else {
        stage = stage.child(
            row()
                .key("canvas-toolbar-wrap")
                .pin(Some(0.0), None, Some(0.0), Some(space::FLOAT_EDGE))
                .justify_center()
                .paint_order(50)
                .child(toolbar),
        );
    }

    // Standard Tarn bottom-right zoom pill (same `mini_bar` + `IconButton(Sm)` + `bar_sep` as Map's `zoom_hud`).
    let pct_num = (cam.zoom * 100.0).round() as i32;
    let pct_is_100 = if live_ok {
        s.canvas.built_zoom_is_100.get()
    } else {
        let is_100 = pct_num == 100;
        s.canvas.built_zoom_is_100.set(is_100);
        is_100
    };
    let hud_ink = Roles::readable_on(c.dim, p.bg, 4.8);
    let zoom_icon = |key: &'static str, glyph: &'static rune::Icon, help: &'static str, disabled: bool, run: fn(&mut App, &mut Tx)| {
        IconButton::new(p, key, glyph, help)
            .size(IconButtonSize::Sm)
            .zone(Zone::Chrome)
            .inner_radius()
            .tint(hud_ink, c.text)
            .cursor_pointer(true)
            .focus_stop()
            .disabled(disabled)
            .on_press(run)
    };
    let zoom_hud = mini_bar(p, "canvas-zoom-hud")
        .child(zoom_icon("canvas-zoom-out", &MINUS, "Zoom out", false, |s, tx| s.canvas_zoom_step(1.0 / 1.2, tx)))
        .child(
            IconButton::text(p, "canvas-zoom-pct", "100%", "Reset zoom to 100%")
                .live_text(&s.canvas.live_zoom_pct)
                .size(IconButtonSize::Sm)
                .zone(Zone::Chrome)
                .inner_radius()
                .tint(hud_ink, c.text)
                .cursor_pointer(true)
                .focus_stop()
                .on_press(|s: &mut App, tx: &mut Tx| s.canvas_zoom_reset(tx))
                .w(48.0)
                .px(5.0),
        )
        .child(zoom_icon("canvas-zoom-in", &PLUS, "Zoom in", false, |s, tx| s.canvas_zoom_step(1.2, tx)))
        .child(bar_sep(p, "canvas-zoom-sep", 14.0).mx(2.0))
        .child(zoom_icon("canvas-zoom-reset", &RESET, "Zoom 100%", pct_is_100, |s, tx| s.canvas_zoom_reset(tx)))
        .child(zoom_icon("canvas-fit", &FIT, "Fit to view", false, |s, tx| s.canvas_fit_glide(true, tx)));
    let zoom_bottom = if stack_zoom_hud { space::FLOAT_EDGE + TOOLBAR_H + space::PX_8 } else { space::FLOAT_EDGE };
    stage = stage.child(
        el().key("canvas-zoom-hud-wrap")
            .pin(None, None, Some(space::FLOAT_EDGE), Some(zoom_bottom))
            .paint_order(50)
            .child(zoom_hud),
    );

    // S4: Floating canvas-wide find bar (`Ctrl+F`), composed from canonical `popup_frame`,
    // `input_frame`, and `IconButton`.
    if s.canvas.find_open {
        let q_empty = s.canvas.find_query.text.trim().is_empty();
        let hits_len = s.canvas.find_hits.len();
        let count_str = if q_empty {
            String::new()
        } else if hits_len == 0 {
            "No matches".to_string()
        } else {
            format!("{} of {}", s.canvas.find_cur + 1, hits_len)
        };
        let find_bar = popup_frame(row(), p)
            .key("canvas-find-bar")
            .px(space::PX_8)
            .py(space::PX_8)
            .gap(space::PX_8)
            .center_y()
            .radius(radius::CONTROL)
            .child(
                input_frame(p, "canvas-find-frame", InputSize::Panel, false, false)
                    .w(184.0)
                    .px(space::PX_8)
                    .gap(space::PX_6)
                    .center_y()
                    .child(icon(&SEARCH, 12.0).color(c.faint))
                    .child(
                        text_input(&s.canvas.find_query, sans(scale::CONTROL, weight::REGULAR))
                            .key("canvas-find-input")
                            .single_line()
                            .grow(1.0)
                            .min_w(0.0)
                            .color(c.strong)
                            .hint("Find on canvas…", c.faint)
                            .caret(c.accent, c.selection)
                            .on_edit(|s: &mut App| s.canvas_find_query_mut())
                            .on_input_change(|s: &mut App, tx: &mut Tx| {
                                s.canvas_find_refresh(true, Some(tx));
                            })
                            .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
                                if matches!(ev.key, Key::Escape) && ev.mods == Mods::default() {
                                    s.canvas_close_find(tx);
                                    return true;
                                }
                                if matches!(ev.key, Key::Enter) && !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.alt {
                                    s.canvas_find_step(if ev.mods.shift { -1 } else { 1 }, tx);
                                    return true;
                                }
                                false
                            }),
                    ),
            )
            .children((!count_str.is_empty()).then(|| {
                text(count_str)
                    .key("canvas-find-count")
                    .font(sans(scale::SMALL, weight::REGULAR).features(styles::INTER_FEATURES_TNUM))
                    .color(if hits_len == 0 { c.faint } else { c.dim })
            }))
            .child(
                IconButton::new(p, "canvas-find-prev", &CHEVRON_UP, "Previous match")
                    .size(IconButtonSize::Sm)
                    .disabled(hits_len == 0)
                    .on_press(|s: &mut App, tx: &mut Tx| s.canvas_find_step(-1, tx)),
            )
            .child(
                IconButton::new(p, "canvas-find-next", &CHEVRON_DOWN, "Next match")
                    .size(IconButtonSize::Sm)
                    .disabled(hits_len == 0)
                    .on_press(|s: &mut App, tx: &mut Tx| s.canvas_find_step(1, tx)),
            )
            .child(
                IconButton::close(p, "canvas-find-close", "Close find (Esc)")
                    .size(IconButtonSize::Sm)
                    .on_press(|s: &mut App, tx: &mut Tx| s.canvas_close_find(tx)),
            );
        stage = stage.child(
            el().pin(None, Some(space::FLOAT_EDGE), Some(space::FLOAT_EDGE), None)
                .paint_order(58)
                .child(find_bar),
        );
    }

    // Stage 5: Modal Peek overlay (`Space` on a selected note card) sits as a sibling of `stage`
    // so wheel events inside Peek scroll the live note directly without ever reaching `stage`.
    // Keep `canvas-stage-wrap` and `canvas-split` always mounted so opening Peek or Open-beside
    // never remounts `stage` or resets any card's scroll state.
    let stage_or_peek = el()
        .key("canvas-stage-wrap")
        .grow(1.0)
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .child(stage)
        .children(s.canvas.peek.as_ref().map(|pv| peek_overlay(v, pv, sw, sh)));

    // Stage 5: Open-beside side pane (`Ctrl+Enter` on a selected note card) docked cleanly beside
    // the canvas stage using the real live `ui::note_view::render` (`ViewId::Beside`).
    let beside_w = (sw * 0.42).clamp(340.0, 520.0);
    row()
        .key("canvas-split")
        .w_full()
        .h_full()
        .child(stage_or_peek)
        .children(s.canvas.beside.as_ref().map(|bv| beside_pane(v, bv, beside_w, sh)))
}

/// Modal Peek card (`Space`): renders the note's real live view at comfortable reading/editing
/// size inside the shared `dialog_frame`.
fn peek_overlay(v: V, pv: &crate::canvas_app::CanvasSideView, sw: f32, sh: f32) -> El {
    let p = v.p;
    let c = Roles::new(p);
    let pw = (sw - 64.0).clamp(360.0, 740.0);
    let ph = (sh - 64.0).clamp(280.0, 580.0);
    let body_h = (ph - 48.0).max(160.0);
    let mut spec = NoteViewSpec::peek(pv.file.clone(), pv.mode, pv.layout, [pw, body_h]);
    if pv.mode != Mode::Map
        && !matches!(pv.layout, Some(crate::note_view::ViewLayout::Board(crate::board::Layout::Dither | crate::board::Layout::Amoeba)))
        && let Some(tz) = v.s.view_slots.get(&crate::note_view::ViewId::Peek).and_then(|sl| sl.reader.text_zoom)
    {
        spec.size_override = Some((v.s.settings().size as f32 * tz).clamp(8.0, 48.0));
    }
    let live = super::note_view::render(v, &spec);
    let title = md::base(&pv.file).to_string();
    let rel_tab = pv.file.clone();

    let modes = [
        (Mode::Source, "Source", "canvas-peek-mode-source"),
        (Mode::Edit, "Edit", "canvas-peek-mode-edit"),
        (Mode::Preview, "Preview", "canvas-peek-mode-preview"),
        (Mode::Map, "Map", "canvas-peek-mode-map"),
        (Mode::Board, "Board", "canvas-peek-mode-board"),
    ];
    let mode_row = super::components::segmented_sm(
        p,
        "canvas-peek-modes",
        "View mode",
        modes
            .into_iter()
            .map(|(m, lbl, k)| {
                super::components::seg(
                    lbl,
                    pv.mode == m,
                    move |s: &mut App, tx: &mut Tx| s.canvas_set_peek_mode(m, tx),
                )
                .key(k)
            })
            .collect(),
    );

    let header = row()
        .key("canvas-peek-header")
        .w_full()
        .h(48.0)
        .px(space::PAD_CARD)
        .gap(space::PX_8)
        .center_y()
        .child(
            text(title)
                .font(medium(scale::CONTROL))
                .color(c.strong)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(mode_row)
        .child(
            IconButton::new(p, "canvas-peek-beside", &SIDEBAR_RIGHT, "Open beside")
                .size(IconButtonSize::Sm)
                .on_press(|s: &mut App, tx: &mut Tx| s.canvas_toggle_beside(tx)),
        )
        .child(
            IconButton::new(p, "canvas-peek-tab", &EXTERNAL, "Open in tab")
                .size(IconButtonSize::Sm)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    s.canvas.peek = None;
                    s.open_file(&rel_tab, None, tx);
                }),
        )
        .child(
            IconButton::close(p, "canvas-peek-close", "Close peek")
                .size(IconButtonSize::Sm)
                .on_press(|s: &mut App, tx: &mut Tx| s.canvas_close_peek(tx)),
        );

    let card = dialog_frame(p, "canvas-peek", Some(pw))
        .size(pw, ph)
        .clip_rounded(radius::DIALOG)
        .child(
            col()
                .w_full()
                .h_full()
                .child(header)
                .child(el().w_full().h(1.0).fill(c.hairline))
                .child(
                    el().key("canvas-peek-body")
                        .w_full()
                        .grow(1.0)
                        .shrink()
                        .min_h(0.0)
                        .clip_rounded(0.0)
                        .child(live),
                ),
        );

    let space_panning = matches!(v.s.canvas.drag, Some(CanvasDrag::Pan { .. }));
    let allow_space_pan = v.s.canvas.space_held && v.s.canvas.space_opened_peek;
    let scrim = Color::BLACK.alpha(if p.dark { 0.48 } else { 0.24 });
    let mut layer = el()
        .key("canvas-peek-layer")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .paint_order(80);
    if allow_space_pan || space_panning {
        layer = layer.on_drag(|s: &mut App, d: &mut Drag, tx: &mut Tx| {
            s.canvas_peek_space_drag(d, tx);
        });
    }
    let mut backdrop = el()
        .key("canvas-peek-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(scrim)
        .on_wheel(|_s: &mut App, _ev: WheelEvent, _tx: &mut Tx| true)
        .on_press(|s: &mut App, tx: &mut Tx| s.canvas_close_peek(tx));
    let mut card_host = card.on_press(|_s: &mut App| {});
    if allow_space_pan || space_panning {
        backdrop = backdrop.on_drag(|s: &mut App, d: &mut Drag, tx: &mut Tx| {
            s.canvas_peek_space_drag(d, tx);
        });
        card_host = card_host.on_drag(|s: &mut App, d: &mut Drag, tx: &mut Tx| {
            s.canvas_peek_space_drag(d, tx);
        });
    }
    if space_panning {
        backdrop = backdrop.opacity(0.0);
        card_host = card_host.opacity(0.0);
    }
    layer.child(backdrop).child(card_host)
}

/// Docked Open-beside split pane (`Ctrl+Enter`): renders the note's real live view beside the
/// canvas (`ViewId::Beside`).
fn beside_pane(v: V, bv: &crate::canvas_app::CanvasSideView, bw: f32, sh: f32) -> El {
    let p = v.p;
    let c = Roles::new(p);
    let body_h = (sh - 68.0).max(160.0);
    let mut spec = NoteViewSpec::beside(bv.file.clone(), bv.mode, bv.layout, [bw, body_h]);
    if bv.mode != Mode::Map
        && !matches!(bv.layout, Some(crate::note_view::ViewLayout::Board(crate::board::Layout::Dither | crate::board::Layout::Amoeba)))
        && let Some(tz) = v.s.view_slots.get(&crate::note_view::ViewId::Beside).and_then(|sl| sl.reader.text_zoom)
    {
        spec.size_override = Some((v.s.settings().size as f32 * tz).clamp(8.0, 48.0));
    }
    let live = super::note_view::render(v, &spec);
    let title = md::base(&bv.file).to_string();
    let rel_tab = bv.file.clone();

    let modes = [
        (Mode::Source, "Source", "canvas-beside-mode-source"),
        (Mode::Edit, "Edit", "canvas-beside-mode-edit"),
        (Mode::Preview, "Preview", "canvas-beside-mode-preview"),
        (Mode::Map, "Map", "canvas-beside-mode-map"),
        (Mode::Board, "Board", "canvas-beside-mode-board"),
    ];
    let mode_row = super::components::segmented_sm(
        p,
        "canvas-beside-modes",
        "View mode",
        modes
            .into_iter()
            .map(|(m, lbl, k)| {
                super::components::seg(
                    lbl,
                    bv.mode == m,
                    move |s: &mut App, tx: &mut Tx| s.canvas_set_beside_mode(m, tx),
                )
                .key(k)
            })
            .collect(),
    );

    let title_row = row()
        .w_full()
        .h(34.0)
        .px(space::PX_12)
        .gap(space::PX_6)
        .center_y()
        .child(
            text(title)
                .font(medium(scale::CONTROL))
                .color(c.strong)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(
            IconButton::new(p, "canvas-beside-tab", &EXTERNAL, "Open in tab")
                .size(IconButtonSize::Sm)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    s.open_file(&rel_tab, None, tx);
                }),
        )
        .child(
            IconButton::close(p, "canvas-beside-close", "Close side pane")
                .size(IconButtonSize::Sm)
                .on_press(|s: &mut App, tx: &mut Tx| s.canvas_close_beside(tx)),
        );

    let header = col()
        .key("canvas-beside-header")
        .w_full()
        .pb(space::PX_6)
        .gap(space::PX_2)
        .child(title_row)
        .child(el().w_full().px(space::PX_12).child(mode_row));

    row()
        .key("canvas-beside")
        .w(bw)
        .h_full()
        .fill(p.bg)
        .child(el().w(1.0).h_full().fill(c.hairline))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .h_full()
                .child(header)
                .child(el().w_full().h(1.0).fill(c.hairline))
                .child(
                    el().key("canvas-beside-body")
                        .w_full()
                        .grow(1.0)
                        .shrink()
                        .min_h(0.0)
                        .clip_rounded(0.0)
                        .child(live),
                ),
        )
}

/// Renders a `type: "group"` frame behind its members (`Threads.dc.html`).
fn group_el(v: V, node: &CanvasNode, doc: &canvas::CanvasDoc) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let id = node.id.clone();
    let nx = node.x as f32;
    let ny = node.y as f32;
    let folded = node.prop_bool("folded") == Some(true);
    let nw = (node.width as f32).max(120.0);
    let nh = if folded { 36.0 } else { (node.height as f32).max(80.0) };
    let selected = s.canvas.is_selected(&id);
    let active_scope = s.canvas.group_scope.last().map(String::as_str) == Some(id.as_str());
    let in_scope = in_group_scope(doc, &id, &s.canvas.group_scope);
    let style = CanvasNodeStyle::from_node_with_sketchy(node, s.settings().canvas_sketchy);
    let base_fill = if style.fill_color == CanvasFillColor::Surface {
        crate::roles::mix(p.bg, p.ink, if p.dark { 0.06 } else { 0.045 })
    } else if style.fill_color == CanvasFillColor::Transparent {
        Color::TRANSPARENT
    } else {
        canvas_fill_color(p, style.fill_color)
    };
    let fill = base_fill.alpha(if style.fill_color == CanvasFillColor::Transparent {
        0.0
    } else if active_scope || folded {
        0.9
    } else {
        0.72
    });
    let border_col = if selected || active_scope {
        c.accent
    } else {
        canvas_ink_color(p, style.text_color).unwrap_or(c.hairline)
    };
    let border_w = if selected || active_scope { 1.5 } else { 1.0 };
    let group_radius = if style.edges == CanvasEdges::Sharp { 0.0 } else { radius::DIALOG };
    let group_opacity = (if in_scope { 1.0 } else { 0.32 }) * (style.opacity as f32 / 100.0);

    let g_name = node.prop_str("name").unwrap_or("Group");
    let member_count = crate::canvas_app::group_descendants(doc, &id).len();
    let header = if let Some((eid, ed, _)) = &s.canvas.editing_group
        && eid == &id
    {
        text_input(ed, sans(scale::CONTROL, weight::SEMIBOLD))
            .key(format!("canvas-group-edit:{id}"))
            .single_line()
            .w(180.0)
            .color(c.strong)
            .caret(c.accent, c.selection)
            .on_edit(|s: &mut App| s.canvas_group_edit_mut())
            .on_input_change(|s: &mut App, _| s.canvas_sync_group_edit())
            .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
                if matches!(ev.key, Key::Enter | Key::Escape) && ev.mods == Mods::default() {
                    s.canvas_commit_group_edit();
                    s.keys_to_note(tx);
                    return true;
                }
                false
            })
            .on_focus_change(|s: &mut App, focused, _| {
                if !focused {
                    s.canvas_commit_group_edit();
                }
            })
    } else {
        let id_ren = id.clone();
        let id_np = id.clone();
        let id_ndrag = id.clone();
        let display = if folded {
            format!("{g_name} · {member_count}")
        } else {
            g_name.to_string()
        };
        text(display)
            .key(format!("canvas-group-name:{id}"))
            .font(sans(scale::CONTROL, weight::SEMIBOLD))
            .color(if active_scope { c.accent } else { c.dim })
            .on_press(move |s: &mut App, tx: &mut Tx| s.canvas_card_press(&id_np, tx.mods().shift, tx))
            .on_double_press(move |s: &mut App, tx: &mut Tx| s.canvas_start_group_edit(&id_ren, tx))
            .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.canvas_card_drag(&id_ndrag, d, tx))
    };

    let id_fold = id.clone();
    let fold_btn = IconButton::new(
        p,
        format!("canvas-group-fold:{id}"),
        if folded { &CHEVRON_RIGHT } else { &CHEVRON_DOWN },
        if folded { "Unfold group" } else { "Fold group" },
    )
    .size(IconButtonSize::Sm)
    .on_press(move |s: &mut App, _| s.canvas_toggle_group_fold(&id_fold));

    let id_press = id.clone();
    let id_dbl = id.clone();
    let id_drag = id.clone();
    let id_menu = id.clone();

    let mut frame = el()
        .key(format!("canvas-card:{id}"))
        .pin(Some(nx + WORLD_HALF), Some(ny + WORLD_HALF), None, None)
        .size(nw, nh)
        .radius(group_radius)
        .fill(fill)
        .border(border_w, border_col)
        .border_layout()
        .opacity(group_opacity)
        .paint_order(if folded { 12 } else { 4 })
        .on_secondary_press(move |s: &mut App, at, tx: &mut Tx| {
            s.canvas_open_card_menu(&id_menu, (at.x, at.y), tx);
        })
        .child(
            row()
                .pin(Some(space::PX_8), Some(space::PX_6), Some(space::PX_12), None)
                .gap(space::PX_4)
                .center_y()
                .child(fold_btn)
                .child(header),
        );

    if !active_scope {
        frame = frame
            .on_press(move |s: &mut App, tx: &mut Tx| s.canvas_card_press(&id_press, tx.mods().shift, tx))
            .on_double_press(move |s: &mut App, tx: &mut Tx| s.canvas_card_double_press(&id_dbl, tx))
            .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.canvas_card_drag(&id_drag, d, tx));
    }

    if selected && s.canvas.selected.len() == 1 && !active_scope {
        frame = attach_connection_dots(frame, p, &id, nw, nh, false);
    }
    frame
}

/// Attaches the four `ConnectionDot` handles (N/E/S/W) around a selected card or group.
fn attach_connection_dots(mut host: El, p: &crate::theme::Pal, id: &str, nw: f32, nh: f32, active: bool) -> El {
    let half = 6.0;
    let ports = [
        (PortSide::N, "n", Some(nw * 0.5 - half), Some(-half), None, None),
        (PortSide::E, "e", None, Some(nh * 0.5 - half), Some(-half), None),
        (PortSide::S, "s", Some(nw * 0.5 - half), None, None, Some(-half)),
        (PortSide::W, "w", Some(-half), Some(nh * 0.5 - half), None, None),
    ];
    for (side, tag, l, t, r, b) in ports {
        let id_d = id.to_string();
        let dot = ConnectionDot::new(p, format!("canvas-port-{id}-{tag}"), format!("Connect from {tag}"))
            .active(active)
            .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.canvas_port_drag(&id_d, side, d, tx))
            .el()
            .pin(l, t, r, b)
            .paint_order(32);
        host = host.child(dot);
    }
    host
}

/// Computes nearest port anchors `(from_pt, to_pt, ctrl1, ctrl2)` (delegates to shared
/// `canvas_app::route_edge_bezier` so rendering and hit-testing match identically).
fn route_bezier(a: &CanvasNode, b: &CanvasNode) -> ([f32; 2], [f32; 2], [f32; 2], [f32; 2]) {
    crate::canvas_app::route_edge_bezier(a, b)
}

/// Seeded deterministic PRNG for Excalidraw / RoughJS-faithful hand-drawn geometry.
struct RoughRng(u64);

impl RoughRng {
    fn new(seed: u64) -> Self {
        Self(seed ^ 0x9e37_79b9_7f4a_7c15)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform float in `[0.0, 1.0)`.
    fn next_01(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1u32 << 24) as f32)
    }

    /// Uniform float in `[-amp, +amp]`.
    fn offset_sym(&mut self, amp: f32) -> f32 {
        (self.next_01() * 2.0 - 1.0) * amp
    }
}

fn sample_cubic(p0: [f32; 2], c0: [f32; 2], c1: [f32; 2], p1: [f32; 2], steps: usize) -> Vec<[f32; 2]> {
    let mut out = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let u = 1.0 - t;
        let x = u * u * u * p0[0] + 3.0 * u * u * t * c0[0] + 3.0 * u * t * t * c1[0] + t * t * t * p1[0];
        let y = u * u * u * p0[1] + 3.0 * u * u * t * c0[1] + 3.0 * u * t * t * c1[1] + t * t * t * p1[1];
        out.push([x, y]);
    }
    out
}

/// Converts a sequence of control points into a smooth Catmull-Rom spline polyline (RoughJS curve).
fn catmull_rom_polyline(pts: &[[f32; 2]], substeps: usize) -> Vec<[f32; 2]> {
    if pts.len() < 4 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity((pts.len() - 3) * substeps + 1);
    for i in 1..(pts.len() - 2) {
        let p0 = pts[i - 1];
        let p1 = pts[i];
        let p2 = pts[i + 1];
        let p3 = pts[i + 2];
        let c0 = [p1[0] + (p2[0] - p0[0]) / 6.0, p1[1] + (p2[1] - p0[1]) / 6.0];
        let c1 = [p2[0] - (p3[0] - p1[0]) / 6.0, p2[1] - (p3[1] - p1[1]) / 6.0];
        let seg = sample_cubic(p1, c0, c1, p2, substeps);
        if !out.is_empty() {
            out.extend_from_slice(&seg[1..]);
        } else {
            out.extend_from_slice(&seg);
        }
    }
    out
}

/// RoughJS `_doubleLine`: draws an Excalidraw-faithful hand-drawn straight segment as two
/// slightly bowed, independently jittered cubic Bézier strokes.
#[allow(clippy::too_many_arguments)]
fn rough_line(
    mut s: Shape,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    width: f32,
    col: Color,
    roughness: f32,
    rng: &mut RoughRng,
) -> Shape {
    let len = (x2 - x1).hypot(y2 - y1);
    if len < 0.5 {
        return s;
    }
    let gain = if len < 200.0 {
        1.0
    } else if len > 500.0 {
        0.4
    } else {
        -0.001_666_8 * len + 1.233_334
    };
    let mut max_off = (2.0 * roughness * gain).min(len / 8.0);
    if max_off < 0.35 {
        max_off = 0.35;
    }
    let bowing = 1.15 * roughness;

    let mut pass = |s: Shape, overlay: bool, w: f32, c: Color| -> Shape {
        let off = if overlay { max_off * 0.65 } else { max_off };
        let diverge = 0.2 + rng.next_01() * 0.2;
        let mid_dx = rng.offset_sym(bowing * max_off * (y2 - y1) / 200.0);
        let mid_dy = rng.offset_sym(bowing * max_off * (x1 - x2) / 200.0);
        let p0 = [x1 + rng.offset_sym(off), y1 + rng.offset_sym(off)];
        let p1 = [x2 + rng.offset_sym(off), y2 + rng.offset_sym(off)];
        let c0 = [
            mid_dx + x1 + (x2 - x1) * diverge + rng.offset_sym(off),
            mid_dy + y1 + (y2 - y1) * diverge + rng.offset_sym(off),
        ];
        let c1 = [
            mid_dx + x1 + 2.0 * (x2 - x1) * diverge + rng.offset_sym(off),
            mid_dy + y1 + 2.0 * (y2 - y1) * diverge + rng.offset_sym(off),
        ];
        let steps = ((len / 14.0).round() as usize).clamp(8, 22);
        stroke_segments(s, &sample_cubic(p0, c0, c1, p1, steps), w, c)
    };

    s = pass(s, false, width, col);
    s = pass(s, true, (width * 0.88).max(1.0), col);
    s
}

/// Emits one 2-point analytical `KIND_SEGMENT` capsule per polyline edge so strokes always use
/// Rune's exact SDF segment renderer (zero triangulation, zero sliver-triangle artifacts even
/// under `< 100%` opacity or translucent colors).
fn stroke_segments(mut s: Shape, pts: &[[f32; 2]], width: f32, col: Color) -> Shape {
    for w in pts.windows(2) {
        if (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]) > 1e-4 {
            s = s.stroke(vec![w[0], w[1]], width, col);
        }
    }
    s
}

/// Builds a closed rounded-rectangle polyline (`pts.first() == pts.last()`).
fn rounded_rect_pts(x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> Vec<[f32; 2]> {
    let w = (x1 - x0).max(1.0);
    let h = (y1 - y0).max(1.0);
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    if r < 1.0 {
        return vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]];
    }
    const ARC: usize = 6;
    let corners = [
        (x1 - r, y0 + r, -std::f32::consts::FRAC_PI_2, 0.0),
        (x1 - r, y1 - r, 0.0, std::f32::consts::FRAC_PI_2),
        (x0 + r, y1 - r, std::f32::consts::FRAC_PI_2, std::f32::consts::PI),
        (x0 + r, y0 + r, std::f32::consts::PI, 1.5 * std::f32::consts::PI),
    ];
    let mut pts = Vec::with_capacity(corners.len() * (ARC + 1) + 1);
    for (cx, cy, a0, a1) in corners {
        for i in 0..=ARC {
            let a = a0 + (a1 - a0) * (i as f32 / ARC as f32);
            pts.push([cx + r * a.cos(), cy + r * a.sin()]);
        }
    }
    if let Some(&first) = pts.first() {
        pts.push(first);
    }
    pts
}

/// Strokes `pts` honoring Excalidraw `Solid`, `Dashed`, or `Dotted` stroke style.
fn stroke_styled_polyline(
    mut s: Shape,
    pts: Vec<[f32; 2]>,
    width: f32,
    col: Color,
    stroke_style: CanvasStrokeStyle,
) -> Shape {
    if pts.len() < 2 {
        return s;
    }
    if stroke_style == CanvasStrokeStyle::Solid {
        return stroke_segments(s, &pts, width, col);
    }
    let (dash_len, gap_len) = match stroke_style {
        CanvasStrokeStyle::Dashed => ((width * 4.5).max(8.0), (width * 3.0).max(5.5)),
        CanvasStrokeStyle::Dotted => ((width * 1.1).max(1.8), (width * 2.8).max(5.5)),
        CanvasStrokeStyle::Solid => unreachable!(),
    };
    let mut cur_dash = Vec::new();
    let mut drawing = true;
    let mut rem = dash_len;
    let mut prev = pts[0];
    cur_dash.push(prev);
    for &next in &pts[1..] {
        let mut p0 = prev;
        let dx = next[0] - p0[0];
        let dy = next[1] - p0[1];
        let mut seg_len = dx.hypot(dy);
        if seg_len < 1e-4 {
            continue;
        }
        let ux = dx / seg_len;
        let uy = dy / seg_len;
        while seg_len > 1e-4 {
            let take = seg_len.min(rem);
            let p1 = [p0[0] + ux * take, p0[1] + uy * take];
            if drawing {
                if cur_dash.is_empty() {
                    cur_dash.push(p0);
                }
                cur_dash.push(p1);
            }
            p0 = p1;
            seg_len -= take;
            rem -= take;
            if rem <= 1e-4 {
                if drawing && cur_dash.len() >= 2 {
                    let seg = std::mem::take(&mut cur_dash);
                    s = stroke_segments(s, &seg, width, col);
                } else {
                    cur_dash.clear();
                }
                drawing = !drawing;
                rem = if drawing { dash_len } else { gap_len };
                if drawing {
                    cur_dash.push(p0);
                }
            }
        }
        prev = next;
    }
    if drawing && cur_dash.len() >= 2 {
        s = stroke_segments(s, &cur_dash, width, col);
    }
    s
}

/// Excalidraw-faithful hand-drawn rounded rectangle: two independent continuous sketch passes
/// with gently bowed straight sides, organic rounded corners, and slight pen-lift overlap.
#[allow(clippy::too_many_arguments)]
fn rough_rounded_rect(
    mut s: Shape,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    r: f32,
    width: f32,
    col: Color,
    rough_factor: f32,
    stroke_style: CanvasStrokeStyle,
    rng: &mut RoughRng,
) -> Shape {
    let w = (x1 - x0).max(1.0);
    let h = (y1 - y0).max(1.0);
    let r = r.min(w * 0.45).min(h * 0.45).max(0.0);
    let max_off = (2.1f32 * rough_factor).min(w.min(h) * 0.14).max(0.45);
    let k = 0.552_284_8f32; // cubic circle approximation for 90° corner arcs

    let mut draw_pass = |s: Shape, scale: f32, stroke_w: f32, stroke_col: Color| -> Shape {
        let off = max_off * scale;
        let j = |rng: &mut RoughRng, a: f32| rng.offset_sym(a);
        let lx0 = x0 + j(rng, off * 0.75);
        let ly0 = y0 + j(rng, off * 0.75);
        let lx1 = x1 + j(rng, off * 0.75);
        let ly1 = y1 + j(rng, off * 0.75);
        let rr = (r + j(rng, off * 0.5)).max(0.0).min((lx1 - lx0).abs() * 0.45).min((ly1 - ly0).abs() * 0.45);

        let t_l = [lx0 + rr + j(rng, off * 0.4), ly0 + j(rng, off * 0.6)];
        let t_r = [lx1 - rr + j(rng, off * 0.4), ly0 + j(rng, off * 0.6)];
        let r_t = [lx1 + j(rng, off * 0.6), ly0 + rr + j(rng, off * 0.4)];
        let r_b = [lx1 + j(rng, off * 0.6), ly1 - rr + j(rng, off * 0.4)];
        let b_r = [lx1 - rr + j(rng, off * 0.4), ly1 + j(rng, off * 0.6)];
        let b_l = [lx0 + rr + j(rng, off * 0.4), ly1 + j(rng, off * 0.6)];
        let l_b = [lx0 + j(rng, off * 0.6), ly1 - rr + j(rng, off * 0.4)];
        let l_t = [lx0 + j(rng, off * 0.6), ly0 + rr + j(rng, off * 0.4)];

        let mut poly: Vec<[f32; 2]> = Vec::with_capacity(96);
        let push_cubic = |poly: &mut Vec<[f32; 2]>, p0: [f32; 2], c0: [f32; 2], c1: [f32; 2], p1: [f32; 2], n: usize| {
            let seg = sample_cubic(p0, c0, c1, p1, n);
            if !poly.is_empty() {
                poly.extend_from_slice(&seg[1..]);
            } else {
                poly.extend_from_slice(&seg);
            }
        };
        let push_bow_side = |poly: &mut Vec<[f32; 2]>, a: [f32; 2], b: [f32; 2], rng: &mut RoughRng| {
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            let l = dx.hypot(dy).max(1.0);
            let nx = -dy / l;
            let ny = dx / l;
            let bow = rng.offset_sym(off * 0.95);
            let d1 = 0.28 + rng.next_01() * 0.14;
            let d2 = 0.58 + rng.next_01() * 0.14;
            let c0 = [a[0] + dx * d1 + nx * bow + j(rng, off * 0.4), a[1] + dy * d1 + ny * bow + j(rng, off * 0.4)];
            let c1 = [a[0] + dx * d2 + nx * bow + j(rng, off * 0.4), a[1] + dy * d2 + ny * bow + j(rng, off * 0.4)];
            push_cubic(poly, a, c0, c1, b, 10);
        };

        push_bow_side(&mut poly, t_l, t_r, rng);
        push_cubic(&mut poly, t_r, [t_r[0] + rr * k, t_r[1]], [r_t[0], r_t[1] - rr * k], r_t, 6);
        push_bow_side(&mut poly, r_t, r_b, rng);
        push_cubic(&mut poly, r_b, [r_b[0], r_b[1] + rr * k], [b_r[0] + rr * k, b_r[1]], b_r, 6);
        push_bow_side(&mut poly, b_r, b_l, rng);
        push_cubic(&mut poly, b_l, [b_l[0] - rr * k, b_l[1]], [l_b[0], l_b[1] + rr * k], l_b, 6);
        push_bow_side(&mut poly, l_b, l_t, rng);
        let t_end = [t_l[0] + rr * 0.22 + j(rng, off * 0.5), t_l[1] + j(rng, off * 0.6)];
        push_cubic(&mut poly, l_t, [l_t[0], l_t[1] - rr * k], [t_l[0] - rr * k, t_l[1]], t_end, 7);

        stroke_styled_polyline(s, poly, stroke_w, stroke_col, stroke_style)
    };

    s = draw_pass(s, 1.0, width, col);
    if stroke_style == CanvasStrokeStyle::Solid {
        s = draw_pass(s, 0.82, (width * 0.86).max(1.0), col);
    }
    s
}

/// RoughJS `_computeEllipsePoints`: two overlapping Catmull-Rom sketched oval passes with
/// subtle radius jitter and start/end overlap — Excalidraw's signature hand-drawn ellipse.
#[allow(clippy::too_many_arguments)]
fn rough_ellipse(
    mut s: Shape,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    width: f32,
    col: Color,
    rough_factor: f32,
    stroke_style: CanvasStrokeStyle,
    rng: &mut RoughRng,
) -> Shape {
    const STEPS: usize = 10;
    let inc = std::f32::consts::TAU / STEPS as f32;
    let max_off = (2.1f32 * rough_factor).min(rx.min(ry) * 0.18).max(0.5);

    let mut draw_pass = |s: Shape, rx_scale: f32, off_scale: f32, overlap_rad: f32, w: f32, c: Color| -> Shape {
        let rx_p = rx * rx_scale + rng.offset_sym(rx * 0.032 * rough_factor);
        let ry_p = ry * rx_scale + rng.offset_sym(ry * 0.032 * rough_factor);
        let cx_p = cx + rng.offset_sym(max_off * 0.45);
        let cy_p = cy + rng.offset_sym(max_off * 0.45);
        let off = max_off * off_scale;
        let rad0 = rng.offset_sym(0.5) - std::f32::consts::FRAC_PI_2;
        let mut ctrl = Vec::with_capacity(STEPS + 4);
        let pt_at = |a: f32, rng: &mut RoughRng| -> [f32; 2] {
            [
                cx_p + rx_p * a.cos() + rng.offset_sym(off),
                cy_p + ry_p * a.sin() + rng.offset_sym(off),
            ]
        };
        ctrl.push(pt_at(rad0 - inc, rng));
        for i in 0..=STEPS {
            ctrl.push(pt_at(rad0 + (i as f32) * inc, rng));
        }
        ctrl.push(pt_at(rad0 + std::f32::consts::TAU + overlap_rad, rng));
        ctrl.push(pt_at(rad0 + std::f32::consts::TAU + overlap_rad + inc * 0.6, rng));
        let poly = catmull_rom_polyline(&ctrl, 6);
        stroke_styled_polyline(s, poly, w, c, stroke_style)
    };

    s = draw_pass(s, 1.0, 0.85, 0.28, width, col);
    if stroke_style == CanvasStrokeStyle::Solid {
        s = draw_pass(s, 0.99, 1.05, 0.42, (width * 0.86).max(1.0), col);
    }
    s
}

/// Excalidraw-faithful diagonal hachure fill at `angle_deg` clipped against convex polygon `poly`.
fn rough_hachure_fill_angle(
    mut s: Shape,
    poly: &[[f32; 2]],
    col: Color,
    spacing: f32,
    angle_deg: f32,
    rng: &mut RoughRng,
) -> Shape {
    if poly.len() < 3 {
        return s;
    }
    let angle = angle_deg.to_radians();
    let (ca, sa) = (angle.cos(), angle.sin());
    let rot: Vec<[f32; 2]> = poly
        .iter()
        .map(|p| [p[0] * ca - p[1] * sa, p[0] * sa + p[1] * ca])
        .collect();
    let (mut min_y, mut max_y) = (f32::MAX, f32::MIN);
    for p in &rot {
        min_y = min_y.min(p[1]);
        max_y = max_y.max(p[1]);
    }
    let gap = spacing.max(6.0);
    let mut y = min_y + gap * 0.6;
    let n = rot.len();
    while y < max_y - gap * 0.3 {
        let mut xs: Vec<f32> = Vec::with_capacity(4);
        for i in 0..n {
            let a = rot[i];
            let b = rot[(i + 1) % n];
            if (a[1] <= y && b[1] > y) || (b[1] <= y && a[1] > y) {
                let t = (y - a[1]) / (b[1] - a[1]);
                xs.push(a[0] + t * (b[0] - a[0]));
            }
        }
        xs.sort_by(|a, b| a.total_cmp(b));
        for pair in xs.as_chunks::<2>().0 {
            let x0 = pair[0] + 2.5;
            let x1 = pair[1] - 2.5;
            if x1 - x0 > 4.0 {
                let ax = x0 * ca + y * sa;
                let ay = -x0 * sa + y * ca;
                let bx = x1 * ca + y * sa;
                let by = -x1 * sa + y * ca;
                let p0 = [ax + rng.offset_sym(0.8), ay + rng.offset_sym(0.8)];
                let p1 = [bx + rng.offset_sym(0.8), by + rng.offset_sym(0.8)];
                s = s.stroke(vec![p0, p1], 1.25, col);
            }
        }
        y += gap;
    }
    s
}

/// Applies `CanvasFillStyle` (`Solid`, `Hachure`, or `CrossHatch`) to convex polygon `poly`.
fn push_shape_fill(
    mut s: Shape,
    poly: &[[f32; 2]],
    fill_col: Color,
    stroke_col: Color,
    fill_style: CanvasFillStyle,
    rng: &mut RoughRng,
) -> Shape {
    if poly.len() < 3 {
        return s;
    }
    match fill_style {
        CanvasFillStyle::Solid => s.fill(poly.to_vec(), fill_col),
        CanvasFillStyle::Hachure => {
            s = s.fill(poly.to_vec(), fill_col.alpha(0.35));
            rough_hachure_fill_angle(s, poly, stroke_col.alpha(0.28), 9.0, -41.0, rng)
        }
        CanvasFillStyle::CrossHatch => {
            s = s.fill(poly.to_vec(), fill_col.alpha(0.28));
            s = rough_hachure_fill_angle(s, poly, stroke_col.alpha(0.26), 10.0, -41.0, rng);
            rough_hachure_fill_angle(s, poly, stroke_col.alpha(0.22), 10.0, 49.0, rng)
        }
    }
}

fn id_seed(id: &str) -> u64 {
    id.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// Draws an arrowhead (`None`, `Arrow`, `Dot`, or `Bar`) at `tip` pointing along unit vector `(ux, uy)`.
#[allow(clippy::too_many_arguments)]
fn push_arrowhead(
    mut shape: Shape,
    tip: [f32; 2],
    ux: f32,
    uy: f32,
    head: CanvasArrowhead,
    width: f32,
    col: Color,
    rough_factor: f32,
    rng: &mut RoughRng,
) -> Shape {
    match head {
        CanvasArrowhead::None => shape,
        CanvasArrowhead::Arrow => {
            let len = if rough_factor > 0.0 { 11.0 } else { 8.5 };
            let wing = if rough_factor > 0.0 { 6.0 } else { 4.6 };
            let left = [tip[0] - ux * len - uy * wing, tip[1] - uy * len + ux * wing];
            let right = [tip[0] - ux * len + uy * wing, tip[1] - uy * len - ux * wing];
            if rough_factor > 0.0 {
                shape = rough_line(shape, left[0], left[1], tip[0], tip[1], width, col, 0.85 * rough_factor, rng);
                rough_line(shape, right[0], right[1], tip[0], tip[1], width, col, 0.85 * rough_factor, rng)
            } else {
                shape.stroke(vec![left, tip, right], width, col)
            }
        }
        CanvasArrowhead::Dot => {
            let r = (width * 2.2).max(4.0);
            shape.rounded_rect([tip[0] - r, tip[1] - r, r * 2.0, r * 2.0], r, col)
        }
        CanvasArrowhead::Bar => {
            let wing = (width * 3.2).max(6.5);
            let a = [tip[0] - uy * wing, tip[1] + ux * wing];
            let b = [tip[0] + uy * wing, tip[1] - ux * wing];
            shape.stroke(vec![a, b], width, col)
        }
    }
}

/// Draws an edge arrow supporting Excalidraw arrow types (`Sharp`, `Curved`, `Elbow`),
/// stroke styles (`Solid`, `Dashed`, `Dotted`), sloppiness (`Architect`/`Artist`/`Cartoonist`),
/// and configurable start/end arrowheads.
#[allow(clippy::too_many_arguments)]
fn push_edge_arrow_styled(
    mut shape: Shape,
    p0: [f32; 2],
    c0: [f32; 2],
    c1: [f32; 2],
    p1: [f32; 2],
    width: f32,
    col: Color,
    style: CanvasEdgeStyle,
    seed: u64,
) -> (Shape, [f32; 2]) {
    let wp0 = [p0[0] + WORLD_HALF, p0[1] + WORLD_HALF];
    let wc0 = [c0[0] + WORLD_HALF, c0[1] + WORLD_HALF];
    let wc1 = [c1[0] + WORLD_HALF, c1[1] + WORLD_HALF];
    let wp1 = [p1[0] + WORLD_HALF, p1[1] + WORLD_HALF];
    let rough_factor = style.roughness.factor();
    let mut rng = RoughRng::new(seed);

    let (pts, mid, start_dir, end_dir) = match style.arrow_type {
        CanvasArrowType::Sharp => {
            let m = [(p0[0] + p1[0]) * 0.5, (p0[1] + p1[1]) * 0.5];
            let dx = p1[0] - p0[0];
            let dy = p1[1] - p0[1];
            let l = dx.hypot(dy).max(1e-3);
            (vec![wp0, wp1], m, [-dx / l, -dy / l], [dx / l, dy / l])
        }
        CanvasArrowType::Elbow => {
            let mx = (wp0[0] + wp1[0]) * 0.5;
            let my = (wp0[1] + wp1[1]) * 0.5;
            let horiz = (wp1[0] - wp0[0]).abs() >= (wp1[1] - wp0[1]).abs();
            let pts = if horiz {
                vec![wp0, [mx, wp0[1]], [mx, wp1[1]], wp1]
            } else {
                vec![wp0, [wp0[0], my], [wp1[0], my], wp1]
            };
            let m = [(p0[0] + p1[0]) * 0.5, (p0[1] + p1[1]) * 0.5];
            let sdx = pts[0][0] - pts[1][0];
            let sdy = pts[0][1] - pts[1][1];
            let sl = sdx.hypot(sdy).max(1e-3);
            let edx = pts[3][0] - pts[2][0];
            let edy = pts[3][1] - pts[2][1];
            let el = edx.hypot(edy).max(1e-3);
            (pts, m, [sdx / sl, sdy / sl], [edx / el, edy / el])
        }
        CanvasArrowType::Curved => {
            let m = [
                0.125 * p0[0] + 0.375 * c0[0] + 0.375 * c1[0] + 0.125 * p1[0],
                0.125 * p0[1] + 0.375 * c0[1] + 0.375 * c1[1] + 0.125 * p1[1],
            ];
            let stx = p0[0] - c0[0];
            let sty = p0[1] - c0[1];
            let sl = stx.hypot(sty).max(1e-3);
            let etx = p1[0] - c1[0];
            let ety = p1[1] - c1[1];
            let el = etx.hypot(ety).max(1e-3);
            (sample_cubic(wp0, wc0, wc1, wp1, 22), m, [stx / sl, sty / sl], [etx / el, ety / el])
        }
    };

    if rough_factor > 0.0 && style.arrow_type == CanvasArrowType::Curved {
        let j = |rng: &mut RoughRng, a: f32| [rng.offset_sym(a * rough_factor), rng.offset_sym(a * rough_factor)];
        let add = |a: [f32; 2], b: [f32; 2]| [a[0] + b[0], a[1] + b[1]];
        let pass1 = sample_cubic(
            add(wp0, j(&mut rng, 1.2)),
            add(wc0, j(&mut rng, 2.4)),
            add(wc1, j(&mut rng, 2.4)),
            add(wp1, j(&mut rng, 1.2)),
            22,
        );
        shape = stroke_styled_polyline(shape, pass1, width, col, style.stroke_style);
        if style.stroke_style == CanvasStrokeStyle::Solid {
            let pass2 = sample_cubic(
                add(wp0, j(&mut rng, 1.5)),
                add(wc0, j(&mut rng, 3.0)),
                add(wc1, j(&mut rng, 3.0)),
                add(wp1, j(&mut rng, 1.5)),
                22,
            );
            shape = stroke_segments(shape, &pass2, (width * 0.86).max(1.0), col);
        }
    } else if rough_factor > 0.0 && style.stroke_style == CanvasStrokeStyle::Solid {
        for seg in pts.windows(2) {
            shape = rough_line(shape, seg[0][0], seg[0][1], seg[1][0], seg[1][1], width, col, rough_factor, &mut rng);
        }
    } else {
        shape = stroke_styled_polyline(shape, pts, width, col, style.stroke_style);
    }

    shape = push_arrowhead(shape, wp0, start_dir[0], start_dir[1], style.start_head, width, col, rough_factor, &mut rng);
    shape = push_arrowhead(shape, wp1, end_dir[0], end_dir[1], style.end_head, width, col, rough_factor, &mut rng);
    (shape, mid)
}

fn push_bezier_arrow(shape: Shape, p0: [f32; 2], c0: [f32; 2], c1: [f32; 2], p1: [f32; 2], width: f32, col: Color) -> (Shape, [f32; 2]) {
    let def = CanvasEdgeStyle {
        color: CanvasInkColor::Default,
        stroke_width: CanvasStrokeWidth::Thin,
        stroke_style: CanvasStrokeStyle::Solid,
        roughness: CanvasRoughness::Architect,
        arrow_type: CanvasArrowType::Curved,
        start_head: CanvasArrowhead::None,
        end_head: CanvasArrowhead::Arrow,
        opacity: 100,
    };
    push_edge_arrow_styled(shape, p0, c0, c1, p1, width, col, def, 0)
}

/// Draws a subtle dashed cubic bezier curve (used for Stage 6 lifted-block trails home).
fn push_dashed_bezier(
    mut s: Shape,
    p0: [f32; 2],
    c0: [f32; 2],
    c1: [f32; 2],
    p1: [f32; 2],
    width: f32,
    col: Color,
) -> Shape {
    const STEPS: usize = 36;
    let mut pts = Vec::with_capacity(STEPS + 1);
    for i in 0..=STEPS {
        let t = i as f32 / STEPS as f32;
        let u = 1.0 - t;
        let x = u * u * u * p0[0] + 3.0 * u * u * t * c0[0] + 3.0 * u * t * t * c1[0] + t * t * t * p1[0];
        let y = u * u * u * p0[1] + 3.0 * u * u * t * c0[1] + 3.0 * u * t * t * c1[1] + t * t * t * p1[1];
        pts.push([x + WORLD_HALF, y + WORLD_HALF]);
    }
    let mut i = 0usize;
    while i + 1 < pts.len() {
        let end = (i + 2).min(pts.len() - 1);
        s = s.stroke(pts[i..=end].to_vec(), width, col);
        i += 4;
    }
    s
}

/// Builds the vector `Shape` for all visible canvas lines (auto wikilinks + user edges + trails home
/// + live drag) plus interactive label/midpoint pills for user-drawn edges. Every arrow attaches
///   directly to the card's cardinal `ConnectionDot` ports (`route_bezier`), so scrolling or zooming
///   inside a card never shifts its connectivity arrows.
fn color_bits(col: Color) -> [u32; 4] {
    [col.r.to_bits(), col.g.to_bits(), col.b.to_bits(), col.a.to_bits()]
}

/// Shared visual/theme/settings version hash computed once per `canvas::view` pass for `rune::memo`.
fn canvas_base_visual_hash(v: V) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let p = v.p;
    let st = v.s.settings();
    p.dark.hash(&mut h);
    color_bits(p.bg).hash(&mut h);
    color_bits(p.ink).hash(&mut h);
    color_bits(p.acc).hash(&mut h);
    color_bits(p.line).hash(&mut h);
    color_bits(p.soft).hash(&mut h);
    st.theme.hash(&mut h);
    st.font.hash(&mut h);
    st.preview_font.hash(&mut h);
    st.code_font.hash(&mut h);
    st.panel_font.hash(&mut h);
    st.size.hash(&mut h);
    (st.line_height as u8).hash(&mut h);
    st.width.hash(&mut h);
    st.inline_code_marks.hash(&mut h);
    st.outline_blur.hash(&mut h);
    st.canvas_sketchy.hash(&mut h);
    v.s.images.epoch.get().hash(&mut h);
    v.s.vault.as_ref().map(|vt| &vt.path).hash(&mut h);
    crate::theme::scale().to_bits().hash(&mut h);
    h.finish()
}

fn hash_node_style(style: &CanvasNodeStyle, h: &mut std::collections::hash_map::DefaultHasher) {
    use std::hash::Hash;
    (style.font as u8).hash(h);
    style.font_explicit.hash(h);
    (style.font_size as u8).hash(h);
    style.font_size_px.to_bits().hash(h);
    style.size_explicit.hash(h);
    (style.text_color as u8).hash(h);
    (style.fill_color as u8).hash(h);
    (style.fill_style as u8).hash(h);
    (style.stroke_width as u8).hash(h);
    (style.stroke_style as u8).hash(h);
    (style.roughness as u8).hash(h);
    style.roughness_explicit.hash(h);
    (style.edges as u8).hash(h);
    (style.text_align as u8).hash(h);
    style.opacity.hash(h);
    style.framed.hash(h);
}

fn hash_card_slot_state(
    s: &App,
    card_id: &str,
    rel: &str,
    mode: Mode,
    h: &mut std::collections::hash_map::DefaultHasher,
) {
    use std::hash::Hash;
    let Some(slot) = s.view_slots.get(&crate::note_view::ViewId::Card(card_id.to_string())) else {
        0u8.hash(h);
        return;
    };
    1u8.hash(h);
    match mode {
        Mode::Map => {
            let sz = slot.map.bounds.get().size();
            sz[0].to_bits().hash(h);
            sz[1].to_bits().hash(h);
            slot.map.inline.is_some().hash(h);
            slot.map.node_drag.is_some().hash(h);
            slot.map.viewport.is_gliding().hash(h);
            if let Some(mv) = slot.map.views.get(rel) {
                1u8.hash(h);
                mv.placed.hash(h);
                mv.fold_ver.hash(h);
                mv.selected.hash(h);
                mv.branch_only.hash(h);
                mv.multi_sel.len().hash(h);
                mv.pan[0].to_bits().hash(h);
                mv.pan[1].to_bits().hash(h);
                mv.zoom.to_bits().hash(h);
            } else {
                0u8.hash(h);
            }
        }
        Mode::Board => {
            let bl = slot.board.layout.borrow();
            bl.view[2].to_bits().hash(h);
            bl.view[3].to_bits().hash(h);
            bl.radial_scale.to_bits().hash(h);
            (!matches!(slot.board.hold, crate::board_drag::Hold::None)).hash(h);
            slot.board.expanded.get(rel).map_or(0usize, |m| m.len()).hash(h);
            slot.board.folded_cols.get(rel).map_or(0usize, |m| m.len()).hash(h);
            slot.board.fold_glide.is_some().hash(h);
            slot.board.header_expanded.contains(rel).hash(h);
            slot.board.hide_done.contains(rel).hash(h);
            slot.board.tag_filter.get(rel).hash(h);
            slot.board.hidden_tags.get(rel).map_or(0usize, |m| m.len()).hash(h);
            slot.board.hide_untagged.contains(rel).hash(h);
            slot.board.swimlanes.contains(rel).hash(h);
            slot.board.folded_lanes.get(rel).map_or(0usize, |m| m.len()).hash(h);
            slot.board.multi_sel.len().hash(h);
            slot.board.new_column.is_some().hash(h);
            slot.board.composer.is_some().hash(h);
            slot.board.inline_undo.is_some().hash(h);
            slot.board.radial_legend_expanded.contains(rel).hash(h);
            if let Some(rc) = slot.board.radial_cam.get(rel) {
                1u8.hash(h);
                rc.pan[0].to_bits().hash(h);
                rc.pan[1].to_bits().hash(h);
                rc.zoom.to_bits().hash(h);
            } else {
                0u8.hash(h);
            }
        }
        Mode::Preview | Mode::Edit | Mode::Source => {
            slot.reader.text_zoom.map(f32::to_bits).hash(h);
            slot.reader.wide.hash(h);
            slot.reader.copied.is_some().hash(h);
            slot.wysiwym.active.is_some().hash(h);
        }
    }
}

fn build_edges_layer(
    v: V,
    doc: &canvas::CanvasDoc,
    folded_hidden: &std::collections::HashSet<String>,
    node_map: &std::collections::HashMap<&str, &CanvasNode>,
    base_hash: u64,
    lines_key: &'static str,
) -> (El, Vec<El>) {
    use std::hash::{Hash, Hasher};
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let mut labels = Vec::new();
    let sketchy = s.settings().canvas_sketchy;
    let reconnecting = match &s.canvas.drag {
        Some(CanvasDrag::ReconnectEdge { edge_id, end, anchor_world, cur_world, .. }) => {
            Some((edge_id.as_str(), *end, *anchor_world, *cur_world))
        }
        _ => None,
    };
    let has_live_rubber_band = matches!(
        &s.canvas.drag,
        Some(CanvasDrag::Connect { .. } | CanvasDrag::ReconnectEdge { .. })
    );

    // Build interactive edge labels & reconnect handles cheaply using stack-only `route_bezier`.
    if s.canvas.show.drawn_lines {
        for edge in &doc.edges {
            if folded_hidden.contains(&edge.from) || folded_hidden.contains(&edge.to) {
                continue;
            }
            let (Some(&a), Some(&b)) = (node_map.get(edge.from.as_str()), node_map.get(edge.to.as_str())) else {
                continue;
            };
            let is_sel = s.canvas.selected_edge.as_deref() == Some(edge.id.as_str());
            let recon_this = reconnecting.filter(|(id, _, _, _)| *id == edge.id.as_str());
            let (p0, p1) = if let Some((_, end, anchor_world, cur_world)) = recon_this {
                match end {
                    crate::canvas_app::EdgeEnd::From => (cur_world, anchor_world),
                    crate::canvas_app::EdgeEnd::To => (anchor_world, cur_world),
                }
            } else {
                let (p0, p1, c0, c1) = route_bezier(a, b);
                let estyle = CanvasEdgeStyle::from_edge(edge, sketchy);
                let mid = match estyle.arrow_type {
                    CanvasArrowType::Sharp | CanvasArrowType::Elbow => {
                        [(p0[0] + p1[0]) * 0.5, (p0[1] + p1[1]) * 0.5]
                    }
                    CanvasArrowType::Curved => [
                        0.125 * p0[0] + 0.375 * c0[0] + 0.375 * c1[0] + 0.125 * p1[0],
                        0.125 * p0[1] + 0.375 * c0[1] + 0.375 * c1[1] + 0.125 * p1[1],
                    ],
                };
                labels.push(edge_label_el(v, edge, mid, is_sel));
                (p0, p1)
            };
            if (is_sel || recon_this.is_some()) && s.canvas.editing_edge.is_none() {
                let half = 6.0;
                for (end, pt, tag) in [
                    (crate::canvas_app::EdgeEnd::From, p0, "from"),
                    (crate::canvas_app::EdgeEnd::To, p1, "to"),
                ] {
                    let eid_h = edge.id.clone();
                    let active_end = recon_this.is_some_and(|(_, re, _, _)| re == end);
                    let dot = ConnectionDot::new(
                        p,
                        format!("canvas-edge-{tag}:{}", edge.id),
                        "Drag to reconnect line",
                    )
                    .active(active_end)
                    .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
                        s.canvas_edge_end_drag(&eid_h, end, d, tx);
                    })
                    .el()
                    .pin(Some(pt[0] - half + WORLD_HALF), Some(pt[1] - half + WORLD_HALF), None, None)
                    .paint_order(34);
                    labels.push(dot);
                }
            }
        }
    }

    let build_shape = || -> Shape {
        let mut shape = Shape::new();
        // 1. Auto-drawn [[wikilink]] lines between notes currently on the canvas (`S18`: cached per vault epoch).
        if s.canvas.show.note_links {
            let link_col = c.accent.alpha(if p.dark { 0.55 } else { 0.45 });
            for (from_id, to_id, _) in s.canvas_wikilinks_with_lines() {
                if folded_hidden.contains(&from_id) || folded_hidden.contains(&to_id) {
                    continue;
                }
                let (Some(&a), Some(&b)) = (node_map.get(from_id.as_str()), node_map.get(to_id.as_str())) else {
                    continue;
                };
                let (p0, p1, c0, c1) = route_bezier(a, b);
                (shape, _) = push_bezier_arrow(shape, p0, c0, c1, p1, 1.5, link_col);
            }
        }

        // 1b. Stage 6: Faint dashed trails home from lifted cards back to their source note cards.
        if s.canvas.show.lifted_blocks {
            let trail_col = c.faint.alpha(if p.dark { 0.55 } else { 0.65 });
            for lifted in &doc.nodes {
                if folded_hidden.contains(&lifted.id) || lifted.blocks().is_none() {
                    continue;
                }
                let Some(rel) = lifted.file.as_deref() else { continue };
                let Some(src) = doc.nodes.iter().find(|n| {
                    n.id != lifted.id
                        && !folded_hidden.contains(&n.id)
                        && n.kind == "file"
                        && n.blocks().is_none()
                        && n.file.as_deref() == Some(rel)
                }) else {
                    continue;
                };
                let (p0, p1, c0, c1) = route_bezier(src, lifted);
                shape = push_dashed_bezier(shape, p0, c0, c1, p1, 1.3, trail_col);
            }
        }

        // 2. User-drawn edges.
        if s.canvas.show.drawn_lines {
            for edge in &doc.edges {
                if folded_hidden.contains(&edge.from) || folded_hidden.contains(&edge.to) {
                    continue;
                }
                let (Some(&a), Some(&b)) = (node_map.get(edge.from.as_str()), node_map.get(edge.to.as_str())) else {
                    continue;
                };
                if reconnecting.is_some_and(|(id, _, _, _)| id == edge.id.as_str()) {
                    continue;
                }
                let is_path = edge.is_path();
                let is_sel = s.canvas.selected_edge.as_deref() == Some(edge.id.as_str());
                let is_hov = !is_sel && s.canvas.hovered_edge.as_deref() == Some(edge.id.as_str());
                let estyle = CanvasEdgeStyle::from_edge(edge, sketchy);
                let base_col = if is_sel {
                    c.accent
                } else if is_hov {
                    crate::roles::mix(canvas_ink_color(p, estyle.color).unwrap_or(c.dim), c.accent, 0.55)
                } else if let Some(custom) = canvas_ink_color(p, estyle.color) {
                    custom
                } else if is_path {
                    c.accent
                } else {
                    c.dim
                };
                let col = base_col.alpha((estyle.opacity as f32 / 100.0).clamp(0.05, 1.0));
                let lw = if is_sel || is_path {
                    estyle.stroke_width.px().max(2.0)
                } else if is_hov {
                    (estyle.stroke_width.px() + 0.75).max(2.0)
                } else {
                    estyle.stroke_width.px()
                };
                let (p0, p1, c0, c1) = route_bezier(a, b);
                (shape, _) = push_edge_arrow_styled(shape, p0, c0, c1, p1, lw, col, estyle, id_seed(&edge.id));
            }
        }

        // 3. Active rubber-band preview while dragging from a ConnectionDot or reconnecting an edge.
        match &s.canvas.drag {
            Some(CanvasDrag::Connect { from_world, cur_world, .. }) => {
                let dx = cur_world[0] - from_world[0];
                let c0 = [from_world[0] + dx * 0.4, from_world[1]];
                let c1 = [cur_world[0] - dx * 0.4, cur_world[1]];
                (shape, _) = push_bezier_arrow(shape, *from_world, c0, c1, *cur_world, 2.0, c.accent);
            }
            Some(CanvasDrag::ReconnectEdge { end, anchor_world, cur_world, .. }) => {
                let (start_pt, end_pt) = match end {
                    crate::canvas_app::EdgeEnd::From => (*cur_world, *anchor_world),
                    crate::canvas_app::EdgeEnd::To => (*anchor_world, *cur_world),
                };
                let dx = end_pt[0] - start_pt[0];
                let c0 = [start_pt[0] + dx * 0.4, start_pt[1]];
                let c1 = [end_pt[0] - dx * 0.4, end_pt[1]];
                (shape, _) = push_bezier_arrow(shape, start_pt, c0, c1, end_pt, 2.0, c.accent);
            }
            _ => {}
        }
        shape
    };

    let lines_el = if has_live_rubber_band {
        rune::canvas(build_shape())
            .key(lines_key)
            .pin(Some(0.0), Some(0.0), None, None)
            .size(WORLD_HALF * 2.0, WORLD_HALF * 2.0)
            .paint_order(8)
            .inert()
    } else {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        base_hash.hash(&mut h);
        s.canvas.doc_gen.hash(&mut h);
        s.canvas.show.note_links.hash(&mut h);
        s.canvas.show.lifted_blocks.hash(&mut h);
        s.canvas.show.drawn_lines.hash(&mut h);
        s.canvas.selected_edge.hash(&mut h);
        s.canvas.hovered_edge.hash(&mut h);
        folded_hidden.len().hash(&mut h);
        for n in &doc.nodes {
            n.id.hash(&mut h);
            n.x.to_bits().hash(&mut h);
            n.y.to_bits().hash(&mut h);
            n.width.to_bits().hash(&mut h);
            n.height.to_bits().hash(&mut h);
        }
        if s.canvas.show.note_links {
            for (f, t, _) in s.canvas_wikilinks_with_lines() {
                f.hash(&mut h);
                t.hash(&mut h);
            }
        }
        rune::memo(lines_key, h.finish(), move || {
            rune::canvas(build_shape())
                .key(lines_key)
                .pin(Some(0.0), Some(0.0), None, None)
                .size(WORLD_HALF * 2.0, WORLD_HALF * 2.0)
                .paint_order(8)
                .inert()
        })
    };

    (lines_el, labels)
}

fn edge_label_el(v: V, edge: &CanvasEdge, mid: [f32; 2], selected: bool) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let eid = edge.id.clone();

    if let Some((ed_id, ed, _)) = &s.canvas.editing_edge
        && ed_id == &eid
    {
        return el()
            .key(format!("canvas-edge-label:{eid}"))
            .pin(Some(mid[0] - 64.0 + WORLD_HALF), Some(mid[1] - 13.0 + WORLD_HALF), None, None)
            .w(128.0)
            .px(space::PX_6)
            .py(2.0)
            .radius(radius::CONTROL)
            .fill(p.bg)
            .border(1.5, c.accent)
            .paint_order(26)
            .child(
                text_input(ed, sans(scale::SMALL, weight::REGULAR))
                    .key(format!("canvas-edge-edit:{eid}"))
                    .single_line()
                    .w_full()
                    .color(c.strong)
                    .hint("Label…", c.faint)
                    .caret(c.accent, c.selection)
                    .on_edit(|s: &mut App| s.canvas_edge_edit_mut())
                    .on_input_change(|s: &mut App, _| s.canvas_sync_edge_edit())
                    .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
                        if matches!(ev.key, Key::Enter | Key::Escape) && ev.mods == Mods::default() {
                            s.canvas_commit_edge_edit();
                            s.keys_to_note(tx);
                            return true;
                        }
                        false
                    })
                    .on_focus_change(|s: &mut App, focused, _| {
                        if !focused {
                            s.canvas_commit_edge_edit();
                        }
                    }),
            );
    }

    let eid_p = eid.clone();
    let eid_d = eid.clone();
    let eid_m = eid.clone();
    let has_text = !edge.label.trim().is_empty();
    let edge_font = if s.settings().canvas_sketchy {
        styles::canvas_text(CanvasFont::Hand, 13.0, weight::REGULAR)
    } else {
        sans(scale::SMALL, weight::MEDIUM)
    };
    let pill = if has_text {
        let tw = rune::text::measure(&edge.label, &[], edge_font, None).0;
        let pw = (tw + 14.0).max(36.0);
        el().key(format!("canvas-edge-label:{eid}"))
            .pin(Some(mid[0] - pw * 0.5 + WORLD_HALF), Some(mid[1] - 11.0 + WORLD_HALF), None, None)
            .px(space::PX_6)
            .py(2.0)
            .radius(radius::CONTROL)
            .fill(p.bg)
            .border(if selected { 1.5 } else { 1.0 }, if selected { c.accent } else { c.hairline })
            .cursor(Cursor::Pointer)
            .paint_order(22)
            .child(text(edge.label.clone()).font(edge_font).color(if selected { c.accent } else { c.dim }))
    } else {
        // Subtle midpoint hit target for selecting/labeling/right-clicking an unlabeled line.
        el().key(format!("canvas-edge-label:{eid}"))
            .pin(Some(mid[0] - 8.0 + WORLD_HALF), Some(mid[1] - 8.0 + WORLD_HALF), None, None)
            .size(16.0, 16.0)
            .radius(8.0)
            .fill(if selected { c.accent.alpha(0.22) } else { Color::TRANSPARENT })
            .border(if selected { 1.5 } else { 0.0 }, c.accent)
            .cursor(Cursor::Pointer)
            .paint_order(22)
    };
    pill.on_press(move |s: &mut App, tx: &mut Tx| s.canvas_select_edge(&eid_p, tx))
        .on_double_press(move |s: &mut App, tx: &mut Tx| s.canvas_start_edge_edit(&eid_d, tx))
        .on_secondary_press(move |s: &mut App, at, tx: &mut Tx| {
            s.canvas.selected_edge = Some(eid_m.clone());
            s.open_menu(crate::layer::MenuOf::CanvasEdge(eid_m.clone()), (at.x, at.y), tx);
        })
}

/// Renders one card on the canvas world plane (live note, text card, image, shape, ink, scene,
/// link, nested canvas, pile, or missing note).
fn card_el(v: V, node: &CanvasNode, doc: &canvas::CanvasDoc, zoom: f32, step_num: Option<usize>, base_hash: u64) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let id = node.id.clone();
    let nx = node.x as f32;
    let ny = node.y as f32;
    let is_sticky = node.kind == "text" && node.prop_bool("sticky") == Some(true);
    let style = CanvasNodeStyle::from_node_with_sketchy(node, s.settings().canvas_sketchy);
    let is_frameless = !style.framed;
    let is_shape_or_ink = matches!(node.kind.as_str(), "shape" | "ink");
    let is_compact_card = matches!(node.kind.as_str(), "shape" | "ink" | "text");
    let nw = (node.width as f32).max(if is_compact_card { 28.0 } else { 60.0 });
    let nh = (node.height as f32).max(if is_compact_card { 28.0 } else { 48.0 });
    let selected = s.canvas.is_selected(&id);
    let single_sel = selected && s.canvas.selected.len() == 1;
    let stepped_in = s.canvas.stepped_in.as_deref() == Some(id.as_str());
    let editing_this = s.canvas.editing_text.as_ref().is_some_and(|(eid, _, _)| eid == &id)
        || s.canvas.lifted_edit_session.as_ref().is_some_and(|sess| sess.card_id == id);
    let connect_src = s.canvas.connect_from.as_deref() == Some(id.as_str());
    let connect_hover = matches!(
        &s.canvas.drag,
        Some(CanvasDrag::Connect { hover_target: Some(t), .. } | CanvasDrag::ReconnectEdge { hover_target: Some(t), .. }) if t == &id
    );
    let in_scope = in_group_scope(doc, &id, &s.canvas.group_scope);
    let find_active = s.canvas.find_open && !s.canvas.find_query.text.trim().is_empty();
    let find_hit = !find_active || s.canvas.find_hits.iter().any(|h| h == &id);
    let base_opacity = if !in_scope {
        0.32
    } else if !find_hit {
        0.38
    } else {
        1.0
    };
    let card_opacity = base_opacity * (style.opacity as f32 / 100.0).clamp(0.05, 1.0);
    let draw_or_pan_tool = s.canvas.space_held
        || matches!(s.canvas.tool, CanvasTool::Pen | CanvasTool::Shape(_) | CanvasTool::Hand);
    let active_outline_w = if stepped_in || connect_hover || editing_this {
        2.0
    } else if selected || connect_src {
        1.5
    } else {
        0.0
    };
    let rest_border_w = if is_frameless || is_sticky { 0.0 } else { 1.0 };
    let rest_border_col = if active_outline_w > 0.0 || is_frameless || is_sticky {
        Color::TRANSPARENT
    } else {
        c.hairline
    };
    let card_fill = if is_shape_or_ink {
        Color::TRANSPARENT
    } else if style.fill_color != CanvasFillColor::Transparent {
        canvas_fill_color(p, style.fill_color)
    } else if is_frameless {
        Color::TRANSPARENT
    } else {
        c.bg
    };

    let inner = match node.kind.as_str() {
        "file" => file_card_body(v, node, doc, nw, nh, zoom, stepped_in, style, card_fill, base_hash),
        "text" => text_card_body(v, node, nw, nh, zoom, style, base_hash),
        "shape" => shape_card_body(v, node, nw, nh, zoom, style, base_hash),
        "ink" => ink_card_body(v, node, nw, nh, style, base_hash),
        "scene" => scene_card_body(v, node, nw, nh, zoom),
        "link" => link_card_body(v, node, nw, nh, zoom),
        "canvas" => nested_canvas_card_body(v, node, nw, nh),
        "pile" => pile_card_body(v, node, nw, nh),
        other => el()
            .w_full()
            .h_full()
            .fill(c.bg)
            .center()
            .child(
                text(format!("{other} ({id})"))
                    .font(sans(scale::SMALL, weight::REGULAR))
                    .color(c.faint),
            ),
    };

    let id_press = id.clone();
    let id_dbl = id.clone();
    let id_drag = id.clone();
    let id_menu = id.clone();

    let card_radius = if style.edges == CanvasEdges::Sharp {
        0.0
    } else if is_sticky {
        4.0
    } else {
        radius::FIELD
    };
    let active_outline = (active_outline_w > 0.0).then(|| {
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(card_radius)
            .border(active_outline_w, c.accent)
            .inert()
    });
    let mut card_base = el()
        .key(format!("canvas-card:{id}"))
        .pin(Some(nx + WORLD_HALF), Some(ny + WORLD_HALF), None, None)
        .size(nw, nh)
        .radius(card_radius)
        .fill(card_fill)
        .border(rest_border_w, rest_border_col)
        .border_layout()
        .opacity(card_opacity)
        .paint_order(if stepped_in { 25 } else { 10 })
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(card_radius)
                .clip_rounded(if is_shape_or_ink { 0.0 } else { card_radius })
                .child(inner),
        )
        .children(active_outline);
    if !stepped_in && !draw_or_pan_tool {
        card_base = card_base.on_secondary_press(move |s: &mut App, at, tx: &mut Tx| {
            s.canvas_open_card_menu(&id_menu, (at.x, at.y), tx);
        });
    }
    let mut card = if is_frameless {
        card_base
    } else {
        Elevation::Card.apply(card_base, p, 1.0)
    };

    // When NOT stepped in (and not inline-editing a text card), clicking selects, double-clicking
    // steps in, and dragging moves the card. When Pen/Shape/Hand/Space-pan is active (S6, S7, S20),
    // drags over cards forward straight to the stage so drawing/panning works over any card.
    if draw_or_pan_tool && !editing_this {
        card = card.on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
            s.canvas_card_drag(&id_drag, d, tx);
        });
    } else if !stepped_in && !editing_this {
        card = card
            .on_press(move |s: &mut App, tx: &mut Tx| {
                s.canvas_card_press(&id_press, tx.mods().shift, tx);
            })
            .on_double_press(move |s: &mut App, tx: &mut Tx| {
                s.canvas_card_double_press(&id_dbl, tx);
            })
            .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
                s.canvas_card_drag(&id_drag, d, tx);
            });
    }

    // Resize handles & 4 ConnectionDot ports on a single selected card when not stepped in or line-editing.
    let editing_line_this = s.canvas.editing_line.as_ref().is_some_and(|e| e.node_id == id);
    if single_sel && !stepped_in && !editing_this && !editing_line_this {
        card = attach_connection_dots(card, p, &id, nw, nh, connect_src);
        let hs = (10.0 / zoom.max(0.4)).clamp(8.0, 18.0);
        let half = hs * 0.5;
        let handles = [
            (ResizeHandle::Nw, "nw", Cursor::Pointer, Some(-half), Some(-half), None, None),
            (ResizeHandle::Ne, "ne", Cursor::Pointer, None, Some(-half), Some(-half), None),
            (ResizeHandle::Se, "se", Cursor::Pointer, None, None, Some(-half), Some(-half)),
            (ResizeHandle::Sw, "sw", Cursor::Pointer, Some(-half), None, None, Some(-half)),
        ];
        for (h, tag, cur, l, t, r, b) in handles {
            let id_h = id.clone();
            let h_el = el()
                .key(format!("canvas-resize-{id}-{tag}"))
                .pin(l, t, r, b)
                .size(hs, hs)
                .cursor(cur)
                .paint_order(30)
                .radius(hs * 0.5)
                .fill(p.bg)
                .border(1.5, c.accent)
                .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
                    s.canvas_resize_drag(&id_h, h, d, tx);
                });
            card = card.child(h_el);
        }
    }

    if let Some(n) = step_num {
        card = card.child(
            el().key(format!("canvas-step-badge:{id}"))
                .pin(Some(-8.0), Some(-8.0), None, None)
                .size(20.0, 20.0)
                .radius(10.0)
                .fill(c.accent)
                .center()
                .paint_order(32)
                .inert()
                .child(
                    text(n.to_string())
                        .font(sans(scale::SMALL, weight::SEMIBOLD).features(styles::INTER_FEATURES_TNUM))
                        .color(p.on_acc),
                ),
        );
    }

    card
}

/// Renders a `type: "file"` card: live note (Source/Edit/Preview/Map/Board), image, attachment,
/// or missing-note recovery card (always rendered live at every zoom level; no LOD swap).
#[allow(clippy::too_many_arguments)]
fn file_card_body(
    v: V,
    node: &CanvasNode,
    doc: &canvas::CanvasDoc,
    nw: f32,
    nh: f32,
    zoom: f32,
    stepped_in: bool,
    style: CanvasNodeStyle,
    card_fill: Color,
    base_hash: u64,
) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let rel = node.file.as_deref().unwrap_or("");
    let display_name = if is_note_path(rel) {
        md::base(rel).to_string()
    } else {
        std::path::Path::new(rel)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(rel)
            .to_string()
    };

    // Image attachment card.
    if md::is_image(rel) {
        let img_opt = s
            .vault
            .as_ref()
            .and_then(|vault| s.images.file(&vault.path.join(rel)));
        let header = card_header_bar(v, &node.id, &display_name, None, stepped_in);
        let box_w = (nw - 16.0).max(24.0);
        let box_h = (nh - CARD_HEADER_H - 16.0).max(24.0);
        let body = if let Some(img) = img_opt
            && let Some([iw, ih]) = img.size().filter(|[w, h]| *w > 0 && *h > 0)
        {
            let k = (box_w / iw as f32).min(box_h / ih as f32);
            let w = (iw as f32 * k).round().clamp(1.0, box_w);
            let h = (ih as f32 * k).round().clamp(1.0, box_h);
            el().w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .center()
                .child(el().pixels(img.pixels()).size(w, h).role("img").label(display_name))
        } else {
            el().w_full()
                .grow(1.0)
                .center()
                .child(text(display_name).font(sans(scale::CONTROL, weight::REGULAR)).color(c.faint))
        };
        return col().w_full().h_full().child(header).child(body);
    }

    // Stage 9: Dedicated PDF file card (`Objects.dc.html`: PDF badge, filename, page count, Open).
    if canvas::is_pdf(rel) {
        let full_path = s.vault.as_ref().map(|vault| vault.path.join(rel));
        let pages = s.canvas_pdf_pages(rel);
        let sub = match pages {
            Some(1) => "1 page".to_string(),
            Some(n) => format!("{n} pages"),
            None => "PDF document".to_string(),
        };
        let open_url = full_path.map(|fp| format!("file://{}", fp.display()));
        let badge_bg = c.accent.alpha(if p.dark { 0.24 } else { 0.14 });
        return row()
            .key(format!("canvas-pdf:{}", node.id))
            .w_full()
            .h_full()
            .fill(c.bg)
            .px(space::PX_12)
            .py(space::PX_10)
            .gap(space::PX_10)
            .center_y()
            .child(
                el().size(34.0, 42.0)
                    .radius(4.0)
                    .fill(badge_bg)
                    .center()
                    .child(
                        text("PDF")
                            .font(sans(scale::SMALL, weight::SEMIBOLD))
                            .color(c.accent),
                    ),
            )
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(space::PX_2)
                    .child(
                        text(display_name)
                            .key(format!("canvas-pdf-name:{}", node.id))
                            .font(medium(scale::CONTROL))
                            .color(c.strong)
                            .truncate(),
                    )
                    .child(
                        text(sub)
                            .key(format!("canvas-pdf-pages:{}", node.id))
                            .font(sans(scale::SMALL, weight::REGULAR))
                            .color(c.faint),
                    ),
            )
            .children(open_url.map(|u| {
                Button::ghost(p, format!("canvas-pdf-open:{}", node.id), "Open")
                    .sm()
                    .on_press(move |_s: &mut App, tx: &mut Tx| {
                        let _ = tx.open_url(&u);
                    })
            }));
    }

    // Non-Markdown attachment card (audio, CSV, etc.) with Open button (`N9`).
    if !is_note_path(rel) {
        let ext = std::path::Path::new(rel)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("file")
            .to_uppercase();
        let open_url = s
            .vault
            .as_ref()
            .map(|vault| format!("file://{}", vault.path.join(rel).display()));
        return row()
            .key(format!("canvas-att:{}", node.id))
            .w_full()
            .h_full()
            .px(space::PX_12)
            .gap(space::PX_10)
            .center_y()
            .child(icon(&FILE_TEXT, 22.0).color(c.dim))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text(display_name).font(medium(scale::CONTROL)).color(c.strong).truncate())
                    .child(text(ext).font(sans(scale::SMALL, weight::REGULAR)).color(c.faint)),
            )
            .children(open_url.map(|u| {
                Button::ghost(p, format!("canvas-att-open:{}", node.id), "Open")
                    .sm()
                    .on_press(move |_s: &mut App, tx: &mut Tx| {
                        let _ = tx.open_url(&u);
                    })
            }));
    }

    // Missing / deleted note card (`Behaviour` board: keeps empty card with name + Restore / Remove).
    if !s.files().contains_key(rel) {
        let in_trash = s.trash_entries.iter().any(|e| e.original_rel == rel);
        let rel_restore = rel.to_string();
        let id_rem = node.id.clone();
        return col()
            .key(format!("canvas-missing:{}", node.id))
            .w_full()
            .h_full()
            .fill(c.bg)
            .center()
            .gap(space::PX_8)
            .px(space::PX_16)
            .child(text(display_name).font(medium(scale::BODY)).color(c.strong).truncate())
            .child(
                text(if in_trash { "Moved to trash" } else { "Note not found" })
                    .font(sans(scale::SMALL, weight::REGULAR))
                    .color(c.faint),
            )
            .child(
                row()
                    .gap(space::PX_6)
                    .children(in_trash.then(|| {
                        Button::outline(p, format!("canvas-restore:{}", node.id), "Restore")
                            .sm()
                            .on_press(move |s: &mut App, tx: &mut Tx| {
                                s.canvas_restore_missing_note(&rel_restore, tx);
                            })
                    }))
                    .child(
                        Button::ghost(p, format!("canvas-remove:{}", node.id), "Remove")
                            .sm()
                            .on_press(move |s: &mut App, tx: &mut Tx| {
                                s.canvas_remove_card(&id_rem, tx);
                            }),
                    ),
            );
    }

    // Stage 6: Lifted block or section card (`props.blocks: [BlockRef]`).
    // When `props.view == "map"`, render as a live branch-only Map card via the single real Map builder.
    let lifted_map_branch = s.canvas_lifted_map_branch_node_id(node);
    if let Some(brefs) = node.blocks()
        && lifted_map_branch.is_none()
    {
        return lifted_card_body(v, node, rel, &display_name, &brefs, nw, nh, stepped_in, style, card_fill);
    }

    // Live Tarn note view (`Source`, `Edit`, `Preview`, `Map`, `Board` in any layout!).
    let (mode, layout) = node_view_and_layout(node);
    let view_h = (nh - CARD_HEADER_H).max(40.0);
    let mut spec = NoteViewSpec::card(node.id.clone(), rel.to_string(), mode, layout, [nw, view_h]);
    spec.zoom = zoom;
    spec.interactive = stepped_in;
    spec.branch_only = lifted_map_branch;
    if style.font_explicit {
        spec.font_override = Some(style.font);
    }
    spec.size_override = s.canvas_card_size_override(node, mode, layout);
    spec.ink_override = canvas_ink_color(p, style.text_color);
    if style.fill_color != CanvasFillColor::Surface || !style.framed {
        spec.bg_override = Some(card_fill);
    }
    if let Some(ml) = node.props.get("maxLevel").and_then(|v| v.as_u64()) {
        spec.max_level = Some(ml as usize);
    }
    // Stage 6: populate `lifted_out` placeholders for blocks currently lifted out onto the canvas.
    if s.canvas.show.lifted_blocks && !s.is_note_locked_file(rel) {
        for other in &doc.nodes {
            if other.id == node.id || other.kind != "file" || other.file.as_deref() != Some(rel) {
                continue;
            }
            let Some(brefs) = other.blocks() else { continue };
            let multi = brefs.len() > 1;
            for bref in &brefs {
                if let canvas::ResolvedBlock::Exact(ib) = s.canvas_resolve_block_cached(rel, bref) {
                    spec.lifted_out.push((
                        crate::app::App::canvas_lifted_block_range(&ib, multi),
                        ib.excerpt,
                        other.id.clone(),
                    ));
                }
            }
        }
    }

    let header = card_header_bar(v, &node.id, rel, Some(mode), stepped_in);
    let host_key = format!("canvas-live-host:{}", node.id);
    let live_view = if stepped_in {
        el().key(host_key)
            .w_full()
            .h_full()
            .child(super::note_view::render(v, &spec))
    } else {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        base_hash.hash(&mut h);
        node.id.hash(&mut h);
        rel.hash(&mut h);
        nw.to_bits().hash(&mut h);
        view_h.to_bits().hash(&mut h);
        (mode as u8).hash(&mut h);
        format!("{layout:?}").hash(&mut h);
        hash_node_style(&style, &mut h);
        color_bits(card_fill).hash(&mut h);
        spec.size_override.map(f32::to_bits).hash(&mut h);
        spec.max_level.hash(&mut h);
        spec.branch_only.hash(&mut h);
        s.note_locked(rel).hash(&mut h);
        s.note_unlocked(rel).hash(&mut h);
        s.note_text_for(rel).hash(&mut h);
        s.canvas.find_open.hash(&mut h);
        if s.canvas.find_open {
            s.canvas.find_query.text.hash(&mut h);
            s.canvas.find_cur.hash(&mut h);
        }
        spec.lifted_out.len().hash(&mut h);
        for (range, excerpt, cid) in &spec.lifted_out {
            range.start.hash(&mut h);
            range.end.hash(&mut h);
            excerpt.hash(&mut h);
            cid.hash(&mut h);
        }
        hash_card_slot_state(s, &node.id, rel, mode, &mut h);
        rune::memo(host_key.clone(), h.finish(), || {
            el().key(host_key)
                .w_full()
                .h_full()
                .child(super::note_view::render(v, &spec))
        })
    };

    let id_orig = node.id.clone();
    let mut body = el()
        .key(format!("canvas-body:{}", node.id))
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .clip_rounded(0.0)
        .on_layout_tx(move |s: &mut App, rect, tx| {
            s.canvas_record_card_body_origin(&id_orig, [rect[0], rect[1]], tx);
        })
        .child(live_view);
    if !stepped_in {
        body = body.inert();
    }

    col()
        .w_full()
        .h_full()
        .child(header)
        .child(body)
}

/// Renders a Stage 6 lifted block/section card (`from <Note>` + `Put back` + real Preview lines,
/// inline editor for editing the real `.md` lines, or explicit `"This line changed"` re-picker).
#[allow(clippy::too_many_arguments)]
fn lifted_card_body(
    v: V,
    node: &CanvasNode,
    rel: &str,
    display_name: &str,
    brefs: &[canvas::BlockRef],
    nw: f32,
    nh: f32,
    stepped_in: bool,
    style: CanvasNodeStyle,
    card_fill: Color,
) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let id = node.id.clone();
    let id_put = id.clone();
    let id_drag = id.clone();
    let editing_this = stepped_in
        && s.canvas.lifted_edit_session.as_ref().is_some_and(|sess| sess.card_id == id);

    let header_bg = crate::roles::mix(p.bg, p.ink, if p.dark { 0.04 } else { 0.02 });
    let mut header = row()
        .key(format!("canvas-lifted-head:{id}"))
        .w_full()
        .h(CARD_HEADER_H)
        .px(space::PX_10)
        .gap(space::PX_6)
        .center_y()
        .fill(header_bg)
        .child(
            text(format!("from {display_name}"))
                .font(sans(scale::SMALL, weight::REGULAR))
                .color(c.faint)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(
            Button::ghost(p, format!("canvas-put-back:{id}"), "Put back")
                .sm()
                .on_press(move |s: &mut App, tx: &mut Tx| s.canvas_put_back(&id_put, tx)),
        );
    // N8: Dragging a lifted card's header always owns the drag gesture (whether or not the card is
    // stepped in / editing), committing any active edit on Phase::Down without unmounting the drag
    // handler mid-gesture so dragging moves the lifted card instead of falling through behind it.
    header = header.on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
        if d.phase == rune::Phase::Down {
            s.canvas_commit_lifted_edit();
        }
        s.canvas_card_drag(&id_drag, d, tx);
    });

    // Locked notes never expose plaintext inside a lifted card.
    if s.is_note_locked_file(rel) {
        return col()
            .w_full()
            .h_full()
            .fill(c.bg)
            .child(header)
            .child(el().w_full().h(1.0).fill(c.hairline))
            .child(
                el().w_full()
                    .grow(1.0)
                    .center()
                    .px(space::PX_12)
                    .child(text("Locked note").font(sans(scale::SMALL, weight::REGULAR)).color(c.faint)),
            );
    }

    let mut resolved_ranges = Vec::new();
    let mut changed_candidates = None;
    let multi = brefs.len() > 1;
    for bref in brefs {
        match s.canvas_resolve_block_cached(rel, bref) {
            canvas::ResolvedBlock::Exact(ib) => {
                resolved_ranges.push(crate::app::App::canvas_lifted_block_range(&ib, multi));
            }
            canvas::ResolvedBlock::Changed { candidates } => {
                changed_candidates = Some(candidates);
                break;
            }
        }
    }

    if let Some(cands) = changed_candidates {
        // Explicit re-pick UI (`Behaviour.dc.html`: "the card says 'This line changed' and lets you pick it again. It never guesses silently.")
        let mut list = col().w_full().gap(space::PX_2);
        for (idx, cand) in cands.into_iter().enumerate() {
            let lid = id.clone();
            let bref = cand.block_ref.clone();
            list = list.child(
                Button::ghost(p, format!("canvas-lifted-repick:{id}:{idx}"), cand.excerpt)
                    .sm()
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        s.canvas_repick_lifted_block(&lid, bref.clone(), tx);
                    }),
            );
        }
        let picker = col()
            .key(format!("canvas-lifted-changed:{id}"))
            .w_full()
            .grow(1.0)
            .shrink()
            .min_h(0.0)
            .px(space::PX_12)
            .py(space::PX_8)
            .gap(space::PX_4)
            .child(
                text("This line changed")
                    .font(medium(scale::CONTROL))
                    .color(c.strong),
            )
            .child(
                text("Pick the line again:")
                    .font(sans(scale::SMALL, weight::REGULAR))
                    .color(c.faint),
            )
            .child(
                col()
                    .w_full()
                    .grow(1.0)
                    .shrink()
                    .min_h(0.0)
                    .scroll(rune::ScrollSpec { stick_bottom: false })
                    .child(list),
            );
        return col()
            .w_full()
            .h_full()
            .fill(c.bg)
            .child(header)
            .child(el().w_full().h(1.0).fill(c.hairline))
            .child(picker);
    }

    let view_h = (nh - CARD_HEADER_H).max(36.0);
    let view_mode = if editing_this { Mode::Edit } else { Mode::Preview };
    let mut spec = NoteViewSpec::card(id.clone(), rel.to_string(), view_mode, None, [nw, view_h]);
    spec.interactive = editing_this;
    if style.font_explicit {
        spec.font_override = Some(style.font);
    }
    let view_zoom = s
        .view_slots
        .get(&crate::note_view::ViewId::Card(id.clone()))
        .and_then(|sl| sl.reader.text_zoom)
        .or_else(|| node.prop_f64("viewZoom").filter(|v| v.is_finite() && *v > 0.0).map(|v| v as f32))
        .unwrap_or(1.0);
    if style.size_explicit || (view_zoom - 1.0).abs() > 0.005 {
        let base_px = if style.size_explicit { style.font_size_px } else { s.settings().size as f32 };
        spec.size_override = Some((base_px * view_zoom).clamp(8.0, 72.0));
    }
    spec.ink_override = canvas_ink_color(p, style.text_color);
    if style.fill_color != CanvasFillColor::Surface || !style.framed {
        spec.bg_override = Some(card_fill);
    }
    spec.only_lines = Some(if editing_this
        && let Some(sess) = &s.canvas.lifted_edit_session
        && sess.card_id == id
    {
        vec![sess.range.clone()]
    } else {
        resolved_ranges
    });
    let live = super::note_view::render(v, &spec);

    let mut body = el()
        .key(format!("canvas-lifted-body:{id}"))
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .clip_rounded(0.0)
        .child(live);
    if !editing_this {
        body = body.inert();
    }

    col()
        .w_full()
        .h_full()
        .fill(card_fill)
        .child(header)
        .child(el().w_full().h(1.0).fill(c.hairline))
        .child(body)
}

/// Quiet top header strip on a canvas card (`Film brief.md` + optional view/layout chip).
fn card_header_bar(v: V, id: &str, title: &str, mode: Option<Mode>, stepped_in: bool) -> El {
    let p = v.p;
    let c = Roles::new(p);
    let id_drag = id.to_string();
    let id_pick = id.to_string();
    let header_bg = crate::roles::mix(p.bg, p.ink, if p.dark { 0.04 } else { 0.02 });
    let mut bar = row()
        .key(format!("canvas-head:{id}"))
        .w_full()
        .h(CARD_HEADER_H)
        .px(space::PX_10)
        .gap(space::PX_6)
        .center_y()
        .fill(header_bg)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.hairline.alpha(0.65))
        .border_layout()
        .child(
            text(title.to_string())
                .font(sans(scale::SMALL, weight::MEDIUM))
                .color(if stepped_in { c.accent } else { c.dim })
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
    if stepped_in {
        bar = bar.on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
            s.canvas_card_drag(&id_drag, d, tx);
        });
    }
    if let Some(m) = mode {
        bar = bar.child(
            Button::ghost(p, format!("canvas-view-btn:{id}"), mode_label(m))
                .sm()
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    s.canvas_open_layout_picker(&id_pick, tx);
                }),
        );
    }
    bar
}

/// Renders a `type: "text"` card: inline `text_input` when editing, else rendered Tarn Markdown
/// styled with the node's chosen font, size, and ink color.
fn text_card_body(v: V, node: &CanvasNode, nw: f32, nh: f32, _zoom: f32, style: CanvasNodeStyle, base_hash: u64) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let raw = node_text(node);
    let ink = canvas_ink_color(p, style.text_color);
    let text_col = ink.unwrap_or(c.text);
    let font_px = style.font_size_px;
    let (pad_x, pad_y) = crate::canvas_app::canvas_text_padding(font_px);

    if let Some((eid, ed, _)) = &s.canvas.editing_text
        && eid == &node.id
    {
        let field = text_input(ed, styles::canvas_text(style.font, font_px, weight::REGULAR))
            .key(format!("canvas-text-edit:{}", node.id))
            .return_inserts_newline(true)
            .w_full()
            .h_full()
            .color(text_col)
            .hint("Write something…", c.faint)
            .caret(c.accent, c.selection)
            .on_edit(|s: &mut App| s.canvas_text_edit_mut())
            .on_input_change(|s: &mut App, _| s.canvas_sync_text_edit())
            .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
                if (ev.key == Key::Escape && ev.mods == Mods::default())
                    || (ev.key == Key::Enter && (ev.mods.cmd || ev.mods.ctrl) && !ev.mods.alt)
                {
                    s.canvas_commit_text_edit();
                    s.canvas_restore_step_in_camera(tx);
                    s.keys_to_note(tx);
                    return true;
                }
                false
            })
            .on_focus_change(|s: &mut App, focused, _| {
                if !focused {
                    s.canvas_commit_text_edit();
                }
            });
        return el()
            .w_full()
            .h_full()
            .px(pad_x)
            .py(pad_y)
            .child(field);
    }

    if raw.trim().is_empty() {
        return el()
            .w_full()
            .h_full()
            .px(pad_x)
            .py(pad_y)
            .child(
                text("Double-click to write…")
                    .font(styles::canvas_text(style.font, font_px, weight::REGULAR))
                    .color(c.faint),
            );
    }

    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    base_hash.hash(&mut h);
    node.id.hash(&mut h);
    nw.to_bits().hash(&mut h);
    nh.to_bits().hash(&mut h);
    raw.hash(&mut h);
    hash_node_style(&style, &mut h);
    rune::memo(format!("canvas-text-memo:{}", node.id), h.finish(), move || {
        let align = match style.text_align {
            CanvasTextAlign::Left => rune::Align::Start,
            CanvasTextAlign::Center => rune::Align::Center,
            CanvasTextAlign::Right => rune::Align::End,
        };
        let mut wrap = col().w_full().h_full().px(pad_x).py(pad_y).clip_rounded(0.0);
        wrap = match style.text_align {
            CanvasTextAlign::Left => wrap,
            CanvasTextAlign::Center => wrap.items_center(),
            CanvasTextAlign::Right => wrap.items_end(),
        };
        wrap.child(
            super::preview::render_markdown_styled(
                v,
                format!("canvas-text-md:{}", node.id),
                raw,
                (nw - 2.0 * pad_x).max(24.0),
                style.font,
                font_px,
                ink,
            )
            .align(align),
        )
    })
}

/// Theme-aware text / stroke colors for Excalidraw-style canvas formatting.
fn canvas_ink_color(p: &crate::theme::Pal, ink: CanvasInkColor) -> Option<Color> {
    let c = Roles::new(p);
    match ink {
        CanvasInkColor::Default => None,
        CanvasInkColor::Accent => Some(c.accent),
        CanvasInkColor::Red => Some(rune::color::hex(if p.dark { "#f38b8b" } else { "#c92a2a" }).unwrap_or(p.err)),
        CanvasInkColor::Orange => Some(rune::color::hex(if p.dark { "#f2b26b" } else { "#c25e00" }).unwrap_or(c.accent)),
        CanvasInkColor::Green => Some(rune::color::hex(if p.dark { "#7bd88f" } else { "#2b7a3d" }).unwrap_or(c.accent)),
        CanvasInkColor::Blue => Some(rune::color::hex(if p.dark { "#7db7f8" } else { "#1b6ec2" }).unwrap_or(c.accent)),
        CanvasInkColor::Purple => Some(rune::color::hex(if p.dark { "#c39ef3" } else { "#7048c6" }).unwrap_or(c.accent)),
        CanvasInkColor::Muted => Some(c.dim),
    }
}

/// Theme-aware fill color for canvas cards, stickies, and shapes.
fn canvas_fill_color(p: &crate::theme::Pal, fill: CanvasFillColor) -> Color {
    match fill {
        CanvasFillColor::Transparent => Color::TRANSPARENT,
        CanvasFillColor::Surface => Roles::new(p).bg,
        CanvasFillColor::Sand => sticky_tint(p, "sand"),
        CanvasFillColor::Sage => sticky_tint(p, "sage"),
        CanvasFillColor::Sky => sticky_tint(p, "sky"),
        CanvasFillColor::Blush => sticky_tint(p, "blush"),
        CanvasFillColor::Lavender => sticky_tint(p, "lavender"),
    }
}

/// Five muted theme-aware sticky-note paper tints (`Objects.dc.html`).
fn sticky_tint(p: &crate::theme::Pal, name: &str) -> Color {
    let hex = if p.dark {
        match name {
            "sage" => "#2a3629",
            "sky" => "#253240",
            "blush" => "#3b2a30",
            "lavender" => "#312a3e",
            _ => "#3c3420",
        }
    } else {
        match name {
            "sage" => "#dbe9d5",
            "sky" => "#d8e4f0",
            "blush" => "#f2d9de",
            "lavender" => "#e6dcf2",
            _ => "#f3e3b4",
        }
    };
    rune::color::hex(hex).unwrap_or(p.bg)
}

/// Renders a Stage 7 `type: "shape"` (`rect`, `ellipse`, `diamond`), honoring per-node stroke
/// color, background, fill style (Hachure/Cross-hatch/Solid), stroke width, stroke style
/// (Solid/Dashed/Dotted), sloppiness (Architect/Artist/Cartoonist), edges (Sharp/Round), font,
/// font size, and text alignment.
fn shape_card_body(v: V, node: &CanvasNode, nw: f32, nh: f32, _zoom: f32, style: CanvasNodeStyle, base_hash: u64) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let editing_this = s.canvas.editing_text.as_ref().is_some_and(|(eid, _, _)| eid == &node.id);
    if !editing_this {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        base_hash.hash(&mut h);
        node.id.hash(&mut h);
        nw.to_bits().hash(&mut h);
        nh.to_bits().hash(&mut h);
        node.prop_str("shape").hash(&mut h);
        node_text(node).hash(&mut h);
        node.prop_bool("closed").hash(&mut h);
        node.prop_str("endHead").hash(&mut h);
        node.prop_bool("flip").hash(&mut h);
        if node.prop_str("shape") == Some("line") {
            for pt in line_node_points(node) {
                pt[0].to_bits().hash(&mut h);
                pt[1].to_bits().hash(&mut h);
            }
        }
        hash_node_style(&style, &mut h);
        return rune::memo(format!("canvas-shape:{}", node.id), h.finish(), || {
            shape_card_body_inner(v, node, nw, nh, style)
        });
    }
    let _ = (p, c);
    shape_card_body_inner(v, node, nw, nh, style)
}

fn shape_card_body_inner(v: V, node: &CanvasNode, nw: f32, nh: f32, style: CanvasNodeStyle) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let kind = node.prop_str("shape").unwrap_or("rect");
    let rough_factor = style.roughness.factor();
    let sketchy = rough_factor > 0.0;
    let seed = id_seed(&node.id);
    let fill_col = canvas_fill_color(p, style.fill_color);
    let ink = canvas_ink_color(p, style.text_color);
    let stroke_col = ink.unwrap_or(c.dim);
    let label_col = ink.unwrap_or(c.strong);
    let stroke_w = if kind == "line" { style.stroke_width.px() + 0.5 } else { style.stroke_width.px() };
    let pad = (stroke_w * 0.5 + if sketchy { 5.0 * rough_factor.min(1.8) } else { 2.0 }).max(3.0);
    let x0 = pad;
    let y0 = pad;
    let x1 = (nw - pad).max(pad + 8.0);
    let y1 = (nh - pad).max(pad + 8.0);
    let cx = (x0 + x1) * 0.5;
    let cy = (y0 + y1) * 0.5;
    let corner_r = if style.edges == CanvasEdges::Sharp {
        0.0
    } else {
        ((x1 - x0).min(y1 - y0) * 0.16).min(28.0)
    };

    let mut shape = Shape::new();
    let mut rng = RoughRng::new(seed);
    let is_closed_poly = kind == "line" && node.prop_bool("closed") == Some(true);
    let has_fill = (kind != "line" || is_closed_poly) && style.fill_color != CanvasFillColor::Transparent;

    match kind {
        "line" => {
            let pts = line_node_points(node);
            if pts.len() >= 2 {
                let closed = is_closed_poly && pts.len() >= 3;
                // Smooth Catmull-Rom curve when `Edges::Round` on 3+ points (Excalidraw's curved
                // polyline / rounded polygon), or crisp angular segments when `Edges::Sharp`.
                let curved = style.edges == CanvasEdges::Round && pts.len() >= 3;
                let curve_pts: Vec<[f32; 2]> = if curved {
                    let mut ctrl = Vec::with_capacity(pts.len() + 4);
                    if closed {
                        ctrl.push(pts[pts.len() - 1]);
                        ctrl.extend_from_slice(&pts);
                        ctrl.push(pts[0]);
                        ctrl.push(pts[1]);
                    } else {
                        ctrl.push(pts[0]);
                        ctrl.extend_from_slice(&pts);
                        ctrl.push(pts[pts.len() - 1]);
                    }
                    catmull_rom_polyline(&ctrl, 8)
                } else {
                    let mut p = pts.clone();
                    if closed {
                        p.push(pts[0]);
                    }
                    p
                };

                if has_fill && closed {
                    let fill_poly = if curved { &curve_pts[..] } else { &pts[..] };
                    shape = push_shape_fill(shape, fill_poly, fill_col, stroke_col, style.fill_style, &mut rng);
                }

                if sketchy && style.stroke_style == CanvasStrokeStyle::Solid && !curved {
                    let seg_count = if closed { pts.len() } else { pts.len() - 1 };
                    for i in 0..seg_count {
                        let a = pts[i];
                        let b = pts[(i + 1) % pts.len()];
                        shape = rough_line(shape, a[0], a[1], b[0], b[1], stroke_w, stroke_col, 1.15 * rough_factor, &mut rng);
                    }
                } else if sketchy && style.stroke_style == CanvasStrokeStyle::Solid && curved {
                    shape = stroke_styled_polyline(shape, curve_pts.clone(), stroke_w, stroke_col, style.stroke_style);
                    let jittered: Vec<[f32; 2]> = curve_pts
                        .iter()
                        .map(|p| [p[0] + rng.offset_sym(1.2 * rough_factor), p[1] + rng.offset_sym(1.2 * rough_factor)])
                        .collect();
                    shape = stroke_styled_polyline(
                        shape,
                        jittered,
                        (stroke_w * 0.85).max(1.0),
                        stroke_col,
                        style.stroke_style,
                    );
                } else {
                    shape = stroke_styled_polyline(shape, curve_pts, stroke_w, stroke_col, style.stroke_style);
                }

                // Optional arrowhead (created when Draw-to-Shape recognizes a freehand arrow).
                if !closed
                    && let Some(head_id) = node.prop_str("endHead")
                {
                    let head = CanvasArrowhead::from_id(Some(head_id), false);
                    if head != CanvasArrowhead::None {
                        let a = pts[pts.len() - 2];
                        let b = pts[pts.len() - 1];
                        let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-4);
                        shape = push_arrowhead(
                            shape,
                            b,
                            (b[0] - a[0]) / len,
                            (b[1] - a[1]) / len,
                            head,
                            stroke_w,
                            stroke_col,
                            rough_factor,
                            &mut rng,
                        );
                    }
                }
            }
        }
        "diamond" => {
            let poly = vec![[cx, y0], [x1, cy], [cx, y1], [x0, cy]];
            if has_fill {
                shape = push_shape_fill(shape, &poly, fill_col, stroke_col, style.fill_style, &mut rng);
            }
            if sketchy && style.stroke_style == CanvasStrokeStyle::Solid {
                shape = rough_line(shape, cx, y0, x1, cy, stroke_w, stroke_col, 1.15 * rough_factor, &mut rng);
                shape = rough_line(shape, x1, cy, cx, y1, stroke_w, stroke_col, 1.15 * rough_factor, &mut rng);
                shape = rough_line(shape, cx, y1, x0, cy, stroke_w, stroke_col, 1.15 * rough_factor, &mut rng);
                shape = rough_line(shape, x0, cy, cx, y0, stroke_w, stroke_col, 1.15 * rough_factor, &mut rng);
            } else {
                shape = stroke_styled_polyline(
                    shape,
                    vec![[cx, y0], [x1, cy], [cx, y1], [x0, cy], [cx, y0]],
                    stroke_w,
                    stroke_col,
                    style.stroke_style,
                );
            }
        }
        "ellipse" => {
            let rx = (x1 - x0) * 0.5;
            let ry = (y1 - y0) * 0.5;
            const SEG: usize = 36;
            let poly: Vec<[f32; 2]> = (0..SEG)
                .map(|i| {
                    let a = (i as f32 / SEG as f32) * std::f32::consts::TAU;
                    [cx + rx * a.cos(), cy + ry * a.sin()]
                })
                .collect();
            if has_fill {
                shape = push_shape_fill(shape, &poly, fill_col, stroke_col, style.fill_style, &mut rng);
            }
            if sketchy {
                shape = rough_ellipse(shape, cx, cy, rx, ry, stroke_w, stroke_col, rough_factor, style.stroke_style, &mut rng);
            } else {
                let mut closed = poly;
                if let Some(&first) = closed.first() {
                    closed.push(first);
                }
                shape = stroke_styled_polyline(shape, closed, stroke_w, stroke_col, style.stroke_style);
            }
        }
        _ => {
            let closed = rounded_rect_pts(x0, y0, x1, y1, corner_r);
            let poly = &closed[..closed.len().saturating_sub(1)];
            if has_fill && poly.len() >= 3 {
                shape = push_shape_fill(shape, poly, fill_col, stroke_col, style.fill_style, &mut rng);
            }
            if sketchy {
                shape = rough_rounded_rect(shape, x0, y0, x1, y1, corner_r, stroke_w, stroke_col, rough_factor, style.stroke_style, &mut rng);
            } else {
                shape = stroke_styled_polyline(shape, closed, stroke_w, stroke_col, style.stroke_style);
            }
        }
    }

    let font_px = style.font_size_px;
    let label_align = match style.text_align {
        CanvasTextAlign::Left => rune::Align::Start,
        CanvasTextAlign::Center => rune::Align::Center,
        CanvasTextAlign::Right => rune::Align::End,
    };
    let label_el = if let Some((eid, ed, _)) = &s.canvas.editing_text
        && eid == &node.id
    {
        text_input(ed, styles::canvas_text(style.font, font_px, weight::MEDIUM))
            .key(format!("canvas-text-edit:{}", node.id))
            .w((nw - 36.0).max(40.0))
            .color(label_col)
            .hint("Label…", c.faint)
            .caret(c.accent, c.selection)
            .on_edit(|s: &mut App| s.canvas_text_edit_mut())
            .on_input_change(|s: &mut App, _| s.canvas_sync_text_edit())
            .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
                if matches!(ev.key, Key::Escape | Key::Enter) && ev.mods == Mods::default() {
                    s.canvas_commit_text_edit();
                    s.canvas_restore_step_in_camera(tx);
                    s.keys_to_note(tx);
                    return true;
                }
                false
            })
            .on_focus_change(|s: &mut App, focused, _| {
                if !focused {
                    s.canvas_commit_text_edit();
                }
            })
    } else {
        let lbl = node_text(node);
        text(lbl.to_string())
            .key(format!("canvas-shape-label:{}", node.id))
            .font(styles::canvas_text(style.font, font_px, weight::MEDIUM))
            .color(label_col)
            .w_full()
            .align(label_align)
            .wrap()
    };

    let mut label_wrap = col()
        .pin(Some(14.0), Some(8.0), Some(14.0), Some(8.0))
        .justify_center();
    label_wrap = match style.text_align {
        CanvasTextAlign::Left => label_wrap,
        CanvasTextAlign::Center => label_wrap.items_center(),
        CanvasTextAlign::Right => label_wrap.items_end(),
    };
    el().key(format!("canvas-shape:{}", node.id))
        .w_full()
        .h_full()
        .child(
            rune::canvas(shape)
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .inert(),
        )
        .child(label_wrap.child(label_el))
}

/// Renders a Stage 7 `type: "ink"` freehand pen stroke saved in `props.points`.
fn ink_card_body(v: V, node: &CanvasNode, nw: f32, nh: f32, style: CanvasNodeStyle, base_hash: u64) -> El {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    base_hash.hash(&mut h);
    node.id.hash(&mut h);
    nw.to_bits().hash(&mut h);
    nh.to_bits().hash(&mut h);
    hash_node_style(&style, &mut h);
    let mut pts = Vec::new();
    if let Some(arr) = node.props.get("points").and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(pair) = item.as_array()
                && pair.len() >= 2
                && let (Some(x), Some(y)) = (pair[0].as_f64(), pair[1].as_f64())
            {
                let px = x as f32;
                let py = y as f32;
                px.to_bits().hash(&mut h);
                py.to_bits().hash(&mut h);
                pts.push([px, py]);
            }
        }
    }
    let p = v.p;
    let c = Roles::new(p);
    let id = node.id.clone();
    rune::memo(format!("canvas-ink:{id}"), h.finish(), move || {
        let stroke_col = canvas_ink_color(p, style.text_color).unwrap_or(c.accent);
        let mut shape = Shape::new();
        if pts.len() >= 2 {
            shape = stroke_styled_polyline(shape, pts, style.stroke_width.ink_px(), stroke_col, style.stroke_style);
        }
        el().key(format!("canvas-ink:{id}"))
            .size(nw, nh)
            .child(rune::canvas(shape).size(nw, nh).inert())
    })
}

fn ink_swatch_dot(p: &crate::theme::Pal, ink: CanvasInkColor, side: f32) -> El {
    let c = Roles::new(p);
    let col = canvas_ink_color(p, ink).unwrap_or(c.strong);
    el().size(side, side)
        .radius(radius::INNER)
        .fill(col)
        .border(1.0, c.hairline)
}

/// Top stroke/ink swatch on the Excalidraw-style vertical rail: filled with the active stroke
/// color and a contrasting diagonal scribble mark inside.
fn ink_rail_swatch(p: &crate::theme::Pal, ink: CanvasInkColor, side: f32) -> El {
    let c = Roles::new(p);
    let col = canvas_ink_color(p, ink).unwrap_or(c.strong);
    // Pick contrasting stroke color for the scribble glyph based on luminance.
    let lum = 0.2126 * col.r + 0.7152 * col.g + 0.0722 * col.b;
    let mark = if lum > 140.0 {
        crate::theme::rgba("#1a1a1a", 1.0)
    } else {
        crate::theme::rgba("#f5f5f5", 1.0)
    };
    let s = side;
    let scribble = Shape::new().stroke(
        vec![
            [s * 0.22, s * 0.42],
            [s * 0.44, s * 0.22],
            [s * 0.25, s * 0.64],
            [s * 0.66, s * 0.24],
            [s * 0.38, s * 0.78],
            [s * 0.78, s * 0.38],
            [s * 0.60, s * 0.78],
            [s * 0.78, s * 0.62],
        ],
        1.5,
        mark,
    );
    el().size(side, side)
        .radius(radius::INNER)
        .fill(col)
        .border(1.0, c.hairline)
        .child(rune::canvas(scribble).size(side, side).inert())
}

fn fill_swatch_dot(p: &crate::theme::Pal, fill: CanvasFillColor, side: f32) -> El {
    let c = Roles::new(p);
    if fill == CanvasFillColor::Transparent {
        let cell = side / 3.0;
        let light = crate::roles::mix(p.bg, p.ink, if p.dark { 0.08 } else { 0.03 });
        let dark = crate::roles::mix(p.bg, p.ink, if p.dark { 0.22 } else { 0.14 });
        let mut board = Shape::new();
        for gy in 0..3 {
            for gx in 0..3 {
                let col = if (gx + gy) % 2 == 0 { dark } else { light };
                board = board.rounded_rect([gx as f32 * cell, gy as f32 * cell, cell + 0.3, cell + 0.3], 0.0, col);
            }
        }
        el().size(side, side)
            .radius(radius::INNER)
            .clip_rounded(radius::INNER)
            .border(1.0, c.hairline)
            .child(rune::canvas(board).size(side, side).inert())
    } else {
        el().size(side, side)
            .radius(radius::INNER)
            .fill(canvas_fill_color(p, fill))
            .border(1.0, c.hairline)
    }
}

fn fmt_section(p: &crate::theme::Pal, title: &str, body: El) -> El {
    let c = Roles::new(p);
    col()
        .w_full()
        .gap(space::PX_6)
        .child(
            text(title)
                .font(sans(scale::SMALL, weight::MEDIUM))
                .color(c.text),
        )
        .child(body)
}

fn fmt_opacity_slider(
    p: &crate::theme::Pal,
    opacity: u8,
    on_set: impl Fn(&mut App, u8) + 'static,
) -> El {
    let c = Roles::new(p);
    const TRACK_W: f32 = 172.0;
    const TRACK_H: f32 = 20.0;
    const BAR_H: f32 = 4.0;
    const THUMB_D: f32 = 14.0;
    const THUMB_R: f32 = THUMB_D * 0.5;
    let usable = TRACK_W - THUMB_D;
    let frac = (opacity.min(100) as f32) / 100.0;
    let thumb_x = frac * usable;
    let fill_w = (thumb_x + THUMB_R).clamp(0.0, TRACK_W);

    let track = el()
        .key("canvas-fmt-opacity-slider")
        .role("slider")
        .label(format!("Opacity {opacity}%"))
        .size(TRACK_W, TRACK_H)
        .cursor(rune::Cursor::Pointer)
        .keeps_text_selection()
        .on_drag(move |s: &mut App, d: &mut Drag, _tx: &mut Tx| {
            if matches!(d.phase, rune::Phase::Down | rune::Phase::Move) {
                let t = ((d.x - THUMB_R) / usable).clamp(0.0, 1.0);
                let val = ((t * 10.0).round() * 10.0).clamp(0.0, 100.0) as u8;
                on_set(s, val);
            }
        })
        .child(
            el().pin(Some(0.0), Some((TRACK_H - BAR_H) * 0.5), None, None)
                .size(TRACK_W, BAR_H)
                .radius(BAR_H * 0.5)
                .fill(c.hairline)
                .inert(),
        )
        .child(
            el().pin(Some(0.0), Some((TRACK_H - BAR_H) * 0.5), None, None)
                .size(fill_w, BAR_H)
                .radius(BAR_H * 0.5)
                .fill(c.accent)
                .inert(),
        )
        .child(
            el().pin(Some(thumb_x), Some((TRACK_H - THUMB_D) * 0.5), None, None)
                .size(THUMB_D, THUMB_D)
                .radius(THUMB_R)
                .fill(c.strong)
                .border(1.5, p.bg)
                .inert(),
        );

    let header = row()
        .w_full()
        .justify_between()
        .center_y()
        .child(
            text("Opacity")
                .font(sans(scale::SMALL, weight::MEDIUM))
                .color(c.text),
        )
        .child(
            text(format!("{opacity}%"))
                .key("canvas-fmt-opacity-val")
                .font(sans(scale::SMALL, weight::MEDIUM).features(styles::INTER_FEATURES_TNUM))
                .color(c.dim),
        );

    let ticks = row()
        .w_full()
        .justify_between()
        .child(text("0").font(sans(scale::CAPTION, weight::REGULAR)).color(c.dim))
        .child(text("100").font(sans(scale::CAPTION, weight::REGULAR)).color(c.dim));

    col()
        .w_full()
        .gap(space::PX_4)
        .child(header)
        .child(track)
        .child(ticks)
}

fn arrowhead_icon(head: CanvasArrowhead) -> &'static rune::Icon {
    match head {
        CanvasArrowhead::None => &HEAD_NONE,
        CanvasArrowhead::Arrow => &HEAD_ARROW,
        CanvasArrowhead::Dot => &HEAD_DOT,
        CanvasArrowhead::Bar => &HEAD_BAR,
    }
}

/// Excalidraw-style compact right-edge vertical formatting rail (`canvas-format-bar`) paired with
/// a left-opening floating popout card (`canvas-format-subbar`), built strictly from Tarn tokens
/// and canonical components. Supports every canvas node kind (shapes, stickies, textboxes, notes,
/// ink, groups) as well as selected connector arrows (`s.canvas.selected_edge`).
const FMT_RAIL_W: f32 = 40.0;
const FMT_POPOUT_W: f32 = 196.0;
const FMT_RAIL_BTN: f32 = 28.0;

fn fmt_popout(p: &crate::theme::Pal, label: impl Into<String>) -> El {
    popup_frame(col(), p)
        .key("canvas-format-subbar")
        .label(label)
        .w(FMT_POPOUT_W)
        .padding(space::PAD_CARD)
        .gap(space::PX_12)
        .radius(radius::DIALOG)
        .on_press(|_: &mut App| {})
}

fn fmt_icon_btn(
    p: &crate::theme::Pal,
    key: impl Into<String>,
    glyph: &'static rune::Icon,
    help: impl Into<String>,
    toggle: Option<ToggleKind>,
    on_press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let mut b = IconButton::new(p, key, glyph, help)
        .size(IconButtonSize::Md)
        .zone(Zone::Page)
        .inner_radius()
        .cursor_pointer(true)
        .keeps_text_selection();
    if let Some(t) = toggle {
        b = b.toggle(t);
    }
    b.on_press(on_press)
}

fn fmt_rail_swatch(
    p: &crate::theme::Pal,
    key: &'static str,
    label: String,
    active: bool,
    swatch: El,
    on_press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    choice_pill(p, key, label, active, false, on_press)
        .size(FMT_RAIL_BTN, FMT_RAIL_BTN)
        .px(0.0)
        .py(0.0)
        .radius(radius::INNER)
        .center()
        .keeps_text_selection()
        .child(swatch)
}

fn fmt_radio_row<T: Copy + PartialEq + 'static>(
    p: &crate::theme::Pal,
    items: &[(T, &'static str, &'static rune::Icon, &'static str)],
    cur: T,
    on_pick: fn(&mut App, T),
) -> El {
    let mut r = row().gap(space::PX_6);
    for &(val, key, glyph, label) in items {
        r = r.child(fmt_icon_btn(
            p,
            key,
            glyph,
            label,
            Some(ToggleKind::Radio(cur == val)),
            move |s, _| on_pick(s, val),
        ));
    }
    r
}

struct SwatchSpec<T: Copy + PartialEq + 'static> {
    key_prefix: &'static str,
    label_prefix: &'static str,
    id: fn(T) -> &'static str,
    name: fn(T) -> &'static str,
    dot: fn(&crate::theme::Pal, T, f32) -> El,
    on_pick: fn(&mut App, T),
}

fn fmt_swatch_grid<T: Copy + PartialEq + 'static>(
    p: &crate::theme::Pal,
    all: &[T],
    cur: T,
    spec: SwatchSpec<T>,
) -> El {
    let mut r1 = row().gap(space::PX_6);
    let mut r2 = row().gap(space::PX_6);
    let on_pick = spec.on_pick;
    for (i, &val) in all.iter().enumerate() {
        let pill = choice_pill(
            p,
            format!("{}-{}", spec.key_prefix, (spec.id)(val)),
            format!("{}: {}", spec.label_prefix, (spec.name)(val)),
            cur == val,
            true,
            move |s, _| on_pick(s, val),
        )
        .size(32.0, 32.0)
        .px(0.0)
        .py(0.0)
        .radius(radius::INNER)
        .center()
        .keeps_text_selection()
        .child((spec.dot)(p, val, 18.0));
        if i < 4 { r1 = r1.child(pill); } else { r2 = r2.child(pill); }
    }
    col().gap(space::PX_6).child(r1).child(r2)
}

fn fmt_action_btn(
    p: &crate::theme::Pal,
    key: &'static str,
    text: &'static str,
    on_press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    Button::ghost(p, key, text).sm().on_press(on_press).w_full()
}

fn format_minibar(v: V, doc: &canvas::CanvasDoc, _stage_w: f32, stage_h: f32) -> Option<(El, Option<El>)> {
    let s = v.s;
    if (s.canvas.selected.is_empty() && s.canvas.selected_edge.is_none())
        || s.canvas.tool != CanvasTool::Select
        || s.canvas.stepped_in.is_some()
        || s.canvas.play.is_some()
        || s.canvas.drag.is_some()
    {
        s.canvas.fmt_anchor.set(None);
        return None;
    }

    let selected_nodes: Vec<&CanvasNode> = s
        .canvas
        .selected
        .iter()
        .filter_map(|id| doc.nodes.iter().find(|n| &n.id == id))
        .collect();
    let selected_edge = selected_nodes
        .is_empty()
        .then(|| s.canvas.selected_edge.as_deref().and_then(|eid| doc.edges.iter().find(|e| e.id == eid)))
        .flatten();
    if selected_nodes.is_empty() && selected_edge.is_none() {
        s.canvas.fmt_anchor.set(None);
        return None;
    }

    s.canvas.fmt_anchor.set(None);
    let p = v.p;
    let active_sub = s.canvas.format_sub;

    let top_y = if s.canvas.find_open {
        if s.focus { 96.0 } else { 64.0 }
    } else if s.focus {
        size::TITLEBAR_H + space::PX_8
    } else {
        space::PX_16
    };
    let right_drawer = if s.drawer() == Some(crate::app::Drawer::Outline)
        && !s.focus
        && s.view_w.get() < crate::app::OUTLINE_DOCK_W
    {
        crate::page::OUTLINE_W
    } else {
        0.0
    };
    let rail_right = space::FLOAT_EDGE + right_drawer;
    let popout_right = rail_right + FMT_RAIL_W + space::PX_10;

    let toggle_sub = |sub: CanvasFormatSub| {
        move |s: &mut App, _tx: &mut Tx| {
            s.canvas.format_sub = if s.canvas.format_sub == Some(sub) { None } else { Some(sub) };
        }
    };
    let sw_items = [
        (CanvasStrokeWidth::Thin, CanvasStrokeWidth::Thin.fmt_key(), &STROKE_THIN, CanvasStrokeWidth::Thin.label()),
        (CanvasStrokeWidth::Bold, CanvasStrokeWidth::Bold.fmt_key(), &STROKE_BOLD, CanvasStrokeWidth::Bold.label()),
        (CanvasStrokeWidth::Extra, CanvasStrokeWidth::Extra.fmt_key(), &STROKE_EXTRA, CanvasStrokeWidth::Extra.label()),
    ];
    let ss_items = [
        (CanvasStrokeStyle::Solid, CanvasStrokeStyle::Solid.fmt_key(), &STROKE_THIN, CanvasStrokeStyle::Solid.label()),
        (CanvasStrokeStyle::Dashed, CanvasStrokeStyle::Dashed.fmt_key(), &STROKE_DASHED, CanvasStrokeStyle::Dashed.label()),
        (CanvasStrokeStyle::Dotted, CanvasStrokeStyle::Dotted.fmt_key(), &STROKE_DOTTED, CanvasStrokeStyle::Dotted.label()),
    ];
    let rg_items = [
        (CanvasRoughness::Architect, CanvasRoughness::Architect.fmt_key(), &ROUGH_ARCHITECT, CanvasRoughness::Architect.label()),
        (CanvasRoughness::Artist, CanvasRoughness::Artist.fmt_key(), &ROUGH_ARTIST, CanvasRoughness::Artist.label()),
        (CanvasRoughness::Cartoonist, CanvasRoughness::Cartoonist.fmt_key(), &ROUGH_CARTOONIST, CanvasRoughness::Cartoonist.label()),
    ];

    let mut rail = popup_frame(col(), p)
        .key("canvas-format-bar")
        .label("Element formatting and actions")
        .w(FMT_RAIL_W)
        .px(space::PX_6)
        .py(space::PX_6)
        .gap(space::PX_6)
        .radius(radius::FIELD)
        .on_press(|_: &mut App| {});

    let mut popout: Option<El> = None;

    if let Some(edge) = selected_edge {
        let eid = edge.id.clone();
        let estyle = CanvasEdgeStyle::from_edge(edge, s.settings().canvas_sketchy);
        let eid_del = eid.clone();
        rail = rail
            .child(fmt_rail_swatch(
                p,
                "canvas-fmt-sub-color",
                format!("Stroke ({})", estyle.color.name()),
                active_sub == Some(CanvasFormatSub::Color),
                ink_rail_swatch(p, estyle.color, 24.0),
                toggle_sub(CanvasFormatSub::Color),
            ))
            .child(fmt_icon_btn(
                p,
                "canvas-fmt-sub-style",
                &SLIDERS,
                "Line style & arrows",
                Some(ToggleKind::AccentSwitch(active_sub == Some(CanvasFormatSub::Style))),
                toggle_sub(CanvasFormatSub::Style),
            ))
            .child(fmt_icon_btn(p, "canvas-fmt-delete", &TRASH, "Delete arrow", None, move |s, tx| {
                s.canvas.format_sub = None;
                s.canvas_delete_edge(&eid_del, tx);
            }))
            .child(fmt_icon_btn(
                p,
                "canvas-fmt-sub-more",
                &DOTS_THREE,
                "More actions",
                Some(ToggleKind::AccentSwitch(active_sub == Some(CanvasFormatSub::More))),
                toggle_sub(CanvasFormatSub::More),
            ));

        popout = match active_sub {
            Some(CanvasFormatSub::Color) => Some(fmt_popout(p, "Stroke color").child(fmt_section(
                p,
                "Stroke",
                fmt_swatch_grid(
                    p,
                    &CanvasInkColor::ALL,
                    estyle.color,
                    SwatchSpec {
                        key_prefix: "canvas-fmt-ink",
                        label_prefix: "Stroke",
                        id: CanvasInkColor::id,
                        name: CanvasInkColor::name,
                        dot: ink_swatch_dot,
                        on_pick: App::canvas_format_edge_color,
                    },
                ),
            ))),
            Some(CanvasFormatSub::Style) => {
                let at_items = [
                    (CanvasArrowType::Sharp, CanvasArrowType::Sharp.fmt_key(), &ARROW_SHARP, CanvasArrowType::Sharp.label()),
                    (CanvasArrowType::Curved, CanvasArrowType::Curved.fmt_key(), &ARROW_CURVED, CanvasArrowType::Curved.label()),
                    (CanvasArrowType::Elbow, CanvasArrowType::Elbow.fmt_key(), &ARROW_ELBOW, CanvasArrowType::Elbow.label()),
                ];
                let (next_start, next_end) = (estyle.start_head.next(), estyle.end_head.next());
                let heads_row = row()
                    .gap(space::PX_6)
                    .child(fmt_icon_btn(
                        p,
                        "canvas-fmt-head-start",
                        arrowhead_icon(estyle.start_head),
                        format!("Start arrowhead: {} (click to cycle)", estyle.start_head.label()),
                        Some(ToggleKind::AccentSwitch(estyle.start_head != CanvasArrowhead::None)),
                        move |s, _| s.canvas_format_edge_start_head(next_start),
                    ))
                    .child(fmt_icon_btn(
                        p,
                        "canvas-fmt-head-end",
                        arrowhead_icon(estyle.end_head),
                        format!("End arrowhead: {} (click to cycle)", estyle.end_head.label()),
                        Some(ToggleKind::AccentSwitch(estyle.end_head != CanvasArrowhead::None)),
                        move |s, _| s.canvas_format_edge_end_head(next_end),
                    ));
                Some(
                    fmt_popout(p, "Line style options")
                        .child(fmt_section(p, "Stroke width", fmt_radio_row(p, &sw_items, estyle.stroke_width, App::canvas_format_edge_stroke_width)))
                        .child(fmt_section(p, "Stroke style", fmt_radio_row(p, &ss_items, estyle.stroke_style, App::canvas_format_edge_stroke_style)))
                        .child(fmt_section(p, "Sloppiness", fmt_radio_row(p, &rg_items, estyle.roughness, App::canvas_format_edge_roughness)))
                        .child(fmt_section(p, "Arrow type", fmt_radio_row(p, &at_items, estyle.arrow_type, App::canvas_format_edge_arrow_type)))
                        .child(fmt_section(p, "Arrowheads", heads_row))
                        .child(fmt_opacity_slider(p, estyle.opacity, |s, val| s.canvas_format_edge_opacity(val))),
                )
            }
            Some(CanvasFormatSub::More) => {
                let (eid_lbl, eid_rev) = (eid.clone(), eid);
                let actions = col()
                    .w_full()
                    .gap(space::PX_4)
                    .child(fmt_action_btn(p, "canvas-fmt-edge-label", "Edit label", move |s, tx| {
                        s.canvas.format_sub = None;
                        s.canvas_start_edge_edit(&eid_lbl, tx);
                    }))
                    .child(fmt_action_btn(p, "canvas-fmt-edge-reverse", "Reverse direction", move |s, tx| {
                        s.canvas_reverse_edge(&eid_rev, tx);
                    }));
                Some(fmt_popout(p, "Arrow actions").child(fmt_section(p, "Actions", actions)))
            }
            _ => None,
        };
    } else {
        let formattable: Vec<&CanvasNode> = selected_nodes
            .iter()
            .copied()
            .filter(|n| CanvasNodeStyle::is_formattable(n))
            .collect();

        if let Some(&first) = formattable.first() {
            let style = CanvasNodeStyle::from_node_with_sketchy(first, s.settings().canvas_sketchy);
            let is_open_line = |n: &CanvasNode| {
                n.kind == "shape" && n.prop_str("shape") == Some("line") && n.prop_bool("closed") != Some(true)
            };
            let has_fill = formattable.iter().any(|n| n.kind != "ink" && !is_open_line(n));
            let has_fill_style = formattable.iter().any(|n| n.kind == "shape" && !is_open_line(n));
            let has_text = formattable.iter().any(|n| !matches!(n.kind.as_str(), "ink" | "group"));
            let has_align = formattable.iter().any(|n| matches!(n.kind.as_str(), "text" | "shape"));
            let has_stroke = formattable.iter().any(|n| matches!(n.kind.as_str(), "shape" | "ink"));
            let has_roughness = formattable.iter().any(|n| {
                n.kind == "shape" || (n.kind == "text" && n.prop_bool("sticky") == Some(true))
            });
            let has_edges = formattable.iter().any(|n| n.kind != "ink");
            let has_frame = formattable.iter().any(|n| !matches!(n.kind.as_str(), "shape" | "ink" | "group"));
            let color_title = match (has_stroke, has_text) {
                (true, false) => "Stroke",
                (true, true) => "Stroke & text",
                _ => "Text color",
            };

            rail = rail.child(fmt_rail_swatch(
                p,
                "canvas-fmt-sub-color",
                format!("{color_title} ({})", style.text_color.name()),
                active_sub == Some(CanvasFormatSub::Color),
                ink_rail_swatch(p, style.text_color, 24.0),
                toggle_sub(CanvasFormatSub::Color),
            ));
            if has_fill {
                rail = rail.child(fmt_rail_swatch(
                    p,
                    "canvas-fmt-sub-fill",
                    format!("Background ({})", style.fill_color.name()),
                    active_sub == Some(CanvasFormatSub::Fill),
                    fill_swatch_dot(p, style.fill_color, 24.0),
                    toggle_sub(CanvasFormatSub::Fill),
                ));
            }
            if has_text {
                let font_glyph = match style.font {
                    CanvasFont::Hand => &PENCIL,
                    CanvasFont::Sans => &FONT,
                    CanvasFont::Serif => &FONT_SERIF,
                    CanvasFont::Mono => &CODE,
                };
                rail = rail.child(fmt_icon_btn(
                    p,
                    "canvas-fmt-sub-font",
                    font_glyph,
                    format!("Typography ({}, {})", style.font.label(), style.font_size.label()),
                    Some(ToggleKind::AccentSwitch(active_sub == Some(CanvasFormatSub::Font))),
                    toggle_sub(CanvasFormatSub::Font),
                ));
            }
            rail = rail.child(fmt_icon_btn(
                p,
                "canvas-fmt-sub-style",
                &SLIDERS,
                "Style & opacity",
                Some(ToggleKind::AccentSwitch(active_sub == Some(CanvasFormatSub::Style))),
                toggle_sub(CanvasFormatSub::Style),
            ));

            popout = match active_sub {
                Some(CanvasFormatSub::Color) => Some(fmt_popout(p, color_title).child(fmt_section(
                    p,
                    color_title,
                    fmt_swatch_grid(
                        p,
                        &CanvasInkColor::ALL,
                        style.text_color,
                        SwatchSpec {
                            key_prefix: "canvas-fmt-ink",
                            label_prefix: "Color",
                            id: CanvasInkColor::id,
                            name: CanvasInkColor::name,
                            dot: ink_swatch_dot,
                            on_pick: App::canvas_format_selected_text_color,
                        },
                    ),
                ))),
                Some(CanvasFormatSub::Fill) if has_fill => {
                    let mut card = fmt_popout(p, "Background & fill").child(fmt_section(
                        p,
                        "Background",
                        fmt_swatch_grid(
                            p,
                            &CanvasFillColor::ALL,
                            style.fill_color,
                            SwatchSpec {
                                key_prefix: "canvas-fmt-fill",
                                label_prefix: "Background",
                                id: CanvasFillColor::id,
                                name: CanvasFillColor::name,
                                dot: fill_swatch_dot,
                                on_pick: App::canvas_format_selected_fill_color,
                            },
                        ),
                    ));
                    if has_fill_style {
                        let fs_items = [
                            (CanvasFillStyle::Hachure, CanvasFillStyle::Hachure.fmt_key(), &FILL_HACHURE, CanvasFillStyle::Hachure.label()),
                            (CanvasFillStyle::CrossHatch, CanvasFillStyle::CrossHatch.fmt_key(), &FILL_CROSSHATCH, CanvasFillStyle::CrossHatch.label()),
                            (CanvasFillStyle::Solid, CanvasFillStyle::Solid.fmt_key(), &FILL_SOLID, CanvasFillStyle::Solid.label()),
                        ];
                        card = card.child(fmt_section(p, "Fill", fmt_radio_row(p, &fs_items, style.fill_style, App::canvas_format_selected_fill_style)));
                    }
                    Some(card)
                }
                Some(CanvasFormatSub::Font) if has_text => {
                    let fam_items = [
                        (CanvasFont::Hand, CanvasFont::Hand.fmt_key(), &PENCIL, CanvasFont::Hand.label()),
                        (CanvasFont::Sans, CanvasFont::Sans.fmt_key(), &FONT, CanvasFont::Sans.label()),
                        (CanvasFont::Serif, CanvasFont::Serif.fmt_key(), &FONT_SERIF, CanvasFont::Serif.label()),
                        (CanvasFont::Mono, CanvasFont::Mono.fmt_key(), &CODE, CanvasFont::Mono.label()),
                    ];
                    let mut sz_row = row().gap(space::PX_6);
                    for sz in CanvasFontSize::ALL {
                        sz_row = sz_row.child(
                            IconButton::text(p, sz.fmt_key(), sz.label(), format!("Font size {}", sz.label()))
                                .size(IconButtonSize::Md)
                                .zone(Zone::Page)
                                .inner_radius()
                                .toggle(ToggleKind::Radio(style.font_size == sz))
                                .cursor_pointer(true)
                                .keeps_text_selection()
                                .on_press(move |s, _| s.canvas_format_selected_font_size(sz)),
                        );
                    }
                    let mut card = fmt_popout(p, "Typography")
                        .child(fmt_section(p, "Font family", fmt_radio_row(p, &fam_items, style.font, App::canvas_format_selected_font)))
                        .child(fmt_section(p, "Font size", sz_row));
                    if has_align {
                        let al_items = [
                            (CanvasTextAlign::Left, CanvasTextAlign::Left.fmt_key(), &ALIGN_LEFT, CanvasTextAlign::Left.label()),
                            (CanvasTextAlign::Center, CanvasTextAlign::Center.fmt_key(), &ALIGN_CENTER, CanvasTextAlign::Center.label()),
                            (CanvasTextAlign::Right, CanvasTextAlign::Right.fmt_key(), &ALIGN_RIGHT, CanvasTextAlign::Right.label()),
                        ];
                        card = card.child(fmt_section(p, "Text align", fmt_radio_row(p, &al_items, style.text_align, App::canvas_format_selected_text_align)));
                    }
                    Some(card)
                }
                Some(CanvasFormatSub::Style) => {
                    let mut card = fmt_popout(p, "Style & opacity");
                    if has_stroke {
                        card = card
                            .child(fmt_section(p, "Stroke width", fmt_radio_row(p, &sw_items, style.stroke_width, App::canvas_format_selected_stroke_width)))
                            .child(fmt_section(p, "Stroke style", fmt_radio_row(p, &ss_items, style.stroke_style, App::canvas_format_selected_stroke_style)));
                    }
                    if has_roughness {
                        card = card.child(fmt_section(p, "Sloppiness", fmt_radio_row(p, &rg_items, style.roughness, App::canvas_format_selected_roughness)));
                    }
                    if has_edges {
                        let ed_items = [
                            (CanvasEdges::Sharp, CanvasEdges::Sharp.fmt_key(), &EDGE_SHARP, CanvasEdges::Sharp.label()),
                            (CanvasEdges::Round, CanvasEdges::Round.fmt_key(), &EDGE_ROUND, CanvasEdges::Round.label()),
                        ];
                        card = card.child(fmt_section(p, "Edges", fmt_radio_row(p, &ed_items, style.edges, App::canvas_format_selected_edges)));
                    }
                    if has_frame {
                        let fr_items = [
                            (false, "canvas-fmt-frame-off", &FRAME_OFF, "Frameless"),
                            (true, "canvas-fmt-frame-on", &FRAME_ON, "Framed"),
                        ];
                        card = card.child(fmt_section(p, "Frame", fmt_radio_row(p, &fr_items, style.framed, App::canvas_format_selected_frame)));
                    }
                    Some(card.child(fmt_opacity_slider(p, style.opacity, |s, val| s.canvas_format_selected_opacity(val))))
                }
                _ => None,
            };
        }

        rail = rail
            .child(fmt_icon_btn(p, "canvas-fmt-duplicate", &COPY, "Duplicate (Ctrl+D)", None, |s, tx| {
                s.canvas.format_sub = None;
                s.canvas_duplicate_selected(tx);
            }))
            .child(fmt_icon_btn(p, "canvas-fmt-delete", &TRASH, "Delete", None, |s, tx| {
                s.canvas.format_sub = None;
                s.canvas_delete_selected(tx);
            }))
            .child(fmt_icon_btn(
                p,
                "canvas-fmt-sub-more",
                &DOTS_THREE,
                "Layers & actions",
                Some(ToggleKind::AccentSwitch(active_sub == Some(CanvasFormatSub::More))),
                toggle_sub(CanvasFormatSub::More),
            ));

        if active_sub == Some(CanvasFormatSub::More) {
            let layer_btn = |key: &'static str, glyph: &'static rune::Icon, help: &'static str, op: CanvasLayerOp| {
                IconButton::new(p, key, glyph, help)
                    .size(IconButtonSize::Md)
                    .zone(Zone::Page)
                    .inner_radius()
                    .disabled(!s.canvas_can_layer_selected(op))
                    .cursor_pointer(true)
                    .keeps_text_selection()
                    .on_press(move |s, tx| { s.canvas_layer_selected(op, tx); })
            };
            let layers_row = row()
                .gap(space::PX_6)
                .child(layer_btn("canvas-fmt-layer-back", &LAYER_BACK, "Send to back (Ctrl+Shift+[)", CanvasLayerOp::ToBack))
                .child(layer_btn("canvas-fmt-layer-backward", &LAYER_BACKWARD, "Send backward (Ctrl+[)", CanvasLayerOp::Backward))
                .child(layer_btn("canvas-fmt-layer-forward", &LAYER_FORWARD, "Bring forward (Ctrl+])", CanvasLayerOp::Forward))
                .child(layer_btn("canvas-fmt-layer-front", &LAYER_FRONT, "Bring to front (Ctrl+Shift+])", CanvasLayerOp::ToFront));

            let mut actions = col().w_full().gap(space::PX_4);
            let mut has_action = false;
            if selected_nodes.len() >= 2 {
                has_action = true;
                actions = actions.child(fmt_action_btn(p, "canvas-fmt-group", "Group", |s, tx| {
                    s.canvas.format_sub = None;
                    s.canvas_group_selected(tx);
                }));
            } else if selected_nodes.len() == 1 && selected_nodes[0].kind == "group" {
                has_action = true;
                actions = actions.child(fmt_action_btn(p, "canvas-fmt-ungroup", "Ungroup", |s, tx| {
                    s.canvas.format_sub = None;
                    s.canvas_ungroup_selected(tx);
                }));
            }
            if selected_nodes.len() == 1 {
                let n = selected_nodes[0];
                if n.kind == "text" && n.prop_bool("sticky") != Some(true) {
                    let nid = n.id.clone();
                    has_action = true;
                    actions = actions.child(fmt_action_btn(p, "canvas-fmt-make-note", "Make into note", move |s, tx| {
                        s.canvas.format_sub = None;
                        s.canvas_make_card_a_note(&nid, tx);
                    }));
                } else if n.kind == "shape" && n.prop_str("shape") == Some("line") {
                    let nid_edit = n.id.clone();
                    has_action = true;
                    actions = actions.child(fmt_action_btn(p, "canvas-fmt-edit-line", "Edit points", move |s, tx| {
                        s.canvas.format_sub = None;
                        s.canvas_start_line_edit(&nid_edit, tx);
                    }));
                    if n.prop_bool("closed") == Some(true) {
                        let nid_brk = n.id.clone();
                        actions = actions.child(fmt_action_btn(p, "canvas-fmt-break-polygon", "Break polygon", move |s, _| {
                            s.canvas.format_sub = None;
                            s.canvas_break_polygon(&nid_brk);
                        }));
                    }
                } else if n.kind == "file"
                    && let Some(rel) = n.file.clone().filter(|r| crate::canvas_app::is_note_path(r))
                {
                    has_action = true;
                    actions = actions.child(fmt_action_btn(p, "canvas-fmt-open-note", "Open note", move |s, tx| {
                        s.canvas.format_sub = None;
                        s.open_file(&rel, None, tx);
                    }));
                }
            }

            let mut card = fmt_popout(p, "Layers and actions").child(fmt_section(p, "Layers", layers_row));
            if has_action {
                card = card.child(fmt_section(p, "Actions", actions));
            }
            popout = Some(card);
        }
    }

    let popout_top = top_y.min((stage_h - 360.0).max(space::PX_8));
    let rail_el = rail.pin(None, Some(top_y), Some(rail_right), None).paint_order(53);
    let popout_el = popout.map(|card| card.pin(None, Some(popout_top), Some(popout_right), None).paint_order(54));
    Some((rail_el, popout_el))
}

/// Renders a Stage 7 `type: "scene"` storyboard card (`Objects.dc.html`: picture + caption).
fn scene_card_body(v: V, node: &CanvasNode, nw: f32, nh: f32, _zoom: f32) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let frame_h = (nh * 0.62).clamp(56.0, nh - 38.0);
    let frame_bg = crate::roles::mix(p.bg, p.ink, if p.dark { 0.08 } else { 0.05 });

    let picture = if let Some(rel) = node.prop_str("image")
        && let Some(img) = s.vault.as_ref().and_then(|vault| s.images.file(&vault.path.join(rel)))
        && let Some([iw, ih]) = img.size().filter(|[w, h]| *w > 0 && *h > 0)
    {
        let k = (nw / iw as f32).min(frame_h / ih as f32);
        let w = (iw as f32 * k).round().clamp(1.0, nw);
        let h = (ih as f32 * k).round().clamp(1.0, frame_h);
        el().w_full()
            .h(frame_h)
            .fill(frame_bg)
            .center()
            .child(el().pixels(img.pixels()).size(w, h))
    } else {
        let mut sh = Shape::new();
        sh = sh.stroke(vec![[0.0, frame_h - 14.0], [nw, frame_h - 14.0]], 1.0, c.hairline);
        let fx = (nw - 52.0) * 0.5;
        let fy = (frame_h - 38.0) * 0.5;
        sh = sh.stroke(
            vec![[fx, fy + 6.0], [fx + 18.0, fy + 6.0], [fx + 24.0, fy + 12.0], [fx + 52.0, fy + 12.0], [fx + 52.0, fy + 38.0], [fx, fy + 38.0], [fx, fy + 6.0]],
            1.3,
            c.dim,
        );
        el().w_full()
            .h(frame_h)
            .fill(frame_bg)
            .child(rune::canvas(sh).size(nw, frame_h).inert())
    };

    let caption = if let Some((eid, ed, _)) = &s.canvas.editing_text
        && eid == &node.id
    {
        text_input(ed, sans(scale::CONTROL, weight::REGULAR))
            .key(format!("canvas-text-edit:{}", node.id))
            .w_full()
            .color(c.strong)
            .hint("Scene caption…", c.faint)
            .caret(c.accent, c.selection)
            .on_edit(|s: &mut App| s.canvas_text_edit_mut())
            .on_input_change(|s: &mut App, _| s.canvas_sync_text_edit())
            .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
                if matches!(ev.key, Key::Escape | Key::Enter) && ev.mods == Mods::default() {
                    s.canvas_commit_text_edit();
                    s.canvas_restore_step_in_camera(tx);
                    s.keys_to_note(tx);
                    return true;
                }
                false
            })
            .on_focus_change(|s: &mut App, focused, _| {
                if !focused {
                    s.canvas_commit_text_edit();
                }
            })
    } else {
        let cap = node_text(node);
        text(if cap.trim().is_empty() { "Double-click to caption…".to_string() } else { cap.to_string() })
            .key(format!("canvas-scene-caption:{}", node.id))
            .font(sans(scale::CONTROL, weight::REGULAR))
            .color(if cap.trim().is_empty() { c.faint } else { c.strong })
            .wrap()
    };

    let id_drop = node.id.clone();
    col()
        .key(format!("canvas-scene:{}", node.id))
        .w_full()
        .h_full()
        .fill(c.bg)
        .on_drop_files(move |s: &mut App, files, tx: &mut Tx| {
            s.canvas_drop_files(files, Some(&id_drop), tx);
        })
        .child(picture)
        .child(el().w_full().h(1.0).fill(c.hairline))
        .child(el().w_full().grow(1.0).px(space::PX_10).py(space::PX_8).child(caption))
}

/// Renders a Stage 7 `type: "link"` web link card (purely local metadata, zero network fetch).
fn link_card_body(v: V, node: &CanvasNode, _nw: f32, _nh: f32, _zoom: f32) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let url = node.prop_str("url").unwrap_or("");
    let domain = url
        .split("://")
        .nth(1)
        .unwrap_or(url)
        .split('/')
        .next()
        .unwrap_or(url)
        .to_string();
    let title = node_text(node);
    let url_open = url.to_string();

    let title_el = if let Some((eid, ed, _)) = &s.canvas.editing_text
        && eid == &node.id
    {
        text_input(ed, medium(scale::CONTROL))
            .key(format!("canvas-text-edit:{}", node.id))
            .w_full()
            .color(c.strong)
            .hint("Link title…", c.faint)
            .caret(c.accent, c.selection)
            .on_edit(|s: &mut App| s.canvas_text_edit_mut())
            .on_input_change(|s: &mut App, _| s.canvas_sync_text_edit())
            .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
                if matches!(ev.key, Key::Escape | Key::Enter) && ev.mods == Mods::default() {
                    s.canvas_commit_text_edit();
                    s.canvas_restore_step_in_camera(tx);
                    s.keys_to_note(tx);
                    return true;
                }
                false
            })
            .on_focus_change(|s: &mut App, focused, _| {
                if !focused {
                    s.canvas_commit_text_edit();
                }
            })
    } else {
        text(if title.trim().is_empty() { domain.clone() } else { title.to_string() })
            .key(format!("canvas-link-title:{}", node.id))
            .font(medium(scale::CONTROL))
            .color(c.strong)
            .wrap()
    };

    col()
        .key(format!("canvas-link:{}", node.id))
        .w_full()
        .h_full()
        .fill(c.bg)
        .px(space::PX_12)
        .py(space::PX_10)
        .gap(space::PX_6)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(space::PX_6)
                .child(icon(&EXTERNAL, 12.0).color(c.faint))
                .child(
                    text(domain)
                        .font(sans(scale::SMALL, weight::REGULAR))
                        .color(c.faint)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    Button::ghost(p, format!("canvas-link-open:{}", node.id), "Open")
                        .sm()
                        .on_press(move |_s: &mut App, tx: &mut Tx| {
                            if !url_open.is_empty() {
                                let _ = tx.open_url(&url_open);
                            }
                        }),
                ),
        )
        .child(title_el)
        .child(
            text(url.to_string())
                .font(sans(scale::SMALL, weight::REGULAR))
                .color(c.dim)
                .truncate(),
        )
}

/// Renders a Stage 8 `type: "canvas"` nested canvas miniature (`Path.dc.html`), with automatic
/// cycle protection so a self-containing canvas renders as a clean link card.
fn nested_canvas_card_body(v: V, node: &CanvasNode, nw: f32, nh: f32) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let rel = node.file.as_deref().unwrap_or("");
    let name = canvas::canvas_name(rel).to_string();
    let is_cycle = s.canvas_is_cycle(rel);
    let preview_h = (nh - 34.0).max(52.0);
    let preview_w = (nw - 12.0).max(60.0);
    let table_bg = crate::roles::mix(p.bg, p.ink, if p.dark { 0.07 } else { 0.04 });

    let miniature = if is_cycle {
        el().key(format!("canvas-nested-cycle:{}", node.id))
            .w_full()
            .h(preview_h)
            .radius(radius::CONTROL)
            .fill(table_bg)
            .center()
            .px(space::PX_10)
            .child(
                text("Loops back to an open canvas")
                    .font(sans(scale::SMALL, weight::REGULAR))
                    .color(c.faint)
                    .wrap(),
            )
    } else if let Some(rects) = s.canvas_nested_mini(rel) {
        let mut sh = Shape::new();
        if !rects.is_empty() {
            let mut min_x = f32::MAX;
            let mut min_y = f32::MAX;
            let mut max_x = f32::MIN;
            let mut max_y = f32::MIN;
            for sn in &rects {
                min_x = min_x.min(sn.rect[0]);
                min_y = min_y.min(sn.rect[1]);
                max_x = max_x.max(sn.rect[0] + sn.rect[2]);
                max_y = max_y.max(sn.rect[1] + sn.rect[3]);
            }
            let pad = 10.0f32;
            let span_w = (max_x - min_x).max(120.0);
            let span_h = (max_y - min_y).max(80.0);
            let scale_f = ((preview_w - pad * 2.0) / span_w).min((preview_h - pad * 2.0) / span_h);
            let ox = (preview_w - span_w * scale_f) * 0.5 - min_x * scale_f;
            let oy = (preview_h - span_h * scale_f) * 0.5 - min_y * scale_f;
            for sn in &rects {
                let x = ox + sn.rect[0] * scale_f;
                let y = oy + sn.rect[1] * scale_f;
                let w = (sn.rect[2] * scale_f).max(4.0);
                let h = (sn.rect[3] * scale_f).max(4.0);
                let col = if sn.is_group {
                    p.ink.alpha(0.08)
                } else if let Some(sc) = &sn.sticky_color {
                    sticky_tint(p, sc)
                } else {
                    p.bg
                };
                sh = sh.rounded_rect([x, y, w, h], 2.0, col);
            }
        }
        el().key(format!("canvas-nested-mini:{}", node.id))
            .w_full()
            .h(preview_h)
            .radius(radius::CONTROL)
            .fill(table_bg)
            .child(rune::canvas(sh).size(preview_w, preview_h).inert())
    } else {
        el().w_full()
            .h(preview_h)
            .radius(radius::CONTROL)
            .fill(table_bg)
            .center()
            .child(text("Missing canvas").font(sans(scale::SMALL, weight::REGULAR)).color(c.faint))
    };

    col()
        .key(format!("canvas-nested:{}", node.id))
        .w_full()
        .h_full()
        .fill(c.bg)
        .px(space::PX_6)
        .py(space::PX_6)
        .gap(space::PX_6)
        .child(miniature)
        .child(
            row()
                .w_full()
                .px(space::PX_4)
                .gap(space::PX_6)
                .center_y()
                .child(icon(&CANVAS, 12.0).color(c.dim))
                .child(
                    text(name)
                        .font(sans(scale::CONTROL, weight::SEMIBOLD))
                        .color(c.strong)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        )
}

/// Renders a Stage 8 `type: "pile"` live stacked note collection (`Objects.dc.html`).
fn pile_card_body(v: V, node: &CanvasNode, _nw: f32, _nh: f32) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let id = node.id.clone();
    let id_deal = id.clone();
    let id_gather = id.clone();
    let label = s.pile_label(node);
    let matches = s.canvas_pile_matches(node);
    let count = matches.len();
    let has_dealt = s
        .canvas
        .doc
        .as_ref()
        .is_some_and(|d| d.nodes.iter().any(|n| n.prop_str("fromPile") == Some(id.as_str())));
    let preview_names = if matches.is_empty() {
        "No matching notes".to_string()
    } else {
        let shown: Vec<&str> = matches.iter().take(3).map(|r| md::base(r)).collect();
        if count > 3 {
            format!("{} and {} more", shown.join(", "), count - 3)
        } else {
            shown.join(", ")
        }
    };
    let badge_bg = c.accent.alpha(if p.dark { 0.22 } else { 0.14 });
    let stack_bar = crate::roles::mix(p.bg, p.ink, if p.dark { 0.12 } else { 0.08 });

    col()
        .key(format!("canvas-pile:{id}"))
        .w_full()
        .h_full()
        .fill(c.bg)
        .child(el().w_full().h(3.0).fill(stack_bar))
        .child(el().w_full().h(1.0).fill(c.hairline))
        .child(
            col()
                .w_full()
                .grow(1.0)
                .px(space::PX_12)
                .py(space::PX_10)
                .gap(space::PX_6)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(space::PX_6)
                        .child(
                            el().px(space::PX_6)
                                .py(2.0)
                                .radius(radius::CONTROL)
                                .fill(badge_bg)
                                .child(
                                    text(label)
                                        .font(sans(scale::SMALL, weight::MEDIUM))
                                        .color(c.accent),
                                ),
                        )
                        .child(el().grow(1.0))
                        .child(
                            text(format!("{count} {}", if count == 1 { "note" } else { "notes" }))
                                .key(format!("canvas-pile-count:{id}"))
                                .font(sans(scale::SMALL, weight::MEDIUM).features(styles::INTER_FEATURES_TNUM))
                                .color(c.strong),
                        ),
                )
                .child(
                    text(preview_names)
                        .key(format!("canvas-pile-names:{id}"))
                        .font(sans(scale::SMALL, weight::REGULAR))
                        .color(c.dim)
                        .wrap()
                        .grow(1.0),
                )
                .child(
                    row()
                        .w_full()
                        .gap(space::PX_6)
                        .child(
                            Button::outline(p, format!("canvas-pile-deal:{id}"), "Deal out")
                                .sm()
                                .on_press(move |s: &mut App, tx: &mut Tx| s.canvas_deal_pile(&id_deal, tx)),
                        )
                        .children(has_dealt.then(|| {
                            Button::ghost(p, format!("canvas-pile-gather:{id}"), "Gather")
                                .sm()
                                .on_press(move |s: &mut App, tx: &mut Tx| s.canvas_gather_pile(&id_gather, tx))
                        })),
                ),
        )
}

/// Read-only view for an unparseable `.canvas` file: names the failing line and displays the raw
/// file text without allowing writes.
fn parse_error_view(v: V, rel: &str, err: &canvas::CanvasParseError) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let raw = s.canvases().get(rel).map(String::as_str).unwrap_or("");
    let err_ink = styles::error_ink(p);
    let banner = row()
        .key("canvas-parse-error")
        .w_full()
        .px(space::PX_16)
        .py(space::PX_10)
        .gap(space::PX_8)
        .center_y()
        .fill(p.err.alpha(if p.dark { 0.14 } else { 0.08 }))
        .border_sides([0.0, 0.0, 1.0, 0.0], p.err.alpha(0.35))
        .border_layout()
        .child(
            text(format!(
                "Could not read canvas (read-only) — line {}: {}",
                err.line, err.message
            ))
            .font(medium(scale::CONTROL))
            .color(err_ink),
        );
    let code_style = mono(scale::MONO_SM, mono_line(scale::MONO_SM));
    let mut lines_col = col()
        .key("canvas-raw-lines")
        .w_full()
        .px(space::PX_16)
        .py(space::PX_16)
        .gap(2.0);
    for (idx, line) in raw.lines().enumerate() {
        let ln = idx + 1;
        let is_bad = ln == err.line;
        let row_el = row()
            .key(format!("canvas-raw-line:{ln}"))
            .w_full()
            .px(space::PX_6)
            .py(1.0)
            .gap(space::PX_12)
            .radius(radius::INNER)
            .fill(if is_bad { p.err.alpha(0.16) } else { Color::TRANSPARENT })
            .child(
                text(format!("{ln:>4}"))
                    .font(code_style)
                    .color(if is_bad { err_ink } else { c.faint }),
            )
            .child(
                text(line.to_string())
                    .font(code_style)
                    .color(if is_bad { c.strong } else { c.text })
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            );
        lines_col = lines_col.child(row_el);
    }
    col()
        .key("canvas-error-view")
        .grow(1.0)
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .fill(p.bg)
        .child(banner)
        .child(
            super::components::panel_scroll("canvas-error-scroll", lines_col)
                .grow(1.0)
                .w_full()
                .min_h(0.0),
        )
}

/// Right panel for a canvas tab (`Show` layer toggles, `The path reads as` + `Save as a note`,
/// and `Nearby` linked vault notes).
pub(super) fn panel(v: V) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::panel(p);
    let counts = s.canvas_show_counts();
    let show = s.canvas.show;
    let path_order = s.canvas_path_order();
    let nearby = s.canvas_nearby_notes();

    let show_row = |key: &'static str, name: &'static str, on: bool, count: usize, toggle: fn(&mut App)| -> El {
        row()
            .key(key)
            .mx(super::panel::INSET)
            .h(size::CONTROL_PANEL)
            .px(super::panel::TEXT_X - super::panel::INSET)
            .gap(space::PX_8)
            .center_y()
            .radius(radius::CONTROL)
            .hover(c.hover)
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut App| toggle(s))
            .child(checkbox_box(p, on))
            .child(
                text(name)
                    .font(sans(scale::CONTROL, weight::REGULAR))
                    .color(if on { c.text } else { c.dim })
                    .truncate()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                text(count.to_string())
                    .font(sans(scale::SMALL, weight::REGULAR).features(styles::INTER_FEATURES_COUNT))
                    .color(c.faint),
            )
    };

    let mut body = col()
        .key("canvas-panel")
        .w_full()
        .pb(space::PX_12)
        .gap(space::PX_2)
        .child(show_row("canvas-show-lines", "Lines you drew", show.drawn_lines, counts[0], |s| {
            s.canvas.show.drawn_lines = !s.canvas.show.drawn_lines;
        }))
        .child(show_row("canvas-show-links", "Links between notes", show.note_links, counts[1], |s| {
            s.canvas.show.note_links = !s.canvas.show.note_links;
        }))
        .child(show_row("canvas-show-lifted", "Lifted blocks", show.lifted_blocks, counts[2], |s| {
            s.canvas.show.lifted_blocks = !s.canvas.show.lifted_blocks;
        }))
        .child(show_row("canvas-show-shapes", "Shapes and stickies", show.shapes_stickies, counts[3], |s| {
            s.canvas.show.shapes_stickies = !s.canvas.show.shapes_stickies;
        }));

    // Stage 8: "THE PATH READS AS" live reading list + "Save as a note".
    if !path_order.is_empty()
        && let Some(doc) = &s.canvas.doc
    {
        body = body.child(
            section_header(p, "THE PATH READS AS", false)
                .pl(super::panel::TEXT_X)
                .pt(super::panel::CAPTION_Y)
                .pb(super::panel::CAPTION_GAP),
        );
        for (idx, nid) in path_order.iter().enumerate() {
            let Some(node) = doc.nodes.iter().find(|n| &n.id == nid) else { continue };
            let (step_txt, _) = s.canvas_path_step_text(node);
            let nid_c = nid.clone();
            body = body.child(
                row()
                    .key(format!("canvas-path-read:{idx}"))
                    .mx(super::panel::INSET)
                    .px(super::panel::TEXT_X - super::panel::INSET)
                    .py(space::PX_4)
                    .gap(space::PX_8)
                    .radius(radius::CONTROL)
                    .hover(c.hover)
                    .cursor(Cursor::Pointer)
                    .on_press(move |s: &mut App| s.canvas_focus_card(&nid_c))
                    .child(
                        text(format!("{}.", idx + 1))
                            .font(sans(scale::SMALL, weight::SEMIBOLD).features(styles::INTER_FEATURES_TNUM))
                            .color(c.accent),
                    )
                    .child(
                        text(step_txt)
                            .font(sans(scale::CONTROL, weight::REGULAR))
                            .color(c.text)
                            .wrap()
                            .grow(1.0)
                            .min_w(0.0),
                    ),
            );
        }
        let icon_ink = Zone::Panel.icon_rest(p);
        body = body.child(
            col()
                .key("canvas-path-actions")
                .w_full()
                .px(super::panel::INSET)
                .pt(space::PX_8)
                .gap(space::PX_6)
                .child(
                    row()
                        .w_full()
                        .gap(space::PX_6)
                        .child(
                            Button::outline(p, "canvas-path-play", "Play")
                                .sm()
                                .zone(Zone::Panel)
                                .leading(icon(&PLAY, 12.0).color(icon_ink))
                                .help("Play path")
                                .on_press(|s: &mut App, tx: &mut Tx| {
                                    s.canvas_play_start(tx);
                                })
                                .grow(1.0)
                                .min_w(0.0),
                        )
                        .child(
                            Button::outline(p, "canvas-path-clear", "Clear")
                                .sm()
                                .zone(Zone::Panel)
                                .leading(icon(&TRASH, 12.0).color(icon_ink))
                                .help("Clear path")
                                .on_press(|s: &mut App, tx: &mut Tx| {
                                    s.canvas_clear_path(tx);
                                })
                                .grow(1.0)
                                .min_w(0.0),
                        ),
                )
                .child(
                    Button::outline(p, "canvas-path-save-note", "Save as note")
                        .sm()
                        .zone(Zone::Panel)
                        .leading(icon(&FILE_PLUS, 12.0).color(icon_ink))
                        .help("Save path as a note")
                        .on_press(|s: &mut App, tx: &mut Tx| {
                            s.canvas_path_save_as_note(tx);
                        })
                        .w_full(),
                ),
        );
    }

    // Stage 8: "NEARBY" — vault notes linking to/from notes currently on the canvas.
    if !nearby.is_empty() {
        body = body.child(
            section_header(p, "NEARBY", false)
                .pl(super::panel::TEXT_X)
                .pt(super::panel::CAPTION_Y)
                .pb(super::panel::CAPTION_GAP),
        );
        for (idx, (rel, reason)) in nearby.into_iter().take(12).enumerate() {
            let name = md::base(&rel).to_string();
            let rel_c = rel.clone();
            body = body.child(
                row()
                    .key(format!("canvas-nearby-add:{idx}"))
                    .mx(super::panel::INSET)
                    .px(super::panel::TEXT_X - super::panel::INSET)
                    .py(space::PX_4)
                    .gap(space::PX_6)
                    .center_y()
                    .radius(radius::CONTROL)
                    .hover(c.hover)
                    .cursor(Cursor::Pointer)
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        let center = s.canvas_view_center_world();
                        s.canvas_place_note_at(&rel_c, center, false, tx);
                    })
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .child(
                                text(name)
                                    .font(sans(scale::CONTROL, weight::REGULAR))
                                    .color(c.text)
                                    .truncate(),
                            )
                            .child(
                                text(reason)
                                    .font(sans(scale::SMALL, weight::REGULAR))
                                    .color(c.faint)
                                    .truncate(),
                            ),
                    )
                    .child(icon(&PLUS, 12.0).color(c.dim)),
            );
        }
    }

    let mut head = row()
        .key("canvas-panel-head")
        .w_full()
        .pl(super::panel::TEXT_X)
        .pr(super::panel::RIGHT)
        .center_y()
        .child(section_header(p, "SHOW", false));
    if v.right_over() {
        head = head.pt(space::PX_12).pb(super::panel::CAPTION_GAP);
    } else {
        head = head.h(super::titlebar::BAR_H);
    }
    let foot = super::outline::outline_footer_bar(v, "canvas-panel-foot", el().grow(1.0));
    super::outline::outline_shell(v, Some(head), body, vec![foot])
}

impl App {
    /// Exports the active canvas to `Attachments/<CanvasName>.png` using Tarn's real offscreen
    /// renderer (`M12`).
    pub fn canvas_export_png(&mut self, dark: bool, tx: &mut Tx) -> Option<String> {
        let rel = self.active_canvas()?.to_string();
        let cname = canvas::canvas_name(&rel).to_string();
        let vault_root = self.vault.as_ref()?.path.clone();
        self.flush_dirty_notes(true);
        self.save_active_canvas();
        let att_dir = vault_root.join(crate::images::ATTACHMENTS);
        let _ = std::fs::create_dir_all(&att_dir);
        let filename = format!("{}.png", md::clean_name(&cname));
        let out_path = att_dir.join(&filename);
        match render_canvas_to_png(&vault_root, &rel, dark, &out_path) {
            Ok(_) => {
                let att_rel = format!("{}/{filename}", crate::images::ATTACHMENTS);
                self.toast(&format!("Exported {att_rel}"), tx);
                Some(att_rel)
            }
            Err(err) => {
                self.toast(&format!("Export failed: {err}"), tx);
                None
            }
        }
    }
}

/// Renders `canvas_rel` inside `vault_root` using Tarn's real Rune offscreen renderer (real live
/// Preview/Map/Board/Source/Edit cards, stickies, shapes, ink, scenes, links, PDF cards, nested
/// canvases, live piles, groups, lines, and labels) and writes a crisp PNG to `out_path` (`M12`).
pub fn render_canvas_to_png(
    vault_root: &std::path::Path,
    canvas_rel: &str,
    dark: bool,
    out_path: &std::path::Path,
) -> Result<(u32, u32), String> {
    let mut app = crate::app::init();
    app.images.start(std::sync::Arc::new(|| {}));
    let mut tx = rune::Tx::default();
    app.persist.settings.theme = if dark { "dark".into() } else { "light".into() };
    app.open_vault(vault_root.to_path_buf(), &mut tx);
    app.open_canvas(canvas_rel, &mut tx);
    if let Some(err) = &app.canvas.parse_error {
        return Err(format!("cannot parse {canvas_rel}: {err}"));
    }
    let Some(doc) = app.canvas.doc.clone() else {
        return Err(format!("canvas not found: {canvas_rel}"));
    };

    let (min_x, min_y, max_x, max_y) = if doc.nodes.is_empty() {
        (0.0f32, 0.0f32, 800.0f32, 500.0f32)
    } else {
        let mut x0 = f32::MAX;
        let mut y0 = f32::MAX;
        let mut x1 = f32::MIN;
        let mut y1 = f32::MIN;
        for n in &doc.nodes {
            x0 = x0.min(n.x as f32);
            y0 = y0.min(n.y as f32);
            x1 = x1.max((n.x + n.width.max(40.0)) as f32);
            y1 = y1.max((n.y + n.height.max(32.0)) as f32);
        }
        (x0, y0, x1, y1)
    };
    let pad = 44.0f32;
    let span_w = (max_x - min_x).max(320.0);
    let span_h = (max_y - min_y).max(200.0);
    let max_logical = 1800.0f32;
    let zoom = (1.0f32)
        .min((max_logical - 2.0 * pad) / span_w)
        .min((max_logical - 2.0 * pad) / span_h)
        .clamp(0.35, 1.0);
    let logical_w = (span_w * zoom + 2.0 * pad).ceil().clamp(480.0, max_logical);
    let logical_h = (span_h * zoom + 2.0 * pad).ceil().clamp(320.0, max_logical);
    let scale = if logical_w * 2.0 <= 3600.0 && logical_h * 2.0 <= 3600.0 { 2.0f32 } else { 1.5f32 };

    app.canvas.stage_rect.set([0.0, 0.0, logical_w, logical_h]);
    app.canvas.selected.clear();
    app.canvas.selected_edge = None;
    app.canvas.stepped_in = None;
    app.set_canvas_camera(crate::canvas_app::CanvasCamera {
        pan: [pad - min_x * zoom, pad - min_y * zoom],
        zoom,
        fitted: true,
    });
    app.canvas_ensure_view_slots();

    let mut rt = rune::Runtime::new(
        app,
        export_view,
        (logical_w, logical_h),
        rune::Env::new(dark, scale),
    );
    for bytes in crate::theme::fonts() {
        rt.add_font(bytes.to_vec());
    }
    rt.set_font_families("Inter Variable", super::styles::ui_mono_name());
    rt.set_font_smoothing(crate::smoothing());
    rt.poll = Some(|s: &mut App, t, tx| s.poll(t, tx));
    rt.frame(0.0);
    rt.frame(0.05);
    rt.state.images.wait_all();
    rt.frame(0.05);
    rt.state.images.wait_all();
    rt.frame(0.05);

    let gpu = rune::render::Gpu::headless();
    let mut renderer = rune::render::Renderer::new(&gpu.device, rune::render::OFFSCREEN_FORMAT);
    rt.set_srgb_blend(renderer.srgb_blend());
    rt.frame(0.05);
    let pw = (logical_w * scale).round().max(1.0) as u32;
    let ph = (logical_h * scale).round().max(1.0) as u32;
    let target = rune::render::Offscreen::new(&gpu.device, pw, ph);
    renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
    let rgba = target.read(&gpu.device);
    rune::render::write_png(out_path, pw, ph, &rgba)
        .map_err(|e| format!("{}: {e}", out_path.display()))?;
    Ok((pw, ph))
}
