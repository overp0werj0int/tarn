"""Sample vault bootstrapper and overflowing-text stress augmenter for Tarn."""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
from dataclasses import dataclass, field
from pathlib import Path
from typing import Dict, List, Tuple

LONG_DIR = (
    "Extremely Long Nested Project Directory Name Designed To Stress "
    "Sidebar Truncation And Breadcrumb Layout"
)
LONG_NOTE_NAME = (
    "Ultra-Long Markdown Document Title That Exceeds Typical Sidebar Widths "
    "And Titlebar Breadcrumbs Without Breaking Chrome.md"
)
LONG_NOTE_REL = f"{LONG_DIR}/{LONG_NOTE_NAME}"
OVERFLOW_BOARD_REL = "Boards/Overflow board.md"
EMPTY_BOARD_REL = "Boards/Empty board.md"
LONG_COLUMN_BOARD_REL = "Boards/Long column.md"
OVERFLOW_MAP_REL = "Docs/Overflow map.md"
OVERFLOW_CANVAS_REL = "Canvases/Overflow studio.canvas"
CONFLICT_NOTE_REL = "Drafts/On slow software (conflict laptop).md"
UNLINKED_ATTACHMENT_REL = (
    "Attachments/extremely-long-unlinked-attachment-filename-"
    "for-overflow-gallery-verification-2026.png"
)


@dataclass
class VaultContext:
    """Paths and dynamic IDs discovered from the bootstrapped & augmented vault."""

    template_dir: Path
    board_cards: List[Tuple[str, str]] = field(default_factory=list)
    board_cols: List[Tuple[str, str]] = field(default_factory=list)
    map_lines: List[str] = field(default_factory=list)
    overflow_note_lines: List[str] = field(default_factory=list)
    typeset_note_lines: List[str] = field(default_factory=list)
    diagrams_note_lines: List[str] = field(default_factory=list)

    def resolve_placeholders(self, text: str) -> str:
        """Substitute `{card:...}`, `{col:...}`, `{mapline:...}`, `{rich:...}`, `{typeset:...}`, `{diag:...}`."""

        def _sub(match: re.Match[str]) -> str:
            kind = match.group(1)
            needle = match.group(2).replace("~", " ")
            if kind == "card":
                for cid, label in self.board_cards:
                    if needle in label:
                        return cid
                return "missing-card"
            if kind == "col":
                for cid, label in self.board_cols:
                    if needle in label:
                        return cid
                return "missing-col"
            if kind == "mapline":
                for idx, line in enumerate(self.map_lines, 1):
                    if needle in line:
                        return str(idx)
                return "missing-mapline"
            if kind == "rich":
                for idx, line in enumerate(self.overflow_note_lines):
                    if needle in line:
                        return str(idx)
                return "missing-rich"
            if kind == "typeset":
                # Switching from Typeset to Default removes the `preview-layout:` front-matter line.
                active_lines = [l for l in self.typeset_note_lines if not l.startswith("preview-layout:")]
                for idx, line in enumerate(active_lines):
                    if needle in line:
                        return str(idx)
                return "missing-typeset"
            if kind == "diag":
                for idx, line in enumerate(self.diagrams_note_lines):
                    if needle in line:
                        return str(idx)
                return "missing-diag"
            return match.group(0)

        return re.sub(r"\{(card|col|mapline|rich|typeset|diag):([^}]+)\}", _sub, text)


def _long_overflow_markdown() -> str:
    long_url = (
        "https://overflow.tarn-press.example.org/architecture/specifications/"
        "2026/typography-and-spatial-canvas-verification/"
        "unbroken-url-wrapping-regression-stress-endpoint"
        "?vault=field-notes&layout=typeset&overflow_check=extremely_verbose_query_parameter_value_0123456789abcdef"
    )
    return """---
title: Ultra-Long Markdown Document Title That Exceeds Typical Sidebar Widths And Titlebar Breadcrumbs Without Breaking Chrome
author: Tarn Automated Typography & Layout Overflow Verification Press (Editorial Engineering Division)
date: 2026-12-27
status: In active overflow stress review across all desktop surfaces
tags:
  - overflow-stress
  - typography
  - architecture
  - extremely-long-tag-identifier-for-badge-wrapping
summary: Comprehensive overflow verification document containing very long headings, unbroken URLs, wide 10-column tables, callouts, code blocks, Mermaid flowcharts, footnotes, and embedded attachments.
---

# Ultra-Long Markdown Document Heading That Deliberately Wraps Across Multiple Lines To Verify Heading Measure, Fold Gutters, And Breadcrumb Truncation

#overflow-stress #typography #architecture

In calm reading environments, extreme content should never break chrome boundaries, clip scrollbars, or push toolbars off-screen.[^1] This paragraph intentionally combines dense prose, an unbroken reference URI (__LONG_URL__), inline `supercalifragilistic_extremely_long_inline_code_identifier_that_must_wrap_cleanly_inside_the_column`, ==highlighted passages for visual rhythm inspection==, and live wikilinks to [[On digital typesetting]], [[Mind map studio]], and [[Release roadmap]].

## Extremely Long Secondary Heading Testing Section Folding, Outline Filtering, And Scroll Stability Across Source, Edit, And Preview Modes

Software that stays fast under ordinary notes must also stay composed when a user pastes a wide API trace, a ten-column comparison matrix, or a deeply nested checklist with verbose descriptions.[^2]

- [ ] Verify interactive WYSIWYM checkbox toggling on a very long overflowing task item that wraps onto two lines without shifting the checkbox off its optical baseline #overflow-stress
- [x] Confirm completed task strikethrough and contrast remain legible in pure 1-bit black-and-white Floyd-Steinberg dithered captures
- [ ] Audit paragraph focus dimming and find-and-replace highlight alignment across wrapped URLs and long code spans
  - [ ] Nested subtask verifying indentation geometry under overflowing parent task descriptions
  - [x] Nested completed subtask linked to [[On slow software]]

> [!NOTE]
> **Overflow Resilience Contract.** Every overlay, context menu, layout picker, and document container must remain inside the `1440x900` viewport while preserving readable text hierarchy, even when front-matter fields, folder names, and table columns exceed standard widths.

> [!WARNING]
> **Wide Unbroken Payloads.** Long tokens such as `TARN_OVERFLOW_STRESS_TOKEN_ABCDEFGHIJKLMNOPQRSTUVWXYZ_0123456789_CONTINUOUS_SEGMENT` must wrap cleanly inside prose blocks, callouts, and edit sheets instead of expanding the parent layout past the viewport edge.

## Wide Ten-Column Comparison Matrix For Horizontal Overflow & Expanded Table Modal Verification

| Subsystem Surface | Layout Mode | Chrome Anchor | Overflow Trigger | Minimum Measure | Maximum Measure | Scroll Axis | Keyboard Entry | Undo Semantics | Verification Status |
| --- | --- | --- | --- | ---: | ---: | --- | --- | --- | --- |
| Source Editor | Raw Markdown | `titlebar` + `toolbar` | Unbroken 140-char URL & wide lines | 48 ch | 96 ch | Vertical | `Ctrl+1` | Shared `TextEdit` | Verified under 1440x900 |
| Live WYSIWYM Edit | Inline Blocks | `wysiwym-active` | Long wrapped checklist & prose | 52 ch | 78 ch | Vertical | `Ctrl+2` | Shared `TextEdit` | Verified under 1440x900 |
| Preview Reader | Default & Typeset | `doc-col` + `fm-bar` | 10-col matrix + footnotes + diagrams | 60 ch | 66 ch + margin | Vertical + Table X | `Ctrl+3` / `L` | Sheet commit | Verified under 1440x900 |
| Mind Map Studio | Both / Right / Left / Down / Up | `map-canvas` + HUD | 4-level deep verbose headings | 180 px | 420 px | 2D Pan + Zoom | `Ctrl+4` / `L` | Branch splice | Verified under 1440x900 |
| Kanban Board | Columns / Dense / Strips / Lens | `board-canvas` | 35-card column + long tags | 260 px | 320 px | 2D + Col Y | `L` | Inline UndoRow | Verified under 1440x900 |
| Infinite Canvas | Spatial Viewport | `canvas-toolbar` + Minimap | Long sticky + live multi-view cards | 280 px | 960 px | 2D Pan + Zoom | `Enter` / `Esc` | Canvas history | Verified under 1440x900 |

## Embedded Wireframe Attachment & Caption Wrapping

![Overflowing layout wireframe caption designed to verify multi-line figure caption wrapping, balanced spacing, and full-screen lightbox framing inside Tarn Preview](../Attachments/wireframe.png)

## Wide Fenced Code Listing For Horizontal Code Scrolling

```rust
pub fn verify_overflow_viewport_bounds(surface: &str, rect: [f32; 4], viewport: (f32, f32), tolerance_px: f32) -> Result<(), String> {
    let [x, y, w, h] = rect;
    let within_x = x >= -tolerance_px && (x + w) <= (viewport.0 + tolerance_px);
    let within_y = y >= -tolerance_px && (y + h) <= (viewport.1 + tolerance_px);
    if !within_x || !within_y {
        return Err(format!("Surface '{surface}' clipped outside viewport {viewport:?}: rect={rect:?}"));
    }
    Ok(())
}
```

## Overflowing Mermaid Architecture Flowchart

```mermaid
flowchart LR
    V["Bootstrapped Sample Vault (Field Notes + Overflow Fixtures)"] --> P["Headless Rune ProbeWorker (1440x900 @1x)"]
    P --> F["Continuous 0.5s Frame Grid + Multi-Timestamp Element Trees"]
    F --> D["1-Bit Floyd-Steinberg B&W PNG Encoder"]
    F --> I["Movement, Focus, Viewport & Chrome Clipping Invariants"]
    D --> R["Manifest JSON + Gallery HTML + Size/Runtime Summary"]
    I --> R
```

## Extended Lower Section For Reliable Vertical Scroll Down & Scroll Up Invariants

Section paragraph one: scrolling down through an overflowing document should move `doc-col` upward by a substantial deterministic delta, and scrolling back up should reverse that movement cleanly without leaving the floating toolbar or titlebar clipped.

Section paragraph two: additional typographic measure check with inline quotation, `monospace_identifier_two`, and cross-references to [[System diagrams]] and [[Welcome]].

> The clearest test of a user interface is not how it looks with three short words, but how calmly it holds together when real documents push every edge of the screen.

Section paragraph three: verifying that bottom breathing room, footnotes, and backlinks in the outline pane stay aligned even after repeated scroll gestures, wide-mode toggles, and section fold/unfold cycles.

[^1]: First overflowing footnote verifying hover bloom card sizing, wrapping, and viewport clamping when triggered near the right or bottom edges of the reading column.
[^2]: Second overflowing footnote referencing [[On digital typesetting]] and [[System diagrams]] for end-of-document footnote list layout verification.
""".replace("__LONG_URL__", long_url)


def _overflow_board_markdown() -> str:
    return """---
kanban-plugin: board
title: Overflow Stress Roadmap Board With An Intentionally Long Title For Header Truncation Verification
status: Active Overflow Audit
tags:
  - board
  - overflow-stress
  - architecture
  - typography
---

# Overflow Stress Roadmap Board With An Intentionally Long Title

This overflowing preamble explains the release criteria across all four Kanban layouts (Columns, Dense, Strips, and Lens) and intentionally wraps onto multiple lines when unfolded so the preamble fold/unfold transition produces a clear visual and layout change. See [[System diagrams]] and [[On digital typesetting]].

## Backlog Queue With Extremely Verbose Column Heading For Rail & Header Truncation

- [ ] #architecture #overflow-stress Design deterministic three-way merge conflict resolution pipeline with full diagnostic telemetry and zero silent overwrites across offline laptops
- [ ] #design Audit ultra-long card titles, stacked tag pills, and hover action hit targets inside narrow columns and dense swimlane rows
- [ ] #typography Verify booktabs table alignment and Tufte sidenote collision handling when three footnotes appear in one paragraph
- [ ] #eng Benchmark 10,000-note full-text search index rebuild under constrained memory caps

## Next Up Implementation Priorities Across Desktop Surfaces

- [ ] #eng Realtime sync engine hardening with exponential backoff and subtask verification
  - [x] Verify deterministic chunked upload hashing
  - [x] Confirm conflict sibling creation preserves both revisions
  - [ ] Stress-test offline queue drain after 48 hours disconnected
- [ ] #design Pricing page and spatial canvas wireframe alignment
  ![Layout wireframe](../Attachments/wireframe.png)
- [ ] #docs Publish complete wire contract table and verification matrix
  | Stage | Audience | Deliverable | Gate |
  | --- | --- | --- | --- |
  | Alpha | Core team | Wire review | Automated probe |
  | Beta | Self-hosters | S3 / R2 setup guide | Zero regressions |

## In Progress Active Engineering & Visual Polish

- [ ] #eng Live WYSIWYM block activation with code fence and hanging marker alignment
  Keeps inactive blocks rendered through the preview engine while editing the active block live.

  ```rust
  let merged = merge3(&base_rev, &local_rev, &remote_rev)?;
  ```
  - [x] Click and arrow block transitions
  - [ ] Nested checklist split edge cases
- [ ] #typography Onboarding editorial quote and measure calibration
  > Good tools disappear behind thought: plain Markdown on disk, calm motion on screen.
- [ ] #architecture Beta survey diagram and flow review
  ```mermaid
  graph LR
    Capture --> Verify --> Report
  ```

## Blocked Waiting On External Validation

- [ ] #eng Cross-platform font fallback telemetry for missing system CJK families
- [ ] #design HiDPI cursor scaling verification on mixed-DPI multi-monitor setups

## Done Shipped & Verified Milestones

- [x] #eng Unified headless probe-worker pool with shared GPU pipeline cache
- [x] #design Contrast audit across all 14 built-in light and dark themes
- [x] #architecture Infinite canvas Story Path presentation HUD
"""


def _empty_board_markdown() -> str:
    return """---
kanban-plugin: board
title: Empty Overflow Board
---

# Empty Overflow Board
"""


def _long_column_board_markdown() -> str:
    lines = [
        "---",
        "kanban-plugin: board",
        "title: Long Column Scroll Stress Board",
        "---",
        "",
        "# Long Column Scroll Stress Board",
        "",
        "## Endless Queue Column With Thirty-Six Overflowing Task Cards",
        "",
    ]
    tags = ["#eng", "#design", "#typography", "#architecture", "#overflow-stress"]
    for i in range(1, 37):
        tag = tags[(i - 1) % len(tags)]
        done = "x" if i % 7 == 0 else " "
        lines.append(
            f"- [{done}] {tag} Card {i:02d}: Extremely verbose task description verifying smooth vertical column scrolling, selection tracking, and clipping boundaries"
        )
    lines.append("")
    lines.append("## Secondary Verification Column")
    lines.append("")
    lines.append("- [ ] #eng Confirm sibling column remains stationary while the long column scrolls")
    lines.append("")
    return "\n".join(lines)


def _overflow_map_markdown() -> str:
    return """---
title: Overflow Mind Map Stress Topology With Very Long Document Title
author: Tarn Spatial Studio
status: verification
tags:
  - mindmap
  - overflow-stress
markmap:
  layout: both
---

# Tarn Overflow Mind Map Root Node With Intentionally Verbose Title For Branch Geometry Verification

## Deeply Nested Architecture Branch Testing Multi-Level Horizontal & Vertical Expansion

- **Layer One: Storage & Plain Files**
  - Plain `.md` and `.canvas` files directly on disk with zero proprietary database lock-in
    - Atomic temporary-file rename semantics preventing partial writes during crashes
      - Deterministic three-way conflict sibling naming `(conflict laptop)`
- **Layer Two: Headless Verification Engine**
  - Shared GPU `probe-worker` executing continuous multi-step scripts on a 0.5s frame grid
  - Strict viewport & chrome clipping invariants across all 5 Mind Map layouts

## Rich Embedded Card Nodes Verifying Image, Code, Table, And Quote Rendering

### Wireframe Image Card With Long Heading

![Pricing wireframe](../Attachments/wireframe.png)

### Code Listing Card

```rust
pub fn clamp_zoom_factor(current: f32, factor: f32) -> f32 {
    (current * factor).clamp(0.1, 4.0)
}
```

### Compact Metrics Table Card

| Metric | Baseline | Stress Target |
| --- | ---: | ---: |
| Node wrap width | 240 px | 420 px |
| Fold animation | 120 ms | Instant headless |

### Editorial Quote Card

> A spatial outline should let you zoom out to see the whole argument and zoom in to edit a single sentence without switching apps.

## Interaction & Keyboard Flow Verification Branch

- [x] Navigate siblings and children with arrow keys and verify selection moves
- [x] Multi-select adjacent branches with `Shift+Down` for batch operations
- [ ] Isolate deep subtrees with `Ctrl+;` and return with `map-branch-back`

## Pre-Folded Overflow Reference Archive <!-- markmap: fold -->

- Hidden keyword `hidden-needle-overflow` placed inside a folded branch to verify Find expands/locates folded matches
- Secondary folded child with verbose description verifying `+N` fold pill count rendering
- Tertiary folded child referencing [[Release roadmap]] and [[On digital typesetting]]
"""


def _overflow_canvas_json() -> str:
    doc = {
        "version": 1,
        "nodes": [
            {
                "id": "ov_title",
                "type": "text",
                "x": 80,
                "y": 16,
                "width": 1120,
                "height": 160,
                "props": {
                    "fontSize": "xl",
                    "fontSizePx": 48,
                    "text": "Overflow Spatial Studio · Extremely Long Canvas Headline Stress Test",
                },
            },
            {
                "id": "ov_sticky",
                "type": "text",
                "x": 1240,
                "y": 16,
                "width": 440,
                "height": 236,
                "props": {
                    "color": "sand",
                    "sticky": True,
                    "text": (
                        "Overflow sticky note verification:\n\n"
                        "Every file card below renders a live Markdown view (Preview, Edit, Map, Board, Source) "
                        "connected by labeled Story Path arrows. Step in with Enter, return with Esc, and play the "
                        "Story Path with Ctrl+Shift+P."
                    ),
                },
            },
            {
                "id": "ov_preview",
                "type": "file",
                "file": LONG_NOTE_REL,
                "x": 80,
                "y": 280,
                "width": 560,
                "height": 540,
                "props": {"layout": "typeset", "view": "preview"},
            },
            {
                "id": "ov_map",
                "type": "file",
                "file": OVERFLOW_MAP_REL,
                "x": 720,
                "y": 280,
                "width": 600,
                "height": 540,
                "props": {"view": "map"},
            },
            {
                "id": "ov_board",
                "type": "file",
                "file": OVERFLOW_BOARD_REL,
                "x": 1400,
                "y": 280,
                "width": 640,
                "height": 540,
                "props": {"color": "sage", "view": "board"},
            },
            {
                "id": "ov_edit",
                "type": "file",
                "file": "Drafts/On slow software.md",
                "x": 260,
                "y": 840,
                "width": 540,
                "height": 420,
                "props": {"view": "edit"},
            },
            {
                "id": "ov_source",
                "type": "file",
                "file": "Docs/System diagrams.md",
                "x": 920,
                "y": 840,
                "width": 560,
                "height": 420,
                "props": {"view": "source"},
            },
        ],
        "edges": [
            {
                "id": "ov_e1",
                "from": "ov_preview",
                "to": "ov_map",
                "label": "1. Prose to Topology (Overflow Path Label)",
                "props": {"path": True},
            },
            {
                "id": "ov_e2",
                "from": "ov_map",
                "to": "ov_board",
                "label": "2. Topology to Execution Board",
                "props": {"path": True},
            },
            {
                "id": "ov_e3",
                "from": "ov_board",
                "to": "ov_edit",
                "label": "3. Execution to Live Draft",
                "props": {"path": True},
            },
            {
                "id": "ov_e4",
                "from": "ov_edit",
                "to": "ov_source",
                "label": "Architecture Reference",
                "props": {},
            },
        ],
    }
    return json.dumps(doc, indent=1) + "\n"


def bootstrap_sample_vault(binary: str, work_dir: Path, worker=None) -> VaultContext:
    """Boot the real Tarn binary once with an empty HOME so Tarn generates `Field Notes`,
    then augment a template copy with overflowing fixtures and discover dynamic board/map IDs."""
    boot_home = work_dir / "boot-home"
    boot_home.mkdir(parents=True, exist_ok=True)
    boot_script = work_dir / "boot-script.json"
    boot_tree = work_dir / "boot-tree.json"
    boot_script.write_text(json.dumps({"events": [{"t": 0.4, "type": "mark", "name": "boot"}]}), encoding="utf-8")

    argv = [
        "--script",
        str(boot_script),
        "--tree",
        str(boot_tree),
        "--at",
        "0.600",
        "--size",
        "1280x800",
        "--scale",
        "1",
    ]
    env_overrides = {
        "HOME": str(boot_home),
        "XDG_CONFIG_HOME": str(boot_home / ".config"),
        "XDG_DATA_HOME": str(boot_home / ".local" / "share"),
        "RUNE_PERF_WARN": "0",
    }

    if worker is not None:
        res = worker.run(argv, env_overrides, timeout=45.0)
    else:
        env = dict(os.environ, **env_overrides)
        env.pop("TARN_FOLDER", None)
        env.pop("TARN_NOTE", None)
        env.pop("TARN_STATE", None)
        res = subprocess.run([binary] + argv, env=env, capture_output=True, text=True, timeout=45.0)

    if res.returncode != 0:
        raise RuntimeError(f"Failed to bootstrap Field Notes sample vault: {res.stderr.strip()}")

    generated = boot_home / "Documents" / "Field Notes"
    if not generated.is_dir():
        alt = boot_home / ".local" / "share" / "tarn" / "Field Notes"
        if alt.is_dir():
            generated = alt
        else:
            raise RuntimeError(f"Tarn did not generate sample vault at {generated}")

    template_dir = work_dir / "template" / "Field Notes"
    if template_dir.exists():
        shutil.rmtree(template_dir)
    shutil.copytree(generated, template_dir)

    _augment_vault(template_dir)
    ctx = _discover_ids(binary, template_dir, work_dir, worker=worker)
    return ctx


def _augment_vault(vault_dir: Path) -> None:
    """Keep all original Field Notes files intact and add overflowing stress fixtures."""
    long_note_path = vault_dir / LONG_NOTE_REL
    long_note_path.parent.mkdir(parents=True, exist_ok=True)
    long_note_path.write_text(_long_overflow_markdown(), encoding="utf-8")

    (vault_dir / OVERFLOW_BOARD_REL).write_text(_overflow_board_markdown(), encoding="utf-8")
    (vault_dir / EMPTY_BOARD_REL).write_text(_empty_board_markdown(), encoding="utf-8")
    (vault_dir / LONG_COLUMN_BOARD_REL).write_text(_long_column_board_markdown(), encoding="utf-8")
    (vault_dir / OVERFLOW_MAP_REL).write_text(_overflow_map_markdown(), encoding="utf-8")
    (vault_dir / OVERFLOW_CANVAS_REL).write_text(_overflow_canvas_json(), encoding="utf-8")

    # Sync conflict sibling differing from Drafts/On slow software.md
    orig_slow = (vault_dir / "Drafts" / "On slow software.md").read_text(encoding="utf-8")
    conflict_text = (
        orig_slow.replace("2004", "2002 (revised on laptop)")
        .replace(
            "Under about 30 ms it feels like paper.",
            "Under about 16 ms (a single 60 Hz frame) it feels completely instantaneous even with overflowing documents.",
        )
        + "\n## Laptop conflict addendum\n\n"
        + "This extra section only exists on the conflict copy so the inline three-way conflict diff displays rich additions and modifications.\n"
    )
    (vault_dir / CONFLICT_NOTE_REL).write_text(conflict_text, encoding="utf-8")

    # Unlinked attachment PNG with overflowing filename
    src_wireframe = vault_dir / "Attachments" / "wireframe.png"
    dst_unlinked = vault_dir / UNLINKED_ATTACHMENT_REL
    if src_wireframe.is_file():
        shutil.copyfile(src_wireframe, dst_unlinked)


def _discover_ids(binary: str, template_dir: Path, work_dir: Path, worker=None) -> VaultContext:
    """Query Tarn once on `Boards/Overflow board.md` at wide viewport to read real card/column IDs."""
    disc_home = work_dir / "discover-home"
    disc_home.mkdir(parents=True, exist_ok=True)
    disc_vault = work_dir / "discover-vault"
    if disc_vault.exists():
        shutil.rmtree(disc_vault)
    shutil.copytree(template_dir, disc_vault)

    disc_script = work_dir / "discover-script.json"
    disc_tree = work_dir / "discover-tree.json"
    disc_state = work_dir / "discover-state.json"
    disc_script.write_text(json.dumps({"events": []}), encoding="utf-8")
    disc_state.write_text(
        json.dumps({"mode": "board", "left_open": False, "right_open": False}),
        encoding="utf-8",
    )

    argv = [
        "--script",
        str(disc_script),
        "--tree",
        str(disc_tree),
        "--at",
        "0.800",
        "--size",
        "2800x2000",
        "--scale",
        "1",
    ]
    env_overrides = {
        "HOME": str(disc_home),
        "XDG_CONFIG_HOME": str(disc_home / ".config"),
        "XDG_DATA_HOME": str(disc_home / ".local" / "share"),
        "TARN_FOLDER": str(disc_vault),
        "TARN_NOTE": OVERFLOW_BOARD_REL,
        "TARN_STATE": str(disc_state),
        "RUNE_PERF_WARN": "0",
    }

    if worker is not None:
        res = worker.run(argv, env_overrides, timeout=45.0)
    else:
        env = dict(os.environ, **env_overrides)
        res = subprocess.run([binary] + argv, env=env, capture_output=True, text=True, timeout=45.0)

    if res.returncode != 0:
        raise RuntimeError(f"Failed to discover board IDs: {res.stderr.strip()}")

    els = json.loads(disc_tree.read_text(encoding="utf-8")).get("elements", [])
    cards: List[Tuple[str, str]] = []
    cols: List[Tuple[str, str]] = []
    for prefix, bucket in (("board-card:", cards), ("board-head:", cols)):
        for el in els:
            key = el.get("key") or ""
            if not key.startswith(prefix):
                continue
            path_prefix = el.get("path", "") + "/"
            inside = " ".join(
                d["text"]
                for d in els
                if d.get("text") and (d.get("path") or "").startswith(path_prefix)
            )
            bucket.append((key[len(prefix) :], inside))

    return VaultContext(
        template_dir=template_dir,
        board_cards=cards,
        board_cols=cols,
        map_lines=(template_dir / OVERFLOW_MAP_REL).read_text(encoding="utf-8").splitlines(),
        overflow_note_lines=(template_dir / LONG_NOTE_REL).read_text(encoding="utf-8").splitlines(),
        typeset_note_lines=(template_dir / "Drafts" / "On digital typesetting.md")
        .read_text(encoding="utf-8")
        .splitlines(),
        diagrams_note_lines=(template_dir / "Docs" / "System diagrams.md")
        .read_text(encoding="utf-8")
        .splitlines(),
    )
