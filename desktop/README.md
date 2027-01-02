# Tarn for the desktop

Tarn is a plain editor for folders of Markdown files. Each note is a `.md` file on your disk, so any other app can open it. This is the desktop app, built with [Rune](https://github.com/anomalyco/rune), a GPU-rendered Rust UI framework.

## Build and run

You need the Rust toolchain. `rust-toolchain.toml` pins the version that Rune uses, and `rustup` installs it on the first build. On Linux you also need the `libxkbcommon` and `wayland` development packages.

```sh
cargo run --release              # opens the last folder, or the welcome screen
cargo run --release -- ~/notes   # opens a folder
cargo run --release -- note.md   # opens a note in its folder
```

To install Tarn for your user, with a launcher entry and an icon, run:

```sh
./install.sh
```

The script puts the binary in `~/.local/bin/tarn`, the icon in `~/.local/share/icons` and `tarn.desktop` in `~/.local/share/applications`.

## What it does

### Writing

- Edits the `.md` files of a folder. Saves each note half a second after you stop typing, and on quit.
- Shows source with live Markdown highlighting, or a rendered preview (`Ctrl+P`).
- Has a floating formatting toolbar at the top of the note in source mode. It stays in view, and the note scrolls under it. The buttons are bold, italic, strikethrough, heading, link, note link, lists, task, quote, code and image. `Ctrl+B`, `Ctrl+I` and `Ctrl+L` do the same as the first buttons. Turn off Settings, Editor, **Formatting toolbar** to hide it.
- Hides everything but the text in zen mode. Use `Ctrl+.` or the zen mode button in the title bar.
- Fits a narrow window. Below 680 points the sidebar button opens the sidebar over the page, and below 1100 points the outline button does the same for the outline. A press outside, Esc or the button closes it. So does switching between source and preview, or another note. A shortcut such as `Ctrl+F` closes it and then acts.
- Locks a note with its own password: use the lock button at the end of the toolbar, or "Lock note with a password…" in the command palette. Tarn encrypts the note with AES-256-GCM and a key from the password. The file on disk, search, the link index and sync see only the encrypted text. To read the note, enter the password. Each save encrypts the note again. The note locks again when you close its tab or select the lock button. "Remove password" in the command palette saves it as plain text again. If you forget the password, nobody can open the note. `../SYNC.md` describes the format.

### Images

- Shows images in the preview: `![alt](path)` relative to the note, `![[name.png]]` anywhere in the folder, and `https://` images. PNG, JPEG, GIF, WebP, BMP, SVG and AVIF work.
- Adds an image when you drop it on a note, paste it, or pick it with the image button in the toolbar (`Ctrl+Shift+I`). Images from outside the folder are copied into `attachments/`. A pasted screenshot is saved as `attachments/Pasted image <date> <time>.png`.
- Takes file drops on Wayland too (handled natively by Rune's Wayland `wl_data_device` drop support).

### Links and search

- Links notes with `[[Note name]]`. `Ctrl`-click a link to follow it. A link to a missing note creates the note.
- Rewrites links in other notes when you rename a note.
- Finds tags (`#tag`), searches every note (`Ctrl+Shift+F`), and lists headings and backlinks.
- Opens any note with the quick switcher (`Ctrl+Shift+O`) and runs any command from the palette (`Ctrl+K`).
- Lists every shortcut in Settings, Shortcuts and lets you filter and rebind any key (saved in `keybindings.json`).

### Folders

- Shows the folder in the sidebar: the search field and "+" at the top, the open notes on the darker Open shelf, the folder's notes under its label, and the tags, trash, sync status (when configured) and settings buttons at the foot. A click on the Open or folder label folds that list to one row, and dragging the bar between them moves the split. Tarn remembers both, the same for every folder.
- Makes folders: right-click the folder's label in the sidebar or a folder, or use "New folder" in the command palette.
- Creates a note inside a folder: use the `+` on the folder's row, right-click the folder, or type `Folder/Name` in the quick switcher. A path creates the folders it names.
- Moves a note into a folder when you drag it onto the folder. Drop it on the folder's label or on the tree's empty space to move it to the root. Links that spell out the old folder follow the note.
- Moves deleted notes to `.trash` inside the folder.
- Deletes a folder from its right-click menu. A folder with notes asks first. The folder moves to `.trash` with every file in it, so you can get it back.
- After a delete, a toast names the note or folder and offers Undo for six seconds, on its button or with `Ctrl+Shift+R`. Undo moves it back from `.trash` and reopens its tab. Opening another folder ends the offer, so a note only ever goes back to its own folder.
- Picks up changes that other apps make to the folder while Tarn is open.

### Look

- Sets notes in iA Writer Quattro S, with code in iA Writer Mono S, at 14 px. Settings, Editor picks the source-mode font (Quattro S, Duospace, Mono S, IBM Plex Mono, Courier Prime or Spline Sans Mono), the code font and the size, from 9 to 32 px. Settings, Appearance picks the preview's font: Quattro S, Newsreader or Instrument Sans.
- Sets the sidebar, the menus, key names and tooltips in iA Writer Quattro S. For the system's monospace font instead, set `"panel_font": "mono"` under `settings` in `state.json` (`~/.config/tarn/state.json` on Linux); `"quattro"` is the default. Settings has no row for it.
- Has 14 themes in Settings, Appearance: 6 for light mode and 8 for dark mode. You pick one for each mode, and "Match system" switches between them.
- Works Settings from the keyboard. Tab and Shift+Tab move through the controls in reading order, with a ring in the text colour on the one in focus (while selection uses the accent). Space or Return presses it. The arrow keys move through a set of choices, such as the themes or a segmented control, and pick one. Esc closes Settings.
- Works every menu from the keyboard. Up and Down move through it, a letter jumps to an item, Enter or Space picks one and Esc closes it. Right-click the folder's label in the sidebar, or press `Shift+F10` on it, for its menu. `Shift+F10` or the Menu key opens the editor's menu below the caret.
- Works the sidebar's lists from the keyboard: the file tree, the Open list, the search results, the tags, and the outline's headings and backlinks. Tab enters a list at its current row and the next Tab leaves it. Up, Down, Home and End move. In the tree, Right opens a folder and Left closes it or goes to its folder. Enter opens the note, folder, heading, match or tag, and `Shift+F10` or the Menu key opens a tree row's menu. Esc gives the keyboard back to the note. A click on a row leaves the keyboard where it was.
- Reaches every control from the keyboard. Tab reaches the search field, "+" (New note), the Open and folder labels (Enter or Space folds the list under one), the tags, trash, sync status and settings buttons, and the formatting toolbar (one stop, Left and Right inside it). `F6` and `Shift+F6` move between the sidebar, the note and the outline. Down in the search field moves into the results. While a control in a side panel or the toolbar has focus, no key reaches the note behind it, and when that control goes away the keyboard goes back to the note.
- Opens one thing over the page at a time: a menu, a drawer, a dialog or the palette. It holds the keyboard while it is open, and when it closes the keyboard goes back where it was.
- Lets you pick the accent colour from 9 swatches, or type a `#rrggbb` value. An accent that is too dark to read on a dark theme gets lighter for text.
- On Omarchy, offers the current Omarchy theme in the list of its mode and follows theme switches while Tarn runs. Under "Match system", a pick of Omarchy holds in light and dark mode, and a mode without a pick uses the Omarchy theme.

### Window

- On Linux, the title bar has no window buttons. The window manager closes and places the window. To quit, press `Ctrl+Q` or use **Quit** in the command palette.
- On Wayland, a touchpad swipe scrolls a note as far as Chromium scrolls a web page. Rune's winit scales the touchpad value by 12, as Chromium does.
- On Linux, lifting the fingers mid-swipe throws the page on Chrome's fling curve. Resting the fingers on the touchpad stops it, and so does a new swipe. A quick second swipe the same way adds to the throw, as in Chrome.
- On macOS the shortcuts use `⌘` in place of `Ctrl`.

On first launch Tarn writes a sample folder, Field Notes, to `~/Documents/Field Notes`. If that folder already exists, the sample goes to Tarn's data folder instead. Settings and open tabs live in `state.json` in Tarn's config folder, `~/.config/tarn/` on Linux, never in a notes folder.

## MCP server

Tarn can serve a folder to AI apps that speak the Model Context Protocol, such as Claude Desktop or Cursor. Turn it on in Settings, MCP. Settings, MCP also shows the client configuration to copy.

With the stdio transport, the AI app starts Tarn's helper itself:

```json
{ "mcpServers": { "tarn": { "command": "tarn", "args": ["mcp", "--folder", "/path/to/notes"] } } }
```

With the HTTP transport, Tarn serves `http://127.0.0.1:3917/mcp` while the app is open. Each request needs the access token from Settings as a `Bearer` header.

Access is read-only by default. Each tool has its own switch, and hidden folders stay out of listings, search and note creation. Switching to **Read & write** allows connected apps to apply edits directly; interactive approval prompts are not available in this version.

## Sync

Settings, Sync & backup connects a notes folder to a bucket. **Test connection** reads the remote folder and reports what it holds. After it passes, Tarn syncs when the folder opens, after you save, every 5 minutes, or only when you select **Sync now**, as you choose. The sidebar footer shows the last sync. Select it to open the sync settings.

- Each notes folder has its own **Remote folder**. Without a value, it is `tarn/<folder name>/`.
- Notes, images up to 50 MB and folders sync. A file that you delete on one device moves to `.trash` on the others.
- A request that the service does not answer in time is tried again up to 4 times. Transfers run 8 at a time.

Tarn keeps a record of the last sync for each folder and bucket in `sync/` in its config folder. The record lets Tarn tell an edit from a delete. See [`../SYNC.md`](../SYNC.md) for the format.

## Not in this version

- Scrolling the reader takes about 5 ms a frame on a 5,000-line note, because the whole page is painted each frame. omarky's budget is under 1 ms on average.
- The passphrase and keys you enter are saved in `state.json`, which only your user can read. They are not in the system keychain.
- The macOS and Windows builds come from CI and are not tested on those systems yet.

## Develop

Use `./dev` while you work. It checks and tests an edit in seconds, and it leaves the app build alone.

```sh
./dev check            # types and borrows only: 1 to 3 seconds after an edit. Repeat this while you edit.
./dev clippy           # the same, with lints
./dev build            # an unoptimized binary at target/fast/tarn, to try a change at once
./dev test canvas      # parallel behavior cases matching the filter, driving target/fast/tarn
./dev test             # full external suite (lint, specs, CLI/MCP, FSM, behavior cases) on one binary
./dev app              # the app itself: plain `cargo build`, target/debug/tarn. Once, at the end.
./dev rune-local on    # patch Rune crates to local ../rune-quire without editing Cargo.toml (off|status)
```

- To see what the app does with a click or a key, without opening a window, run `tests/probe.py` (`tests/probe.py --help`). It replays input headless and prints focus, an element's place, the page's scroll position or the saved notes, once or sampled over time.
- To see every screen at once, run `./dev app`, then `tests/screens.py`. It screenshots the views, menus, dialogs, settings and themes, one variant per line of the script, on the demo folder in `tests/fixtures/screens`, into `target/screens` with an `index.html` and contact sheets. A variant whose click missed is reported as a failure. `tests/screens.py --help` says how to add one.
- To check the keyboard focus ring, run `tests/focus_tour.py` (needs Pillow and numpy). It tabs through
  every screen, measures the ring at each stop in pixels, coverage and contrast, checks that nothing
  clips it and that it overlaps no neighbour, and writes contact sheets. `--only board --scale 1
  --omarchy white` narrows it to a screen, a display scale and a theme. `--grid` also draws each stop
  as `../tools/flow_walker.py` does: a wireframe on the 0.5 pt grid.
- Shared desktop UI tokens, text styles and components live in `src/ui/tokens.rs`, `src/ui/styles.rs` and `src/ui/components/` (documented in `../design/system/`).
- Check first. Run `./dev check` after each edit, `./dev test` with a filter while iterating, and the full `./dev test` and `./dev app` only once at the very end.
- `./dev test` automatically rebuilds `target/fast/tarn` when sources are newer (`TARN_NO_REBUILD=1` skips).
- Linked git worktrees automatically share the main repo's `desktop/target` via `CARGO_TARGET_DIR` when unset.
- `./dev` compiles this crate unoptimized with the Cranelift backend on a nightly toolchain, in its own profile (`fast`) and its own folder (`target/fast`). Dependencies stay on LLVM. Install the toolchain once:

  ```sh
  rustup toolchain install nightly-2026-11-17 --profile minimal -c rustc-codegen-cranelift-preview -c clippy
  ```

- Plain `cargo build` and release builds still use the pinned stable toolchain. They work as before and need no nightly.
- All tests live outside Rust and drive the single compiled `tarn` binary through its public CLI, MCP, and headless `--script`/`--tree` interfaces (`tests/run.py`, `tests/lint.py`, `tests/component_fsm.py`, `tests/cases.py`, `../tools/agent-eval/check.py`). Each run uses an isolated temporary home and vault directory and executes in parallel (`-j` / `TARN_TEST_JOBS`, default 4). `tests/probe.py` enforces a 45 s per-run timeout (`TARN_PROBE_TIMEOUT`).
- The fast binary runs this crate's code unoptimized, so its timings are not the app's. Use it for behaviour. Measure timing on `./dev app` or a release build.
- Every `./dev` build command runs at the lowest CPU and disk priority under a memory cap: Cranelift `./dev` commands (`check`, `clippy`, `build`, `run`) default to 3.6 GB max, 2 GB swap, and 2 build jobs (`TARN_DEV_MEM`, `TARN_DEV_MEM_HIGH`, `TARN_DEV_SWAP`, `CARGO_BUILD_JOBS`), while stable LLVM `./dev app` defaults to 5.5 GB max, 4 GB swap, and 1 build job (`TARN_APP_MEM`, `TARN_APP_MEM_HIGH`, `TARN_APP_SWAP`, `CARGO_BUILD_JOBS`).

```sh
python3 tests/run.py --fast                              # full external suite on target/fast/tarn
python3 tests/cases.py --fast -j 4 canvas                # run matching behavior cases in parallel
cargo run -- --snap shot.png --size 1280x800 --scale 2   # render a frame headless
cargo run -- --snap shot.png --scene dark                # scenes: welcome, preview, dark, focus, settings, board, note (Note mode)
cargo run -- --script events.json --snap shot.png --at mark:end   # play input events, then render
```

- A headless run opens the folder in `TARN_FOLDER`, and the note `TARN_NOTE` in it if set. `--scene parity` shows the reader as omarky's screenshots do (VER-30): preview mode, body size 14, the Omarchy theme under `HOME`, no side panels. Set `HOME`, `XDG_CONFIG_HOME` and `XDG_DATA_HOME` to an empty folder, so the run does not touch your own settings.
- `TARN_SMOOTHING` picks another text rasterizer, for comparing renders. `ref/` holds renders of the design in Chromium, used as the reference for pixel comparisons.
- `Cargo.toml` pins `rune` and `rune-mermaid` to the same revision of `overp0werj0int/rune` (`quire/dev`; no vendored `[patch.crates-io]` overrides remain). To test local `/home/p0werj0int/Projects/rune-quire` changes without dirtying `Cargo.toml` or hitting `Cargo.lock` mismatches, run `./dev rune-local on [PATH]` (`./dev rune-local off` to revert, `./dev rune-local status` to inspect); this writes gitignored `.cargo/rune-local.toml` and passes it automatically to `./dev check`, `clippy`, `build`, `run`, `test`, and `app`.
