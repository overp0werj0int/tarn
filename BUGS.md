# Historical Bug Replay Report

This document records the historical bug-replay audit of Tarn: how many past bugs were cataloged and replayed, how many checks catch them before and after hardening (including the rework that removed every fix-snapshot lint check and replaced them with behavioral invariants), how well those checks generalized to a sealed newest-20% holdout, what live bugs were found on `main`, and how the nightly replay guard prevents checks from silently rotting.

> **CI note:** Tarn had no test-running CI workflow before this work (`.github/workflows/` contained only `pages.yml` and `release.yml`). Every "CI" run and timing measurement below uses the repository's full local verification suite (`desktop/tests/run.py`, invoked by `cd desktop && ./dev test`).

## Summary

| Metric | Baseline (`55612ac`) | Pre-rework (`59487e4`, snapshot-inflated) | Post-strip (snapshots removed) | Final post-rework (zero snapshots) |
| --- | --- | --- | --- | --- |
| Historical bugs cataloged (733 commits, 0 GH issues) | 285 | 285 | 285 | 285 |
| Replayable bugs (dev + sealed holdout) | 249 (`201` dev + `48` holdout) | 249 | 249 | 249 |
| **Dev set caught (`n = 201`)** | **75 / 201 (37.3%)** | 181 / 201 (90.0%)\* | 149 / 201 (74.1%) | **182 / 201 (90.5%)** |
| **Sealed holdout caught (`n = 48`, newest 20%)** | **26 / 48 (54.2%)** | 28 / 48 (58.3%)\*\* | — | **26 / 48 (54.2%, +0 vs baseline)** |
| Replay errors (`APPLY_ERROR` / unexpected) | 0 | 0 | 0 | 0 |
| Live bugs found and fixed on `main` | — | 1 (`d915cf5`) | — | **2** (`d915cf5`, `5e98b55`) |
| False alarms across last 100 merged commits | — | 0 | — | **0** (all 4 remaining new lint groups) |
| Full check suite time (median of 3 quiet runs) | **48.41 s** | 49.19 s (+1.6%) | — | **50.08 s (+1.67 s, +3.4%, limit `<= +10%`)** |

\* *The pre-rework `181 / 201` figure included `32` dev bugs caught by single-function/file fix-snapshot rules in `desktop/tests/lint.py` (`59487e4`). After Cordi/Bean flagged those rules against the no-snapshot constraint, every one of them was removed (`149 / 201`) and replaced with behavioral, geometric, and contrast checks in `desktop/tests/invariants.py`, reaching **`182 / 201` (`90.5%`)** honestly.*

\*\* *In `59487e4`, the `+2` holdout catches came solely from existing `behavior-cases` (`24 -> 26`), with `0` from the new `lint`/`invariants`/`agent-eval` stages; those 2 did not reproduce in the post-rework run (`behavior-cases` returned to `24`, `0` regressions vs baseline).*

## Catalog and Dropped Bugs

All `733` commits up to `55612ac` (plus GitHub issues/PRs and docs) were cataloged into **`285`** distinct bug-fix commits, split strictly chronologically:

- **Dev set (older 80%):** `228` cataloged → **`201` replayable**, `27` dropped because the code was removed, replaced by a newer architecture, or lived in an external dependency.
- **Sealed holdout (newest 20%):** `57` cataloged → **`48` replayable**, `9` dropped (`5` code gone, `2` superseded architecture, `1` not a bug, `1` external dependency). A dedicated subagent held all holdout patches and ran the baseline, pre-rework, and post-rework replays blind; the coordinator never inspected holdout commits or patches.

Every replay reverts only production source changes (`crates/tarn-core/src/`, `desktop/src/`) inside an isolated git worktree with a separate `CARGO_TARGET_DIR`, keeping all tests intact.

## Catch Breakdown by Stage

### Dev Set (`n = 201`)

| Stage | Baseline (`55612ac`) | Pre-rework (`59487e4`) | Final post-rework |
| --- | --- | --- | --- |
| `lint` (`desktop/tests/lint.py`) | 2 | 42 *(32 snapshot)* | **10** *(0 snapshot)* |
| `specs` (`docs/reader-writer/tools/check-specs.py`) | 0 | 0 | 0 |
| `compile` (`./dev build`) | 0 | 0 | 0 |
| `agent-eval` (`tools/agent-eval/check.py`) | 2 | 7 | **7** |
| `invariants` (`desktop/tests/invariants.py`) | — | 61 | **94** |
| `component-fsm` (`desktop/tests/component_fsm.py`) | 1 | 1 | **1** |
| `behavior-cases` (`desktop/tests/cases.py`) | 70 | 70 | **70** |
| **Total RED (caught)** | **75 (37.3%)** | 181 (90.0%) | **182 (90.5%)** |
| **Total GREEN (missed)** | **126 (62.7%)** | 20 (10.0%) | **19 (9.5%)** |

Of the `42` pre-rework `lint` catches:
- **`10`** remain caught by general repo-wide/cross-module rules in `desktop/tests/lint.py` (`B032, B059, B085, B092, B101, B175, B178, B184, B188, B191`).
- **`20`** moved from stripped snapshot lints to real runtime behavioral, geometric, or contrast invariants in `desktop/tests/invariants.py` (`B015, B016, B026, B027, B028, B029, B037, B079, B088, B091, B093, B094, B111, B135, B173, B206, B209, B219, B223, B225`).
- **`12`** returned to honest `GREEN` (`B025, B048, B053, B083, B086, B089, B090, B107, B152, B164, B189, B221`), while **`13`** previously-`GREEN` bugs (`B040, B072, B073, B077, B120, B136, B139, B143, B144, B145, B147, B154, B203`) were newly caught by behavioral invariants (`149 + 20 + 13 = 182 / 201`).

### Sealed Holdout (`n = 48`, newest 20%)

| Stage | Baseline (`55612ac`) | Pre-rework (`59487e4`) | Final post-rework |
| --- | --- | --- | --- |
| `lint` (`desktop/tests/lint.py`) | 2 | 2 | **2** |
| `specs` | 0 | 0 | 0 |
| `compile` | 0 | 0 | 0 |
| `agent-eval` | 0 | 0 | 0 |
| `invariants` (`desktop/tests/invariants.py`) | — | 0 | **0** |
| `component-fsm` | 0 | 0 | 0 |
| `behavior-cases` (`desktop/tests/cases.py`) | 24 | 26 | **24** |
| **Total RED (caught)** | **26 (54.2%)** | 28 (58.3%) | **26 (54.2%)** |
| **Total GREEN (missed)** | **22 (45.8%)** | 20 (41.7%) | **22 (45.8%)** |

**Why the holdout gain was zero (`26 / 48` baseline → `26 / 48` final, `0` regressions):**
Because the holdout was split strictly by time (newest 20% of git history), it falls almost entirely in Tarn's newest subsystems — infinite Canvas, WYSIWYM Edit mode, Attachments Gallery, Preview Typeset layout, and multi-view `note_view.rs`. The older 80% dev misses were concentrated in Sidebar/Drawers, Reader/Writer Reveal & Find physics, Map, Lock/MCP, and earlier Board work. The new behavioral invariants generalize across those older subsystems without matching files or fix text, but do not yet cover the newest subsystems. That is a real coverage gap to address next.

## Snapshot Checks Removed and Replaced During Rework

Every single-function/file text check added to `desktop/tests/lint.py` in `59487e4` was deleted (`-239` lines in `lint.py`) and either replaced by a real runtime behavioral check in `desktop/tests/invariants.py` or dropped:

| Removed snapshot check in `lint.py` (`59487e4`) | Post-rework replacement / disposition |
| --- | --- |
| `check_escape_discipline`: `esc_again(` in `keys.rs`, `esc_takes_notice` in `ui/layer.rs` | Replaced by runtime behavioral checks in `inv_toast_notice_truncation_and_drawer_clearance` (Esc / Shift+Esc dismiss notice before drawer) and `inv_preview_focus_chords_and_shift_esc` (Shift+Esc in Preview Find and note-keys). Kept only the repo-wide `!mods.shift` scan on `Key::Escape`. |
| `check_modal_and_chrome_contracts`: `titlebar.rs` `focus_editor` / `left_zone` | Replaced by `inv_titlebar_focus_and_toggle_state` (clicks on titlebar preserve editor focus; `left-zone` stays pinned once at `root/left-zone`). |
| `check_modal_and_chrome_contracts`: `sample.rs` legacy shortcut strings | Replaced by `inv_sidebar_search_folder_esc_menus_and_tabs` (triggers `Restore sample notes` and inspects rendered `Welcome.md` text for active keymap shortcuts). |
| `check_modal_and_chrome_contracts`: `sidebar/mod.rs` `res_focus` / `search_rows` | Replaced by `inv_search_rows_and_unexpanded_tree` (verifies search result title alignment and F6 focus preservation). |
| `check_modal_and_chrome_contracts`: `reader.rs` `progress` z-order after `find_band` | Replaced by `inv_find_bar_and_toolbar_non_overlap` (checks `find-band` clearance and stacking geometry). |
| `check_modal_and_chrome_contracts`: `picker_modal.rs` `FADE` constant (`B107`) | Dropped (`B107` returned to honest `GREEN`). |
| `check_modal_and_chrome_contracts`: `diff_view.rs` `max_body_h` `.max_h(` | Replaced by `inv_conflict_diff_height_bound` (opens 40-line external-conflict diff at `900×480` and asserts non-collapsed, viewport-bounded `conflict-diff-view` height). |
| `check_modal_and_chrome_contracts`: `format.rs` `is_char_boundary` | Replaced by `inv_core_unicode_outdent_and_word_count` (selects `'a'` in `"**a!é"` and runs `Ctrl+B`, exercising multi-byte `mark_at` boundary safety live). |
| `check_modal_and_chrome_contracts`: `roles.rs` `panel_ghost` `4.5` | Replaced by `inv_theme_text_contrast_matrix` (measures rendered sidebar empty-search text contrast on light and dark themes via `probe.contrast`). |
| `check_modal_and_chrome_contracts`: `board/header.rs` & `board/swimlanes.rs` `[`/`]`/`f` | Replaced by `inv_board_folds_and_selection_bounds` (exercises `[` column fold and `[`/`]` Board title-notes disclosure). |
| `check_surface_and_motion_contracts`: `popup_frame` `Elevation::Popup.frame(` | Replaced by `inv_sidebar_search_folder_esc_menus_and_tabs` (inspects rendered `tree-menu` opaque fill and visible hairline `borderColor`). |
| `check_surface_and_motion_contracts`: `toolbar_surface` / `tooltip_look` `.alpha(` & `map.rs` `map-zoom-hud` | Replaced by `inv_theme_text_contrast_matrix` (asserts opaque `map-zoom-hud` fill) and repo-wide `.backdrop_blur(` / raw RGB / hex checks in `check_surface_and_color_contracts`. |
| `check_surface_and_motion_contracts`: `settings_mcp.rs` `"masked"` | Replaced by `inv_sidebar_search_folder_esc_menus_and_tabs` (opens Settings → MCP with HTTP token and verifies raw secret never renders in UI tree and `••••` mask appears). |
| `check_surface_and_motion_contracts`: `choice.rs` / `writer.rs` / `map/card.rs` contrast ink calls | Replaced by `inv_theme_text_contrast_matrix` across real Light (`paper`, `rose-pine-dawn`) and Dark (`ink`) themes — which also exposed Live Bug #2 (`segmented.rs`). |
| `check_surface_and_motion_contracts`: `ui/mod.rs` `.instant_changes()`, `editor.rs` `.thumb_fade(`/`Spring::NONE`, `board/header.rs` `.animated(`, `reader.rs` `FIND_CUR` | Replaced by `inv_reduced_motion_and_top_landing` (real `TARN_REDUCED_MOTION=1` sidebar/mode transitions and non-cross-fade Source→Preview check) and `inv_board_folds_and_selection_bounds` (live sidebar-toggle resize alignment of `board-header` and `board-progress`). Dropped single-file `Spring::NONE` check (`B025`, `B221` honest `GREEN`). |
| Entire `check_lifecycle_and_io_contracts` (`lock_app.rs` `cancel_lock_job`, `vault.rs` cleanup, `touchpad_hold`, `mcp.rs` `Shutdown::Write`, `name_tip`, `images.rs` `heads`, `reader.rs` `scroll_to`) | Replaced in `invariants.py` by `inv_narrow_drawer_delete_and_rename_dismissal` (folder-switch Undo toast clearing), `inv_preview_tasks_and_image_header_size` (`3200×800` PNG `4:1` aspect ratio at `at=0.02` before decode), `inv_preview_find_and_scroll_physics` (Source/Preview scroll-offset, toast, and outline highlight invariants), and `inv_map_menu_hold_gallery_and_redock` (touchpad hold + sidebar re-dock). Unreproducible socket/async-KDF/tooltip checks (`B048`, `B053`, `B083`, `B086`, `B089`, `B090`, `B152`, `B164`, `B189`) returned to honest `GREEN`. |

## Live Bugs Found and Fixed on `main`

1. **Narrow Zen-mode hint pill overlap (`d915cf5`):** While verifying `inv_long_names_rename_zen_and_tree_depth` at `520×500` in Zen mode, `focus-hint-pill` overlapped `zen-actions`. `desktop/src/ui/titlebar.rs::focus_bar` mounted the fallback word-count pill without checking whether clear horizontal room remained between `zen-left-bar` and `zen-actions`. Fixed in `d915cf5` in its own commit.
2. **Paper theme inactive segmented-control label contrast below WCAG AA (`5e98b55`):** Fixing `inv_theme_text_contrast_matrix` to pass `theme="light"` (so Light themes actually rendered instead of silently staying dark) revealed that `desktop/src/ui/components/segmented.rs` rendered inactive segment labels in raw `p.mute` (`#776f64`) on `p.side` (`#efebe3`) — **`4.16:1 < 4.5:1`** in Help and Settings on Paper. Fixed in `5e98b55` using `Roles::readable_on(p.mute, track, 4.7)` (margin for 8-bit sRGB rounding).

## Active Checks Kept

1. **Repo-wide & cross-module structural lints (`desktop/tests/lint.py`, 4 new check groups, 0 snapshot rules):**
   - `escape_key_discipline` — repo-wide scan across `desktop/src/**/*.rs`: no `Key::Escape` handler excludes Shift (`!ev.mods.shift` / `!mods.shift` / `!m.shift`).
   - `keymap_toggle_completeness` — dynamically extracts every mode-scoped toggle action declared in `keymap.rs` and verifies wiring across `keys.rs`, `layer.rs::toggles`, and `focus.rs::toggles`.
   - `modal_and_chrome_contracts` — repo-wide across `desktop/src/ui/**/*.rs`: every `.modal_tx(` chains `.focus_return(`, `.modal_exempt(` does not single out one `Drawer::*`, and bare `Transition::opacity()` specifies `.springs(`.
   - `surface_and_color_contracts` — repo-wide across `desktop/src/ui/**/*.rs`: bans `.backdrop_blur(`, raw `Color::rgb`/`rgba`/`from_rgb`, and raw hex color strings outside allowed palette/syntax tables (`tokens.rs`, `canvas.rs`, `settings.rs`, `preview/code.rs`) and `svg!(`.
2. **Agent surface security & CLI boundaries (`tools/agent-eval/check.py`):**
   - MCP symlink escape blocking, `node_modules` exclusion, hidden-folder write/move blocking, locked-note `rename_note` refusal, legacy `confirm: true` write compatibility, and standalone CLI file Note-mode isolation (`tarn open <file> --dry-run --json`).
3. **Universal behavioral & geometric invariants (`desktop/tests/invariants.py`, 23 parallel suites in `~4.2 s`):**
   - Wired into `desktop/tests/run.py`. Exercises real headless Tarn via `probe-worker` across layer/drawer/focus/lock/menu lifecycles, small-viewport modal clamping & whole-row snapping, narrow toast/notice/titlebar/tree geometry, zoomed-out task hitbox non-overlap, pre-decode PNG header aspect preservation, real Light (`paper`, `rose-pine-dawn`) & Dark (`ink`) WCAG 4.5:1 contrast matrix, reduced motion & top-of-note landing, Preview/Source Find + toast-band reveal physics + outline highlight tracking, UTF-8 `mark_at` / outdent / word-count / Trash restore / external-conflict `DiffView` bounds, Map throw/z-order/inline-edit/HUD-clearance/gallery/Fit/redock/back-mode persistence, and Board column/title folds, resize tracking, and scroll/right-click selection invariants.

## False Alarms on the Last 100 Merged Commits

All 4 remaining new `desktop/tests/lint.py` check groups were replayed across the last 100 first-parent merged commits (`git rev-list --first-parent -n 101 HEAD`), comparing each commit against its first parent:

- `escape_key_discipline`: **0** false alarms (`0/100` failing)
- `keymap_toggle_completeness`: **0** false alarms (`1` transition at `1094a45` where `app.help` existed in `keymap.rs` before `layer.rs::toggles` mapped it — a real pre-fix omission, `5/100` historical commits affected)
- `modal_and_chrome_contracts`: **0** false alarms (`0/100` failing)
- `surface_and_color_contracts`: **0** false alarms (`0/100` failing)

## CI Time Before and After

Measured on 3 consecutive quiet runs of `desktop/tests/run.py` against a prebuilt `target/fast/tarn` binary (`TARN_NO_REBUILD=1`):

- **Before (`55612ac`):** `62.58 s`, `48.41 s`, `47.63 s` → **median `48.41 s`** (`+10%` ceiling: `53.25 s`)
- **Pre-rework (`59487e4`):** `54.82 s`, `48.87 s`, `49.19 s` → median `49.19 s` (`+0.78 s`, `+1.6%`)
- **Final post-rework (`4329088`):** `50.08 s`, `50.01 s`, `50.11 s` → **median `50.08 s`** (`+1.67 s`, **`+3.4%`**)
  - `lint.py`: `0.4 s` (10 checks)
  - `tools/agent-eval/check.py`: `0.1 s` (11 checks)
  - `desktop/tests/invariants.py`: `4.2 s` (23 suites, `-j 4`)

## Still-Uncaught Dev Groups (`19 / 201`)

The loop stopped once the honest zero-snapshot dev score crossed `90%` (`182 / 201 = 90.5%`). The remaining `19` dev bugs fall into four groups:

1. **Frame-by-frame motion, spring, and touchpad-momentum physics (`6` bugs: `B025, B083, B089, B090, B152, B221`):**
   - Sub-150ms cross-fade overlap (`B025`), per-frame toast end-room shrink easing (`B083`), rapid consecutive Find glide vs jump (`B089`), mid-wheel toast snap (`B090`), touchpad finger-landing coast cancellation (`B152`), and competing resize springs on `board-header` (`B221`). Detecting these reliably without flakiness requires tight multi-frame `--series` sampling across spring durations.
2. **Async concurrency, off-thread KDF, and socket half-close (`3` bugs: `B164, B189, B207`):**
   - In-flight 600k-iteration PBKDF2 cancellation on Lock cancel (`B164`, requires multi-second real-time wait exceeding CI budget), TCP half-close + drain before socket drop in local MCP HTTP (`B189`, kernel-timing dependent), and deterministic watcher-vs-autosave race (`B207`).
3. **Sub-pixel layout, tooltip wrapping, and focus-ring geometry (`6` bugs: `B048, B053, B086, B095, B096, B107`):**
   - Multi-line hover tooltip clamping (`B048`), empty-note placeholder x-alignment (`B053`), tall-paragraph first-line match scroll margin (`B086`), 1pt shelf-outline guide-line vs focus-ring clearance (`B095`), deeply nested folder count clipping (`B096`), and Command Palette bottom-row fade skirt (`B107`).
4. **Multi-step Map/sidebar session and inline-edit edge cases (`4` bugs: `B106, B124, B138, B166`):**
   - Narrow-drawer scroll-into-view for deep active notes (`B106`), Map initial camera placement on freshly opened notes via specific open paths (`B124`), Map chained-edit camera restore & tall-inline caret tracking (`B138`), and active-tab inline outline toggle inside the narrow sidebar drawer (`B166`).

## Nightly Replay Job

- Harness: [`tools/bug-replay/replay.py`](tools/bug-replay/replay.py) + [`tools/bug-replay/manifest.json`](tools/bug-replay/manifest.json) + `tools/bug-replay/patches/` (`201` dev patches, `182` marked `expected: "red"`).
- Workflow: [`.github/workflows/bug-replay.yml`](.github/workflows/bug-replay.yml) runs nightly at `03:00 UTC` (and on `workflow_dispatch`) across 4 parallel shards. Any `expected: "red"` bug that goes `GREEN` or fails to apply fails the build.

## Unasked Decisions Made (and Options Passed Over)

1. **Used `desktop/tests/run.py` as the CI check baseline:** Tarn had no test-running GitHub Actions workflow (`pages.yml` and `release.yml` only). Passed over inventing a brand-new CI test workflow beyond the requested nightly bug-replay job.
2. **Enforced external-only testing (`invariants.py`, `lint.py`, `agent-eval/check.py`) instead of Rust unit tests:** Followed Tarn's own `no_rust_unit_tests` architecture rule so zero extra Rust test binaries are compiled and CI stays within `+3.4%`. Passed over adding `#[cfg(test)]` Rust property tests.
3. **Used `probe.py`'s persistent `probe-worker` pool with `-j 4` for `invariants.py`:** Keeps 23 behavioral invariant suites under `4.2 s` total. Passed over spawning one process per assertion (which would have exceeded the `+10%` CI time cap).
4. **Sharded the nightly bug-replay workflow into 4 parallel jobs:** Keeps nightly wall-clock time practical for 201 sequential compile+replay iterations. Passed over a single serial runner (which would risk hitting GitHub Actions job timeouts).
5. **Fixed Live Bug #2 (`segmented.rs`) with `Roles::readable_on(p.mute, track, 4.7)` rather than `4.5`:** Matches Tarn's existing convention across `roles.rs` so 8-bit sRGB rounding never drops a rendered color to `4.48:1` below WCAG AA `4.5:1`. Passed over relaxing the invariant threshold below `4.5:1`.
6. **Left the 12 unrecovered snapshot-lint bugs (`B025`, `B048`, etc.) as honest `GREEN` instead of adding brittle timing sleeps or exact-pixel assertions:** Preserves CI stability and the `+10%` time budget while still exceeding the `90%` target (`90.5%`).
