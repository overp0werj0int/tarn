//! The map canvas (MAP-032 to MAP-045, MAP-055, MAP-075): the note's tree on a canvas that
//! pans and zooms without bounds. One world element carries the camera as live values; every
//! node, link and fold circle sits in it at its world place. Only what meets the canvas and
//! its overscan is built.

mod card;
mod layouts;
mod lightbox;

use std::hash::{Hash, Hasher};

use rune::{Color, Drag, El, LineCap, MagnifyEvent, Path, PointerButton, Shape, TextHighlight, TextStyle, Tx, WheelEvent, el, text};

use super::preview::{Cx, Hl, Look, Rich, Tone, look_ui_at};
pub(super) use layouts::schematic as layout_schematic;
pub(super) use lightbox::lightbox;
use super::components::Control;
use super::tokens::motion;
use super::{V, styles};
use crate::app::App;
use crate::blocks::Run;
use crate::map::{Body, Node, NodeKind, ROOT, Tree};
use crate::map_app::{self, Tier};
use crate::map_geom::{FOLD_DOT_R, FOLD_HIT_BACK, Place, line_width};
use crate::map_layout::{DropMark, Laid};
use crate::page;
use crate::roles::Roles;

/// Half the world element's side. The world is centred on the canvas's top-left, so its live
/// offset is the camera's pan and nodes sit at their world coordinates plus this.
const W: f32 = 131_072.0;
/// The drag ghost's offset from the pointer and width cap, in screen points.
const GHOST_DX: f32 = 16.0;
const GHOST_DY: f32 = 18.0;
const GHOST_MAX_W: f32 = 260.0;
const GHOST_EDGE: f32 = 8.0;

/// A node's key: its first source line, 1-based, or the root or footnotes group by name.
pub fn node_key(t: &Tree, i: usize) -> String {
    match t.nodes[i].kind {
        NodeKind::Root => "map-node:root".into(),
        NodeKind::Footnotes => "map-node:footnotes".into(),
        _ => format!("map-node:{}", t.nodes[i].own.start + 1),
    }
}

fn key_tail(key: &str) -> &str {
    key.strip_prefix("map-node:").unwrap_or(key)
}

/// The contrast the map's lines and marks keep against the page: 3:1 with room for the
/// rounding to 8-bit colour (MAP-074).
const GRAPHIC: f32 = 3.1;

/// A branch's colour on the page: the accent at the root, else the palette (MAP-040).
pub(super) fn branch_color(c: &Roles, branch: usize) -> Color {
    if branch == 0 {
        return Roles::readable_on(c.accent, c.bg, GRAPHIC);
    }
    let pal = [c.blue, c.green, c.orange, c.magenta, c.cyan, c.yellow];
    Roles::readable_on(pal[(branch - 1) % pal.len()], c.bg, GRAPHIC)
}

/// The look the map's labels and cards draw in: the page's, at the golden-ratio card width
/// (`map_layout::card_max_w`), with dim and faint lifted to read on the canvas, cards and
/// placeholders across all themes (MAP-074).
fn map_look(v: V) -> Look {
    let b = v.s.settings().size as f32;
    let mut look = look_ui_at(v, crate::map_layout::card_max_w(b));
    look.c.dim = look.c.readable_dim();
    let bg_card = look.c.on_page(look.c.card);
    let panel = look.c.on_page(look.c.panel);
    let tile_card = crate::roles::mix(crate::roles::mix(panel, look.c.text, look.c.raised.a), look.c.text, look.c.card.a);
    let mut faint = look.c.faint;
    for surf in [look.c.bg, bg_card, panel, tile_card] {
        faint = Roles::readable_on(faint, surf, 4.8);
    }
    look.c.faint = faint;
    look
}

/// Node `n`'s text as the reader sets it, in `st` (MAP-038): its inline runs after an ordered
/// item's number, with the `#tag`s at either end of its first line after that line's text
/// (MAP-053), or its label as it is. A done task's tags are neutral, as on its board card.
pub(super) fn label(cx: &Cx, n: &Node, st: TextStyle, color: Color) -> Rich {
    let plain = |t: String| Run { t, ..Run::default() };
    let runs = match (&n.body, &n.kind) {
        (Body::Runs(r), NodeKind::Item { marker, ordered: true, .. }) => std::iter::once(plain(format!("{marker} "))).chain(tags_last(r)).collect(),
        (Body::Runs(r), _) => tags_last(r),
        _ => vec![plain(map_app::shown_label(n))],
    };
    let cx = match n.kind {
        NodeKind::Item { task: crate::blocks::Task::Done, .. } => cx.tag_tone(super::components::TagTone::Neutral),
        _ => *cx,
    };
    cx.rich(&runs, Tone::top(color, st.size, 1.45))
}

/// `runs` with the `#tag`s at either end of the first line moved after its text, as a board
/// card's title reads before its tags (`board::split_card_edge_tags`). More lines start on a
/// line of their own, so the tags end the first.
fn tags_last(runs: &[Run]) -> Vec<Run> {
    let k = runs.iter().position(|r| r.soft || r.br);
    let first = &runs[..k.unwrap_or(runs.len())];
    let (mut out, tags) = crate::board::split_card_edge_tags(first);
    if tags.is_empty() {
        return runs.to_vec();
    }
    for tag in tags {
        out.push(Run { t: " ".into(), ..Run::default() });
        out.push(Run { t: format!("#{tag}"), link: Some(crate::blocks::Link::Tag(tag)), ..Run::default() });
    }
    if let Some(k) = k {
        out.push(Run { t: "\n".into(), br: true, ..Run::default() });
        out.extend_from_slice(&runs[k + 1..]);
    }
    out
}

/// Maximum height of a displayed (non-editing) mindmap text node: at most 7 lines of body text
/// (`map_layout::card_max_h(b)`), snapped down to whole lines (at least 3 lines) so the final
/// visible line is never sliced horizontally.
pub(crate) fn text_max_h(b: f32, lh: f32) -> f32 {
    let cap_h = crate::map_layout::card_max_h(b);
    let lines = (cap_h / lh.max(1.0)).floor().max(3.0);
    (lines * lh).ceil()
}

/// Sizes nodes as `node` draws them, for the layout (`App::map_laid`).
pub(crate) struct Sizer<'a> {
    v: V<'a>,
    look: Look,
}

impl<'a> Sizer<'a> {
    pub(crate) fn new(s: &'a App) -> Sizer<'a> {
        Self::for_view(s, None)
    }

    pub(crate) fn for_view(s: &'a App, view: Option<&'a crate::note_view::NoteViewSpec>) -> Sizer<'a> {
        let mut v = V::bare(s);
        v.view = view;
        Sizer { v, look: map_look(v) }
    }

    /// Node `i`'s content size: its card's, or its label wrapped at `max_w`, at least a line
    /// tall.
    pub(crate) fn size(&self, t: &Tree, i: usize, max_w: f32) -> [f32; 2] {
        let cx = Cx::map(self.v, &self.look, None);
        if let Body::Card(bl) = &t.nodes[i].body
            && let Some((_, size)) = card::card(&cx, bl, i, "", None)
        {
            return size;
        }
        let tier = map_app::tier(t, i);
        let st = map_app::style(tier, self.look.b, self.look.family, self.look.mono);
        let lh = page::line(st.size, if matches!(tier, Tier::Root | Tier::Head1) { 1.3 } else { 1.45 });
        let rich = label(&cx, &t.nodes[i], st, self.look.c.text);
        if rich.text.is_empty() {
            return [0.0, lh];
        }
        let anywhere = rune::text::RichLayoutOptions::new().wrap_anywhere();
        let (w, h) = rune::text::measure_with(&rich.text, &rich.spans, st, Some(max_w), anywhere);
        let cap = text_max_h(self.look.b, lh);
        [w.min(max_w).ceil(), h.max(lh).min(cap).ceil()]
    }
}

/// What a screen reader hears for node `i`, with `hidden` nodes folded away under it (MAP-075).
fn spoken(t: &Tree, i: usize, folded: bool, hidden: usize) -> String {
    let n = &t.nodes[i];
    let shown = map_app::shown_label(n);
    let name = if n.label.is_empty() || n.label == "\u{200b}" || shown == "\u{200b}" { "New node" } else { shown.as_str() };
    let mut s = format!("{name}, level {}", n.depth + 1);
    if !n.children.is_empty() {
        s += if folded { ", collapsed" } else { ", expanded" };
        if hidden > 0 {
            s += &format!(", {hidden} hidden");
        }
    }
    match n.kind {
        NodeKind::Item { task: crate::blocks::Task::Done, .. } => s += ", checked",
        NodeKind::Item { task: crate::blocks::Task::Todo, .. } => s += ", not checked",
        _ => {}
    }
    s
}

pub(super) fn canvas(v: V) -> El {
    let s = v.s;
    let sc = v.scope();
    let look = map_look(v);
    let cx = Cx::map(v, &look, None);
    let c = &look.c;
    let map_st = v.map();
    let t = s.map_tree_of(v.view);
    let drawn = s.map_drawn_of(v.view);
    let l = drawn.laid.clone();
    let cam = s.map_camera_of(v.view);
    let (nodes, links) = s.map_mounted_of(v.view);
    let sel = s.map_selected_of(v.view);
    let view = s.map_view_of(v.view);
    let rings = |i: usize| view.filter(|_| !t.nodes[i].children.is_empty()).map_or(Vec::new(), |v| l.rings(&t, i, &v.folds));
    let (b, prose, mono) = (look.b, look.family, look.mono);
    // A fold circle's or task box's target is at least 24 points on screen (MAP-041, MAP-073).
    // Pin detail level during active camera glides (`map_detail_zoom`) so zooming across
    // `hit_bucket` or compact-chip boundaries never thrashes mid-glide.
    let dz = s.map_detail_zoom_of(v.view);
    let bucket_zoom = 2f32.powi(map_app::hit_bucket(dz));
    let target = 24.0 / bucket_zoom;
    let hit = target.max(2.0 * FOLD_HIT_BACK);
    // Below 0.65× zoom, card hover chips switch to compact square icon-only buttons sized for
    // ~20 pt on screen so they stay usable at Fit zoom without bloating at 0.8×.
    let chip_compact = map_app::chip_compact_side(dz);
    let mut world = el()
        .key(v.key("map-world"))
        .pin(Some(-W), Some(-W), None, None)
        .size(2.0 * W, 2.0 * W)
        .transition(if v.is_primary() && s.mode_swapped { super::swap() } else { rune::Transition::none() })
        .child_exit(rune::Transition::none());
    if let Some(mv) = view {
        world = world.live_offset(&mv.live_pan).live_scale(&mv.live_zoom);
    }
    if s.map_gliding_of(v.view) {
        world = world.instant_changes();
    }
    // The subtree(s) a drag carries dim where they were (MAP-026, decision 0016).
    let drag = map_st.node_drag.as_ref().filter(|g| g.active);
    let moved_ranges: Vec<std::ops::Range<usize>> = drag
        .map(|g| {
            g.nodes
                .iter()
                .filter_map(|&nid| t.find(nid))
                .map(|m| m..t.nodes[m].end)
                .collect()
        })
        .unwrap_or_default();
    let is_moved = |i: usize| moved_ranges.iter().any(|r| r.contains(&i));
    let dim = |i: usize| drawn.alpha(i) * if is_moved(i) { 0.35 } else { 1.0 };
    let editing = s.map_editing_of(v.view);
    // The field over the node being edited: its place, room left of the text, style and size.
    let field_at = editing.and_then(|i| {
        let (e, p) = (map_st.inline.as_ref()?, l.at[i]?);
        let room = map_app::task_room(&t.nodes[i], b);
        let st = map_app::style(map_app::tier(&t, i), b, prose, mono);
        Some((i, p, room, st, map_app::field_size(&e.edit.text, p.w - 2.0 * l.metrics.pad_x - room, st, l.metrics.wrap_w(&t.nodes[i].kind))))
    });
    // The selected node sits under a glass card (MAP-055). Only its content grows under the glass
    // (`node`); its underline, links and fold ring stay put, so no line moves or breaks there.
    let glass = nodes.contains(&sel).then(|| l.at[sel]).flatten().map(|g| {
        let [w, h] = match field_at {
            Some((i, _, room, _, [fw, fh])) if i == sel => [g.w.max(fw + room + 2.0 * l.metrics.pad_x), g.h.max(fh + l.metrics.pad_b)],
            _ => [g.w, g.h],
        };
        let r = crate::map_layout::glass_rect(g, w, h, l.metrics.pad_b);
        (r, super::components::GLASS_R.min(r[3] / 2.0))
    });
    let lit = if map_st.canvas_focused { 1.0 } else { 0.6 };
    let rim = (1.0 / cam.1.max(map_app::ZOOM_MIN)).max(1.0);
    let sel_glass = glass.map(|([x, y, w, h], rad)| {
        super::components::Highlight::spatial("map", v.p, c, [x + W, y + W, w, h])
            .keys(v.key("map-glass"), v.key("map-selection"))
            .backdrop(super::components::GlassBackdrop::OpaqueBase)
            .radius(rad)
            .rim(rim)
            .lit(lit)
            .orders(None, None)
    });
    if let Some(base) = sel_glass.as_ref().and_then(|g| g.base_el()) {
        world = world.child(base);
    }
    // Explicitly selected map nodes (including focused when also selected) share the exact
    // `GLASS_PAD`/`GLASS_R` footprint (decision 0016).
    let multi_sel_boxes: Vec<(usize, [f32; 4], f32)> = view
        .filter(|mv| !mv.multi_sel.is_empty())
        .map(|mv| {
            nodes
                .iter()
                .copied()
                .filter(|&i| mv.multi_sel.contains(&t.nodes[i].id))
                .filter_map(|i| {
                    let g = l.at[i]?;
                    let r = crate::map_layout::glass_rect(g, g.w, g.h, l.metrics.pad_b);
                    let rad = super::components::GLASS_R.min(r[3] / 2.0);
                    Some((i, r, rad))
                })
                .collect()
        })
        .unwrap_or_default();
    // The add toolbar by a new node's glass (MAP-087), at Source's size on screen.
    let bar = s.map_new_node_of(v.view).zip(glass).zip(editing).map(|((new, (g, _)), i)| {
        let k = 1.0 / s.map_bar_zoom_of(v.view);
        (new, map_app::kind_bar_box(&l, i, g, k), k)
    });
    for &i in &links {
        world = world.child(link(v, &t, &l, i, c, dim(i)));
    }
    // Paint vertical curly brackets in the links layer (before selection masks) so the opaque
    // selection mask passes smoothly over braces identically to horizontal underlines, with no
    // unmount/fade animation when selection moves.
    for &i in &nodes {
        let Some(p) = l.at[i] else { continue };
        if !p.braced() {
            continue;
        }
        let line_h = p.line_room();
        let line_top = p.line_top();
        let lw = line_width(p.depth);
        let branch = branch_color(c, t.nodes[i].branch);
        let tail = key_tail(&node_key(&t, i)).to_string();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (p.w.to_bits(), line_h.to_bits(), p.overlined(), lw.to_bits(), color_bits(branch)).hash(&mut h);
        let shape = rune::memo(v.key(&format!("map-brace-s:{tail}")), h.finish(), move || {
            rune::canvas(brace(Shape::new(), [0.0, 0.0], [p.w, line_h], p.overlined(), lw, branch))
                .size(p.w, line_h)
                .inert()
        });
        world = world.child(
            el().key(v.key(&format!("map-brace:{tail}")))
                .pin(Some(p.x + W), Some(p.y + line_top + W), None, None)
                .size(p.w, line_h)
                .opacity(dim(i))
                .inert()
                .child(shape),
        );
    }
    // Mask branch underlines and vertical curly brackets inside selection borders while letting
    // node text, borders, and fold rings paint cleanly above.
    if let Some(([x, y, w, h], rad)) = glass {
        world = world.child(
            el().key(v.key("map-sel-mask"))
                .pin(Some(x + W), Some(y + W), None, None)
                .size(w, h)
                .radius(rad)
                .fill(c.bg)
                .inert(),
        );
    }
    for &(i, r, rad) in &multi_sel_boxes {
        if i == sel && glass.is_some() {
            continue;
        }
        world = world.child(
            el().key(v.key(&format!("map-multi-sel-mask:{}", t.nodes[i].id)))
                .pin(Some(r[0] + W), Some(r[1] + W), None, None)
                .size(r[2], r[3])
                .radius(rad)
                .fill(c.bg)
                .inert(),
        );
    }
    let is_card = matches!(v.view.map(|sp| &sp.id), Some(crate::note_view::ViewId::Card(_)));
    let query = if v.is_primary() {
        s.find_query()
    } else if is_card {
        s.canvas_find_query()
    } else {
        None
    };
    let opts = if v.is_primary() { s.find_opts() } else { crate::md::FindOpts::default() };
    let matcher = if v.is_primary() {
        s.find_matcher().ok().flatten()
    } else if is_card {
        s.canvas_find_matcher()
    } else {
        None
    };
    let cur = if v.is_primary() {
        matcher.as_ref().and_then(|_| s.map_hits().get(s.reader.find.cur).copied())
    } else {
        None
    };
    for &i in &nodes {
        let found = query.zip(matcher.as_ref()).map(|(q, m)| Found {
            q,
            opts,
            matcher: m,
            cur: if v.is_primary() {
                cur.filter(|h| h.node == i).map(|h| (h.pid, h.k))
            } else if i == sel {
                Some((None, 0))
            } else {
                None
            },
        });
        // Hover lights every element under the pointer, so a node under the add toolbar shows none.
        let covered = bar.and_then(|(_, r, _)| Some((r, l.at[i]?))).is_some_and(|([x, y, w, h], p)| {
            let [x0, y0, x1, y1] = p.rect();
            x0 < x + w && x < x1 && y0 < y + h && y < y1
        });
        let rings = rings(i);
        let folded = !rings.is_empty() && rings.iter().all(|r| r.folded);
        let hidden = rings.iter().filter(|r| r.folded).map(|r| r.side.nodes.len()).sum();
        let st = State { folded, hidden, selected: i == sel, editing: editing == Some(i), alpha: dim(i), no_hover: covered, target, chip_compact, found };
        world = world.child(node(&cx, &t, &l, i, st));
    }
    // The glass's top-lit rim, over the node. Paint it BEFORE fold targets so hover-revealed fold
    // controls sit above it. The rim stays at least a pixel wide on screen when zoomed out.
    if let Some(g) = sel_glass {
        world = world.child(g.rim_el());
    }
    for &(i, r, rad) in &multi_sel_boxes {
        let border_w = if i == sel { 1.0_f32.max(rim) } else { 1.5_f32.max(rim) };
        let border_alpha = if i == sel { 0.45 } else { 0.75 };
        world = world.child(
            super::components::selection_overlay(
                v.p,
                v.key(&format!("map-multi-sel:{}", t.nodes[i].id)),
                rad,
                border_w,
                border_alpha,
            )
            .pin(Some(r[0] + W), Some(r[1] + W), None, None)
            .size(r[2], r[3]),
        );
    }
    let p_pal = v.p;
    for &i in &nodes {
        let of = RingOf { v, t: &t, l: &l, i, editing: editing == Some(i), hit, p: p_pal, c, font: map_app::ui_chip_font(b) };
        for (nth, r) in rings(i).iter().enumerate() {
            world = world.children(fold(&of, r, nth).into_iter().flatten().map(|e| e.opacity(dim(i))));
        }
    }
    // Show Branch Only: small return-to-full-map icon on the side opposite to the branch's
    // expansion when focused on the isolated branch (hoverable on the branch row too).
    if let Some(br) = s.map_branch_root_of(v.view)
        && editing != Some(br)
        && let Some(p) = l.at[br]
    {
        let back_dir = p.dir.opposite();
        let ic = match back_dir {
            crate::map_geom::Dir::Left => &super::icons::CHEVRON_LEFT,
            crate::map_geom::Dir::Right => &super::icons::CHEVRON_RIGHT,
            crate::map_geom::Dir::Up => &super::icons::CHEVRON_UP,
            crate::map_geom::Dir::Down => &super::icons::CHEVRON_DOWN,
        };
        let [bx, by, bw, bh] = p.branch_back_box(map_app::BRANCH_BACK_SIDE, map_app::BRANCH_BACK_GAP);
        let focused_on_branch = sel == br;
        let tip = s.keymap.tip("Show full map", "map.branch-only");
        let tail = key_tail(&node_key(&t, br)).to_string();
        let branch_col = branch_color(c, t.nodes[br].branch);
        let sc_back = sc.clone();
        let btn = super::components::IconButton::new(p_pal, v.key("map-branch-back"), ic, tip)
            .size(super::components::IconButtonSize::Sm)
            .zone(super::tokens::Zone::Page)
            .tint(branch_col, branch_col)
            .cursor_pointer(true)
            .on_press(move |s: &mut App, tx| s.in_view(&sc_back, |s| s.map_exit_branch_only(tx)))
            .radius(bw / 2.0)
            .fill(c.bg)
            .border(1.5, branch_col)
            .border_layout();
        let wrap = el()
            .key(v.key("map-branch-back-wrap"))
            .pin(Some(bx + W), Some(by + W), None, None)
            .size(bw, bh)
            .hover_group_shared(v.key(&format!("map-row:{tail}")))
            .hover_motion(motion::hover_fade(), motion::hover_fade())
            .group_opacity(if focused_on_branch { 1.0 } else { 0.0 }, 1.0)
            .child(btn);
        world = world.child(wrap);
    }
    if let Some((_, p, room, st, [w, _])) = field_at {
        world = world.child(field(v, p, room, st, w, &l.metrics));
    }
    if let Some((new, [x, y, _, _], k)) = bar {
        world = world.child(kind_bar(v, new, [x, y], k));
    }
    if let Some(g) = drag
        && let Some(at) = g.drop
    {
        world = world.child(drop_mark(v, &t, &l, at, c, cam.1));
    }
    let ghost_el = drag.and_then(|g| {
        let m = t.find(g.node)?;
        let child_bottom = match g.drop {
            Some(crate::map::Add::Child(j)) => l.child_mark_bottom(j).map(|y| cam.0[1] + y * cam.1),
            _ => None,
        };
        let mut gh = ghost(&cx, &t, m, g.at, s.map_size_of(v.view), child_bottom, g.refused);
        if g.nodes.len() > 1 {
            gh = gh.child(super::components::drag_stack_badge(
                v.p,
                v.key("map-drag-stack-badge"),
                g.nodes.len(),
            ));
        }
        Some(gh)
    });
    let marquee_el = map_st.marquee.as_ref().map(|mq| {
        let r = mq.rect();
        super::components::selection_overlay(v.p, v.key("map-marquee"), super::tokens::radius::INNER, 1.5, 0.75)
            .pin(Some(r[0]), Some(r[1]), None, None)
            .size(r[2], r[3])
            .paint_order(25)
    });
    let map_multi_bar = {
        let has_multi = view.is_some_and(|mv| !mv.multi_sel.is_empty());
        let group = if has_multi { s.map_selected_group_of(v.view, &t) } else { Vec::new() };
        (!group.is_empty() && drag.is_none()).then(|| {
            let summary = if group.len() == 1 {
                "1 node selected".to_string()
            } else {
                format!("{} nodes selected", group.len())
            };
            let sc_mv = sc.clone();
            let sc_dl = sc.clone();
            let sc_cl = sc.clone();
            super::components::selection_bar(
                v.p,
                v.key("map-multi-bar"),
                summary,
                vec![super::components::BarAction::new(
                    v.key("map-multi-move"),
                    &super::icons::ARROW_RIGHT,
                    "Move",
                    s.keymap.label("map.move-to-heading"),
                    move |s, tx| s.in_view(&sc_mv, |s| s.map_move_menu(tx)),
                )],
                vec![super::components::BarAction::quiet(v.key("map-multi-del"), &super::icons::TRASH, "Delete nodes", move |s, tx| {
                    s.in_view(&sc_dl, |s| s.map_delete(tx))
                })],
                v.key("map-multi-clear"),
                move |s: &mut App, _| {
                    s.in_view(&sc_cl, |s| {
                        s.map_clear_multi();
                    });
                },
            )
        })
    };
    if nodes.contains(&ROOT)
        && let Some(p) = l.at[ROOT]
    {
        let font = map_app::ui_chip_font(b);
        let badge = (t.props > 0).then(|| map_app::badge(t.props, &l, font)).flatten();
        let badge_under = badge.is_some() && l.badge_under();
        if let Some((badge, [x, y, _, h])) = badge {
            let props_key = v.key("map-props");
            let sc_pr = sc.clone();
            let props_btn = super::components::Highlight::chrome(v.p, super::tokens::Zone::Page)
                .key(props_key.clone())
                .apply(
                    super::focus::stop(
                        rune::row()
                            .key(props_key)
                            .h(h)
                            .px(map_app::BADGE_PAD)
                            .center_y()
                            .radius(4.0)
                            .hover_motion(motion::hover_fade(), motion::hover_fade())
                            .role("button")
                            .label(badge.clone())
                            .cursor(rune::Cursor::Pointer)
                            .control(move |s: &mut App, tx: &mut Tx| s.in_view(&sc_pr, |s| s.map_props(tx)))
                            .pin(Some(x + W), Some(y + W), None, None)
                            .child(text(badge).font(font).color(c.dim)),
                    ),
                );
            world = world.child(props_btn);
        }
        if t.nodes.len() == 1 {
            let y = p.bottom() + 6.0 + if badge_under { 28.0 } else { 0.0 };
            let hint_text = "Press Tab to add a branch, or F2 to name the root";
            let hint_font = styles::sans((b * 0.86).round(), 400.0);
            let hint_w = rune::text::measure(hint_text, &[], hint_font, None).0.ceil();
            let hint_x = p.x + p.w / 2.0 - hint_w / 2.0;
            world = world.child(
                text(hint_text)
                    .key(v.key("map-hint"))
                    .font(hint_font)
                    .color(c.dim)
                    .pin(Some(hint_x + W), Some(y + W), None, None),
            );
        }
    }
    // The sheet rings itself while files hover over it (RD-97); the canvas would cover that.
    let ring = (v.is_primary() && s.drop_over).then(|| {
        el().key(v.key("map-drop"))
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .inert()
            .box_shadow(rune::Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 2.0, color: v.p.acc, inset: true })
    });
    let map_ac_fallback = field_at.map(|(_, p, _, _, _)| [cam.0[0] + p.x * cam.1, cam.0[1] + p.bottom() * cam.1 + 6.0]);
    let map_ac_pop = v.is_primary().then(|| super::editor::ac_popover_for(v, crate::writer::AcTarget::MapInline, map_ac_fallback)).flatten();
    let sc_lay = sc.clone();
    let sc_whl = sc.clone();
    let sc_mag = sc.clone();
    let sc_drg = sc;
    el().key(v.key("map-canvas"))
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .w_full()
        .h_full()
        .fill(c.bg)
        .clip_soft(0.0)
        .transition(rune::Transition::none())
        .role("tree")
        .label("Map")
        .child(world)
        .child(ring.unwrap_or_else(el))
        .children(ghost_el)
        .children(marquee_el)
        .children(map_multi_bar)
        .children(map_ac_pop)
        .on_layout_tx(move |s: &mut App, r, tx| s.in_view(&sc_lay, |s| s.map_laid_out(r, tx)))
        .on_wheel(move |s: &mut App, e: WheelEvent, tx: &mut Tx| {
            s.touch_activity();
            s.in_view(&sc_whl, |s| {
                // The window sends Ctrl + wheel as a pinch (`on_magnify`); a wheel that still holds
                // Ctrl zooms the same way.
                if e.mods.cmd || e.mods.ctrl {
                    s.map_zoom_about(e.x, e.y, 1.0 - e.dy / 200.0, tx);
                    return true;
                }
                s.map_wheel(&e, tx);
                true
            })
        })
        .on_magnify(move |s: &mut App, e: MagnifyEvent, tx: &mut Tx| {
            s.touch_activity();
            s.in_view(&sc_mag, |s| {
                s.map_zoom_about(e.x, e.y, 1.0 + e.delta, tx);
                true
            })
        })
        .pointer_buttons([PointerButton::Middle])
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
            if matches!(d.phase, rune::Phase::Down | rune::Phase::Up) {
                s.touch_activity();
            }
            s.in_view(&sc_drg, |s| s.map_pan_drag(d, tx));
        })
}

/// The branch into node `i` and its underline as its last stroke, so the curve runs on into the
/// line with nothing to meet.
fn link(v: V, t: &Tree, l: &Laid, i: usize, c: &Roles, alpha: f32) -> El {
    let Some(b) = l.branch(t, i) else { return el() };
    let end = b.end;
    let [x0, y0, x1, y1] = b.bbox(end);
    let (w, h) = (x1 - x0, y1 - y0);
    let tail = key_tail(&node_key(t, i)).to_string();
    let color = branch_color(c, t.nodes[i].branch);
    // Memoize the stroked Bézier shape by its geometry from its own corner, so rigid subtree
    // translations during fold/unfold relayout glides never re-tessellate unchanged links.
    let shape = rune::memo(v.key(&format!("map-link-s:{tail}")), b.hash(end, color_bits(color)), move || {
        let rel = |[x, y]: [f32; 2]| [x - x0, y - y0];
        let segs: Vec<_> = b.segments().into_iter().map(|s| s.map(rel)).collect();
        let shape = tapered_with_tail(Shape::new(), &segs, end.map(rel), b.lw, color);
        rune::canvas(shape).size(w, h).inert()
    });
    el().key(v.key(&format!("map-link:{tail}")))
        .pin(Some(x0 + W), Some(y0 + W), None, None)
        .size(w, h)
        .opacity(alpha)
        .inert()
        .child(shape)
}

/// How far one piece of a branch turns at most: 2 degrees, so a bend stays round at 400%, each
/// chord straying from the curve by under a 400th of its length.
const BRANCH_TURN: f32 = 2.0 * std::f32::consts::PI / 180.0;
/// Maximum arc-length distance over which a branch tapers from `1.0` at the fold ring to full
/// `lw`, so wide crossbars reach full stroke weight cleanly near the ring.
const TAPER_MAX_LEN: f32 = 28.0;

/// After what `shape` already holds, a branch along piecewise segments `segs`, from its parent's
/// fold ring to its node: 1 point wide at the ring and widening smoothly to `lw`, so branches
/// fanning out of one ring don't merge into a blot. Drawn as one seam-free triangulated ribbon
/// (`Shape::triangles`), shorter where a bend turns (`BRANCH_TURN`), with bisector joins and round
/// end caps.
fn tapered_on(shape: Shape, segs: &[crate::map_geom::BranchSeg], lw: f32, color: Color) -> Shape {
    tapered_with_tail(shape, segs, None, lw, color)
}

/// Like [`tapered_on`], optionally extending straight to `tail` (the node's underline end) at full
/// width `lw` with a butt end so the curve runs into the underline with no join seam.
fn tapered_with_tail(
    shape: Shape,
    segs: &[crate::map_geom::BranchSeg],
    tail: Option<[f32; 2]>,
    lw: f32,
    color: Color,
) -> Shape {
    let mut pts: Vec<[f32; 2]> = Vec::new();
    let push_pt = |pts: &mut Vec<[f32; 2]>, p: [f32; 2]| {
        if pts.last().is_none_or(|q| (p[0] - q[0]).hypot(p[1] - q[1]) > 1e-3) {
            pts.push(p);
        }
    };
    for &seg in segs {
        match seg {
            crate::map_geom::BranchSeg::Line(a, z) => {
                push_pt(&mut pts, a);
                // Split long lines when near the start so the taper ramps smoothly.
                let dist = (z[0] - a[0]).hypot(z[1] - a[1]);
                let steps = ((dist / 4.0).ceil() as usize).clamp(1, 16);
                for k in 1..=steps {
                    let t = k as f32 / steps as f32;
                    push_pt(&mut pts, [a[0] + (z[0] - a[0]) * t, a[1] + (z[1] - a[1]) * t]);
                }
            }
            crate::map_geom::BranchSeg::Cubic([a, c1, c2, z]) => {
                let at = |t: f32| {
                    let u = 1.0 - t;
                    let f = |i: usize| u * u * u * a[i] + 3.0 * u * u * t * c1[i] + 3.0 * u * t * t * c2[i] + t * t * t * z[i];
                    [f(0), f(1)]
                };
                let tangent = |t: f32| {
                    let u = 1.0 - t;
                    let f = |i: usize| 3.0 * u * u * (c1[i] - a[i]) + 6.0 * u * t * (c2[i] - c1[i]) + 3.0 * t * t * (z[i] - c2[i]);
                    [f(0), f(1)]
                };
                let turn = |t0: f32, t1: f32| {
                    let ([x0, y0], [x1, y1]) = (tangent(t0), tangent(t1));
                    (x0 * y1 - y0 * x1).atan2(x0 * x1 + y0 * y1).abs()
                };
                fn split(t0: f32, t1: f32, depth: u32, turn: &dyn Fn(f32, f32) -> f32, out: &mut Vec<f32>) {
                    if depth < 6 && turn(t0, t1) > BRANCH_TURN {
                        let m = (t0 + t1) / 2.0;
                        split(t0, m, depth + 1, turn, out);
                        split(m, t1, depth + 1, turn, out);
                    } else {
                        out.push(t1);
                    }
                }
                let mut ts = vec![0.0];
                for k in 0..16 {
                    split(k as f32 / 16.0, (k + 1) as f32 / 16.0, 0, &turn, &mut ts);
                }
                for t in ts {
                    push_pt(&mut pts, at(t));
                }
            }
        }
    }
    if pts.len() < 2 {
        return shape;
    }
    let branch_len = pts.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum::<f32>();
    let has_tail = tail.is_some_and(|e| {
        let before = pts.len();
        push_pt(&mut pts, e);
        pts.len() > before
    });
    let mut dists = Vec::with_capacity(pts.len());
    dists.push(0.0f32);
    for w in pts.windows(2) {
        let prev = *dists.last().unwrap_or(&0.0);
        dists.push(prev + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
    }
    // Single-cubic horizontal Béziers keep the classic gradual taper over the full first half;
    // multi-segment vertical branches cap taper length so wide crossbars reach full stroke weight
    // near the fold ring.
    let taper_len = if segs.len() == 1 { (branch_len * 0.5).max(1e-3) } else { (branch_len * 0.5).clamp(1e-3, TAPER_MAX_LEN) };
    let half_w = |s: f32| {
        let e = (s / taper_len).min(1.0);
        0.5 * (1.0 + (lw - 1.0).max(0.0) * e * e * (3.0 - 2.0 * e))
    };
    let n = pts.len();
    let mut seg_n: Vec<[f32; 2]> = Vec::with_capacity(n - 1);
    let mut seg_t: Vec<[f32; 2]> = Vec::with_capacity(n - 1);
    for w in pts.windows(2) {
        let dx = w[1][0] - w[0][0];
        let dy = w[1][1] - w[0][1];
        let len = dx.hypot(dy).max(1e-6);
        let t = [dx / len, dy / len];
        seg_t.push(t);
        seg_n.push([-t[1], t[0]]);
    }
    let mut left = Vec::with_capacity(n);
    let mut right = Vec::with_capacity(n);
    for i in 0..n {
        let hw = half_w(dists[i]);
        let off = if i == 0 {
            [seg_n[0][0] * hw, seg_n[0][1] * hw]
        } else if i + 1 == n {
            let last = seg_n[n - 2];
            [last[0] * hw, last[1] * hw]
        } else {
            let (n0, n1) = (seg_n[i - 1], seg_n[i]);
            let bx = n0[0] + n1[0];
            let by = n0[1] + n1[1];
            let bl = bx.hypot(by);
            if bl > 1e-4 {
                let ux = bx / bl;
                let uy = by / bl;
                let scale = hw / (ux * n1[0] + uy * n1[1]).max(0.5);
                [ux * scale, uy * scale]
            } else {
                [n1[0] * hw, n1[1] * hw]
            }
        };
        left.push([pts[i][0] + off[0], pts[i][1] + off[1]]);
        right.push([pts[i][0] - off[0], pts[i][1] - off[1]]);
    }
    const CAP_STEPS: usize = 6;
    let mut tris: Vec<[f32; 2]> = Vec::with_capacity(((n - 1) * 2 + CAP_STEPS * 2) * 3);
    for i in 0..n - 1 {
        tris.extend_from_slice(&[left[i], right[i], left[i + 1], right[i], right[i + 1], left[i + 1]]);
    }
    // Semicircular round cap triangulated as a fan from `a` onto chord `(a, b)`, so `(a, b)` is
    // shared directly with the ribbon's end quad and `Shape::triangles` cuts every interior edge
    // hard with no T-junction or hairline seam.
    let push_cap = |tris: &mut Vec<[f32; 2]>, center: [f32; 2], a: [f32; 2], b: [f32; 2], outward: [f32; 2], r: f32| {
        let normal = [(a[0] - center[0]) / r.max(1e-6), (a[1] - center[1]) / r.max(1e-6)];
        let arc_pt = |k: usize| {
            if k == CAP_STEPS {
                b
            } else {
                let ang = std::f32::consts::PI * (k as f32 / CAP_STEPS as f32);
                let (c, s) = (ang.cos(), ang.sin());
                [center[0] + (normal[0] * c + outward[0] * s) * r, center[1] + (normal[1] * c + outward[1] * s) * r]
            }
        };
        let mut prev = arc_pt(1);
        for k in 2..=CAP_STEPS {
            let next = arc_pt(k);
            tris.extend_from_slice(&[a, prev, next]);
            prev = next;
        }
    };
    push_cap(&mut tris, pts[0], left[0], right[0], [-seg_t[0][0], -seg_t[0][1]], half_w(0.0));
    if !has_tail {
        push_cap(&mut tris, pts[n - 1], right[n - 1], left[n - 1], seg_t[n - 2], half_w(dists[n - 1]));
    }
    shape.triangles(tris, [color])
}

/// A wide curly bracket filling the box `[w, h]` at `[x, y]`: its point in the middle of the
/// top, or of the bottom, and its two ends at the other edge. Uses the shared `smooth_bend`
/// primitive so bracket corners match every horizontal and vertical branch bend.
fn brace(shape: Shape, [x, y]: [f32; 2], [w, h]: [f32; 2], up: bool, lw: f32, color: Color) -> Shape {
    let (mid, cx, edge) = (h / 2.0, w / 2.0, lw / 2.0);
    let turn = crate::map_geom::BEND_CROSS.min(w / 4.0);
    let half = |s: f32| {
        let at = |px: f32, py: f32| [x + cx + s * (cx - px), y + if up { py } else { h - py }];
        let [p0, c1, c2, p3] = crate::map_geom::smooth_bend(at(edge, h - edge), at(edge, mid), at(turn, mid));
        let [q0, d1, d2, q3] = crate::map_geom::smooth_bend_rev(at(cx - turn, mid), at(cx, mid), at(cx, 0.0));
        Path::new()
            .move_to(p0)
            .cubic_to(c1, c2, p3)
            .line_to(q0)
            .cubic_to(d1, d2, q3)
    };
    [-1.0, 1.0].into_iter().fold(shape, |shape, s| shape.stroke_path(&half(s), lw, LineCap::Round, color))
}

/// The inline field over the node being edited, in the label's place and style (MAP-016).
fn field(v: V, p: Place, room: f32, st: rune::TextStyle, w: f32, m: &crate::map_layout::Metrics) -> El {
    let Some(e) = &v.map().inline else { return el() };
    let sc = v.scope();
    let sc_e = sc.clone();
    let sc_c = sc.clone();
    let sc_p = sc.clone();
    let sc_k = sc;
    let x = p.x + p.label_pads(m.pad_x, room)[0] + W;
    let y = p.y + p.content(m.pad_b).0 + W;
    let input = rune::text_input(&e.edit, st)
        .key(v.key(map_app::FIELD))
        .label("Node text")
        .color(v.p.ink)
        .caret(v.p.ink, v.p.sel)
        .spellcheck(v.s.settings().spellcheck)
        .on_edit(move |s: &mut App| s.map_inline_edit_mut(&sc_e))
        .on_input_change(move |s: &mut App, _| s.in_view(&sc_c, |s| s.map_inline_changed()))
        .on_input_paste(move |s: &mut App, content, tx| s.in_view(&sc_p, |s| s.paste_content(content, tx)))
        .on_input_key(move |s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx| s.in_view(&sc_k, |s| s.map_field_key(ev, tx)))
        .w(w)
        .wrap_anywhere();
    let input = if v.is_primary() {
        super::editor::with_edit_menu(input, map_app::FIELD)
    } else {
        input
    };
    input.pin(Some(x), Some(y), None, None)
}

/// The add toolbar by a new node's glass, its top-left corner at `at` (MAP-087): the types the
/// node can be written as, as Source's formatting toolbar draws them, its own marked and those
/// its place can't take greyed. Its sizes are points on screen times `k`, one over the map's
/// zoom, so it keeps Source's size at every zoom. A press keeps the keyboard in the field, which
/// neither commits nor closes.
fn kind_bar(v: V, new: map_app::NewNode, [x, y]: [f32; 2], k: f32) -> El {
    use super::components::{
        IconButton, IconButtonSize, MINI_BAR_GAP, MINI_BAR_PX, MINI_BAR_RADIUS, ToggleKind, bar_sep, toolbar_surface,
    };
    use super::icons::{BULLETS, HEADING, NUMBERS, PARAGRAPH, TASK};
    use crate::map::NewKind;
    let p = v.p;
    let sc = v.scope();
    let tip = |name: &str, id: &str| v.s.keymap.tip(name, id);
    let btn = |key: &str, glyph: &'static rune::Icon, help: String, kind: NewKind, on: bool, run: fn(&mut App, &mut Tx)| {
        let sc = sc.clone();
        IconButton::new(p, v.key(key), glyph, help)
            .size(IconButtonSize::Sm)
            .zone(super::tokens::Zone::Chrome)
            .inner_radius()
            .scale(k)
            .cursor_pointer(true)
            .toggle(ToggleKind::Radio(on))
            .disabled(!new.kinds.has(kind))
            .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc, |s| run(s, tx)))
    };
    let level = match new.kind {
        NewKind::Heading(l) => Some(l),
        _ => new.kinds.heading,
    };
    let heading = level.map_or(NewKind::Heading(1), NewKind::Heading);
    let heading_tip = level.map_or_else(|| "Heading".to_string(), |l| tip(&format!("Heading {l}"), &format!("mapedit.heading-{l}")));
    let is = |kind: NewKind| new.kind == kind;
    toolbar_surface(
        rune::row()
            .key(v.key("map-kinds"))
            .pin(Some(x + W), Some(y + W), None, None)
            .h(map_app::KIND_BAR_H * k)
            .px(MINI_BAR_PX * k)
            .gap(MINI_BAR_GAP * k)
            .center_y()
            .radius(MINI_BAR_RADIUS * k),
        p,
        k,
    )
    .role("toolbar")
    .label("New node type")
    // A press anywhere on it leaves the keyboard and the text in the field (MAP-017).
    .keeps_text_selection()
    .on_press(|_: &mut App| {})
    .child(btn("map-kind-paragraph", &PARAGRAPH, tip("Paragraph", "mapedit.paragraph"), NewKind::Paragraph, is(NewKind::Paragraph), |s, tx| s.map_pick_kind(NewKind::Paragraph, tx)))
    .child(btn("map-kind-heading", &HEADING, heading_tip, heading, matches!(new.kind, NewKind::Heading(_)), |s, tx| s.map_pick_heading(tx)))
    .child(bar_sep(p, v.key("map-kinds-sep"), 14.0 * k).w(k).mx(2.0 * k))
    .child(btn("map-kind-bullets", &BULLETS, tip("Bulleted list", "mapedit.bulleted"), NewKind::Bullet, is(NewKind::Bullet), |s, tx| s.map_pick_kind(NewKind::Bullet, tx)))
    .child(btn("map-kind-numbers", &NUMBERS, tip("Numbered list", "mapedit.numbered"), NewKind::Number, is(NewKind::Number), |s, tx| s.map_pick_kind(NewKind::Number, tx)))
    .child(btn("map-kind-task", &TASK, tip("Task", "mapedit.task"), NewKind::Task, is(NewKind::Task), |s, tx| s.map_pick_kind(NewKind::Task, tx)))
}

#[allow(clippy::too_many_arguments)]
/// The find query and, when the current match is in this node, where: (card piece or None
/// for the label, match in it) (MAP-066).
#[derive(Clone, Copy)]
struct Found<'a> {
    q: &'a str,
    opts: crate::md::FindOpts,
    matcher: &'a std::rc::Rc<crate::md::FindMatcher>,
    cur: Option<(Option<usize>, usize)>,
}

impl Hash for Found<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.q.hash(state);
        self.opts.hash(state);
        self.cur.hash(state);
    }
}

/// How node `i` draws, besides its place.
struct State<'a> {
    folded: bool,
    hidden: usize,
    selected: bool,
    editing: bool,
    alpha: f32,
    no_hover: bool,
    /// A task box's least target, in map points.
    target: f32,
    /// Target world-point side for compact icon-only card chips below 0.65× zoom.
    chip_compact: Option<f32>,
    found: Option<Found<'a>>,
}

/// Find's highlights over a label's text (MAP-066): the find colour, the current match solid.
fn label_marks(c: &Roles, text: &str, f: Found) -> Vec<TextHighlight> {
    let cur = f.cur.filter(|(pid, _)| pid.is_none()).map(|(_, k)| k);
    f.matcher
        .find_ranges(text)
        .into_iter()
        .enumerate()
        .filter(|(_, r)| !r.is_empty())
        .map(|(k, r)| {
            if Some(k) == cur {
                TextHighlight::new(r, c.find_current).color(c.find_current_text).key(crate::reader::FIND_CUR)
            } else {
                TextHighlight::new(r, c.find)
            }
        })
        .collect()
}

fn node(cx: &Cx, t: &Tree, l: &Laid, i: usize, st: State) -> El {
    let State { folded, hidden, selected, editing, alpha, no_hover, target, chip_compact, found } = st;
    let Some(p) = l.at[i] else { return el() };
    let (c, b) = (&cx.look.c, cx.look.b);
    let n = &t.nodes[i];
    let tier = map_app::tier(t, i);
    let color = match (tier, &n.kind) {
        (Tier::Root | Tier::Head1 | Tier::Head, _) => c.strong,
        (_, NodeKind::Item { task: crate::blocks::Task::Done, .. }) | (Tier::Card, _) => c.dim,
        _ => c.text,
    };
    let branch = branch_color(c, n.branch);
    let key = cx.v.key(&node_key(t, i));
    let sc = cx.v.scope();
    let room = map_app::task_room(n, b);
    let (pad_x, pad_b) = (l.metrics.pad_x, l.metrics.pad_b);
    let [label_x, _] = p.label_pads(pad_x, room);
    // The room the task box's target may take, from the node's own corner: its cell, off the
    // label.
    let cell = l.cell[i];
    let (box_x, [lo, hi]) = p.task_slot(pad_x, room, crate::page::task_box(b));
    let line_h = p.line_room();
    // The content sits on the line, or hangs under it.
    let (top, content_h) = p.content(pad_b);
    let room_at = [(cell[0] - p.x).max(lo), cell[1] - p.y - top, (cell[2] - p.x).min(hi), cell[3] - p.y - top];
    let tail = key_tail(&node_key(t, i)).to_string();
    let copied = matches!(&n.body, Body::Card(bl) if super::preview::code::copied(cx, bl.lines.start));
    let wrapped = matches!(&n.body, Body::Card(bl) if matches!(bl.kind, crate::blocks::Kind::Code { .. }) && cx.v.s.code_is_wrapped(bl.lines.start));
    // Memoize the node's inner body (task box, rich label / card, bracket) independently of
    // `(p.x, p.y, alpha)` so rigid translations during fold/unfold relayout glides hit the cache
    // on every unchanged branch without rebuilding labels, cards or task controls.
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (i, n.src, n.depth, selected, editing, b.to_bits(), room.to_bits(), [p.w, p.h].map(f32::to_bits), color_bits(color), color_bits(branch)).hash(&mut h);
    let pics = if n.pictures() { cx.v.s.images.epoch.get() } else { 0 };
    (std::ptr::from_ref(cx.v.p) as usize, cx.v.s.names_gen, cx.look.family, cx.look.mono, copied, wrapped, pics, target.to_bits(), chip_compact.map(f32::to_bits), room_at.map(f32::to_bits), found).hash(&mut h);
    p.dir.hash(&mut h);
    let body_key = cx.v.key(&format!("map-body:{tail}"));
    let body_tail = tail.clone();
    let grow = super::components::Highlight::scale_for(p.w, p.h, !selected);
    let body = rune::memo(body_key.clone(), h.finish(), move || {
        let st = map_app::style(tier, b, cx.look.family, cx.look.mono);
        let hl = found.map(|f| Hl::with_matcher(f.matcher.clone(), f.cur.and_then(|(pid, k)| Some((pid?, k)))));
        let cx = &Cx::map(cx.v, cx.look, hl.as_ref());
        let label_el = (!editing).then(|| {
            let shown = match &n.body {
                Body::Card(bl) => card::card(cx, bl, i, &body_tail, chip_compact).map(|(e, _)| e),
                _ => None,
            };
            let text = || {
                let mut r = label(cx, n, st, color);
                if let Some(f) = found {
                    r.marks = label_marks(c, &r.text, f);
                }
                let inner_w = p.w - 2.0 * pad_x - room;
                let anywhere = rune::text::RichLayoutOptions::new().wrap_anywhere();
                let (_, nat_h) = rune::text::measure_with(&r.text, &r.spans, st, Some(inner_w), anywhere);
                let text_el = r.el(st, color, None).wrap_anywhere().w(inner_w);
                if nat_h > content_h + 1.0 {
                    let clip_h = (((content_h - super::components::OVERFLOW_DOTS_H).max(st.line_height) / st.line_height)
                        .floor()
                        .max(1.0)
                        * st.line_height)
                        .min(content_h);
                    rune::col()
                        .key(cx.v.key(&format!("map-text-clip:{body_tail}")))
                        .size(inner_w, content_h)
                        .child(el().size(inner_w, clip_h).clip_rounded(0.0).child(text_el))
                        .child(super::components::overflow_dots_row(cx.v.key(&format!("map-text-more:{body_tail}")), c.dim))
                } else {
                    text_el.clip_soft(0.0)
                }
            };
            shown.unwrap_or_else(text).pin(Some(label_x), Some(0.0), None, None)
        });
        // The node's content, its task box with its label or card, grows as one piece under the
        // selection glass (MAP-055); the line stays put.
        let content = el()
            .pin(Some(0.0), Some(top), None, None)
            .size(p.w, content_h)
            .scale(grow)
            .children((room > 0.0).then(|| task_box(cx.v, n, i, b, st, box_x, target, room_at, c)))
            .children(label_el);
        el().key(body_key)
            .pin(Some(0.0), Some(0.0), None, None)
            .size(p.w, p.h + line_h)
            .child(content)
    });
    let mut e = el().key(key)
        .pin(Some(p.x + W), Some(p.y + W), None, None)
        .size(p.w, p.h + line_h)
        .role("treeitem")
        .label(spoken(t, i, folded, hidden))
        .level(n.depth as u32 + 1)
        .focus_selected(selected)
        .opacity(alpha);
    let show_hover = !selected && !editing && !no_hover;
    if !n.children.is_empty() {
        e = e.expanded(!folded);
        if !folded && !editing {
            e = e.hover_group_shared(cx.v.key(&format!("map-row:{tail}"))).hover_motion(motion::hover_fade(), motion::hover_fade());
        } else if show_hover {
            e = e.hover_group().hover_motion(motion::hover_fade(), motion::hover_fade());
        }
    } else if show_hover {
        e = e.hover_group().hover_motion(motion::hover_fade(), motion::hover_fade());
    }
    let sc1 = sc.clone();
    let sc2 = sc.clone();
    let sc3 = sc.clone();
    let sc4 = sc;
    e = e
        .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc1, |s| s.map_click(i, false, tx)))
        .on_double_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc2, |s| s.map_click(i, true, tx)))
        .on_secondary_press(move |s: &mut App, at, tx| s.in_view(&sc3, |s| s.map_node_menu(i, Some((at.x, at.y)), tx)))
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| s.in_view(&sc4, |s| s.map_node_drag(i, d, tx)));
    if show_hover {
        // Match the selection outline's exact symmetrical footprint (`glass_rect`) and radius
        // (`GLASS_R`) so hovering previews the exact card footprint that selecting outlines.
        let gr = crate::map_layout::glass_rect(p, p.w, p.h, pad_b);
        let [px, py] = [p.x - gr[0], p.y - gr[1]];
        let [hw, hh] = [gr[2], gr[3]];
        let hrad = super::components::GLASS_R.min(hh / 2.0);
        e = e.child(
            el().key(cx.v.key(&format!("map-hover:{tail}")))
                .pin(Some(-px), Some(-py), None, None)
                .size(hw, hh)
                .radius(hrad)
                .fill(c.hover)
                .group_opacity(0.0, 1.0)
                .inert(),
        );
    }
    e = e.child(body);
    e
}

/// A task's box beside its label, its left edge at `bx_x`, centred on the first line, in a
/// target `target` map points clamped to `cell`: its node's hit cell from the node's corner,
/// clear of its label text (MAP-053, MAP-073).
#[allow(clippy::too_many_arguments)]
fn task_box(
    v: V,
    n: &crate::map::Node,
    i: usize,
    b: f32,
    label_style: rune::TextStyle,
    bx_x: f32,
    target: f32,
    cell: [f32; 4],
    c: &Roles,
) -> El {
    let p = v.p;
    let sc = v.scope();
    let done = matches!(n.kind, NodeKind::Item { task: crate::blocks::Task::Done, .. });
    let bx = crate::page::task_box(b);
    let hit = target.max(bx);
    let bx_y = crate::theme::px(super::baseline(label_style) - bx);
    let (vcx, vcy) = (bx_x + bx / 2.0, bx_y + bx / 2.0);
    let x0 = (vcx - hit / 2.0).max(cell[0]).min(bx_x);
    let x1 = (vcx + hit / 2.0).min(cell[2]).max(bx_x + bx);
    let y0 = (vcy - hit / 2.0).max(cell[1]).min(bx_y);
    let y1 = (vcy + hit / 2.0).min(cell[3]).max(bx_y + bx);
    let scale = bx / super::components::CheckboxSize::Sm.box_px();
    let bx_el = super::components::checkbox_box_sized(p, done, super::components::CheckboxSize::Sm, scale)
        .pin(Some(bx_x - x0), Some(bx_y - y0), None, None);
    let accent = Roles::readable_on(c.accent, c.bg, GRAPHIC);
    let rad = 2f32.max(crate::page::r(bx * 0.24));
    let halo = el()
        .size(bx + 6.0, bx + 6.0)
        .radius(rad + 2.0)
        .fill(accent.alpha(0.18))
        .group_opacity(0.0, 1.0)
        .pin(Some(bx_x - 3.0 - x0), Some(bx_y - 3.0 - y0), None, None)
        .inert();
    el()
        .key(v.key(&format!("map-task:{}", n.own.start + 1)))
        .size(x1 - x0, y1 - y0)
        .role("checkbox")
        .checked(done)
        .label(if done { "Done" } else { "To do" })
        .cursor(rune::Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| s.in_view(&sc, |s| s.map_task_click(i, tx)))
        .pin(Some(x0), Some(y0), None, None)
        .hover_group()
        .hover_motion(motion::hover_fade(), motion::hover_fade())
        .child(halo)
        .child(bx_el)
}

/// A node whose rings are drawn: how it is shown, and the size its targets aim for.
struct RingOf<'a> {
    v: V<'a>,
    t: &'a Tree,
    l: &'a Laid,
    i: usize,
    editing: bool,
    hit: f32,
    p: &'a crate::theme::Pal,
    c: &'a Roles,
    font: rune::TextStyle,
}

/// A press on node `i`'s ring or pill on side `d`: fold or unfold what it hides, and everything
/// under that with Ctrl.
fn fold_press(sc: crate::note_view::ViewScope, i: usize, d: crate::map_geom::Dir) -> impl Fn(&mut App, &mut Tx) + 'static {
    move |s, tx| {
        s.in_view(&sc, |s| {
            let all = tx.mods().cmd;
            s.map_toggle(i, Some(d), all, tx);
            s.keys_to_note(tx);
        });
    }
}

/// A node's `nth` fold ring and its hit target, or the `+N` pill in the ring's place.
fn fold(&RingOf { v, t, l, i, editing, hit, p: pal, c, font }: &RingOf, ring: &crate::map_layout::Ring, nth: usize) -> [Option<El>; 3] {
    let (mut dot, mut target, mut pill) = (None, None, None);
    let (d, folded) = (ring.side.dir, ring.folded);
    let tail = key_tail(&node_key(t, i)).to_string();
    let branch = branch_color(c, t.nodes[i].branch);
    let (Some(p), Some([x0, y0, x1, y1])) = (l.at[i], l.ring_hit(i, d, hit)) else { return [dot, target, pill] };
    let [cx, cy] = p.ring(d);
    let sc = v.scope();
    // A node with a ring on each side keys the second by its number.
    let key = |name: &str| {
        let base = if nth == 0 { format!("{name}:{tail}") } else { format!("{name}:{tail}:{}", nth + 1) };
        v.key(&base)
    };
    if folded {
        let hidden = ring.side.nodes.len();
        let (_count, size) = map_app::pill_size(hidden, font);
        let [x, y, w, h] = p.pill_box(d, size);
        let pk = key("map-pill");
        pill = Some(
            super::components::fold_pill(
                pal,
                pk,
                hidden,
                format!("Unfold, {hidden} hidden"),
                h,
                0.0,
                1.5,
                branch,
                c.bg,
                Roles::readable_on(c.dim, c.bg, 4.8),
                font,
                fold_press(sc.clone(), i, d),
            )
            .size(w, h)
            .pin(Some(x + W), Some(y + W), None, None),
        );
    } else {
        // The ring the branches leave from, at rest too; hovering adds its `−` and a halo.
        dot = Some(
            el().key(key("map-dot"))
                .pin(Some(cx - FOLD_DOT_R + W), Some(cy - FOLD_DOT_R + W), None, None)
                .size(2.0 * FOLD_DOT_R, 2.0 * FOLD_DOT_R)
                .radius(FOLD_DOT_R)
                .border(1.5, branch)
                .fill(c.bg)
                .inert(),
        );
    }
    if !editing {
        let fk = key("map-fold");
        let mut fold_hl = super::components::Highlight::chrome(pal, super::tokens::Zone::Page).key(fk.clone());
        if !folded {
            // The expanded fold dot paints its own circular branch-colored halo on hover, so keep
            // pointer hover off the square 24×24 hit target to avoid colliding with the node's hover pill.
            fold_hl = fold_hl.hover_fill(rune::Color::TRANSPARENT);
        }
        let mut hit_el = fold_hl.apply(
                super::focus::stop(
                    el().key(fk)
                        .pin(Some(x0 + W), Some(y0 + W), None, None)
                        .size(x1 - x0, y1 - y0)
                        .radius(FOLD_DOT_R)
                        .role("button")
                        .label(if folded { "Unfold" } else { "Fold" })
                        .cursor(rune::Cursor::Pointer)
                        .control(fold_press(sc, i, d)),
                ),
            );
        if !folded {
            let (fw, fh) = (x1 - x0, y1 - y0);
            let (rcx, rcy) = (cx - x0, cy - y0);
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            (d, fw.to_bits(), fh.to_bits(), rcx.to_bits(), rcy.to_bits(), color_bits(branch)).hash(&mut hash);
            let vis_key = key("map-fold-v");
            let visuals = rune::memo(vis_key.clone(), hash.finish(), move || {
                let r = FOLD_DOT_R;
                let halo_r = r + 3.0;
                let halo_wrap = el()
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .hover_group()
                    .hover_motion(motion::hover_fade(), motion::hover_fade())
                    .child(
                        el().size(2.0 * halo_r, 2.0 * halo_r)
                            .radius(halo_r)
                            .fill(branch.alpha(0.18))
                            .group_opacity(0.0, 1.0)
                            .pin(Some(rcx - halo_r), Some(rcy - halo_r), None, None)
                            .inert(),
                    );
                let minus = el()
                    .size(2.0 * r, 2.0 * r)
                    .center()
                    .group_opacity(0.0, 1.0)
                    .pin(Some(rcx - r), Some(rcy - r), None, None)
                    .inert()
                    .child(el().size(6.0, 1.5).radius(0.75).fill(branch).inert());
                el().key(vis_key)
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .child(halo_wrap)
                    .child(minus)
            });
            hit_el = hit_el
                .hover_group_shared(v.key(&format!("map-row:{tail}")))
                .hover_motion(motion::hover_fade(), motion::hover_fade())
                .child(visuals);
        }
        target = Some(hit_el);
    }
    [dot, target, pill]
}

/// The node a drag carries, drawn as a screen-space overlay clamped inside `canvas_size` so it
/// stays bounded (<= `GHOST_MAX_W`), crisp at any zoom, clear of the Child drop stub and never
/// clipped behind docked chrome (MAP-026).
fn ghost(cx: &Cx, t: &Tree, i: usize, pointer: [f32; 2], canvas_size: [f32; 2], child_bottom: Option<f32>, refused: Option<&'static str>) -> El {
    let (c, b) = (&cx.look.c, cx.look.b);
    let n = &t.nodes[i];
    let weight = match map_app::tier(t, i) {
        Tier::Root | Tier::Head1 | Tier::Head => styles::weight::SEMIBOLD,
        _ => styles::weight::REGULAR,
    };
    let st = styles::ui(b, weight, page::line(b, 1.35));
    let pill_font = map_app::ui_chip_font(b);
    let pill_h = pill_font.size + 6.0;
    let below = n.end - i - 1;
    let base_surface = c.on_page(c.raised);
    let surface = if refused.is_some() { crate::roles::mix(base_surface, c.red, if cx.v.dark { 0.16 } else { 0.08 }) } else { base_surface };
    let border_col = if refused.is_some() { c.red } else { branch_color(c, n.branch) };
    let bx = page::task_box(b);
    let task_scale = bx / super::components::CheckboxSize::Sm.box_px();
    let task_el = match n.kind {
        NodeKind::Item { task: crate::blocks::Task::Done, .. } if !n.card() => {
            Some(super::components::checkbox_box_sized(cx.v.p, true, super::components::CheckboxSize::Sm, task_scale))
        }
        NodeKind::Item { task: crate::blocks::Task::Todo, .. } if !n.card() => {
            Some(super::components::checkbox_box_sized(cx.v.p, false, super::components::CheckboxSize::Sm, task_scale))
        }
        _ => None,
    };
    let gap = 6.0;
    let pad_x = 10.0;
    let task_w = if task_el.is_some() { bx + gap } else { 0.0 };
    let pill_text = (below > 0).then(|| format!("+{below}"));
    let pill_w = pill_text.as_deref().map_or(0.0, |pt| rune::text::measure(pt, &[], pill_font, None).0.ceil() + 10.0 + gap);
    let label_text = map_app::shown_label(n);
    let label_nat = rune::text::measure(&label_text, &[], st, None).0.ceil() + 2.0;
    let max_label_w = (GHOST_MAX_W - 2.0 * pad_x - task_w - pill_w).max(40.0);
    let label_w = label_nat.min(max_label_w);
    let ref_font = styles::sans((b * 0.78).round().max(styles::scale::SMALL), styles::weight::MEDIUM);
    let ref_w = refused.map_or(0.0, |r| rune::text::measure(r, &[], ref_font, None).0.ceil() + 22.0);
    let ghost_w = (2.0 * pad_x + task_w + label_w + pill_w).max(2.0 * pad_x + ref_w).ceil().min(GHOST_MAX_W);
    let ghost_h = (st.line_height + 10.0 + if refused.is_some() { 20.0 } else { 0.0 }).ceil().max(28.0);
    let [cw, ch] = canvas_size;
    let mut x = pointer[0] + GHOST_DX;
    if x + ghost_w > cw - GHOST_EDGE {
        x = pointer[0] - GHOST_DX - ghost_w;
    }
    x = x.clamp(GHOST_EDGE, (cw - ghost_w - GHOST_EDGE).max(GHOST_EDGE));
    let mut y = pointer[1] + GHOST_DY;
    if let Some(cb) = child_bottom {
        y = y.max(cb + 8.0);
    }
    if y + ghost_h > ch - GHOST_EDGE {
        y = pointer[1] - GHOST_DY - ghost_h;
    }
    y = y.clamp(GHOST_EDGE, (ch - ghost_h - GHOST_EDGE).max(GHOST_EDGE));
    let label_ink = Roles::readable_on(c.text, surface, 4.8);
    let pill_bg = crate::roles::mix(surface, c.chip_fill.alpha(1.0), c.chip_fill.a);
    let pill_ink = Roles::readable_on(c.dim, pill_bg, 4.8);
    let ref_ink = Roles::readable_on(c.red, surface, 4.8);
    let label_el = text(label_text).font(st).color(label_ink).truncate().w(label_w).min_w(0.0).clip_soft(0.0);
    let main_row = rune::row()
        .center_y()
        .gap(gap)
        .children(task_el)
        .child(label_el)
        .children(pill_text.map(|pt| {
            text(pt)
                .font(pill_font)
                .color(pill_ink)
                .fill(c.chip_fill)
                .border(1.0, c.chip_edge)
                .radius(pill_h / 2.0)
                .px(5.0)
                .h(pill_h)
        }));
    let ref_row = refused.map(|why| {
        rune::row()
            .key(cx.v.key("map-ghost-refused"))
            .center_y()
            .gap(4.0)
            .child(rune::icon(&super::icons::WARNING, 12.0).color(ref_ink))
            .child(text(why).font(ref_font).color(ref_ink).truncate().min_w(0.0))
    });
    super::tokens::Elevation::Popup.apply(
        rune::col()
            .key(cx.v.key("map-ghost"))
            .pin(Some(x), Some(y), None, None)
            .w(ghost_w)
            .max_w(GHOST_MAX_W)
            .gap(3.0)
            .px(pad_x)
            .py(5.0)
            .min_h(28.0)
            .radius(6.0)
            .fill(surface)
            .border(1.5, border_col)
            .opacity(0.94)
            .child(main_row)
            .children(ref_row)
            .inert(),
        cx.v.p,
        1.0,
    )
}

/// Where a drop would put the node: an accent bar above or below the target for Before and
/// After, or a tinted box round it with a stub of a branch for Child (MAP-026). Its label names
/// the zone and the target's key.
fn drop_mark(v: V, t: &Tree, l: &Laid, at: crate::map::Add, c: &Roles, zoom: f32) -> El {
    use crate::map::Add;
    let Some(mark) = l.drop_mark(at, zoom.max(map_app::ZOOM_MIN)) else { return el() };
    let accent = Roles::readable_on(c.accent, c.bg, GRAPHIC);
    let e = match mark {
        DropMark::Bar([x, y, w, h]) => el().pin(Some(x + W), Some(y + W), None, None).size(w, h).radius(w.min(h) / 2.0).fill(accent),
        DropMark::Child { frame: [x, y, w, h], stub: [sx, sy, sw, sh], edge } => {
            let wash = accent.alpha(if c.bg.r < 0.2 { 0.18 } else { 0.14 });
            el().pin(Some(x + W), Some(y + W), None, None)
                .size(w, h)
                .radius(4.0 + (edge - 2.0))
                .fill(wash)
                .border(edge, accent)
                .child(el().pin(Some(sx), Some(sy), None, None).size(sw, sh).fill(accent))
        }
    };
    let zone = match at {
        Add::Before(_) => "Before",
        Add::After(_) => "After",
        Add::Child(_) => "Child",
    };
    e.key(v.key("map-drop")).label(format!("{zone} {}", node_key(t, at.node()))).inert()
}

/// Quiet bottom-right canvas zoom pill (`map-zoom-hud`, MAP-064): `−`, clickable tabular-mono
/// zoom percentage (edits zoom inline), `+`, dedicated `100%` reset button, and `Fit`, with WCAG
/// AA contrast on every theme. Mounted in `doc-area` after `toast-band` so bottom-right controls
/// stay visible while a toast shows.
pub(super) fn zoom_hud(v: V) -> Option<El> {
    let s = v.s;
    let [cw, _] = s.map_size();
    if s.active_locked() || cw < 360.0 || (s.foot_shows() && cw < 640.0) {
        return None;
    }
    let look = map_look(v);
    let c = &look.c;
    let zoom = s.map_target_zoom();
    let pct_num = (zoom * 100.0).round() as i32;
    let tip = |name: &str, id: &str| s.keymap.tip(name, id);
    let hud_ink = Roles::readable_on(c.dim, v.p.bg, 4.8);
    let sep_color = Roles::readable_on(v.p.line, v.p.bg, 3.2);
    let hud_hover = v.p.hover;
    let icon_btn = |key: &'static str, glyph: &'static rune::Icon, aria: &'static str, help: String, disabled: bool, run: fn(&mut App, &mut Tx)| {
        super::components::IconButton::new(v.p, key, glyph, help)
            .size(super::components::IconButtonSize::Sm)
            .zone(super::tokens::Zone::Chrome)
            .inner_radius()
            .tint(hud_ink, c.text)
            .aria_label(aria)
            .cursor_pointer(true)
            .focus_stop()
            .disabled(disabled)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                run(s, tx);
                s.keys_to_note(tx);
            })
    };
    let pct = format!("{pct_num}%");
    let pct_font = styles::mono(styles::scale::MONO_SM, styles::mono_line(styles::scale::MONO_SM));
    let pct_slot = if let Some(ze) = &s.map.zoom_edit {
        super::tokens::FocusRing::Input.apply_when(
            rune::row()
                .key("zoom-pct-box")
                .h(super::components::MINI_BTN)
                .w(48.0)
                .px(4.0)
                .center()
                .radius(super::components::MINI_BTN_RADIUS)
                .fill(v.p.bg)
                .border(1.0, v.p.line)
                .border_layout()
                .child(
                    super::focus::stop(rune::text_input(&ze.edit, pct_font))
                        .key(map_app::ZOOM_FIELD)
                        .single_line()
                        .w_full()
                        .color(c.text)
                        .caret(c.text, c.selection)
                        .label("Zoom percentage")
                        .on_edit(|s: &mut App| match &mut s.map.zoom_edit {
                            Some(z) => &mut z.edit,
                            None => &mut s.map.spare,
                        })
                        .on_input_key(|s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx| match ev.key {
                            rune::Key::Enter if ev.mods == rune::Mods::default() => {
                                s.map_zoom_edit_commit(tx);
                                true
                            }
                            rune::Key::Escape => {
                                s.map_zoom_edit_cancel(tx);
                                true
                            }
                            rune::Key::Tab => {
                                s.map_zoom_edit_commit(tx);
                                true
                            }
                            _ => false,
                        }),
                ),
            v.p,
            ze.edit.focused,
        )
    } else {
        super::components::IconButton::text(v.p, "zoom-pct", pct.clone(), "Edit zoom percentage")
            .size(super::components::IconButtonSize::Sm)
            .zone(super::tokens::Zone::Chrome)
            .inner_radius()
            .tint(hud_ink, c.text)
            .aria_label(format!("Zoom {pct}, edit percentage"))
            .cursor_pointer(true)
            .focus_stop()
            .on_press(|s: &mut App, tx: &mut Tx| s.map_zoom_edit_start(tx))
            .w(48.0)
            .px(5.0)
    };
    let _ = (sep_color, hud_hover);
    let reset = icon_btn("zoom-reset", &super::icons::RESET, "Reset zoom to 100%", tip("Zoom 100%", "app.zoom-reset"), pct_num == 100, |s, tx| s.map_zoom_reset(tx));
    let sep = super::components::bar_sep(v.p, "zoom-sep", 14.0).mx(2.0);
    let hud = super::components::mini_bar(v.p, "map-zoom-hud")
        .child(icon_btn("zoom-out", &super::icons::MINUS, "Zoom out", tip("Zoom out", "map.zoom-out"), false, |s, tx| s.map_zoom_step(0.8, tx)))
        .child(pct_slot)
        .child(icon_btn("zoom-in", &super::icons::PLUS, "Zoom in", tip("Zoom in", "map.zoom-in"), false, |s, tx| s.map_zoom_step(1.25, tx)))
        .child(sep)
        .child(reset)
        .child(icon_btn("zoom-fit", &super::icons::FIT, "Fit to view", tip("Fit to view", "map.fit"), false, |s, tx| s.map_fit(tx)));
    if v.focus() {
        // In zen mode, bottom controls reveal on hover (and keyboard focus), matching the top
        // zen floating pill in `titlebar::focus_bar`.
        let hover = motion::hover(motion::zen_spring());
        return Some(
            rune::row()
                .key("map-zoom-hud-zone")
                .pin(None, None, Some(0.0), Some(0.0))
                .pt(20.0)
                .pl(20.0)
                .pr(12.0)
                .pb(12.0)
                .hover_group()
                .hover_motion(hover, hover)
                .child(hud.group_opacity(if s.map.zoom_edit.is_some() { 1.0 } else { 0.0 }, 1.0)),
        );
    }
    Some(hud.pin(None, None, Some(12.0), Some(12.0)))
}

fn color_bits(c: Color) -> [u32; 4] {
    [c.r.to_bits(), c.g.to_bits(), c.b.to_bits(), c.a.to_bits()]
}

#[cfg(test)]
mod tests {
    use crate::app::Mode;
    use crate::bench::{DT, open};

    #[test]
    fn map_selection_mask_covers_link_under_node_and_preserves_fold_ring() {
        let _env = crate::gui_tests::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("quire-map-sel-mask-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let md = "# Root\n\n## Branch A\n\n- Leaf 1\n- Leaf 2\n\n## Branch B\n\n- Leaf 3\n";
        let (mut rt, _) = open(&dir, md, Mode::Map);
        for _ in 0..10 {
            rt.frame(DT);
        }

        // Select "Branch A" (has incoming link + underline AND outgoing fold dot/ring) and
        // multi-select "Branch B" so both single-selection and multi-selection masks mount.
        let (branch_a_id, branch_a_key, branch_b_id, branch_b_key) = {
            let t = rt.state.map_tree();
            let a = t.nodes.iter().position(|n| n.label.contains("Branch A")).expect("Branch A");
            let b = t.nodes.iter().position(|n| n.label.contains("Branch B")).expect("Branch B");
            (t.nodes[a].id.clone(), super::node_key(&t, a), t.nodes[b].id.clone(), super::node_key(&t, b))
        };
        let branch_a_tail = super::key_tail(&branch_a_key).to_string();
        let branch_b_tail = super::key_tail(&branch_b_key).to_string();
        rt.update(|s, _| {
            if let Some(mv) = s.map_view_mut() {
                mv.selected = branch_a_id.clone();
                mv.multi_sel.insert(branch_b_id.clone());
            }
        });
        for _ in 0..8 {
            rt.frame(DT);
        }

        let els = rt.elements();
        let pos = |k: &str| els.iter().position(|e| !e.exiting && e.key.as_deref() == Some(k));
        let link_a = pos(&format!("map-link:{branch_a_tail}")).expect("Branch A link mounts");
        let link_b = pos(&format!("map-link:{branch_b_tail}")).expect("Branch B link mounts");
        let mask = pos("map-sel-mask").expect("map-sel-mask mounts");
        let multi_mask = pos(&format!("map-multi-sel-mask:{branch_b_id}")).expect("map-multi-sel-mask mounts");
        let node_a = pos(&branch_a_key).expect("Branch A node mounts");
        let node_b = pos(&branch_b_key).expect("Branch B node mounts");
        let sel_rim = pos("map-selection").expect("map-selection mounts");
        let multi_rim = pos(&format!("map-multi-sel:{branch_b_id}")).expect("map-multi-sel mounts");
        let dot_a = pos(&format!("map-dot:{branch_a_tail}")).expect("Branch A fold dot mounts");
        let dot_b = pos(&format!("map-dot:{branch_b_tail}")).expect("Branch B fold dot mounts");

        assert!(link_a < mask && link_b < mask, "links must paint before selection masks");
        assert!(mask < node_a && multi_mask < node_b, "selection masks must paint before nodes");
        assert!(node_a < sel_rim && node_b < multi_rim, "selection borders must paint after nodes");
        assert!(sel_rim < dot_a && multi_rim < dot_b, "fold dots must paint above selection borders");

        let mask_rect = els[mask].rect;
        let sel_rect = els[sel_rim].rect;
        for idx in 0..4 {
            assert!(
                (mask_rect[idx] - sel_rect[idx]).abs() < 0.5,
                "map-sel-mask rect {mask_rect:?} must match map-selection rect {sel_rect:?}"
            );
        }
        // On horizontal branch nodes, the selection outline must be vertically symmetrical around
        // the text/content box (excluding the masked underline's `pad_b + line_room`) while still
        // extending past the underline itself.
        {
            let t = rt.state.map_tree();
            let l = rt.state.map_laid();
            let a = t.nodes.iter().position(|n| n.id == branch_a_id).expect("Branch A");
            let p = l.at[a].expect("Branch A placed");
            let gr = crate::map_layout::glass_rect(p, p.w, p.h, l.metrics.pad_b);
            let content_top = p.y;
            let content_bot = p.y + (p.h - l.metrics.pad_b);
            let top_pad = content_top - gr[1];
            let bot_pad = (gr[1] + gr[3]) - content_bot;
            assert!((top_pad - bot_pad).abs() < 0.01, "outline must be vertically symmetrical around content: top={top_pad}, bot={bot_pad}");
            assert!(gr[1] + gr[3] >= p.bottom(), "mask bottom {} must still cover underline bottom {}", gr[1] + gr[3], p.bottom());
        }
        let multi_mask_rect = els[multi_mask].rect;
        let multi_sel_rect = els[multi_rim].rect;
        for idx in 0..4 {
            assert!(
                (multi_mask_rect[idx] - multi_sel_rect[idx]).abs() < 0.5,
                "map-multi-sel-mask rect {multi_mask_rect:?} must match map-multi-sel rect {multi_sel_rect:?}"
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn vertical_map_selection_mask_passes_over_braces_without_unmounting() {
        let _env = crate::gui_tests::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("quire-map-vert-brace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let md = "# Root\n\n## Branch A\n\n- Leaf 1\n\n## Branch B\n\n- Leaf 2\n\n## Branch C\n\n- Leaf 3\n";
        let (mut rt, _) = open(&dir, md, Mode::Map);
        for _ in 0..8 {
            rt.frame(DT);
        }

        for layout in [crate::map::Layout::Down, crate::map::Layout::Up] {
            rt.update(|s, tx| s.map_set_layout(layout, tx));
            for _ in 0..8 {
                rt.frame(DT);
            }
            let (a_id, a_key, a_tail, b_id, b_key, b_tail, c_tail) = {
                let t = rt.state.map_tree();
                let a = t.nodes.iter().position(|n| n.label.contains("Branch A")).expect("Branch A");
                let b = t.nodes.iter().position(|n| n.label.contains("Branch B")).expect("Branch B");
                let c = t.nodes.iter().position(|n| n.label.contains("Branch C")).expect("Branch C");
                let ak = super::node_key(&t, a);
                let bk = super::node_key(&t, b);
                let ck = super::node_key(&t, c);
                (
                    t.nodes[a].id.clone(),
                    ak.clone(),
                    super::key_tail(&ak).to_string(),
                    t.nodes[b].id.clone(),
                    bk.clone(),
                    super::key_tail(&bk).to_string(),
                    super::key_tail(&ck).to_string(),
                )
            };
            rt.update(|s, _| {
                if let Some(mv) = s.map_view_mut() {
                    mv.selected = a_id.clone();
                    mv.multi_sel.clear();
                    mv.multi_sel.insert(b_id.clone());
                }
            });
            for _ in 0..8 {
                rt.frame(DT);
            }

            let els = rt.elements();
            let pos = |k: &str| els.iter().position(|e| !e.exiting && e.key.as_deref() == Some(k));
            let brace_a = pos(&format!("map-brace:{a_tail}")).expect("selected vertical brace stays mounted");
            let brace_b = pos(&format!("map-brace:{b_tail}")).expect("multi-selected vertical brace stays mounted");
            let _brace_c = pos(&format!("map-brace:{c_tail}")).expect("unselected vertical brace stays mounted");
            let mask = pos("map-sel-mask").expect("map-sel-mask mounts");
            let multi_mask = pos(&format!("map-multi-sel-mask:{b_id}")).expect("map-multi-sel-mask mounts");
            let node_a = pos(&a_key).expect("Branch A node mounts");
            let node_b = pos(&b_key).expect("Branch B node mounts");
            let sel_rim = pos("map-selection").expect("map-selection mounts");
            let multi_rim = pos(&format!("map-multi-sel:{b_id}")).expect("map-multi-sel mounts");
            let dot_a = pos(&format!("map-dot:{a_tail}")).expect("Branch A fold dot mounts");
            let dot_b = pos(&format!("map-dot:{b_tail}")).expect("Branch B fold dot mounts");

            assert!(brace_a < mask && brace_b < mask, "{layout:?}: braces must paint before selection masks");
            assert!(mask < node_a && multi_mask < node_b, "{layout:?}: masks must paint before nodes");
            assert!(node_a < sel_rim && node_b < multi_rim, "{layout:?}: borders must paint after nodes");
            assert!(sel_rim < dot_a && multi_rim < dot_b, "{layout:?}: fold dots must paint above borders");

            let contains = |outer: [f32; 4], inner: [f32; 4]| {
                inner[0] >= outer[0] - 0.5
                    && inner[1] >= outer[1] - 0.5
                    && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5
                    && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
            };
            assert!(
                contains(els[mask].rect, els[brace_a].rect),
                "{layout:?}: map-sel-mask {:?} must cover map-brace {:?}",
                els[mask].rect,
                els[brace_a].rect
            );
            assert!(
                contains(els[multi_mask].rect, els[brace_b].rect),
                "{layout:?}: map-multi-sel-mask {:?} must cover map-brace {:?}",
                els[multi_mask].rect,
                els[brace_b].rect
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
