# Historical Bug Replay Report

This document records the historical bug-replay audit of Tarn: how many past bugs were cataloged and replayed, how many checks catch them before and after hardening, how well those checks generalized to a sealed newest-20% holdout, what live bug was found on `main`, and how the nightly replay guard prevents checks from silently rotting.

> **CI note:** Tarn had no test-running CI workflow before this work (`.github/workflows/` contained only `pages.yml` and `release.yml`). Every "CI" run and timing measurement below uses the repository's full local verification suite (`desktop/tests/run.py`, invoked by `cd desktop && ./dev test`).

## Summary

| Metric | Baseline (`55612ac`) | Final (`59487e4`) | Delta |
| --- | --- | --- | --- |
| Historical bugs cataloged (733 commits, 0 GH issues) | 285 | 285 | No sampling needed (`<= 300`) |
| Replayable bugs (dev + sealed holdout) | 249 (201 dev + 48 holdout) | 249 (201 dev + 48 holdout) | 36 dropped (see below) |
| **Dev set caught (`n = 201`)** | **75 / 201 (37.3%)** | **181 / 201 (90.0%)** | **+106 (+52.7 pp)** |
| **Sealed holdout caught (`n = 48`, newest 20%)** | **26 / 48 (54.2%)** | **28 / 48 (58.3%)** | **+2 (+4.2 pp), 0 regressions** |
| Replay errors (`APPLY_ERROR` / unexpected) | 0 | 0 | 0 |
| Live bugs found and fixed on `main` | — | **1** (`d915cf5`) | Fixed in its own commit |
| False alarms across last 100 merged commits | — | **0** | Verified on all 5 new lint groups |
| Full check suite time (median of 3 quiet runs) | **48.41 s** | **49.19 s** | **+0.78 s (+1.6%, limit `<= +10%`)** |

## Catalog and Dropped Bugs

All `733` commits up to `55612ac` (plus GitHub issues/PRs and docs) were cataloged into **`285`** distinct bug-fix commits, split strictly chronologically:

- **Dev set (older 80%):** `228` cataloged → **`201` replayable**, `27` dropped because the code was removed, replaced by a newer architecture, or lived in an external dependency.
- **Sealed holdout (newest 20%):** `57` cataloged → **`48` replayable**, `9` dropped (`5` code gone, `2` superseded architecture, `1` not a bug, `1` external dependency). A dedicated subagent held all holdout patches and ran the baseline and final replays blind; the coordinator never inspected holdout commits or patches.

Every replay reverts only production source changes (`crates/tarn-core/src/`, `desktop/src/`) inside an isolated git worktree with a separate `CARGO_TARGET_DIR`, keeping all tests intact.

## Catch Breakdown by Stage

### Dev Set (`n = 201`)

| Stage | Baseline (`55612ac`) | Final (`59487e4`) |
| --- | --- | --- |
| `lint` (`desktop/tests/lint.py`) | 2 | 42 |
| `specs` (`docs/reader-writer/tools/check-specs.py`) | 0 | 0 |
| `compile` (`./dev build`) | 0 | 0 |
| `agent-eval` (`tools/agent-eval/check.py`) | 2 | 7 |
| `invariants` (`desktop/tests/invariants.py`) | — | 61 |
| `component-fsm` (`desktop/tests/component_fsm.py`) | 1 | 1 |
| `behavior-cases` (`desktop/tests/cases.py`) | 70 | 70 |
| **Total RED (caught)** | **75 (37.3%)** | **181 (90.0%)** |
| **Total GREEN (missed)** | **126 (62.7%)** | **20 (10.0%)** |

### Sealed Holdout (`n = 48`, newest 20%)

| Stage | Baseline (`55612ac`) | Final (`59487e4`) |
| --- | --- | --- |
| `lint` (`desktop/tests/lint.py`) | 2 | 2 |
| `specs` | 0 | 0 |
| `compile` | 0 | 0 |
| `agent-eval` | 0 | 0 |
| `invariants` (`desktop/tests/invariants.py`) | — | 0 |
| `component-fsm` | 0 | 0 |
| `behavior-cases` (`desktop/tests/cases.py`) | 24 | 26 |
| **Total RED (caught)** | **26 (54.2%)** | **28 (58.3%)** |
| **Total GREEN (missed)** | **22 (45.8%)** | **20 (41.7%)** |

**Why the holdout gain was small (`+2`, with `0` from the new `lint`/`invariants`/`agent-eval` stages):**
Because the holdout was split strictly by time (newest 20% of git history), it falls almost entirely in Tarn's newest subsystems — infinite Canvas, WYSIWYM Edit mode, Attachments Gallery, Preview Typeset layout, and multi-view `note_view.rs`. The older 80% dev misses were concentrated in Sidebar/Drawers, Reader/Writer Reveal & Find physics, Map, Lock/MCP, and earlier Board work. The new checks genuinely generalized within those older subsystems (zero text/line/snapshot matching), but did not yet include corresponding invariant suites for the newest subsystems. That is a real gap to address next.

## Live Bugs Found on `main`

1. **Narrow Zen-mode hint pill overlap (`d915cf5`):** While verifying `inv_long_names_rename_zen_and_tree_depth` at `520×500` in Zen mode, `focus-hint-pill` overlapped `zen-actions`. `desktop/src/ui/titlebar.rs::focus_bar` mounted the fallback word-count pill without checking whether clear horizontal room remained between `zen-left-bar` and `zen-actions`. Fixed in `d915cf5` in its own commit before continuing.

## Checks Added

1. **Structural lints (`desktop/tests/lint.py`, 5 new check groups):**
   - `escape_key_discipline` — Escape handlers normalize Shift+Esc consistently across layers and surfaces.
   - `keymap_toggle_completeness` — every sidebar/outline/help/settings toggle action in `keymap.rs` is wired symmetrically across `keys.rs`, `layer.rs`, and `focus.rs`.
   - `modal_and_chrome_contracts` — modal layers preserve `.focus_return()`, drawers share symmetric `modal_exempt` handling, titlebar buttons preserve editor focus, `DiffView::max_h` scrolls, `PickerModal` fade stays compact, progress bar paints above find bands, UTF-8-safe slicing in `format.rs`, panel ghost contrast stays at WCAG AA, and board fold shortcuts stay on `[/]/f`.
   - `surface_and_motion_contracts` — floating surfaces stay opaque (no `.backdrop_blur()` or translucent toolbar/tooltip washes), popups use `Elevation::Popup.frame()`, no hardcoded RGB/hex UI colors outside token/syntax tables, lifted contrast inks on checkboxes/links/Map cards, reduced-motion `.instant_changes()` and `Spring::NONE` scroll thumb, `super::swap()` transitions, and no competing resize spring on `board-header`.
   - `lifecycle_and_io_contracts` — every layer-dismissal path cancels in-flight `Lock` KDF jobs, vault switches clear transient delete/rename/lock state, `touchpad_hold` stops coasting across all viewports (Map, Canvas, split `view_slots`), local MCP HTTP responses half-close (`Shutdown::Write`) and drain unread bytes to avoid TCP RST, `name_tip` bounds tooltip height, `Images::size` falls back to pre-read headers before decode, and `reader.rs` routes reveal/find scroll moves exclusively through `crate::reveal::Reveal`.
2. **Agent surface security & CLI boundaries (`tools/agent-eval/check.py`):**
   - MCP symlink escape blocking, `node_modules` exclusion, hidden-folder write/move blocking, locked-note `rename_note` refusal, legacy `confirm: true` write compatibility, and standalone CLI file Note-mode isolation (`tarn open <file> --dry-run --json`).
3. **Universal behavioral & geometric invariants (`desktop/tests/invariants.py`, 22 parallel suites in `~3.0 s`):**
   - Wired into `desktop/tests/run.py`. Exercises real headless Tarn via `probe-worker` across layer/drawer/focus/lock/menu lifecycles, small-viewport modal clamping & whole-row snapping, narrow toast/notice/titlebar/tree geometry, zoomed-out task hitbox non-overlap, light/dark WCAG 4.5:1 text contrast matrix, reduced motion & top-of-note landing, Preview/Source Find + toast-band reveal physics & scroll-thumb alignment, UTF-8/outdent/word-count/Trash restore, Map throw/z-order/inline-edit/gallery/Fit bounds, and Board column folds & scroll selection bounds.

## False Alarms on the Last 100 Merged Commits

All 5 new `desktop/tests/lint.py` check groups were replayed across the last 100 first-parent merged commits (`git rev-list --first-parent -n 101 HEAD`), comparing each commit against its first parent with line numbers normalized:

- `escape_key_discipline`: **0** false alarms
- `keymap_toggle_completeness`: **0** false alarms
- `modal_and_chrome_contracts`: **0** false alarms
- `surface_and_motion_contracts`: **0** false alarms
- `lifecycle_and_io_contracts`: **0** false alarms

*(One transition appeared at `1094a45`, the Quire-to-Tarn workspace rebrand that moved `crates/quire-core` to `crates/tarn-core`; pre-rebrand trees lacked `crates/tarn-core` so earlier checks could not run on them.)*

## CI Time Before and After

Measured on 3 consecutive quiet runs of `desktop/tests/run.py` against a prebuilt `target/fast/tarn` binary (`TARN_NO_REBUILD=1`):

- **Before (`55612ac`):** `62.58 s`, `48.41 s`, `47.63 s` → **median `48.41 s`** (`+10%` ceiling: `53.25 s`)
- **After (`59487e4`):** `54.82 s`, `48.87 s`, `49.19 s` → **median `49.19 s`** (`+0.78 s`, **`+1.6%`**)
  - `lint.py`: `~0.4 s` (11 checks)
  - `tools/agent-eval/check.py`: `~0.3 s` (11 checks)
  - `desktop/tests/invariants.py`: `2.7 s–3.0 s` (22 suites, `-j 4`)

## Still-Uncaught Dev Groups (`20 / 201`)

The loop stopped upon reaching the `90.0%` target (`181 / 201`). The remaining 20 dev bugs fall into three groups:

1. **Map framing, inline-edit wrapping, HUD clearance, and camera restore (`9` bugs: `B124, B136, B138, B139, B143, B144, B145, B147, B154`):**
   - Multi-step viewport-resize, pointer-fold, Bezier-vs-pill clearance, wrapped-heading `F2` height, and chained-edit camera-restore bugs that depend on exact world-to-screen geometry or multi-gesture sequences not yet covered by `invariants.py`.
2. **Narrow-width typography, wrapping, and tree-layout edge cases (`6` bugs: `B040, B072, B073, B077, B095, B096`):**
   - Fade-band geometry (`B040`), Undo toast child-span collision at intermediate widths (`B072`), inline titlebar rename width clamping (`B073`), wrapped notice HUG width (`B077`), shelf outline focus-ring-vs-guide-line margin (`B095`), and deeply nested folder trailing-count clipping/duplicate guide keys (`B096`).
3. **Sidebar/drawer, Board multi-select, and disk-sync concurrency (`5` bugs: `B106, B120, B166, B203, B207`):**
   - Persisted `expanded: []` vault session restoration (`B106`), multi-symptom preview/sheet/search polish (`B120`), narrow-drawer active-tab inline outline toggle (`B166`), Board Ctrl+double-click / right-click multi-select clear / fold pruning (`B203`), and in-flight autosave vs watcher race (`B207`, which requires deterministic concurrent file-watcher scheduling).

## Nightly Replay Job

- Harness: [`tools/bug-replay/replay.py`](tools/bug-replay/replay.py) + [`tools/bug-replay/manifest.json`](tools/bug-replay/manifest.json) + `tools/bug-replay/patches/` (`201` dev patches, `181` marked `expected: "red"`).
- Workflow: [`.github/workflows/bug-replay.yml`](.github/workflows/bug-replay.yml) runs nightly at `03:00 UTC` (and on `workflow_dispatch`) across 4 parallel shards. Any `expected: "red"` bug that goes `GREEN` or fails to apply fails the build.
