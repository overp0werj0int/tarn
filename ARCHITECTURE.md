# How Tarn is built

This file explains the design of Tarn: the parts, how they talk to each other, and why they
are built this way. It is for people and coding agents who change the code. For what the app
does, see [`README.md`](README.md). For the sync format, see [`SYNC.md`](SYNC.md).

Names of files and functions are given so you can search for them. Line numbers are left out,
because they change.

## The whole repository

Tarn is a native desktop app that edits a folder of plain `.md` files.

| Folder | What it holds |
| --- | --- |
| `Cargo.toml`, `.cargo/config.toml` | Cargo workspace (`crates/tarn-core` + `desktop`), shared profiles (`dev`, `fast`, `release`, `dist`), Rune `[patch.crates-io]`, and `target-dir = "desktop/target"` so `./dev`, `tests/probe.py`, `tests/cases.py`, `tests/component_fsm.py`, `tools/agent-eval/check.py`, and release packaging all share `desktop/target/`. |
| `crates/tarn-core/` | UI-free core Rust library (`front_matter`, `md`, `blocks`, `format`, `writer`, `map`, `map_geom`, `map_fold`, `board`, `lock`, `disk_sync`, pure `vault` helpers, and pure `sync` engine/store/sign/crypto) with zero `rune`/`winit`/`wgpu` dependencies, enabling CLI reuse and future UniFFI bindings (`P-ENG-08`). |
| `desktop/` | The desktop app, in Rust, on the [Rune](https://github.com/anomalyco/rune) GPU UI framework, re-exporting `tarn-core` modules and adding Rune adapters, `App` controllers, and `ui/`. |
| `design/` | `design/system/` is the desktop design-system reference (tokens, components, issues); `Tarn.dc.html` is the historical browser prototype the app was first ported from. |
| `site/` | The website, static files for GitHub Pages. |
| `assets/` | Brand marks and fonts. |
| `skills/` | Agent skills, including `skills/tarn/SKILL.md` for using Tarn's CLI and MCP tools. |
| `tools/` | Verification scripts, including `tools/agent-eval/check.py` for end-to-end CLI and MCP checks. |
| `SYNC.md` | The sync format and the locked-note format. |

The file and wire contracts are:

- The notes folder itself. Each note is a `.md` file, and any other app can open it.
- `SYNC.md`: the remote layout, the manifest, the encryption, the merge rules and the test
  values.
- The locked-note file format, also in `SYNC.md`.

## The desktop app

### State and view

The desktop app uses one state struct and a view function, in the style of the Elm
architecture.

- `App` in `desktop/src/app.rs` holds all state: the open folder, the open notes (`tabs` + `tab_bar` in `desktop/src/tabs.rs`, rendered by `desktop/src/ui/tabs.rs` as one active `176 × 24 pt` borderless hover-extending pill tab plus a `24 pt` borderless folder-coloured rail pill opening the folder-grouped hidden-tabs dropdown `MenuOf::OpenTabs` with sidebar-style curved branching, a Close Hidden Tabs `×`, and a real Canvas-card scaled hover preview in Folder and Zen modes, and on the Open shelf in Note mode), editors, settings,
  dialogs and sync status. The actions that change state are methods on `App`.
- `ui::view` in `desktop/src/ui/mod.rs` turns `&App` into a Rune element tree. It runs again
  for every frame. The builders in `desktop/src/ui/` only read state. They get it wrapped in
  `V`, which also carries the palette and the window size.
- A button or a key does not change the UI directly. It runs a closure such as
  `.on_press(|s: &mut App| ...)`, which changes `App`. The next frame draws the result.
- `keys::on_key` in `desktop/src/keys.rs` handles window shortcuts. It only gets keys that
  the focused control does not use. In preview nothing has focus at first, so the reader's
  single keys (Space, `j`) reach it. When the note takes the keyboard back
  (`App::keys_to_note`), the reader's anchor (`ui::focus::note_anchor`) takes focus and
  hands every key on, and Tab goes on from the note into its links. That happens as the
  switch to preview takes the editor away, and when a link or a picked file opens a note
  there. A click on a section label, a sidebar button or a sidebar row does not take the
  keyboard from the note. A focused stop in a side pane owns the keyboard (see Focus).
- The side panels' lists (`ui::lists`) are Rune focus groups, built by one helper: the file
  tree, the Open list, the `PINNED · N` list (`pinned-notes`), the search results, and the outline's headings and backlinks. Each is one Tab stop. The arrows move, Enter does what a click does, and a row
  that shows a note then gives the keyboard to the note (`App::keys_to_note`), closing the
  drawer it is in, even when that note was open already. A search result opens in the
  current mode (`App::open_result`): a text result in the writer puts the caret at the
  match's start with nothing selected, as find leaves it; in preview it opens the reader's
  find on the query, which marks and centres the match. The tree adds
  Left and Right for folders. Esc gives the keyboard back to the note.

```mermaid
flowchart LR
  App["App (app.rs)<br/>all state"] -->|"&App"| View["ui::view<br/>ui/*.rs"]
  View --> Tree["element tree<br/>(Rune draws it)"]
  Tree -->|"closure on &mut App"| App
```

The vault window shell (`ui::ShellFrame` in `desktop/src/ui/mod.rs`) arranges `[sidebar?] [main] [outline?]` across one horizontal `frame`. Whenever at least one docked sidebar is open outside Zen mode, the outer window uses one seamless `p.side` background behind both full-height sidebars (with no sidebar divider borders), and frames `main` `tokens::size::MAIN_TOP` (`8 pt`) below the top edge with `tokens::radius::DIALOG` (`12 pt`) rounded top corners beside each visible sidebar and a `0.5 pt` (`tokens::border::HAIRLINE`) `Roles::panel(p).hairline` border. The 40 pt title bar (`ui::titlebar`) sits inside `main` on `p.bg` rather than spanning over the right outline, while `left-zone`, `side-head`, `titlebar`, and the docked outline filter bar align on one `bar_top..bar_bottom` horizontal band. When both docked sidebars close or Zen mode is active, `main` returns to full-bleed edge-to-edge `p.bg`.

The document viewport (`doc-view`) wraps the active note's page inside a clipped `tab-stage`
whose single keyed child (`tab-page:{tab_gen}`) slides horizontally from the trailing or leading
edge on a critically damped 180 ms ease-out spring (`ui::tab_transition`) whenever the active
tab changes (`App::tab_gen`, `App::tab_slide`), keeping incoming content at full opacity and
placing new Map tabs synchronously (`App::place_due`) so tab switches never flash a blank screen
or double-expose text. In-tab mode switches (`Source`, `Edit`, `Preview`, `Map`, `Board`) keep the same `tab-page` key and play the `WR-109` 160 ms fade (`ui::swap`). In the title bar, display mode and contextual layout selection live in one `24 pt` split pill (`mode-layout-pill`): when the active mode has layout variants (`Preview`, `Map`, `Board`, unlocked), its left half (`mode-menu-btn`, showing the accented mode icon and mode name) and right half (`layout-menu-btn`, separated by `mode-pill-sep`, showing the muted layout name and rotating disclosure chevron) are independently clickable; in `Source`/`Edit` or on locked notes, it collapses to a single `Button::pill` (`mode-menu-btn`). Clicking `mode-menu-btn` opens only the mode menu (`Layer::Layouts(LayoutsPane::Mode)`, left-aligned under the pill; picking any mode switches and closes it immediately), while clicking `layout-menu-btn` (or pressing `L` in Preview, Map, or Board) opens only the contextual 4:3 tonal layout grid (`Layer::Layouts(LayoutsPane::Layout)`, right-aligned under the pill; Canvas file cards continue to open both stacked together via `LayoutsPane::Both`). Clicking the opposite half of the split pill while one popover is open swaps directly between them. The `Show shortcuts` (`help`) button lives in the bottom-right corner of the right sidebar footer (`outline_footer_bar` in `ui/outline.rs`), aligned vertically with `side-foot` and horizontally with `outline-filter-btn`.

Edit mode (`Mode::Edit`, named `edit` in `state.json`, `Ctrl+Shift+E` / `KEY-261`, display mode dropdown `mode-edit` item) is a Typora-style live WYSIWYM editor (`wysiwym.rs` and `ui/wysiwym.rs`). Non-active Markdown blocks render through the real Preview renderer (`ui::preview::Cx::wysiwym`) with all raw syntax concealed (headings, inline formatting, clickable task checkboxes, syntax-highlighted code blocks, tables, quotes, callouts, images, horizontal rules, and Mermaid diagrams), while the single active block renders in-place as a prose-styled live `text_input` (`"editor"`, using `PROSE_FONTS`, `LineHeightMode::Absolute`, Preview-matched block fonts/weights/line heights via `wysiwym_base_style` and `wysiwym_block_styling`, hanging syntax marks, a quiet left gutter rail, and an inline companion preview/placeholder via `Cx::wysiwym_image_companion` for image/gallery blocks so entering or leaving a block causes zero vertical layout shift; a quote's, alert's, code block's or table's frame, insets and line heights come from `Cx::edit_frame`, built from the same parts that draw the block, `Look::as_source` keeps soft breaks in the drawn blocks, `seat_tag` sets the field's `#tag`s as wide as the drawn `TagBadge`s, and the page takes `El::instant_changes`, WR-230). Keystrokes write through immediately to the vault for live autosave, word count, Outline sync, Find & Replace, and autocomplete, while consolidating into `App.edits[rel]`'s shared `TextEdit` undo history as one `undo_group` step on block transitions and mode switches so `Ctrl+Z` / `Ctrl+Y` stay byte-exact across blocks and modes. Clicking any rendered block activates it in place, `Up`/`Down`/`Left`/`Right` and `Backspace` at block boundaries flow seamlessly across blocks, `Enter` splits headings/paragraphs cleanly, pressing `Esc` returns to the mode displayed before entering `Mode::Edit` (`WysiwymState::return_mode`), and pressing `Esc` in `Mode::Source` returns to the display mode active before entering Source (`WriterState::source_return_mode`, preserving its front-matter layout such as Board Lens or Map Down), and toggling `Paragraph focus` dims inactive blocks like Typora Focus Mode.

A table is the one block that stays drawn while it is active (`table_edit.rs`, WR-231). Its `ActiveBlock` has a `cell`, and the field holds that cell's text alone, seated in the grid by `ui::preview::table::editable`. `ActiveBlock::sync_cell` writes the field back through `writer::TableText`, which parses a GFM table, changes its cells, rows and columns, and writes it with the pipes lined up. `App::table_op` is every change to the rows or columns, for the handles, their menus (`MenuOf::TableRow`, `MenuOf::TableColumn`), the chords and the palette, and each is one splice of the note. Source mode's Tab and Enter in a table use `TableText` too.

Map mode is the third value of `App::mode`, beside Source and Preview. A note's front matter
says how its map grows (`markmap: layout`, `map::Layout`: both sides, right, left, down or up,
MAP-079). One layout pass serves all five: `map_layout::layout` runs the tidy tree in a frame
of its own, one axis along the branches and one across them, and `to_world` turns that into
the layout's world with the root's box at the origin. Both stacks the root's first children on
its right and the rest on its left (`both_split`, balanced by leaves in the whole tree, so a
fold moves no branch across). `map_layout::sides` says which root branches grow which way,
and a tab's folds (`map_fold::Folds`) fold a side of that root at a time. Its canvas
(`ui::map::canvas`) holds one world element that draws the camera from two live values per
tab, a pan and a zoom (`MapView::live_pan`, `live_zoom`), plus a quiet bottom-right zoom HUD
(`map-zoom-hud`, styled with `ui::components::toolbar_surface` and revealed on hover in zen mode). The view builds only the nodes,
links and fold controls (a ring beside an expanded node's growing side that its tapered branches
leave from, `Place::ring`, with its `−` on hover; a `+N` badge in its place when folded) that meet the
tab's mount (`App::map_mounted`, `App::map_region`): a world rectangle kept while it still holds
the canvas and 160 points around it, and made again 640 points past the canvas when a pan leaves
it (only the 160 points after a zoom, so a zoom out never mounts hundreds of nodes). A pan or
zoom sets the live values, and runs the view only when that mount, the compact card-chip threshold (`COMPACT_CHIP_ZOOM` `0.65`), or the zoom's power of two changes
(`App::map_move`, `Tx::live_only`). Each node's inner body is a translation-invariant
`rune::memo`, so a view that does run builds again only the nodes whose label, fold or
selection changed. The tree, node sizes and layout
are cached per text, folds and fonts. The selected node is framed by Tarn's unified Fey/Linear accent selection (`Highlight::spatial`: no fill, so nothing behind the node is tinted;
a zoom-compensated accent border, `2 pt` while the map has the keyboard and a softer `1.5 pt` while it does not, + optional inner accent edge
glow in `map-selection` over the frame when `Settings::outline_blur` is on (off by default for crisp outlines), with zero zoom jump or drop shadow). Between `links` (including vertical curly brackets `map-brace:<tail>`) and `nodes`, an inert opaque `c.bg` mask (`map-sel-mask:<id>` with `Transition::none()` so it mounts in place on the selected node instead of gliding across curved branches, and `map-multi-sel-mask:<id>` for multi-selected nodes) covers each selected node's frame so branch underlines and vertical brackets stay cleanly masked while `fold` rings paint above the frame. The layout keeps every
gap between nodes wider than the selection frame's reach (`map_layout::GLASS_PAD`), so a node's
selection never covers its neighbour. A branch is drawn
as short strokes, shorter where it bends, each widening from the taper's width where it starts
to its width where it ends (`ui::map::tapered_with_tail`, a triangulated ribbon via `Shape::triangles`), and the node's underline
is the branch's last stroke. The root has no line. Where the map grows down or up a node has a
curly bracket in the underline's place (`ui::map::brace`, in the room `Place::line_room` gives
it), and its branch lands on the bracket's point. Rune cuts strokes that continue one another
on their joint's bisector, so the edges stay smooth at any zoom and the curve runs into the
underline with no seam, where a filled outline cut into thin triangles drew them stepped and a
snapped underline sat a pixel off the curve.

A node draws what the reader would. `map::Node::body` says what that is: plain text, a
paragraph's or heading's inline runs, which the reader's `Rich` draws, or a block shown as a
card. `ui/map/card.rs` builds the cards (code, diff, table, quote, alert, HTML, image and
gallery) from the reader's own builders in `ui::preview`, and adds what only the map has:
the caps on lines and rows with a fade and a "+N more" label, and no scrolling inside a card. The layout must know each node's size before Rune
lays anything out, since it also runs from handlers between frames, so each card is measured
by the code that builds it (`ui::MapSizer`). Sizes are cached by `Node::src`, a hash of what
the node draws, with its tier, the body size and the wrap width, and for an image or a
gallery the images epoch, so a card takes its picture's size once it loads. A picture comes through `Cx::pic`, which says whether it is ready, loading or missing. Cards and rich labels stay visual at every zoom level (no placeholder/LOD swap).

**Zoom-out LOD note (revisit if performance bottlenecks emerge):** Visual zoom-out LOD placeholder swaps were intentionally removed across **all modes** — Canvas (previously `LOD_ZOOM = 0.35` replacing file/image/text cards with title-only boxes in `ui/canvas.rs`) and Map (previously `LITE_ZOOM = 0.35` `card::lite` boxes, `NO_HOVER_ZOOM = 0.25`, and `PLAIN_LABEL_ZOOM = 0.20` flat labels + `links_batch` in `ui/map.rs`). Viewport culling (`canvas.cull_bounds` and `App::map_mounted` / `OVERSCAN`) and per-node `rune::memo` remain active. If very large canvases (dozens of simultaneous live note cards visible at low zoom) or 2,000+ node zoomed-out maps ever regress frame times, re-evaluate selective LOD only on heavy live subtrees (or high visible card count) rather than replacing images/text with solid placeholder boxes. On Canvas, stepping into an illegible card (`base_px * zoom < STEP_IN_LEGIBLE_PX`, `10.5 pt`) automatically glides in to normal readable text size and restores the previous camera on exit (`CanvasState::step_in_return_cam`), matching Map's `EDIT_ZOOM_MIN` / `edit_return_cam`.

The map writes the note the way the edit sheet does. Each gesture is a function in `map.rs`
from the note's text, its tree and the gesture to a `Splice`: some whole lines replaced by
others, and the line to select after. Rename, add, delete, type conversion (`map::convert_kind`) and the task toggle are these
functions, and a guard parses the result again so a deletion or an insertion never turns a
neighbour into something else (a paragraph into a setext heading, say). `App::map_apply`
applies the splice as one undo step on the note's `TextEdit` (`App::splice_note`), so
Ctrl+Z in any mode takes it back, and the folds and the selection follow their nodes into the
new tree (`map::follow`). A new node is named in the inline field before anything is written:
the map shows a preview text holding it (`Inline::preview`), and the note gets it on the first
commit. Its kind (`map::NewKind`) starts as its place's default (`map::default_kind`), and a
toolbar over the field picks another of the kinds the place takes (`map::kinds`): the pick
rewrites the preview (`App::map_pick_kind`), so the node changes kind before anything is written. The inline field is a text field over the node (`map_app::FIELD`) with spellcheck, edit context menu, and the shared inline autocomplete popover (`ui::editor::ac_popover_for`, `writer::ac_trigger`), with its own keys
in `Ctx::MapEdit` (`Tab` accepts an open completion or advances through link/tag/URL slots inside a token before committing, and `Esc` dismisses the popover first without cancelling the field). While it is open its node takes the field's size in the layout
(`App::map_laid`), and an existing node never less than its own, so the neighbours move
clear as the text grows. A sheet saved in Map mode goes through `App::map_replace`, so the map keeps
its place. Content blocks, Map cards, and Board cards/columns omit floating hover mini-bars in favour of right-click context menus (`MenuOf::Block`, `MenuOf::Node`, `MenuOf::BoardCard`, `MenuOf::BoardColumn`), while Map's new-node kind bar (`map-kinds`), `map-zoom-hud`, selection-anchored `sel-minibar`, and modal `MiniCard` window headers (Edit Sheet, Card Mini Window, Help, Lightbox, Expanded Table, Expanded Mermaid) use `ui::components::mini_bar` (28 pt tall with 24 × 24 icon buttons and 12 pt glyphs). `map_paste_key` reads the live OS clipboard first before falling back to `last_copied`. Zoom HUD buttons (`zoom-out`, `zoom-reset`, `zoom-in`, `zoom-fit`), `map-props`, and fold pills (`map-pill:*`, `map-fold:*`) are keyboard-focusable stops with focus rings.

A move, by a drop or by Alt and the arrows, is `map::move_to`, one more of these functions.
`map::zone` says which moves the rules allow, and the drop zones under a drag show only those
(`map_drag.rs`). A move's splice also says where each old line went (`Splice::moved`), since
its lines leave one place and land in another, so `map::follow` finds a moved node and its
folds. After a fold, an edit or a move the nodes glide to their new places (`map_motion.rs`):
`App::map_relayout` pairs each node of the new tree with where the last frame drew it, and
`App::map_drawn`, which the view and `App::map_mounted` read, blends the two layouts for 180
ms, a frame at a time from `App::poll`. While it runs, the world element turns off Rune's own
layout motion inside it (`El::instant_changes`), which pairs elements by key: a node's key is
its source line, which a move changes. The rest of the window keeps its motion, so a toast
or the edit sheet still fades.

The title bar's split mode | layout pill (`mode-menu-btn` left, `layout-menu-btn` right), key `L`, and palette commands open `Layer::Layouts(LayoutsPane)` (`ui/layouts.rs`), a light layer with no scrim anchored directly below the pill (the pill reports its laid-out left, right, and bottom edges into `App::mode_button_left`, `App::layout_button_right`, and `App::layout_button_bottom`; `LayoutsPane::Mode` left-aligns the mode menu under `mode-menu-btn`, `LayoutsPane::Layout` right-aligns the layout tile grid under `layout-menu-btn`, and Canvas card mode reuses `LayoutsPane::Both` stacked beside the selected card). `LayoutsPane::Mode` renders compact radio mode rows via `components::menu_rows` (`mode-menu`, `MenuCheck::Active` with raised fill and accented icon, no duplicate trailing checkmark), switching and closing immediately on pick; `LayoutsPane::Layout` renders a 2-column (Preview/Board) or 3-column (Map) grid of 4:3 `tonal_choice_card` tiles (`120 × 90 pt`), each placing its `Keycap::active` digit badge at top-left with the layout name centered on the same top row above a centered `96 × 50 pt` vector schematic in a `focus_group` so arrows move focus and only Enter, Space, a click, or a digit `1..=N` writes the note and closes the popover. In Preview mode the picker offers `Default` and `Typeset` (`front_matter::PreviewLayout`, inspired by Kenneth Reitz's Onyx and LaTeX article typography: bundled GUST `Latin Modern Roman` / `Latin Modern Roman Caps` / `Latin Modern Mono` with optical old-style numerals in body prose and lining tabular numerals in headings/tables, smart punctuation + TeX non-breaking ties via `front_matter::typeset_prose_with_prev` with `U+00A0` advance compensation, half-baseline vertical rhythm via `page::typeset_gaps`, dead-centered `66 ch` measure without footnotes and balanced spread centering with collision-free Tufte right-margin `sidenote:N` / unnumbered `{-}` `\marginnote` cards falling back to LaTeX `8 em` `\footnoterule` bottom footnotes on narrow viewports, centered title + byline + italic epigraph with right-aligned small-caps attribution, Tufte `\newthought` opening small-caps lead-in, optical small-caps acronyms, numbered `Figure N.` captions, `amsthm` hairline callouts, unboxed `\texttt` inline code, sharp hairline-ruled code listings, asterism `∗ ∗ ∗` dividers, and centered LaTeX booktabs tables), each with a vector preview (`ui/preview::layout_schematic`), and picking calls `App::preview_set_layout` (`front_matter::preview_layout_rewrite` writing or clearing `preview-layout` as one undo step). In Map mode each tile draws `ui/map/layouts.rs::schematic`, the real `map_layout::layout` on a fixed sample tree through `map::build`, with the map's own branch curves (`tapered_on`, along `Laid::ringless_branch`), memoised on the layout and the palette's address, and picking calls `App::map_set_layout` (`map::layout_splice` under `markmap:`, `Reveal::Keep`, camera glide). In Board mode the picker offers `Columns` (A1 Hairline default), `Dense` (A4), `Strips` (B3), and `Lens` (B4) (`board::Layout`), each with a memoised vector preview (`ui/board::layout_schematic`), and picking calls `App::board_set_layout` (`board::layout_splice` writing or clearing `kanban-layout` in front matter as one undo step). Kanban columns can also be designated as the completed column via the column right-click menu (`menu-board-col-done` -> `App::board_set_done_column` -> `board::done_column_splice` writing `kanban-done` in front matter) or a `#done` tag on the column heading; completing a top-level task (`x` / checkbox click) toggles and moves it to the designated completed column in one undo step (`board::toggle_and_move_tasks`). `preview-layout`, `layout`, `kanban-layout`, and `kanban-done` are read by the desktop only (`SYNC.md`).

Map mode also supports branch isolation (`MapView::branch_only`, `Ctrl+;` / `KEY-262`, right-click `Show branch only` / `Show full map`, or Command Palette): `map_layout::layout_branch` lays out only the isolated subtree at the origin while preserving its growth direction, and `ui::map` mounts a circular opposite-side `IconButton` (`map-branch-back` at `Place::branch_back_box`) that returns to the full map and reveals cleanly when focused on or hovering the isolated branch.

Images go into the map as they go into the editor (`images.rs`): picked with Ctrl+Shift+I,
dropped or pasted, copied into `Attachments/`, then linked. On the map the link is a new node
at the selection (`App::map_insert_images`, `map::add_block`), and several images make one
gallery node. The lightbox (`Layer::Lightbox`, `ui/map/lightbox.rs`) shows one image large.

A link in a node's label is followed as in the reader (`preview::on_link`). The link takes the
press, so the node is not selected and no drag starts. On the map an anchor goes to a node
(`App::go_anchor`, `App::map_go_line`): the node is selected, the folds above it open and the
camera centres it. Every footnote's anchor names the one footnotes block, so the map finds the
footnote by its own lines. A footnote's node starts with its number, a link to its first
citation, as the page's footnotes do. A wiki link opens its note on the map and goes to its `#Heading` the
same way. Ctrl+Enter follows the selected node's first link (`App::map_follow_link`). A tab
shown on the map for the first time gets its first camera once the canvas has a size
(`App::place_due`). The canvas reports its size only when it changes, so a note opened while
the map shows is placed from `App::poll`. A map that does not fit at 70% first folds its
tasks' blocks and subtask lists (`Tree::detail_folds`, `App::fold_to_fit`) and opens fitted if
that is enough. Those folds live only in the tab's `MapView`, as every map fold does, so the
note is not written.

The rest of the window works on the map as it does on the page. Find (`map_find.rs`) matches
the find bar's query in each node's label and in a card's pieces, folded branches included,
and a step selects the match's node, opens the folds above it and glides it to the middle of
the canvas clear of the bar (`App::map_go_node`). A search result opened on the map seeds Find
the same way. The outline's and the shelf's current entry is the heading the selected node
sits under, and a click on an entry, or any other `App::jump`, goes to that heading's node
(`App::map_go_line`). When the note changes on disk or by sync, `App::map_reloaded` carries
the folds and the selection to the new tree by `NodeId` (`MapView::follow`); a selected node
the change removed gives way to the nearest node at or above its line. An open inline field
keeps its text then, and its commit is refused with a notice while the note under it has
changed, so a stale field never writes over another app's text. Each tab keeps its own
`MapView`. Preview folds the same headings from its folds (`App::page_folds`): a folded
heading's blocks are empty rows, its hover `#` (matched to the heading's font size) clicks to fold when foldable without a separate gutter circle, and its `+N` badge in the margin unfolds it on both
surfaces (`App::toggle_page_fold`); a jump to a hidden block opens the folds above it first
(`App::unfold_to_block`). In Note mode each note is a vault of its own, so `App::park` takes the note's view
with it (`Parked::map`) and `App::open_note` puts it back. Opening a folder drops every view
(`App::map_new_notes`). Both first settle the inline field (`App::map_settle`), writing what
it holds if its note is unchanged.

A fold ring's and a task box's press target aims for 24 screen points at any zoom (`24 / 2^b` world
points, where `b` is the zoom's power of two, `map_app::hit_bucket`), clamped to the node's own
vertical clearance (`Laid::clear`) and clear of its label text so zoomed-out rows and short headings
never steal each other's clicks. The map draws with the page's colours with three changes: `map_look`
lifts dim to `Roles::readable_dim`, so a done task, a quote or a caption reads at 4.5:1 on the
canvas and on cards; a diff card lifts its line inks to 4.5:1 on their washes; and the
branches, the selection and the drop marks keep 3.1:1 against the page (`ui::map::GRAPHIC`),
which leaves 3:1 after the rounding to 8-bit colour. The
`contrast:` reading of `tests/probe.py` measures both, and the cases in
`tests/cases/map/contrast/` take it on every built-in theme, a picked accent and the Omarchy
themes in `tests/fixtures/omarchy-themes/`.

Board mode (`Mode::Board`, named `board` in `state.json`, decision 0015) is the fourth mode,
gated to unlocked notes whose front matter declares `kanban-plugin` (`board::is_kanban_text`,
reading `front_matter::raw` directly without parsing the full note body). Regular notes hide the
Board button/command and fall back out of Board mode; kanban notes with no explicit per-note mode
override (`Session::note_modes`) enter Board mode automatically. `k` (`reader.mode-board`,
`map.mode-board`, `board.mode-board`) switches one-directionally to Board on a kanban note,
matching one-directional `p` (Preview) and `m` (Map); `Ctrl+Shift+K` (`app.mode-board`) is unbound,
and leaving Board for Map goes through `App::enter_map`. `board.rs` is a pure view
of Map mode's `map::Tree` (cached as `Rc<Board>` per `Rc<map::Tree>` on `BoardState`): root headings
become columns and only task items (`- [ ]` / `- [x]`) become cards (`Card`), with direct child
tasks nested recursively as `Card::subtasks` (default folded per note in `BoardState::expanded`,
following `NodeId` via `map::follow`). Cards with subtasks show a folding handle (`board-fold:{id}`)
and colored `ui::components::progress_dot` dots (solid when done, outlined when incomplete,
upgrading past 5 subtasks to tabular `done of total` + a compact `72 × 2 pt`
`ui::components::segmented_progress_rail` on the card and in the Card Mini-Editor footer) and
unfold as a checklist inside the card: one `24 pt` row per subtask (`ui::board::column`'s
`subtask_row_el`), with a checkbox, nested subtasks indented under their row; a row is its
subtask's card for selection, keys, drag and the menu, keyed by the same `NodeId`. `board::card_face` gives what a
card draws: a title (the task's first source line), a body, the first image (drawn as a `3:1`
strip from the preview's image cache, `Images::file`), the footer tags and one
`board::CardMark` per rich attachment kind under the task (table, code, quote, alert, or link; plain Markdown body details show no document icon). Clicking a card or double-clicking a column header (open or folded) opens the Card/Column
Mini Window inside `Layer::Sheet` (`Sheet::card: Some(CardView)`), rendering content under the task
or column node via `ui::preview::render_blocks_ui` (`blocks::item_content_blocks`, Inter Variable) with a hover/focus-revealed header
`Edit` button that swaps into the shared Edit Sheet editor (its Edit view, SHEET-051) and returns to Preview mode on save. Its
header holds the task's live properties (`BRD-027`): a column pill opening `MenuOf::BoardMove` (on
the map, `MenuOf::MapMove`), the status toggle, and tag chips with a button into the Tag Picker.
Every change goes through `App::map_apply_splice`, whose `App::sheet_follow` keeps an open card
window in Preview on its node and the note's new text, so the window shows the change.
Board mode rewrites no Markdown on its own: every card, subtask row, or column move maps a board `Slot`
(`SlotParent::{Column, Card}`) to a `map::Add`, checks `map::zone` (`board::slot_add`,
`board::nearest_allowed`, `board::column_add`), and applies `map::move_to` through
`App::board_apply` (which calls `App::map_apply_splice` and reconciles Board state while keeping
`map_app.rs` free of Board dependencies) as one shared undo step. The Board top bar's `+ Column`
`IconButton` (`board-add-column`, or Command Palette `Add board column`) appends an inline column
draft (`board-new-col`, `26 pt` title field `board-new-col-input` inside a `32 pt` header) on the
right and glides it smoothly into view; `Enter` commits `## <Title>` via `board::new_column_splice`
and `App::board_apply` in one undo step and selects the new column, while `Esc` or an empty commit
cancels untouched. A board with no columns shows an `EmptyState` whose `Add a column` button
(`board-empty-add`, or `c`) starts the same draft, and committing a board's first column opens the
card composer in it. Cards are added the same way (`BRD-032`): `c`, a column's `+` and an empty
column's `New task` slot open `BoardState::composer`, a card-shaped field (`board-composer-input`)
at the end of the column. `Enter` writes `- [ ] <title>` via `board::new_task_splice` and
`App::board_apply` and keeps the composer open for the next card, `Shift+Enter` adds the card and
opens it in the card editor, and `Esc` closes it with nothing written. Its `#tag` completion is the
editor's (`writer::AcTarget::BoardComposer`). `App::board_clear_drafts` drops both drafts when a
layer opens or the board changes under them. Selection is the tab's
`MapView::selected`, so switching between Map and Board keeps the node; `doc-main` keeps one stable
`focus::NOTE` anchor across selection moves and drags (while links inside board cards stay clickable
and followable via `Ctrl+Enter` without taking keyboard focus), and the selected card, subtask row, or
column header renders through the unified `Highlight::spatial` overlay
(`ui::components::highlight`), tracking vertical column scroll live via `Live` offset/opacity
with zero view commits. `ui/board/` (`mod`, `tags`, `header`, `swimlanes`, `drag`, `column`, `dense`, `strips`, `lens`) renders all four Board layouts, using `desktop/src/ui/components/progress_circle.rs` (`ProgressCircle`, locked to `Sm` `12 pt` / `Md` `14 pt`, zero checkmarks — hollow outer ring at `0%`, outer ring + clockwise inner sectoral wedge for partial completion, outer ring + full inner filled circle for `100%`; columns draw static stage fill `board::column_stage_fraction` that updates on reorder with deterministic title-derived 6-hue color `board::column_hue_index`; cards draw `board::card_progress_fraction` across single and multitask cards with open blue / partial orange / complete green semantics) and `desktop/src/ui/components/badge.rs` (`TagBadge::tag` rounded `0.5 pt` dot tag pills without `#` shared across Board and all non-board views except Preview `Typeset`, set inside a line of text by `preview::Rich` with `El::inline` over the tag's zero-width source, `stage_pips`, `rail_ticks`, `card_hairline_border`, `segmented_progress_rail_full`, and fixed-width `114 pt` `compact_progress_bar`). Non-folded column headers omit task count numbers across all layouts, keeping counts strictly on folded rails and distant Lens rails. The four layouts are: A1 Hairline open-ground `Columns` & borderless `Swimlanes` (`column`, `swimlanes`, with `12 pt` header padding aligned to cards and `8 pt` header-to-card gap), A4 `Dense` (`dense`, compact `28 pt` single-line rows expanding in place on selection on a unified `10 pt` horizontal grid with `6 pt` vertical clearance above full-width `segmented_progress_rail_full` per-column WIP rails, clickable `ProgressCircle` toggles reflecting card & subtask state, and a `144 pt` sticky-gutter swimlane matrix), B3 `Strips` (`strips`, centered `66 × B` controlled-width `30 pt` stacked issue-tracker strips with no command-line footer, `24 pt` `MAIN_EDGE_FADE` clearance, hairline-outlined selectable group/lane headers, Markdown line numbers, clickable `ProgressCircle` toggles, stage pips in swimlanes, strict vertical grid alignment with fixed-width `compact_progress_bar` last in both Columns and Swimlanes, and continuous `Up`/`Down` navigation with scroll-tracked headings), and B4 `Lens` (`lens`, fisheye workflow tracking the focused stage per note in `BoardState::lens_focus_col` and opening it inside a single seamless rounded `panel_surf` focal card container `board-lens-focus` / `board-lens-focal-backdrop` across header and body with `12 pt` header padding and a 2-column grid above `540 pt` centered alongside `204 pt` neighbor lists and `52 pt` distant tick rails across both columns and swimlanes). Layout-aware arrow behavior and Lens's true 2D spatial keyboard navigation are driven by `board::NavTopology` (`Columns`, `VerticalList`, `Spatial2D`) and `board::step_2d` in `crates/tarn-core/src/board.rs`. All layouts use shared tokens and components from `ui/tokens.rs`
and `ui/components/` (`radius::COLUMN`, `motion::hover_fade`, `motion::layout_glide_spring`,
`motion::tilt_spring`, `motion::slot_spring`, `count_pill`, `progress_dot`, `segmented_progress_rail`,
`progress_summary`, native `scroll_fade` on scrollable columns and `overflow_dots_row` / `overflow_dots_badge` triple-dots overflow indicators on click-to-reveal Board cards and Map nodes/cards,
`Highlight`), reports rects via `live_only` `El::on_layout_tx` (`BoardLayout`), and routes
both horizontal (`board-scroll`) and vertical (`board-col-scroll:*`) touchpad scrolling, inertial
throw, fling boost, `touchpad_hold`, and `Shift+wheel` directly through Rune's single native
scroll/throw engine (no custom `on_wheel`), matching Preview and Source (decision 0012;
`map_throw.rs` mirrors the same Chrome physics and `FlingBooster` for Map's unbounded 2D zoomable
canvas). Held cards and columns render in an overlay scaled and tilted with `El::rotate` and
`El::rotate_motion` about their grab point (`El::origin`) while their drag host stays pinned out
of flow so Rune keeps drag capture. `board_drag.rs` owns the drag and settle lifecycle in one state
machine (`Hold`), tracks the originating `TextKey` so `App::poll_board` (and `App::open_layer` /
`App::splice_note`) cancels any stale hold via `App::board_cancel_hold` with nothing written when
the note, text, tab, vault, lock state, mode or layer changes, accumulates horizontal travel past
`SIGN_EPS` (`advance_sign`) and smooths horizontal speed across poll ticks (`tilt_radians`), and
defers post-scroll re-aiming to the next frame's layout. While a hold is active, `Ctx::Board` keys
do nothing except Esc, and mouse-up after Esc leaves `Hold::Settling` to finish its 180 ms glide.
Board keys live in `Ctx::Board` (falling through to `Ctx::Global`), card right-click opens
`MenuOf::BoardCard`, Find searches column titles and task cards (including folded subtasks,
unfolding ancestors on jump) in note order (`App::board_hits`), and the outline lists the board's
columns (`Columns`, with `3 × 12` branch bars, open/folded badges, card counts, live column filter,
and `Linked from` backlinks below), highlighting the active column and jumping straight to any
clicked column (`App::board_jump`).

`main.rs` connects these parts. It builds a `rune::AppSpec` from `app::init`, `ui::view`,
`keys::on_key`, `App::poll` and `App::set_waker`, and adds `keys::on_key_capture` for the pane
keys. It calls `App::flush_all` when the window closes. If the first argument is a
subcommand, such as `tarn mcp`, `cli::run_subcommand` runs it and no window opens.

### Layers

Everything that opens over the page goes through one model, in `desktop/src/layer.rs`. That
covers the palette and the quick switcher, Settings, the lock dialog, help, the edit sheet,
the sidebar and outline drawers, the map's image lightbox, the expanded Preview table modal (`Layer::Table`), the expanded zoomable Mermaid modal (`Layer::Mermaid`), the map's layout picker, and every menu: the folder's, the
tree's, the sidebar sort picker (`MenuOf::NoteSort`), the top bar's open tabs dropdown (`MenuOf::OpenTabs`), the editor's, the block menu, the table copy menu (`MenuOf::TableCopy`), the map's node menu, the board's card menu (`MenuOf::BoardCard`) and the board's Tags menu (`MenuOf::BoardTags`). `App.layers` holds the open ones, bottom first. Each `layer::Open` holds a
`Layer` (which overlay, with its own state), its opening `motion::InputSource` (`Pointer` or
`Keyboard`, `P-MOT-01`), the element focus goes back to, and what the page showed when it opened.
Overlay transitions pass that `InputSource` to `ui::tokens::motion` helpers (`popup`,
`dialog`, `scrim`, `overlay_fade`, `overlay_slide_pair`) so keyboard-triggered opens and `Esc` /
keyboard dismissals resolve to `Transition::none()` while pointer-triggered overlays grow
from what opened them (`popup`) or about their middle (`dialog`). `App::open_layer` also makes a keyboard open's change instant (`Tx::instant`), so
what the layer holds shows whole on the frame of the key too: under a plane with
`Transition::none()`, the card and its rows would otherwise play Rune's default 0.3 s fade.
The same rule covers tabs, modes, folders and find: their `App` methods call
`motion::land_if_keyed(tx)`, which lands a change a key made and leaves a pointer's to play. The docked side panels and zen slide
from a key as well: what opens or closes one calls `motion::slide_panels(tx)`, so the page, the
title bar and the panel (`ui::tokens::motion::panel`) share one curve and one edge.
Every other element that mounts names its entrance with a `motion::Presence`, or it takes that
0.3 s fade too.

- `App::open_layer` opens one and closes whatever was open. The one it replaces, there or
  earlier in the same change, leaves at once instead of fading under the new one
  (`App::layer_swap`), and a drag in the tree ends. A menu is one exception: it
  opens over the layer it was opened in, such as a row's menu over the sidebar drawer or the
  editor's menu over the edit sheet, and it replaces only another menu. The Tag Picker is the
  other: it opens over a card's mini window, which stays under it. Find is not a layer,
  but `open_layer` closes it too, keeping its query. Focus then goes back to the note, not to
  find's field: the editor with the caret at the match, or nothing in preview.
- `App::close_layer`, `App::close_layers` and `App::dismiss` close layers. `dismiss` runs on
  Esc and on a press outside, with either mouse button. Focus goes back where it was before
  the layer opened, whichever way it closes. When that element is gone, such as the row of a
  note the menu deleted, the note has the keyboard: every layer's card carries
  `focus_return(focus::NOTE)`, as a stop does.
- `App::pick` runs a menu's item: the menu closes, then the item runs.
- `App::field_opened` runs when a name field opens, from a menu's item, a button or a key.
  Rename and New note open the note's name in the title bar, behind the sidebar's drawer, so
  the drawer closes and the name has focus, selected. A new folder's name shows in the tree,
  inside the drawer, so the drawer stays; when that field closes (`App::end_new_folder`), a
  row of the tree takes the keyboard with its ring: the new folder's after Enter, else the
  folder a New folder here came from, else the tree's current row.
- A delete from a row's menu (`App::row_deleted`) closes the drawer the row was in and gives
  the note the keys, since the row cannot take focus back.
- `App::drop_stale_layers` runs in `poll` before each frame. A light layer (a menu, a
  drawer or the layout picker) closes when the page under it changes: the mode, the note, zen mode, a lock, or a
  window wide enough to dock the drawer. A menu also closes when the window's size changes.
  Every layer closes when the window leaves the folder.
- `keys::on_key` gives the keyboard to the open layer. Over a light layer, Esc closes it,
  but in a drawer a showing notice goes first and the keyboard stays where it was
  (`App::esc_takes_notice`, DRESC): from a stop inside, the drawer's card hears that Esc
  (`El::on_key` in `ui::layer`) before Rune's modal, which would clear focus and close it,
  and the drawer's fields ask for themselves. Over a menu, even one over a drawer, Esc
  closes the menu first. A
  window shortcut closes it and then acts as if it had not been open, so over a menu inside
  a drawer it closes both and acts. A key with no modifier stays in the layer. Over the palette, Settings or the lock dialog, the layer's own keys act
  first. A window shortcut closes the layer and acts. Help's keys go to `App::help_key`
  (`help.rs`), from the window's key handler and from its search field, which takes its
  editing keys before the window's: Up and Down pick a row, Enter runs it, Esc clears the
  query and then closes, and every other key types into the search (RD-105). The edit sheet
  swallows every key it does not bind (SHEET-014). The toast's Undo key (KEY-94) acts whatever is open.
- `ui::layer` draws each open layer on its plane. It makes the card modal, so the keyboard, Tab,
  presses and the wheel stay in it, and it dims the page behind. The toast and the notice are
  not layers. They paint over everything (`El::raise`), stay live to the pointer and never
  take focus.
- Zen-mode chrome uses a corner-aligned floating bar grid (`ui::titlebar::focus_bar`) anchored
  at `tokens::space::FLOAT_EDGE` (`12 pt`) from the top-left and top-right corners (`zen-left-bar`
  reusing the normal-mode pill tab strip + `tabs-menu-btn` hidden-tabs rail, and `zen-actions` holding the
  3-section mode/global actions, with the centered `focus-hint-pill` aligned to the same `12..44 pt`
  row). Views hold no room for these bars, so page content keeps its own inset up to the window's
  corner. A hidden bar takes the pointer only on the top `16 pt` (`ui::titlebar::zen_zone`,
  `App::zen_bars`), opens to its whole area while the pointer or the keyboard is on it, and stays
  pinned visible while its own menu or inline rename is open. Floating HUDs, toolbars, zoom pills, find bars,
  selection bars across all modes share `space::FLOAT_EDGE` (`12 pt`) corner
  and edge padding.
- Selection-anchored floating mini-bars (`sel-minibar`, `P-ZEN-03`) appear in Preview
  (`ui::preview::selection_mini_bar`: `Copy Markdown`, `Copy quote`, `Highlight ==`, `New task`)
  and Zen Source (`ui::editor::selection_mini_bar`: `Bold`, `Italic`, `Code`, `Link` via
  `format.rs`) when a completed note-body selection reaches `>= 3` characters (never inside
  inputs or sidebars). They reuse `ui::components::mini_bar` (`28 pt` tall, `Elevation::Toolbar`,
  `24 × 24` `mini_button`s) anchored `6 pt` above selection start via `components::selection_bar_pos`
  (flipping below near the top edge), hide automatically while any Zen edge panel, modal layer,
  bloom card, or autocomplete popover is open, and dismiss on click outside, typing, or `Esc`.
- Opacity-only chrome recession while typing (`QuietTyping`, `App::quiet_typing`,
  `App::poll_quiet_typing`, `P-ZEN-04`) is controlled by `Settings::quiet_while_typing` in
  Settings → Appearance (default on in Zen mode and Paragraph Focus): after `800 ms` of active
  typing (`QUIET_TYPING_DELAY_SECS`), `ui::quiet_chrome` fades non-focused chrome and hints
  (`titlebar`, `left-zone`, `toolbar`, docked `sidebar`, docked `outline`, and `progress`) strictly
  via opacity to `0%` without collapsing layout bounds, while Zen mode's top `focus-hint`
  (`N words · Esc to leave zen mode`) and `zen-actions` pill stay hidden at rest
  (`group_opacity(0.0, pill_shown)`) and fade in only while the pointer is inside the top bar
  (suppressed while receded or when a Zen edge drawer is open).
  It wakes on deliberate pointer movement (`> 12 px` cumulative Euclidean travel,
  `QUIET_TYPING_WAKE_PX`, filtering resting-hand jitter), input blur, keyboard pane/search/rename
  jumps, layer opens, or `Esc` (instant wake via `Anim::INSTANT`, `P-MOT-01`, staying in Source
  on the first press), and swaps without fade lag under reduced motion (`motion::quiet_chrome_anim`).
- The menus (`ui::menu`, backed by `ui::components::menu` and `ui::components::dialog`) are Rune
  `menu` focus groups. Up and Down move and wrap, a letter jumps to its item, and Enter or Space
  picks one. Submenu expansion chevrons (`MENU_CHEVRON_SLOT`, `12 pt`, matching ghost keycap width
  `KBD_GHOST_SIDE`) align to the same right edge as ghost keycaps so menus with both never reserve
  a wasted trailing gutter; a dedicated `16 pt` trailing checkmark column (`MENU_TRAILING_SLOT`) is
  reserved across all rows only when a menu combines keycaps and checkmarks on the same row.
  Trigger-aligned submenus (`Move to ›`, `Export › Markdown / HTML`) align their first item's top
  edge with the parent trigger row (`y_sub = y_trigger - pad`), open/close via `ArrowRight` /
  `ArrowLeft` (snapping instantly per `P-MOT-01`) or pointer hover with safe-triangle hover-intent
  grace (`layer::point_in_safe_triangle`), and flip left near the right viewport edge. Tall menus
  and submenus cap at `vh - 32` (`popup_max_h`) with native `El::scroll_fade` vertical scrolling
  (`popup_scroll`). A menu opened from the keyboard marks its first item: `App::open_menu` focuses
  the card's key (`MenuOf::key`) with its ring when a key opened it (`Tx::by_keys`), whatever
  the keyboard showed before, so the first arrow moves. In preview, where
  nothing has focus, `keys::on_key` takes the Menu key and Shift+F10 itself and opens the block
  menu. With a control focused, Rune opens that control's right-click menu below it instead: a
  tree row's, with the same layer rule. The tree menu's question before it deletes a folder with
  notes is a menu layer too, with two buttons: focus starts on Cancel with its ring, Tab moves
  between them, Enter or Space presses one, and Esc cancels.

### Focus

Where the keyboard rests follows one model, in `desktop/src/focus.rs`, with its view half in
`ui::focus`. The keyboard is on the note (the editor in the writer, the reader in preview) or
on a stop: a side list's row, a sidebar, title bar, find bar, empty-state or toolbar button, a section label, the search field.
`focus::STOPS` lists every stop by its key and its pane: the sidebar, the note (the toolbar)
or the outline. A test checks that every focusable element in the panes is in it.

- A focused stop owns the plain keys. Rune gives the stop its own keys first (Space, Enter,
  the arrows, a list's letters). `keys::on_key` then gives the rest to `App::stop_key`: Esc
  gives the keyboard back to the note, the key that hides the stop's pane hides it, and F6
  acts. Every other plain key is dropped, so none reaches the reader or the writer. A
  shortcut with Ctrl, Alt or the logo key (`focus::chord`) acts as it would with the
  keyboard on the note: Ctrl+F opens find, Ctrl+B bolds in the writer. The editor's own
  chords (undo, redo, select all, the clipboard's) live in its text field, so in the writer
  `App::edit_chord_to_note` closes the light layers, gives the editor the keyboard and sends
  the chord on to it (`Tx::send_key`).
- A text field on the page (`focus::FIELDS`: the search field, the outline filter field
  `outline-filter`, find's, the note's name, a new folder's, the map's inline field, the board's
  new-column field) keeps its own editing keys. The writer's actions at the caret
  (`focus::at_caret`: a format, a heading, indent, a list's Enter, following a link) do
  nothing from a text field or when no unlocked note is being edited in Source mode, so
  Ctrl+B never writes into the note from a field and Tab on an empty vault or no-tab screen
  moves freely to controls such as `first-note`. The window's shortcuts act. Compound input
  bars (`find-bar`, `search-box`) scope their focus ring strictly to `TextEdit::focused`
  (`Highlight::input().when(...)` via `ui::components::input_focus_ring_when`), so sibling buttons
  draw their own highlight without colliding with the bar. All interactive UI chrome — buttons,
  icon buttons, choice cards/pills, switches, segmented controls, sidebar and outline rows,
  toolbars, titlebar crumb, Settings, menus, Command Palette, Tag Picker, Keyboard Help, Editor
  Autocomplete, text inputs, and Preview sections — plus spatial views (Map nodes, Kanban Board
  cards/columns/rails, Attachments Gallery tiles) share one customizable Fey/Linear-inspired
  accent selection codepath (`ui::components::Selectable`, `Highlight`),
  rendering one of two contrast-verified accent borders with no selection fill: the `2 pt` focus
  ring where the keyboard is (`border::FOCUS`), or a softer `1.5 pt` one
  (`SelectionStyle::resting`) on the other cards of a multi-selection and on the selected card,
  node or tile while the keyboard is elsewhere (`App::page_has_keys`), and
  optional inner accent edge glow (`Settings::outline_blur`, off by default in Settings → Appearance; with a `2 pt` outset ring on solid-filled controls) completely
  independent of pointer hover. Global `Cx::focus_glass` and glass backdrops are removed
  (zero glass zoom or drop shadow).
- When the element that holds focus goes away, for any reason, the keyboard goes to the
  note. Every stop and pane carries `focus_return(focus::NOTE)`. NOTE keys the editor's box
  in the writer, and elsewhere `ui::focus::note_anchor`, a point Tab skips that hands every
  key to `keys::on_key`. Switching modes (`App::switch_mode`) calls `App::keys_to_note`, so
  entering Preview or Map rests focus on `note-keys` and entering Source focuses `editor`.
  In Map the keys go through `Ctx::Map` (`keys::page_stack`), so the arrows and the
  letters move the map's selection. Without it Rune hands the lost focus to the next control in the old
  tree. In the reader that was a paragraph with links, focused with no link in it, which ate
  Space and Enter. A search result's row is the exception: it returns focus to the search
  field (SB-72). Closing find, Esc in the empty docked search field (`App::leave_search`, which
  also collapses the docked sidebar when `Ctrl+Shift+F` auto-opened it via
  `App::search_opened_sidebar`) and closing the shown tab call `App::keys_to_note` themselves, so
  the writer has the keys after each. In search, from the field, clear buttons or a result, Esc
  goes by `App::search_escape`: a showing notice first, then a query clears and the field has the
  keyboard, docked or in the drawer; only then does Esc leave. `Ctrl+Enter` in the search field or
  on a result row (`App::choose_result_new_tab`) opens the matched note in a tab while keeping
  search focus (and keeping a narrow sidebar drawer open) for rapid multi-open; cold large-vault
  searches run off-thread (`search::SearchJob`) with a `200 ms` delayed spinner
  (`search::SearchSpinner`, zero flash on fast vaults). In the drawer, Esc in the empty search field is the drawer's, as from
  a row: the drawer closes and hands focus back. Esc with Shift, Ctrl or Alt is Esc everywhere (MODESC2):
  `keys::esc_again` sends it round again as plain Esc, from the window's keys
  (`keys::on_key`, before any layer or stop sees it), the lists' own key handler and the
  edit sheet's, so every handler sees plain Esc, Rune's modal dismissal and a field's blur
  included, which act on plain Esc alone. The note, find's field, the search field, the
  name fields and the palette act on Esc with any modifier themselves. Esc with the logo
  key stays the system's.
- F6 and Shift+F6 (`App::step_pane`) move between the panes that show, left to right: the
  sidebar's stop (`App::sidebar_stop`: the filled result while search shows, else the
  active tab, else the tree's current row, else `search` when expanded or `side-search-btn`), the note, the outline's
  current heading. `keys::on_key_capture` takes the pane keys before anything that has focus,
  unless a layer is open: Rune cycles its own landmarks on F6 first, and the board's canvas and
  a conflict banner are labelled regions that would keep focus inside. Tab moves across
  composite stops in visual tree order: Sidebar header
  (`toggle-left` → `vault-switcher` (opening up to 3 recent vaults plus `More…` to `Screen::Welcome`) → `side-search-btn` → `new-note`; the toggle lies in the window corner, outside
  the sidebar, so the header roves its one stop itself: `ui::sidebar::head_control`), optional collapsible Search (`search`, expanded below the header by `side-search-btn` or `Ctrl/Cmd+Shift+F`), Open tabs (`open-notes`), optional Pinned notes (`pinned-notes`), Vault tree (`tree`),
  Sidebar footer (`side-foot`), Topbar breadcrumb (`crumb`, rendered in `styles::control()` UI sans), Topbar right zone
  (`right-zone`), Preview sections (`preview-sec:*`, arrows scroll) or Kanban stops
  (`board-title-fold` → `board-columns`), and Outline header filter (`outline-filter-btn` inline with `CONTENTS`/`COLUMNS`, expanding in-place into `outline-filter`,
  `App::outline_escape` clearing query then collapsing before returning to the note or closing the drawer) /
  `Contents` (with per-tab `10 pt` collapsible heading groups, `Left`/`Right` collapse/expand) or
  Board `Columns` / `Linked from` lists, with arrow keys navigating inside each composite stop while Map and Source keep their
  special `Tab`/`Enter` behaviors. Tab from the toolbar and Shift+Tab from the outline give the
  writer the keyboard as F6 does (`App::tab_into_note`), with the caret where it was: Rune's Tab
  would scroll the whole editor into view.
- A layer that closes gives focus back with the ring showing when it goes back to a stop.
  A drawer opened by keys puts the keyboard on its first stop with the ring showing.
- A focused row's ring reaches 5 points past the row: a 3 point gap and a 2 point stroke
  (`panel::RING_ROOM`). The side lists scroll a row that takes focus in far enough to show
  the whole ring (`scroll_margin`), and leave that room at both ends of the list (RING).

### The notes folder in memory and on disk

`Vault` in `desktop/src/vault.rs` holds the whole notes folder in memory, as a map from note
path to text. The app reads the folder in one go when it opens it.

The app has two modes, and a vault's `Scope` says which (decision 0011 in
`docs/reader-writer/decisions/`). `Scope::Folder` is a notes folder from the list: Folder
mode. `Scope::Note` is Note mode, a plain Markdown editor: each note opened as a file is a
vault of its own, rooted at its folder and holding only that note. `App::notes` lists them by
full path, and showing one swaps its vault in. Note mode reads, watches, lists, remembers,
syncs and serves nothing else, and refuses to make, rename, move or delete notes or folders
(`App::refuse_in_note_mode`). Its collapsed sidebar and preview stay out of `state.json`
(`App::saved`). `cli::start_target` reads the launch argument: a folder, a note inside a known
folder, or a note for Note mode.

The UI thread never writes to disk. Each write is an `Op`, sent to the `Writer`, which runs
on one background thread called `tarn-writer`. The thread applies the ops in the order they
were sent. A note is written to a temporary file and then renamed over the old one, so a note
on disk is never half-written. `Op::Barrier` lets other code wait until the writes before it
are done. A delete moves the note or folder to `.trash` (recording exact original relative paths and
true deletion timestamps in `.trash/.meta.json` so filenames containing `" - "` restore to their exact
folder and freshly deleted items always display `"just now"`), and the thread remembers where.
`Op::Restore` moves it back, for the Undo in the delete's toast (`folders::Deleted`, which also
supports one-click Undo of note moves via drag-and-drop or `"Move to folder…"`). Single-note sidebar deletions and Kanban Board card deletions also render an inline no-hole `4 s` draining-Undo row (`ui::components::UndoRow`, `motion::INLINE_UNDO_SECS`, static under reduced motion) in the deleted item's exact list slot alongside Tarn's `6 s` Undo toast (`P-MOT-05`). `Op::ListTrash`, `Op::RestoreTrash`, `Op::DeleteTrashItem`, `Op::EmptyTrash` and `Op::PurgeExpiredTrash` serve the special `Trash` folder always displayed last in the sidebar tree (`folders::TRASH_DIR`, opening the scrollable Canvas-card `TabKind::Trash` / `FolderLayout::Trash` view via click or `"Open trash"` in the command palette; hovering a card reveals a `mini_bar` with `Restore` and `Delete`, right-clicking a card offers only `Restore` and `Delete`, and right-clicking `Trash` in the sidebar offers only `Empty Trash`) and configurable Trash auto-expiry (`Settings::trash_expiry_days`: `Off / 7d / 14d / 30d` in Settings → Files & links, purging expired `.trash/` items on vault open and when changed) off the UI
thread, waking the UI when results arrive and clearing any matching Undo toast on restore.

```mermaid
flowchart LR
  App["App"] -->|"&App"| View["ui::view"]
  View --> Tree["element tree"]
  Tree -->|"closure"| App
  App -->|"Op::Write"| Writer["Writer thread<br/>(vault.rs)"]
  Writer -->|"temp file + rename"| Disk[("notes folder<br/>*.md")]
  Disk -->|"load on open"| App
```

Settings, the list of known folders and each folder's open tabs, pinned note paths (`Session::pinned`), and sidebar note sort order (`Session::sort`: `Name` / `Modified` / `Created`, cached in `Vault::modified` and `Vault::born` without per-frame disk metadata calls) live in `state.json` in the
config folder (`~/.config/tarn/` on Linux). See `Persist` in `desktop/src/store.rs`. Nothing
of Tarn's own goes into a notes folder, except `.trash`, `Attachments/` and `Canvases/`.

### Background work and `poll`

Rune calls `App::poll` before each frame. Everything that depends on time runs there:

1. Background `Writer` outcomes (`Written`, `Conflict`, `Failed`) are drained into `App::disk_sync` (`poll_write_outcomes`), followed by outside folder changes (`apply_outside_changes`), before dirty notes are written once their save time has come (`flush_notes`).
2. `state.json` is written 0.4 s after a settings change (`flush_state`).
3. The HTTP MCP server is started, stopped or changed to match the settings
   (`sync_mcp_http`).
4. A Ctrl-click on a link (`[[wikilink]]`, `[text](url)`, reference link, autolink, bare URL, or `#anchor`) is detected (`check_link_click`).
5. Sync jobs are started and their results applied (`poll_sync` in
   `desktop/src/sync/app.rs`).
6. Downloaded images, Omarchy theme changes and write errors are picked up.

Each background thread that finds something calls the Rune waker, so a frame and a `poll`
run soon after.

```mermaid
flowchart LR
  App["App + poll()"] -->|"&App"| View["ui::view"]
  View --> Tree["element tree"]
  Tree -->|"closure"| App
  App -->|"Op"| Writer["Writer thread"]
  Writer --> Disk[("notes folder")]
  Disk -.-> Watch["watcher thread<br/>(watch.rs)"]
  Watch -->|"changed files"| App
  App -->|"start job"| Sync["sync thread<br/>(sync/)"]
  Sync <-->|"HTTPS"| Bucket[("your bucket")]
  Sync -->|"outcome"| App
  MCP["MCP server<br/>(mcp.rs)"] -->|"reads and writes"| Disk
```

### What happens when you type

1. The editor is one Rune text field. Each open note has its own `TextEdit` in `App.edits`, so
   each tab keeps its caret and undo history. The field paints the note's Markdown with
   formatting spans from `writer.rs` (`App::source_spans`, cached per line). The spans are
   paint only: the text stays the note's Markdown, character for character. The field (and
   the edit sheet's) is laid out per line with Rune's `dir_by_paragraph`, so a keystroke
   reshapes only its own line, and each line takes the direction of its first strong
   character. Tarn pins the fork `overp0werj0int/rune` in `desktop/Cargo.toml` for the minimal
   patches upstream does not carry yet (field right-click caret & keyboard menu placement,
   `SpanCorner`, Wayland `zwp_pointer_gesture_hold_v1` / `App::on_touchpad_hold`, non-conformant
   hardware GPU preference over lavapipe, sliver-triangle AA guard, and two retained-paint /
   rollback fixes); hanging marks use upstream `rune::LineLayout` / `El::line_layouts`, modal
   exemption uses upstream `El::modal_exempt`, and live post-transform container rects use
   upstream `El::on_drawn_layout_tx`.
2. `App::after_edit` puts the new text into the vault (`Vault::put`) and calls `mark_dirty`.
3. `mark_dirty` adds the note to `dirty`. It sets the save time to 0.5 s from now, unless a
   save is already pending. So a note saves 0.5 s after the first change, even while you
   keep typing. It also wakes the app, because `poll` only runs before a frame, and an edit
   such as an undo may bring no frame of its own to start the wait.
4. When the save time comes, `poll` calls `flush_notes`. It sends one `Op::Write` for each
   dirty note.
5. If "When to sync" is "On save", `sync_after_save` starts a sync 1.5 s later.
6. `start_sync` flushes dirty notes again and sends `Op::Barrier`. The sync job waits for the
   barrier and then runs `sync::run`, which reads the folder from disk.
7. `apply_sync` takes the result. Downloads are written through the `Writer`, and the new
   last-sync record is saved with `Op::SaveSyncBase`.

The edit sheet (`sheet.rs`, `e` and `E` in the reader, and on cards, branches and the
Properties badge in the map) is the other way text changes outside Source mode. It holds the
source lines of a block or section, and of the blocks just before and after it, in its own
`TextEdit`, the draft. `Pick::focus` is the part it was opened for: `Sheet::focus` follows it
through edits, `ui::wysiwym` draws the rest at `ui::sheet::NEIGHBOUR`, and `App::sheet_placed`
gives the card its height and scroll from where that part was laid out. What the sheet has to say
(a refused save, an armed discard) goes to the window's notice and toast. `App` reads and writes
the draft like a note, by a path no file can have (`sheet::draft_path`, in the note's own folder
so links and images resolve; `App::note_text`, `App::set_text` and `App::set_draft` know it). So the sheet's
Edit view is the real one: `ui::wysiwym` in a mounted view of its own (`ViewId::Sheet`), and
nothing reaches the vault before the sheet saves. Ctrl+E swaps it for the draft as Markdown
source (`Sheet::source`, SHEET-051). The header holds the page's formatting buttons as a mini-bar
(`ui::editor::format_buttons`, SHEET-052), since `App::format` acts on whichever field has the
edit. Both faces share Source's inline autocomplete engine
(`writer::ac_trigger`, `writer::extract_urls`, `ui::editor::ac_popover_for` for
`[[wikilink#heading]]`, `#tag`, and `[label](https://...)` URLs) and `Tab` / `Shift+Tab`
completion-slot cycling (`writer::next_completion_slot`) while keeping `Esc` popover dismissal
ahead of closing or arming discard. Whether the popover shows is kept state, not worked
out from the text at the caret (WR-228): `App::ac_after_edit` opens an `AcSession` when a typed
key changed the text, `App::ac_key` holds the popover's keys for all five fields, and
`App::poll_ac` drops the session once the caret is somewhere else. On save it checks the note's text is still what it
opened on, splices the lines back, applies the change to the note's editor as one undo step
(`App::splice_note`), and calls `set_text`, then `flush_notes` at once rather than waiting
0.5 s. A locked note goes through the same `set_text`, so it is sealed first.

### Locked notes

A locked note is still a `.md` file. Its text is sealed with AES-256-GCM, with a key made from
the password by PBKDF2. The file starts with a plain header that tells other apps what it is.
The format is in `SYNC.md`.

The sealing happens before the `Writer`. When you edit an unlocked note, `after_edit` calls
`store_unlocked` in `desktop/src/lock_app.rs`. It seals the text and puts the sealed text in
`vault.files`. So the disk, search, the link index, sync and the MCP server only see sealed
text. The plain text exists only in `App.unlocked` and the editor, while the note is open.

`desktop/src/lock.rs` has the format. `desktop/src/lock_app.rs` has the `App` actions: lock,
unlock, lock again, remove the password.

### Outside changes

`desktop/src/watch.rs` runs a thread that checks file times in the folder every 1.5 s (only
the shown note's file in Note mode). This picks up changes from other editors, sync tools
and the MCP server.

- Per-note persistence and external-change tracking live in the pure state machine
  `tarn_core::disk_sync::DiskSyncTracker` (`App::disk_sync`), which owns `dirty`,
  last-confirmed disk revision (`confirmed_rev`), FIFO `in_flight` writes sent to `tarn-writer`,
  FIFO `just_written` echoes confirmed by `Writer::write_outcomes` (`WriteOutcome`), and any
  active `ExternalConflict`.
- Text matching the copy in memory, matching an in-flight or recently written self-write echo
  (even if the user kept typing after an autosave before the 1.5 s watcher ticked), or matching
  `confirmed_rev` (mtime-only touches) is ignored without triggering false conflicts or stale
  reverts.
- Clean notes reload in place (`ingest_external_note`), routing through the single canonical
  text-replacement path `App::sync_note_text_across_views` (`desktop/src/note_view.rs`) so
  `Primary` (`App::edits`, `App::wysiwym`, `App::map`, `App::board`), every mounted canvas
  `ViewSlot` (`source_edit`, `wysiwym`, `map`, `board`), and any active lifted-card edit session
  all receive the new text with UTF-8-clamped carets and selections (while relock, password change
  elsewhere, and deletion clear all mounted views via `App::purge_note_editors`). Every other
  non-keystroke note-text replacement (`set_text`, `outside_locked_text`, sync apply, `"Use disk"`,
  conflict apply, unlock, trash/undo restore, rename/move link rewrites, canvas undo/redo, lifted
  edits, put-back, and move-to-note) routes through `sync_note_text_across_views` as well.
  `Ctrl+R` (`App::read_from_disk`) on a canvas tab reads both the canvas and every clean note
  mounted on it (cards, Peek, and Open beside).
- Dirty notes never silently overwrite a genuine outside change, in a normal note tab or in any
  mounted canvas view (Source, Edit, lifted card, Peek, Open beside, Map, or Board). Both
  `apply_outside_changes` (`on_watcher_changed` / `on_watcher_removed`) and `Writer`'s
  `expect_rev` check (`WriteOutcome::Conflict` -> `on_write_conflict`) detect when the file on
  disk changed or was removed by another process, pause autosave for that note, and surface the
  inline `conflict-banner` in `ui/editor.rs` (`App::conflict_banner_note` resolves the active
  note or the highest-priority conflicted canvas note: `Compare` / `Hide diff` with `DiffView`,
  `Use disk`, `Keep mine`, or `Close tab` when removed). On quit (`flush_all`), an unresolved
  external conflict writes the local unsaved text to a conflict copy instead of clobbering disk.

### Sync

The sync engine is in `desktop/src/sync/`.

| File | What it does |
| --- | --- |
| `mod.rs` | The engine, `sync::run`. A three-way compare for each file. |
| `store.rs` | The `Store` trait, with S3 (and S3-compatible), Azure Blob and Google Cloud Storage. |
| `sign.rs` | AWS SigV4 and Azure Shared Key request signing. |
| `crypto.rs` | Optional encryption before upload, including hashed object names. |
| `app.rs` | When syncs run, the job thread, and how a result changes `App`. |
| `tests.rs` | Two devices against one S3 test server in the test process. |

For each file the engine compares three hashes: the local file, the remote manifest, and the
"base", a record of what both sides held after the last sync on this device. The base lives
in `sync/` in the config folder and never goes to the store. It is how the engine tells an
edit from a delete:

- Only one side changed: that side wins.
- Both sides changed: the local text stays, and the remote text comes down beside it as
  `<name> (conflict <device>).md`. Conflict copies carry a warning badge in the file tree and Open
  shelf (`md::conflict_origin`), a clickable `"Open"` action in the conflict notice, and an inline
  resolution banner (`conflict-banner` in `ui/editor.rs`) on both the conflict copy (`"Compare"` /
  `"Hide diff"` toggling an inline scrollable line-by-line `conflict-diff-view` from `md::line_diff`,
  `"Open original"`, `"Keep this version"` with full Undo recovery, and `"Discard conflict"`) and the
  original note (`"Open conflict"`). Failed `"On save"` syncs schedule automatic backoff retries, and
  clicking `"sync failed"` in `side-sync` retries at once.
- A deleted note moves to `.trash` on the other devices.

The base is saved only after all disk writes of a sync succeed. If a write fails, the base is
deleted. Otherwise the next sync would upload the old text over the newer remote one.

### The MCP server, thin CLI, and deep links

`desktop/src/mcp.rs` serves one notes folder to AI apps through the Model Context Protocol, and shares its validated tool handlers with the thin `tarn` CLI in `desktop/src/cli.rs`.

- `tarn mcp --folder <path>` serves MCP over stdio. The AI app starts this process itself.
- While the app is open, the same `handle` function can also answer `POST /mcp` on
  `127.0.0.1`. That needs the access token from Settings.
- Settings are read again for every call, so a change in the app applies at once.
- Locked notes are refused for `outline_note`, `read_note`, `update_note`, `rename_note`,
  `move_note` and `delete_note`, and `delete_note` moves files through `vault::trash_file` so
  `.trash/.meta.json` records their original path.
- `outline_note` returns a note's heading hierarchy with fingerprinted section refs (`#3.1~k7f2`)
  and 1-based line ranges (`md::sections`). `read_note` and `update_note` accept an optional
  `section` / `ref` (heading title, `#3.1`, or `#3.1~k7f2`, returning a structured `stale_section`
  error on fingerprint mismatch), and `update_note`, `rename_note`, and `move_note` accept
  `dry_run: true` to return unified diffs (`md::unified_diff` via `md::line_diff`) without
  touching disk.
- `move_note` relocates a note to a new vault-relative path or folder (creating parent folders
  and refusing hidden, outside, symlink, and locked paths) and rewrites `[[wikilink]]`s across
  the vault atomically (`md::rewrite_links_for_move` + `vault::write_note`).
- Writes go straight to disk through `vault::write_note` (`vault::write_atomic`: unique hidden
  temp file + atomic rename), not through `App`. `outline_note`, `read_note`, and write tools
  return a 12-hex SHA-256 content hash `rev` (`vault::content_rev`) in `structuredContent`;
  `update_note`, `rename_note`, `move_note`, and `delete_note` accept an optional `expect_rev`
  and return a structured `stale_rev` error (`expected_rev`, `current_rev`) when the file on
  disk has moved. The app sees external writes through the watcher and `Writer`'s `expect_rev`
  guard.
- The thin CLI (`tarn ls|outline|read|search|edit|move|open`, supporting `--folder <path>` or
  the active vault in `state.json`, `--json`, `--section`, `--expect-rev`, and `--dry-run`)
  calls the same validated handlers in `mcp.rs`, with `skills/tarn/SKILL.md` documenting the
  agent workflow and `tools/agent-eval/check.py` testing the built binary end to end.
- `tarn://open?doc=...&heading=...` (plus optional `&vault=...`) is a strictly validated,
  navigation-only URI scheme (`cli::parse_deep_link`, registered via `x-scheme-handler/tarn`
  in `desktop/packaging/tarn.desktop` and `desktop/install.sh`). It rejects traversal,
  absolute paths, hidden folders, unknown actions, and mutating parameters; on startup,
  `App::pending_heading` jumps to the requested heading or section ref via `App::go_anchor`
  once laid out.

### Desktop module map

| Module | What it does |
| --- | --- |
| `main.rs` | The entry point. Installs the startup crash-log panic hook (`crash::install_panic_hook`), builds the Rune app, or runs a CLI subcommand. Also the headless scenes (including `"components"` for the live component gallery). |
| `crash.rs` | Layer-0 rotated crash-log writer and startup panic hook (`logs/crash-YYYYMMDD-HHMMSS.log`, rotated to 5 files / 256 KiB cap under `store::data_dir()`, respecting `XDG_DATA_HOME` / `TARN_LOG_DIR`) for offline symbolication with `[profile.dist]`. |
| `cli.rs` | Thin vault CLI (`tarn ls\|outline\|read\|search\|edit\|move\|open`), `tarn mcp`, `tarn --components` (`wants_components`), strictly validated `tarn://` deep links (`parse_deep_link`), and what the launch argument opens (`start_target`). |
| `app.rs` | `App`, `init`, `poll` and most actions. |
| `keymap.rs` | The single unified keymap table (`TABLE`) and user overrides (`Overrides`, persisted in `~/.config/tarn/keybindings.json` and edited in Settings → Shortcuts), with AltGr-safe `Ctrl+Alt` matching, shifted-digit matching (`Ctrl+Shift+7..9`), and conflict checks. |
| `keys.rs` | Routes window keys through `App::keymap` to each action's handler, intercepts Settings keybinding recording, and runs one-directional idempotent mode switches (`Ctrl+E` Source, `Ctrl+P`/`p` Preview, `Ctrl+M`/`m` Map, `k` Board), plus one-way `Esc` out of Source into Preview. |
| `layer.rs` | The layers over the page: what is open, where focus goes back, and when a layer closes (see Layers). |
| `layout.rs` | Unified workspace layout model (`Layout::{File(Mode), Folder(FolderLayout)}`, `SurfaceKind::{Page, Canvas, Board}`, and `LayoutSpec`): drives the 3-section title bar (`layout_tools`, `layout_switcher`, global actions), Zen floating pill (`focus_bar`), viewport overlays (`scroll_thumb`, fades, `find_bar` + `find_label`), right Outline/Inspector shell, focus panes, Help sheet tabs, and Command Palette from one single code path. |
| `focus.rs` | The focus stops, their panes, the rule a focused stop keeps, and F6 (see Focus). |
| `commands.rs` | The unified `Ctrl+K` command palette (`All`, `Notes`, `Commands`, `Headings`, `Tasks`, `Tags` inline scope pills cycled via `Tab`/`Shift+Tab`, fixed empty-query order starting with `Recent Notes` / `Commands` under per-section `empty_limit` caps, dynamic top-hit group promotion with instant reorder while typing, invisible `Cmd::keywords` command synonyms, dimmed directory prefixes, `Ctrl+Enter` new-tab open) and the `Ctrl+Shift+O` quick switcher. |
| `help.rs` | The keyboard help's rows for each layout (`help::groups_for(Layout)`, covering Source, Preview, Map, Board, and Attachments), its search (`help::filter_for`, `Layer::Help(Search)` keyed by `Layout`), a row's key caps, one chord per action (`help::row_tokens`), which column each kept group takes (`help::left_groups`: the layout's split with no query, from the top-left with one), and what Enter or a click on a row runs (`App::help_run`). |
| `vault.rs` | Desktop `Op`, `Writer` thread (`rune::Waker`, `Op::SaveState`, `WriteOutcome`), and `write_sample`, re-exporting `tarn_core::vault` (`Vault`, `Scope`, `TrashEntry`, `content_rev`, `write_atomic`, `write_note`, `trash_file`, `scan_trash_notes`, `list_images`, and strictly read-only Obsidian/Logseq discovery `detect_existing_vaults`, cached on `App::detected_vaults` per Welcome visit, `P-SIDE-04`) alongside `tarn_core::disk_sync` (`DiskSyncTracker`, `ExternalConflict`). A vault's notes are private: every write goes through `Vault::put` or `Vault::take`, which count it (`writes`, and `ver` per note), so search's index knows which notes to read again, and `paths`, which moves only when a note is added or taken out, for the tree. |
| `store.rs` | `Persist`, `Settings` (including 3-step `LineHeight` and optional `"system:<Family>"` custom Preview/Source fonts), `state.json`. |
| `watch.rs` | The watcher thread, plus the Omarchy theme watcher. |
| `front_matter.rs` (`tarn-core`) | Leaf YAML front-matter splitter and field parser with zero internal dependencies, re-exported from `tarn_core::front_matter` and shared by `md`, `blocks`, `map`, and `board`. |
| `md.rs` (`tarn-core`) | Markdown analysis in `tarn_core::md`: names, links (`rewrite_links`, `rewrite_links_for_move`), tags, headings, fingerprinted sections (`sections`, `resolve_section`, `splice_section`), diffs (`line_diff`, `unified_diff`), backlinks, in-note Find (`FindOpts`, `FindMatcher`: literal `find_in_opts` plus guarded `regex::Regex` with `size_limit`/`dfa_size_limit`, `FIND_MATCH_CAP`, and `$1`/`${name}`/`$$` capture expansion for Find & Replace across Source, Preview, Map, and Board), search for the MCP server, and plain-text search snippets (`snippet`). |
| `blocks.rs` (`tarn-core`) | The preview's block model in `tarn_core::blocks`: a note parsed with pulldown-cmark into omarky's blocks (including `==highlight==`, `~sub~`, `^sup^`, safe `<mark>`/`<kbd>`/`<sub>`/`<sup>` inline HTML allowlist, and collapsible `<details>` blocks as `Kind::Details`), each with its source lines and a stable key, plus `item_content_blocks`, `find_code_at`, headings, anchors and find index (`docs/reader-writer/`, phase 4). |
| `export_html.rs` | Layer-0 pure standalone HTML5 document and rich-text HTML fragment renderer from `blocks::Doc` (`P-MD-05`): embeds CSS custom properties from the active Tarn `Pal`/`Roles` tokens, syntax-highlighted code via `highlight::highlight`, diff blocks, GFM tables, alerts, task lists, wikilinks, footnotes, `<mark>`/`<sub>`/`<sup>`/`<kbd>`/`<details>`, inline `rune-mermaid` SVGs (falling back to code blocks on invalid syntax), base64 data-URI (or relative) local images, and KaTeX-compatible MathML (`<math>` + `<annotation encoding="application/x-tex">`) when math blocks or inlines are present. Powers `"Export as HTML…"` (palette + `Export › HTML` Save dialog) and `"Copy as rich text / HTML"` (palette + `edit-menu` / `block-menu`, writing HTML + plain-text fallback via `Tx::copy_rich`). |
| `page.rs` | The reader page's geometry as pure functions: the type steps, the measure, gutter and lean, the vertical rhythm between blocks, the room after the last line (`end_room`) and table column widths (`docs/reader-writer/`, phase 5). |
| `reader.rs` | The reader's behaviour on `App` (`docs/reader-writer/`, phase 6): the parsed note cached per text (`App::doc`), key scrolling and its glide, the reading position per tab, find, links, copying a block's source, toasts and the help flag. Preview blocks are keyed by their content key (`block_key`), reconciled per document version across in-place Edit Sheet saves, task toggles and Preview undo/redo (`App::row_key`, `reconcile_block_keys`) so unchanged siblings—even repeated blocks whose ordinal shifted—keep their exact keys while the edited block resizes in place on `motion::layout_glide_spring()` (`180 ms`, instant under reduced motion) with its top edge anchored via `Tx::keep_on_screen` (`P-PRV-02`). The page is a Rune virtual list, one row per top-level block (`ui/preview.rs`): only the rows near the view are built, each row a `rune::memo` built again only when the note, theme, column, find or images change, and the gap above a block is the top padding of its row (`page::gaps`). A scroll in the reader runs no view. Tarn keeps where each block is in `PageMap` (decision 0009): each row reports its height and place as it is laid out (`El::on_layout`, `App::row_laid_out`), the map adds the rows up with the list's estimate for a row not laid out, and shifts the sum by how far the last row laid out really is from it (measured against the scroll content's top, `doc-content`). The block at the top follows from the scroll offset (`App::top`), and the scroll handler draws the progress line and moves the current entry of both outlines, the right panel's and the shelf's, through live values (`PageMap::follow`; each outline keeps its own `Marks`). Jumps (`App::land`) go by the map: a long one cuts to 0.8 of a view short and glides the rest (`scroll_to_instant`, then `scroll_to_with`). A row far from the view may not be laid out, so the trip waits for it (`PageMap::arrive`) and lands again by where it really is: a long trip's cut is placed again a frame later. A jump reads the gap above its block from the note, not the map, and a jump right after a switch of notes (a `[[note#Heading]]` link) waits until the new page's first rows are laid out (`PageMap::later`), so it lands where it should. Find runs 40 or 120 ms after the last keystroke (`Find::due`, run from `App::poll`); a match whose block shows between 20% and 75% of the view stays put, and any other is centred. A match whose block is far from the view (`App::center_match`) may not be mounted, and the rows around it may not have measured: the page goes there with Rune's anchor on the match's highlight inside its row (`Tx::scroll_key_to("row/mark")`), using `page::match_line` (which walks nested containers such as headings inside quotes) so a far match lands in one move (`reveal::Place`), and its report moves nothing more unless the rendered highlight height differed materially (FARRET). |
| `reveal.rs` | The unified document reveal controller (`reveal::Reveal`) on `Reader::reveal`: one state machine (`BandState`) owning toast/notice band appearance lifts, hand-control detection (`ScrollSignal`, distinguishing pointer/wheel/touchpad scrolls from synchronous editor `follow_caret()` moves so saving right after typing still lifts the caret), immediate cancellation of pending lifts on user scroll, smooth deferred caret reveals on the next editor key (`REVEAL_SPRING`, respecting reduced motion, measured via `ui::reader::caret_reveal`), gradual end-room release (`App::poll_reveal`), and find-match placement (`on_match_layout`, `match_to`, `ui::reader::find_placed`). |
| `writer.rs` (`tarn-core` + desktop adapter) | Pure writer rules in `tarn_core::writer` (`docs/reader-writer/behavior/writer.md`, phase 7): per-line formatting spans with the state one line hands the next, paragraph fade, word count, GFM table editing helpers (`Tab`/`Shift+Tab` cell navigation with pipe alignment and `Enter` row insert/exit), auto-pair/wrap-selection/pair-backspace, clickable link detection (`[[wikilink]]`, `[text](url)`, reference links, autolinks, bare URLs, and `#anchor`s), and the Enter, Tab, Shift+Tab and Ctrl+Alt+1 to Ctrl+Alt+6 edits. `desktop/src/writer.rs` adapts `tarn_core::writer::Span`/`Color` to `rune::Span`/`Color` and `rune::LineLayout`. |
| `sidebar.rs` | The sidebar's two lists as state: which is folded and the handle's place, kept once for the app in `state.json` (`Layout`), which tab shows when one closes (`next_active`: the one above, else below), and a tab held by the pointer on the Open shelf (`Reorder`: where it would land and how far each tab sits from its place, with the lead it takes when its lift folds the outline above it), from `docs/reader-writer/behavior/sidebar.md`. |
| `search.rs` | Search of every note for the sidebar (`docs/reader-writer/behavior/sidebar.md`, SB-57 to SB-77): `Index` keeps each note's name and text in lower case and its tags, and lowers a note again only when the vault's `ver` for it moved; `Results` holds the titles in the tree's order (`tree_cmp`), the text hits most first, the tags and a whole tag's notes; `Cache` gives the last results back while the query and the vault's `writes` are unchanged; a query that adds letters searches only the last results' notes, and the same query after an edit searches only the notes written since and keeps the rest's last results. `md::search` stays for the MCP server. |
| `sheet.rs` | The edit sheet (`docs/reader-writer/behavior/edit-sheet.md`, phase 8): which block `e` and `E` pick, the block and section ranges, the draft and its Edit view (`ViewId::Sheet`) or Markdown source, splicing the edited lines back, the refusal when the note changed or went away underneath, and the Esc order with its armed discard. While the sheet is open the writer's editing keys act on its editor (`App::target_edit`), and the window's other keys stop (`keys::on_key`). |
| `writer_app.rs` | The writer on `App`: the span cache (with per-line indices, line count, word count, and heading cache patched incrementally on single-line edits via `App::on_single_line_edit`, and memoized in `ui::editor::source`), the editing keys, paragraph focus, typewriter scrolling, the font cycle, find in the source, and the mode switch that keeps the place. `App::poll_writer` runs typewriter scrolling before each frame, and `App::poll_prepare` schedules `Tx::prepare_text(ui::prepare_cold)` 250 ms after opening a note so the first Preview- or Map-to-Source switch and first Command Palette open hit warm text layout caches. Scrolls find their target through keyed transparent highlights in the field (`CARET`, `LINE_AT`). Find marks every match with a highlight in the reader's colours, and the current one is keyed `FIND_CUR`. |
| `wysiwym.rs` | Typora-style WYSIWYM `Mode::Edit` controller (`WysiwymState`, `ActiveBlock`): manages the active live-edited Markdown block, immediate vault write-through for autosave/outline/word-count/Find, UTF-8-safe minimal diff consolidation into `App.edits[rel]`'s shared undo stack on commit, cross-block `Up`/`Down`/`Left`/`Right`/`Enter`/`Backspace` navigation (`Up`/`Down` keep the caret's column by asking the drawn block which byte stands there, `wysiwym_aim`) and splitting/merging, and unified cross-block/cross-mode `Ctrl+Z`/`Ctrl+Y` undo/redo. |
| `table_edit.rs` | Tables in Edit mode (WR-231 to WR-236): `TableOp` and `App::table_op` for rows and columns, the keys, chords and paste of a cell, and `table_lines`, which says which tables are edited by the cell. |
| `highlight.rs` | Code colours: the `limn-hl` zero-dependency lexers, with omarky's language aliases, mapped to the theme's syntax roles and cached per block. |
| `format.rs` | Toolbar and template edits (bold, lists, links, 3×2 GFM table template...) as plain text changes. |
| `folders.rs` | The folder tree, moving notes by drag, and what the tree menu opens on (`MenuOn`). `Folder` is the vault's tree in the tree's order (SB-54) with each folder's note count, its subfolders' included (SB-52); `Tree` keeps it on `App::tree` and builds it again only when the vault's `paths` count (a note added or taken out) or its folders change, never for an edit to a note's text. |
| `images.rs` | Adding images to `Attachments/` and linking them at the caret of the active edit sheet or Source editor (preserving indentation and keeping Kanban card images indented inside the card body), into the active Board card/column, or on the map as a new node; downloading web images; the async `320 pt` gallery thumbnail cache (`Images::thumb`); and HTML / Word / Google Docs-to-Markdown paste via `html5ever` + `markup5ever_rcdom` inside `App::paste_content` (stripping `mso-*` boilerplate, `<!--StartFragment-->` wrappers, and normal-weight Google Docs `<b>` wrappers, converting headings, inline marks, links, images, nested lists/tasks, tables, blockquotes, fenced code, and MathML TeX annotations, with `Ctrl+Shift+V` / `App::paste_plain` plain-text paste fallback, `P-MD-05`). |
| `trash.rs` | Trash special folder gallery state (`TabKind::Trash`, `FolderLayout::Trash`), cached Canvas-style preview payloads (`TrashCardPreview` for Markdown notes, locked notes, canvases, images, folders, and files), Find matching, and grid keyboard navigation (`ui/trash.rs` renders the scrollable card grid with hover Restore/Delete `mini_bar` and right-click item menu). |
| `attachments.rs` | Live Attachments Gallery Tab (`TabKind::Attachments`, `P-ATT-01`, `P-ATT-02`, `P-ATT-03`): scans `Attachments/` alongside live `.md` files and `.trash/` `.md` files (`vault::scan_trash_notes`, never flagging or cleaning attachments referenced by trashed notes), indexes unlocked note backlinks (Markdown links/images and wiki embeds with 0-based line numbers, reference counts, and 1-line surrounding Markdown excerpts) cached by `(vault_id, writes, scan_gen)`, parses and caches lightweight image header dimensions and optional EXIF camera/date (`parse_image_details`), filters (`All`, `Images`, `Files`, `Unlinked`) and sorts (`Name`, `Modified`, `Size`) via layout-specific topbar dropdown icon buttons (`MenuOf::AttachmentFilter`, `MenuOf::AttachmentSort`), middle-elides long filenames preserving extensions, marks unreferenced tiles with a quiet `CIRCLE_DASHED` + `Unlinked` `TagBadge`, exposes 2-step `ArmedDestructive` `"Clean unused attachments (N)"` cleanup in both the `Unlinked` filter bar and Settings → Files & links (moving removed files into `.trash/` via `Op::DeleteBatch` with Undo and Trash recovery), powers the `236 pt` right inspector panel (`ui::outline`, with `LINKED FROM · N` jumping straight to the image line in Preview/Source/Map/Board, compact mono `DETAILS`, and the total layout summary `N items · X MB` in the outline footer matching `counts`), exposes `MenuOf::Attachment` right-click/`Shift+F10` context actions (`Preview`, `Open linking note`, `Copy link`, `Show in folder`, `Move to trash`), supports in-gallery Find (`Ctrl+F`, `/`, `n`/`N`/`F3`, dimming non-matches and matching filename, relative path, or linking note names via the shared `find-band`) and Zen mode + Attachments Help sheet (`?`/`F1`) through `LayoutSpec`, and handles arrow/`PageUp`/`PageDown` grid navigation, `Space` shared Lightbox, `Enter` jump to primary linking note, `Ctrl+C` Markdown link copy, and `Delete` to `.trash/` via `Writer` with Undo support. |
| `lock.rs`, `lock_app.rs` | The locked-note format, and the lock actions on `App`: PBKDF2 key derivation runs off the UI thread (`tarn-kdf`, showing `"Locking…"` / `"Changing…"` / `"Unlocking…"` until complete), `LockDialog::Change` re-seals an unlocked note in place with zero plaintext-to-disk exposure, `poll_auto_lock` and `lock_all_notes` re-lock both active and parked Note-mode unlocked notes after `settings.auto_lock_mins` of inactivity (default 15m, configurable in Settings → Files & links) and focus `unlock-pass` when locking the active note, and opening a locked note in any mode auto-focuses `unlock-pass`. |
| `map.rs` | Map mode's model (`docs/reader-writer/behavior/map.md`, decision 0014): the note's `blocks::Doc` as a tree of nodes in preorder. Headings nest by level, list items by their list, and every other block is a leaf. Images on the last lines of a list item's first paragraph, under its text, are a leaf of their own under the item, as if a blank line came before them. Each node keeps its own source lines and its subtree's, a `NodeId` that survives edits elsewhere, its branch colour and its fold directive. The note's `markmap:` front matter options are read here. The map's edits are here too, each a pure function to a `Splice` of whole lines: rename (with the node's prefix and closing kept), add a child or a sibling of a given `NewKind` (with lists renumbered and blank lines matched), with `default_kind` for the kind a place starts with and `kinds` for the kinds it takes, each kept only when the node written there parses as that kind at that depth and no other node changes, delete, the task toggle, the Markdown a copy takes, and `follow`, which finds a node again after a splice. Moves are here as well: `zone`, the rules for where a node may go (a heading moves only among headings and stops at H6, text stays above subheadings), `move_to`, which shifts heading levels, takes the target list's marker and indent and renumbers both lists, `step` for the keys, and `set_level`. `add_block` adds a block such as an image's link, as a paragraph where the place's default would be a heading or a bullet. |
| `map_layout.rs` | Where each shown node sits: a tidy tree in world points, growing the way the note's layout says (`Tree::opts.layout`), built bottom-up in a local frame from each subtree's profile across its branches, so a short branch tucks under a long one. Pure: it takes the tree, the folds (`map_fold.rs`) and a size per node. `Sides` is where the root's branches grow, which the whole tree says and no fold changes. The result, `Laid`, also answers what needs a node's neighbours: the branch into a node (`Laid::branch`), each node's hit cell (`Laid::cell`), the sides a node has fold rings on (`Laid::rings`, one for each of `Laid::sides` on the root) and each ring's hit box, what an arrow key means on a node (`Laid::toward`) and whether two nodes are on one side of Both's root (`Sides::same`, where the Alt+arrow that nests a node stops), the part of a node a drop is on and where its mark draws, the Properties badge's box and the first camera's pan. |
| `map_fold.rs` | A tab's folds (`Folds`, MAP-041): the nodes folded whole, and the one side of Both's root that is folded alone. It holds the rules for what a fold hides, opening the way to a node, and following an edit, so nothing else asks which kind of fold the root has. |
| `map_geom.rs` | The geometry beside one node. A node's place carries the way its branches grow (`Place::dir`). Anything drawn or hit beside a node comes from a `Place` method here (ring, branch start and landing, pill box, cull reach, drop stub, the side a task's box is on, where the keyboard's menu hangs), most of them placed from the middle of a side (`Place::side_mid`) out along its direction (`Dir::axis`), or from `Branch` (the curve, its box and its memo hash), or from a `Laid` method in `map_layout.rs`. Only these two files `match` on `Dir`: a new hit target or mark beside a node asks them, and never works out "right of the node" itself. |
| `map_app.rs` | Map mode on `App`: each tab's `MapView` (camera, folds, selection), the tree and layout cached per text, fonts and folds, what the camera shows (`App::map_mounted`), the camera's glides, the map's keys, and entering and leaving the map with the place kept. It applies `map.rs`'s splices to the note (`App::map_apply`), runs undo and redo from the map, and holds the inline field (`Inline`): what it edits, the note's text when it opened, and the preview text that shows a new node before its first commit, with that node's place, kind and the kinds it takes (`NewNode`). `App::map_show_new` rebuilds that preview when the kind changes, and the add toolbar and its `Ctrl+Alt+0` to `Ctrl+Alt+6` keys call `App::map_pick_kind`. Paste, image inserts, the lightbox, the node menu's anchor and the Properties badge's sheet start here, and the badge's and the `+N` fold badges' geometry, which the view draws and fit takes in (`App::map_extent`). |
| `map_find.rs` | Find on the map (MAP-066): every match of the find bar's query in the nodes' labels and cards' pieces, in the note's order, folded branches included, where a search starts from the selection, and showing the current match. |
| `map_drag.rs` | A drag on a map node (MAP-026): past 6 points it moves the node. It holds the drag's state, the drop zone under the pointer (`App::map_drop_at`, from `map::zone`), and the pan at the canvas's edges, stepped from `App::poll`. A drag on the empty canvas, the root or a footnote pans. |
| `map_motion.rs` | The map's relayout glide (MAP-043): the layout each frame draws (`App::map_drawn`), nodes paired across a change by id, by the splice's moved lines, or by place when a rename changed the id, and grown out of or folded into their parent's fold ring. Nothing glides under reduced motion. |
| `viewport.rs` | Unified 2D viewport & virtualization base shared by Map mode, Canvas mode, and Board (`ViewportBounds`, `CullWindow`, `Camera2D`, `CameraGlide`, `ViewportMotion`, `WheelOutcome`, `ViewportStep`, `ctrl_wheel_factor`, and Chromium's `PhysicsBasedFlingCurve` + `FlingBooster` + Wayland `touchpad_hold` throw engine, matching Rune's built-in scroll views per MAP-033 / RD-27): tracks each view's unscaled local layout rect (`El::on_layout_tx`) alongside its live post-transform window rect (`El::on_drawn_layout_tx`) for exact `window_to_local`/`local_to_window`/`screen_scale` conversion and outer-viewport clipping (`visible_local_rect`, `keep_rect_visible`), computes world-space virtualization bounds (`CullWindow`) for both Canvas and Map, and handles `Ctrl+wheel` zoom-about-pointer, `Shift+wheel` horizontal pan, trackpad swipe coasting, ease-out cubic camera glides, and per-frame live-only stepping from `App::poll_map`, `App::poll_canvas`, and `App::poll_board`. |
| `board.rs` | Board mode's pure model (`docs/reader-writer/behavior/board.md`, decision 0015): `is_kanban_text` front-matter check (`front_matter::raw`), projects `&map::Tree` into heading `Column`s of task-only `Card`s with recursive `subtasks` and `subtask_dots`, maps a drop `Slot` (`SlotParent::{Column, Card}`) to `map::Add` checked by `map::zone` (`slot_add`, `nearest_allowed`, `column_add`), and resolves nested nodes to the deepest visible board item (`item_of`). |
| `board_app.rs` | Board mode state and actions on `App` (`BoardState`, `BoardLayout`, cached `Rc<Board>` per `Rc<map::Tree>`): `kanban-plugin` gating and auto-entry (`sync_mode_for_active_note`, `board_enforce_kanban`), per-note subtask fold state (`expanded` following `NodeId` via `map::follow`), path remapping on rename (`board_remap_path`), entering and leaving Board with selection synced through `MapView::selected`, card click opening the Card Mini Window (`board_open_card`), `board_apply` edits via `App::map_apply_splice`, keyboard navigation across visible cards and unfolded sub-cards (`BRD-025`), keyboard moves (`BRD-026`), card actions (`BRD-027`), right-click card menu (`BRD-028`), Board Find (`board_hits`, unfolding ancestors on jump), outline jump, and clamped empty-board horizontal pan. |
| `board_drag.rs` | Board mode drag state machine (`Hold`, `Held::{Card, Column}`) carrying `TextKey` for stale-hold cancellation (`board_cancel_hold`), pure sign hysteresis and speed-to-tilt rules (`advance_sign`, `tilt_radians`, half-angle for columns, fixed under reduced motion), drop-slot aiming across columns and unfolded subtask containers, settle glide, Esc cancel, and board/column edge auto-scroll with next-frame re-aiming stepped from `App::poll_board`. |
| `theme.rs` | Themes, bundled fonts, text measurements, and non-blocking off-thread system font discovery (`start_system_font_scan` / `system_fonts_loaded` via `rune::text::installed_families`, waking the UI via `waker`, with graceful fallback to bundled fonts when uninstalled or still loading; `P-MD-08`). |
| `motion.rs` | Reduced motion: `TARN_REDUCED_MOTION`, Hyprland's animations setting and the system's, as one gate. Also what `App` needs of motion without reaching into `ui/`: `land_if_keyed`, `slide_panels`, `InputSource` and the scroll springs. |
| `roles.rs` | The preview page's colours and code colours, derived from the active palette (`docs/reader-writer/`, decision 0005), OKLab lightness contrast lifting (`Roles::readable_on`: linear sRGB ↔ OKLab with constant-hue sRGB gamut clipping to preserve vividness at WCAG contrast targets, `P-MD-08`), and the side panels' text colours, made readable on the sidebar (`Roles::panel`, decision 0008). |
| `sample.rs` | The "Field Notes" sample folder and non-destructive `fresh_restore_path` (`Field Notes (sample)`, `Field Notes (sample 2)`, …) so `"Restore sample notes"` never overwrites user edits. |
| `canvas.rs` (`tarn-core`) | JSON Canvas (`Canvases/*.canvas`) pure data model in `tarn_core::canvas`: lossless parse/serialize preserving unknown keys and node types (`CanvasDoc`, `CanvasNode`, `CanvasEdge`, `CanvasProps`), pure content-fingerprint block indexing and resolution for lifted note excerpts (`BlockRef`, `IndexedBlock`, `ResolvedBlock`, `index_note_blocks`, `resolve_block_ref`, `replace_note_lines`, `move_note_lines`), and zero-dependency PDF page-count scanner (`scan_pdf_page_count`). |
| `note_view.rs` | Multi-instance live note view host (`ViewId::{Primary, Card, Peek, Beside, Sheet}`, `ViewScope`, `ViewSlot`, `NoteViewStore`): stores full `Reader`, `MapState`, `BoardState`, `WysiwymState`, and an independent per-view Source `TextEdit` (`ViewSlot::source_edit`) per live view so the main window, canvas note cards, modal Peek, Open-beside split pane, and the edit sheet's Edit view all render through the single canonical view builders (`ui::board::board`, `ui::map::canvas`, `ui::preview::preview`, `ui::wysiwym::wysiwym`, `ui::editor::source`) via `App::in_view` and prefixed element keys (`ViewScope::vk`), with zero parallel `_in` builders. Owns the single canonical note-text replacement path (`App::sync_note_text_across_views`), plaintext/editor purge (`App::purge_note_editors`), and per-view path remapping (`App::remap_view_slots_note_path`). |
| `canvas_app.rs` | Infinite canvas controller on `App` (`CanvasState`, `CanvasCamera`, `CanvasDrag`, `CanvasUndo`, `CanvasTool`, `CanvasShow`, `CanvasPlay`, `CanvasNodeStyle`, `CanvasLayerOp`, `CanvasFormatSub`): pan/zoom/auto-fit/minimap navigation, card selection/move/resize/snap/duplicate/z-order layers (send to back/backward, bring forward/to front, including group member units)/undo, path-aware line-up, wider-view neighbour pushing, modal Peek & Open-beside, block/section/selection lifting & put-back/move, pulling Board cards onto canvas as lifted blocks and Map branches as live branch-only Map cards, right-click open-link-on-canvas with connection, frameless-by-default text cards with optional frame and floating `mini_bar` + sub-`mini_bar` formatting/layers/actions (flipping above when near the bottom edge), stickies/shapes/freehand pen/scenes/links & sketchy style toggle, story paths (add/remove/splice/clear)/play/prose export, nested canvas navigation stack with cycle guard, nearby notes & live folder/tag/search piles, and PNG export to `Attachments/`. |
| `sync/` | Sync. See above. |
| `mcp.rs` | The MCP server (notes, folders, links, tags, and canvases: `list_canvases`, `read_canvas`, `create_canvas`, `update_canvas`, shared with `cli.rs`). |
| `ui/` | One builder file per part of the window: `editor`, `attachments` (the live `Attachments/` Gallery Tab: layout-specific topbar Filter and Sort dropdown icon buttons, outline-footer item/size summary, centered column-scrollable `220 pt` `4:3` Canvas-card grid reused from `ui/trash.rs` with hover quick-action `mini_bar`, native throw/floating thumb matching Preview, right-click `MenuOf::Attachment` context menu, and filename-only `Highlight::spatial` selection), `preview` (rendering Markdown blocks, WCAG-checked `==highlight==`/`<mark>`, `~sub~`/`^sup^`, `<kbd>` keycaps, collapsible `<details>` disclosures, and `rune-mermaid` diagram cards in `preview/mermaid.rs` with Source/Diagram toggle, zoomable `MiniCard` modal, and clean code fallback, drawn bare off the page, as in the Card Mini Window, and as source on board cards and inside the map's quote, alert and details cards while `Cx::diagrams` is off there; a Mermaid node on the map draws its diagram in `map/card.rs`), `map` (the map canvas, with its cards in `map/card.rs`, the image lightbox in `map/lightbox.rs` and the layout picker in `map/layouts.rs`), `board` (Board mode's columns, cards, tilted drag/settle overlay and dashed drop slots, reusing `ui::map::block_card` and `ui::components`), `canvas` (infinite canvas viewport, live embedded note cards via `ui::note_view::note_view_in`, groups, edges, lifted cards, stickies/shapes/ink/scenes/links/PDF cards/nested canvases/live piles, Peek & Beside views, Play HUD, and responsive toolbar/overview/zoom HUD), `note_view` (single dispatch wrapper routing `ViewId` + layout + bounds into the canonical `board`/`map`/`preview`/`wysiwym`/`editor` builders), `sidebar` (a folder: the top bar and footer in `mod`, the shelf and the vault with their labels and handle in `sections`, the shelf's two-row tabs, their drag, Alt+arrow moves and Delete, and the outline a click on the active tab folds out under it, its H1s one entry each (`App::outline_out`, folded again once another tab is active), in `shelf`, the tree in `tree`, search's results in `results`: Titles, Text and Tags, and for a whole tag its notes, read from `App::results`, which asks `search::Cache` and so scans nothing on a frame where the query and the notes are unchanged; the list and each row are a `rune::memo`, so a frame that changes nothing they draw reuses them, and an edit to one note builds that note's row alone; and in `parts` the two-row row and the section label the shelf and the results share. The footer's tags button puts "#" in the field (`App::toggle_tags`)), `outline`, `palette`, `titlebar`, `welcome`, `gallery` (live native Rune component gallery opened by `tarn --components` or `--scene components` via `Screen::Components`, showcasing canonical `ui/components/` specimens, all `Elevation` tiers, `Highlight`, and an interactive Light/Dark/System theme switcher, `P-ENG-08`), `lock`, `trash`, `settings`, `settings_sync`, `settings_mcp`, plus `tokens` (shared spacing, concentric radii, control heights, interaction opacities, motion durations, theme-aware `Elevation` shadows, and `Zone` contrast helpers), `components/` (one module per shared component: `button`, `icon_button`, `input`, `choice`, `switch`, `segmented`, `highlight`, `kbd` (split `20 × 20 pt` rounded-square `Inter Variable` Medium keycaps with uniformly margined geometric SVGs in `ui/icons.rs`), `badge`, `mini_bar`, `mini_card`, `dialog` with `dialog_frame`, `popup_frame`, `bloom_pos`, `bar_edge` and `faded`, `tooltip`, `chrome`, `canvas_overview`, and `connection_dot`), `reader` (the find bar, help sheets of both modes, toasts, progress line and reloaded mark), `sheet` (the edit sheet's modal scrim and card, its context boxes drawn by `preview::context`), `panel`, the side panels' shared type and spacing from omarky's outline panel (decision 0008), and `styles`, the chrome's, Map's, and Board's Linear Inter Variable and UI monospace text styles (`PAGE-09`: `Inter Variable` with weights `300/400/510/590`, 14-step size scale `10..72`, banded tracking, and `'cv01' 1, 'ss03' 1, 'zero' 1` plus `'tnum' 1` for tabular figures; UI monospace `Berkeley Mono` when installed locally, falling back to bundled `JetBrains Mono`, at weight `400`, sizes `12`/`14`, `1.40–1.71` line height, `-0.013em` tracking, and `'cv01' 1, 'ss03' 1` plus `'liga' 0, 'clig' 0, 'calt' 0` for code, used for keycaps, literal metadata, Map zoom HUD, and code in Kanban/Map; `panel_font` defaults to Inter Variable and switches navigation and tooltips to system monospace when set to `mono`, while Preview and Source editor fonts stay untouched; one caption style whose ink reads at 4.5:1 on every panel and dialog, and one popup style for the toast, its Undo and the notice; a test keeps other families out of `ui/`). Also `icons`, the Phosphor Icons used across the chrome and the reader page. `menu` draws Tarn's in-app menus, each an open layer (`crate::layer::Menu`): the folder's menu, the tree's, the editor's right-click menu (WR-135), which sends Ctrl+X, C or V to its field, the preview's block menu (RD-68), the map's node menu (MAP-062) and the board's card menu (`MenuOf::BoardCard`, BRD-028); the editor's is attached only where Rune has no native menu (`editor::with_edit_menu`). `layer` puts every open layer on its plane (see Layers). `lists` makes the side panels' lists work from the keyboard (see State and view). `focus` gives panes, stops and the note's anchor what the focus model needs (see Focus). `preview` draws the reader page from `blocks.rs` and `page.rs`, with lists, code, tables and front matter in `preview/` (top file front matter is classified by `front_matter::classify` / `blocks::front_matter_model` — lifting `title` to the note heading without listing or counting it, collapsing by default to tags + first ISO date + hidden count, and adapting between a `176 pt` right-aligned left margin rail with a `24 pt` gap when `margin_left >= 200 pt` (`page::FRONT_RAIL_THRESHOLD`, never shifting the text column) and inline `28 pt` property rows outdented `8 pt` between heading and body otherwise, preserving per-tab expand state in `Reader::fm_expanded` and keyboard-instant `Reader::fm_toggle_source`; Preview `Typeset` layout keeps its bare-paper Latin Modern colophon; fenced code blocks taller than `24` lines (`CODE_COLLAPSE_LINES`) collapse by default behind a quiet bottom fade and a `"Show N more lines"` hairline footer bar (`Reader::code_expanded`, auto-expanding on Find hits in the hidden tail while preserving full-source Copy), and code blocks expose a per-block `Wrap` toggle (`Reader::code_wrapped`, `mini_toggle`) next to `Copy` in their hover `mini_bar` in both Preview and Map cards (`P-PRV-07`); Preview tables keep auto-numeric tabular alignment and hairline frames while adding sticky `thead` inside tall scrollable tables, native `El::scroll_fade` strictly on horizontal overflow, and a hover/focus-revealed top-right `mini_bar` with `Copy ⌄` (`Markdown`, `CSV`, `TSV` via `blocks::Table::serialize` and `MenuOf::TableCopy`) and `Expand` opening a full-width scrollable table inside `MiniCard` via `Layer::Table`; hovering a `[^1]` footnote superscript or `[[wikilink]]` (`120 ms` dwell, `160 ms` exit grace via `reader::Bloom` stepped in `App::poll_bloom`) or pressing `Space` while focused blooms an in-place `popup_frame` card (`preview::bloom_card`, `12 pt` padding, `max_w = 360 pt`, `2 pt` left quote rule, prose-font excerpt, flipping leftward near the right viewport edge via `components::bloom_pos`, showing `"Locked note"` for sealed targets, jumping via `go_anchor`/`open_link` on title/external-arrow click, and closing instantaneously on `Esc` without losing link focus, `P-PRV-05`). `editor` draws the writer: one styled text field in the same column rule as the page, measured in the source font, with omarky's round blinking caret (`editor::writer_caret`, also used by the edit sheet), marks hung in a gutter left of the column through upstream `rune::LineLayout` per line (`writer::Styled::hang`, `writer::line_layouts`, decision 0004), the scroll thumb and progress line drawn from the scroll through live values, and fade bands at the sheet's top and foot that let presses through (`El::inert`). While a toast or the notice shows in Source or Preview, `reader::toast_band` lays an invisible layout anchor at the note area's foot (`reader::band_h`, with no painted backdrop so only the floating pill and its elevation shadow show), and the top of the view keeps the toolbar's room (RD-104). All band lifts, deferred caret reveals, end-room release and find-match placements go through `reveal::Reveal` on `Reader::reveal` (`App::poll_reveal`). The band reports its layout (`App::band_laid_out`): when it appears or grows, the caret's line, or else the current find match, glides above it after one settle frame unless a hand moved the page in the last tenth of a second or does so before that frame. The page's scroll handler in both modes (`ui::editor`'s `doc_scroll`) feeds `reveal::ScrollSignal` from `rune::scroll_watch_state`, separating genuine pointer/wheel/touchpad hand scrolls from synchronous editor `follow_caret()` moves, so a band that shows mid-scroll moves nothing and that scroll arrives whole (NOTCHTOAST), while saving right after typing still lifts the caret cleanly. When a lift was deferred by hand scrolling, the next editor keystroke glides the caret smoothly above the band (`ui::reader::caret_reveal`, `App::reveal_caret`) rather than snapping. The caret comes from the view (`Cx::caret`). The match, in either mode, is where the page lays out its keyed highlight (`Cx::layout`), less the scroll, so a match moves only when its own line is in view and under the band, whatever its block does. A match that cannot fit between the top band (`editor::match_roof`) and the toast's band is centred instead. While the band shows, the page's room after its last line is at least the band's height (`page::end_room`), so the last line can come above it. When the band shrinks or goes, `reveal::Reveal::poll` takes that room back a little each frame, so a view at the page's end rides down with the page's end and never steps. Otherwise a band that shrinks scrolls nothing back. The toast, its Undo and the notice are one family of pills that share one place at the note area's foot (`reader::foot_row`), centred in the part no drawer covers. Each is laid out from its measured text in that room (`rune::text::measure`): the toast with Undo gives up its parts in a fixed order (`reader::undo_fit`), and a long notice wraps (`reader::notice_fit`). |

## Tests and tools

- All tests live outside Rust and drive a single compiled `tarn` binary (`desktop/target/fast/tarn` or `desktop/target/debug/tarn`) through its public CLI, MCP, headless `--script`/`--tree`, and persistent `tarn probe-worker` (reusing one headless `Gpu`, pipeline cache, and font table per worker across isolated cases) interfaces. No Rust `#[test]` or `#[cfg(test)]` blocks exist in the workspace.
- `cd desktop && ./dev test` automatically rebuilds `target/fast/tarn` when sources are newer (`TARN_NO_REBUILD=1` skips) and runs `desktop/tests/run.py`, which executes six independent external suites (linked git worktrees automatically share the main repo's `desktop/target` via `CARGO_TARGET_DIR`):
  1. `desktop/tests/lint.py` — static architecture, design-system, Escape-key, modal/chrome, and surface/color guardrails (`no_rust_unit_tests`, `tarn_core_ui_free`, `layer_boundaries`, `ui_guardrails`, `component_contracts`, `hygiene_guardrails`, `escape_key_discipline`, `modal_and_chrome_contracts`, `surface_and_color_contracts`).
  2. `docs/reader-writer/tools/check-specs.py` — spec consistency check.
  3. `tools/agent-eval/check.py` — end-to-end CLI (`ls`, `outline`, `read`, `search`, `edit`, `move`, locked notes, `tarn://`, standalone Note-mode targets) and MCP JSON-RPC stdio + security boundary checks.
  4. `desktop/tests/component_fsm.py` — parallel external finite-state-machine checks across every canonical component module in `desktop/src/ui/components/`.
  5. `desktop/tests/invariants.py` — parallel universal behavioral, contrast, geometry, scroll/reveal physics, and Map/Board invariant checks driven over `tarn probe-worker`.
  6. `desktop/tests/cases.py` — parallel headless behavior cases (`desktop/tests/cases/**/*.case`) replaying real user input through `desktop/tests/probe.py` in isolated temporary homes and vaults (`-j` / `TARN_TEST_JOBS`, default 4), driven over persistent `tarn probe-worker` processes for non-realtime cases.
- `tools/bug-replay/replay.py` (scheduled nightly in `.github/workflows/bug-replay.yml`) replays historical bug patches from `tools/bug-replay/patches/` in an isolated worktree and fails if any check stops catching its bug. See [`BUGS.md`](BUGS.md).
- `./dev check` is the step to repeat while editing, `./dev build` builds the single fast binary once, and `./dev test <filter>` runs matching behavior cases against it. `desktop/README.md` has the full loop.
- `cargo run -- --snap shot.png` renders one frame without a window. `--scene` picks a scene
  from `main.rs`, and `--script events.json` plays input first.
- `desktop/ref/*.rects.txt` are element boxes from Chromium renders of the design prototype.
  They are the reference for pixel comparisons.

## Why it is built this way

These reasons come from the commit history and the READMEs. Most commits say what was
decided, not why. Each point says how sure it is.

- **Plain files, settings outside the folder.** Stated in the README: "Each note is a `.md`
  file on your disk, so any other app can open it", with "no database, no import step and no
  lock-in". The settings stay in the config folder, so a notes folder holds only the user's
  files.
- **Browser prototype lineage.** The desktop app was first ported from the browser prototype
  in `design/`. `md.rs` says it is "a port of the design prototype's logic, so the results
  match it line for line".
- **Chromium as the reference.** Confirmed: `desktop/ref/` holds Chromium renders of the
  design, used for pixel comparisons. That is why the desktop code copies details of how
  Chromium measures text, such as `line-height: normal`. Why the design was made in a browser
  is not recorded.
- **Patched winit in the Rune fork.** Confirmed. Tarn no longer carries its own
  `desktop/vendor/winit` tree: upstream Rune handles Wayland file drops natively via
  `wl_data_device`, and `overp0werj0int/rune`'s `vendor/winit` carries the touchpad
  pinch binding (`zwp_pointer_gesture_pinch_v1`, sent as `PinchGesture` for map zoom in
  `seat/pointer/pointer_gestures.rs`) beside its hold gesture, scroll event timestamps,
  and Chromium-matched 12-point-per-unit touchpad scroll scaling (decision 0012).
  `desktop/Cargo.toml` pins `winit` to the same Rune fork revision as `rune`.
- **Storage the user owns.** The docs say "object storage that you control", with optional
  encryption so "the store sees no note names and no note text". Privacy and having no
  server to run are the likely reasons, but they are not written down. Other options, such as
  git or a hosted server, are not discussed anywhere.
- **Locked notes stay `.md` files.** Confirmed in the commit that added them: "The file on
  disk, search, the link index and sync see only the sealed text." Keeping it a `.md` file
  probably means that the folder model and the sync engine need no special case. That part is
  inferred.
- **Fresh nonce on every locked-note edit.** Locked notes are sealed again with a fresh nonce
  on every edit, so each save writes new bytes and an "On save" sync uploads the note each time.

## Rules for changes

- When the sync format or locked-note format changes, update `SYNC.md`, its test values, and
  the external behavior cases (`desktop/tests/cases/`) and `tools/agent-eval/check.py`.
- Keep disk writes off the UI thread. Send an `Op` to the `Writer`.
- Keep `ui/` builders free of side effects. Change state in closures and `App` methods.
- Desktop UI must respect the design system in `ui/tokens.rs`, `ui/styles.rs`, and `ui/components/`. Reuse existing components in layout views; only add a new component when a genuinely distinct component type is needed, and build it as its own module under `ui/components/` composed from shared tokens and basic components. Update `design/system/` (`python3 design/system/build.py`) when tokens or components change.
- Never put plain text of a locked note into `vault.files`.
- Nothing of Tarn's own goes into a notes folder, except `.trash`, `Attachments/` and `Canvases/`.
- Docs in this repository use short, plain sentences. Follow the style of the READMEs.

## Inspiration & Acknowledgements

Tarn is derived from [Quire](https://github.com/bjarneo/quire) (MIT, `Copyright (c) 2026 The Quire
authors`), and its reader and writer are adapted from omarky. The format identifiers that still
say `quire` (see [`SYNC.md`](SYNC.md)) come from that history.
