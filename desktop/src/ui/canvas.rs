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
    IconButtonSize, InputSize, MINI_BAR_GAP, MINI_BAR_H, MINI_BAR_PX, MINI_BTN, OverviewItem,
    ToggleKind, bar_sep, checkbox_box, choice_pill, dialog_frame, input_focus_ring_when,
    input_frame, mini_bar, popup_frame, section_header, selection_bar, selection_overlay,
};
use super::icons::{
    CANVAS, CHEVRON_DOWN, CHEVRON_RIGHT, CHEVRON_UP, CIRCLE, CLOSE, CODE, COPY, CURSOR, DIAMOND,
    EXTERNAL, FILE_PLUS, FILE_TEXT, FIT, FOLDER, FONT, FONT_SERIF, FRAME_OFF, FRAME_ON, HAND,
    LAYER_BACK, LAYER_BACKWARD, LAYER_FORWARD, LAYER_FRONT, LINE_SEGMENT, MINUS, PLAY, PLUS,
    RECTANGLE, RESET, ROWS, SCRIBBLE, SEARCH, SELECTION_ALL, SIDEBAR_RIGHT, STICKY, STROKE_BOLD,
    STROKE_EXTRA, STROKE_THIN, TRASH,
};
use super::styles::{self, medium, mono, mono_line, sans, scale, weight};
use super::tokens::{Elevation, Zone, radius, size, space};
use crate::app::{App, Mode};
use crate::canvas::{self, CanvasEdge, CanvasNode};
use crate::canvas_app::{
    CanvasDrag, CanvasFillColor, CanvasFont, CanvasFontSize, CanvasFormatSub, CanvasInkColor,
    CanvasLayerOp, CanvasNodeStyle, CanvasStrokeWidth, CanvasTool, LOD_ZOOM, PortSide,
    ResizeHandle, WORLD_HALF, in_group_scope, is_note_path, mode_label, node_text,
    node_view_and_layout,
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

/// Builds a dotted background `Shape` covering `w × h` at spacing `step`.
pub(crate) fn dot_grid_shape(w: f32, h: f32, ox: f32, oy: f32, step: f32, r: f32, color: Color) -> Shape {
    let step = step.max(12.0);
    let mut shape = Shape::new();
    let sx = ((ox % step) + step) % step;
    let sy = ((oy % step) + step) % step;
    let d = r * 2.0;
    let mut y = sy;
    while y < h {
        let mut x = sx;
        while x < w {
            shape = shape.rounded_rect([x - r, y - r, d, d], r, color);
            x += step;
        }
        y += step;
    }
    shape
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
    let mut step = 24.0 * cam.zoom;
    while step < 14.0 {
        step *= 2.0;
    }
    while step > 56.0 {
        step *= 0.5;
    }
    let dots = rune::canvas(dot_grid_shape(vw, vh, cam.pan[0], cam.pan[1], step, 1.25, dot_col))
        .key("canvas-export-dots")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert();

    let mut world = el()
        .key("canvas-export-world")
        .pin(Some(-WORLD_HALF), Some(-WORLD_HALF), None, None)
        .size(WORLD_HALF * 2.0, WORLD_HALF * 2.0)
        .live_offset(&s.canvas.live_pan)
        .live_scale(&s.canvas.live_zoom);

    let folded_hidden = s.canvas_folded_member_ids();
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
        world = world.child(card_el(v, node, doc, cam.zoom, step_num));
    }
    let (lines_shape, edge_labels) = build_edges_layer(v, doc);
    world = world.child(
        rune::canvas(lines_shape)
            .key("canvas-export-lines")
            .pin(Some(0.0), Some(0.0), None, None)
            .size(WORLD_HALF * 2.0, WORLD_HALF * 2.0)
            .paint_order(8)
            .inert(),
    );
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

    // Dot grid spacing adapts smoothly to zoom; geometry is pan-invariant and shifted on the GPU
    // by `live_dot_pan` so panning never needs a CPU rebuild (`N1`).
    let step = App::canvas_dot_step(cam.zoom);
    let bg = crate::roles::mix(p.bg, p.ink, if p.dark { 0.03 } else { 0.025 });
    let dot_col = if p.dark {
        p.line.alpha(0.55)
    } else {
        crate::roles::mix(p.bg, p.ink, 0.22)
    };
    let dots = rune::canvas(dot_grid_shape(
        sw + step * 2.0,
        sh + step * 2.0,
        0.0,
        0.0,
        step,
        1.25,
        dot_col,
    ))
    .key("canvas-dots")
    .pin(Some(0.0), Some(0.0), None, None)
    .size(sw + step * 2.0, sh + step * 2.0)
    .live_offset(&s.canvas.live_dot_pan)
    .inert();

    // Visible world bounding box + cull margin (`N1`, `S1`, `MF4`):
    // Cull at EVERY card count ("Only cards near the visible area and large enough to read are
    // live"), keeping a viewport margin reused across live-only pan frames until
    // `canvas_pan_can_live_only()` detects the camera reaching the margin edge and triggers one
    // rebuild to shift the window.
    let vis = s.canvas_visible_world();
    let existing = s.canvas_pan_can_live_only().then(|| s.canvas.cull_bounds.get()).flatten();
    let cull_rect = Some(existing.unwrap_or_else(|| {
        let z = cam.zoom.max(0.2);
        let mx = (vis[2] * 0.25).clamp(200.0 / z, 360.0 / z);
        let my = (vis[3] * 0.25).clamp(200.0 / z, 360.0 / z);
        let nb = [vis[0] - mx, vis[1] - my, vis[0] + vis[2] + mx, vis[1] + vis[3] + my];
        s.canvas.cull_bounds.set(Some(nb));
        nb
    }));

    let mut world = el()
        .key("canvas-world")
        .pin(Some(-WORLD_HALF), Some(-WORLD_HALF), None, None)
        .size(WORLD_HALF * 2.0, WORLD_HALF * 2.0)
        .live_offset(&s.canvas.live_pan)
        .live_scale(&s.canvas.live_zoom);

    // 1. Groups (behind cards); S12: folded groups hide their members.
    let folded_hidden = s.canvas_folded_member_ids();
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
        world = world.child(card_el(v, node, doc, cam.zoom, step_num));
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
    let (lines_shape, edge_labels) = build_edges_layer(v, doc);
    world = world.child(
        rune::canvas(lines_shape)
            .key("canvas-lines")
            .pin(Some(0.0), Some(0.0), None, None)
            .size(WORLD_HALF * 2.0, WORLD_HALF * 2.0)
            .paint_order(8)
            .inert(),
    );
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
        .on_secondary_press(|s: &mut App, at, tx: &mut Tx| {
            s.canvas_open_empty_menu((at.x, at.y), tx);
        })
        .on_drop_files(|s: &mut App, files, tx: &mut Tx| {
            s.canvas_drop_files(files, None, tx);
        })
        .child(dots)
        .child(world);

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

    // Standard Quire floating `mini_bar` for Canvas tools (same component family as Map & Preview).
    let tool_btn = |key: &'static str, glyph: &'static rune::Icon, help: &'static str, active: bool, run: fn(&mut App, &mut Tx)| {
        IconButton::new(p, key, glyph, help)
            .size(IconButtonSize::Sm)
            .zone(Zone::Page)
            .inner_radius()
            .toggle(ToggleKind::Radio(active))
            .cursor_pointer(true)
            .focus_stop()
            .on_press(run)
    };
    let act_btn = |key: &'static str, glyph: &'static rune::Icon, help: &'static str, run: fn(&mut App, &mut Tx)| {
        IconButton::new(p, key, glyph, help)
            .size(IconButtonSize::Sm)
            .zone(Zone::Page)
            .inner_radius()
            .cursor_pointer(true)
            .focus_stop()
            .on_press(run)
    };
    let toolbar = mini_bar(p, "canvas-toolbar")
        .label("Canvas tools")
        .child(tool_btn("canvas-tool-select", &CURSOR, "Select (V)", s.canvas.tool == CanvasTool::Select, |s, _| {
            s.canvas.tool = CanvasTool::Select;
            s.canvas.connect_from = None;
        }))
        .child(tool_btn("canvas-tool-hand", &HAND, "Move canvas (H)", s.canvas.tool == CanvasTool::Hand, |s, _| {
            s.canvas.tool = CanvasTool::Hand;
            s.canvas.connect_from = None;
        }))
        .child(bar_sep(p, "canvas-tb-sep-1", 14.0).mx(2.0))
        .child(act_btn("canvas-tool-note", &FILE_PLUS, "New note (N)", |s, tx| s.canvas_new_note(tx)))
        .child(act_btn("canvas-tool-text", &FILE_TEXT, "Text card (T)", |s, tx| {
            let center = s.canvas_view_center_world();
            s.canvas_new_text_card(center, "", true, tx);
        }))
        .child(act_btn("canvas-tool-sticky", &STICKY, "Sticky note (S)", |s, tx| {
            let center = s.canvas_view_center_world();
            s.canvas_new_sticky(center, "sand", true, tx);
        }))
        .child(bar_sep(p, "canvas-tb-sep-2", 14.0).mx(2.0))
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
            s.canvas.connect_from = None;
        }))
        .child(tool_btn("canvas-tool-pen", &SCRIBBLE, "Freehand pen (P)", s.canvas.tool == CanvasTool::Pen, |s, _| {
            s.canvas.tool = CanvasTool::Pen;
            s.canvas.connect_from = None;
        }))
        .child(tool_btn("canvas-tool-connect", &LINE_SEGMENT, "Connect (C)", s.canvas.tool == CanvasTool::Connect, |s, _| {
            s.canvas.tool = CanvasTool::Connect;
            s.canvas.connect_from = s.canvas.selected.last().cloned();
        }))
        .child(bar_sep(p, "canvas-tb-sep-3", 14.0).mx(2.0))
        .child(act_btn("canvas-tool-insert", &PLUS, "Insert (I)", |s, tx| s.canvas_open_insert(tx)));
    let tb_w = 11.0 * MINI_BTN + 10.0 * MINI_BAR_GAP + 3.0 * 7.0 + 2.0 * MINI_BAR_PX;
    let narrow_bottom = sw < 420.0 + tb_w;
    let stack_zoom_hud = sw < tb_w + 196.0;

    // Floating Overview minimap (bottom-left; stacks cleanly above the bottom bar on narrow windows).
    if !doc.nodes.is_empty() {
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
        let ov_bottom = if narrow_bottom { 64.0 } else { space::PX_16 };
        let overview = CanvasOverview::new(p, "canvas-overview", items, vis)
            .size(ov_size)
            .live_viewport(&s.canvas.live_ov_pan, |xf| {
                s.canvas.ov_xform.set(Some(xf));
                s.sync_canvas_live(cam);
            })
            .on_pan(|s: &mut App, world, tx: &mut Tx| s.canvas_center_on_world(world, tx))
            .el();
        stage = stage.child(
            el().pin(Some(space::PX_16), None, None, Some(ov_bottom))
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
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(52.0))
                .paint_order(52)
                .child(bar),
        );
    }

    if let Some(fmt) = format_minibar(v, doc, sw, sh) {
        stage = stage.child(fmt);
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
                .pin(Some(0.0), None, Some(0.0), Some(space::PX_16))
                .justify_center()
                .paint_order(60)
                .child(hud),
        );
    } else if narrow_bottom {
        stage = stage.child(
            el().pin(Some(space::PX_16), None, None, Some(space::PX_16))
                .paint_order(50)
                .child(toolbar),
        );
    } else {
        stage = stage.child(
            row()
                .pin(Some(0.0), None, Some(0.0), Some(space::PX_16))
                .justify_center()
                .paint_order(50)
                .child(toolbar),
        );
    }

    // Standard Quire bottom-right zoom pill (same `mini_bar` + `IconButton(Sm)` + `bar_sep` as Map's `zoom_hud`).
    let pct_num = (cam.zoom * 100.0).round() as i32;
    let pct = format!("{pct_num}%");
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
            IconButton::text(p, "canvas-zoom-pct", pct.clone(), "Reset zoom to 100%")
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
        .child(zoom_icon("canvas-zoom-reset", &RESET, "Zoom 100%", pct_num == 100, |s, tx| s.canvas_zoom_reset(tx)))
        .child(zoom_icon("canvas-fit", &FIT, "Fit to view", false, |s, tx| s.canvas_fit_glide(true, tx)));
    let zoom_bottom = if stack_zoom_hud { 50.0 } else { space::PX_16 };
    stage = stage.child(
        el().pin(None, None, Some(space::PX_16), Some(zoom_bottom))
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
            .py(space::PX_6)
            .gap(space::PX_6)
            .center_y()
            .radius(radius::FIELD)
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
            el().pin(None, Some(space::PX_12), Some(space::PX_16), None)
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
    let body_h = (ph - 40.0).max(160.0);
    let spec = NoteViewSpec::peek(pv.file.clone(), pv.mode, pv.layout, [pw, body_h]);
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
        .h(40.0)
        .px(space::PX_12)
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
    let spec = NoteViewSpec::beside(bv.file.clone(), bv.mode, bv.layout, [bw, body_h]);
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
    let fill = crate::roles::mix(p.bg, p.ink, if p.dark { 0.06 } else { 0.045 }).alpha(if active_scope || folded { 0.9 } else { 0.72 });
    let border_col = if selected || active_scope { c.accent } else { c.hairline };
    let border_w = if selected || active_scope { 1.5 } else { 1.0 };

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
        .radius(radius::DIALOG)
        .fill(fill)
        .border(border_w, border_col)
        .border_layout()
        .opacity(if in_scope { 1.0 } else { 0.32 })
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
    let ports: [(PortSide, &'static str, Option<f32>, Option<f32>, Option<f32>, Option<f32>); 4] = [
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

/// Visual height of `n` (a folded group shrinks to a 36 pt pill, `N12`).
fn effective_node_height(n: &CanvasNode) -> f32 {
    if n.kind == "group" && n.prop_bool("folded") == Some(true) {
        36.0
    } else {
        n.height as f32
    }
}

/// Computes nearest port anchors `(from_pt, to_pt, ctrl1, ctrl2)` between two boxes in world space.
fn route_bezier(a: &CanvasNode, b: &CanvasNode) -> ([f32; 2], [f32; 2], [f32; 2], [f32; 2]) {
    let ah = effective_node_height(a);
    let bh = effective_node_height(b);
    let ac = [(a.x + a.width * 0.5) as f32, a.y as f32 + ah * 0.5];
    let bc = [(b.x + b.width * 0.5) as f32, b.y as f32 + bh * 0.5];
    let dx = bc[0] - ac[0];
    let dy = bc[1] - ac[1];
    let (p0, dir0, p1, dir1) = if dx.abs() >= dy.abs() {
        if dx >= 0.0 {
            ([(a.x + a.width) as f32, ac[1]], [1.0, 0.0], [b.x as f32, bc[1]], [-1.0, 0.0])
        } else {
            ([a.x as f32, ac[1]], [-1.0, 0.0], [(b.x + b.width) as f32, bc[1]], [1.0, 0.0])
        }
    } else if dy >= 0.0 {
        ([ac[0], a.y as f32 + ah], [0.0, 1.0], [bc[0], b.y as f32], [0.0, -1.0])
    } else {
        ([ac[0], a.y as f32], [0.0, -1.0], [bc[0], b.y as f32 + bh], [0.0, 1.0])
    };
    let dist = (p1[0] - p0[0]).hypot(p1[1] - p0[1]);
    let pull = (dist * 0.35).clamp(28.0, 120.0);
    let c0 = [p0[0] + dir0[0] * pull, p0[1] + dir0[1] * pull];
    let c1 = [p1[0] + dir1[0] * pull, p1[1] + dir1[1] * pull];
    (p0, p1, c0, c1)
}

/// Samples a cubic Bézier curve + arrowhead into `shape` in world-plane coordinates (`+ WORLD_HALF`).
/// Deterministic seeded hand-drawn polyline stroke (`SPEC.md` decision 5: Settings -> Appearance).
/// Uses low-frequency smooth wave perturbation scaled by curve length so short curves never scribble.
fn stroke_styled(
    mut s: Shape,
    pts: Vec<[f32; 2]>,
    width: f32,
    col: Color,
    sketchy: bool,
    seed: u64,
) -> Shape {
    if !sketchy || pts.len() < 2 {
        return s.stroke(pts, width, col);
    }
    let total_len: f32 = pts
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    let amp = (total_len * 0.0085).clamp(0.25, 1.25);
    let hash_f = |k: u64| -> f32 {
        let mut h = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ k.wrapping_mul(0x517c_c1b7_2722_0a95);
        h ^= h >> 30;
        h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        h ^= h >> 27;
        ((h & 0xffff) as f32 / 65535.0) * 2.0 - 1.0
    };
    let perturb = |pass: u64, scale: f32| -> Vec<[f32; 2]> {
        let f1 = hash_f(pass * 17 + 1);
        let f2 = hash_f(pass * 17 + 2);
        let ph1 = hash_f(pass * 17 + 3) * std::f32::consts::PI;
        let ph2 = hash_f(pass * 17 + 4) * std::f32::consts::PI;
        let n = (pts.len() - 1).max(1) as f32;
        pts.iter()
            .enumerate()
            .map(|(i, pt)| {
                let t = i as f32 / n;
                let env = (t * std::f32::consts::PI).sin();
                let dx = env * amp * scale * (0.65 * (t * std::f32::consts::TAU + ph1).sin() * f1 + 0.35 * (t * 2.0 * std::f32::consts::TAU + ph2).cos());
                let dy = env * amp * scale * (0.65 * (t * std::f32::consts::TAU + ph2).cos() * f2 + 0.35 * (t * 2.0 * std::f32::consts::TAU + ph1).sin());
                [pt[0] + dx, pt[1] + dy]
            })
            .collect()
    };
    let p1 = perturb(1, 1.0);
    let p2 = perturb(2, 0.7);
    s = s.stroke(p1, width, col);
    s.stroke(p2, (width * 0.72).max(0.8), col.alpha(0.55))
}

fn id_seed(id: &str) -> u64 {
    id.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

fn push_bezier_arrow_styled(
    shape: Shape,
    p0: [f32; 2],
    c0: [f32; 2],
    c1: [f32; 2],
    p1: [f32; 2],
    width: f32,
    col: Color,
    sketchy: bool,
    seed: u64,
) -> (Shape, [f32; 2]) {
    let steps = 22usize;
    let mut pts = Vec::with_capacity(steps + 1);
    let mut mid = p0;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let u = 1.0 - t;
        let x = u * u * u * p0[0] + 3.0 * u * u * t * c0[0] + 3.0 * u * t * t * c1[0] + t * t * t * p1[0];
        let y = u * u * u * p0[1] + 3.0 * u * u * t * c0[1] + 3.0 * u * t * t * c1[1] + t * t * t * p1[1];
        if i == steps / 2 {
            mid = [x, y];
        }
        pts.push([x + WORLD_HALF, y + WORLD_HALF]);
    }
    let mut s = stroke_styled(shape, pts, width, col, sketchy, seed);
    let tx = p1[0] - c1[0];
    let ty = p1[1] - c1[1];
    let len = tx.hypot(ty).max(1e-3);
    let ux = tx / len;
    let uy = ty / len;
    let head = 7.5;
    let wing = 4.2;
    let tip = [p1[0] + WORLD_HALF, p1[1] + WORLD_HALF];
    let left = [tip[0] - ux * head - uy * wing, tip[1] - uy * head + ux * wing];
    let right = [tip[0] - ux * head + uy * wing, tip[1] - uy * head - ux * wing];
    s = s.stroke(vec![left, tip, right], width, col);
    (s, mid)
}

fn push_bezier_arrow(shape: Shape, p0: [f32; 2], c0: [f32; 2], c1: [f32; 2], p1: [f32; 2], width: f32, col: Color) -> (Shape, [f32; 2]) {
    push_bezier_arrow_styled(shape, p0, c0, c1, p1, width, col, false, 0)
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

/// Computes the world Y coordinate of 0-based `line` inside `node` from the view's real laid-out
/// geometry (`S3`, `m5`). Clamps inside the card body so lines stay anchored to the card edge even
/// when scrolled past the viewport. Returns `None` when the block is not laid out yet.
fn line_anchor_y(s: &App, node: &CanvasNode, line: usize) -> Option<f32> {
    let local = s.canvas_block_local_rect(node, line)?;
    let mid_local_y = local[1] + local[3] * 0.5;
    let body_top = CARD_HEADER_H + 6.0;
    let body_bot = (node.height as f32 - 6.0).max(body_top);
    Some(node.y as f32 + mid_local_y.clamp(body_top, body_bot))
}

/// Computes the world Y coordinate of a resolved block inside `node`, for lines anchored to a block.
fn block_anchor_y(s: &App, node: &CanvasNode, bref: &canvas::BlockRef) -> Option<f32> {
    let rel = node.file.as_deref()?;
    let canvas::ResolvedBlock::Exact(ib) = s.canvas_resolve_block_cached(rel, bref) else {
        return None;
    };
    line_anchor_y(s, node, ib.lines.start)
}

/// Routes a bezier between two nodes, optionally anchoring endpoints to resolved `BlockRef` heights.
fn route_bezier_blocks(
    s: &App,
    a: &CanvasNode,
    b: &CanvasNode,
    from_block: Option<&canvas::BlockRef>,
    to_block: Option<&canvas::BlockRef>,
) -> ([f32; 2], [f32; 2], [f32; 2], [f32; 2]) {
    let (mut p0, mut p1, mut c0, mut c1) = route_bezier(a, b);
    if let Some(fb) = from_block
        && a.blocks().is_none()
        && let Some(ay) = block_anchor_y(s, a, fb)
    {
        let dy = ay - p0[1];
        p0[1] = ay;
        c0[1] += dy * 0.6;
    }
    if let Some(tb) = to_block
        && b.blocks().is_none()
        && let Some(by) = block_anchor_y(s, b, tb)
    {
        let dy = by - p1[1];
        p1[1] = by;
        c1[1] += dy * 0.6;
    }
    (p0, p1, c0, c1)
}

/// Builds the vector `Shape` for all visible canvas lines (auto wikilinks + user edges + trails home
/// + live drag) plus interactive label/midpoint pills for user-drawn edges.
fn build_edges_layer(v: V, doc: &canvas::CanvasDoc) -> (Shape, Vec<El>) {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let mut shape = Shape::new();
    let mut labels = Vec::new();
    let folded_hidden = s.canvas_folded_member_ids();

    // 1. Auto-drawn [[wikilink]] lines between notes currently on the canvas (`m5`: start at the
    // real laid-out rect of the line containing `[[link]]`; `S18`: cached per vault epoch).
    if s.canvas.show.note_links {
        let link_col = c.accent.alpha(if p.dark { 0.55 } else { 0.45 });
        for (from_id, to_id, link_line) in s.canvas_wikilinks_with_lines() {
            if folded_hidden.contains(&from_id) || folded_hidden.contains(&to_id) {
                continue;
            }
            let (Some(a), Some(b)) = (
                doc.nodes.iter().find(|n| n.id == from_id),
                doc.nodes.iter().find(|n| n.id == to_id),
            ) else {
                continue;
            };
            let (mut p0, p1, mut c0, c1) = route_bezier(a, b);
            if let Some(line) = link_line
                && a.blocks().is_none()
                && let Some(ay) = line_anchor_y(s, a, line)
            {
                let dy = ay - p0[1];
                p0[1] = ay;
                c0[1] += dy * 0.6;
            }
            (shape, _) = push_bezier_arrow(shape, p0, c0, c1, p1, 1.5, link_col);
        }
    }

    // 1b. Stage 6: Faint dashed trails home from lifted cards back to their source note cards.
    if s.canvas.show.lifted_blocks {
        let trail_col = c.faint.alpha(if p.dark { 0.55 } else { 0.65 });
        for lifted in &doc.nodes {
            if folded_hidden.contains(&lifted.id) {
                continue;
            }
            let Some(brefs) = lifted.blocks() else { continue };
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
            let (p0, p1, c0, c1) = route_bezier_blocks(s, src, lifted, brefs.first(), None);
            shape = push_dashed_bezier(shape, p0, c0, c1, p1, 1.3, trail_col);
        }
    }

    // 2. User-drawn edges + interactive labels (supporting block-anchored `fromBlock`/`toBlock`
    // and Settings -> Appearance Crisp vs Hand-drawn style).
    let sketchy = s.settings().canvas_sketchy;
    if s.canvas.show.drawn_lines {
        for edge in &doc.edges {
            if folded_hidden.contains(&edge.from) || folded_hidden.contains(&edge.to) {
                continue;
            }
            let (Some(a), Some(b)) = (
                doc.nodes.iter().find(|n| n.id == edge.from),
                doc.nodes.iter().find(|n| n.id == edge.to),
            ) else {
                continue;
            };
            let is_path = edge.is_path();
            let is_sel = s.canvas.selected_edge.as_deref() == Some(edge.id.as_str());
            let col = if is_sel || is_path { c.accent } else { c.dim };
            let lw = if is_sel || is_path { 2.0 } else { 1.5 };
            let fb = edge.from_block();
            let tb = edge.to_block();
            let (p0, p1, c0, c1) = route_bezier_blocks(s, a, b, fb.as_ref(), tb.as_ref());
            let mid;
            (shape, mid) = push_bezier_arrow_styled(shape, p0, c0, c1, p1, lw, col, sketchy, id_seed(&edge.id));
            labels.push(edge_label_el(v, edge, mid, is_sel));
        }
    }

    // 3. Active rubber-band connect preview while dragging from a ConnectionDot.
    if let Some(CanvasDrag::Connect { from_world, cur_world, .. }) = &s.canvas.drag {
        let dx = cur_world[0] - from_world[0];
        let c0 = [from_world[0] + dx * 0.4, from_world[1]];
        let c1 = [cur_world[0] - dx * 0.4, cur_world[1]];
        (shape, _) = push_bezier_arrow(shape, *from_world, c0, c1, *cur_world, 2.0, c.accent);
    }

    (shape, labels)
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
    let pill = if has_text {
        let tw = rune::text::measure(&edge.label, &[], sans(scale::SMALL, weight::MEDIUM), None).0;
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
            .child(text(edge.label.clone()).font(sans(scale::SMALL, weight::MEDIUM)).color(if selected { c.accent } else { c.dim }))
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
fn card_el(v: V, node: &CanvasNode, doc: &canvas::CanvasDoc, zoom: f32, step_num: Option<usize>) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let id = node.id.clone();
    let nx = node.x as f32;
    let ny = node.y as f32;
    let is_sticky = node.kind == "text" && node.prop_bool("sticky") == Some(true);
    let style = CanvasNodeStyle::from_node(node);
    let is_frameless = !style.framed;
    let is_shape_or_ink = matches!(node.kind.as_str(), "shape" | "ink");
    let nw = (node.width as f32).max(if is_shape_or_ink { 28.0 } else { 60.0 });
    let nh = (node.height as f32).max(if is_shape_or_ink { 28.0 } else { 48.0 });
    let selected = s.canvas.is_selected(&id);
    let single_sel = selected && s.canvas.selected.len() == 1;
    let stepped_in = s.canvas.stepped_in.as_deref() == Some(id.as_str());
    let editing_this = s.canvas.editing_text.as_ref().is_some_and(|(eid, _, _)| eid == &id)
        || s.canvas.lifted_edit_session.as_ref().is_some_and(|sess| sess.card_id == id);
    let connect_src = s.canvas.connect_from.as_deref() == Some(id.as_str());
    let connect_hover = matches!(&s.canvas.drag, Some(CanvasDrag::Connect { hover_target: Some(t), .. }) if t == &id);
    let in_scope = in_group_scope(doc, &id, &s.canvas.group_scope);
    let find_active = s.canvas.find_open && !s.canvas.find_query.text.trim().is_empty();
    let find_hit = !find_active || s.canvas.find_hits.iter().any(|h| h == &id);
    let card_opacity = if !in_scope {
        0.32
    } else if !find_hit {
        0.38
    } else {
        1.0
    };
    let draw_or_pan_tool = s.canvas.space_held
        || matches!(s.canvas.tool, CanvasTool::Pen | CanvasTool::Shape(_) | CanvasTool::Hand);
    let border_col = if stepped_in || selected || connect_src || connect_hover || editing_this {
        c.accent
    } else if is_frameless || is_sticky {
        Color::TRANSPARENT
    } else {
        c.hairline
    };
    let border_w = if stepped_in || connect_hover || editing_this {
        2.0
    } else if selected || connect_src {
        1.5
    } else if is_frameless || is_sticky {
        0.0
    } else {
        1.0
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
        "file" => file_card_body(v, node, doc, nw, nh, zoom, stepped_in, style, card_fill),
        "text" => text_card_body(v, node, nw, nh, zoom, style),
        "shape" => shape_card_body(v, node, nw, nh, zoom, style),
        "ink" => ink_card_body(v, node, nw, nh, style),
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

    let card_radius = if is_sticky { 4.0 } else { radius::FIELD };
    let mut card_base = el()
        .key(format!("canvas-card:{id}"))
        .pin(Some(nx + WORLD_HALF), Some(ny + WORLD_HALF), None, None)
        .size(nw, nh)
        .radius(card_radius)
        .fill(card_fill)
        .border(border_w, border_col)
        .border_layout()
        .opacity(card_opacity)
        .paint_order(if stepped_in { 25 } else { 10 })
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(card_radius)
                .clip_rounded(if is_shape_or_ink { 0.0 } else { card_radius })
                .child(inner),
        );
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

    // Resize handles & 4 ConnectionDot ports on a single selected card when not stepped in.
    if single_sel && !stepped_in && !editing_this {
        card = attach_connection_dots(card, p, &id, nw, nh, connect_src);
        let hs = (10.0 / zoom.max(0.4)).clamp(8.0, 18.0);
        let half = hs * 0.5;
        let handles: [(ResizeHandle, &'static str, Cursor, Option<f32>, Option<f32>, Option<f32>, Option<f32>); 4] = [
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
/// or missing-note recovery card, with LOD title-only mode below `LOD_ZOOM` (`0.35`).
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

    // LOD below 35% zoom: crisp card showing note title at a readable screen-compensated size.
    if zoom < LOD_ZOOM {
        let title_px = (13.5 / zoom.max(0.12)).clamp(14.0, 44.0);
        let (mode, _) = node_view_and_layout(node);
        return col()
            .key(format!("canvas-lod:{}", node.id))
            .w_full()
            .h_full()
            .fill(c.bg)
            .px(16.0)
            .py(14.0)
            .center()
            .gap(8.0)
            .child(
                text(display_name)
                    .font(sans(title_px, weight::SEMIBOLD))
                    .color(c.strong)
                    .wrap(),
            )
            .children(is_note_path(rel).then(|| {
                text(mode_label(mode))
                    .font(sans((10.5 / zoom.max(0.15)).clamp(11.0, 26.0), weight::REGULAR))
                    .color(c.faint)
            }));
    }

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

    // Live Quire note view (`Source`, `Edit`, `Preview`, `Map`, `Board` in any layout!).
    let (mode, layout) = node_view_and_layout(node);
    let view_h = (nh - CARD_HEADER_H).max(40.0);
    let mut spec = NoteViewSpec::card(node.id.clone(), rel.to_string(), mode, layout, [nw, view_h]);
    spec.zoom = zoom;
    spec.interactive = stepped_in;
    spec.branch_only = lifted_map_branch;
    if style.font_explicit {
        spec.font_override = Some(style.font);
    }
    if style.size_explicit {
        spec.size_override = Some(style.font_size.px());
    }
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
    let live_view = super::note_view::render(v, &spec);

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
    if style.size_explicit {
        spec.size_override = Some(style.font_size.px());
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

/// Renders a `type: "text"` card: inline `text_input` when editing, else rendered Quire Markdown
/// styled with the node's chosen font, size, and ink color.
fn text_card_body(v: V, node: &CanvasNode, nw: f32, _nh: f32, zoom: f32, style: CanvasNodeStyle) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let raw = node_text(node);
    let ink = canvas_ink_color(p, style.text_color);
    let text_col = ink.unwrap_or(c.text);
    let font_px = style.font_size.px();

    if zoom < LOD_ZOOM {
        let first = raw.lines().find(|l| !l.trim().is_empty()).unwrap_or("Text card");
        let title_px = (12.5 / zoom.max(0.12)).clamp(13.0, 38.0);
        return el()
            .w_full()
            .h_full()
            .px(12.0)
            .py(10.0)
            .center()
            .child(
                text(first.to_string())
                    .font(styles::canvas_text(style.font, title_px, weight::MEDIUM))
                    .color(ink.unwrap_or(c.strong))
                    .wrap(),
            );
    }

    if let Some((eid, ed, _)) = &s.canvas.editing_text
        && eid == &node.id
    {
        let field = text_input(ed, styles::canvas_text(style.font, font_px, weight::REGULAR))
            .key(format!("canvas-text-edit:{}", node.id))
            .w_full()
            .h_full()
            .color(text_col)
            .hint("Write something…", c.faint)
            .caret(c.accent, c.selection)
            .on_edit(|s: &mut App| s.canvas_text_edit_mut())
            .on_input_change(|s: &mut App, _| s.canvas_sync_text_edit())
            .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
                if ev.key == Key::Escape && ev.mods == Mods::default() {
                    s.canvas_commit_text_edit();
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
            .px(space::PX_12)
            .py(space::PX_10)
            .child(field);
    }

    if raw.trim().is_empty() {
        return el()
            .w_full()
            .h_full()
            .px(space::PX_12)
            .py(space::PX_10)
            .child(
                text("Double-click to write…")
                    .font(styles::canvas_text(style.font, font_px, weight::REGULAR))
                    .color(c.faint),
            );
    }

    el().w_full()
        .h_full()
        .px(space::PX_12)
        .py(space::PX_10)
        .clip_rounded(0.0)
        .child(super::preview::render_markdown_styled(
            v,
            format!("canvas-text-md:{}", node.id),
            raw,
            (nw - 24.0).max(80.0),
            style.font,
            font_px,
            ink,
        ))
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

/// Renders a Stage 7 `type: "shape"` (`rect`, `ellipse`, `diamond`), crisp or hand-drawn per Settings,
/// honoring per-node stroke color, stroke width, fill color, font, and font size.
fn shape_card_body(v: V, node: &CanvasNode, nw: f32, nh: f32, _zoom: f32, style: CanvasNodeStyle) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::new(p);
    let kind = node.prop_str("shape").unwrap_or("rect");
    let sketchy = s.settings().canvas_sketchy;
    let seed = id_seed(&node.id);
    let fill_col = canvas_fill_color(p, style.fill_color);
    let ink = canvas_ink_color(p, style.text_color);
    let stroke_col = ink.unwrap_or(c.dim);
    let label_col = ink.unwrap_or(c.strong);
    let stroke_w = if kind == "line" { style.stroke_width.px() + 0.5 } else { style.stroke_width.px() };
    let pad = (stroke_w * 0.5 + 2.0).max(3.0);
    let x0 = pad;
    let y0 = pad;
    let x1 = (nw - pad).max(pad + 8.0);
    let y1 = (nh - pad).max(pad + 8.0);
    let cx = (x0 + x1) * 0.5;
    let cy = (y0 + y1) * 0.5;

    let mut shape = Shape::new();
    let pts: Vec<[f32; 2]> = match kind {
        "line" => {
            let flip = node.prop_bool("flip") == Some(true);
            if flip {
                vec![[x0, y1], [x1, y0]]
            } else if (y1 - y0).abs() <= 44.0 {
                vec![[x0, cy], [x1, cy]]
            } else {
                vec![[x0, y0], [x1, y1]]
            }
        }
        "diamond" => vec![[cx, y0], [x1, cy], [cx, y1], [x0, cy], [cx, y0]],
        "ellipse" => {
            let rx = (x1 - x0) * 0.5;
            let ry = (y1 - y0) * 0.5;
            const SEG: usize = 36;
            (0..=SEG)
                .map(|i| {
                    let a = (i as f32 / SEG as f32) * std::f32::consts::TAU;
                    [cx + rx * a.cos(), cy + ry * a.sin()]
                })
                .collect()
        }
        _ => vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]],
    };
    if kind != "line" && pts.len() >= 4 && style.fill_color != CanvasFillColor::Transparent {
        shape = shape.fill(pts[..pts.len() - 1].to_vec(), fill_col);
    }
    shape = stroke_styled(shape, pts, stroke_w, stroke_col, sketchy, seed);

    let font_px = style.font_size.px();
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
            .wrap()
    };

    el().key(format!("canvas-shape:{}", node.id))
        .w_full()
        .h_full()
        .child(
            rune::canvas(shape)
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .inert(),
        )
        .child(
            el().pin(Some(14.0), Some(8.0), Some(14.0), Some(8.0))
                .center()
                .child(label_el),
        )
}

/// Renders a Stage 7 `type: "ink"` freehand pen stroke saved in `props.points`.
fn ink_card_body(v: V, node: &CanvasNode, nw: f32, nh: f32, style: CanvasNodeStyle) -> El {
    let p = v.p;
    let c = Roles::new(p);
    let mut pts = Vec::new();
    if let Some(arr) = node.props.get("points").and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(pair) = item.as_array()
                && pair.len() >= 2
                && let (Some(x), Some(y)) = (pair[0].as_f64(), pair[1].as_f64())
            {
                pts.push([x as f32, y as f32]);
            }
        }
    }
    let stroke_col = canvas_ink_color(p, style.text_color).unwrap_or(c.accent);
    let mut shape = Shape::new();
    if pts.len() >= 2 {
        shape = shape.stroke(pts, style.stroke_width.ink_px(), stroke_col);
    }
    el().key(format!("canvas-ink:{}", node.id))
        .size(nw, nh)
        .child(rune::canvas(shape).size(nw, nh).inert())
}

fn ink_swatch_dot(p: &crate::theme::Pal, ink: CanvasInkColor, side: f32) -> El {
    let c = Roles::new(p);
    let col = canvas_ink_color(p, ink).unwrap_or(c.strong);
    el().size(side, side)
        .radius(radius::INNER)
        .fill(col)
        .border(1.0, c.hairline)
}

fn fill_swatch_dot(p: &crate::theme::Pal, fill: CanvasFillColor, side: f32) -> El {
    let c = Roles::new(p);
    if fill == CanvasFillColor::Transparent {
        let mut slash = Shape::new();
        let pad = (side * 0.16).max(2.0);
        slash = slash.stroke(vec![[pad, side - pad], [side - pad, pad]], 1.2, c.dim);
        el().size(side, side)
            .radius(radius::INNER)
            .fill(p.bg)
            .border(1.0, c.hairline)
            .child(rune::canvas(slash).size(side, side).inert())
    } else {
        el().size(side, side)
            .radius(radius::INNER)
            .fill(canvas_fill_color(p, fill))
            .border(1.0, c.hairline)
    }
}

/// Standard Quire floating `mini_bar` for formatting, layers, and actions anchored below the
/// selected canvas element(s). Flips above the element when its bottom sits below the window
/// clearance, and opens a matching sub-`mini_bar` when a formatting option icon is clicked.
fn format_minibar(v: V, doc: &canvas::CanvasDoc, stage_w: f32, stage_h: f32) -> Option<El> {
    let s = v.s;
    if s.canvas.selected.is_empty()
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
    if selected_nodes.is_empty() {
        s.canvas.fmt_anchor.set(None);
        return None;
    }

    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for n in &selected_nodes {
        let nx = n.x as f32;
        let ny = n.y as f32;
        let nw = n.width as f32;
        let nh = effective_node_height(n);
        min_x = min_x.min(nx);
        min_y = min_y.min(ny);
        max_x = max_x.max(nx + nw);
        max_y = max_y.max(ny + nh);
    }
    let cam = s.canvas_camera();

    let formattable: Vec<&CanvasNode> = selected_nodes
        .iter()
        .copied()
        .filter(|n| CanvasNodeStyle::is_formattable(n))
        .collect();
    let p = v.p;
    let active_sub = s.canvas.format_sub;

    let mut top = mini_bar(p, "canvas-format-bar")
        .label("Element formatting and actions")
        .on_press(|_: &mut App| {});
    let mut top_btns: usize = 0;
    let mut top_seps: usize = 0;
    let mut sub_bar: Option<(El, f32)> = None;

    if let Some(&first) = formattable.first() {
        let style = CanvasNodeStyle::from_node(first);
        let has_text_like = formattable.iter().any(|n| n.kind != "ink");
        let has_fill_like = formattable.iter().any(|n| n.kind != "ink");
        let has_stroke_like = formattable.iter().any(|n| matches!(n.kind.as_str(), "shape" | "ink"));
        let has_frame_like = formattable.iter().any(|n| !matches!(n.kind.as_str(), "shape" | "ink"));

        // Color option trigger (swatch icon)
        let color_open = active_sub == Some(CanvasFormatSub::Color);
        top = top.child(
            choice_pill(
                p,
                "canvas-fmt-sub-color",
                format!("Color ({})", style.text_color.name()),
                color_open,
                false,
                |s, _| {
                    s.canvas.format_sub = if s.canvas.format_sub == Some(CanvasFormatSub::Color) {
                        None
                    } else {
                        Some(CanvasFormatSub::Color)
                    };
                },
            )
            .size(MINI_BTN, MINI_BTN)
            .px(0.0)
            .py(0.0)
            .radius(radius::INNER)
            .center()
            .keeps_text_selection()
            .child(ink_swatch_dot(p, style.text_color, 14.0)),
        );
        top_btns += 1;

        // Background option trigger
        if has_fill_like {
            let fill_open = active_sub == Some(CanvasFormatSub::Fill);
            top = top.child(
                choice_pill(
                    p,
                    "canvas-fmt-sub-fill",
                    format!("Background ({})", style.fill_color.name()),
                    fill_open,
                    false,
                    |s, _| {
                        s.canvas.format_sub = if s.canvas.format_sub == Some(CanvasFormatSub::Fill) {
                            None
                        } else {
                            Some(CanvasFormatSub::Fill)
                        };
                    },
                )
                .size(MINI_BTN, MINI_BTN)
                .px(0.0)
                .py(0.0)
                .radius(radius::INNER)
                .center()
                .keeps_text_selection()
                .child(fill_swatch_dot(p, style.fill_color, 14.0)),
            );
            top_btns += 1;
        }

        // Stroke width option trigger
        if has_stroke_like {
            let stroke_open = active_sub == Some(CanvasFormatSub::Stroke);
            let stroke_glyph = match style.stroke_width {
                CanvasStrokeWidth::Thin => &STROKE_THIN,
                CanvasStrokeWidth::Bold => &STROKE_BOLD,
                CanvasStrokeWidth::Extra => &STROKE_EXTRA,
            };
            top = top.child(
                IconButton::new(p, "canvas-fmt-sub-stroke", stroke_glyph, "Stroke width")
                    .size(IconButtonSize::Sm)
                    .zone(Zone::Page)
                    .inner_radius()
                    .toggle(ToggleKind::AccentSwitch(stroke_open))
                    .cursor_pointer(true)
                    .keeps_text_selection()
                    .on_press(|s, _| {
                        s.canvas.format_sub = if s.canvas.format_sub == Some(CanvasFormatSub::Stroke) {
                            None
                        } else {
                            Some(CanvasFormatSub::Stroke)
                        };
                    }),
            );
            top_btns += 1;
        }

        // Font family & Font size option triggers
        if has_text_like {
            let font_open = active_sub == Some(CanvasFormatSub::Font);
            let font_glyph = match style.font {
                CanvasFont::Sans => &FONT,
                CanvasFont::Serif => &FONT_SERIF,
                CanvasFont::Mono => &CODE,
            };
            top = top.child(
                IconButton::new(p, "canvas-fmt-sub-font", font_glyph, format!("Font ({})", style.font.label()))
                    .size(IconButtonSize::Sm)
                    .zone(Zone::Page)
                    .inner_radius()
                    .toggle(ToggleKind::AccentSwitch(font_open))
                    .cursor_pointer(true)
                    .keeps_text_selection()
                    .on_press(|s, _| {
                        s.canvas.format_sub = if s.canvas.format_sub == Some(CanvasFormatSub::Font) {
                            None
                        } else {
                            Some(CanvasFormatSub::Font)
                        };
                    }),
            );
            let size_open = active_sub == Some(CanvasFormatSub::Size);
            top = top.child(
                IconButton::text(p, "canvas-fmt-sub-size", style.font_size.label(), "Font size")
                    .size(IconButtonSize::Sm)
                    .zone(Zone::Page)
                    .inner_radius()
                    .toggle(ToggleKind::AccentSwitch(size_open))
                    .cursor_pointer(true)
                    .keeps_text_selection()
                    .on_press(|s, _| {
                        s.canvas.format_sub = if s.canvas.format_sub == Some(CanvasFormatSub::Size) {
                            None
                        } else {
                            Some(CanvasFormatSub::Size)
                        };
                    }),
            );
            top_btns += 2;
        }

        // Frame option trigger
        if has_frame_like {
            let frame_open = active_sub == Some(CanvasFormatSub::Frame);
            let frame_glyph = if style.framed { &FRAME_ON } else { &FRAME_OFF };
            top = top.child(
                IconButton::new(
                    p,
                    "canvas-fmt-sub-frame",
                    frame_glyph,
                    if style.framed { "Frame (on)" } else { "Frame (off)" },
                )
                .size(IconButtonSize::Sm)
                .zone(Zone::Page)
                .inner_radius()
                .toggle(ToggleKind::AccentSwitch(frame_open))
                .cursor_pointer(true)
                .keeps_text_selection()
                .on_press(|s, _| {
                    s.canvas.format_sub = if s.canvas.format_sub == Some(CanvasFormatSub::Frame) {
                        None
                    } else {
                        Some(CanvasFormatSub::Frame)
                    };
                }),
            );
            top_btns += 1;
        }

        top = top.child(bar_sep(p, "canvas-fmt-sep-1", 14.0).mx(2.0));
        top_seps += 1;

        // Build the active sub-`mini_bar` with the choices for the clicked option.
        sub_bar = match active_sub {
            Some(CanvasFormatSub::Color) => {
                let mut sb = mini_bar(p, "canvas-format-subbar")
                    .label("Color choices")
                    .on_press(|_: &mut App| {});
                for ink in CanvasInkColor::ALL {
                    let active = style.text_color == ink;
                    sb = sb.child(
                        choice_pill(
                            p,
                            format!("canvas-fmt-ink-{}", ink.id()),
                            format!("Color: {}", ink.name()),
                            active,
                            true,
                            move |s, _| {
                                s.canvas_format_selected_text_color(ink);
                                s.canvas.format_sub = None;
                            },
                        )
                        .size(MINI_BTN, MINI_BTN)
                        .px(0.0)
                        .py(0.0)
                        .radius(radius::INNER)
                        .center()
                        .keeps_text_selection()
                        .child(ink_swatch_dot(p, ink, 14.0)),
                    );
                }
                let w = 2.0 * MINI_BAR_PX + 8.0 * MINI_BTN + 7.0 * MINI_BAR_GAP;
                Some((sb, w))
            }
            Some(CanvasFormatSub::Fill) if has_fill_like => {
                let mut sb = mini_bar(p, "canvas-format-subbar")
                    .label("Background choices")
                    .on_press(|_: &mut App| {});
                for fill in CanvasFillColor::ALL {
                    let active = style.fill_color == fill;
                    sb = sb.child(
                        choice_pill(
                            p,
                            format!("canvas-fmt-fill-{}", fill.id()),
                            format!("Background: {}", fill.name()),
                            active,
                            true,
                            move |s, _| {
                                s.canvas_format_selected_fill_color(fill);
                                s.canvas.format_sub = None;
                            },
                        )
                        .size(MINI_BTN, MINI_BTN)
                        .px(0.0)
                        .py(0.0)
                        .radius(radius::INNER)
                        .center()
                        .keeps_text_selection()
                        .child(fill_swatch_dot(p, fill, 14.0)),
                    );
                }
                let w = 2.0 * MINI_BAR_PX + 7.0 * MINI_BTN + 6.0 * MINI_BAR_GAP;
                Some((sb, w))
            }
            Some(CanvasFormatSub::Stroke) if has_stroke_like => {
                let mut sb = mini_bar(p, "canvas-format-subbar")
                    .label("Stroke width choices")
                    .on_press(|_: &mut App| {});
                for (w, glyph) in [
                    (CanvasStrokeWidth::Thin, &STROKE_THIN),
                    (CanvasStrokeWidth::Bold, &STROKE_BOLD),
                    (CanvasStrokeWidth::Extra, &STROKE_EXTRA),
                ] {
                    sb = sb.child(
                        IconButton::new(p, w.fmt_key(), glyph, w.label())
                            .size(IconButtonSize::Sm)
                            .zone(Zone::Page)
                            .inner_radius()
                            .toggle(ToggleKind::Radio(style.stroke_width == w))
                            .cursor_pointer(true)
                            .keeps_text_selection()
                            .on_press(move |s, _| {
                                s.canvas_format_selected_stroke_width(w);
                                s.canvas.format_sub = None;
                            }),
                    );
                }
                let w = 2.0 * MINI_BAR_PX + 3.0 * MINI_BTN + 2.0 * MINI_BAR_GAP;
                Some((sb, w))
            }
            Some(CanvasFormatSub::Font) if has_text_like => {
                let mut sb = mini_bar(p, "canvas-format-subbar")
                    .label("Font family choices")
                    .on_press(|_: &mut App| {});
                for (f, glyph) in [
                    (CanvasFont::Sans, &FONT),
                    (CanvasFont::Serif, &FONT_SERIF),
                    (CanvasFont::Mono, &CODE),
                ] {
                    sb = sb.child(
                        IconButton::new(p, f.fmt_key(), glyph, f.label())
                            .size(IconButtonSize::Sm)
                            .zone(Zone::Page)
                            .inner_radius()
                            .toggle(ToggleKind::Radio(style.font == f))
                            .cursor_pointer(true)
                            .keeps_text_selection()
                            .on_press(move |s, _| {
                                s.canvas_format_selected_font(f);
                                s.canvas.format_sub = None;
                            }),
                    );
                }
                let w = 2.0 * MINI_BAR_PX + 3.0 * MINI_BTN + 2.0 * MINI_BAR_GAP;
                Some((sb, w))
            }
            Some(CanvasFormatSub::Size) if has_text_like => {
                let mut sb = mini_bar(p, "canvas-format-subbar")
                    .label("Font size choices")
                    .on_press(|_: &mut App| {});
                for sz in CanvasFontSize::ALL {
                    sb = sb.child(
                        IconButton::text(p, sz.fmt_key(), sz.label(), format!("Font size {}", sz.label()))
                            .size(IconButtonSize::Sm)
                            .zone(Zone::Page)
                            .inner_radius()
                            .toggle(ToggleKind::Radio(style.font_size == sz))
                            .cursor_pointer(true)
                            .keeps_text_selection()
                            .on_press(move |s, _| {
                                s.canvas_format_selected_font_size(sz);
                                s.canvas.format_sub = None;
                            }),
                    );
                }
                let w = 2.0 * MINI_BAR_PX + 4.0 * MINI_BTN + 3.0 * MINI_BAR_GAP;
                Some((sb, w))
            }
            Some(CanvasFormatSub::Frame) if has_frame_like => {
                let sb = mini_bar(p, "canvas-format-subbar")
                    .label("Frame choices")
                    .on_press(|_: &mut App| {})
                    .child(
                        IconButton::new(p, "canvas-fmt-frame-off", &FRAME_OFF, "Frameless")
                            .size(IconButtonSize::Sm)
                            .zone(Zone::Page)
                            .inner_radius()
                            .toggle(ToggleKind::Radio(!style.framed))
                            .cursor_pointer(true)
                            .keeps_text_selection()
                            .on_press(|s, _| {
                                s.canvas_format_selected_frame(false);
                                s.canvas.format_sub = None;
                            }),
                    )
                    .child(
                        IconButton::new(p, "canvas-fmt-frame-on", &FRAME_ON, "Framed")
                            .size(IconButtonSize::Sm)
                            .zone(Zone::Page)
                            .inner_radius()
                            .toggle(ToggleKind::Radio(style.framed))
                            .cursor_pointer(true)
                            .keeps_text_selection()
                            .on_press(|s, _| {
                                s.canvas_format_selected_frame(true);
                                s.canvas.format_sub = None;
                            }),
                    );
                let w = 2.0 * MINI_BAR_PX + 2.0 * MINI_BTN + MINI_BAR_GAP;
                Some((sb, w))
            }
            _ => None,
        };
    }

    // Layers icons directly on the top `mini_bar`.
    let layer_btn = |key: &'static str, glyph: &'static rune::Icon, help: &'static str, op: CanvasLayerOp| {
        IconButton::new(p, key, glyph, help)
            .size(IconButtonSize::Sm)
            .zone(Zone::Page)
            .inner_radius()
            .disabled(!s.canvas_can_layer_selected(op))
            .cursor_pointer(true)
            .keeps_text_selection()
            .on_press(move |s, tx| {
                s.canvas.format_sub = None;
                s.canvas_layer_selected(op, tx);
            })
    };
    top = top
        .child(layer_btn("canvas-fmt-layer-back", &LAYER_BACK, "Send to back (Ctrl+Shift+[)", CanvasLayerOp::ToBack))
        .child(layer_btn("canvas-fmt-layer-backward", &LAYER_BACKWARD, "Send backward (Ctrl+[)", CanvasLayerOp::Backward))
        .child(layer_btn("canvas-fmt-layer-forward", &LAYER_FORWARD, "Bring forward (Ctrl+])", CanvasLayerOp::Forward))
        .child(layer_btn("canvas-fmt-layer-front", &LAYER_FRONT, "Bring to front (Ctrl+Shift+])", CanvasLayerOp::ToFront))
        .child(bar_sep(p, "canvas-fmt-sep-2", 14.0).mx(2.0));
    top_btns += 4;
    top_seps += 1;

    // Actions icons directly on the top `mini_bar`.
    top = top.child(
        IconButton::new(p, "canvas-fmt-duplicate", &COPY, "Duplicate (Ctrl+D)")
            .size(IconButtonSize::Sm)
            .zone(Zone::Page)
            .inner_radius()
            .cursor_pointer(true)
            .keeps_text_selection()
            .on_press(|s, tx| {
                s.canvas.format_sub = None;
                s.canvas_duplicate_selected(tx);
            }),
    );
    top_btns += 1;
    let single_group = selected_nodes.len() == 1 && selected_nodes[0].kind == "group";
    if selected_nodes.len() >= 2 {
        top = top.child(
            IconButton::new(p, "canvas-fmt-group", &SELECTION_ALL, "Group (Ctrl+G)")
                .size(IconButtonSize::Sm)
                .zone(Zone::Page)
                .inner_radius()
                .cursor_pointer(true)
                .keeps_text_selection()
                .on_press(|s, tx| {
                    s.canvas.format_sub = None;
                    s.canvas_group_selected(tx);
                }),
        );
        top_btns += 1;
    } else if single_group {
        top = top.child(
            IconButton::new(p, "canvas-fmt-ungroup", &CLOSE, "Ungroup (Ctrl+Shift+G)")
                .size(IconButtonSize::Sm)
                .zone(Zone::Page)
                .inner_radius()
                .cursor_pointer(true)
                .keeps_text_selection()
                .on_press(|s, tx| {
                    s.canvas.format_sub = None;
                    s.canvas_ungroup_selected(tx);
                }),
        );
        top_btns += 1;
    }
    top = top.child(
        IconButton::new(p, "canvas-fmt-delete", &TRASH, "Delete")
            .size(IconButtonSize::Sm)
            .zone(Zone::Page)
            .inner_radius()
            .cursor_pointer(true)
            .keeps_text_selection()
            .on_press(|s, tx| {
                s.canvas.format_sub = None;
                s.canvas_delete_selected(tx);
            }),
    );
    top_btns += 1;

    let top_w = 2.0 * MINI_BAR_PX
        + top_btns as f32 * MINI_BTN
        + top_btns.saturating_sub(1) as f32 * MINI_BAR_GAP
        + top_seps as f32 * 7.0;
    let sub_w = sub_bar.as_ref().map_or(0.0, |(_, w)| *w);
    let stack_w = top_w.max(sub_w);
    let sub_h = if sub_bar.is_some() { MINI_BAR_H + space::PX_4 } else { 0.0 };
    let total_h = MINI_BAR_H + sub_h;
    let (pos, flip_top) = match App::canvas_fmt_bar_place(
        [min_x, min_y, max_x, max_y],
        stack_w,
        total_h,
        cam,
        stage_w,
        stage_h,
    ) {
        Some(placed) => placed,
        None => ([-10000.0, -10000.0], false),
    };
    s.canvas.fmt_anchor.set(Some([
        min_x,
        min_y,
        max_x,
        max_y,
        stack_w,
        total_h,
        if flip_top { 1.0 } else { 0.0 },
    ]));
    s.canvas.live_fmt_pos.set(pos);

    let mut stack = col()
        .key("canvas-format-stack")
        .gap(space::PX_4)
        .center()
        .pin(Some(0.0), Some(0.0), None, None)
        .live_offset(&s.canvas.live_fmt_pos)
        .paint_order(53);
    if flip_top {
        if let Some((sb, _)) = sub_bar {
            stack = stack.child(sb);
        }
        stack = stack.child(top);
    } else {
        stack = stack.child(top);
        if let Some((sb, _)) = sub_bar {
            stack = stack.child(sb);
        }
    }
    Some(stack)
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
            .w_full()
            .h(size::CONTROL_PANEL)
            .px(space::PX_6)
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
        .w_full()
        .px(space::PX_12)
        .py(space::PX_12)
        .gap(space::PX_4)
        .child(section_header(p, "SHOW", false))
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
        body = body
            .child(el().h(space::PX_12))
            .child(section_header(p, "THE PATH READS AS", false));
        for (idx, nid) in path_order.iter().enumerate() {
            let Some(node) = doc.nodes.iter().find(|n| &n.id == nid) else { continue };
            let (step_txt, _) = s.canvas_path_step_text(node);
            let nid_c = nid.clone();
            body = body.child(
                row()
                    .key(format!("canvas-path-read:{idx}"))
                    .w_full()
                    .px(space::PX_6)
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
        body = body.child(
            row()
                .pt(space::PX_6)
                .gap(space::PX_6)
                .child(
                    Button::outline(p, "canvas-path-save-note", "Save as a note")
                        .sm()
                        .on_press(|s: &mut App, tx: &mut Tx| {
                            s.canvas_path_save_as_note(tx);
                        }),
                )
                .child(
                    Button::ghost(p, "canvas-path-play", "Play")
                        .sm()
                        .leading(icon(&PLAY, 11.0).color(c.accent))
                        .on_press(|s: &mut App, tx: &mut Tx| {
                            s.canvas_play_start(tx);
                        }),
                )
                .child(
                    Button::ghost(p, "canvas-path-clear", "Clear")
                        .sm()
                        .on_press(|s: &mut App, tx: &mut Tx| {
                            s.canvas_clear_path(tx);
                        }),
                ),
        );
    }

    // Stage 8: "NEARBY" — vault notes linking to/from notes currently on the canvas.
    if !nearby.is_empty() {
        body = body
            .child(el().h(space::PX_12))
            .child(section_header(p, "NEARBY", false));
        for (idx, (rel, reason)) in nearby.into_iter().take(12).enumerate() {
            let name = md::base(&rel).to_string();
            let rel_c = rel.clone();
            body = body.child(
                row()
                    .key(format!("canvas-nearby-add:{idx}"))
                    .w_full()
                    .px(space::PX_6)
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

    el().key("canvas-panel")
        .w(super::OUTLINE_W)
        .h_full()
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .child(body)
}

impl App {
    /// Exports the active canvas to `Attachments/<CanvasName>.png` using Quire's real offscreen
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

/// Renders `canvas_rel` inside `vault_root` using Quire's real Rune offscreen renderer (real live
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
