//! The window's view.

pub(crate) mod editor;
mod attachments;
mod board;
pub(crate) mod canvas;
pub mod components;
mod focus;
mod gallery;
mod layer;
mod layouts;
mod lists;
pub(crate) mod lock;
mod map;
mod menu;
pub(crate) mod note_view;
mod outline;
mod icons;
mod panel;
pub(crate) mod styles;
mod palette;
mod preview;
pub(crate) mod reader;
mod settings;
mod sheet;
mod settings_mcp;
pub mod settings_sync;
mod sidebar;
mod tabs;
mod tag_picker;
pub(crate) mod titlebar;
pub mod tokens;
mod trash;
mod welcome;
mod wysiwym;

pub(crate) use map::Sizer as MapSizer;
pub(crate) const OUTLINE_W: f32 = outline::PANEL_W;

/// Progressive Gaussian edge blur sigma (in points) for main-area edge fade zones (`0.0` = pure
/// linear alpha fade). Adjust [`tokens::space::MAIN_EDGE_FADE`] or [`MAIN_EDGE_BLUR`] here to
/// tune every main-area view in both regular and Zen mode at once.
pub(super) const MAIN_EDGE_BLUR: f32 = 0.0;

/// Standardized `ScrollFade` for every scrolling main-area viewport (top/bottom and left/right,
/// regular and Zen mode).
pub(super) fn main_edge_scroll_fade() -> rune::ScrollFade {
    let f = rune::ScrollFade::strength(tokens::space::MAIN_EDGE_FADE)
        .full_at(1.0)
        .linear();
    if MAIN_EDGE_BLUR > 0.0 { f.blur(MAIN_EDGE_BLUR) } else { f }
}

/// Standardized `ScrollFade` with a custom top clearance (for the floating Source/Edit formatting
/// toolbar) while keeping the unified bottom edge fade and blur settings.
pub(super) fn main_edge_scroll_fade_top(top_width: f32) -> rune::ScrollFade {
    let end = main_edge_scroll_fade();
    let f = rune::ScrollFade::strength(top_width).full_at(1.0).linear();
    let top = if MAIN_EDGE_BLUR > 0.0 { f.blur(MAIN_EDGE_BLUR) } else { f };
    top.with_end(end)
}

/// Standardized 4-sided edge fade (`left`, `top`, `right`, `bottom`) for non-scrolling 2D pan/zoom
/// main-area viewports (`Map`, `Canvas`), matching [`main_edge_scroll_fade`].
pub(super) fn clip_main_edge_fade(e: El) -> El {
    let w = tokens::space::MAIN_EDGE_FADE;
    e.clip_fade_linear(w, w, w, w)
}

use rune::{Cx, El, TextStyle, col, el, row};

use crate::app::{App, Screen};
use crate::theme::{self, Pal};

/// Window-space anchor rects for the selection-anchored floating mini-bar (`P-ZEN-03`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelBarAnchor {
    pub first: [f32; 4],
    pub last: [f32; 4],
    pub viewport: [f32; 4],
}

/// What every builder reads: the state, the palette and the window size.
#[derive(Clone, Copy)]
pub struct V<'a> {
    pub s: &'a App,
    pub p: &'static Pal,
    pub dark: bool,
    pub vw: f32,
    pub vh: f32,
    /// Space the platform's own window buttons take at the trailing edge (Windows).
    pub trailing: f32,
    /// The writer's caret line in window points, as last drawn, read only while a toast shows
    /// (`editor::doc_scroll`): reading it runs the view again at each caret move.
    pub caret: Option<[f32; 4]>,
    /// The document viewport's rect in window points, read alongside `caret` while an editor key
    /// awaits a smooth reveal over a visible foot band (`reader::caret_reveal`).
    pub caret_view: Option<[f32; 4]>,
    /// The current find match's highlight where the page lays it out, unscrolled, in either
    /// mode, read only while a toast shows with find open (`App::band_laid_out`).
    pub find_at: Option<[f32; 4]>,
    /// The current match waiting to be brought into view, as its `place` number, where the
    /// page laid it out, unscrolled, and where the view is (`App::place_match`).
    pub place_at: Option<(u32, [f32; 4], [f32; 4])>,
    /// Selection line boxes and document viewport rect for the floating selection mini-bar
    /// (`P-ZEN-03`), read only while `App::selection_bar_mode` is `Some`.
    pub sel_bar: Option<SelBarAnchor>,
    /// Mounted view specification (`None` = `ViewId::Primary` main window).
    pub view: Option<&'a crate::note_view::NoteViewSpec>,
}

impl<'a> V<'a> {
    /// A view of `s` outside a frame, to measure what a frame will draw.
    pub(crate) fn bare(s: &'a App) -> V<'a> {
        let p = s.palette(s.sys_dark.get());
        V { s, p, dark: p.dark, vw: s.view_w.get(), vh: s.view_h.get(), trailing: 0.0, caret: None, caret_view: None, find_at: None, place_at: None, sel_bar: None, view: None }
    }

    /// Derives a child `V` scoped to a mounted `NoteViewSpec` (canvas card, peek, or beside).
    pub(crate) fn with_view(self, spec: &'a crate::note_view::NoteViewSpec) -> V<'a> {
        V {
            vw: spec.size[0],
            vh: spec.size[1],
            view: Some(spec),
            caret: None,
            caret_view: None,
            find_at: None,
            place_at: None,
            sel_bar: None,
            ..self
        }
    }

    /// Like `with_view`, but keeps window dimensions (`vw`, `vh`) for modal layers (`Sheet`,
    /// `Menu`, `Table`, `Mermaid`, `Lightbox`) that render over the whole window while reading
    /// state from a mounted view (`N4`, `N5`, `N13`).
    pub(crate) fn with_layer_view(self, spec: &'a crate::note_view::NoteViewSpec) -> V<'a> {
        V {
            view: Some(spec),
            caret: None,
            caret_view: None,
            find_at: None,
            place_at: None,
            sel_bar: None,
            ..self
        }
    }

    pub fn is_primary(&self) -> bool {
        self.view.is_none()
    }

    pub fn interactive(&self) -> bool {
        self.view.is_none_or(|sp| sp.interactive)
    }

    pub fn scope(&self) -> crate::note_view::ViewScope {
        self.view.map_or(crate::note_view::ViewScope::Primary, |sp| sp.scope())
    }

    pub fn key(&self, base: &str) -> String {
        match self.view {
            None => base.to_string(),
            Some(sp) => sp.id.key(base),
        }
    }

    pub fn note(&self) -> Option<&'a str> {
        self.s.note_of(self.view)
    }

    pub fn text(&self) -> &'a str {
        self.s.text_of(self.view)
    }

    pub fn doc(&self) -> std::rc::Rc<crate::blocks::Doc> {
        self.s.doc_of(self.view)
    }

    pub fn board(&self) -> &'a crate::board_app::BoardState {
        self.s.board_of(self.view)
    }

    pub fn map(&self) -> &'a crate::map_app::MapState {
        self.s.map_of(self.view)
    }

    pub fn reader(&self) -> &'a crate::reader::Reader {
        self.s.reader_of(self.view)
    }

    pub fn wstate(&self) -> &'a crate::writer_app::WriterState {
        self.s.wstate_of(self.view)
    }
}

impl V<'_> {
    pub fn is_vault(&self) -> bool {
        self.s.screen == Screen::Vault
    }
    pub fn layout(&self) -> Option<crate::layout::Layout> {
        self.s.active_layout()
    }
    pub fn has_doc(&self) -> bool {
        matches!(self.layout(), Some(crate::layout::Layout::File(_)))
    }
    pub fn focus(&self) -> bool {
        self.is_vault() && self.s.focus && self.s.layout_supports_zen()
    }
    pub fn left_visible(&self) -> bool {
        self.is_vault() && self.s.persist.left_open && !self.focus() && self.vw >= crate::app::SIDEBAR_DOCK_W
    }
    /// The sidebar over the page's left edge, in a window too narrow to dock it.
    pub fn left_over(&self) -> bool {
        self.is_vault() && self.s.drawer() == Some(crate::app::Drawer::Sidebar) && !self.focus() && self.vw < crate::app::SIDEBAR_DOCK_W
    }
    /// The right Outline / Inspector panel docked beside the active layout.
    pub fn right_visible(&self) -> bool {
        self.layout().is_some_and(|l| {
            !self.focus() && self.vw >= crate::app::OUTLINE_DOCK_W && self.s.layout_right_open(l)
        })
    }
    /// The right Outline / Inspector panel as an overlay drawer in a narrow window.
    pub fn right_over(&self) -> bool {
        self.layout().is_some()
            && self.s.drawer() == Some(crate::app::Drawer::Outline)
            && !self.focus()
            && self.vw < crate::app::OUTLINE_DOCK_W
    }
    /// Geometry of the inset main surface and aligned top bar band.
    pub(crate) fn shell_frame(&self) -> ShellFrame {
        ShellFrame::compute(self.is_vault(), self.focus(), self.left_visible(), self.right_visible())
    }
}

/// Geometry of the unified Linear-style shell frame (`main` inset surface over seamless `p.side`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShellFrame {
    pub framed: bool,
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
    pub corners: [f32; 4],
    pub borders: [f32; 4],
}

impl ShellFrame {
    pub(crate) fn compute(is_vault: bool, focus: bool, left: bool, right: bool) -> Self {
        let framed = is_vault && !focus && (left || right);
        let r = tokens::radius::DIALOG;
        let bw = tokens::border::HAIRLINE;
        let edge = tokens::size::MAIN_TOP;
        if framed {
            Self {
                framed: true,
                top: edge,
                bottom: edge,
                left: if left { 0.0 } else { edge },
                right: if right { 0.0 } else { edge },
                corners: [r; 4],
                borders: [bw; 4],
            }
        } else {
            Self {
                framed: false,
                top: 0.0,
                bottom: 0.0,
                left: 0.0,
                right: 0.0,
                corners: [0.0; 4],
                borders: [0.0; 4],
            }
        }
    }

    pub fn bar_top(self) -> f32 {
        self.top + self.borders[0]
    }

    pub fn bar_bottom_edge(self) -> f32 {
        self.bottom + self.borders[2]
    }

    pub fn corner_left(self) -> f32 {
        if self.left > 0.0 { self.left + self.borders[3] } else { 0.0 }
    }

    pub fn bar_bottom(self) -> f32 {
        self.bar_top() + titlebar::BAR_H
    }

    pub fn vertical_chrome(self) -> f32 {
        self.bar_bottom() + self.bottom + self.borders[2]
    }
}

/// The ring for a focused control that sets none of its own (`Cx::focus_ring`): the standard one,
/// readable on the page and on the side panels.
pub(crate) fn focus_ring(p: &Pal) -> (f32, f32, rune::Color) {
    let style = components::SelectionStyle::standard(p, tokens::Zone::Chrome);
    (style.stroke_w, style.offset, components::SelectionStyle::accent_for(p, p.side))
}

/// How one thing gives way to another in its place: the old one goes at once and the new one
/// comes in at 40% and rises to full over 160 ms. So the two never show together, and the place
/// never looks empty (WR-109). Under reduced motion the new one shows whole at once.
pub(crate) fn swap() -> rune::Transition {
    let mut t = rune::Transition::opacity().springs(rune::SpringPair::new(tokens::motion::swap_spring(), rune::Spring::NONE));
    t.insertion = rune::Effect::opacity(SWAP_FROM);
    t
}

/// Applies opacity-only chrome recession while typing (`P-ZEN-04`) without altering layout bounds.
pub(super) fn quiet_chrome(el: El, v: V) -> El {
    el.opacity(v.s.chrome_opacity())
        .opacity_motion(tokens::motion::quiet_chrome_anim(v.s.quiet_typing.instant_wake))
}

/// The opacity a swapped-in element starts at.
pub(crate) const SWAP_FROM: f32 = 0.4;

/// Fast, directional side-slide transition for switching note tabs (`dir > 0` enters from the
/// trailing/right edge while the previous tab exits through the leading/left edge; `dir < 0`
/// reverses it). Both edges share one critically damped 180 ms ease-out spring so the two pages
/// glide edge-to-edge with full incoming opacity, zero gap, and no blank-screen flash.
pub(crate) fn tab_transition(dir: i8) -> (rune::Transition, rune::Transition) {
    tab_transition_for(dir, tokens::motion::InputSource::Pointer)
}

/// Like [`tab_transition`], gated by [`tokens::motion::InputSource`] for overlay pane switches
/// (keyboard switches resolve to `Transition::none()`; pointer switches keep directional slide).
pub(crate) fn tab_transition_for(dir: i8, source: tokens::motion::InputSource) -> (rune::Transition, rune::Transition) {
    if dir == 0 {
        return (rune::Transition::none(), rune::Transition::none());
    }
    let travel = if dir > 0 { tokens::motion::Travel::Left } else { tokens::motion::Travel::Right };
    tokens::motion::overlay_slide_pair(travel, tokens::motion::tab_spring(), source)
}

/// Fast, directional vertical slide transition for switching stacked tabs such as Settings
/// sections (`dir > 0` moves upward: enters from bottom, exits through top; `dir < 0` reverses it).
pub(crate) fn slide_transition_v(dir: i8) -> (rune::Transition, rune::Transition) {
    if dir == 0 {
        return (rune::Transition::none(), rune::Transition::none());
    }
    let travel = if dir > 0 { tokens::motion::Travel::Up } else { tokens::motion::Travel::Down };
    tokens::motion::slide_pair(travel, tokens::motion::tab_spring())
}

/// Where a text's baseline sits below its box top, matching Parley's device-pixel quantized
/// `BoxMetrics::from_font` (rounded ascent/descent, floored half-leading above).
pub fn baseline(style: TextStyle) -> f32 {
    let (asc, desc) = theme::metrics(style.family);
    let s = theme::scale();
    let (a, d) = ((asc * style.size * s).round(), (desc * style.size * s).round());
    (a + ((style.line_px() * s - a - d) / 2.0).floor()) / s
}

/// The top margin that puts `small`'s baseline on `big`'s.
pub fn baseline_shift(big: TextStyle, small: TextStyle) -> f32 {
    (baseline(big) - baseline(small)).max(0.0)
}


pub fn view(s: &App, cx: &mut Cx<App>) -> El {
    theme::set_scale(cx.env().scale);
    let reduced = cx.system_reduced_motion() || crate::motion::forced();
    cx.reduced_motion(reduced);
    crate::motion::set(reduced);
    components::highlight::set_outline_blur(s.settings().outline_blur);
    icons::init_icon_style();
    let p = s.palette(cx.system_dark());
    let dark = p.dark;
    s.sys_dark.set(cx.system_dark());
    let measured = cx.layout_size("root");
    if measured.is_some() {
        s.laid_out.set(true);
    }
    let [vw, vh] = measured.unwrap_or([1280.0, 800.0]);
    let trailing = cx.chrome_insets().trailing;
    s.view_h.set(vh);
    s.view_w.set(vw);
    let outline_shown = s.screen == Screen::Vault
        && !s.focus
        && s.active.as_ref().is_some_and(|a| s.files().contains_key(a))
        && ((s.persist.right_open && vw >= crate::app::OUTLINE_DOCK_W)
            || (s.drawer() == Some(crate::app::Drawer::Outline) && vw < crate::app::OUTLINE_DOCK_W));
    map_page(s, outline_shown);
    let ac_target = s.ac_target();
    let (caret, caret_view) = match ac_target {
        Some(crate::writer::AcTarget::Sheet) => (cx.caret(crate::sheet::EDITOR), Some([0.0, 0.0, vw, vh])),
        Some(crate::writer::AcTarget::BoardComposer) => {
            let cr = cx.caret(crate::board_app::COMPOSER_FIELD).map(|cr| {
                // Anchor vertically to the full `board-composer` card so `ac-pop` clears its
                // key-hint footer row instead of overlapping `Add` / `Done` hints.
                if let Some(br) = cx.layout(crate::board_app::COMPOSER) {
                    [cr[0], br[1], cr[2], br[3]]
                } else {
                    cr
                }
            });
            (cr, cx.layout("board-canvas"))
        }
        Some(crate::writer::AcTarget::MapInline) => {
            let vr = cx.layout("map-canvas");
            let cr = cx.caret(crate::map_app::FIELD).and_then(|cr| {
                let vr = vr?;
                let ([px, py], z) = s.map_camera();
                let wx = cr[0] - vr[0];
                let wy = cr[1] - vr[1];
                Some([vr[0] + px + wx * z, vr[1] + py + wy * z, cr[2] * z, cr[3] * z])
            });
            (cr, vr)
        }
        Some(crate::writer::AcTarget::Source) => {
            let cr = cx.caret("editor");
            let vr = cr.and_then(|_| cx.layout(crate::reader::SCROLL));
            (cr, vr)
        }
        None => {
            let cr = (s.writing() && s.foot_shows()).then(|| cx.caret("editor")).flatten();
            let vr = (cr.is_some() && s.reader.reveal.awaiting_caret().is_some()).then(|| cx.layout(crate::reader::SCROLL)).flatten();
            (cr, vr)
        }
    };
    // The map places its own matches (MAP-066): the page's reveal leaves them be.
    let find_at = (s.foot_shows() && s.find_query().is_some() && !mapping(s) && !boarding(s)).then(|| cx.layout(crate::reader::FIND_CUR)).flatten();
    let place_at = s.reader.reveal.place_n().and_then(|n| Some((n, cx.layout(&crate::reader::place_key(n))?, cx.layout(crate::reader::SCROLL)?)));
    let sel_bar = match s.selection_bar_mode() {
        Some(crate::reader::SelBarMode::Preview) => {
            let rects = cx.selection_rects();
            let viewport = cx.layout(crate::reader::SCROLL).unwrap_or([0.0, 0.0, vw, vh]);
            rects.first().copied().map(|first| SelBarAnchor {
                first,
                last: rects.last().copied().unwrap_or(first),
                viewport,
            })
        }
        Some(crate::reader::SelBarMode::ZenSource) => {
            let rects = cx.field_selection_rects("editor");
            let viewport = cx.layout(crate::reader::SCROLL).unwrap_or([0.0, 0.0, vw, vh]);
            rects.first().copied().map(|first| SelBarAnchor {
                first,
                last: rects.last().copied().unwrap_or(first),
                viewport,
            })
        }
        Some(crate::reader::SelBarMode::CanvasCard(cid)) => {
            let vid = crate::note_view::ViewId::Card(cid.clone());
            let mut rects = cx.selection_rects();
            if rects.is_empty() {
                rects = cx.field_selection_rects(&vid.key("editor"));
            }
            let viewport = cx.layout("canvas-stage").unwrap_or([0.0, 0.0, vw, vh]);
            rects.first().copied().map(|first| SelBarAnchor {
                first,
                last: rects.last().copied().unwrap_or(first),
                viewport,
            })
        }
        None => None,
    };
    let v = V { s, p, dark, vw, vh, trailing, caret, caret_view, find_at, place_at, sel_bar, view: None };
    cx.caption_color(p.ink2);
    let (w, gap, c) = focus_ring(p);
    cx.focus_ring(w, gap, c);
    // Tooltips share the floating pill surface (`components::tooltip_look`), in the panel family,
    // wide enough that a long note name shows whole in two or three lines (C7).
    cx.help_look(components::tooltip_look(p));

    let focus = v.focus();
    let shell = v.shell_frame();
    let win_bg = if shell.framed { p.side } else { p.bg };
    let mut root = col().key("root").w_full().h_full().fill(win_bg).on_background_press(|s: &mut App| {
        s.touch_activity();
        s.close_bloom_instant();
    });
    if focus || s.quiet_typing_enabled() || s.quiet_typing.is_receded() {
        root = root
            .on_any_press(|s: &mut App, _, ev, tx| s.zen_pointer_press(ev.window_x, ev.window_y, tx))
            .on_pointer_move_local(|s: &mut App, ev, tx| s.zen_pointer_move(ev.window_x, ev.window_y, ev.pressing, tx));
    }
    if matches!(s.layer(), Some(crate::layer::Layer::Sheet(_))) {
        let sc = s.layer_scope(crate::layer::Kind::Sheet);
        root = root.on_paste_content(move |s: &mut App, content: &rune::ClipboardContent, tx: &mut rune::Tx| {
            s.in_view(&sc, |s| s.paste_content(content, tx));
        });
    } else if s.is_canvas_tab() && s.layer().is_none() && s.canvas.stepped_in.is_none() && s.canvas.editing_text.is_none() {
        root = root.on_paste_content(|s: &mut App, content: &rune::ClipboardContent, tx: &mut rune::Tx| {
            s.canvas_paste(content, tx);
        });
    } else if s.is_canvas_tab() && s.layer().is_none()
        && let Some(nid) = s.canvas.stepped_in.clone()
        && let Some(sc) = s.canvas_node_view_scope(&nid)
    {
        root = root.on_paste_content(move |s: &mut App, content: &rune::ClipboardContent, tx: &mut rune::Tx| {
            s.in_view(&sc, |s| {
                if !s.paste_content(content, tx) && s.mode == crate::app::Mode::Map {
                    s.map_paste(content.text(), tx);
                }
            });
        });
    } else if s.map_editable() {
        // A copied image or image file goes in as an image node (MAP-048), text as a node.
        root = root.on_paste_content(|s: &mut App, content: &rune::ClipboardContent, tx: &mut rune::Tx| {
            if !s.paste_content(content, tx) {
                s.map_paste(content.text(), tx);
            }
        });
    } else if s.layer().is_none()
        && (s.board_editable() || (s.mode == crate::app::Mode::Preview && s.active.is_some() && !s.active_locked()))
    {
        // On the Kanban board or unlocked Preview page, pasting an image attaches it directly.
        root = root.on_paste_content(|s: &mut App, content: &rune::ClipboardContent, tx: &mut rune::Tx| {
            s.paste_content(content, tx);
        });
    }
    root = match s.screen {
        Screen::Welcome => root.child(welcome::welcome(v)),
        Screen::Components => root.child(gallery::gallery(v)),
        Screen::Vault => {
            // Both sidebars run the full height on seamless `p.side`; `main` sits between them as
            // an inset rounded surface on `p.bg` holding the title bar and body. Zen mode's bar
            // spans the window from the frame it shows, so its pill never rides the page's widening
            // as the sidebar goes.
            let slide = tokens::motion::drawer_spring();
            let side = v.left_visible().then(|| {
                quiet_chrome(sidebar::sidebar(v), v)
                    .transition(tokens::motion::slide_reversible(tokens::motion::Travel::Right, slide, false))
            });
            let right = v.right_visible().then(|| {
                quiet_chrome(outline::outline(v), v)
                    .transition(tokens::motion::slide_reversible(tokens::motion::Travel::Left, slide, false).hold_layout())
            });
            let mut main = col().key("main").grow(1.0).w_full().min_w(0.0).min_h(0.0).fill(p.bg);
            if shell.framed {
                main = main
                    .corners(shell.corners)
                    .clip_corners(shell.corners)
                    .border_sides(shell.borders, rune::Color::TRANSPARENT)
                    .border_layout();
            }
            if !focus {
                main = main.child(titlebar::titlebar(v));
            }
            main = main.child(editor::body(v));
            // Paint the framed main surface's 0.5 pt rounded border in an inert sibling overlay
            // above `main` so opaque child surfaces (`sheet`, `tab-page`, canvas/map/board) clipped
            // by `main`'s `clip_corners` never overwrite the bottom-left and bottom-right arcs.
            let main_surface = if shell.framed {
                col()
                    .key("main-shell")
                    .grow(1.0)
                    .w_full()
                    .min_w(0.0)
                    .min_h(0.0)
                    .child(main)
                    .child(
                        el().key("main-frame")
                            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                            .corners(shell.corners)
                            .border(tokens::border::HAIRLINE, tokens::border::panel(p))
                            .paint_order(1)
                            .inert(),
                    )
            } else {
                main
            };
            let mut main_wrap = col().key("main-wrap").grow(1.0).min_w(0.0).h_full().motion(slide);
            if shell.left > 0.0 {
                main_wrap = main_wrap.pl(shell.left);
            }
            if shell.right > 0.0 {
                main_wrap = main_wrap.pr(shell.right);
            }
            if shell.top > 0.0 {
                main_wrap = main_wrap.child(el().key("main-top-edge").w_full().h(shell.top).window_drag());
            }
            main_wrap = main_wrap.child(main_surface);
            if shell.bottom > 0.0 {
                main_wrap = main_wrap.child(el().key("main-bottom-edge").w_full().h(shell.bottom));
            }
            let frame = row().key("frame").w_full().h_full().children(side).child(main_wrap).children(right);
            if focus {
                root.child(frame)
                    .child(titlebar::titlebar(v).pin(Some(0.0), Some(0.0), Some(0.0), None))
                    .children(editor::progress(v))
            } else {
                // Mount the pinned corner (`toggle-left`, `paint_order(37)`) before `frame` so
                // the sidebar header's one Tab stop (`toggle-left`, `vault-switcher`,
                // `new-note`, SB-80) keeps its place ahead of the sidebar's lists.
                root.child(titlebar::corner(v)).child(frame)
            }
        }
    };
    if s.dragging.as_ref().is_some_and(|d| d.active) {
        root = root.child(sidebar::drag_ghost(v));
    }
    // In the folder's window the notice sits in the note area, with the toast (`editor::body`).
    if let Some(n) = s.notice.as_deref().filter(|_| !v.is_vault()) {
        root = root.child(reader::notice(v, n));
    }
    root = root.children(reader::find_placed(v)).children(reader::caret_reveal(v));
    root = root.children(preview::bloom_card(v));
    root = root.children(preview::selection_mini_bar(v)).children(editor::selection_mini_bar(v));
    root = root.children(layer::layers(v));
    if s.layer_swap {
        s.layer_swap_shown.set(true);
        // Replacing a layer or dismissing via keyboard (`Esc`) unmounts immediately (`P-MOT-01`).
        root = root.child_exit(tokens::motion::modal_fade(tokens::motion::InputSource::Keyboard));
    }
    // Under reduced motion Rune still fades what opens, closes and changes opacity, for 180 ms
    // (Apple's reduced motion). PAGE-84 wants none: everything in the window lands at once.
    if reduced { root.instant_changes() } else { root }
}

/// Idle text pre-warm view passed to `Tx::prepare_text` (`COLDPACE`): measures the active note's
/// Source editor (while reading in Preview) and the Command Palette at exact window geometry so
/// the first `Ctrl+P` and first `Ctrl+Shift+K` hit warm `TextSystem` caches instead of spiking.
pub(crate) fn prepare_cold(s: &App, cx: &mut Cx<App>) -> El {
    theme::set_scale(cx.env().scale);
    components::highlight::set_outline_blur(s.settings().outline_blur);
    icons::init_icon_style();
    let p = s.palette(cx.system_dark());
    let dark = p.dark;
    let [vw, vh] = cx.layout_size("root").unwrap_or([s.view_w.get().max(1280.0), s.view_h.get().max(800.0)]);
    let trailing = cx.chrome_insets().trailing;
    let v = V { s, p, dark, vw, vh, trailing, caret: None, caret_view: None, find_at: None, place_at: None, sel_bar: None, view: None };
    let mut out = col().w_full().h_full();
    if v.has_doc() && matches!(s.mode, crate::app::Mode::Preview | crate::app::Mode::Map | crate::app::Mode::Board) && !s.active_locked() && s.active_text().len() <= 2_000_000 {
        out = out.child(editor::prepare_source(v));
    }
    if v.is_vault() {
        out = out.child(palette::prepare_commands(v));
    }
    out
}

/// A drawer (`crate::layer`): in a window too narrow to dock it, the sidebar over the page's
/// left edge on the sidebar's colour, or the outline over its right edge on the page's, so the
/// page does not reflow under it. Both slide in from their edge over 160 ms (WR-99). The window
/// corner's buttons stay over the sidebar's top. The title bar and the window corner stay live
/// to the pointer: their buttons close the drawer and act (`titlebar`), so both drawers answer
/// them by one rule.
fn drawer(v: V, source: tokens::motion::InputSource) -> Option<layer::Card> {
    let slide = tokens::motion::drawer_spring();
    let shadow = |x: f32| tokens::drawer_shadow(v.p, x);
    let (panel, travel) = if v.left_over() {
        let panel = el().key("sidebar-over").pin(Some(0.0), Some(0.0), None, Some(0.0)).fill(v.p.side).box_shadow(shadow(6.0)).label("Sidebar").child(sidebar::sidebar(v));
        (panel, tokens::motion::Travel::Right)
    } else if v.right_over() {
        // Under the title bar and the page's top border.
        let lbl = v.layout().map_or("Outline", |l| l.spec().outline_label);
        let panel = el()
            .key("outline-over")
            .pin(None, Some(v.shell_frame().bar_bottom() + 1.0), Some(0.0), Some(0.0))
            .fill(v.p.side)
            .box_shadow(shadow(-6.0))
            .label(lbl)
            .child(outline::outline(v));
        (panel, tokens::motion::Travel::Left)
    } else {
        return None;
    };
    let panel = panel.role("dialog").transition(tokens::motion::overlay_slide(travel, slide, false, source));
    Some(layer::Card { el: panel, plane: None })
}

/// The reader is on screen: a note open in preview, not locked.
pub(crate) fn reading(s: &App) -> bool {
    s.screen == Screen::Vault && s.mode == crate::app::Mode::Preview && s.has_active_note() && !s.active_locked()
}

/// The map is on screen: a note open in map mode, not locked.
pub(crate) fn mapping(s: &App) -> bool {
    s.screen == Screen::Vault && s.mode == crate::app::Mode::Map && s.has_active_note() && !s.active_locked()
}

/// The board is on screen: a note open in board mode, not locked.
pub(crate) fn boarding(s: &App) -> bool {
    s.screen == Screen::Vault && s.mode == crate::app::Mode::Board && s.has_active_note() && !s.active_locked()
}

/// The writer is on screen: a note open in Source or Edit mode, not locked.
pub(crate) fn writing(s: &App) -> bool {
    s.screen == Screen::Vault
        && matches!(s.mode, crate::app::Mode::Source | crate::app::Mode::Edit)
        && s.has_active_note()
        && !s.active_locked()
}

/// What the page map (`reader::PageMap`) takes from the view: whether the page shows, each
/// block's first line, row key and gap above it. The rows' heights come in as they are laid
/// out, so a scroll runs no view (VER-32). Unchanged frames reuse `starts`, `gaps`, and
/// memoized outline live handles (`LIVEPACE`).
fn map_page(s: &App, outline_shown: bool) {
    let mut map = s.reader.map.borrow_mut();
    let was = (map.reading, map.writing);
    map.reading = reading(s) || (s.screen == Screen::Vault && s.mode == crate::app::Mode::Edit && s.has_active_note() && !s.active_locked());
    map.writing = writing(s);
    map.shelf.clear();
    if !outline_shown || (!map.reading && !map.writing) || was != (map.reading, map.writing) {
        map.clear_outline();
    }
    if !map.reading {
        map.clear_starts();
        // The writer's progress takes the reader's measure (WR-178): it needs the line count.
        map.lines = s.line_count();
        return;
    }
    let doc = s.doc();
    let note = s.doc_hash();
    map.lines = doc.line_count;
    map.set_starts(note, &doc.blocks);
    let b = s.settings().preview_size as f32;
    let lead = s.settings().line_height.preview_lead();
    let keys = || (0..doc.blocks.len()).map(|i| s.row_key(&doc, i)).collect();
    let gaps = || crate::page::gaps(b, &doc.blocks);
    map.set_rows(note, b, keys, gaps, crate::page::row_estimate_with_lead(b, lead));
}
