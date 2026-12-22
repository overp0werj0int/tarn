//! Canvas Overview minimap (`CanvasOverview`) — one of the three canonical Canvas Mode
//! components (`SPEC.md`).
//!
//! Renders a compact bird's-eye overview of every card/group on the canvas and an accent frame
//! showing the current viewport; clicking or dragging inside it pans the canvas smoothly. Locked
//! to two sizes: `CanvasOverviewSize::Sm` (148 × 96 pt) and `CanvasOverviewSize::Md` (184 × 118
//! pt).

use rune::{Drag, El, Live, Shape, Tx, el};

use super::popup_frame;
use crate::app::App;
use crate::roles::Roles;
use crate::theme::Pal;
use crate::ui::tokens::{radius, space};

/// Size preset for [`CanvasOverview`] — locked to 2 sizes maximum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasOverviewSize {
    /// Compact 148 × 96 pt overview minimap.
    Sm,
    /// Standard 184 × 118 pt overview minimap.
    Md,
}

impl CanvasOverviewSize {
    pub const fn dims(self) -> [f32; 2] {
        match self {
            CanvasOverviewSize::Sm => [148.0, 96.0],
            CanvasOverviewSize::Md => [184.0, 118.0],
        }
    }
}

/// One card or group rectangle projected into the overview minimap.
#[derive(Clone, Copy, Debug)]
pub struct OverviewItem {
    pub rect: [f32; 4],
    pub is_group: bool,
    pub selected: bool,
}

type PanHandler = Box<dyn Fn(&mut App, [f32; 2], &mut Tx)>;

/// Builder for the Canvas Overview minimap card.
pub struct CanvasOverview<'a> {
    p: &'a Pal,
    key: String,
    size: CanvasOverviewSize,
    items: Vec<OverviewItem>,
    /// Current viewport in world coordinates `[x, y, w, h]`.
    viewport: [f32; 4],
    /// Optional GPU live offset for the viewport indicator frame so panning never needs a rebuild.
    live_viewport: Option<&'a Live<[f32; 2]>>,
    /// Optional callback receiving `[x0, y0, ox, oy, scale]` so callers can sync `live_viewport`.
    on_xform: Option<Box<dyn FnOnce([f32; 5]) + 'a>>,
    on_pan: Option<PanHandler>,
}

impl<'a> CanvasOverview<'a> {
    pub fn new(
        p: &'a Pal,
        key: impl Into<String>,
        items: Vec<OverviewItem>,
        viewport: [f32; 4],
    ) -> Self {
        Self {
            p,
            key: key.into(),
            size: CanvasOverviewSize::Md,
            items,
            viewport,
            live_viewport: None,
            on_xform: None,
            on_pan: None,
        }
    }

    pub fn size(mut self, size: CanvasOverviewSize) -> Self {
        self.size = size;
        self
    }

    /// Drives the viewport indicator frame position via a `Live<[f32; 2]>` offset (`N1`).
    pub fn live_viewport(
        mut self,
        live: &'a Live<[f32; 2]>,
        on_xform: impl FnOnce([f32; 5]) + 'a,
    ) -> Self {
        self.live_viewport = Some(live);
        self.on_xform = Some(Box::new(on_xform));
        self
    }

    pub fn on_pan(mut self, f: impl Fn(&mut App, [f32; 2], &mut Tx) + 'static) -> Self {
        self.on_pan = Some(Box::new(f));
        self
    }

    pub fn el(self) -> El {
        let p = self.p;
        let c = Roles::new(p);
        let [w, h] = self.size.dims();
        let pad = space::PX_8;
        let inner_w = (w - 2.0 * pad).max(16.0);
        let inner_h = (h - 2.0 * pad).max(16.0);

        // Compute world bounding box from items only (falling back to viewport when empty) so
        // panning the camera never shifts the minimap scale or forces a CPU view rebuild (`N1`).
        let (mut x0, mut y0, mut x1, mut y1) = if let Some(first) = self.items.first() {
            (
                first.rect[0],
                first.rect[1],
                first.rect[0] + first.rect[2].max(1.0),
                first.rect[1] + first.rect[3].max(1.0),
            )
        } else {
            (
                self.viewport[0],
                self.viewport[1],
                self.viewport[0] + self.viewport[2].max(1.0),
                self.viewport[1] + self.viewport[3].max(1.0),
            )
        };
        for it in &self.items {
            x0 = x0.min(it.rect[0]);
            y0 = y0.min(it.rect[1]);
            x1 = x1.max(it.rect[0] + it.rect[2]);
            y1 = y1.max(it.rect[1] + it.rect[3]);
        }
        let span = (x1 - x0).max(y1 - y0).max(400.0);
        let margin = (span * 0.22).max(180.0);
        x0 -= margin;
        y0 -= margin;
        x1 += margin;
        y1 += margin;

        let bw = (x1 - x0).max(1.0);
        let bh = (y1 - y0).max(1.0);
        let scale = (inner_w / bw).min(inner_h / bh);
        let ox = pad + (inner_w - bw * scale) * 0.5;
        let oy = pad + (inner_h - bh * scale) * 0.5;
        if let Some(cb) = self.on_xform {
            cb([x0, y0, ox, oy, scale]);
        }

        let to_mini = |r: [f32; 4]| -> [f32; 4] {
            [
                ox + (r[0] - x0) * scale,
                oy + (r[1] - y0) * scale,
                (r[2] * scale).max(2.0),
                (r[3] * scale).max(2.0),
            ]
        };

        let group_fill = c.faint.alpha(if p.dark { 0.14 } else { 0.12 });
        let card_fill = c.dim.alpha(if p.dark { 0.34 } else { 0.28 });
        let sel_fill = c.accent.alpha(if p.dark { 0.45 } else { 0.38 });

        let mut shape = Shape::new();
        for it in self.items.iter().filter(|i| i.is_group) {
            let mr = to_mini(it.rect);
            shape = shape.rounded_rect(mr, 2.0, group_fill);
        }
        for it in self.items.iter().filter(|i| !i.is_group) {
            let mr = to_mini(it.rect);
            shape = shape.rounded_rect(mr, 1.5, if it.selected { sel_fill } else { card_fill });
        }

        // Viewport indicator frame: driven by `live_viewport` when provided so wheel/drag pan
        // updates the frame on the GPU with zero tree diffs (`N1`).
        let vw_mini = (self.viewport[2] * scale).clamp(6.0, w - 4.0);
        let vh_mini = (self.viewport[3] * scale).clamp(6.0, h - 4.0);
        let vp_el = if let Some(live_vp) = self.live_viewport {
            Some(
                el().key(format!("{}-vp", self.key))
                    .pin(Some(0.0), Some(0.0), None, None)
                    .size(vw_mini, vh_mini)
                    .radius(2.0)
                    .fill(c.accent.alpha(0.08))
                    .border(1.25, c.accent)
                    .live_offset(live_vp)
                    .inert(),
            )
        } else {
            let vr = to_mini(self.viewport);
            let vx0 = vr[0].clamp(2.0, w - 4.0);
            let vy0 = vr[1].clamp(2.0, h - 4.0);
            let vx1 = (vr[0] + vr[2]).clamp(vx0 + 4.0, w - 2.0);
            let vy1 = (vr[1] + vr[3]).clamp(vy0 + 4.0, h - 2.0);
            shape = shape.rounded_rect([vx0, vy0, vx1 - vx0, vy1 - vy0], 2.0, c.accent.alpha(0.08));
            shape = shape.stroke(
                vec![[vx0, vy0], [vx1, vy0], [vx1, vy1], [vx0, vy1], [vx0, vy0]],
                1.25,
                c.accent,
            );
            None
        };

        let mut frame = popup_frame(el(), p)
            .key(self.key)
            .size(w, h)
            .radius(radius::DIALOG)
            .clip_rounded(radius::DIALOG)
            .role("region")
            .label("Canvas overview")
            .child(rune::canvas(shape).size(w, h).inert())
            .children(vp_el);

        if let Some(on_pan) = self.on_pan {
            frame = frame
                .cursor(rune::Cursor::Pointer)
                .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
                    if matches!(d.phase, rune::Phase::Down | rune::Phase::Move) {
                        let wx = x0 + (d.x - ox) / scale;
                        let wy = y0 + (d.y - oy) / scale;
                        (on_pan)(s, [wx, wy], tx);
                    }
                });
        }
        frame
    }
}
