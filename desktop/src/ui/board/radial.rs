//! Radial Kanban views for Board mode (`board::Layout::Dither` and `board::Layout::Amoeba`).

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::sync::{Mutex, OnceLock};

use rune::{
    Anim, Color, Drag, El, ImageFilter, LineCap, MagnifyEvent, Pixels, PointerButton,
    ScrollSpec, Shape, Spring, Transition, Tx, WheelEvent, col, el, icon, row, text,
};

use super::column::{board_undo_row_el, held_card_host};
use super::{RenderCtx, board_multi_bar, find_marks};
use crate::app::App;
use crate::blocks::{Block, Doc, Kind, Run, Task};
use crate::board::{self, Card, Swimlane};
use crate::board_app::{card_key, head_key};
use crate::board_drag::{Held, Hold, SETTLE_SECS, ease_out};
use crate::board_radial::{
    RadialKind, RadialSpec, dither_pattern_index, ref_to_view,
};
use crate::map::NodeId;
use crate::roles::Roles;
use crate::ui::components::{Highlight, Hint, ProgressRailSize, TagBadge, progress_summary};
use crate::ui::icons;
use crate::ui::styles;
use crate::ui::titlebar::BAR_H;
use crate::ui::tokens::{motion, space};

const WORLD_HALF: f32 = 4096.0;
const AMOEBA_CARD_RADIUS: f32 = 16.0;
const AMOEBA_CONTOUR_TEX_SIDE: usize = 1024;
const AMOEBA_CORE_TEX_SIDE: usize = 256;

fn dither_half_ref(spec: &RadialSpec) -> f32 {
    (spec.rings[0] + 12.0).ceil()
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct BackdropKey {
    kind: RadialKind,
    num_rings: usize,
    num_sectors: usize,
}

struct RadialBackdropCache {
    key: Option<BackdropKey>,
    primary: Pixels,
    secondary: Pixels,
}

fn radial_backdrop_pixels(kind: RadialKind, spec: &RadialSpec) -> (Pixels, Pixels) {
    static CACHE: OnceLock<Mutex<RadialBackdropCache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        Mutex::new(RadialBackdropCache {
            key: None,
            primary: Pixels::new(),
            secondary: Pixels::new(),
        })
    });
    let wanted = BackdropKey {
        kind,
        num_rings: spec.num_rings(),
        num_sectors: spec.num_sectors(),
    };
    let mut g = cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if g.key != Some(wanted) {
        match kind {
            RadialKind::Dither => bake_dither(spec, &g.primary, &g.secondary),
            RadialKind::Amoeba => bake_amoeba(spec, &g.primary, &g.secondary),
        }
        g.key = Some(wanted);
    }
    (g.primary.clone(), g.secondary.clone())
}

fn write_max_alpha(rgba: &mut [u8], side: usize, x: usize, y: usize, a: u8) {
    if a == 0 {
        return;
    }
    let idx = (y * side + x) * 4;
    if a > rgba[idx + 3] {
        rgba[idx] = 255;
        rgba[idx + 1] = 255;
        rgba[idx + 2] = 255;
        rgba[idx + 3] = a;
    }
}

fn stamp_aa_dot(rgba: &mut [u8], side: usize, cx: f32, cy: f32, r: f32, max_alpha: f32) {
    let reach = (r + 1.0).ceil() as i32;
    let x0 = ((cx.floor() as i32) - reach).max(0) as usize;
    let y0 = ((cy.floor() as i32) - reach).max(0) as usize;
    let x1 = ((cx.ceil() as i32) + reach).min(side as i32 - 1) as usize;
    let y1 = ((cy.ceil() as i32) + reach).min(side as i32 - 1) as usize;
    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - cy;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            let dist = dx.hypot(dy);
            let cov = (r + 0.5 - dist).clamp(0.0, 1.0);
            if cov > 0.0 {
                let a = (cov * max_alpha * 255.0).round() as u8;
                write_max_alpha(rgba, side, x, y, a);
            }
        }
    }
}

fn rasterize_segment(
    rgba: &mut [u8],
    side: usize,
    a: [f32; 2],
    b: [f32; 2],
    half_w: f32,
    clear: bool,
) {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let len2 = abx * abx + aby * aby;
    if len2 <= 1e-6 {
        return;
    }
    let pad = half_w + 1.0;
    let x0 = (a[0].min(b[0]) - pad).floor().max(0.0) as usize;
    let y0 = (a[1].min(b[1]) - pad).floor().max(0.0) as usize;
    let x1 = (a[0].max(b[0]) + pad).ceil().min((side - 1) as f32) as usize;
    let y1 = (a[1].max(b[1]) + pad).ceil().min((side - 1) as f32) as usize;
    for y in y0..=y1 {
        let py = y as f32 + 0.5;
        for x in x0..=x1 {
            let px = x as f32 + 0.5;
            let t = ((px - a[0]) * abx + (py - a[1]) * aby) / len2;
            if !(0.0..=1.0).contains(&t) {
                continue;
            }
            let cx = a[0] + abx * t;
            let cy = a[1] + aby * t;
            let dist = (px - cx).hypot(py - cy);
            if dist <= half_w {
                let idx = (y * side + x) * 4;
                if clear {
                    rgba[idx] = 0;
                    rgba[idx + 1] = 0;
                    rgba[idx + 2] = 0;
                    rgba[idx + 3] = 0;
                } else {
                    rgba[idx] = 255;
                    rgba[idx + 1] = 255;
                    rgba[idx + 2] = 255;
                    rgba[idx + 3] = 255;
                }
            }
        }
    }
}

fn dither_pattern_bit(pat_idx: usize, x: usize, y: usize) -> bool {
    match pat_idx {
        0 => (x & 7) < 2 && (y & 7) < 2,
        1 => ((x & 7) < 2 && (y & 7) < 2) || (((x + 4) & 7) < 2 && ((y + 4) & 7) < 2),
        2 => (x & 3) < 2 && (y & 3) < 2,
        _ => ((x & 3) < 2 && (y & 3) < 2) || (((x + 2) & 3) < 2 && ((y + 2) & 3) < 2),
    }
}

fn bake_dither(spec: &RadialSpec, static_px: &Pixels, march_px: &Pixels) {
    let half = dither_half_ref(spec);
    let side = (half * 2.0) as usize;
    let num_rings = spec.num_rings();
    let r_out = spec.rings[0];
    let r_out_sq = r_out * r_out;
    let r_core = spec.rings[num_rings];
    let r_core_sq = r_core * r_core;

    let mut stat = vec![0u8; side * side * 4];
    for y in 0..side {
        let dy = y as f32 + 0.5 - half;
        let dy2 = dy * dy;
        for x in 0..side {
            let dx = x as f32 + 0.5 - half;
            let r2 = dx * dx + dy2;
            if r2 > r_out_sq {
                continue;
            }
            let lit = if r2 <= r_core_sq {
                true
            } else {
                let r = r2.sqrt();
                let mut ring_idx = num_rings - 1;
                for i in 0..num_rings {
                    if r >= spec.rings[i + 1] {
                        ring_idx = i;
                        break;
                    }
                }
                dither_pattern_bit(dither_pattern_index(ring_idx, num_rings), x, y)
            };
            if lit {
                let idx = (y * side + x) * 4;
                stat[idx] = 255;
                stat[idx + 1] = 255;
                stat[idx + 2] = 255;
                stat[idx + 3] = 255;
            }
        }
    }

    let to_tex = |pt: [f32; 2]| [pt[0] - spec.cx + half, pt[1] - spec.cy + half];
    let spokes: Vec<([f32; 2], [f32; 2])> = spec
        .spokes()
        .into_iter()
        .map(|(a, b)| (to_tex(a), to_tex(b)))
        .collect();
    for &(a, b) in &spokes {
        rasterize_segment(&mut stat, side, a, b, 3.0, true);
    }
    for &(a, b) in &spokes {
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let len = dx.hypot(dy);
        if len <= 1e-3 {
            continue;
        }
        let ux = dx / len;
        let uy = dy / len;
        let mut d = 0.0f32;
        while d < len {
            let d1 = (d + 2.0).min(len);
            rasterize_segment(
                &mut stat,
                side,
                [a[0] + ux * d, a[1] + uy * d],
                [a[0] + ux * d1, a[1] + uy * d1],
                1.0,
                false,
            );
            d += 8.0;
        }
    }
    static_px.set(side as u32, side as u32, stat);
    march_px.set(1, 1, vec![0, 0, 0, 0]);
}

fn bake_amoeba(spec: &RadialSpec, contours_px: &Pixels, core_px: &Pixels) {
    let side = AMOEBA_CONTOUR_TEX_SIDE;
    let box_half_ref = spec.rings[0] * 1.25 + 24.0;
    let tex_s = side as f32 / (box_half_ref * 2.0);
    let to_tex = |pt: [f32; 2]| {
        [
            (pt[0] - spec.cx + box_half_ref) * tex_s,
            (pt[1] - spec.cy + box_half_ref) * tex_s,
        ]
    };

    let num_rings = spec.num_rings();
    let mut contours = vec![0u8; side * side * 4];
    for ring in 0..num_rings {
        let pts = spec.ring_contour(ring, 160);
        let n = pts.len();
        let dot_r = (if ring == 0 { 1.5 } else { 1.25 }) * tex_s;
        let step = 9.0f32;
        let mut seg_lens = Vec::with_capacity(n);
        let mut total = 0.0f32;
        for i in 0..n {
            let p0 = pts[i];
            let p1 = pts[(i + 1) % n];
            let l = (p1[0] - p0[0]).hypot(p1[1] - p0[1]);
            seg_lens.push(l);
            total += l;
        }
        let mut cur = 0.0f32;
        let mut seg_i = 0usize;
        let mut seg_start = 0.0f32;
        while cur < total {
            while seg_i + 1 < n && seg_start + seg_lens[seg_i] < cur {
                seg_start += seg_lens[seg_i];
                seg_i += 1;
            }
            let sl = seg_lens[seg_i].max(1e-5);
            let t = ((cur - seg_start) / sl).clamp(0.0, 1.0);
            let p0 = pts[seg_i];
            let p1 = pts[(seg_i + 1) % n];
            let tp = to_tex([p0[0] + (p1[0] - p0[0]) * t, p0[1] + (p1[1] - p0[1]) * t]);
            stamp_aa_dot(&mut contours, side, tp[0], tp[1], dot_r, 1.0);
            cur += step;
        }
    }

    let spoke_r = 0.75 * tex_s;
    for (a_ref, b_ref) in spec.spokes() {
        let dx = b_ref[0] - a_ref[0];
        let dy = b_ref[1] - a_ref[1];
        let len = dx.hypot(dy);
        if len <= 1e-3 {
            continue;
        }
        let ux = dx / len;
        let uy = dy / len;
        let mut d = 0.0f32;
        while d <= len {
            let tp = to_tex([a_ref[0] + ux * d, a_ref[1] + uy * d]);
            stamp_aa_dot(&mut contours, side, tp[0], tp[1], spoke_r, 0.55);
            d += 6.0;
        }
    }
    contours_px.set(side as u32, side as u32, contours);

    let core_side = AMOEBA_CORE_TEX_SIDE;
    let core_half_ref = (spec.rings[num_rings] * 1.35).max(20.0);
    let core_tex_s = core_side as f32 / (core_half_ref * 2.0);
    let samples = 256usize;
    let contour_pts = spec.ring_contour(num_rings, samples);
    let radii: Vec<f32> = contour_pts
        .iter()
        .map(|p| (p[0] - spec.cx).hypot(p[1] - spec.cy) * core_tex_s)
        .collect();
    let core_half_px = core_side as f32 * 0.5;
    let mut core = vec![0u8; core_side * core_side * 4];
    for y in 0..core_side {
        let dy = y as f32 + 0.5 - core_half_px;
        for x in 0..core_side {
            let dx = x as f32 + 0.5 - core_half_px;
            let r = dx.hypot(dy);
            let fidx = dy.atan2(dx).rem_euclid(TAU) / TAU * samples as f32;
            let i0 = (fidx.floor() as usize) & (samples - 1);
            let i1 = (i0 + 1) & (samples - 1);
            let frac = fidx - fidx.floor();
            let r_bound = radii[i0] + (radii[i1] - radii[i0]) * frac;
            let cov = (r_bound - r + 0.5).clamp(0.0, 1.0);
            if cov > 0.0 {
                let idx = (y * core_side + x) * 4;
                core[idx] = 255;
                core[idx + 1] = 255;
                core[idx + 2] = 255;
                core[idx + 3] = (cov * 255.0).round() as u8;
            }
        }
    }
    core_px.set(core_side as u32, core_side as u32, core);
}

#[derive(Clone, Copy)]
struct RadialPalette {
    ground: Color,
    ink: Color,
    accent: Color,
    muted: Color,
}

impl RadialPalette {
    fn from_roles(c: &Roles) -> Self {
        Self {
            ground: c.bg,
            ink: c.strong,
            accent: Roles::readable_on(c.accent, c.bg, 3.1),
            muted: c.readable_dim(),
        }
    }
}

pub(super) fn radial_board(rc: &RenderCtx, doc: &Doc, model: &board::Board, kind: RadialKind) -> El {
    let s = rc.v.s;
    let board = rc.v.board();
    let c = &rc.cx.look.c;
    let pal = RadialPalette::from_roles(c);
    let t = rc.t;
    let ordered_tags = s.board_ordered_tags_of(rc.v.view, t, model);

    let mut sectors = model.swimlanes(t, rc.filters, &ordered_tags);
    if sectors.is_empty() {
        sectors.push(Swimlane { tag: None });
    }
    let num_rings = model.columns.len().max(1);
    let num_sectors = sectors.len().max(1);
    let spec = RadialSpec::new(kind, num_rings, num_sectors);

    let (view_w, view_h, view_origin) = {
        let l = board.layout.borrow();
        if l.view[2] > 1.0 && l.view[3] > 1.0 {
            (l.view[2], l.view[3], [l.view[0], l.view[1]])
        } else {
            let fallback_y = if rc.v.is_primary() { BAR_H } else { 0.0 };
            (rc.v.vw.max(160.0), (rc.v.vh - fallback_y).max(160.0), [0.0, fallback_y])
        }
    };
    let (base_origin, base_scale) = spec.default_transform(view_w, view_h, 260.0, 220.0);
    let base_center = ref_to_view([spec.cx, spec.cy], base_origin, base_scale);
    let cam = s.board_radial_camera_of(rc.v.view);
    board.radial_live_pan.set(cam.pan);
    board.radial_live_zoom.set(cam.zoom);
    let scale = base_scale;
    let world_origin = [WORLD_HALF + base_origin[0], WORLD_HALF + base_origin[1]];
    let win_origin = [
        view_origin[0] + cam.pan[0] + base_origin[0] * cam.zoom,
        view_origin[1] + cam.pan[1] + base_origin[1] * cam.zoom,
    ];

    {
        let mut l = board.layout.borrow_mut();
        l.radial_origin = win_origin;
        l.radial_scale = base_scale * cam.zoom;
        l.radial_base_origin = base_origin;
        l.radial_base_center = base_center;
        l.radial_base_scale = base_scale;
        l.radial_sectors = sectors.iter().map(|lane| lane.tag.clone()).collect();
    }

    let k_card = base_scale.clamp(0.75, 1.15);
    let to_world = |pt: [f32; 2]| ref_to_view(pt, world_origin, scale);

    let bg_layer = match kind {
        RadialKind::Dither => dither_backdrop(rc, &spec, pal, world_origin, scale),
        RadialKind::Amoeba => amoeba_backdrop(rc, &spec, pal, world_origin, scale),
    };

    let drag_target_layer = drag_wedge_overlay(rc, &spec, pal, world_origin, scale);

    let show_sector_labels = sectors.len() >= 2 || sectors[0].tag.is_some();
    let mut sector_els: Vec<El> = Vec::new();
    if show_sector_labels {
        let center_world = to_world([spec.cx, spec.cy]);
        for (sec_idx, lane) in sectors.iter().enumerate() {
            let base_pos = to_world(spec.sector_label_pos(sec_idx));
            let active_solo = lane.tag.as_deref().is_some_and(|tg| {
                rc.filters.tag_filter.is_some_and(|f| f.eq_ignore_ascii_case(tg))
            });
            let raw_name = match &lane.tag {
                Some(tg) => tg.clone(),
                None => "Untagged".to_string(),
            };
            let (label_text, style) = match kind {
                RadialKind::Dither => (
                    raw_name.to_uppercase(),
                    styles::radial_mono(12.0, 600.0, 13.0).tracking(1.68),
                ),
                RadialKind::Amoeba => (
                    raw_name,
                    styles::radial_display(14.0, 500.0, 15.0).tracking(0.28),
                ),
            };
            let tw = rune::text::measure(&label_text, &[], style, None).0;
            let th = style.line_height.max(14.0);
            let pad_x = 6.0;
            let pad_y = 3.0;
            let w = tw + pad_x * 2.0;
            let h = th + pad_y * 2.0;
            let [cx, cy] = sector_label_center(base_pos, center_world, [w, h]);
            let ink = if active_solo { pal.accent } else { pal.ink };
            let mut lbl = el()
                .key(rc.key(&format!("board-radial-sec:{sec_idx}")))
                .pin(Some(cx - w * 0.5), Some(cy - h * 0.5), None, None)
                .size(w, h)
                .px(pad_x)
                .py(pad_y)
                .center()
                .paint_order(8)
                .child(text(label_text).font(style).color(ink));
            if let Some(tag_name) = lane.tag.clone() {
                let sc_t = rc.scope();
                lbl = lbl
                    .cursor(rune::Cursor::Pointer)
                    .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_t, |s| s.board_toggle_tag_filter(&tag_name, tx)));
            } else {
                lbl = lbl.inert();
            }
            sector_els.push(lbl);
        }
    }

    let mut world_sel_rects: HashMap<NodeId, ([f32; 4], f32)> = HashMap::new();
    let mut level_els: Vec<El> = Vec::new();
    for (ring_idx, col_data) in model.columns.iter().enumerate() {
        let hid = col_data.key_id(t);
        let col_title = t.nodes[col_data.heading].label.trim();
        let badge_text = format!("{:02} {}", ring_idx + 1, col_title.to_uppercase());
        let style = match kind {
            RadialKind::Dither => styles::radial_mono(11.0, 600.0, 12.0).tracking(0.88),
            RadialKind::Amoeba => styles::radial_mono(11.0, 600.0, 12.0).tracking(0.66),
        };
        let (px_pad, py_pad, corner, bg, fg): (f32, f32, f32, Color, Color) = match kind {
            RadialKind::Dither => (7.0, 4.0, 0.0, pal.ink, pal.ground),
            RadialKind::Amoeba => (7.0, 3.0, 10.0, pal.ground, pal.ink),
        };
        let tw = rune::text::measure(&badge_text, &[], style, None).0;
        let w = tw + px_pad * 2.0;
        let h = style.line_height + py_pad * 2.0;
        let pos = to_world(spec.level_label_pos(ring_idx));
        let rect = [pos[0] - w * 0.5, pos[1] - h * 0.5, w, h];
        world_sel_rects.insert(hid, (rect, corner.min(h * 0.5)));
        let sc_hl = rc.scope();
        let sc_p = rc.scope();
        let sc_dp = rc.scope();
        let badge = el()
            .key(rc.key(&head_key(hid)))
            .pin(Some(rect[0]), Some(rect[1]), None, None)
            .px(px_pad)
            .py(py_pad)
            .radius(corner)
            .fill(bg)
            .paint_order(10)
            .cursor(rune::Cursor::Pointer)
            .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_hl, |s| s.board_head_laid_out(hid, r, tx)))
            .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_p, |s| s.board_click(hid, true, false, tx)))
            .on_double_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_dp, |s| s.board_click(hid, true, true, tx)))
            .child(text(badge_text).font(style).color(fg));
        level_els.push(badge);
    }

    let mut cell_groups: HashMap<(usize, usize), Vec<(&Card, NodeId)>> = HashMap::new();
    let mut card_order: Vec<(usize, usize, &Card, NodeId)> = Vec::new();
    for (ring_idx, col_data) in model.columns.iter().enumerate() {
        let col_id = col_data.key_id(t);
        for card_data in col_data.filtered_cards(t, rc.filters) {
            let sec_idx = sectors
                .iter()
                .position(|lane| lane.matches_card(t, card_data))
                .unwrap_or(0);
            cell_groups.entry((ring_idx, sec_idx)).or_default().push((card_data, col_id));
            card_order.push((ring_idx, sec_idx, card_data, col_id));
        }
    }

    let hovered_id = if rc.holding || s.layer().is_some() {
        None
    } else {
        board.hovered_radial_card
    };
    let mut card_els: Vec<El> = Vec::new();
    for (global_idx, (ring_idx, sec_idx, card_data, col_id)) in card_order.into_iter().enumerate() {
        let cid = t.nodes[card_data.node].id;
        if rc.held_card == Some(cid) {
            card_els.push(held_card_host(rc, cid));
            continue;
        }
        if board.hold.stacked_card(cid) {
            continue;
        }
        let settling = rc.settling_card == Some(cid);
        let group = &cell_groups[&(ring_idx, sec_idx)];
        let idx_in_cell = group
            .iter()
            .position(|(c_item, _)| c_item.node == card_data.node)
            .unwrap_or(0);
        let (arc_ref, band_ref) = spec.cell_arc_metrics(ring_idx, sec_idx);
        let slot_arc_px = (arc_ref * scale) / (group.len().min(3) as f32);
        let min_w = (56.0 * k_card).min(80.0);
        let max_w = (156.0 * k_card).max(min_w);
        let zone_max_w = (slot_arc_px - 16.0).clamp(min_w, max_w);
        let max_h = (34.0 * k_card).max(22.0);
        let zone_max_h = (band_ref * scale - 16.0).clamp(22.0, max_h);
        let center_world = to_world(spec.slot_pos(ring_idx, sec_idx, idx_in_cell, group.len()));
        let is_hovered = !settling && hovered_id == Some(cid);
        let (card_el, sel_rect, sel_rad) = radial_card_el(
            rc,
            card_data,
            RadialCardView {
                kind,
                pal,
                col_id,
                global_idx,
                center: center_world,
                k_card,
                zone_max_w,
                zone_max_h,
                hovered: is_hovered,
                selected: rc.sel == Some(cid),
                multi_selected: !settling && board.multi_sel.contains(&cid),
                settling,
            },
        );
        world_sel_rects.insert(cid, (sel_rect, sel_rad));
        card_els.push(card_el);
    }

    board.sel_scroll_offset.set([0.0, 0.0]);
    board.sel_col_anchor.set(None);
    board.sel_scroll_opacity.set(1.0);
    let sel_rim = if !rc.holding
        && let Some(sid) = rc.sel
        && rc.settling_card != Some(sid)
        && let Some(&(glass_r, glass_rad)) = world_sel_rects.get(&sid)
    {
        let lit = if s.layer().is_none() { 1.0 } else { 0.6 };
        Some(
            Highlight::spatial("board", rc.v.p, c, glass_r)
                .rim_key(rc.key("board-selection"))
                .radius(glass_rad)
                .lit(lit)
                .rim_el()
                .live_opacity(&board.sel_scroll_opacity),
        )
    } else {
        None
    };
    let sel_layer = el()
        .key(rc.key("board-selection-layer"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .motion(rc.glide_spring())
        .child_exit(Transition::none())
        .paint_order(26)
        .inert()
        .children(sel_rim);

    let tl_chrome = corner_top_left(rc, doc, model, kind, pal, view_h);
    let tr_chrome = corner_top_right(rc, model, kind, pal);
    let bl_chrome = corner_bottom_left(rc, model, kind, pal);
    let br_chrome = corner_bottom_right(rc, kind, pal, cam);
    let multi_bar = board_multi_bar(rc, model);
    let overlay = radial_hold_overlay(rc, model, kind, pal, k_card, &board.hold);

    let plane = el()
        .key(rc.key("board-radial-plane"))
        .pin(Some(-WORLD_HALF), Some(-WORLD_HALF), None, None)
        .size(WORLD_HALF * 2.0, WORLD_HALF * 2.0)
        .live_offset(&board.radial_live_pan)
        .live_scale(&board.radial_live_zoom)
        .child_exit(Transition::none())
        .child(bg_layer)
        .children(drag_target_layer)
        .children(sector_els)
        .children(level_els)
        .child(
            el().key(rc.key("board-radial-cards"))
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .motion(rc.glide_spring())
                .child_exit(Transition::none())
                .paint_order(14)
                .children(card_els),
        )
        .child(sel_layer);

    let sc_w = rc.scope();
    let sc_m = rc.scope();
    let sc_d = rc.scope();
    let sc_dc = rc.scope();
    let world_el = el()
        .key(rc.key("board-radial-world"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    let is_card_view = matches!(rc.v.view.map(|sp| &sp.id), Some(crate::note_view::ViewId::Card(_)));
    let mut world = (if rc.v.is_primary() {
        super::super::clip_main_edge_fade(world_el)
    } else {
        world_el.clip_soft(0.0)
    })
        .paint_order(1)
        .on_wheel(move |s: &mut App, e: WheelEvent, tx: &mut Tx| {
            s.touch_activity();
            s.in_view(&sc_w, |s| s.board_radial_wheel(&e, tx));
            true
        })
        .pointer_buttons([PointerButton::Middle])
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
            if matches!(d.phase, rune::Phase::Down | rune::Phase::Up) {
                s.touch_activity();
            }
            s.in_view(&sc_d, |s| s.board_radial_pan_drag(d, tx));
        })
        .on_double_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_dc, |s| s.board_radial_double_click(tx)))
        .child(plane);
    if !is_card_view {
        world = world.on_magnify(move |s: &mut App, e: MagnifyEvent, tx: &mut Tx| {
            s.touch_activity();
            s.in_view(&sc_m, |s| s.board_radial_magnify(&e, tx));
            true
        });
    }

    let sc_fc = rc.scope();
    let sc_k = rc.scope();
    let stage = super::super::focus::stop(el())
        .key(rc.key("board-columns"))
        .grow(1.0)
        .w_full()
        .h_full()
        .focusable(true)
        .no_focus_ring()
        .role("group")
        .label("Kanban radial board")
        .on_focus_change(move |s: &mut App, focused, tx| {
            if focused {
                s.in_view(&sc_fc, |s| s.board_focus_columns(tx));
            } else {
                tx.live_only();
            }
        })
        .on_key(move |s: &mut App, ev: &rune::KeyEvent, tx| s.in_view(&sc_k, |s| s.board_columns_key(ev, tx)))
        .child(world)
        .child(tl_chrome)
        .child(tr_chrome)
        .children(bl_chrome)
        .child(br_chrome);

    let sc_vl = rc.scope();
    let sc_vd = rc.scope();
    let mut canvas = col()
        .key(rc.key("board-canvas"))
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .w_full()
        .h_full()
        .fill(pal.ground)
        .clip_soft(0.0)
        .transition(if rc.v.is_primary() && s.mode_swapped { super::super::swap() } else { Transition::none() })
        .role("region")
        .label("Board")
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_vl, |s| s.board_view_laid_out(r, tx)))
        .on_drawn_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_vd, |s| s.board_view_drawn_laid_out(r, tx)))
        .child(stage);
    if let Some(bar) = multi_bar {
        canvas = canvas.child(bar);
    }
    canvas
        .children(overlay)
        .children(super::super::editor::ac_popover_for(rc.v, crate::writer::AcTarget::BoardComposer, None))
}

fn dither_backdrop(
    rc: &RenderCtx,
    spec: &RadialSpec,
    pal: RadialPalette,
    origin: [f32; 2],
    scale: f32,
) -> El {
    let board = rc.v.board();
    let (static_px, _) = radial_backdrop_pixels(RadialKind::Dither, spec);
    let center = ref_to_view([spec.cx, spec.cy], origin, scale);
    let r_out = spec.rings[0] * scale;
    let half = dither_half_ref(spec) * scale;
    let box_side = half * 2.0;

    let static_el = el()
        .key(rc.key("dither-static"))
        .pin(Some(center[0] - half), Some(center[1] - half), None, None)
        .size(box_side, box_side)
        .pixels(&static_px)
        .pixels_tint(pal.ink)
        .image_filter(ImageFilter::Nearest)
        .inert();

    let scan_w = (2.0 * scale).max(1.5);
    let scan_el = el()
        .key(rc.key("dither-scan"))
        .pin(Some(center[0] - scan_w * 0.5), Some(center[1] - r_out), None, None)
        .size(scan_w, r_out)
        .fill(pal.ground)
        .origin(0.5, 1.0)
        .live_rotation(&board.radial_scan_rot)
        .inert();

    el().key(rc.key("dither-backdrop"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .paint_order(1)
        .inert()
        .child(static_el)
        .child(scan_el)
}

fn amoeba_backdrop(
    rc: &RenderCtx,
    spec: &RadialSpec,
    pal: RadialPalette,
    origin: [f32; 2],
    scale: f32,
) -> El {
    let board = rc.v.board();
    let num_rings = spec.num_rings();
    let (contours_px, core_px) = radial_backdrop_pixels(RadialKind::Amoeba, spec);
    let center = ref_to_view([spec.cx, spec.cy], origin, scale);
    let box_half = (spec.rings[0] * 1.25 + 24.0) * scale;
    let box_side = box_half * 2.0;

    let lines_el = el()
        .key(rc.key("amoeba-contours"))
        .pin(Some(center[0] - box_half), Some(center[1] - box_half), None, None)
        .size(box_side, box_side)
        .pixels(&contours_px)
        .pixels_tint(pal.ink)
        .image_filter(ImageFilter::Linear)
        .inert();

    let core_half = (spec.rings[num_rings] * 1.35 * scale).max(20.0);
    let core_el = el()
        .key(rc.key("amoeba-core"))
        .pin(Some(center[0] - core_half), Some(center[1] - core_half), None, None)
        .size(core_half * 2.0, core_half * 2.0)
        .pixels(&core_px)
        .pixels_tint(pal.accent)
        .image_filter(ImageFilter::Linear)
        .origin(0.5, 0.5)
        .live_scale(&board.radial_breathe_scale)
        .live_rotation(&board.radial_breathe_rot)
        .inert();

    el().key(rc.key("amoeba-backdrop"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .paint_order(1)
        .inert()
        .child(lines_el)
        .child(core_el)
}

fn drag_wedge_overlay(
    rc: &RenderCtx,
    spec: &RadialSpec,
    pal: RadialPalette,
    origin: [f32; 2],
    scale: f32,
) -> Option<El> {
    let (tr, ts) = rc.v.board().hold.radial_cell()?;
    let center = ref_to_view([spec.cx, spec.cy], origin, scale);
    let box_half = (spec.rings[0] * 1.25 + 24.0) * scale;
    let box_side = box_half * 2.0;
    let to_box = |pt: [f32; 2]| {
        let v = ref_to_view(pt, origin, scale);
        [v[0] - center[0] + box_half, v[1] - center[1] + box_half]
    };
    let mut shape = Shape::new();
    if spec.num_sectors() >= 2 {
        let poly: Vec<[f32; 2]> = spec.wedge_polygon(tr, ts, 24).into_iter().map(to_box).collect();
        shape = shape
            .fill(poly.clone(), pal.accent.alpha(0.10))
            .stroke_with(poly, true, 1.5, LineCap::Round, pal.accent.alpha(0.55));
    } else {
        let outer: Vec<[f32; 2]> = spec.ring_contour(tr, 96).into_iter().map(to_box).collect();
        let inner: Vec<[f32; 2]> = spec.ring_contour(tr + 1, 96).into_iter().map(to_box).collect();
        shape = shape
            .stroke_with(outer, true, 2.0, LineCap::Round, pal.accent.alpha(0.60))
            .stroke_with(inner, true, 2.0, LineCap::Round, pal.accent.alpha(0.60));
    }
    Some(
        rune::canvas(shape)
            .key(rc.key("board-radial-drop-target"))
            .pin(Some(center[0] - box_half), Some(center[1] - box_half), None, None)
            .size(box_side, box_side)
            .paint_order(5)
            .inert(),
    )
}

struct RadialCardView {
    kind: RadialKind,
    pal: RadialPalette,
    col_id: NodeId,
    global_idx: usize,
    center: [f32; 2],
    k_card: f32,
    zone_max_w: f32,
    zone_max_h: f32,
    hovered: bool,
    selected: bool,
    multi_selected: bool,
    settling: bool,
}

fn radial_card_el(rc: &RenderCtx, card_data: &Card, view: RadialCardView) -> (El, [f32; 4], f32) {
    let RadialCardView {
        kind,
        pal,
        col_id,
        global_idx,
        center,
        k_card,
        zone_max_w,
        zone_max_h,
        hovered,
        selected,
        multi_selected,
        settling,
    } = view;
    let t = rc.t;
    let i = card_data.node;
    let cid = t.nodes[i].id;
    let done = board::task_state(t, i) == Some(Task::Done);
    let raw_title = chip_title(t, card_data);

    let (display_title, st, pad_x, min_h, max_w) =
        chip_metrics(kind, &raw_title, k_card, hovered, Some((zone_max_w, zone_max_h)));
    let tick_w = if done { 15.0 } else { 0.0 };
    let text_w = rune::text::measure(&display_title, &[], st, None).0;
    let chip_w = (text_w + tick_w + pad_x * 2.0 + 4.0).clamp(44.0, max_w.max(44.0));
    let chip_h = min_h;

    let (bg, fg, border_col) = if hovered {
        (pal.ink, pal.ground, pal.ink)
    } else if multi_selected {
        (pal.ground, if done { pal.muted } else { pal.ink }, pal.accent)
    } else {
        (pal.ground, if done { pal.muted } else { pal.ink }, pal.ink)
    };

    let marks = rc
        .find
        .map(|f| find_marks(&rc.cx.look.c, &display_title, f, i))
        .unwrap_or_default();

    let mut content = row()
        .w_full()
        .h_full()
        .center()
        .gap(4.0)
        .px(pad_x)
        .clip_rounded(0.0);
    if done {
        content = content.child(icon(&icons::CHECK, 10.0).color(fg));
    }
    content = content.child(
        text(display_title)
            .font(st)
            .color(fg)
            .text_highlights(marks)
            .truncate()
            .shrink()
            .min_w(0.0),
    );

    let chip_key = rc.key(&if settling { format!("board-card-seat:{cid}") } else { card_key(cid) });
    let sc_cl = rc.scope();
    let mut chip = el()
        .key(chip_key)
        .size(chip_w, chip_h)
        .fill(bg)
        .role("listitem")
        .label(t.nodes[i].label.clone())
        .focus_selected(selected && !settling)
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_cl, |s| s.board_card_laid_out(cid, col_id, r, tx)));

    match kind {
        RadialKind::Dither => {
            chip = chip.radius(0.0).border(2.0, border_col).border_layout().child(content);
        }
        RadialKind::Amoeba => {
            let _ = global_idx;
            chip = chip.radius(AMOEBA_CARD_RADIUS).border(1.5, border_col).border_layout();
            if !hovered && !multi_selected {
                chip = chip.border_dash(1.5, 3.0);
            }
            chip = chip.child(content);
        }
    }

    let mut card_wrap = el().size(chip_w, chip_h);
    if kind == RadialKind::Dither {
        if hovered {
            card_wrap = card_wrap
                .child(
                    el().pin(Some(5.0), Some(5.0), Some(-5.0), Some(-5.0))
                        .fill(pal.ink)
                        .inert(),
                )
                .child(
                    el().pin(Some(3.0), Some(3.0), Some(-3.0), Some(-3.0))
                        .fill(pal.ground)
                        .inert(),
                );
        } else {
            card_wrap = card_wrap.child(
                el().pin(Some(3.0), Some(3.0), Some(-3.0), Some(-3.0))
                    .fill(pal.ink)
                    .inert(),
            );
        }
    }
    card_wrap = card_wrap.child(chip.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)));

    let hover_scale = if hovered && !rc.reduced { 1.5 } else { 1.0 };
    let paint = if hovered {
        25
    } else if selected {
        20
    } else {
        14
    };
    let scale_anim = if rc.reduced { Anim::INSTANT } else { motion::hover_fade() };

    let host = el()
        .key(rc.key(&format!("board-card-host:{cid}")))
        .pin(Some(center[0] - chip_w * 0.5), Some(center[1] - chip_h * 0.5), None, None)
        .size(chip_w, chip_h)
        .origin(0.5, 0.5)
        .scale(hover_scale)
        .scale_motion(scale_anim)
        .paint_order(paint)
        .child(card_wrap);
    let sel_w = chip_w * hover_scale;
    let sel_h = chip_h * hover_scale;
    let sel_rect = [center[0] - sel_w * 0.5, center[1] - sel_h * 0.5, sel_w, sel_h];
    let sel_rad = match kind {
        RadialKind::Dither => 0.0,
        RadialKind::Amoeba => (AMOEBA_CARD_RADIUS * hover_scale).min(sel_h * 0.5),
    };
    let card_el = if settling {
        host.opacity(0.0).inert()
    } else {
        let sc_hv = rc.scope();
        let sc_p = rc.scope();
        let sc_dp = rc.scope();
        let sc_sp = rc.scope();
        let sc_dr = rc.scope();
        host.cursor(rune::Cursor::Pointer)
            .on_hover_change(move |s: &mut App, inside, _| s.in_view(&sc_hv, |s| s.board_hover_radial_card(cid, inside)))
            .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_p, |s| s.board_click(cid, false, false, tx)))
            .on_double_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_dp, |s| s.board_click(cid, false, true, tx)))
            .on_secondary_press(move |s: &mut App, at, tx| s.in_view(&sc_sp, |s| s.board_card_menu(cid, Some((at.x, at.y)), tx)))
            .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc_dr, |s| s.board_card_drag(cid, d, tx)))
    };
    (card_el, sel_rect, sel_rad)
}

fn radial_hold_overlay(
    rc: &RenderCtx,
    model: &board::Board,
    kind: RadialKind,
    pal: RadialPalette,
    k_card: f32,
    hold: &Hold,
) -> Option<El> {
    let t = rc.t;
    match *hold {
        Hold::Held { what: Held::Card(id), grab, at, size: sz, lean, .. } => {
            let i = t.find(id)?;
            let card_data = model.card(i)?;
            let pos = [at[0] - grab[0], at[1] - grab[1]];
            let chip = lifted_radial_chip(rc, kind, pal, card_data, sz, k_card, true);
            let scale = if rc.reduced { 1.0 } else { 1.25 };
            let stack_n = hold.stack_len();
            let mut lifted = chip
                .key(rc.key(&card_key(id)))
                .pin(Some(pos[0]), Some(pos[1]), None, None)
                .origin(0.5, 0.5)
                .scale(scale)
                .rotate(lean)
                .rotate_motion(if rc.reduced { Spring::NONE } else { motion::tilt_spring() })
                .paint_order(40)
                .inert();
            if stack_n > 1 {
                lifted = lifted.child(super::super::components::drag_stack_badge(
                    rc.v.p,
                    rc.key("board-drag-stack-badge"),
                    stack_n,
                ));
            }
            Some(lifted)
        }
        Hold::Settling { what: Held::Card(id), from, to, size: sz, from_lean, start, awaiting_target, from_drag, .. } => {
            let i = t.find(id)?;
            let card_data = model.card(i)?;
            let frac = if awaiting_target {
                0.0
            } else {
                ((rc.v.s.now.get() - start) / SETTLE_SECS).clamp(0.0, 1.0) as f32
            };
            let k = ease_out(frac);
            let pos = [from[0] + (to[0] - from[0]) * k, from[1] + (to[1] - from[1]) * k];
            let lean = from_lean * (1.0 - k);
            let scale = if rc.reduced || !from_drag { 1.0 } else { 1.0 + 0.25 * (1.0 - k) };
            let chip = lifted_radial_chip(rc, kind, pal, card_data, sz, k_card, false);
            Some(
                chip.key(rc.key(&card_key(id)))
                    .pin(Some(pos[0]), Some(pos[1]), None, None)
                    .origin(0.5, 0.5)
                    .scale(scale)
                    .rotate(lean)
                    .rotate_motion(Spring::NONE)
                    .paint_order(40)
                    .inert(),
            )
        }
        _ => None,
    }
}

fn lifted_radial_chip(
    rc: &RenderCtx,
    kind: RadialKind,
    pal: RadialPalette,
    card_data: &Card,
    sz: [f32; 2],
    k_card: f32,
    active_drag: bool,
) -> El {
    let t = rc.t;
    let i = card_data.node;
    let raw_title = chip_title(t, card_data);
    let (display_title, st, pad_x, min_h, _) = chip_metrics(kind, &raw_title, k_card, false, None);
    let w = sz[0].max(64.0);
    let h = sz[1].max(min_h);
    let inner = row()
        .w_full()
        .h_full()
        .center()
        .px(pad_x)
        .clip_rounded(0.0)
        .child(text(display_title).font(st).color(pal.ink).truncate().shrink().min_w(0.0));
    match kind {
        RadialKind::Dither => el()
            .size(w, h)
            .role("listitem")
            .label(t.nodes[i].label.clone())
            .child(
                el().pin(Some(3.0), Some(3.0), Some(-3.0), Some(-3.0))
                    .fill(pal.ink)
                    .inert(),
            )
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .fill(pal.ground)
                    .border(2.0, pal.ink)
                    .border_layout()
                    .child(inner),
            ),
        RadialKind::Amoeba => el()
            .size(w, h)
            .role("listitem")
            .label(t.nodes[i].label.clone())
            .radius(AMOEBA_CARD_RADIUS)
            .fill(pal.ground)
            .border(1.5, if active_drag { pal.accent } else { pal.ink })
            .border_layout()
            .child(inner),
    }
}

fn chip_title(t: &crate::map::Tree, card_data: &Card) -> String {
    let face = board::card_face(t, card_data);
    let joined: String = face.title.iter().map(|r| r.t.as_str()).collect();
    let trimmed = joined.trim();
    if trimmed.is_empty() {
        t.nodes[card_data.node].label.trim().to_string()
    } else {
        trimmed.to_string()
    }
}

fn chip_metrics(
    kind: RadialKind,
    raw_title: &str,
    k_card: f32,
    hovered: bool,
    zone_cap: Option<(f32, f32)>,
) -> (String, rune::TextStyle, f32, f32, f32) {
    let base_max_w = if hovered {
        260.0
    } else if let Some((zw, _)) = zone_cap {
        zw
    } else {
        (98.0 * k_card).max(74.0)
    };
    let base_h = (27.0 * k_card).clamp(22.0, 32.0);
    let min_h = if hovered {
        base_h
    } else if let Some((_, zh)) = zone_cap {
        base_h.min(zh)
    } else {
        base_h
    };
    match kind {
        RadialKind::Dither => (
            raw_title.to_uppercase(),
            styles::radial_mono(11.5, 600.0, 13.0).tracking(0.24),
            8.0,
            min_h,
            base_max_w,
        ),
        RadialKind::Amoeba => (
            raw_title.to_string(),
            styles::radial_mono(12.0, 500.0, 14.0),
            10.0,
            min_h,
            base_max_w,
        ),
    }
}

fn html_header_style() -> rune::TextStyle {
    styles::radial_display(26.0, 700.0, 28.0).tracking(-0.26)
}

fn legend_row_style() -> rune::TextStyle {
    styles::radial_mono(12.0, 500.0, 14.0).tracking(0.72)
}

fn html_subtext_style() -> rune::TextStyle {
    styles::radial_mono(12.0, 400.0, 16.8)
}

fn runs_plain(runs: &[Run]) -> String {
    runs.iter().map(|r| r.t.as_str()).collect()
}

fn render_preamble_mono(blocks: &[Block], pal: RadialPalette, inner_w: f32) -> El {
    let body_st = html_subtext_style();
    let head_st = styles::radial_mono(12.0, 600.0, 16.8);
    let mut out = col().w(inner_w).gap(space::PX_8);
    for bl in blocks {
        match &bl.kind {
            Kind::Paragraph { runs } => {
                let s = runs_plain(runs);
                if !s.trim().is_empty() {
                    out = out.child(text(s).font(body_st).color(pal.ink).w(inner_w).wrap());
                }
            }
            Kind::Heading { text: h, .. } => {
                if !h.trim().is_empty() {
                    out = out.child(text(h.clone()).font(head_st).color(pal.ink).w(inner_w).wrap());
                }
            }
            Kind::List(list) => {
                let mut list_col = col().w(inner_w).gap(space::PX_4);
                for (idx, item) in list.items.iter().enumerate() {
                    let prefix = match item.task {
                        Task::Done => "[x] ".to_string(),
                        Task::Todo => "[ ] ".to_string(),
                        Task::None if list.ordered => format!("{}. ", list.start + idx as u64),
                        Task::None => "- ".to_string(),
                    };
                    let mut parts = Vec::new();
                    for sub in &item.blocks {
                        if let Kind::Paragraph { runs } = &sub.kind {
                            let s = runs_plain(runs);
                            if !s.trim().is_empty() {
                                parts.push(s);
                            }
                        }
                    }
                    let line = format!("{prefix}{}", parts.join(" "));
                    list_col = list_col.child(text(line).font(body_st).color(pal.ink).w(inner_w).wrap());
                }
                out = out.child(list_col);
            }
            Kind::Quote { blocks: inner } | Kind::Alert { blocks: inner, .. } => {
                out = out.child(
                    row()
                        .w(inner_w)
                        .gap(space::PX_8)
                        .child(el().w(2.0).fill(pal.ink.alpha(0.35)))
                        .child(render_preamble_mono(inner, pal, (inner_w - 10.0).max(80.0))),
                );
            }
            Kind::Code { text: code, .. } if !code.trim().is_empty() => {
                out = out.child(text(code.trim().to_string()).font(body_st).color(pal.ink).w(inner_w).wrap());
            }
            _ => {}
        }
    }
    out
}

fn radial_hud_card(
    rc: &RenderCtx,
    kind: RadialKind,
    pal: RadialPalette,
    key: &'static str,
    origin: (f32, f32),
    content: El,
) -> El {
    let face = match kind {
        RadialKind::Dither => el()
            .fill(pal.ground)
            .radius(0.0)
            .border(2.0, pal.ink)
            .border_layout()
            .child(content),
        RadialKind::Amoeba => el()
            .fill(pal.ground)
            .radius(AMOEBA_CARD_RADIUS)
            .clip_rounded(AMOEBA_CARD_RADIUS)
            .border(1.5, pal.ink)
            .border_layout()
            .border_dash(1.5, 3.0)
            .child(content),
    };
    let mut wrap = el()
        .key(rc.key(key))
        .origin(origin.0, origin.1)
        .motion(rc.glide_spring())
        .child_exit(Transition::none());
    if kind == RadialKind::Dither {
        wrap = wrap.child(
            el().pin(Some(3.0), Some(3.0), Some(-3.0), Some(-3.0))
                .fill(pal.ink)
                .inert(),
        );
    }
    wrap.child(face)
}

fn corner_top_left(
    rc: &RenderCtx,
    doc: &Doc,
    model: &board::Board,
    kind: RadialKind,
    pal: RadialPalette,
    view_h: f32,
) -> El {
    let s = rc.v.s;
    let title_text = model
        .header
        .map(|h| rc.t.nodes[h].label.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            rc.v.note()
                .and_then(|rel| std::path::Path::new(rel).file_stem().and_then(|n| n.to_str()))
                .unwrap_or("Board")
                .to_string()
        });
    let preamble = board::header_preamble(doc, rc.t, model).map(|(_, p)| p).unwrap_or_default();
    let has_preamble = !preamble.is_empty();
    let title_st = html_header_style();
    let title_truncated = rune::text::measure(&title_text, &[], title_st, None).0 > 280.0;
    let expandable = has_preamble || title_truncated;
    let is_expanded = expandable && s.board_header_expanded_of(rc.v.view);

    let pad_x = space::PX_12;
    let expanded_w = 320.0;
    let inner_w = expanded_w - pad_x * 2.0 - 4.0;

    let title_el = if is_expanded {
        text(title_text).key(rc.key("board-title")).font(title_st).color(pal.ink).w(inner_w).wrap()
    } else {
        text(title_text).key(rc.key("board-title")).font(title_st).color(pal.ink).max_w(280.0).truncate()
    };

    let mut head_row = el().px(pad_x).py(space::PX_8).child(title_el);
    if expandable {
        let fold_lbl = if is_expanded { "Fold board notes" } else { "Unfold board notes" };
        let sc_p = rc.scope();
        let sc_k = rc.scope();
        head_row = super::super::focus::stop(head_row)
            .key(rc.key("board-title-fold"))
            .focusable(true)
            .no_focus_ring()
            .label(fold_lbl)
            .cursor(rune::Cursor::Pointer)
            .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_p, |s| s.board_radial_toggle_header(tx)))
            .on_key(move |s: &mut App, ev: &rune::KeyEvent, tx| {
                if ev.mods != rune::Mods::default() {
                    return false;
                }
                s.in_view(&sc_k, |s| match ev.key {
                    rune::Key::Escape if s.board_header_expanded() => {
                        s.board_set_header_expanded(false);
                        s.keys_to_note(tx);
                        tx.animated();
                        true
                    }
                    rune::Key::Enter => {
                        s.board_radial_toggle_header(tx);
                        true
                    }
                    rune::Key::Text(ref t) if t == " " => {
                        s.board_radial_toggle_header(tx);
                        true
                    }
                    _ => false,
                })
            });
    }

    let card_inner = if is_expanded {
        let mut c = col().w(expanded_w).child(head_row);
        if has_preamble {
            let max_body_h = (view_h * 0.44).clamp(140.0, 320.0);
            let rendered = render_preamble_mono(&preamble, pal, inner_w);
            let fold_k = rc.key("board-title-fold");
            c = c.child(
                col()
                    .key(rc.key("board-title-body"))
                    .w(expanded_w)
                    .max_h(max_body_h)
                    .px(pad_x)
                    .pt(space::PX_2)
                    .pb(space::PX_12)
                    .clip_soft(0.0)
                    .scroll(ScrollSpec { stick_bottom: false })
                    .on_press(move |_: &mut App, tx: &mut Tx| tx.focus(fold_k.clone(), false))
                    .child(rendered),
            );
        }
        c
    } else {
        head_row
    };

    let card = radial_hud_card(rc, kind, pal, "board-header-card", (0.0, 0.0), card_inner);

    let top_y = if rc.v.is_primary() && rc.v.focus() {
        space::FLOAT_EDGE + super::super::tokens::size::CONTROL_DIALOG + space::PX_8
    } else {
        space::FLOAT_EDGE
    };
    let mut stack = col()
        .key(rc.key("board-radial-tl"))
        .pin(Some(space::FLOAT_EDGE), Some(top_y), None, None)
        .gap(space::PX_8)
        .paint_order(32)
        .on_drag(|_: &mut App, _: &mut Drag, _: &mut Tx| {})
        .child(card);

    if let Some(tag) = rc.filters.tag_filter {
        let tag_owned = tag.to_string();
        let sc_tg = rc.scope();
        stack = stack.child(
            TagBadge::tag(rc.v.p, tag_owned.clone())
                .key(rc.key("board-solo-tag"))
                .on_surface(pal.ground)
                .removable(rc.key("board-solo-clear"), format!("Show all tags, not only {tag_owned}"), move |s: &mut App, tx| {
                    s.in_view(&sc_tg, |s| s.board_toggle_tag_filter(&tag_owned, tx))
                }),
        );
    }
    stack
}

fn corner_top_right(
    rc: &RenderCtx,
    model: &board::Board,
    kind: RadialKind,
    pal: RadialPalette,
) -> El {
    let t = rc.t;
    let st = legend_row_style();
    let is_expanded = rc.v.s.board_radial_legend_expanded_of(rc.v.view);
    let toggle_lbl = if is_expanded { "Collapse columns legend" } else { "Expand columns legend" };
    let sc_p = rc.scope();
    let sc_k = rc.scope();
    let toggle_row = super::super::focus::stop(el())
        .key(rc.key("board-radial-legend-toggle"))
        .focusable(true)
        .no_focus_ring()
        .label(toggle_lbl)
        .cursor(rune::Cursor::Pointer)
        .px(space::PX_12)
        .py(space::PX_8)
        .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_p, |s| s.board_toggle_radial_legend(tx)))
        .on_key(move |s: &mut App, ev: &rune::KeyEvent, tx| {
            if ev.mods != rune::Mods::default() {
                return false;
            }
            s.in_view(&sc_k, |s| match ev.key {
                rune::Key::Escape if s.board_radial_legend_expanded() => {
                    s.board_set_radial_legend_expanded(false);
                    s.keys_to_note(tx);
                    tx.animated();
                    true
                }
                rune::Key::Enter => {
                    s.board_toggle_radial_legend(tx);
                    true
                }
                rune::Key::Text(ref t) if t == " " => {
                    s.board_toggle_radial_legend(tx);
                    true
                }
                _ => false,
            })
        })
        .child(text("Columns").font(st).color(pal.ink));

    let card_inner = if is_expanded {
        let leg_k = rc.key("board-radial-legend-toggle");
        let mut rows = col()
            .key(rc.key("board-radial-legend-body"))
            .items_end()
            .gap(6.0)
            .px(space::PX_12)
            .pt(space::PX_2)
            .pb(space::PX_10)
            .on_press(move |_: &mut App, tx: &mut Tx| tx.focus(leg_k.clone(), false));
        for (ring_idx, col_data) in model.columns.iter().enumerate() {
            let hid = col_data.key_id(t);
            let col_name = t.nodes[col_data.heading].label.trim().to_uppercase();
            let count = col_data.filtered_cards(t, rc.filters).len();
            let line = format!("{:02} {col_name} · {count}", ring_idx + 1);
            let fg = if rc.sel == Some(hid) { pal.accent } else { pal.ink };
            let sc_r1 = rc.scope();
            let sc_r2 = rc.scope();
            let leg_k2 = rc.key("board-radial-legend-toggle");
            rows = rows.child(
                el().key(rc.key(&format!("board-radial-count:{hid}")))
                    .cursor(rune::Cursor::Pointer)
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        s.in_view(&sc_r1, |s| s.board_click(hid, true, false, tx));
                        tx.focus(leg_k2.clone(), false);
                    })
                    .on_double_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_r2, |s| s.board_click(hid, true, true, tx)))
                    .child(text(line).font(st).color(fg)),
            );
        }
        let (done, total) = model.stats(t);
        if total > 0 {
            rows = rows.child(el().mt(4.0).child(progress_summary(
                rc.v.p,
                rc.key("board-progress"),
                done,
                total,
                pal.ink,
                ProgressRailSize::Md,
                format!("{done} of {total} tasks done"),
            )));
        }
        col().items_end().child(toggle_row).child(rows)
    } else {
        toggle_row
    };

    let card = radial_hud_card(rc, kind, pal, "board-legend-card", (1.0, 0.0), card_inner);

    let top_y = if rc.v.is_primary() && rc.v.focus() {
        space::FLOAT_EDGE + super::super::tokens::size::CONTROL_DIALOG + space::PX_8
    } else {
        space::FLOAT_EDGE
    };
    el().key(rc.key("board-radial-tr"))
        .pin(None, Some(top_y), Some(space::FLOAT_EDGE), None)
        .paint_order(32)
        .on_drag(|_: &mut App, _: &mut Drag, _: &mut Tx| {})
        .child(card)
}

fn corner_bottom_left(
    rc: &RenderCtx,
    model: &board::Board,
    kind: RadialKind,
    pal: RadialPalette,
) -> Option<El> {
    let s = rc.v.s;
    let board = rc.v.board();
    let p = rc.v.p;
    let st = legend_row_style();
    let input_st = html_subtext_style();
    let hint_st = styles::radial_mono(10.5, 400.0, 14.0);
    if let Some(comp) = &board.composer {
        let col_label = model
            .columns
            .iter()
            .enumerate()
            .find(|(_, c)| c.key_id(rc.t) == comp.col)
            .map(|(idx, c)| format!("{:02} {}", idx + 1, rc.t.nodes[c.heading].label.trim().to_uppercase()));
        let ctx_line = match (col_label, comp.lane.as_ref().and_then(|l| l.as_deref())) {
            (Some(col_s), Some(tag)) => Some(format!("{col_s} · {tag}")),
            (Some(col_s), None) => Some(col_s),
            _ => None,
        };
        let sc_ed = rc.scope();
        let sc_ch = rc.scope();
        let sc_k = rc.scope();
        let field = super::super::focus::stop(rune::text_input(&comp.edit, input_st))
            .key(rc.key(crate::board_app::COMPOSER_FIELD))
            .w_full()
            .wrap_anywhere()
            .color(pal.ink)
            .hint("Task title", pal.muted)
            .caret(pal.ink, p.sel)
            .label("New task title")
            .spellcheck(s.settings().spellcheck)
            .reveal_caret_on_focus(true)
            .on_edit(move |s: &mut App| s.board_composer_edit_of(&sc_ed))
            .on_input_change(move |s: &mut App, _| s.in_view(&sc_ch, |s| s.ac_after_edit()))
            .on_input_key(move |s: &mut App, ev: &rune::KeyEvent, tx| s.in_view(&sc_k, |s| s.board_composer_key(ev, tx)));
        let km = &s.keymap;
        let hint_line = format!(
            "{} add · {} open · {} done",
            km.label("field.submit"),
            km.label("field.submit-open"),
            km.label("field.cancel"),
        );
        let mut inner = col()
            .key(rc.key(crate::board_app::COMPOSER))
            .w(284.0)
            .px(space::PX_12)
            .py(space::PX_10)
            .gap(space::PX_8);
        if let Some(lbl) = ctx_line {
            inner = inner.child(text(lbl).font(st).color(pal.ink));
        }
        inner = inner
            .child(field)
            .child(text(hint_line).font(hint_st).color(pal.muted));
        let card = radial_hud_card(rc, kind, pal, "board-radial-add-card", (0.0, 1.0), inner);
        return Some(
            el().key(rc.key("board-radial-bl"))
                .pin(Some(space::FLOAT_EDGE), None, None, Some(space::FLOAT_EDGE))
                .paint_order(32)
                .on_drag(|_: &mut App, _: &mut Drag, _: &mut Tx| {})
                .child(card),
        );
    }
    if let Some(nc) = &board.new_column {
        let sc_ed = rc.scope();
        let sc_k = rc.scope();
        let sc_l = rc.scope();
        let field = super::super::focus::stop(rune::text_input(&nc.edit, input_st))
            .key(rc.key(crate::board_app::NEW_COL_FIELD))
            .single_line()
            .w_full()
            .color(pal.ink)
            .hint("Column title", pal.muted)
            .caret(pal.ink, p.sel)
            .label("New column title")
            .on_edit(move |s: &mut App| s.board_new_column_edit_of(&sc_ed))
            .on_input_key(move |s: &mut App, ev: &rune::KeyEvent, tx| s.in_view(&sc_k, |s| s.board_new_column_key(ev, tx)));
        let inner = col()
            .key(rc.key("board-new-col"))
            .w(260.0)
            .px(space::PX_12)
            .py(space::PX_10)
            .gap(space::PX_8)
            .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_l, |s| s.board_new_col_laid_out(r, tx)))
            .child(text("New column").font(st).color(pal.ink))
            .child(field)
            .child(text("Enter add · Esc cancel").font(hint_st).color(pal.muted));
        let card = radial_hud_card(rc, kind, pal, "board-radial-add-card", (0.0, 1.0), inner);
        return Some(
            el().key(rc.key("board-radial-bl"))
                .pin(Some(space::FLOAT_EDGE), None, None, Some(space::FLOAT_EDGE))
                .paint_order(32)
                .on_drag(|_: &mut App, _: &mut Drag, _: &mut Tx| {})
                .child(card),
        );
    }
    if rc.editable && !model.columns.is_empty() {
        let target_col_id = rc
            .sel
            .and_then(|sid| rc.t.find(sid))
            .and_then(|idx| {
                model
                    .find_column(idx)
                    .or_else(|| model.find_card_column(idx))
                    .map(|ci| model.columns[ci].key_id(rc.t))
            })
            .unwrap_or_else(|| model.columns[0].key_id(rc.t));
        let sc_p = rc.scope();
        let sc_k = rc.scope();
        let add_row = super::super::focus::stop(row())
            .key(rc.key("board-radial-add"))
            .focusable(true)
            .no_focus_ring()
            .label("New task")
            .cursor(rune::Cursor::Pointer)
            .center_y()
            .gap(space::PX_6)
            .px(space::PX_12)
            .py(space::PX_8)
            .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_p, |s| s.board_new_card(target_col_id, tx)))
            .on_key(move |s: &mut App, ev: &rune::KeyEvent, tx| {
                if ev.mods == rune::Mods::default()
                    && (ev.key == rune::Key::Enter || matches!(&ev.key, rune::Key::Text(t) if t == " "))
                {
                    s.in_view(&sc_k, |s| s.board_new_card(target_col_id, tx));
                    true
                } else {
                    false
                }
            })
            .child(icon(&icons::PLUS, 12.0).color(pal.ink))
            .child(text("New task").font(st).color(pal.ink));
        let card = radial_hud_card(rc, kind, pal, "board-radial-add-card", (0.0, 1.0), add_row);
        return Some(
            el().key(rc.key("board-radial-bl"))
                .pin(Some(space::FLOAT_EDGE), None, None, Some(space::FLOAT_EDGE))
                .paint_order(32)
                .on_drag(|_: &mut App, _: &mut Drag, _: &mut Tx| {})
                .child(card),
        );
    }
    None
}

fn corner_bottom_right(
    rc: &RenderCtx,
    kind: RadialKind,
    pal: RadialPalette,
    cam: crate::board_app::RadialCamera,
) -> El {
    let board = rc.v.board();
    if let Some(undo) = &board.inline_undo {
        return el()
            .key(rc.key("board-radial-br"))
            .pin(None, None, Some(space::FLOAT_EDGE), Some(space::FLOAT_EDGE))
            .w(280.0)
            .paint_order(32)
            .child(board_undo_row_el(rc, undo, false));
    }
    let st = legend_row_style();
    let pct = (cam.zoom * 100.0).round() as i32;
    let moved = (cam.zoom - 1.0).abs() > 0.01 || cam.pan[0].abs() > 1.0 || cam.pan[1].abs() > 1.0;
    let sc_o = rc.scope();
    let sc_r = rc.scope();
    let sc_i = rc.scope();
    let zoom_row = row()
        .center_y()
        .child(
            el().key(rc.key("board-radial-zoom-out"))
                .label("Zoom out")
                .cursor(rune::Cursor::Pointer)
                .px(space::PX_10)
                .py(space::PX_8)
                .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_o, |s| s.board_radial_zoom_step(0.8, tx)))
                .child(text("−").font(st).color(pal.ink)),
        )
        .child(
            el().key(rc.key("board-radial-zoom-reset"))
                .label(if moved { "Reset view (Ctrl+0)" } else { "Default view" })
                .cursor(rune::Cursor::Pointer)
                .px(space::PX_6)
                .py(space::PX_8)
                .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_r, |s| s.board_radial_zoom_reset(tx)))
                .child(text(format!("{pct}%")).font(st).color(pal.ink)),
        )
        .child(
            el().key(rc.key("board-radial-zoom-in"))
                .label("Zoom in")
                .cursor(rune::Cursor::Pointer)
                .px(space::PX_10)
                .py(space::PX_8)
                .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_i, |s| s.board_radial_zoom_step(1.25, tx)))
                .child(text("+").font(st).color(pal.ink)),
        );
    let card = radial_hud_card(rc, kind, pal, "board-radial-zoom", (1.0, 1.0), zoom_row);
    el().key(rc.key("board-radial-br"))
        .pin(None, None, Some(space::FLOAT_EDGE), Some(space::FLOAT_EDGE))
        .paint_order(32)
        .on_drag(|_: &mut App, _: &mut Drag, _: &mut Tx| {})
        .child(card)
}

fn sector_label_center(base: [f32; 2], center: [f32; 2], size: [f32; 2]) -> [f32; 2] {
    let dx = base[0] - center[0];
    let dy = base[1] - center[1];
    let dist = dx.hypot(dy).max(1.0);
    let ux = dx / dist;
    let uy = dy / dist;
    let extra_x = ux * (size[0] * 0.5 * ux.abs() + 4.0);
    let extra_y = uy * (size[1] * 0.5 * uy.abs() + 2.0);
    [base[0] + extra_x, base[1] + extra_y]
}
