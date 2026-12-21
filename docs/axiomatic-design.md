# Tarn axiomatic design analysis

This document extracts Tarn's Functional Requirements (FRs) and Design Constraints (Cs) from the repository specifications (`README.md`, `SYNC.md`, `ARCHITECTURE.md`, `docs/reader-writer/`, and `design/system/DESIGN.md`), maps each FR to its Design Parameter (DP) in the desktop codebase, and analyzes the design matrix `[A]` where `{FR} = [A]{DP}` under MIT Axiomatic Design (Nam P. Suh).

In Axiomatic Design, an uncoupled design has a diagonal matrix and a decoupled design has a lower-triangular matrix. Entries above the diagonal (upper-triangular couplings) mean changing a downstream DP forces changes in an upstream FR.

## Functional requirements

### Top-level FRs

| ID | Functional requirement (solution-neutral) | Spec trace |
| --- | --- | --- |
| FR1 | Manage and persist local note collections and standalone note files | `README.md`, `ARCHITECTURE.md`, `decisions/0011`, `decisions/0013`, `behavior/sidebar.md` |
| FR2 | Author plain Markdown source with live visual formatting and structural editing | `behavior/writer.md` (`WR-01` to `WR-225`), `decisions/0004`, `decisions/0010` |
| FR3 | Render and read Markdown notes as a typeset page with targeted editing | `behavior/blocks.md`, `behavior/page-and-typography.md`, `behavior/reader.md`, `behavior/edit-sheet.md`, `decisions/0009`, `decisions/0012` |
| FR4 | Visualize and restructure notes spatially as a mindmap or kanban board | `behavior/map.md` (`MAP-001` to `MAP-089`), `behavior/board.md` (`BRD-001` to `BRD-035`), `decisions/0014`, `decisions/0015` |
| FR5 | Navigate, search, link, and command across the workspace | `behavior/sidebar.md` (`SB-57` to `SB-105`), `behavior/keymap.md` (`KEY-01` to `KEY-229`), `decisions/0003`, `ARCHITECTURE.md` |
| FR6 | Protect individual notes with per-note password encryption | `SYNC.md` (Locked notes), `ARCHITECTURE.md`, `MAP-015`, `SHEET-112`, `BRD-001` |
| FR7 | Synchronize note folders across devices through user-owned object storage | `SYNC.md`, `README.md`, `ARCHITECTURE.md` |
| FR8 | Expose workspace notes to external AI tools over MCP under user policy | `README.md`, `ARCHITECTURE.md`, `desktop/src/mcp.rs` |
| FR9 | Adapt visual appearance, accessibility, and desktop theme integration | `design/system/DESIGN.md`, `behavior/page-and-typography.md`, `decisions/0005`, `decisions/0008`, `decisions/0012` |

### Second-level FR decomposition

- **FR1.1** Open and switch between folder-scoped vaults and isolated single-file notes without cross-contaminating folder state (`decisions/0011`).
- **FR1.2** Create, rename, organize, move, soft-delete, and restore or purge notes and folders with undo (`SB-44` to `SB-56`, `SB-106` to `SB-115`).
- **FR1.3** Persist edits atomically off the UI thread and reconcile external disk changes while keeping unsaved local edits (`WR-02`, `RD-01` to `RD-19`, `MAP-068`).
- **FR1.4** Maintain ordered open-note tabs, per-folder session state, and per-note view state (`decisions/0013`, `SB-13` to `SB-32`).
- **FR1.5** Store, link, download, and display local and remote image attachments (`BLK-70` to `BLK-75`, `MAP-046` to `MAP-048`).
- **FR2.1** Edit exact Markdown bytes while painting live formatting spans and hanging structural marks outside the buffer (`WR-01` to `WR-26`, `decisions/0004`).
- **FR2.2** Run inline and structural Markdown edits from keyboard shortcuts and the formatting toolbar (`WR-27` to `WR-78`, `decisions/0010`).
- **FR2.3** Provide active-paragraph focus, typewriter scrolling, Zen mode (including left-edge hover Open Tabs switcher), and live word count (`WR-79` to `WR-94`, `WR-188` to `WR-223`).
- **FR2.4** Keep one per-note undo and redo history across source typing and structured edits from Preview, Map, and Board (`WR-03`, `MAP-013`, `SHEET-045`, `BRD-027`).
- **FR3.1** Parse Markdown, front matter, tables, tasks, alerts, footnotes, galleries, wiki links, tags, and code fences into a source-mapped block tree (`BLK-01` to `BLK-102`).
- **FR3.2** Lay out the reading page with calibrated typography, measure, vertical rhythm, and foldable heading sections (`PAGE-01` to `PAGE-89`, `BLK-102`).
- **FR3.3** Scroll and jump across long notes with Chrome-matched flings, reading progress, live outline tracking, and preserved scroll position (`RD-10` to `RD-50`, `decisions/0009`, `decisions/0012`).
- **FR3.4** Tick tasks, follow links, copy block source, and edit a block or section in a conflict-checked sheet (`RD-62` to `RD-79`, `SHEET-001` to `SHEET-113`).
- **FR4.1** Project note hierarchy into a multi-direction tidy mindmap with rich nodes, block cards, branch folding, pan, zoom, and lightbox (`MAP-001` to `MAP-011`, `MAP-032` to `MAP-055`, `MAP-079`).
- **FR4.2** Apply structure-preserving mindmap mutations (rename, add, delete, drag/key move, level shift, paste, image insert) as minimal line splices (`MAP-012` to `MAP-031`, `MAP-084`).
- **FR4.3** Project `kanban-plugin` notes into columns, cards (with stripped edge-tag footers), recursive foldable subtasks, tag filters, swimlanes, folded-column dock, and card preview or edit mini-windows (`BRD-001` to `BRD-013`, `BRD-027`, `BRD-033`, `decisions/0015`).
- **FR4.4** Reorder and transfer board cards, subtasks, and columns by drag-and-drop, keyboard moves, or move menus through shared Markdown splices (`BRD-014` to `BRD-028`).
- **FR4.5** Select and operate on multiple Kanban cards, Kanban columns, or Mindmap nodes atomically via keyboard extension, modifier clicks, marquee area selection, stacked drag-and-drop, and single-undo batch splices (`BRD-035`, `MAP-076`, `decisions/0016`).
- **FR4.6** Tag one or more Kanban cards in a single pass via a `Ctrl+K`-style input multiselect picker (`t`, `KEY-246`) with `Board` / `All notes` split results and `Tab` completion.
- **FR5.1** Index and follow `[[wiki links]]`, `#heading` anchors, `#tags`, and backlinks, and rewrite inbound links on rename (`RD-62` to `RD-66`, `SB-78` to `SB-80`).
- **FR5.2** Search vault titles, text, and tags incrementally, and find matches inside the active note across all four modes (`SB-57` to `SB-77`, `RD-52` to `RD-61`, `WR-114` to `WR-125`, `MAP-066`, `BRD-030`).
- **FR5.3** Open commands, fuzzy-open or create notes, and search or run mode shortcuts (`RD-86` to `RD-91`, `RD-105`, `MAP-063`).
- **FR5.4** Route keyboard input, pane focus, and stacked modal or light overlays through one conflict-checked, customizable keymap (`decisions/0003`, `KEY-01` to `KEY-229`).
- **FR6.1** Lock, unlock, re-key, relock, and decrypt individual `.md` notes using PBKDF2-HMAC-SHA256 and AES-256-GCM (`SYNC.md`).
- **FR6.2** Keep unlocked plaintext ephemeral in memory and auto-relock after inactivity (`SYNC.md`, `ARCHITECTURE.md`).
- **FR7.1** Reconcile notes, images up to 50 MB, folders, and remote trash deletions via three-way comparison against S3, GCS, and Azure Blob (`SYNC.md`).
- **FR7.2** Save concurrent remote edits as deterministic conflict copies with inline diff and resolution (`SYNC.md`, `ARCHITECTURE.md`).
- **FR7.3** Encrypt remote manifests, objects, and hashed object names client-side with verified credentials and bounded retries (`SYNC.md`).
- **FR8.1** Serve note read, search, backlink, and write tools over CLI stdio or loopback HTTP (`desktop/src/mcp.rs`).
- **FR8.2** Enforce read-only default, per-tool switches, path checks, live settings reload, and locked-note refusal (`desktop/src/mcp.rs`).
- **FR9.1** Derive page, panel, and syntax color roles from built-in themes, custom accents, and live Omarchy themes (`decisions/0005`, `PAGE-32` to `PAGE-53`).
- **FR9.2** Configure appearance, editor, files, sync, MCP, and keybindings in Settings (`store.rs`, `ui/settings*.rs`).
- **FR9.3** Meet WCAG contrast floors, keyboard operability, minimum target sizes, and reduced-motion rules (`DESIGN.md`, `MAP-073` to `MAP-075`, `decisions/0008`, `decisions/0012`).

## Design constraints

| ID | Constraint | Rules and thresholds |
| --- | --- | --- |
| C1 | Plain `.md` files and clean folders | UTF-8 `.md` files with `\n` line endings. No database. Only `.trash/` and `attachments/` inside a vault. App state stays in `~/.config/tarn/`. |
| C2 | Single source of truth in Markdown | Live formatting is paint-only. Map, Board, and Edit Sheet splice minimal line ranges and leave untouched lines byte-identical. |
| C3 | Off-UI-thread disk I/O and KDF | UI thread never writes to disk. All writes flow through `tarn-writer` with temp-file rename and `Op::Barrier`. PBKDF2 runs on `tarn-kdf`. |
| C4 | Pure view builders | `ui/` builders read `&App` and mutate state only inside event closures or `App` methods. |
| C5 | Locked-note plaintext isolation | Plaintext never enters `vault.files`, disk, search, backlinks, sync plaintext, or MCP. `%QUIRE-LOCKED-NOTE v1`, 600k PBKDF2 iterations, fresh 12-byte nonce per save. |
| C6 | Open `SYNC.md` wire contract | Sync and locked-note changes must preserve `SYNC.md` wire format compatibility and update its test vectors. |
| C7 | Native offline GPU stack | Single Rust desktop binary on pinned `overp0werj0int/rune` (`tarn/dev`) with no hosted backend. |
| C8 | Design system guardrails | Two chrome font families. Tokens in `ui/tokens.rs` and `ui/styles.rs`. Reuse `ui/components/`. Structural unit tests enforce rules. |
| C9 | Accessibility and reduced motion | Text contrast at least 4.5:1 (`error_line` 5.0:1). Graphic contrast at least 3.0:1 (3.1:1 on map and board). Targets at least 24x24 pt. Single reduced-motion gate in `motion.rs`. |
| C10 | Frame-time budgets | Reader scroll under 1 ms mean and 16 ms worst. Writer typing under 8 ms at 1k lines and 16 ms at 3k lines. Map 2k nodes under 50 ms initial and 16 ms pan/zoom/edit. Board 2k cards drag under 16 ms. |
| C11 | Scope boundaries | Deferred features in `docs/reader-writer/TODO.md` stay out of scope. Note mode refuses folder, sync, MCP, and `state.json` mutations. |
| C12 | Verification discipline | `check-specs.py`, unit tests, `cases.py` behavior cases, and `sync/tests.rs` must pass. |

## Pre-refactor design matrix (commit `2f073d6`)

Ordering DPs from foundational layers (left) to presentation (right):

- **DP0**: Pure domain models (`md`, `blocks`, `map`, `map_fold`, `map_layout`, `board`, `writer`, `format`, `search`, `keymap`, `reveal`)
- **DP1**: Vault, Writer thread, Store, Watcher, Images (`vault`, `store`, `watch`, `images`, `folders`)
- **DP2**: Lock & Crypto (`lock`, `lock_app`)
- **DP3**: Sync & MCP (`sync/*`, `mcp`)
- **DP4**: Source Writer (`writer_app`)
- **DP5**: Preview Reader & Edit Sheet (`reader`, `sheet`)
- **DP6**: Mindmap (`map_app`, `map_drag`, `map_find`, `map_motion`, `map_throw`)
- **DP7**: Kanban Board (`board_app`, `board_drag`)
- **DP8**: Window Shell (`layer`, `focus`, `keys`, `commands`, `help`)
- **DP9**: Presentation (`ui/*`, `theme`, `roles`)

`X` marks a diagonal dependency. `L` marks an allowed lower-triangular dependency. `U` marks an **upper-triangular violation** (a lower layer depending on a higher layer).

| FR / Layer | DP0 | DP1 | DP2 | DP3 | DP4 | DP5 | DP6 | DP7 | DP8 | DP9 |
| --- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **L0 Pure Models** | **X** (`md`<->`blocks`, `map_fold`<->`map_layout`) | . | . | . | . | . | . | . | . | . |
| **L1 Vault & IO** | L | **X** | U (`folders` mutates `unlocked`) | U (`folders` calls `sync_after_save`) | U (`folders` mutates `edits`) | . | U (`folders` calls `drop_map`) | . | U (`folders` calls `focus`) | . |
| **L2 Lock** | L | L | **X** | . | U (`lock_app` mutates `edits`) | . | . | . | U (`lock_app` mutates `layers`) | U (`ui::lock::PASS`) |
| **L3 Sync & MCP** | L | L | L | **X** | U (`sync/app` mutates `edits`) | . | U (`sync/app` calls `map_reloaded`) | . | . | U (`sync/mod.rs` imports `ui::settings_sync::PROVIDERS`) |
| **L4 Source** | L | L | L | . | **X** | U (`writer_app` mutates `reader.find` 47x) | U (`writer_app` reads `map.inline`) | . | . | U (`ui::editor::paragraph_styles`, `FIND_REPLACE_H`) |
| **L5 Preview & Sheet** | L | L | L | . | L | **X** | U (`page_folds` uses `MapView::folds`; `sheet` calls `map_replace`) | U (`Sheet::card`, `board_hits`, `board_jump`) | U (`sheet` calls `layer`) | U (`ui::reader::find_slot_h`) |
| **L6 Mindmap** | L | L | L | . | L | L | **X** | U (`map_app` imports `board`, calls `board_click`/`board_reloaded`/`board_follow_expanded`, reads `board.back`) | U (`map_app` reads `layers`, `keys::handler`) | U (`ui::MapSizer`, `ui::styles::note`, `SIDEBAR_W`, `OUTLINE_W`) |
| **L7 Board** | L | L | L | . | L | L | L | **X** | U (`board_app` reads `layers`) | U (`ui::tokens::space`, `motion`, `tags_menu_open` bypass) |
| **L8 Window Shell** | L | L | L | L | L | L | L | L | **X** (`keys`<->`focus`<->`layer`) | U (`ui::editor::follow_link_at_caret`, `ui::tokens::motion`) |
| **L9 Presentation** | L | L | L | L | L (`ui/board` & `ui/map` call `writer_app::find_in`) | L | L | L | L | **X** (`ui/sheet` -> `ui/preview::item_content_blocks`; per-frame `doc()` & `conflict_origin` scans) |

### Highest-impact upper-triangular violations targeted in this cycle

1. **Pure model cycles in L0**: `md.rs` imports `blocks::front_matter` while `blocks.rs` imports `md.rs`; `map_fold.rs` imports `map_layout::Sides` while `map_layout.rs` imports `map_fold::Folds`; `find_in` lives in `writer_app.rs` instead of a pure text-search module; `item_content_blocks` lives in `ui/preview.rs` instead of `blocks.rs`.
2. **Engine and controller inversions into L9 (`crate::ui::*`)**: `sync/mod.rs:50` reads `ui::settings_sync::PROVIDERS`; `app.rs:1036` and `keys.rs:485` call `ui::editor::follow_link_at_caret`; `lock_app.rs` imports `ui::lock::PASS`; `app.rs` calls `board_drag::write_probe_state` every poll tick.
3. **L6 Mindmap coupled upward to L7 Board**: `map_app.rs` imports `crate::board`, checks `Mode::Board`, reads `self.board.back`, and calls `board_click`, `board_follow_expanded`, and `board_reloaded`. Board is a downstream projection of Map and must sit strictly below Map in the dependency order.
4. **Duplicated cross-mode mechanisms causing live drift**:
   - Escape notice dismissal (`reader.rs`, `map_app.rs`, `board_app.rs`) clears `notice` without clearing `notice_open`.
   - Scattered mode toggle whitelists (`layer.rs:547`, `focus.rs:179`) missed `board.settings`, `board.toggle-sidebar`, and `board.toggle-outline`.
   - External file ingestion is duplicated in `app.rs::apply_outside_changes` and `sync/app.rs::apply_sync` (`sync/app.rs` misses `note_reloaded` and `board_enforce_kanban`).
   - Folder rename (`folders.rs:399`) updates 8 per-note maps but misses `Reader::positions` and all 10 `BoardState` per-note maps.
   - Mode undo (`reader_undo`, `map_undo`, `board_undo`) and Preview landing (`writer_app`, `map_app`, `board_app`) are duplicated 3 times each.
5. **Axiom 2 (Information content / structural load)**:
   - `desktop/src/main.rs` mixes 161 lines of entry code with 10,633 lines of inline tests.
   - `desktop/src/ui/board.rs` packs 2,212 lines with 6 repeated view patterns.
   - Per-frame redundant work (`active_is_kanban` triggering `pulldown-cmark` on every Source keystroke, `PalMode::Search` bypassing `search::Cache`, uncached `board::build` and `Roles::panel`, per-frame `conflict_origin` and LCS `line_diff`, `highlight` cache-hit clones, `format!("{:?}", v.p)` memo keys, idle polling in `watch_theme` and `mcp::serve_http`).

## Post-refactor design matrix (branch `night/board-run-2026-12-01`)

After the lower-triangular decoupling passes and structural guardrails (`desktop/src/arch_tests.rs`), the resolved entries are marked `OK` (eliminated upper-triangular edge) and remaining structural follow-ups are kept visible as `U`.

| FR / Layer | DP0 | DP1 | DP2 | DP3 | DP4 | DP5 | DP6 | DP7 | DP8 | DP9 |
| --- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **L0 Pure Models** | **X** (`OK`: `front_matter`, `map_fold::Sides`, `md::find_in`, `blocks::item_content_blocks`, `page` chrome metrics, `writer::paragraph_styles`, `motion` constants) | . | . | . | . | . | . | . | . | . |
| **L1 Vault & IO** | L | **X** | U (`folders` via `App::remap_note_path`) | U (`folders` calls `sync_after_save`) | U (`folders` via `App::remap_note_path`) | . | U (`folders` via `App::remap_note_path`) | . | U (`folders` calls `focus`) | . |
| **L2 Lock** | L | L | **X** | . | U (`lock_app` mutates `edits`) | . | . | . | U (`lock_app` mutates `layers`) | `OK` (`focus::UNLOCK_PASS`) |
| **L3 Sync & MCP** | L | L | L | **X** | `OK` (`sync/app` uses `App::ingest_external_note`) | . | `OK` (`sync/app` uses `App::ingest_external_note`) | . | . | `OK` (`sync::PROVIDERS`) |
| **L4 Source** | L | L | L | . | **X** | U (`writer_app` uses `reader.find`) | U (`writer_app` reads `map.inline`) | . | . | `OK` (`writer::paragraph_styles`, `page::FIND_REPLACE_H`) |
| **L5 Preview & Sheet** | L | L | L | . | L | **X** | U (`page_folds` uses `MapView::folds`; `sheet` calls `map_replace`) | U (`Sheet::card`, `board_hits`, `board_jump`) | U (`sheet` calls `layer`) | `OK` (`App::find_slot_h` uses `page` metrics) |
| **L6 Mindmap** | L | L | L | . | L | L | **X** | `OK` (zero `board` references in `map_app` or `map*`) | U (`map_app` reads `layers`, `keys::handler`) | U (`ui::MapSizer`, `ui::styles::note` — `SIDEBAR_W`/`OUTLINE_W`/`find_slot_h` cleared to `page`) |
| **L7 Board** | L | L | L | . | L | L | L | **X** | U (`board_app` reads `layers`) | `OK` (`motion::LAYOUT_GLIDE_SPRING_SECS`, `page::BOARD_COL_REVEAL_PAD`) |
| **L8 Window Shell** | L | L | L | L | L | L | L | L | **X** (`OK`: `layer::toggles` and `focus::toggles` cover all modes incl. Board & `Layer::TagPicker`) | `OK` (`keys.rs`, `layer.rs`, `commands.rs`, `focus.rs` have zero `ui::` imports) |
| **L9 Presentation** | L | L | L | L | `OK` (`ui/board` and `ui/map` use `md::find_in`) | L | L | L | L | **X** (`OK`: `ui/board/` split into 6 submodules; `ui/tag_picker.rs` uses shared `dialog_frame`/`input_frame`; `ui/sheet` uses `blocks::item_content_blocks`; cached `Board`, `Roles`, `conflict_copies_for`, `conflict_line_diff`) |

### Enforced structural guardrails (`desktop/src/arch_tests.rs`)

Five automated tests lock in the lower-triangular boundaries achieved across passes:
1. `layer0_pure_models_are_acyclic_and_ui_free` verifies `front_matter.rs` has zero crate imports, `md.rs` does not reference `blocks`, `map_fold.rs` does not reference `map_layout`, and 18 pure Layer 0 modules never import `crate::ui::`.
2. `core_controllers_and_sync_have_no_ui_inversions` verifies 14 controller/engine modules (`sync/*`, `lock_app.rs`, `layer.rs`, `keys.rs`, `commands.rs`, `focus.rs`, `writer_app.rs`, `reader.rs`, `board_app.rs`, and `board_drag.rs`) never import `crate::ui::` in production code.
3. `mindmap_has_no_upward_board_dependency` verifies all 9 `map*.rs` modules never reference `crate::board`, `self.board`, or `Mode::Board`.
4. `spatial_views_do_not_depend_on_writer_app` verifies `map_find.rs`, `board_app.rs`, `ui/map.rs`, and all 6 `ui/board/*.rs` files never import `crate::writer_app`.
5. `layer_toggles_cover_every_mode_panel_and_modal_action` verifies every `*.settings`, `*.help`, `*.toggle-sidebar`, and `*.toggle-outline` entry in `keymap::TABLE` is handled by `layer::toggles`.

### Remaining decoupling roadmap for future passes

1. **Extract shared `DocumentServices` out of `Reader`**: move `Doc` cache, `FindBar` state, `Toast`, and shared `FoldStore` below all four modes so `writer_app`, `map_app`, and `board_app` stop reaching into `App::reader` and Preview heading folds stop borrowing `MapView::folds`.
2. **Split `App` into domain sub-structs**: group `App`'s fields into `Workspace` (vault, tabs, history, note-mode parking, external ingestion), `Chrome` (mode, zen, notices, panels), `McpHost`, `TrashController`, and `KeyCapture`.
3. **Inject a `MapSizer` trait into `map_app`**: supply text/card measurement through a trait hook from `ui/`, clearing the last `L6 -> L9` cell.
4. ~~**Move `board.tags_menu_open` into `Layer::Menu`**~~: done, the Tags menu is `MenuOf::BoardTags`.
