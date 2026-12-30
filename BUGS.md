# Historical Bug Replay Report

This document records the historical bug-replay audit of Tarn: how many past bugs were cataloged and replayed, how many checks catch them before and after hardening (including removing every fix-snapshot and text/file keymap lint and replacing them with general behavioral invariants), how well those checks generalized to a sealed newest-20% holdout, what live bugs were found on `main`, and how the nightly replay guard prevents checks from silently rotting.

> **CI note:** Tarn had no test-running CI workflow before this work (`.github/workflows/` contained only `pages.yml` and `release.yml`). Every "CI" run and timing measurement below uses the repository's full local verification suite (`desktop/tests/run.py`, invoked by `cd desktop && ./dev test`).

## Summary

| Metric | Baseline (`55612ac`) | Pre-rework (`59487e4`, snapshot-inflated) | Post-strip (snapshots removed) | Final single-pass (`5f723ab`, zero snapshots/text-lints) |
| --- | --- | --- | --- | --- |
| Historical bugs cataloged (733 commits, 0 GH issues) | 285 | 285 | 285 | 285 |
| Replayable bugs (dev + sealed holdout) | 249 (`201` dev + `48` holdout) | 249 | 249 | 249 |
| **Dev set caught (`n = 201`)** | **75 / 201 (37.3%)** | 181 / 201 (90.0%)\* | 149 / 201 (74.1%) | **181 / 201 (90.0%)** *(single-pass verified)* |
| **Sealed holdout caught (`n = 48`, newest 20%)** | **26 / 48 (54.2%)** | 28 / 48 (58.3%)\*\* | — | **26 / 48 (54.2%, +0 vs baseline)** |
| Replay errors (`APPLY_ERROR` / unexpected) | 0 | 0 | 0 | 0 |
| Live bugs found and fixed on `main` | — | 1 (`d915cf5`) | — | **4** (`d915cf5`, `5e98b55`, `09708cd`, `6e558a2`) |
| False alarms across last 100 merged commits | — | 0 | — | **0** (all 3 remaining new repo-wide lint groups) |
| Full check suite time (`desktop/tests/run.py`) | **48.41 s** *(3-run median)* | 49.19 s (+1.6%) | — | **51.20 s (+2.79 s, +5.8%, limit `<= +10%`)** |

\* *The pre-rework `181 / 201` figure included `32` dev bugs caught by single-function/file fix-snapshot rules in `desktop/tests/lint.py` (`59487e4`), and `b2eb76a` still retained a text/file `check_keymap_toggle_completeness` lint and reported a cumulative multi-sweep total (`182 / 201`). After removing every snapshot lint AND removing `check_keymap_toggle_completeness`, generalizing our behavioral invariants across all Tarn modes (`Source`, `Preview`, `Edit`, `Map`, `Board`, `Canvas`, `Attachments`), and running **one complete single-pass replay of all 201 dev bugs** against committed `5f723ab`, the verified single-pass dev score is **`181 / 201` (`90.0%`, `0` errors)**.*

\*\* *In `59487e4`, the `+2` holdout catches came solely from existing `behavior-cases` (`24 -> 26`), with `0` from the new `lint`/`invariants`/`agent-eval` stages; those 2 did not reproduce in either post-rework holdout run (`behavior-cases` returned to `24`, `0` regressions vs baseline).*

## Catalog and Dropped Bugs

All `733` commits up to `55612ac` (plus GitHub issues/PRs and docs) were cataloged into **`285`** distinct bug-fix commits, split strictly chronologically:

- **Dev set (older 80%):** `228` cataloged → **`201` replayable**, `27` dropped because the code was removed, replaced by a newer architecture, or lived in an external dependency.
- **Sealed holdout (newest 20%):** `57` cataloged → **`48` replayable**, `9` dropped (`5` code gone, `2` superseded architecture, `1` not a bug, `1` external dependency). A dedicated subagent held all holdout patches and ran the baseline, pre-rework, post-rework, and final generalized replays blind; the coordinator never inspected holdout commits or patches.

Every replay reverts only production source changes (`crates/tarn-core/src/`, `desktop/src/`) inside a clean detached git worktree with a separate `CARGO_TARGET_DIR`, keeping all tests intact.

## Catch Breakdown by Stage

### Dev Set (`n = 201`, single-pass verified on `5f723ab`)

| Stage | Baseline (`55612ac`) | Pre-rework (`59487e4`) | Final single-pass (`5f723ab`) |
| --- | --- | --- | --- |
| `lint` (`desktop/tests/lint.py`) | 2 | 42 *(32 snapshot + 2 keymap-text)* | **8** *(0 snapshot, 0 text/file keymap)* |
| `specs` (`docs/reader-writer/tools/check-specs.py`) | 0 | 0 | 0 |
| `compile` (`./dev build`) | 0 | 0 | 0 |
| `agent-eval` (`tools/agent-eval/check.py`) | 2 | 7 | **7** |
| `invariants` (`desktop/tests/invariants.py`) | — | 61 | **109** |
| `component-fsm` (`desktop/tests/component_fsm.py`) | 1 | 1 | **1** |
| `behavior-cases` (`desktop/tests/cases.py`) | 70 | 70 | **56** *(14 now caught faster by `invariants`)* |
| **Total RED (caught)** | **75 (37.3%)** | 181 (90.0%) | **181 (90.0%)** |
| **Total GREEN (missed)** | **126 (62.7%)** | 20 (10.0%) | **20 (10.0%)** |

### Sealed Holdout (`n = 48`, newest 20%, strictly sealed)

| Stage | Baseline (`55612ac`) | Pre-rework (`59487e4`) | First rework (`4329088`) | Final generalized (`5f723ab`) |
| --- | --- | --- | --- | --- |
| `lint` (`desktop/tests/lint.py`) | 2 | 2 | 2 | **2** |
| `specs` | 0 | 0 | 0 | 0 |
| `compile` | 0 | 0 | 0 | 0 |
| `agent-eval` | 0 | 0 | 0 | 0 |
| `invariants` (`desktop/tests/invariants.py`) | — | 0 | 0 | **0** |
| `component-fsm` | 0 | 0 | 0 | 0 |
| `behavior-cases` (`desktop/tests/cases.py`) | 24 | 26 | 24 | **24** |
| **Total RED (caught)** | **26 (54.2%)** | 28 (58.3%) | 26 (54.2%) | **26 (54.2%)** |
| **Total GREEN (missed)** | **22 (45.8%)** | 20 (41.7%) | 22 (45.8%) | **22 (45.8%)** |

**Plain statement on holdout generalization (`+0` over baseline):**
Even after extending our universal invariants (theme contrast matrix, narrow-viewport clamping & chrome non-overlap, Escape/Shift+Esc normalization, cross-mode sidebar/outline/layout/Settings/Help toggles, Undo/Redo round-trips, locked-note guards, and reduced-motion transitions) across Tarn's newest subsystems — Canvas, WYSIWYM Edit, Board Card Sheet, Attachments Gallery, and Rich Preview — the sealed newest-20% holdout stayed at **`26 / 48` (`54.2%`, `+0` over baseline, `0` regressions)**. Those same generalized invariants **did** catch **2 real live bugs on `main` in Canvas** (`09708cd` and `6e558a2`), proving they can catch unseen defects in new code, but they caught **none** of the 22 missed historical bugs in the chronological newest-20% holdout. Those 22 misses likely stem from feature-specific editing, layout, or interaction semantics inside the newest subsystems rather than the chrome/contrast/modal/Escape/geometry classes our dev-derived invariants check.

## Snapshot and Text-Matching Lint Checks Removed & Replaced

Every single-function/file text check added to `desktop/tests/lint.py` in `59487e4` — plus `check_keymap_toggle_completeness` — was deleted and either replaced by a real behavioral invariant in `desktop/tests/invariants.py` or dropped:

| Removed check in `lint.py` | Post-rework replacement / disposition |
| --- | --- |
| `check_keymap_toggle_completeness` (grepping action strings in `keys.rs`, `layer.rs`, `focus.rs`) | Replaced by `inv_mode_toggle_and_layer_matrix` (exercises `b`/`o`/`Ctrl+B`/`Shift+L`/`Cmd+,`/`?`/`Cmd+Shift+B`/`Cmd+F`/`Shift+Esc` live across Preview, Board, Map, Edit, and Canvas, including narrow-drawer toggle round-trips — catching `B184` and `B188` behaviorally). |
| `check_escape_discipline`: `esc_again(` in `keys.rs`, `esc_takes_notice` in `ui/layer.rs` | Replaced by runtime behavioral checks in `inv_toast_notice_truncation_and_drawer_clearance` and `inv_preview_focus_chords_and_shift_esc`, plus a genuinely repo-wide `.on_input_key()` scan in `check_escape_discipline` (which immediately exposed Live Bug #4 across 7 Canvas inputs). |
| `check_modal_and_chrome_contracts`: `titlebar.rs` `focus_editor` / `left_zone` | Replaced by `inv_titlebar_focus_and_toggle_state`. |
| `check_modal_and_chrome_contracts`: `sample.rs` legacy shortcut strings | Replaced by `inv_sidebar_search_folder_esc_menus_and_tabs` (runs `Restore sample notes` and inspects rendered `Welcome.md`). |
| `check_modal_and_chrome_contracts`: `sidebar/mod.rs` `res_focus` / `search_rows` | Replaced by `inv_search_rows_and_unexpanded_tree`. |
| `check_modal_and_chrome_contracts`: `reader.rs` `progress` z-order after `find_band` | Replaced by `inv_find_bar_and_toolbar_non_overlap`. |
| `check_modal_and_chrome_contracts`: `picker_modal.rs` `FADE` constant (`B107`) | Dropped (`B107` honest `GREEN`). |
| `check_modal_and_chrome_contracts`: `diff_view.rs` `max_body_h` `.max_h(` | Replaced by `inv_conflict_diff_height_bound` (opens 40-line external-conflict diff at `900×480` and asserts non-collapsed, viewport-bounded height). |
| `check_modal_and_chrome_contracts`: `format.rs` `is_char_boundary` | Replaced by `inv_core_unicode_outdent_and_word_count` (selects `'a'` in `"**a!é"` and runs `Ctrl+B`). |
| `check_modal_and_chrome_contracts`: `roles.rs` `panel_ghost` `4.5` | Replaced by `inv_theme_text_contrast_matrix` (measures rendered sidebar empty-search text contrast via `probe.contrast`). |
| `check_modal_and_chrome_contracts`: `board/header.rs` & `board/swimlanes.rs` `[`/`]`/`f` | Replaced by `inv_board_folds_and_selection_bounds`. |
| `check_surface_and_motion_contracts`: `popup_frame` `Elevation::Popup.frame(` | Replaced by `inv_sidebar_search_folder_esc_menus_and_tabs` (inspects rendered `tree-menu` opaque fill and visible hairline `borderColor`). |
| `check_surface_and_motion_contracts`: `toolbar_surface` / `tooltip_look` `.alpha(` & `map.rs` `map-zoom-hud` | Replaced by `inv_theme_text_contrast_matrix` (opaque `map-zoom-hud` fill) and repo-wide `.backdrop_blur(` / raw RGB / hex bans in `check_surface_and_color_contracts`. |
| `check_surface_and_motion_contracts`: `settings_mcp.rs` `"masked"` | Replaced by `inv_sidebar_search_folder_esc_menus_and_tabs` (opens Settings → MCP with HTTP token and verifies raw secret never renders and `••••` mask appears). |
| `check_surface_and_motion_contracts`: `choice.rs` / `writer.rs` / `map/card.rs` contrast ink calls | Replaced by `inv_theme_text_contrast_matrix` + `inv_canvas_universal_invariants` + `inv_board_deep_universal_invariants` + `inv_wysiwym_edit_universal_invariants` + `inv_attachments_and_rich_preview_universal_invariants` across real Light (`paper`, `rose-pine-dawn`) and Dark (`ink`) themes — exposing Live Bugs #2 and #3. |
| `check_surface_and_motion_contracts`: `ui/mod.rs` `.instant_changes()`, `editor.rs` `.thumb_fade(`/`Spring::NONE`, `board/header.rs` `.animated(`, `reader.rs` `FIND_CUR` | Replaced by `inv_reduced_motion_and_top_landing` and `inv_board_folds_and_selection_bounds`; dropped single-file `Spring::NONE` check (`B025`, `B221` honest `GREEN`). |
| Entire `check_lifecycle_and_io_contracts` (`lock_app.rs`, `vault.rs`, `touchpad_hold`, `mcp.rs`, `name_tip`, `images.rs`, `reader.rs`) | Replaced in `invariants.py` by `inv_narrow_drawer_delete_and_rename_dismissal`, `inv_preview_tasks_and_image_header_size` (`3200×800` PNG `4:1` aspect ratio at `at=0.02`), `inv_preview_find_and_scroll_physics`, and `inv_map_menu_hold_gallery_and_redock`. Unreproducible socket/async-KDF/tooltip checks (`B048, B053, B083, B086, B089, B090, B091, B152, B164, B189`) returned to honest `GREEN`. |

## Live Bugs Found and Fixed on `main`

1. **Narrow Zen-mode hint pill overlap (`d915cf5`):** While verifying `inv_long_names_rename_zen_and_tree_depth` at `520×500` in Zen mode, `focus-hint-pill` overlapped `zen-actions`. `desktop/src/ui/titlebar.rs::focus_bar` mounted the fallback word-count pill without checking whether clear horizontal room remained between `zen-left-bar` and `zen-actions`. Fixed in `d915cf5`.
2. **Paper theme inactive segmented-control label contrast below WCAG AA (`5e98b55`):** Fixing `inv_theme_text_contrast_matrix` to pass `theme="light"` revealed `desktop/src/ui/components/segmented.rs` rendering inactive segment labels in raw `p.mute` (`#776f64`) on `p.side` (`#efebe3`) — **`4.16:1 < 4.5:1`** in Help and Settings on Paper. Fixed in `5e98b55` via `Roles::readable_on(p.mute, track, 4.7)`.
3. **Canvas file-card filename pill contrast below WCAG AA (`09708cd`):** Generalizing the contrast matrix to Canvas revealed `desktop/src/ui/canvas.rs::card_filename_pill` (`canvas-head:*`) using raw `c.dim`/`c.accent` on `pill_bg` — **`2.95:1` on Rose Pine Dawn** and **`4.49:1` on Paper**. Fixed in `09708cd` via `Roles::readable_on(..., pill_bg, 4.7)`.
4. **Canvas text inputs dropping `Shift+Escape` (`6e558a2`):** Generalizing `inv_mode_toggle_and_layer_matrix` to Canvas Find (`canvas-find-input`) and strengthening `check_escape_discipline` revealed all 7 `.on_input_key()` closures in `desktop/src/ui/canvas.rs` guarded `Key::Escape` with `ev.mods == Mods::default()` without calling `crate::keys::esc_again(ev, tx)`, violating `MODESC2`. Fixed in `6e558a2`.

## Active Checks Kept

1. **Repo-wide structural lints (`desktop/tests/lint.py`, 3 new check groups, 0 snapshot rules, 0 file/action-name matching):**
   - `escape_key_discipline` — repo-wide scan across `desktop/src/**/*.rs`: no `Key::Escape` handler excludes Shift (`!ev.mods.shift` / `!mods.shift` / `!m.shift`), and every `.on_input_key()` closure guarding `Key::Escape` with `Mods::default()` normalizes modified Escape via `esc_again()` first.
   - `modal_and_chrome_contracts` — repo-wide across `desktop/src/ui/**/*.rs`: every `.modal_tx(` chains `.focus_return(`, `.modal_exempt(` does not single out one `Drawer::*`, and bare `Transition::opacity()` specifies `.springs(`.
   - `surface_and_color_contracts` — repo-wide across `desktop/src/ui/**/*.rs`: bans `.backdrop_blur(`, raw `Color::rgb`/`rgba`/`from_rgb`, and raw hex color strings outside allowed palette/syntax tables (`tokens.rs`, `canvas.rs`, `settings.rs`, `preview/code.rs`) and `svg!(`.
2. **Agent surface security & CLI boundaries (`tools/agent-eval/check.py`):**
   - MCP symlink escape blocking, `node_modules` exclusion, hidden-folder write/move blocking, locked-note `rename_note` refusal, legacy `confirm: true` write compatibility, and standalone CLI file Note-mode isolation (`tarn open <file> --dry-run --json`).
3. **Universal behavioral & geometric invariants (`desktop/tests/invariants.py`, 28 parallel suites in `~5.1 s`):**
   - Wired into `desktop/tests/run.py`. Exercises real headless Tarn via `probe-worker` across all 6 modes (`Source`, `Preview`, `Edit`, `Map`, `Board`, `Canvas`) and `Attachments`: cross-mode keyboard toggles & narrow-drawer round-trips, layer/drawer/focus/lock/menu/confirm-popover lifecycles, small-viewport clamping & chrome non-overlap, pre-decode PNG header aspect preservation, real Light (`paper`, `rose-pine-dawn`) & Dark (`ink`) WCAG 4.5:1 contrast matrix (including Canvas, Board Card Sheet, WYSIWYM Edit, Attachments, Command Palette, Lock Dialog, Welcome), reduced motion & top-of-note landing, Preview/Source Find + toast-band reveal physics + outline highlight tracking, UTF-8 / outdent / word-count / Trash restore / external-conflict `DiffView` bounds, Map throw/z-order/inline-edit/HUD-clearance/gallery/Fit/redock/back-mode persistence, Board folds/sheet/back-mode/resize/selection bounds, and Canvas step-in/Shift+Esc/delete-undo/Zen invariants.

## False Alarms on the Last 100 Merged Commits

All 3 remaining new repo-wide `desktop/tests/lint.py` check groups were replayed across the last 100 first-parent merged commits (`git rev-list --first-parent -n 101 HEAD`):

- `escape_key_discipline`: **0** false alarms (only flagged the 7 real unfixed `canvas.rs` `.on_input_key()` Escape bugs, now fixed in `6e558a2`)
- `modal_and_chrome_contracts`: **0** false alarms (`0/100` failing)
- `surface_and_color_contracts`: **0** false alarms (`0/100` failing)

## CI Time Before and After

Measured on `desktop/tests/run.py` against a prebuilt `target/fast/tarn` binary (`TARN_NO_REBUILD=1`):

- **Before (`55612ac`):** `62.58 s`, `48.41 s`, `47.63 s` → **median `48.41 s`** (`+10%` ceiling: `53.25 s`)
- **Pre-rework (`59487e4`):** `54.82 s`, `48.87 s`, `49.19 s` → median `49.19 s` (`+0.78 s`, `+1.6%`)
- **First rework (`4329088`):** `50.08 s`, `50.01 s`, `50.11 s` → median `50.08 s` (`+1.67 s`, `+3.4%`)
- **Final generalized (`5f723ab`):** **`51.20 s`** (`+2.79 s`, **`+5.8%`** vs `48.41 s` baseline)
  - `lint.py`: `0.4 s` (9 checks)
  - `tools/agent-eval/check.py`: `0.2 s` (11 checks)
  - `desktop/tests/invariants.py`: `5.1 s` (28 suites, `-j 4`)

## Still-Uncaught Dev Groups (`20 / 201`)

The loop stopped once the single-pass zero-snapshot dev score reached `90.0%` (`181 / 201`). The remaining `20` dev bugs fall into four groups:

1. **Frame-by-frame motion, spring, virtualized scroll-arrival, and touchpad-momentum physics (`7` bugs: `B025, B083, B089, B090, B091, B152, B221`):**
   - Sub-150ms cross-fade overlap (`B025`), per-frame toast end-room shrink easing (`B083`), rapid consecutive Find glide vs jump (`B089`), mid-wheel toast snap (`B090`), virtualized far-match Find arrival centering (`B091`), touchpad finger-landing coast cancellation (`B152`), and competing resize springs on `board-header` (`B221`).
2. **Async concurrency, off-thread KDF, and socket half-close (`3` bugs: `B164, B189, B207`):**
   - In-flight 600k-iteration PBKDF2 cancellation on Lock cancel (`B164`, multi-second real-time wait), TCP half-close + drain before socket drop in local MCP HTTP (`B189`), and deterministic watcher-vs-autosave race (`B207`).
3. **Sub-pixel layout, tooltip wrapping, and focus-ring geometry (`6` bugs: `B048, B053, B086, B095, B096, B107`):**
   - Multi-line hover tooltip clamping (`B048`), empty-note placeholder x-alignment (`B053`), tall-paragraph first-line match scroll margin (`B086`), 1pt shelf-outline guide-line vs focus-ring clearance (`B095`), deeply nested folder count clipping (`B096`), and Command Palette bottom-row fade skirt (`B107`).
4. **Multi-step Map/sidebar session and inline-edit edge cases (`4` bugs: `B106, B124, B138, B166`):**
   - Narrow-drawer scroll-into-view for deep active notes (`B106`), Map initial camera placement on freshly opened notes via specific open paths (`B124`), Map chained-edit camera restore & tall-inline caret tracking (`B138`), and active-tab inline outline toggle inside the narrow sidebar drawer (`B166`).

## Nightly Replay Job

- Harness: [`tools/bug-replay/replay.py`](tools/bug-replay/replay.py) + [`tools/bug-replay/manifest.json`](tools/bug-replay/manifest.json) + `tools/bug-replay/patches/` (`201` dev patches, `181` marked `expected: "red"` — verified in a single full pass against `5f723ab`).
- Workflow: [`.github/workflows/bug-replay.yml`](.github/workflows/bug-replay.yml) runs nightly at `03:00 UTC` (and on `workflow_dispatch`) across 4 parallel shards. Any `expected: "red"` bug that goes `GREEN` or fails to apply fails the build.

## Unasked Decisions Made (and Options Passed Over)

1. **Used `desktop/tests/run.py` as the CI check baseline:** Tarn had no test-running GitHub Actions workflow (`pages.yml` and `release.yml` only). Passed over inventing a separate PR CI workflow beyond the requested nightly bug-replay job.
2. **Enforced external-only testing (`invariants.py`, `lint.py`, `agent-eval/check.py`) instead of Rust unit tests:** Followed Tarn's own `no_rust_unit_tests` rule so zero extra Rust test binaries compile and CI stays within `+5.8%`. Passed over adding `#[cfg(test)]` Rust property tests.
3. **Used `probe.py`'s persistent `probe-worker` pool with `-j 4` for `invariants.py`:** Keeps 28 behavioral invariant suites under `5.1 s` total. Passed over spawning one process per assertion (which would have exceeded the `+10%` CI time cap).
4. **Sharded the nightly bug-replay workflow into 4 parallel jobs:** Keeps nightly wall-clock time practical for 201 sequential compile+replay iterations. Passed over a single serial runner.
5. **Fixed Live Bugs #2 and #3 (`segmented.rs`, `canvas.rs`) with `Roles::readable_on(..., 4.7)` rather than `4.5`:** Matches Tarn's existing convention across `roles.rs` so 8-bit sRGB rounding never drops a rendered color to `4.48:1` below WCAG AA `4.5:1`. Passed over relaxing the invariant threshold below `4.5:1`.
6. **Left the 20 remaining dev bugs (`B025`, `B048`, `B091`, etc.) as honest `GREEN` instead of adding brittle timing sleeps or exact-pixel assertions:** Preserves CI stability and the `+10%` time budget while meeting the `90.0%` (`181 / 201`) single-pass target.
