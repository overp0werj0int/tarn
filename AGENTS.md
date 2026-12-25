# Notes for coding agents

Read [`ARCHITECTURE.md`](ARCHITECTURE.md) before you change code. It explains the parts of
the desktop app and how a keystroke becomes a saved and synced file.

- [`SYNC.md`](SYNC.md) is the wire contract: the sync format, the locked-note format and the
  test values.
- [`desktop/README.md`](desktop/README.md) has the build, test and run commands.
- Desktop: work with `cd desktop && ./dev check` after each edit, build once with `./dev build`, and run `./dev test <filter>` while iterating (`./dev test` automatically rebuilds `target/fast/tarn` when sources are newer; `TARN_NO_REBUILD=1` skips). Run the full `./dev test` and `./dev app` **only once at the very end** (never chain `./dev app` onto every intermediate commit). Linked git worktrees automatically share the main repo's `desktop/target` via `CARGO_TARGET_DIR`. Memory caps: 3.6 GB max / 2 GB swap / `-j 2` for Cranelift `./dev` (`TARN_DEV_MEM`), 5.5 GB max / 4 GB swap / `-j 1` for stable LLVM `./dev app` (`TARN_APP_MEM`). All tests live outside Rust and drive the single compiled `tarn` binary in parallel (no Rust unit tests / `cargo test`). See "Develop" in `desktop/README.md`.
- Check file existence with `rg` or directory listing before reading guessed paths.
- Prefer tolerant rect/presence expectations in new `.case` tests over exact pixel floats unless pixel coordinates are the spec.
- Rune fork: always check and test `/home/p0werj0int/Projects/rune-quire` through `tools/rune-test.py` (never raw parallel `cargo test -p rune --tests`). It enforces `-j 1`, `--test-threads=1`, low priority, and a memory cap, and runs tests sequentially one file/module per process with peak RSS reporting (`tools/rune-test.py check`, `file`, `integration`, `unit`). To test local `rune-quire` changes in Tarn without editing `Cargo.toml` or hitting `Cargo.lock` mismatches, use `cd desktop && ./dev rune-local on [PATH]` (`off` / `status`), which manages gitignored `desktop/.cargo/rune-local.toml`.
- Multi-agent reviews: after an initial full review pass, keep follow-up re-reviews targeted to the new diff and fixed items rather than re-running full suites and full screenshot captures from scratch.
- Keep tasks and threads focused (one cohesive unit per thread/commit rather than multi-hour mega-threads); prefer `rg`/file-listing before reading guessed paths and re-read target lines after edits in large files (`app.rs`, `canvas_app.rs`, `board_app.rs`).
- Desktop: to see what the app does, use `desktop/tests/probe.py`. It replays clicks and keys
  in a headless Tarn and prints where focus is, where an element sits, how far the page has
  scrolled, or what was saved. Use it before a change, to see the behaviour you are about to
  change, and after, to see the new one, before you write or trust a test. From `desktop/`:

  ```sh
  tests/probe.py "tap:editor@0.1 key:End+cmd@0.4 type:hello@0.8 key:f+cmd@1.6" --print focus,rect:find-bar
  tests/probe.py "tap:editor@0.1 key:End+cmd@0.5 key:s+cmd@1.0" --series 1.0:1.6:0.05
  ```

  The first prints one reading. The second samples the same replay over time and prints how
  far the page moved between samples, which is how to see a jump, a glide or a bounce.
  `--print keys` lists the element keys you can name. `--fast` uses the `./dev build` binary.
  `tests/probe.py --help` has the rest. Each probe runs in its own isolated temporary folder and
  can execute in parallel. It needs a built binary and nothing else, and never touches your own notes or settings.
- External test suite: `desktop/tests/run.py` (invoked by `cd desktop && ./dev test`) runs
  `tests/lint.py`, `docs/reader-writer/tools/check-specs.py`, `tools/agent-eval/check.py`,
  `tests/component_fsm.py`, and `tests/cases.py` (`tests/cases/**/*.case`) in parallel against one
  compiled binary. Do not add Rust `#[test]` or `#[cfg(test)]` blocks (`tests/lint.py` enforces this).
- [`docs/reader-writer/`](docs/reader-writer/README.md) is the plan for bringing omarky's
  reader and writer to the desktop app. Its `behavior/` files say what the preview and the
  editor must do. Read the matching file before you change either, and run
  `python3 docs/reader-writer/tools/check-specs.py` after you edit one.
- Desktop UI design system: read [`design/system/DESIGN.md`](design/system/DESIGN.md),
  [`desktop/src/ui/tokens.rs`](desktop/src/ui/tokens.rs),
  [`desktop/src/ui/styles.rs`](desktop/src/ui/styles.rs), and
  [`desktop/src/ui/components/mod.rs`](desktop/src/ui/components/mod.rs) before adding or
  changing desktop UI.
  - **HARD RULE — Never hand-roll UI components.** Always reuse the existing canonical component
    in `desktop/src/ui/components/` for the same function (`Button`, `IconButton`, `SearchField`,
    `input_frame` / `password_field` / `literal_field` / `mono_box`, `choice_card` / `choice_pill`
    / `checkbox_box` / `checkbox_box_sized`, `status_toggle`, `action_card`, `switch`, `segmented`
    / `segmented_sm`, `stepper`, `Keycap` / `kbd` / `key_hint`, `TagBadge` / `tag_badge` / `count_pill` /
    `status_dot` / `error_line` / `drag_stack_badge` / `note_status_icons`, `menu_list` /
    `confirm_popover`, `PickerModal`, `MiniCard`, `mini_bar` / `mini_button`, `EmptyState`,
    `DiffView`, `selection_bar` / `selection_overlay` / `drop_zone` / `fold_pill` /
    `task_hover_bar`, `toast_bar`, `panel_card` / `panel_scroll` / `section_header` / `active_bar`
    / `branch_bar`, `dialog_frame` / `popup_frame` / `bar_edge` / `faded`, `Highlight`, `Control` /
    `label` / `bar_sep`). Never hand-roll buttons, icon buttons, search inputs, choice cards/pills,
    checkboxes, switches, segmented controls, menus, pickers, badges, keycaps, empty states, diff
    views, toasts, popups, or modal dialogs inside a screen/layout file.
  - **Do NOT create a new component unless explicitly instructed by the user.** If explicitly
    instructed to create one:
    1. Place it in its own module under `desktop/src/ui/components/`, composed from
       `ui/tokens.rs`, `ui/styles.rs`, and existing primitives, and export it from
       `desktop/src/ui/components/mod.rs`.
    2. Lock it to **at most 2 sizes** (`Sm` / `Md` or `Panel` / `Dialog`), enforced by
       `components_lock_to_at_most_two_sizes`.
    3. Declare its module (`components/<name>.rs`), tokens, states, and live specimen in BOTH
       `design/system/DESIGN.md` and `design/system/build.py`, and run
       `python3 design/system/build.py`.
    4. Add external finite-state-machine verification in `desktop/tests/component_fsm.py` and run
       it against a built Tarn binary.
  - Keep ALL structural guardrails in `desktop/tests/lint.py` (`no_rust_unit_tests`,
    `tarn_core_ui_free`, `layer_boundaries`, `ui_guardrails`, `component_contracts`,
    `hygiene_guardrails`) passing.
- The "Rules for changes" section at the end of `ARCHITECTURE.md` applies to every change.
- When a change makes `ARCHITECTURE.md` wrong, update it in the same change.
