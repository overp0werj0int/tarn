//! Map layout tile schematics (MAP-089): each tile draws the real layout pass on a small sample
//! tree so it cannot drift from what picking it does.

use rune::{El, LineCap, Shape};

use super::{brace, branch_color, tapered_on};
use crate::map::{Layout, ROOT, Tree};
use crate::map_fold::Folds;
use crate::map_geom::line_width;
use crate::map_layout::{Metrics, layout};
use crate::roles::Roles;
use crate::ui::layouts::THUMB;

const INSET: f32 = 5.0;

const SAMPLE: &str = "# R\n\n## A\n\n- a\n- b\n\n## B\n\n## C\n";
/// Both sides draws six branches, three a side, so its plate is no wider than the others' and
/// its drawing is not shrunk to fit.
const SAMPLE_BOTH: &str = "# R\n\n## A\n\n## B\n\n## C\n\n## D\n\n## E\n\n## F\n";

pub(in crate::ui) fn schematic(p: &'static crate::theme::Pal, l: Layout) -> El {
    let key = (l, std::ptr::from_ref(p) as usize);
    rune::memo(format!("layout-thumb:{}", l.word()), key, move || {
        let c = Roles::new(p);
        let sample = if l == Layout::Both { SAMPLE_BOTH } else { SAMPLE };
        let src = format!("---\nmarkmap:\n  layout: {}\n---\n{sample}", l.word());
        let tree: Tree = crate::map::build(&crate::blocks::build(&src), &src, "");
        let pad_b = if matches!(l, Layout::Down | Layout::Up) { 3.0 } else { 0.0 };
        let m = Metrics { sh: 26.0, sv: 7.0, pad_x: 0.0, pad_b, min_h: 0.0, max_w: 1000.0, heading_max_w: 1000.0 };
        let size = |i: usize| match tree.nodes[i].depth {
            0 => [44.0, 13.0],
            1 => [30.0, 9.0],
            _ => [22.0, 6.0],
        };
        let laid = layout(&tree, &Folds::default(), m, size, |_| [0.0, 0.0]);
        let [x0, y0, x1, y1] = laid.bounds;
        let [pw, ph] = THUMB;
        let k = ((pw - 2.0 * INSET) / (x1 - x0)).min((ph - 2.0 * INSET) / (y1 - y0));
        let at = |[x, y]: [f32; 2]| [pw / 2.0 + (x - (x0 + x1) / 2.0) * k, ph / 2.0 + (y - (y0 + y1) / 2.0) * k];
        let mut shape = Shape::new();
        for &i in &laid.shown {
            let color = branch_color(&c, tree.nodes[i].branch);
            if let Some(b) = laid.ringless_branch(&tree, i) {
                let segs: Vec<_> = b.segments().into_iter().map(|s| s.map(at)).collect();
                shape = tapered_on(shape, &segs, (b.lw * k * 1.6).max(1.0), color);
            }
        }
        for &i in &laid.shown {
            let Some(p) = laid.at[i] else { continue };
            let bar = if i == ROOT { c.strong } else { c.dim };
            let h = p.h - pad_b;
            let t = (h * k).max(2.0);
            let [bx0, by] = at([p.x, p.y + p.content(pad_b).0 + h / 2.0]);
            let [bx1, _] = at([p.right(), p.y]);
            shape = shape.line([bx0 + t / 2.0, by], [bx1 - t / 2.0, by], t, LineCap::Round, bar);
            let color = branch_color(&c, tree.nodes[i].branch);
            let lw = (line_width(p.depth) * k * 1.6).max(1.0);
            if p.braced() {
                let lw = (lw * 0.75).max(1.0);
                shape = brace(shape, at([p.x, p.y + p.line_top()]), [p.w * k, p.line_room() * k], p.overlined(), lw, color);
            } else if i != ROOT {
                shape = shape.line(at([p.x, p.line_y()]), at([p.right(), p.line_y()]), lw, LineCap::Round, color);
            }
        }
        rune::canvas(shape).size(pw, ph).inert()
    })
}
