//! The right panel: a live heading/column filter, the outline (or Kanban columns in Board mode)
//! and backlinks, the word count and reading time under them, and in the writer a footer with the
//! caret's line and column.

use rune::{El, Key, KeyEvent, Live, Mods, col, el, row, text, text_input};

use super::components::{
    Hint, IconButton, IconButtonSize, InputSize, SearchField, TagBadge, TagTone, branch_bar,
    count_pill, count_pill_on, label, name_tip, panel_scroll, section_header,
};
use super::editor::group;
use super::tokens::{Zone, space};
use super::{V, lists, panel, styles};
use crate::app::{App, Mode};
use crate::keys::mod_click;
use crate::md;
use crate::roles::Roles;
use crate::writer::{CaretLink, link_at_caret};

/// The panel's width, and the side padding of its counts and footer.
pub(super) const PANEL_W: f32 = super::tokens::size::OUTLINE_W;
const PANEL_X: f32 = 16.0;
/// Scale factor for `IconButton::disclosure` (`12 pt` base glyph -> `10 pt` chevron, `20 pt` target).
const CHEVRON_SCALE: f32 = 10.0 / 12.0;
const CHEVRON_W: f32 = super::tokens::size::CONTROL_BAR * CHEVRON_SCALE;

/// Shared clickable row wrapper for Outline heading and Kanban column rows (keeps one canonical
/// row button site in `outline.rs`).
fn outline_row_btn(shade: El, p: &crate::theme::Pal, on: bool, line: usize) -> El {
    lists::opener(shade.role("button"), p, on, move |s: &mut App, tx| s.jump(line, tx))
}

/// Shared clickable backlink row used by both note `Linked from` and attachment inspector
/// `LINKED FROM · N` (keeps `outline.rs` within its canonical 2-site `.role("button")` ceiling).
#[allow(clippy::too_many_arguments)]
fn backlink_row(
    p: &crate::theme::Pal,
    c: &Roles,
    row_key: String,
    count_key: String,
    snippet_key: String,
    note_path: &str,
    count: usize,
    snippet: &str,
    on_press: impl Fn(&mut App, &mut rune::Tx) + 'static,
) -> El {
    let name_style = styles::nav(panel::BODY, false);
    let small = styles::nav(panel::CAPTION, false);
    let shift = super::baseline_shift(name_style, small);
    let mut head = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(
            text(md::base(note_path))
                .font(name_style)
                .color(c.dim)
                .group_color(c.text)
                .truncate()
                .shrink()
                .min_w(0.0)
                .help_when_truncated(name_tip(note_path)),
        )
        .child(
            text(md::dir(note_path))
                .font(small)
                .color(c.faint)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .mt(shift)
                .help_when_truncated(name_tip(note_path)),
        );
    if count > 1 {
        head = head.child(count_pill(p, count_key, count));
    }
    let mut item_col = col().w_full().gap(2.0).child(head);
    if !snippet.is_empty() {
        item_col = item_col.child(
            text(snippet.to_string())
                .key(snippet_key)
                .font(small)
                .color(c.faint)
                .truncate()
                .w_full()
                .help_when_truncated(snippet.to_string()),
        );
    }
    let shade = col()
        .key(row_key)
        .mx(panel::INSET)
        .px(panel::TEXT_X - panel::INSET)
        .py(5.0)
        .radius(6.0)
        .hover(c.hover)
        .hover_group()
        .role("button")
        .label(md::base(note_path).to_string())
        .child(item_col);
    lists::opener(shade, p, false, on_press)
}

/// Compact `28 pt` live filter bar at the top of the right Outline matching sidebar search styling
/// (`InputSize::Panel`, `radius::CONTROL`).
fn filter_bar(v: V, boarding: bool, first_key: Option<String>, first_line: Option<usize>) -> El {
    let p = v.p;
    let c = Roles::panel(p);
    let s = v.s;
    let ph = if boarding { "Filter columns…" } else { "Filter headings…" };
    let field = super::focus::stop(text_input(&s.outline_query, styles::nav(panel::BODY, false)))
        .key("outline-filter")
        .single_line()
        .py(1.0)
        .grow(1.0)
        .min_w(0.0)
        .color(c.text)
        .hint(ph, c.faint)
        .caret(p.ink, p.sel)
        .label(ph)
        .on_edit(|s: &mut App| &mut s.outline_query)
        .on_input_key(move |s: &mut App, ev: &KeyEvent, tx: &mut rune::Tx| {
            if crate::keys::esc_again(ev, tx) {
                return true;
            }
            if ev.mods != Mods::default() {
                return false;
            }
            match (&ev.key, &first_key, first_line) {
                (Key::Escape, _, _) if s.outline_escape(tx) => {}
                (Key::Escape, _, _) if s.layer().is_none() => s.keys_to_note(tx),
                (Key::Escape, _, _) => return false,
                (Key::Down, Some(k), _) => {
                    tx.focus(k.clone(), true);
                    tx.scroll_into_view(k.clone());
                }
                (Key::Enter, _, Some(line)) => s.jump(line, tx),
                (Key::Enter, _, None) => {}
                _ => return false,
            }
            true
        });
    let sf = SearchField::framed(p, "outline-filter-box", InputSize::Panel, s.outline_query.focused)
        .zone(Zone::Panel)
        .fill(c.shelf)
        .clearable(
            s.outline_filter_active(),
            "outline-filter-clear",
            if s.outline_query.text.is_empty() { "Close filter" } else { "Clear filter" },
            |s: &mut App, tx| {
                if s.outline_query.text.is_empty() {
                    s.close_outline_filter(tx);
                } else {
                    s.outline_query = rune::TextEdit::new("");
                    s.outline_query.focused = true;
                    tx.focus("outline-filter", false);
                }
            },
        );
    let mut bar = row().key("outline-filter-bar").w_full().px(panel::INSET).center_y();
    if v.right_over() {
        bar = bar.pt(space::PX_8).pb(space::PX_4);
    } else {
        bar = bar.h(super::titlebar::BAR_H);
    }
    bar.child(sf.build(field).grow(1.0).min_w(0.0))
}

/// Unified Outline top band: renders `CONTENTS` / `COLUMNS` with a ghost magnifier button at rest,
/// expanding in-place into the live filter input when active.
fn outline_header(
    v: V,
    section_title: &str,
    boarding: bool,
    first_key: Option<String>,
    first_line: Option<usize>,
) -> El {
    if v.s.outline_filter_active() {
        return filter_bar(v, boarding, first_key, first_line);
    }
    let p = v.p;
    let ph = if boarding { "Filter columns…" } else { "Filter headings…" };
    let search_btn = IconButton::new(p, "outline-filter-btn", &super::icons::SEARCH, ph)
        .size(IconButtonSize::Sm)
        .zone(Zone::Panel)
        .aria_label(ph)
        .focus_stop()
        .keeps_text_selection()
        .on_press(|s: &mut App, tx| s.open_outline_filter(tx));
    // Align the 13 pt magnifier glyph inside its 24 pt target (5.5 pt right hitbox inset) flush
    // with row count pills at `panel::RIGHT` (16 pt from panel edge).
    let mut head = row()
        .key("outline-head")
        .w_full()
        .pl(panel::TEXT_X)
        .pr((panel::RIGHT - 5.5).max(panel::INSET))
        .center_y()
        .child(section_header(p, section_title, false))
        .child(el().grow(1.0))
        .child(search_btn);
    if v.right_over() {
        head = head.pt(space::PX_12).pb(panel::CAPTION_GAP);
    } else {
        head = head.h(super::titlebar::BAR_H);
    }
    head
}

/// Shared outer shell for every layout's right Outline / Inspector panel (`PANEL_W`, `p.side`,
/// aligned top bar band when docked, `panel_scroll`, and aligned bottom footer band).
pub(super) fn outline_shell(v: V, top_bar: Option<El>, body: El, footers: Vec<El>) -> El {
    let c = Roles::panel(v.p);
    let overlay = v.right_over();
    let bar_top = v.shell_frame().bar_top();
    let scroll = panel_scroll("outline-scroll", body).grow(1.0);
    let mut pane = super::focus::pane(col(), crate::focus::Pane::Outline)
        .key("outline")
        .w(PANEL_W)
        .h_full()
        .min_h(0.0)
        .fill(v.p.side);
    if overlay {
        pane = pane.border_sides([0.0, 0.0, 0.0, 1.0], c.hairline).border_layout();
    } else if bar_top > 0.0 {
        pane = pane.child(el().key("outline-top-edge").w_full().h(bar_top).window_drag());
    }
    if let Some(top) = top_bar {
        pane = pane.child(top);
    }
    pane = pane.child(scroll);
    for foot in footers {
        pane = pane.child(foot);
    }
    pane
}

pub fn outline(v: V) -> El {
    if matches!(
        v.layout(),
        Some(crate::layout::Layout::Folder(crate::layout::FolderLayout::Attachments))
    ) {
        return attachments_inspector(v);
    }
    if matches!(v.layout(), Some(crate::layout::Layout::Canvas)) {
        return super::canvas::panel(v);
    }
    use std::hash::{Hash, Hasher};
    let p = v.p;
    let s = v.s;
    let c = Roles::panel(p);
    let doc = s.active_text();
    let (heads, _, heads_ver) = s.headings_cached();
    let edit = s.active.as_ref().and_then(|a| s.edits.get(a));
    let pos = if s.mode == Mode::Edit {
        s.wysiwym_caret_global().map_or(0, |(_, f)| f.min(doc.len()))
    } else {
        edit.map_or(0, |e| e.focus.min(doc.len()))
    };
    let line_col = matches!(s.mode, Mode::Source | Mode::Edit).then(|| md::line_col(doc, pos));
    let boarding = super::boarding(s);
    let mapping = super::mapping(s);
    let pal_id = p as *const crate::theme::Pal as usize;
    let panel_font = &s.settings().panel_font;

    let (section_title, contents, empty_msg, first_key, first_line) = if boarding {
        let has_any_cols = !s.board_model().1.columns.is_empty();
        let cols = s.outline_board_columns(&heads);
        let first_key = cols.first().map(|col| format!("ol-{}", col.head_idx));
        let first_line = cols.first().map(|col| col.line);
        let heads_version = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (heads_ver, pal_id, panel_font, s.active.as_deref(), &s.outline_query.text, true).hash(&mut h);
            for col in &cols {
                (col.head_idx, col.col_id, &col.title, col.branch, col.card_count, col.folded, col.active).hash(&mut h);
            }
            h.finish()
        };
        let contents = rune::memo("outline-heads", heads_version, || {
            let page_roles = Roles::new(p);
            let mut contents = lists::list(col().w_full().child_exit(rune::Transition::none()), "list");
            for col_item in &cols {
                let aria = if col_item.folded {
                    format!("{}, {} cards, folded", col_item.title, col_item.card_count)
                } else {
                    format!("{}, {} cards", col_item.title, col_item.card_count)
                };
                let title_ink = if col_item.folded && !col_item.active {
                    c.faint
                } else {
                    panel::ink(&c, 0, col_item.active)
                };
                let name = text(col_item.title.clone())
                    .font(panel::row_font(0))
                    .color(title_ink)
                    .truncate()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .help_when_truncated(col_item.title.clone());
                let shade = panel::shade(
                    format!("ol-{}", col_item.head_idx),
                    panel::BODY,
                    0,
                    0.0,
                    v.p,
                    col_item.active,
                )
                .label(aria);
                let mut row_el = outline_row_btn(shade, v.p, col_item.active, col_item.line)
                    .gap(space::PX_6)
                    .on_key(|s: &mut App, ev: &KeyEvent, tx| {
                        if crate::keys::esc_again(ev, tx) {
                            return true;
                        }
                        ev.key == Key::Escape && ev.mods == Mods::default() && s.outline_escape(tx)
                    });
                if col_item.branch > 0 {
                    let base = Roles::readable_on(super::map::branch_color(&page_roles, col_item.branch), p.side, 3.1);
                    let bar_col = if col_item.folded && !col_item.active { base.alpha(0.55) } else { base };
                    row_el = row_el.child(branch_bar(bar_col, 12.0));
                }
                row_el = row_el.child(name);
                if col_item.folded {
                    row_el = row_el.child(
                        TagBadge::new(p, "Folded")
                            .key(format!("outline-folded-{}", col_item.head_idx))
                            .tone(TagTone::Neutral)
                            .el(),
                    );
                }
                row_el = row_el.child(count_pill_on(
                    p,
                    format!("outline-count-{}", col_item.head_idx),
                    col_item.card_count,
                    col_item.active,
                ));
                contents = contents.child(row_el);
            }
            contents
        });
        let empty = if !has_any_cols {
            Some("No columns on this board.")
        } else if cols.is_empty() {
            Some("No matching columns.")
        } else {
            None
        };
        ("Columns", contents, empty, first_key, first_line)
    } else {
        // omarky lists h1 to h4. Under a deeper heading, the h1 to h4 above it is current.
        let shown: Vec<usize> = (0..heads.len()).filter(|&i| heads[i].level <= 4).collect();
        let rows = s.outline_rows(&heads);
        let filtering = !s.outline_query.text.trim().is_empty();
        let has_any_collapsible = !filtering && rows.iter().any(|r| r.has_children);
        let first_key = rows.first().map(|r| format!("ol-{}", r.head_idx));
        let first_line = rows.first().map(|r| r.line);
        let row_of = |i: usize| -> Option<usize> {
            if filtering {
                let owner = shown.iter().copied().rfind(|&j| j <= i)?;
                rows.iter().position(|r| r.head_idx == owner)
            } else {
                rows.iter().rposition(|r| r.head_idx <= i)
            }
        };
        // In both reader and writer the scroll handler moves the highlight (`reader::PageMap::mark`),
        // so a scroll runs no view (VER-32). In source mode, caret moves also update the live mark
        // without rebuilding the outline memo.
        let (live, reading, outline_gen) = {
            let mut map = s.reader.map.borrow_mut();
            let caret_key = (s.doc_hash(), pos);
            if map.writing && map.source_caret != Some(caret_key) {
                map.source_caret = Some(caret_key);
                map.source_from_caret = true;
                if let Some((line, _)) = line_col {
                    map.mark_line(line);
                }
            }
            (map.reading || map.writing, map.reading, map.outline_gen)
        };
        // On the map, the row of the heading holding the selected node is marked (MAP-067),
        // and top-level branch headings show their matching 3 × 12 branch-colour bar for visual unity.
        let on_map = mapping.then(|| {
            s.map_heading_line(4)
                .and_then(|l| heads.iter().position(|h| h.line == l))
                .and_then(row_of)
        });
        let branch_by_line: std::collections::HashMap<usize, usize> = if mapping {
            let t = s.map_tree();
            t.nodes
                .iter()
                .filter(|n| {
                    n.parent == Some(crate::map::ROOT)
                        && n.branch > 0
                        && matches!(n.kind, crate::map::NodeKind::Heading { .. })
                        && !n.own.is_empty()
                })
                .map(|n| (n.own.start, n.branch))
                .collect()
        } else {
            std::collections::HashMap::new()
        };
        let heads_version = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (heads_ver, live, reading, outline_gen, if reading { s.doc_hash() } else { None }, pal_id, panel_font, on_map, mapping, false).hash(&mut h);
            (s.active.as_deref(), &s.outline_query.text, s.outline_collapse_gen).hash(&mut h);
            h.finish()
        };
        let contents = rune::memo("outline-heads", heads_version, || {
            let mut map = s.reader.map.borrow_mut();
            let cur = if live {
                map.outline.clear();
                if !heads.is_empty() {
                    if map.reading {
                        let blocks = s.doc();
                        map.outline.heads = heads
                            .iter()
                            .enumerate()
                            .filter_map(|(i, h)| {
                                let k = blocks.blocks.partition_point(|b| b.lines.start < h.line);
                                (blocks.blocks.get(k).is_some_and(|b| b.lines.start == h.line)).then_some((k, row_of(i)))
                            })
                            .collect();
                    } else {
                        map.outline.heads = heads.iter().enumerate().map(|(i, h)| (h.line, row_of(i))).collect();
                    }
                    map.outline.first_row = if filtering { None } else { row_of(0) };
                    let cur = if map.writing && map.source_from_caret {
                        crate::reader::PageMap::head_row_line(&map.outline, line_col.map_or(0, |(l, _)| l))
                    } else {
                        map.head_row(&map.outline, s.reader.scroll.get())
                    };
                    map.outline.marked = cur;
                    cur
                } else {
                    None
                }
            } else {
                on_map.flatten()
            };
            let min_lv = rows.iter().map(|r| r.level).min().unwrap_or(1);
            let lead = if has_any_collapsible { 4.0 } else { 0.0 };
            let page_roles = Roles::new(p);
            let mut contents = lists::list(col().w_full().child_exit(rune::Transition::none()), "list");
            for (n, r) in rows.iter().enumerate() {
                let i = r.head_idx;
                let h = &heads[i];
                let on = cur == Some(n);
                let depth = r.level.saturating_sub(min_lv);
                let line = h.line;
                let text_ = if h.text.is_empty() { "Untitled".to_string() } else { h.text.clone() };
                let size = if depth == 0 { panel::BODY } else { panel::BODY_SMALL };
                // A heading cut short offers its whole text; one shown in full has no tooltip (C7).
                let mut name = text(text_.clone())
                    .font(panel::row_font(depth))
                    .color(panel::ink(&c, depth, on))
                    .truncate()
                    .shrink()
                    .min_w(0.0)
                    .help_when_truncated(text_.clone());
                let mut shade = panel::shade(format!("ol-{i}"), size, depth, lead, v.p, on).label(text_);
                if r.has_children && !filtering {
                    shade = shade.expanded(!r.collapsed);
                }
                // The current row is marked by its shade and its ink, nothing else (RD-47).
                if live {
                    let mark = crate::reader::Mark {
                        on: [panel::shade_fill(v.p, true), panel::ink(&c, depth, true)],
                        off: [panel::shade_fill(v.p, false), panel::ink(&c, depth, false)],
                        fill: Live::new(panel::shade_fill(v.p, on)),
                        ink: Live::new(panel::ink(&c, depth, on)),
                    };
                    shade = shade.live_fill(&mark.fill);
                    name = name.live_text_color(&mark.ink);
                    map.outline.marks.push(mark);
                }
                let row_key = r.key.clone();
                let can_collapse = r.has_children && !filtering;
                let collapsed = r.collapsed;
                let parent_key = r.parent_head_idx.map(|pi| format!("ol-{pi}"));
                let first_child_key = r.first_child_head_idx.map(|ci| format!("ol-{ci}"));
                let mut row_el = outline_row_btn(shade, v.p, on, line).on_key(move |s: &mut App, ev: &KeyEvent, tx| {
                    if crate::keys::esc_again(ev, tx) {
                        return true;
                    }
                    if ev.mods != Mods::default() {
                        return false;
                    }
                    match ev.key {
                        Key::Escape => s.outline_escape(tx),
                        Key::Left => {
                            if can_collapse && !collapsed {
                                s.set_outline_collapse(row_key.clone(), true);
                            } else if let Some(pk) = &parent_key {
                                tx.focus(pk.clone(), true);
                                tx.scroll_into_view(pk.clone());
                            }
                            true
                        }
                        Key::Right => {
                            if can_collapse && collapsed {
                                s.set_outline_collapse(row_key.clone(), false);
                            } else if let Some(ck) = &first_child_key {
                                tx.focus(ck.clone(), true);
                                tx.scroll_into_view(ck.clone());
                            }
                            true
                        }
                        _ => false,
                    }
                });
                if has_any_collapsible {
                    row_el = row_el.gap(space::PX_2);
                    if r.has_children {
                        let toggle_key = r.key.clone();
                        let tip = if r.collapsed { "Expand section" } else { "Collapse section" };
                        let chev = IconButton::disclosure(p, format!("outline-toggle-{i}"), !r.collapsed, tip)
                            .zone(Zone::Panel)
                            .scale(CHEVRON_SCALE)
                            .tint(c.faint, c.text)
                            .keeps_text_selection()
                            .on_press_pointer(move |s: &mut App, _| s.toggle_outline_collapse(toggle_key.clone()));
                        row_el = row_el.child(chev);
                    } else {
                        row_el = row_el.child(el().w(CHEVRON_W));
                    }
                }
                if let Some(&branch) = branch_by_line.get(&line) {
                    let bar_col = Roles::readable_on(super::map::branch_color(&page_roles, branch), p.side, 3.1);
                    if has_any_collapsible {
                        row_el = row_el.child(branch_bar(bar_col, 12.0).mr(space::PX_4));
                    } else {
                        row_el = row_el.gap(space::PX_8).child(branch_bar(bar_col, 12.0));
                    }
                }
                contents = contents.child(row_el.child(name));
            }
            contents
        });
        let empty = if shown.is_empty() {
            Some("No headings in this note.")
        } else if rows.is_empty() {
            Some("No matching headings.")
        } else {
            None
        };
        ("Contents", contents, empty, first_key, first_line)
    };

    let mut list = col()
        .key("outline-list")
        .w_full()
        .pt(panel::RING_ROOM)
        .pb(12.0)
        .child_exit(rune::Transition::none())
        .child(contents);
    if let Some(msg) = empty_msg {
        list = list.child(text(msg).font(styles::nav(panel::BODY_SMALL, false)).color(c.faint).pl(panel::TEXT_X));
    }
    list = list.child(section_header(p, "Linked from", false).pl(panel::TEXT_X).pt(panel::CAPTION_Y + 6.0).pb(panel::CAPTION_GAP));
    let (back, back_ver) = s.backlinks_cached();
    let links_version = {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (back_ver, pal_id, panel_font).hash(&mut h);
        h.finish()
    };
    let links = rune::memo("outline-links", links_version, || {
        let mut links = lists::list(col().w_full().gap(2.0), "list");
        for (i, bl) in back.iter().enumerate() {
            let path = bl.path.clone();
            links = links.child(backlink_row(
                v.p,
                &c,
                format!("bl-{i}"),
                format!("bl-count-{i}"),
                format!("backlink-snip:{}", bl.path.replace('/', "|")),
                &bl.path,
                bl.count,
                &bl.snippet,
                move |s: &mut App, tx| s.open_file(&path, None, tx),
            ));
        }
        links
    });
    list = list.child(links);
    if back.is_empty() {
        list = list.child(text("No notes link here yet.").font(styles::nav(panel::BODY_SMALL, false)).color(c.faint).pl(panel::TEXT_X));
    }
    let mut footers = vec![counts(v)];
    if let Some(f) = footer(v, line_col) {
        footers.push(f);
    }
    outline_shell(v, Some(outline_header(v, section_title, boarding, first_key, first_line)), list, footers)
}

/// Right `236 pt` inspector panel shown when the Attachments Gallery Tab is active (`P-ATT-02`):
/// - Section 1 (`LINKED FROM · N`): clickable note rows with 1-line surrounding Markdown excerpts;
///   clicking jumps straight to that note and scrolls to the image line.
/// - Section 2 (`DETAILS`): compact two-column mono key/value table (`Dimensions`, `Size`,
///   `Modified`, `Format`, `Path`, optional EXIF `Camera`/`Taken`), omitting empty keys.
/// - Footer: total visible item count and disk size (`N items · X MB`), matching the outline
///   footer style (`counts`) of Preview, Source, Map, and Board.
fn attachments_inspector(v: V) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::panel(p);
    let selected = s.attachments_selected_item();

    let body = if let Some(item) = selected {
        let linked_title = format!("Linked from · {}", item.backlinks.len());
        let mut links = lists::list(col().key("insp-linked-list").w_full().gap(space::PX_2), "list");
        for (i, bl) in item.backlinks.iter().enumerate() {
            let note_path = bl.note_path.clone();
            let line = bl.line;
            links = links.child(backlink_row(
                p,
                &c,
                format!("insp-bl-{i}"),
                format!("insp-bl-count-{i}"),
                format!("insp-bl-excerpt-{i}"),
                &bl.note_path,
                bl.count,
                &bl.excerpt,
                move |s: &mut App, tx| s.attachments_jump_to(&note_path, line, tx),
            ));
        }

        let mut list = col()
            .key("insp-body")
            .w_full()
            .pb(space::PX_12)
            .child_exit(rune::Transition::none())
            .child(
                section_header(p, &linked_title, false)
                    .key("insp-linked-header")
                    .pl(panel::TEXT_X)
                    .pt(space::PX_12)
                    .pb(panel::CAPTION_GAP),
            )
            .child(links);
        if item.backlinks.is_empty() {
            let empty_msg = match item.trash_refs {
                0 => "Not linked from any note.".to_string(),
                1 => "Referenced by a note in Trash.".to_string(),
                n => format!("Referenced by {n} notes in Trash."),
            };
            list = list.child(
                text(empty_msg)
                    .key("insp-linked-empty")
                    .font(styles::nav(panel::BODY_SMALL, false))
                    .color(c.faint)
                    .pl(panel::TEXT_X)
                    .pr(panel::RIGHT),
            );
        }

        let details = s.attachment_details(&item);
        let detail_rows = crate::attachments::attachment_detail_rows(&item, &details);
        let mono_style = styles::literal(styles::scale::SMALL).features(styles::MONO_CODE_TNUM);
        let mut table = col()
            .key("insp-details")
            .w_full()
            .px(panel::TEXT_X)
            .gap(space::PX_6);
        for (k, val) in detail_rows {
            let slug = k.to_ascii_lowercase();
            table = table.child(
                row()
                    .key(format!("insp-detail-{slug}"))
                    .w_full()
                    .gap(space::PX_8)
                    .center_y()
                    .child(text(k).font(mono_style).color(c.faint).w(72.0))
                    .child(
                        text(val.clone())
                            .key(format!("insp-val-{slug}"))
                            .font(mono_style)
                            .color(c.text)
                            .truncate()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .help_when_truncated(val),
                    ),
            );
        }

        list.child(
            section_header(p, "Details", false)
                .key("insp-details-header")
                .pl(panel::TEXT_X)
                .pt(panel::CAPTION_Y + 6.0)
                .pb(panel::CAPTION_GAP),
        )
        .child(table)
    } else {
        col()
            .key("insp-body")
            .w_full()
            .px(panel::TEXT_X)
            .pt(space::PX_16)
            .gap(space::PX_6)
            .child(section_header(p, "Inspector", false))
            .child(
                text("Select an attachment to inspect its backlinks and file details.")
                    .key("insp-empty")
                    .font(styles::nav(panel::BODY_SMALL, false))
                    .color(c.faint),
            )
    };

    let inv = s.attachments_inventory();
    let vis = crate::attachments::filter_and_sort(&inv.items, s.attachments.filter, s.attachments.sort);
    let vis_bytes: u64 = vis.iter().map(|i| i.size).sum();
    let summary = crate::attachments::format_summary(vis.len(), vis_bytes);
    let foot = row()
        .key("insp-footer")
        .h(super::tokens::size::FOOTER_H)
        .w_full()
        .px(PANEL_X)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], c.hairline)
        .border_layout()
        .child(
            label(
                summary,
                styles::nav(panel::BODY_SMALL, false).features(styles::INTER_FEATURES_TNUM),
                c.faint,
            )
            .key("att-summary"),
        );

    outline_shell(v, None, body, vec![foot])
}

/// The word count and reading time, left-aligned under the outline's list at the same inset as
/// the footer when it shows (WR-189). The writer's count (WR-188): front matter, code fences
/// and link targets left out. On the board, its tasks and how many are open instead.
fn counts(v: V) -> El {
    let p = v.p;
    let s = v.s;
    let c = Roles::panel(p);
    let doc = s.active_text();
    let style = styles::nav(panel::BODY_SMALL, false);
    let sel_range = if s.mode == Mode::Edit {
        s.wysiwym_caret_global()
            .map(|(a, f)| (a.min(f).min(doc.len()), a.max(f).min(doc.len())))
            .filter(|&(a, b)| a < b)
    } else if s.mode == Mode::Source {
        s.active
            .as_ref()
            .and_then(|a| s.edits.get(a))
            .map(|e| (e.anchor.min(e.focus).min(doc.len()), e.anchor.max(e.focus).min(doc.len())))
            .filter(|&(a, b)| a < b)
    } else {
        None
    };
    let r = row().key("counts").w_full().px(PANEL_X).center_y();
    let mut r = if s.mode == Mode::Board {
        let (t, model) = s.board_model();
        let (done, total) = model.stats(&t);
        r.child(label(format!("{} {}", group(total), if total == 1 { "task" } else { "tasks" }), style, c.faint).key("task-count"))
            .child(label("·", style, c.faint).mx(6.0))
            .child(label(format!("{} open", group(total - done)), style, c.faint).key("open-count"))
    } else {
        let count = s.word_count();
        let wc = count.words;
        let words = match sel_range {
            None => format!("{} {}", group(wc), if wc == 1 { "word" } else { "words" }),
            Some((a, b)) => format!("{} of {} words", group(crate::writer::count_words_range(doc, a, b)), group(wc)),
        };
        r.child(label(words, style, c.faint).key("word-count").help(format!("{} characters", group(count.chars))))
            .child(label("·", style, c.faint).mx(6.0))
            .child(label(format!("{} min read", count.minutes), style, c.faint).key("read-time"))
    };
    if matches!(s.mode, Mode::Source | Mode::Edit) {
        r = r.py(10.0);
    } else {
        // In preview there is no status footer beneath counts; match side-foot's 41 pt height
        // and top hairline so the left and right panels align across the window's foot.
        r = r.h(super::tokens::size::FOOTER_H).border_sides([1.0, 0.0, 0.0, 0.0], c.hairline).border_layout();
    }
    r
}

/// The writer's footer, one line of fixed height: the caret's line and column, or how many
/// characters are selected, and the link under the caret. None in preview.
fn footer(v: V, line_col: Option<(usize, usize)>) -> Option<El> {
    let p = v.p;
    let s = v.s;
    if !matches!(s.mode, Mode::Source | Mode::Edit) {
        return None;
    }
    let c = Roles::panel(p);
    let doc = s.active_text();
    let style = styles::nav(panel::BODY_SMALL, false);
    let (a, b, pos) = if s.mode == Mode::Edit {
        s.wysiwym_caret_global()
            .map_or((0, 0, 0), |(an, fo)| {
                let (an, fo) = (an.min(doc.len()), fo.min(doc.len()));
                (an.min(fo), an.max(fo), fo)
            })
    } else {
        let edit = s.active.as_ref().and_then(|a| s.edits.get(a));
        let (a, b) = edit.map_or((0, 0), |e| (e.anchor.min(e.focus).min(doc.len()), e.anchor.max(e.focus).min(doc.len())));
        let pos = edit.map_or(0, |e| e.focus.min(doc.len()));
        (a, b, pos)
    };
    let (line, ls) = line_col.unwrap_or_else(|| md::line_col(doc, pos));
    let at = if a == b {
        format!("Ln {}, Col {}", line + 1, doc[ls..pos].chars().count() + 1)
    } else {
        format!("{} selected", group(doc[a..b].chars().count()))
    };
    let mut r = row()
        .key("status")
        .h(super::tokens::size::FOOTER_H)
        .w_full()
        .gap(12.0)
        .px(PANEL_X)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], c.hairline)
        .border_layout()
        .clip_rounded(0.0)
        .child(label(at, style, c.faint).key("caret-pos"));
    match link_at_caret(doc, pos) {
        Some(CaretLink::Wiki(t)) => {
            let (name, frag) = crate::md::wiki_parts(&t);
            let label = if name.is_empty() {
                format!("{} to jump to “#{}”", mod_click(), frag.unwrap_or_default())
            } else if s.names.resolve(&name).is_some() {
                format!("{} to open “{t}”", mod_click())
            } else {
                format!("{} to create “{name}”", mod_click())
            };
            r = r.child(text(label).font(style).color(c.accent_text).truncate().shrink().min_w(0.0));
        }
        Some(CaretLink::Url(u)) => {
            r = r.child(text(format!("{} to open {u}", mod_click())).font(style).color(c.accent_text).truncate().shrink().min_w(0.0));
        }
        Some(CaretLink::Anchor(a)) => {
            r = r.child(text(format!("{} to jump to “#{a}”", mod_click())).font(style).color(c.accent_text).truncate().shrink().min_w(0.0));
        }
        None => {}
    }
    Some(r)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    use crate::app::{App, Drawer, Mode, OutlineKey, project_outline_rows};
    use crate::md;

    const DT: f64 = 1.0 / 60.0;

    #[test]
    fn outline_projection_handles_collapse_duplicates_and_filter() {
        let doc = "\
# Alpha
## Setup
### Details
## Usage
# Beta
## Details
";
        let heads = md::headings(doc);
        let empty = HashSet::new();
        let all = project_outline_rows(&heads, "", &empty);
        assert_eq!(all.len(), 6);
        assert!(all[0].has_children); // Alpha
        assert!(all[1].has_children); // Setup
        assert!(!all[2].has_children); // Details (H3)
        assert!(!all[3].has_children); // Usage
        assert!(all[4].has_children); // Beta
        assert!(!all[5].has_children); // Details (H2)
        assert_eq!(all[0].first_child_head_idx, Some(1));
        assert_eq!(all[1].parent_head_idx, Some(0));
        assert_eq!(all[2].parent_head_idx, Some(1));

        // Collapse Alpha: hides Setup, Details (H3), and Usage, keeping Beta and its child.
        let mut collapsed = HashSet::new();
        collapsed.insert(all[0].key.clone());
        let after_collapse = project_outline_rows(&heads, "", &collapsed);
        let names: Vec<&str> = after_collapse.iter().map(|r| heads[r.head_idx].text.as_str()).collect();
        assert_eq!(names, vec!["Alpha", "Beta", "Details"]);
        assert!(after_collapse[0].collapsed);
        assert_eq!(after_collapse[0].first_child_head_idx, None);

        // Live filter surfaces matching headings even inside collapsed groups without mutating collapse state.
        let filtered = project_outline_rows(&heads, "set", &collapsed);
        let fnames: Vec<&str> = filtered.iter().map(|r| heads[r.head_idx].text.as_str()).collect();
        assert_eq!(fnames, vec!["Setup"]);

        // Duplicate titles at the same level get distinct nth keys.
        let dup_doc = "# Same\n## A\n# Same\n## B\n";
        let dup_heads = md::headings(dup_doc);
        let dup_rows = project_outline_rows(&dup_heads, "", &empty);
        assert_eq!(dup_rows[0].key, OutlineKey { level: 1, text: "Same".into(), nth: 0 });
        assert_eq!(dup_rows[2].key, OutlineKey { level: 1, text: "Same".into(), nth: 1 });
        let mut only_first = HashSet::new();
        only_first.insert(dup_rows[0].key.clone());
        let dup_after = project_outline_rows(&dup_heads, "", &only_first);
        let dup_names: Vec<&str> = dup_after.iter().map(|r| dup_heads[r.head_idx].text.as_str()).collect();
        assert_eq!(dup_names, vec!["Same", "Same", "B"]);
    }

    #[test]
    fn outline_filter_collapse_per_tab_esc_and_board_columns() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-outline-pside02-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let vault = dir.join("vault");
        std::fs::create_dir_all(&vault).unwrap();

        let note_a = "\
# Overview

Intro paragraph.

## Setup

Setup body.

## Usage

Usage body.

# Architecture

Arch body.

## Storage

Storage body.
";
        let note_b = "\
# Second Note

Links back to [[Board]].

## Details

More info.
";
        let board_md = "\
---
kanban-plugin: board
---

# Sprint

Board intro.

## Todo

- [ ] First task
- [ ] Second task

## Doing

- [ ] Active task

## Done

- [x] Shipped task
";
        std::fs::write(vault.join("Alpha.md"), note_a).unwrap();
        std::fs::write(vault.join("Beta.md"), note_b).unwrap();
        std::fs::write(vault.join("Board.md"), board_md).unwrap();

        // SAFETY: serialized by scroll_tests::ENV lock.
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

        let vpath = vault.clone();
        rt.update(move |s, tx| {
            s.open_vault(vpath, tx);
            s.open_file("Alpha.md", None, tx);
            s.mode = Mode::Preview;
            s.persist.right_open = true;
            s.keys_to_note(tx);
        });
        for _ in 0..10 {
            rt.frame(DT);
        }

        let ol_keys = |rt: &Runtime<App>| -> Vec<String> {
            rt.elements()
                .into_iter()
                .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("ol-")))
                .filter_map(|e| e.key)
                .collect()
        };
        let focused = |rt: &Runtime<App>| -> Option<String> {
            rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
        };

        // 1. Outline filter starts collapsed behind ghost magnifier inline with CONTENTS; clicking
        //    `outline-filter-btn` expands the 28 pt filter input in-place to replace the header row.
        assert!(
            rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("outline-head")),
            "outline-head renders at rest"
        );
        assert!(
            rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("outline-filter-box")),
            "outline-filter-box starts collapsed"
        );
        assert_eq!(ol_keys(&rt), vec!["ol-0", "ol-1", "ol-2", "ol-3", "ol-4"]);

        let filter_btn = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("outline-filter-btn"))
            .expect("outline-filter-btn");
        let (fx, fy) = (filter_btn.rect[0] + filter_btn.rect[2] / 2.0, filter_btn.rect[1] + filter_btn.rect[3] / 2.0);
        rt.pointer_move(fx, fy);
        rt.pointer_down(fx, fy);
        rt.pointer_up(fx, fy);
        for _ in 0..6 {
            rt.frame(DT);
        }
        assert!(
            rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("outline-head")),
            "outline-head is replaced in-place when filter opens"
        );
        let filter_box = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("outline-filter-box"))
            .expect("outline-filter-box");
        assert!((filter_box.rect[3] - 28.0).abs() < 0.5, "filter input height is 28 pt: {:?}", filter_box.rect);
        assert_eq!(focused(&rt).as_deref(), Some("outline-filter"), "clicking filter button focuses outline-filter");

        // 2. Live heading filter narrows rows immediately, Esc clears query first, second Esc collapses
        //    the filter back to outline-head and returns focus to note.
        for ch in ["s", "t", "o", "r"] {
            rt.key(KeyEvent { key: Key::Text(ch.into()), mods: Mods::default() });
        }
        for _ in 0..4 {
            rt.frame(DT);
        }
        assert_eq!(ol_keys(&rt), vec!["ol-4"], "live filter shows only Storage");

        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        for _ in 0..4 {
            rt.frame(DT);
        }
        assert_eq!(focused(&rt).as_deref(), Some("outline-filter"), "first Esc clears filter and stays in input");
        assert_eq!(ol_keys(&rt), vec!["ol-0", "ol-1", "ol-2", "ol-3", "ol-4"], "clearing filter restores all rows");

        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        for _ in 0..4 {
            rt.frame(DT);
        }
        assert!(
            rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("outline-head")),
            "second Esc collapses filter back to outline-head"
        );
        assert!(
            rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("outline-filter-box")),
            "outline-filter-box is gone after second Esc"
        );
        assert!(
            matches!(focused(&rt).as_deref(), None | Some(crate::focus::NOTE)),
            "second Esc on empty filter returns focus to note, got {:?}",
            focused(&rt)
        );

        // Clicking outline-filter-clear on an empty open filter also collapses it cleanly.
        rt.update(|s, tx| s.open_outline_filter(tx));
        for _ in 0..4 {
            rt.frame(DT);
        }
        let clear_btn = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("outline-filter-clear"))
            .expect("outline-filter-clear");
        let (cx, cy) = (clear_btn.rect[0] + clear_btn.rect[2] / 2.0, clear_btn.rect[1] + clear_btn.rect[3] / 2.0);
        rt.pointer_move(cx, cy);
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        for _ in 0..4 {
            rt.frame(DT);
        }
        assert!(
            rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("outline-head")),
            "clear button on empty filter collapses back to outline-head"
        );

        // 3. Click 10 pt chevron `outline-toggle-0` to collapse Overview, hiding Setup & Usage.
        let toggle0 = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("outline-toggle-0"))
            .expect("outline-toggle-0 chevron");
        let (tx0, ty0) = (toggle0.rect[0] + toggle0.rect[2] / 2.0, toggle0.rect[1] + toggle0.rect[3] / 2.0);
        rt.pointer_move(tx0, ty0);
        rt.pointer_down(tx0, ty0);
        rt.pointer_up(tx0, ty0);
        for _ in 0..6 {
            rt.frame(DT);
        }
        assert_eq!(ol_keys(&rt), vec!["ol-0", "ol-3", "ol-4"], "collapsing Overview hides Setup & Usage");

        // 4. Keyboard Right expands Overview; Left collapses it again.
        rt.update(|_, tx| tx.focus("ol-0", true));
        for _ in 0..4 {
            rt.frame(DT);
        }
        rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
        for _ in 0..4 {
            rt.frame(DT);
        }
        assert_eq!(ol_keys(&rt), vec!["ol-0", "ol-1", "ol-2", "ol-3", "ol-4"], "Right expands collapsed heading");
        rt.key(KeyEvent { key: Key::Left, mods: Mods::default() });
        for _ in 0..4 {
            rt.frame(DT);
        }
        assert_eq!(ol_keys(&rt), vec!["ol-0", "ol-3", "ol-4"], "Left collapses expanded heading");

        // 5. Switch to Beta.md and back to Alpha.md: collapsed state is preserved per tab.
        rt.update(|s, tx| s.open_file("Beta.md", None, tx));
        for _ in 0..6 {
            rt.frame(DT);
        }
        assert_eq!(ol_keys(&rt), vec!["ol-0", "ol-1"], "Beta.md starts expanded");
        rt.update(|s, tx| s.open_file("Alpha.md", None, tx));
        for _ in 0..6 {
            rt.frame(DT);
        }
        assert_eq!(ol_keys(&rt), vec!["ol-0", "ol-3", "ol-4"], "Alpha.md preserved its collapsed heading across tab switch");

        // 6. Narrow Outline drawer: Esc clears filter first, second Esc closes drawer.
        rt.set_viewport((700.0, 800.0), 1.0);
        for _ in 0..4 {
            rt.frame(DT);
        }
        rt.update(|s, tx| s.open_layer(crate::layer::Layer::Drawer(Drawer::Outline), tx));
        for _ in 0..4 {
            rt.frame(DT);
        }
        rt.update(|s, tx| s.open_outline_filter(tx));
        for _ in 0..4 {
            rt.frame(DT);
        }
        rt.key(KeyEvent { key: Key::Text("a".into()), mods: Mods::default() });
        for _ in 0..4 {
            rt.frame(DT);
        }
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        for _ in 0..4 {
            rt.frame(DT);
        }
        assert!(rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("outline-over")), "first Esc keeps drawer open");
        assert_eq!(focused(&rt).as_deref(), Some("outline-filter"));
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        for _ in 0..4 {
            rt.frame(DT);
        }
        assert!(rt.elements().iter().all(|e| e.exiting || e.key.as_deref() != Some("outline-over")), "second Esc closes outline drawer");

        // 7. Board mode: Outline shows columns with card counts, folded indicator, backlinks, and click jump.
        rt.set_viewport((1280.0, 800.0), 1.0);
        let done_id = {
            let mut id = 0u64;
            rt.update(|s, tx| {
                s.open_file("Board.md", None, tx);
                s.mode = Mode::Board;
                let (t, model) = s.board_model();
                id = model.columns[2].key_id(&t);
            });
            for _ in 0..6 {
                rt.frame(DT);
            }
            id
        };
        rt.update(|s, tx| s.board_toggle_fold_column(done_id, tx));
        for _ in 0..6 {
            rt.frame(DT);
        }
        // Columns are Todo (ol-1, 2 cards), Doing (ol-2, 1 card), Done (ol-3, 1 card, Folded).
        assert_eq!(ol_keys(&rt), vec!["ol-1", "ol-2", "ol-3"], "Board outline lists columns only");
        let els = rt.elements();
        assert!(els.iter().any(|e| !e.exiting && e.key.as_deref() == Some("outline-count-1")), "Todo count pill");
        assert!(els.iter().any(|e| !e.exiting && e.key.as_deref() == Some("outline-count-2")), "Doing count pill");
        assert!(els.iter().any(|e| !e.exiting && e.key.as_deref() == Some("outline-folded-3")), "Done folded badge");
        assert!(els.iter().any(|e| !e.exiting && e.key.as_deref() == Some("bl-0")), "Linked from backlink accessible in Board mode");

        // Clicking Doing (`ol-2`) selects Doing's column header on the board.
        let doing_row = els.into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("ol-2")).expect("ol-2");
        let (dx, dy) = (doing_row.rect[0] + doing_row.rect[2] / 2.0, doing_row.rect[1] + doing_row.rect[3] / 2.0);
        rt.pointer_move(dx, dy);
        rt.pointer_down(dx, dy);
        rt.pointer_up(dx, dy);
        for _ in 0..6 {
            rt.frame(DT);
        }
        let mut selected_doing = false;
        rt.update_if(|s, _| {
            let (t, model) = s.board_model();
            selected_doing = s.board_selected() == Some(model.columns[1].key_id(&t));
            false
        });
        assert!(selected_doing, "clicking Board outline column selects that column header");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
