"""Bounded UI flow selection for fast agent verification loops.

Maps semantic UI areas (`--area`), explicit file paths (`--files`), or current
git changes (`--changed [REF]`) to the minimal matching subset of `FlowSpec`s.
"""

from __future__ import annotations

import re
import subprocess
from pathlib import Path
from typing import Dict, Iterable, List, Sequence, Tuple

from .flows import FlowSpec

# Semantic area aliases -> regex patterns matched against `FlowSpec.full_id`.
AREA_FLOW_PATTERNS: Dict[str, Tuple[str, ...]] = {
    "source": (r"^01-source/",),
    "edit": (r"^02-edit-wysiwym/",),
    "wysiwym": (r"^02-edit-wysiwym/",),
    "preview": (r"^03-preview-layouts/",),
    "typeset": (r"^03-preview-layouts/preview-rich-modals-typeset$",),
    "map": (r"^04-mindmap-layouts/",),
    "mindmap": (r"^04-mindmap-layouts/",),
    "board": (
        r"^05-board-columns-folds/",
        r"^06-board-interactions/",
        r"^07-board-all-layouts/",
    ),
    "board-columns": (r"^05-board-columns-folds/",),
    "board-swimlanes": (r"^05-board-columns-folds/board-columns-folds-filters$",),
    "board-composer": (r"^06-board-interactions/board-sheets-composers-menus-undo$",),
    "board-layouts": (r"^07-board-all-layouts/board-four-layouts-overflow$",),
    "canvas": (r"^08-canvas-studio/",),
    "sidebar": (r"^09-sidebar-outline-tabs/",),
    "outline": (r"^09-sidebar-outline-tabs/",),
    "tabs": (r"^09-sidebar-outline-tabs/sidebar-tree-menus-tabs-trash$",),
    "overlays": (r"^10-overlays-dialogs-lock/",),
    "dialogs": (r"^10-overlays-dialogs-lock/",),
    "lock": (r"^10-overlays-dialogs-lock/lock-note-lifecycle$",),
    "palette": (r"^10-overlays-dialogs-lock/palette-switcher-rename-help$",),
    "help": (r"^10-overlays-dialogs-lock/palette-switcher-rename-help$",),
    "settings": (r"^11-settings/",),
    "attachments": (r"^12-attachments/",),
    "gallery": (r"^13-zen-note-welcome-components-dark/component-gallery$",),
    "components": (r"^13-zen-note-welcome-components-dark/component-gallery$",),
    "welcome": (r"^13-zen-note-welcome-components-dark/welcome-screen$",),
    "zen": (r"^13-zen-note-welcome-components-dark/zen-across-modes$",),
    "dark": (r"^13-zen-note-welcome-components-dark/dark-theme-pass$",),
    "chrome": (
        r"^01-source/source-overflow-editing$",
        r"^09-sidebar-outline-tabs/sidebar-tree-menus-tabs-trash$",
        r"^13-zen-note-welcome-components-dark/zen-across-modes$",
    ),
}

# Ordered path-prefix rules mapping repo-relative files -> affected area names.
# More specific paths appear first.
FILE_AREA_RULES: Tuple[Tuple[str, Tuple[str, ...]], ...] = (
    ("desktop/src/ui/board/swimlanes.rs", ("board-swimlanes",)),
    ("desktop/src/ui/board/column.rs", ("board-columns", "board-composer")),
    ("desktop/src/ui/board/header.rs", ("board-columns", "board-composer")),
    ("desktop/src/ui/board/lens.rs", ("board-layouts",)),
    ("desktop/src/ui/board/dense.rs", ("board-layouts",)),
    ("desktop/src/ui/board/strips.rs", ("board-layouts", "board-composer")),
    ("desktop/src/ui/board/", ("board",)),
    ("desktop/src/board", ("board",)),
    ("desktop/src/ui/canvas", ("canvas",)),
    ("desktop/src/canvas", ("canvas",)),
    ("desktop/src/ui/map", ("map",)),
    ("desktop/src/map", ("map",)),
    ("desktop/src/ui/preview", ("preview", "canvas")),
    ("desktop/src/ui/editor.rs", ("source", "edit", "board-composer")),
    ("desktop/src/writer", ("source", "edit", "board-composer")),
    ("desktop/src/ui/reader.rs", ("source", "preview", "map")),
    ("desktop/src/reader.rs", ("source", "preview", "map")),
    ("desktop/src/ui/sidebar", ("sidebar",)),
    ("desktop/src/ui/outline.rs", ("sidebar",)),
    ("desktop/src/ui/settings.rs", ("settings",)),
    ("desktop/src/ui/attachments.rs", ("attachments",)),
    ("desktop/src/ui/gallery.rs", ("gallery",)),
    ("desktop/src/ui/welcome.rs", ("welcome",)),
    ("desktop/src/ui/lock.rs", ("lock",)),
    ("desktop/src/ui/palette.rs", ("palette",)),
    ("desktop/src/ui/sheet.rs", ("preview", "board-composer", "overlays")),
    ("desktop/src/layer.rs", ("map", "overlays", "sidebar")),
    ("desktop/src/ui/titlebar.rs", ("chrome",)),
    ("desktop/src/ui/layouts.rs", ("preview", "map", "board-layouts")),
    ("desktop/src/ui/components/", ("gallery", "chrome")),
    ("desktop/src/ui/tokens.rs", ("gallery", "chrome")),
    ("desktop/src/ui/styles.rs", ("gallery", "chrome")),
    ("desktop/src/ui/mod.rs", ("chrome", "board-composer")),
    ("desktop/src/theme.rs", ("dark", "gallery")),
    ("desktop/src/roles.rs", ("dark", "gallery")),
)


def parse_csv_args(values: Optional[Sequence[str]]) -> List[str]:
    out: List[str] = []
    if not values:
        return out
    for raw in values:
        for part in raw.split(","):
            s = part.strip()
            if s:
                out.append(s)
    return out


def git_changed_files(repo_root: Path, ref: str = "HEAD") -> List[str]:
    """Return repo-relative paths changed vs `ref` plus staged, unstaged, and untracked files."""
    files: List[str] = []
    seen = set()

    def _add(lines: Iterable[str]) -> None:
        for line in lines:
            p = line.strip()
            if p and p not in seen:
                seen.add(p)
                files.append(p)

    # Committed + working-tree diff against ref (e.g. HEAD or origin/main)
    res = subprocess.run(
        ["git", "diff", "--name-only", ref],
        cwd=str(repo_root),
        capture_output=True,
        text=True,
        check=False,
    )
    if res.returncode == 0:
        _add(res.stdout.splitlines())

    # Untracked files
    res_u = subprocess.run(
        ["git", "ls-files", "--others", "--exclude-standard"],
        cwd=str(repo_root),
        capture_output=True,
        text=True,
        check=False,
    )
    if res_u.returncode == 0:
        _add(res_u.stdout.splitlines())

    return files


def areas_for_files(files: Sequence[str]) -> Tuple[List[str], List[str]]:
    """Map repo-relative file paths to deduplicated area names and list unmatched UI files."""
    areas: List[str] = []
    seen = set()
    unmatched_ui: List[str] = []

    for raw in files:
        norm = raw.replace("\\", "/").lstrip("./")
        matched = False
        for prefix, mapped_areas in FILE_AREA_RULES:
            if norm == prefix or norm.startswith(prefix):
                matched = True
                for a in mapped_areas:
                    if a not in seen:
                        seen.add(a)
                        areas.append(a)
                break
        if not matched and norm.startswith("desktop/src/ui/"):
            unmatched_ui.append(norm)

    if unmatched_ui and not areas:
        for a in ("chrome", "gallery"):
            if a not in seen:
                seen.add(a)
                areas.append(a)
    return areas, unmatched_ui


def select_flows_for_areas(flows: Sequence[FlowSpec], areas: Sequence[str]) -> List[FlowSpec]:
    unknown = [a for a in areas if a not in AREA_FLOW_PATTERNS]
    if unknown:
        valid = ", ".join(sorted(AREA_FLOW_PATTERNS))
        raise ValueError(f"Unknown --area value(s): {', '.join(unknown)}. Valid areas: {valid}")
    patterns: List[str] = []
    for a in areas:
        patterns.extend(AREA_FLOW_PATTERNS[a])
    rx = [re.compile(p) for p in patterns]
    return [fl for fl in flows if any(r.search(fl.full_id) for r in rx)]


def format_area_table(flows: Sequence[FlowSpec]) -> str:
    lines: List[str] = []
    for area in sorted(AREA_FLOW_PATTERNS):
        matched = select_flows_for_areas(flows, [area])
        steps = sum(len(fl.steps) for fl in matched)
        ids = ", ".join(fl.id for fl in matched)
        lines.append(f"  {area:<16} {len(matched):>2} flows ({steps:>3} steps)  {ids}")
    return "\n".join(lines)
