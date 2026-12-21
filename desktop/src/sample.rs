//! The "Field Notes" sample folder. Tarn writes it on first launch and on "Restore".
//!
//! Includes notes, boards, attachments, and an infinite canvas demonstrating every Tarn mode:
//! Source, Edit (WYSIWYM), Preview (Default and Typeset), Mind map, Board (Columns, Dither,
//! Amoeba), Infinite Canvas, and Attachments Gallery.

use std::path::{Path, PathBuf};

use crate::keymap::default_label;

pub const NAME: &str = "Field Notes";
pub const RESTORE_NAME: &str = "Field Notes (sample)";
pub const FOLDERS: [&str; 6] = ["Attachments", "Boards", "Canvases", "Docs", "Drafts", "Journal"];
pub const EXPANDED: [&str; 4] = ["Boards", "Canvases", "Docs", "Drafts"];
pub const TABS: [&str; 5] = [
    "Drafts/On slow software.md",
    "Drafts/On digital typesetting.md",
    "Docs/Mind map studio.md",
    "Boards/Release roadmap.md",
    "Welcome.md",
];

/// Binary sample attachments written under the vault root.
pub fn assets() -> &'static [(&'static str, &'static [u8])] {
    &[
        ("Attachments/typeset-plate-grid.png", include_bytes!("../assets/sample/typeset-plate-grid.png")),
        ("Attachments/chart.png", include_bytes!("../assets/sample/chart.png")),
        ("Attachments/wireframe.png", include_bytes!("../assets/sample/wireframe.png")),
    ]
}

/// Picks a fresh non-destructive folder path inside `parent` for `"Restore sample notes"`
/// (`Field Notes (sample)`, then `Field Notes (sample 2)`, `Field Notes (sample 3)`, …)
/// so restoring never overwrites an existing `Field Notes` folder or prior user edits (`P-ENG-05`).
pub fn fresh_restore_path(parent: &Path) -> PathBuf {
    let first = parent.join(RESTORE_NAME);
    if !first.exists() {
        return first;
    }
    let mut n = 2u32;
    loop {
        let candidate = parent.join(format!("{NAME} (sample {n})"));
        if !candidate.exists() {
            return candidate;
        }
        n += 1;
    }
}

/// The sample is written once, using the default keymap's labels.
pub fn files() -> Vec<(&'static str, String)> {
    let key = default_label;
    vec![
        (
            "Welcome.md",
            format!(
                "# Welcome to Tarn

Tarn opens a folder of plain Markdown (`.md`) and Canvas (`.canvas`) files on your disk. There is no database and no import step, so any other editor or tool can read the same files.

## Ways to see one note

- **Source** ({}) shows Markdown with syntax highlighting and a floating formatting bar.
- **Edit** ({}) renders every block like the preview while keeping the active block editable in place.
- **Preview** ({}) reads like a page. Press `L` on any note to switch between Default and **Typeset** layout, as in [[On digital typesetting]].
- **Mind map** ({}) turns headings, lists, and cards into a tidy tree you can edit and fold, as in [[Mind map studio]].
- **Board** opens any note with `kanban-plugin: board` as Kanban columns or radial **Dither** and **Amoeba** rings. Try [[Release roadmap]] and [[Radial sprint]].

## Space and files

- Open `Canvases/Studio overview.canvas` to arrange live notes, shapes, sticky notes, and Story Paths on an infinite canvas.
- Open `Attachments/` in the sidebar for the **Attachments Gallery**.
- Link notes with double brackets, like [[On slow software]] or [[System diagrams]]. Click a link in preview, or {} it in source, to follow it.
- Tag anything with a hash, like #essay or #todo.
- {} jumps to any note. {} lists every command.

## Try it

- [x] Open this folder
- [ ] Read [[On digital typesetting]] in Typeset preview
- [ ] Explore [[Mind map studio]] in Map mode
- [ ] Drag a card on [[Release roadmap]] or switch to [[Radial sprint]]
- [ ] Turn on zen mode with {}

> A link to a note that doesn't exist yet, like [[Someday]], creates it when you follow it.
",
                key("app.mode-source"),
                key("app.mode-edit"),
                key("app.mode-preview"),
                key("app.mode-map"),
                key("writer.follow-link-click"),
                key("app.quick-switcher"),
                key("app.command-palette"),
                key("app.focus-mode")
            ),
        ),
        (
            "Drafts/On slow software.md",
            "# On slow software

#draft #essay

The text editor I used in 2004 opened before I could lift my finger off the trackpad. The one I use now shows a splash screen. It has more features than I will ever touch, and I pay for every one of them in the half-second I wait each morning.

Some of this is nostalgia. Most of it isn't. A tool that responds instantly disappears, and a tool that hesitates reminds you it exists. When you are trying to write, the reminder costs more than the wait.

## What makes a tool feel fast

Three things, roughly in order:

1. **Input latency.** The gap between a keypress and a letter on screen. Under about 30 ms it feels like paper.
2. **Startup.** If opening a note takes longer than remembering why you wanted it, you stop opening notes.
3. **Predictability.** The same command does the same thing, in the same place, every time.

None of these appear on a feature list, which is why they are the first things traded away.

## Plain files

Software stays fast when it does less, and the simplest way to do less is to keep your work in a format that needs no software at all. A Markdown file is readable in any editor written in the last forty years, and it will be readable in the next forty.

> The best file format is one you could parse with a pencil.

## To do

- [ ] Pull the write-latency numbers from [[System diagrams]]
- [ ] Compare paragraph measure notes with [[On digital typesetting]]
- [ ] Trim the second section by half #todo
"
            .into(),
        ),
        (
            "Drafts/On digital typesetting.md",
            "---
title: On Digital Typesetting
author: Tarn Press
date: 2026-12-21
status: published
tags:
  - typeset
  - typography
  - essay
preview-layout: typeset
---

# On Digital Typesetting

Tarn Press · December 2026

> Typography exists to honor content. Like a crystal goblet, the finest setting disappears behind the argument and lets every proportion carry the reader effortlessly down the page.
> — Robert Bringhurst

In the craft of scholarly publishing, digital notes rarely receive the typographic care given to printed books.[^1] Setting prose in bundled `Latin Modern Roman` with true small caps for acronyms such as LATEX, PDF, and OTF restores the calm texture of classic presswork. Even small touches—em dashes without stray gaps, en-dash ranges like 1978--2026, proper ellipses..., and non-breaking ties such as Fig. 1 or p. 42—quietly prevent awkward line breaks.[^margin] You can also mark a key passage with ==warm paper highlight==, tag a concept inline like #typography, or link straight to [[On slow software]] without breaking the baseline rhythm.

![Villard de Honnecourt page canon: inner, top, outer, and bottom margins proportioned at 2 : 3 : 4 : 6 across a balanced reading spread.](../Attachments/typeset-plate-grid.png)

## Lists, Tasks & Measure

Typeset lists follow classic LaTeX `enumitem` and `amssymb` geometry. Every checkbox is sized to optical cap-height (`0.65 em`) and seated flush on the text baseline; bullets sit centered on the optical x-height across all three nesting depths.

- [x] Bundle GUST Latin Modern Roman, Roman Caps, and Mono faces
  - [x] Seat LaTeX task boxes flush on the quantized baseline
  - [ ] Verify keyboard checkbox toggling (`Tab` + `Space`)
- [x] Balance the `[66 ch column + sidenote]` spread when Tufte notes appear
- [ ] Compare margin rhythm with [[System diagrams]]

## Callouts, Tables & Listings

> [!NOTE]
> **Theorem 1 (Measure & Leading).** Keeping line length near 66 characters with book leading (`1.46×`) minimizes saccade return errors while preserving generous outer margins for commentary.

> [!TIP]
> Press `L` in Preview mode—or set `preview-layout: typeset` in front matter—to switch between Tarn's Default reader and Typeset mode on any note.

| Element | Default Mode | Typeset Mode | Convention |
| --- | --- | --- | --- |
| Body face | iA Writer Quattro S (`14 pt`) | Latin Modern Roman (`17 pt`) | Optical `1.22×` scale |
| Leading | `1.60×` (`22 pt`) | `1.46×` (`25 pt`) | Half-baseline rhythm |
| Checkboxes | `11 pt` rounded | `11 pt` square | Flush on baseline |
| Tables | Subtle row hairlines | Booktabs rules | No vertical rules |

---

### Quantized Baseline Calculation

```rust
/// Quantized Parley baseline (ascent/descent rounded, top half-leading floored).
pub fn baseline(asc: f32, desc: f32, size: f32, lh: f32, scale: f32) -> f32 {
    let (a, d) = ((asc * size * scale).round(), (desc * size * scale).round());
    (a + ((lh * scale - a - d) / 2.0).floor()) / scale
}
```

### Typeset Pipeline

```mermaid
flowchart LR
    MD[\"Markdown Source\"] --> AST[\"CommonMark + GFM\"]
    AST --> TY[\"Typeset Engine\"]
    TY --> COL[\"66 ch Column\"]
    TY --> SN[\"Tufte Sidenotes\"]
```

[^1]: Donald E. Knuth introduced TeX in 1978 because early digital phototypesetting had degraded the visual craft of *The Art of Computer Programming*.
[^margin]: {-} Unnumbered margin note (`{-}`): sits quietly beside its paragraph without adding a superscript numeral to the prose.
"
            .into(),
        ),
        (
            "Docs/System diagrams.md",
            "---
title: System Diagrams
tags:
  - docs
  - mermaid
  - architecture
---

# System Diagrams

Native Mermaid diagrams, tables, callouts, and attachments rendered directly on the GPU in Tarn Preview. Every figure follows the active light or dark theme and opens full-size on click. See also [[On slow software]] and [[Release roadmap]].[^src]

## Keystroke to Sync Pipeline

```mermaid
flowchart LR
    subgraph Editor[\"Writing & State\"]
        K([Keystroke]) --> E[Editor Buffer]
        E --> U[(Undo Stack)]
        E --> D{500 ms idle?}
    end

    subgraph Storage[\"Vault & Sync\"]
        D -- Yes --> G[DiskSyncTracker]
        G --> F[(Markdown .md)]
        F --> S{Sync enabled?}
        S -- Yes --> R[(Remote Bucket)]
        S -- No --> Done([Saved Locally])
    end

    D -- No --> E
```

## Storage & Metrics

| Measure | Today | Target | Notes |
| --- | ---: | ---: | --- |
| Cold startup | 42 ms | < 50 ms | Native Rune GPU shell |
| Keystroke latency | 8 ms | < 16 ms | Single-frame commit |
| Sync conflict rate | 0.2% | 0.0% | Three-way base merge |

> [!TIP]
> Right-click any diagram or table in Preview to copy its source or expand it into a zoomable modal.

## Weekly Activation

![Weekly activation chart](../Attachments/chart.png)

## Autosave Sequence

```mermaid
sequenceDiagram
    actor User
    participant App as Tarn App
    participant Disk as Vault (.md)

    User->>App: Edit in Source, Edit, Map, or Board
    App->>App: Debounce 500 ms
    App->>Disk: Atomic write .md
    Disk-->>App: Clean revision saved
```

[^src]: Measured on a 1,000-note local folder with sync idle.
"
            .into(),
        ),
        (
            "Docs/Mind map studio.md",
            "---
title: Mind Map Studio
tags:
  - docs
  - mindmap
markmap:
  layout: both
---

# Tarn Spatial Studio

## Views on One File

- **Source** (`Ctrl+E`) — syntax-highlighted Markdown
- **Edit** (`Ctrl+Shift+E`) — live WYSIWYM prose
- **Preview** (`Ctrl+P`) — Default & Typeset reading
- **Mind map** (`Ctrl+M`) — tidy tree on a zoomable canvas
- **Board** — Kanban columns, Dither & Amoeba rings

## Editing Loop

- [x] `Tab` adds a child, `Enter` adds a sibling
- [x] `F2` edits inline with autocomplete
- [x] `Alt+Arrows` moves branches safely
- [ ] `Space` folds branches with `+N` counts

## Rich Map Cards

### Layout Reference

![Pricing wireframe](../Attachments/wireframe.png)

### Code Card

```rust
pub fn zoom_step(current: f32, factor: f32) -> f32 {
    (current * factor).clamp(0.1, 4.0)
}
```

### Principle

> Good tools disappear behind thought: plain Markdown on disk, calm motion on screen, one undo stack everywhere.

## Spatial Canvas

- Arrange live note cards in any view mode
- Lift blocks from notes without duplicating text
- Chain cards into **Story Paths** to present or export
- See [[Release roadmap]] and [[On digital typesetting]]

## Keyboard Reference <!-- markmap: fold -->

- `0` fits the whole map to the viewport
- `Ctrl+;` isolates the selected branch
- `L` switches between Both, Right, Left, Down, and Up
- `Ctrl+F` searches inside folded branches too
"
            .into(),
        ),
        (
            "Boards/Release roadmap.md",
            "---
kanban-plugin: board
title: Release Roadmap
status: In progress
tags:
  - board
  - roadmap
---

# Release Roadmap

Everything between feature freeze and the v1.0 release. Architecture notes live in [[System diagrams]] and typography craft in [[On digital typesetting]].

## Backlog

- [ ] #design Refine empty states for first-run folders
- [ ] #eng Offline upload queue with exponential backoff
- [ ] #research Compare long-note search latency at 10,000 files
- [ ] #docs Add keyboard cheat sheet to [[Welcome]]

## Next up

- [ ] #design Pricing and landing layout
  ![Layout wireframe](../Attachments/wireframe.png)
- [ ] #eng Unified undo across Source, Edit, Map, and Board
  - [x] Shared `TextEdit` splice history
  - [x] Preserve selection across mode switches
  - [ ] Verify conflict reload recovery
- [ ] #docs Publish sync wire contract
  | Stage | Audience | Goal |
  | --- | --- | --- |
  | Preview | Contributors | Wire review |
  | Release | Self-hosters | S3 / R2 setup |

## In progress

- [ ] #eng Live WYSIWYM Edit mode
  Renders inactive blocks through the real preview engine while keeping the active block editable in place.

  ```rust
  let merged = merge3(&base, &local, &remote)?;
  ```
  - [x] Block activation on click or arrow navigation
  - [x] Hanging Markdown markers
  - [x] Image companion preview
  - [ ] Nested list split edge cases
- [ ] #design Typeset reading layout
  > Typography exists to honor content. See [[On digital typesetting]].
- [ ] #docs Record fresh screenshots for every mode

## In review

- [ ] #eng Weekly activation metrics
  ![Activation chart](../Attachments/chart.png)
- [ ] #research Story Path export flow
  ```mermaid
  graph LR
    Cards --> Path --> Outline --> Prose
  ```
- [x] #design Contrast audit across all 14 built-in themes

## Done

- [x] #eng Infinite `.canvas` files with live note cards
- [x] #design Radial Dither and Amoeba board layouts
- [x] #eng Attachments Gallery with unlinked filter
- [x] #eng Local MCP server (stdio and HTTP)
"
            .into(),
        ),
        (
            "Boards/Radial sprint.md",
            "---
kanban-plugin: board
kanban-layout: amoeba
title: Radial Sprint
tags:
  - board
  - radial
---

# Radial Sprint

Concentric rings by priority, angular sectors by `#tag`. Press `L` to compare **Amoeba**, **Dither**, and **Columns** on the same Markdown file.

## Now

- [ ] #editor Table editing
- [ ] #canvas Story Paths
- [ ] #typeset Sidenotes
- [ ] #design Dark contrast

## Next

- [ ] #editor Smart quotes
- [ ] #canvas Snap guides
- [ ] #sync Chunked sync
- [ ] #typeset PDF export
- [ ] #design Sector keys

## Later

- [ ] #sync Folder rules
- [ ] #canvas Pen ink
- [ ] #editor Fold presets
- [ ] #design Omarchy UI

## Shipped

- [x] #editor WYSIWYM
- [x] #canvas Live cards
- [x] #typeset Tufte layout
- [x] #sync S3 crypto
- [x] #design 14 themes
"
            .into(),
        ),
        (
            "Journal/2026-12-21.md",
            "# Monday 21 December

#journal

Crisp winter morning. Spent an hour revising [[On slow software]] in Zen mode, then checked the margin balance on [[On digital typesetting]] in Typeset preview.

Laid out the release notes on `Canvases/Studio overview.canvas` with [[Release roadmap]] and [[Mind map studio]] open side by side.

- [x] Review [[System diagrams]] pipeline charts
- [ ] Finish the [[Radial sprint]] layout pass #todo
- [ ] Cut two paragraphs from [[On slow software]]
"
            .into(),
        ),
        (
            "Canvases/Studio overview.canvas",
            r#"{
 "version": 1,
 "nodes": [
  {"id":"t1","type":"text","x":120,"y":64,"width":960,"height":96,"props":{"fontSize":"xl","fontSizePx":52,"text":"Field Notes · Spatial Studio"}},
  {"id":"s1","type":"text","x":1140,"y":36,"width":360,"height":156,"props":{"color":"sand","sticky":true,"text":"Every card here is a live `.md` file on disk.\n\nDouble-click any card to step in and edit, or play the **Story Path** in order."}},
  {"id":"n1","type":"file","file":"Drafts/On digital typesetting.md","x":120,"y":240,"width":520,"height":560,"props":{"layout":"typeset","view":"preview"}},
  {"id":"n2","type":"file","file":"Docs/Mind map studio.md","x":750,"y":240,"width":620,"height":560,"props":{"view":"map"}},
  {"id":"n3","type":"file","file":"Boards/Release roadmap.md","x":1480,"y":240,"width":660,"height":560,"props":{"color":"sage","view":"board"}},
  {"id":"n4","type":"file","file":"Drafts/On slow software.md","x":430,"y":880,"width":540,"height":420,"props":{"view":"edit"}},
  {"id":"n5","type":"file","file":"Docs/System diagrams.md","x":1090,"y":880,"width":560,"height":420,"props":{"view":"preview"}}
 ],
 "edges": [
  {"id":"e1","from":"n1","to":"n2","label":"Structure","props":{"path":true}},
  {"id":"e2","from":"n2","to":"n3","label":"Plan","props":{"path":true}},
  {"id":"e3","from":"n4","to":"n1","label":"Craft","props":{}},
  {"id":"e4","from":"n2","to":"n5","label":"Architecture","props":{}}
 ]
}
"#
            .into(),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn welcome_names_the_default_keys() {
        let welcome = files().into_iter().find(|f| f.0 == "Welcome.md").unwrap().1;
        for id in [
            "app.mode-source",
            "app.mode-edit",
            "app.mode-preview",
            "app.mode-map",
            "writer.follow-link-click",
            "app.quick-switcher",
            "app.command-palette",
            "app.focus-mode",
        ] {
            let key = default_label(id);
            assert!(welcome.contains(&key), "{key:?} ({id}) missing from Welcome.md");
        }
    }

    #[test]
    fn sample_canvas_and_assets_are_valid() {
        let note_paths: HashSet<&str> = files().iter().map(|(p, _)| *p).collect();
        let asset_paths: HashSet<&str> = assets().iter().map(|(p, _)| *p).collect();

        for (rel, body) in files() {
            if rel.ends_with(".canvas") {
                let doc = tarn_core::canvas::parse(&body).expect("sample canvas must parse");
                assert!(!doc.nodes.is_empty(), "sample canvas must have nodes");
                for n in &doc.nodes {
                    if let Some(f) = &n.file {
                        assert!(
                            note_paths.contains(f.as_str()) || asset_paths.contains(f.as_str()),
                            "canvas node {} points to missing sample file {f:?}",
                            n.id
                        );
                    }
                }
            }
            for line in body.lines() {
                if let Some(idx) = line.find("Attachments/") {
                    let rest = &line[idx..];
                    let end = rest.find(|c: char| matches!(c, ')' | '"' | '\'' | ' ' | ']')).unwrap_or(rest.len());
                    let target = &rest[..end];
                    if target.contains('.') {
                        assert!(asset_paths.contains(target), "{rel} references missing sample asset {target:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn fresh_restore_path_never_collides_with_existing_folders() {
        let dir = std::env::temp_dir().join(format!("tarn-sample-restore-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(NAME)).unwrap();

        let p1 = fresh_restore_path(&dir);
        assert_eq!(p1, dir.join("Field Notes (sample)"));

        std::fs::create_dir_all(&p1).unwrap();
        let p2 = fresh_restore_path(&dir);
        assert_eq!(p2, dir.join("Field Notes (sample 2)"));

        std::fs::create_dir_all(&p2).unwrap();
        let p3 = fresh_restore_path(&dir);
        assert_eq!(p3, dir.join("Field Notes (sample 3)"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
