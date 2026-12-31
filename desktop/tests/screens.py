#!/usr/bin/env python3
"""Screenshot every screen variant of Tarn on a busy demo folder, headless.

    tests/screens.py [--out DIR] [--only REGEX] [--list] [--bin PATH] [--scale N] [--no-sheets]

Run it from `desktop/` after `./dev app`. It replays each variant with `probe.py` on a copy of
`tests/fixtures/screens/Lumen Launch` and writes:

    DIR/<group>/<id>.png   one screenshot per variant
    DIR/manifest.json      id, group, title, file and result of every variant
    DIR/index.html         all of them on one page, by group
    DIR/sheets/*.png       contact sheets, nine to a page (needs Pillow)

DIR defaults to target/screens. Each variant names the element keys that must be drawn (or,
with `!key`, must not be), so a click that missed is reported as FAIL instead of passing off the
screen before it. A variant that only scrolls, folds or zooms can only name the view it is in,
so look at its picture. The exit code is 1 if any variant failed. The whole set takes a few
minutes on the app build. The 13-omarchy group reads the themes in /usr/share/omarchy/themes and
fails on a machine without them. Native file dialogs are not drawn headless, so they are not here.

To add a variant, add a `shot(...)` line below. In events, `{card:TEXT}` and `{col:TEXT}`
become the id of the board card or column whose text holds TEXT, and `{line:TEXT}` becomes the
number of the first line of Board.md that holds TEXT (counted from 1, as map nodes are keyed),
and `{rich:TEXT}` the line of Notes/Metrics.md (from 0, as preview blocks are keyed). Use `~`
for a space inside them. When a variant fails, `--only ID --keys` prints what it did draw.
"""
import argparse
import html
import json
import os
import re
import shutil
import sys
import tempfile

sys.dont_write_bytecode = True  # no __pycache__ beside the tests
import probe  # noqa: E402

DESKTOP = probe.DESKTOP
DEMO = os.path.join(DESKTOP, "tests", "fixtures", "screens", "Lumen Launch")
LONG = os.path.join(DESKTOP, "tests", "fixtures", "screens", "Long.md")
OMARCHY_THEMES = "/usr/share/omarchy/themes"
SIZE = "1440x900"
LIGHT = ["paper", "white", "solarized-light", "gruvbox-light", "catppuccin-latte", "rose-pine-dawn"]
DARK = ["ink", "black", "nord", "gruvbox-dark", "catppuccin-mocha", "tokyo-night", "rose-pine", "solarized-dark"]
CONFLICT = "Board (conflict laptop).md"

SHOTS = []


def shot(group, id, title, events="hover:900,860@0.3", expect="", mode="board", settings=None,
         left=True, right=False, open="Board.md", size=SIZE, scene=None, at=None, folder="plain",
         omarchy=None, scale=None):
    SHOTS.append(dict(group=group, id=id, title=title, events=events, expect=expect.split(), mode=mode,
                      settings=settings or {}, left=left, right=right, open=open, size=size,
                      scene=scene, at=at, folder=folder, omarchy=omarchy, scale=scale))


def theme(name):
    side = "light" if name in LIGHT else "dark"
    return {"theme": side, side + "_theme": name}


# ---- Board ----
g = "01-board"
shot(g, "board", "Board, sidebar open", expect="board-canvas sidebar")
shot(g, "board-outline", "Board with the outline docked", expect="board-canvas bl-0", right=True)
shot(g, "board-bare", "Board with no side panels", expect="board-canvas !sidebar", left=False)
shot(g, "board-preamble", "Board header preamble unfolded", "tap:board-title-fold@0.3", "board-title-body", at=1.4)
shot(g, "board-column-selected", "A column header selected", "key:Up@0.3", "board-selection")
shot(g, "board-column-menu", "Column header context menu", "rtap:board-head:{col:Next~up}@0.3", "board-col-menu")
shot(g, "board-subtasks", "Subtasks unfolded as a checklist in a card", "tap:board-fold:{card:Realtime~sync}@0.3", "board-subs:{card:Realtime~sync}", at=1.6)
shot(g, "board-column-folded", "A column folded to a rail in its place", "key:End@0.3 key:[@0.6", "board-folded-col:{col:Done} !board-folded-dock", at=1.8)
shot(g, "board-columns-folded", "Three columns folded to rails", "key:Home@0.3 key:[@0.5 key:End@0.8 key:[@1.0 key:Left@1.3 key:[@1.5",
     "board-folded-col:{col:Backlog} board-folded-col:{col:Blocked} board-folded-col:{col:Done}", at=2.4)
shot(g, "board-lanes-column-folded", "Swimlanes with two columns folded to rails",
     "key:End@0.3 key:[@0.6 key:Left@0.9 key:[@1.1 tap:board-swimlanes@1.5 hover:1420,880@1.9",
     "board-lanes-scroll board-folded-col:{col:Blocked} board-folded-col:{col:Done}", at=2.6)
shot(g, "board-hide-done", "Done tasks hidden", "tap:board-filter-done@0.3 hover:900,860@0.9", "board-filter-done", at=1.6)
shot(g, "board-swimlanes", "Swimlanes by tag", "tap:board-swimlanes@0.3 hover:1420,880@1.0", "board-lanes-scroll", at=1.8)
shot(g, "board-lane-folded", "One swimlane folded", "tap:board-swimlanes@0.3 tap:board-lane-fold:tag:design@1.0 hover:1420,880@1.6", "board-lanes-scroll", at=2.4)
shot(g, "board-tags-menu", "Tags menu", "tap:board-tags-btn@0.3", "board-tags-menu")
shot(g, "board-tag-filtered", "One tag switched off", "tap:board-tags-btn@0.3 tap:board-tag-toggle:design@0.6 key:Escape@0.9", "board-canvas !board-tags-menu", at=1.8)
shot(g, "board-multi-select", "Several cards selected", "key:Down+shift@0.3 key:Down+shift@0.5", "board-multi-bar")
shot(g, "board-card-sheet", "Card in a mini window, preview", "type:_@0.3", "card-sheet", at=1.4)
shot(g, "board-card-sheet-rich", "Card with code and subtasks in a mini window", "tap:board-card:{card:Realtime~sync}@0.3 type:_@0.7", "card-sheet", at=1.8)
shot(g, "board-card-edit", "Card in a mini window, edit", "key:e@0.3", "card-sheet-editor", at=1.2)
shot(g, "board-column-sheet", "A whole column in a mini window", "key:Up@0.3 type:_@0.6", "card-sheet", at=1.6)
shot(g, "board-new-card", "New task composer in its column", "key:c@0.3 type:Vendor_sign-off_for_push_notifications@0.6", "board-composer !card-sheet", at=2.4)
shot(g, "board-new-card-tag", "Tag completion in the new task composer", "key:c@0.3 type:Legal_review_#des@0.6", "board-composer ac-pop !card-sheet", at=1.8)
shot(g, "board-autocomplete", "Link completion in the card editor", "key:e@0.3 key:End+cmd@0.8 type:_[[Ro@1.1", "ac-pop", at=2.2)
shot(g, "board-add-column", "Adding a column", "tap:board-add-column@0.3 type:QA@0.8", "board-new-col", at=1.8)
shot(g, "board-card-menu", "Card context menu", "rtap:board-card:{card:Pricing~page}@0.3", "menu-board-open")
shot(g, "board-card-menu-move", "Card menu with its Move to submenu", "rtap:board-card:{card:Pricing~page}@0.3 tap:menu-board-move@0.7", "menu-board-move-sub")
shot(g, "board-move-picker", "Move a card to a column", "key:M+shift@0.3", "board-move-menu")
shot(g, "board-tag-picker", "Tag picker", "key:t@0.3", "tag-picker")
shot(g, "board-find", "Find on the board", "key:f+cmd@0.3 type:the@0.6", "find-bar", at=1.6)
shot(g, "board-delete-toast", "Deleted card, with inline Undo", "key:Delete@0.3", "board-undo-row", at=1.1)
shot(g, "board-copy-toast", "Copied toast", "key:c+cmd@0.3", "toast-row", at=1.0)
shot(g, "board-drag-card", "Dragging a card", "drag:board-card:{card:Pricing~page}>420,120,1.5@0.4", "board-slot", at=1.5)
shot(g, "board-drag-column", "Dragging a column", "drag:board-head:{col:Next~up}>360,20,1.5@0.4", "board-col-slot", at=1.5)
shot(g, "board-drag-stack", "Dragging several cards", "key:Down+shift@0.3 drag:board-card:{card:Offline~queue}>420,80,1.5@0.6", "board-drag-stack-badge", at=1.7)
shot(g, "board-zen", "Zen mode on the board", "key:.+cmd@0.3", "focus-hint !sidebar", at=1.2)
shot(g, "board-zen-pill", "Zen mode tool pill", "key:.+cmd@0.3 hover:720,16@0.9", "zen-actions", at=1.9)
shot(g, "board-zen-edge", "Zen mode left edge panel", "key:.+cmd@0.3 hover:4,200@0.9", "zen-tabs-card", at=1.8)
shot(g, "board-empty", "Empty board", expect="board-empty board-empty-add", open="Empty.md")
shot(g, "board-help", "Shortcuts sheet", "key:F1@0.3", "help-card", at=1.2)
shot(g, "board-narrow", "Board in a narrow window", expect="board-canvas !sidebar", size="640x820")
shot(g, "board-card-menu-subtasks", "Card menu of a card with subtasks", "rtap:board-card:{card:Realtime~sync}@0.3", "menu-board-open")
shot(g, "board-find-none", "Find with no match", "key:f+cmd@0.3 type:zzzz@0.6", "find-bar", at=1.6)
shot(g, "board-sheet-editor-menu", "Context menu inside the card editor", "key:e@0.3 rtap:sheet-editor@1.0", "card-sheet-editor edit-menu", at=1.8)

for name, card in (("table", "Launch~email"), ("diagram", "Beta~survey"), ("image", "Activation~funnel"), ("quote", "Onboarding~in")):
    shot(g, "board-card-sheet-" + name, "Mini window of a card holding only a " + name,
         "tap:board-card:{card:%s}@0.3 type:_@0.7" % card, "card-sheet", at=2.0)
shot(g, "board-long-column", "A column longer than the window", expect="board-canvas", open="Long.md", folder="long")
shot(g, "board-long-column-scrolled", "A long column scrolled down", "scroll:-900,420,500@0.3", "board-canvas", open="Long.md", folder="long", at=1.4)
shot(g, "board-tag-solo", "One tag soloed from a card", "tap:board-card-tag:{card:Pricing~page}:0@0.3 hover:900,860@0.9", "board-canvas", at=1.8)
shot(g, "board-tag-drag", "Reordering tags in the Tags menu", "tap:board-tags-btn@0.3 drag:board-tag-grip:design>0,60,1.5@0.8", "board-tag-slot", at=1.8)
shot(g, "board-delete-column", "Delete removes a selected column with an Undo notice", "key:Up@0.3 key:Delete@0.7", "toast-row", at=1.3)
shot(g, "board-narrow-find", "Find in a narrow window", "key:f+cmd@0.3 type:the@0.6", "find-bar", size="640x820", at=1.6)

shot("05-note-mode", "no-note-open", "A folder with no note open", expect="sidebar !board-canvas !editor !doc-col", mode="source", open=None)

# ---- Map ----
g = "02-map"
shot(g, "map", "Mind map, default layout", mode="map", expect="map-canvas map-node:{line:#~Lumen}", at=1.6)
shot(g, "map-fit", "Whole map fitted to the window", "tap:zoom-fit@0.8 hover:900,860@1.4", "map-canvas", mode="map", at=2.4)
shot(g, "map-layout-picker", "Layout picker", "key:L@0.8", "layouts", mode="map", at=1.8)
for digit, name in (("2", "right"), ("3", "left"), ("4", "down"), ("5", "up")):
    fit = " tap:zoom-fit@2.8" if name in ("right", "left") else ""
    shot(g, "map-layout-" + name, "Layout: " + name, "key:L@0.8 key:%s@1.4%s" % (digit, fit), "map-canvas !layouts", mode="map", at=4.4)
shot(g, "map-outline", "Map with the outline docked", mode="map", expect="map-canvas outline-heads", right=True, at=1.6)
shot(g, "map-node-menu", "Node context menu", "tap:map-node:{line:##~Backlog}@0.8 key:F10+shift@1.2", "node-menu", mode="map", at=2.0)
shot(g, "map-move-picker", "Move a node under a heading", "tap:map-node:{line:##~Backlog}@0.8 key:M+shift@1.2", "map-move-menu", mode="map", at=2.0)
shot(g, "map-rename", "Renaming a node", "tap:map-node:{line:##~Backlog}@0.8 key:F2@1.2", "map-inline-edit", mode="map", at=2.0)
shot(g, "map-add-child", "Adding a child node", "tap:map-node:{line:##~Backlog}@0.8 key:Tab@1.4 type:New_idea@2.4", "map-inline-edit", mode="map", at=3.4)
shot(g, "map-find", "Find on the map", "key:f+cmd@0.8 type:sync@1.2", "find-bar", mode="map", at=2.4)
shot(g, "map-zoomed-out", "Zoomed out", "key:-@0.8 key:-@1.0 key:-@1.2 key:-@1.4 key:-@1.6", "map-canvas", mode="map", at=2.2)
shot(g, "map-folded", "Branches folded", "key:{@0.8", "map-canvas", mode="map", at=2.2)
shot(g, "map-multi-select", "Several nodes selected", "tap:map-node:{line:##~Backlog}@0.8 key:Down+shift@1.2", "map-multi-bar", mode="map", at=2.0)
shot(g, "map-node-sheet", "Node in a mini window", "tap:map-node:{line:##~Backlog}@0.8 type:_@1.2", "card-sheet", mode="map", at=2.2)
shot(g, "map-branch-sheet", "Edit Sheet on a branch", "tap:map-node:{line:##~Backlog}@0.8 key:E+shift@1.2", "sheet-card", mode="map", at=2.2)
shot(g, "map-properties", "Front-matter properties sheet", "tap:map-props@0.8", "sheet-card", mode="map", at=2.0)
shot(g, "map-drag", "Dragging a node", "drag:map-node:{line:##~Next~up}>40,160,1.5@0.8", "map-ghost", mode="map", at=1.9)
shot(g, "map-zen", "Zen mode on the map", "key:.+cmd@0.8", "focus-hint !sidebar", mode="map", at=1.8)
shot(g, "map-zen-pill", "Zen tool pill on the map", "key:.+cmd@0.8 hover:720,16@1.4", "zen-actions", mode="map", at=2.4)

METRICS = "Notes/Metrics.md"
shot(g, "map-rich", "Map of a note with an image, table, diagram and code", "tap:zoom-fit@0.8", "map-canvas", mode="map", open=METRICS, at=2.6)
shot(g, "map-image-lightbox", "Image lightbox from a map card", "tap:zoom-fit@0.8 rtap:map-card:5@1.8 tap:menu-map-expand@2.2", "lightbox-pic", mode="map", open=METRICS, at=3.2)

# ---- Preview ----
g = "03-preview"
shot(g, "preview", "Preview", mode="preview", expect="doc-col")
shot(g, "preview-outline", "Preview with outline and backlinks", mode="preview", expect="doc-col bl-0", right=True)
shot(g, "preview-wide", "Preview, full width", "key:w@0.3", "doc-col", mode="preview", at=1.2)
shot(g, "preview-scrolled", "Preview scrolled into the lists", "scroll:-900,720,450@0.3", "doc-col", mode="preview", at=1.4)
shot(g, "preview-scrolled-far", "Preview further down: tables, code, diagrams", "scroll:-2000,720,450@0.3", "doc-col", mode="preview", at=1.4)
shot(g, "preview-properties", "Front matter opened", "tap:fm-toggle@0.3", "fm-add", mode="preview", at=1.2)
shot(g, "preview-block-menu", "Block context menu", "rtap:720,330@0.3", "menu-* doc-col", mode="preview")
shot(g, "preview-block-edit", "Block editor sheet", "hover:720,330@0.3 key:e@0.6", "sheet-*", mode="preview", at=1.6)
shot(g, "preview-section-sheet", "Section Edit Sheet", "hover:720,330@0.3 key:E+shift@0.6", "sheet-card", mode="preview", at=1.6)
shot(g, "preview-find", "Find in preview", "key:f+cmd@0.3 type:the@0.6", "find-bar", mode="preview", at=1.6)
shot(g, "preview-zen", "Zen preview", "key:z@0.3", "focus-hint !sidebar", mode="preview", at=1.3)
shot(g, "preview-zen-selection", "Selection bar in zen preview", "key:z@0.3 drag:560,330>140,0,0.2@0.9", "sel-bar-copy-md", mode="preview", at=1.8)
shot(g, "preview-rich", "Image, table, diagram and callout", mode="preview", expect="doc-col", open=METRICS, right=True, at=2.0)
shot(g, "preview-rich-scrolled", "Callout, quote, code and definitions", "scroll:-1400,720,450@0.6", "doc-col", mode="preview", open=METRICS, at=2.0)
shot(g, "preview-table-menu", "Table copy formats", "rtap:table-frame:{rich:|~Measure}@0.8 hover:menu-table-copy@1.2", "menu-table-copy-md", mode="preview", open=METRICS, at=2.0)
shot(g, "preview-table-modal", "Expanded table", "rtap:table-frame:{rich:|~Measure}@0.8 tap:menu-table-expand@1.2", "table-modal-card", mode="preview", open=METRICS, at=2.2)
shot(g, "preview-diagram-modal", "Expanded diagram", "rtap:mermaid-card:{rich:```mermaid}@0.8 tap:menu-mermaid-expand@1.2", "mermaid-modal-card", mode="preview", open=METRICS, at=2.2)
shot(g, "preview-footnote-bloom", "Footnote popover", "hover:anchor:fn-1@0.6", "bloom-card", mode="preview", open=METRICS, at=1.8)
shot(g, "preview-image-lightbox", "Image lightbox from preview", "tap:page-img:{rich:![Activation}@0.8", "lightbox-*", mode="preview", open=METRICS, at=2.0)
shot(g, "preview-narrow", "Preview in a narrow window", mode="preview", expect="doc-col !sidebar", size="640x820")

# ---- Source ----
g = "04-source"
shot(g, "source", "Source editor with the formatting toolbar", "tap:editor@0.3", "editor", mode="source", at=1.2)
shot(g, "source-outline", "Source with the outline", "tap:editor@0.3", "editor outline-heads", mode="source", right=True, at=1.2)
shot(g, "source-find-replace", "Find and replace", "key:h+cmd@0.3 type:launch@0.6", "replace-input", mode="source", at=1.6)
shot(g, "source-menu", "Editor context menu", "tap:editor@0.3 key:F10+shift@0.6", "edit-menu", mode="source", at=1.4)
shot(g, "source-paragraph-focus", "Paragraph focus", "tap:editor@0.3 key:d+cmd+shift@0.6", "editor", mode="source", at=1.4)
shot(g, "source-autocomplete", "Wikilink completion", "tap:editor@0.3 key:End+cmd@0.6 type:_[[Ro@0.9", "ac-pop", mode="source", at=2.0)
shot(g, "source-zen", "Zen editor", "key:.+cmd@0.3", "focus-hint !sidebar", mode="source", at=1.3)
shot(g, "source-zen-selection", "Selection bar in zen editor", "key:.+cmd@0.2 key:End+cmd@0.5 key:Left@0.6 key:Left@0.7 key:Left+shift@0.8 key:Left+shift@0.9 key:Left+shift@1.0 key:Left+shift@1.1 key:Left+shift@1.2", "sel-bar-bold", mode="source", at=2.0)

shot(g, "source-typewriter", "Typewriter scrolling", "tap:editor@0.3 key:End+cmd@0.6", "editor", mode="source", settings={"typewriter_scroll": True}, at=1.8)
shot(g, "source-zen-quiet", "Zen editor with its chrome faded while typing", "key:.+cmd@0.2 tap:editor@0.6 type:hello_world@0.9", "!sidebar", mode="source", at=2.2)

# ---- Note mode ----
g = "05-note-mode"
for m in ("board", "map", "preview", "source"):
    shot(g, "note-" + m, "Note mode: " + m, mode=m, scene="note", expect="sidebar", at=1.6)

# ---- Attachments ----
g = "06-attachments"
GALLERY = "tap:dir:Attachments@0.4"
shot(g, "attachments", "Attachments gallery", GALLERY, "att-gallery", at=1.8)
shot(g, "attachments-filter", "Filter menu", GALLERY + " tap:att-filter-btn@1.4", "att-filter-menu", at=2.2)
shot(g, "attachments-sort", "Sort menu", GALLERY + " tap:att-sort-btn@1.4", "att-sort-menu", at=2.2)
shot(g, "attachments-tile-menu", "Tile context menu", GALLERY + " rtap:att-tile:Attachments|chart.png@1.4", "menu-att-open", at=2.2)
shot(g, "attachments-unlinked", "Unlinked files", GALLERY + " tap:att-filter-btn@1.4 tap:att-filter-unlinked@1.8", "att-unlinked-bar", at=2.8)
shot(g, "attachments-lightbox", "Image lightbox", GALLERY + " key:Right@1.4 type:_@1.8", "lightbox-*", at=2.8)
shot(g, "attachments-find", "Find in the gallery", GALLERY + " key:f+cmd@1.4 type:cha@1.8", "att-gallery find-*", at=2.8)
shot(g, "attachments-help", "Attachments shortcuts", GALLERY + " key:F1@1.4", "help-card", at=2.4)
shot(g, "attachments-zen", "Zen gallery", GALLERY + " key:.+cmd@1.4", "att-gallery !sidebar", at=2.6)

# ---- Palette, search, dialogs ----
g = "07-overlays"
shot(g, "palette", "Command palette", "key:k+cmd@0.3", "pal-layer", at=1.2)
shot(g, "palette-commands", "Palette, commands scope", "key:k+cmd@0.3 key:Tab@0.7 key:Tab@0.9", "pal-layer", at=1.7)
shot(g, "palette-results", "Palette with results", "key:k+cmd@0.3 type:launch@0.7", "pal-items", at=1.9)
shot(g, "quick-switcher", "Quick switcher", "key:o+cmd+shift@0.3", "pal-layer", at=1.2)
shot(g, "move-to-folder", "Move to folder picker", "key:k+cmd@0.3 type:Move_to_folder@0.7 key:Enter@1.5", "pal-layer pal-items", at=2.4)
shot(g, "search", "Search every note", "key:f+cmd+shift@0.3 type:launch@0.8", "search results", at=1.9)
shot(g, "tags", "Tags in the sidebar", "tap:side-search-btn@0.3 type:#@0.6", "sec-tags", at=1.2)
shot(g, "help-search", "Shortcuts sheet filtered", "key:F1@0.3 type:tab@0.9", "help-card", at=2.0)
shot(g, "trash", "Trash special folder view", "tap:dir:.trash@0.3", "trash-gallery", at=1.2)
shot(g, "lock-set", "Set a note password", "key:l+cmd+alt@0.3", "lock-dialog", at=1.2)
shot(g, "lock-panel", "A locked note", "key:l+cmd+alt@0.3 tap:lock-pass@0.9 type:hunter22@1.2 tap:lock-repeat@1.8 type:hunter22@2.2 key:Enter@2.9 key:l+cmd+alt@7.0", "lock-panel", at=8.5)
shot(g, "rename-note", "Renaming a note", "key:k+cmd@0.3 type:Rename_note@0.7 key:Enter@1.5", "rename-box", at=2.4)
shot(g, "conflict-banner", "Sync conflict banner", expect="conflict-banner", mode="preview", open=CONFLICT, folder="conflict")
shot(g, "conflict-diff", "Sync conflict diff", "tap:conflict-diff@0.4", "conflict-diff-view", mode="preview", open=CONFLICT, folder="conflict", at=1.5)
shot(g, "palette-no-results", "Palette with no match", "key:k+cmd@0.3 type:zzzz@0.7", "pal-layer", at=1.9)
shot(g, "search-no-results", "Search with no match", "key:f+cmd+shift@0.3 type:zzzz@0.8", "search", at=1.9)
LOCKED = "key:l+cmd+alt@0.3 tap:lock-pass@0.9 type:hunter22@1.2 tap:lock-repeat@1.8 type:hunter22@2.2 key:Enter@2.9 rtap:file:Board.md@7.0"
shot(g, "lock-menu", "Menu of an unlocked locked note", LOCKED, "menu-lock-now", at=8.0)
shot(g, "lock-change", "Change a note password", LOCKED + " tap:menu-change-pass@7.8", "lock-dialog", at=8.8)
shot(g, "lock-remove", "Remove a note password", LOCKED + " tap:menu-remove-pass@7.8", "remove-pass-dialog", at=8.8)

for m, key in (("map", "help-card"), ("preview", "help-card"), ("source", "help-card")):
    shot(g, "help-" + m, "Shortcuts sheet from " + m, "key:F1@0.5", key, mode=m, at=1.6)

# ---- Sidebar ----
g = "08-sidebar"
# The Open shelf shows once two notes are open (SB-125): open a second beside Board.md.
SECOND = "tap:file:Roadmap.md@0.3"
shot(g, "menu-folder", "Folder switcher menu", "tap:vault-switcher@0.3", "menu-switch")
shot(g, "menu-note", "Note row menu", "rtap:file:Roadmap.md@0.3", "menu-pin-note")
shot(g, "menu-export", "Export submenu", "rtap:file:Board.md@0.3 hover:menu-export@0.8", "menu-export-sub", at=1.8)
# The folder menu's items have no element keys, so the next two aim at points.
shot(g, "menu-tree-folder", "Folder row menu", "rtap:dir:Archive@0.3", "menu-rename-folder")
shot(g, "confirm-delete-folder", "Confirm deleting a folder", "rtap:dir:Archive@0.3 tap:200,216@0.8", "tm-delete", at=1.6)
shot(g, "new-folder", "Naming a new folder", "rtap:dir:Archive@0.3 tap:200,134@0.8", "new-folder-box", at=1.6)
shot(g, "menu-open-tabs", "Top bar open tabs dropdown", SECOND + " tap:tabs-menu-btn@0.8", "tabs-menu", at=1.8)
shot(g, "menu-sort", "Note sort menu", "tap:notes-sort@0.3", "menu-sort-modified")
shot(g, "pinned", "A pinned note", "rtap:file:Roadmap.md@0.3 tap:menu-pin-note@0.8", "pinned-section", at=1.6)
shot(g, "sidebar-tree-open", "Tree with folders open", "tap:dir:Notes@0.3 tap:dir:Journal@0.8", "file:Journal|2026-12-01.md", at=1.6)
shot(g, "sidebar-drag", "Dragging a note", "drag:file:Roadmap.md>0,-110,1.5@0.4", "drag-ghost", at=1.5)
shot(g, "note-deleted-toast", "Deleted note toast with Undo", "rtap:file:Roadmap.md@0.3 tap:menu-delete-note@0.8", "toast-undo", at=1.8)
shot(g, "trash-with-items", "Trash holding a note", "rtap:file:Roadmap.md@0.3 tap:menu-delete-note@0.8 tap:dir:.trash@1.6", "trash:Roadmap.md", at=2.6)
shot(g, "drawer-sidebar", "Narrow window, sidebar drawer", "key:b+cmd@0.4", "sidebar-over", left=False, size="640x820", at=1.5)
shot(g, "drawer-outline", "Narrow window, outline drawer", "tap:toggle-right@0.4 hover:300,700@1.0", "outline-over", mode="preview", size="1000x820", at=1.8)
shot(g, "menu-note-move", "Move to submenu", "rtap:file:Roadmap.md@0.3 hover:menu-move-folder@0.8", "menu-move-folder-sub", at=1.8)
shot(g, "outline-filtered", "Outline filtered", "tap:outline-filter@0.3 type:Next@0.7", "outline-filter-box", mode="preview", right=True, at=1.8)
shot(g, "sidebar-one-note", "Folder sidebar: no Open shelf, tree labelled Notes", expect="label-vault !shelf !label-shelf")
shot(g, "sidebar-two-notes", "Two notes open: still no sidebar Open shelf, top-bar button shows", SECOND, "label-vault tabs-menu-btn !shelf !label-shelf", at=1.2)

# ---- Settings ----
g = "09-settings"
SET = dict(scene="settings", mode="preview")
shot(g, "settings-appearance", "Settings: Appearance", expect="set-nav swatches", **SET)
shot(g, "settings-appearance-font-picker", "Settings: system font picker", "scroll:-900,720,450@0.4 tap:prev-sys-font-toggle@1.0", "prev-sys-font-panel", at=4.0, **SET)
shot(g, "settings-editor", "Settings: Editor", "key:Down@0.4", "editor-set", at=1.2, **SET)
shot(g, "settings-files", "Settings: Files and links", "key:Down@0.4 key:Down@0.7", "files-set", at=1.4, **SET)
shot(g, "settings-sync", "Settings: Sync and backup", "key:Down@0.4 key:Down@0.7 key:Down@1.0", "providers", at=1.8, scene="settings", mode="preview", settings={"sync": {"provider": "s3"}})
shot(g, "settings-mcp", "Settings: MCP", "tap:nav-MCP@0.4", "mcp-set", at=1.4, scene="settings", mode="preview", settings={"mcp": {"enabled": True}})
shot(g, "settings-keys", "Settings: Shortcuts", expect="keys-search", scene="keys", mode="preview")
shot(g, "settings-key-capture", "Settings: rebinding a key", "tap:keys-search@0.4 type:find@0.7 scroll:-400,720,450@1.2 tap:key-edit-board.find@1.8", "keys-search", scene="keys", mode="preview", at=2.6)

# ---- Welcome ----
g = "10-welcome"
shot(g, "welcome", "Welcome screen", expect="welcome", scene="welcome")
shot(g, "welcome-create", "Creating a folder", "tap:create@0.3", "new-vault", scene="welcome", at=1.3)
shot(g, "welcome-recent-menu", "Recent folder menu", "rtap:recent-0@0.3", "menu-*", scene="welcome")

# ---- Themes: the same two screens in every theme ----
g = "11-themes"
for name in LIGHT + DARK:
    shot(g, "theme-board-" + name, "Board in " + name, expect="board-canvas", settings=theme(name))
for name in LIGHT + DARK:
    shot(g, "theme-preview-" + name, "Preview in " + name, mode="preview", expect="doc-col", settings=theme(name))

for m, key in (("map", "map-canvas"), ("source", "editor")):
    for name in LIGHT + DARK:
        shot(g, "theme-%s-%s" % (m, name), "%s in %s" % (m.capitalize(), name), mode=m, expect=key, settings=theme(name), at=1.6)

# ---- Omarchy: the theme the desktop is on, read from Omarchy's own files ----
g = "13-omarchy"
for name, side in (("everforest", "dark"), ("kanagawa", "dark"), ("matte-black", "dark"), ("flexoki-light", "light")):
    on = {"theme": side, side + "_theme": "omarchy"}
    shot(g, "omarchy-board-" + name, "Board in Omarchy " + name, expect="board-canvas", settings=on, omarchy=name)
    shot(g, "omarchy-preview-" + name, "Preview in Omarchy " + name, mode="preview", expect="doc-col", settings=on, omarchy=name)
# The Omarchy card sits only in the list of its theme's own mode: Dark, below the fold, for everforest.
shot("13-omarchy", "omarchy-settings", "Settings with the Omarchy theme card", "scroll:-450,720,450@0.4", scene="settings", mode="preview",
     expect="set-nav theme-dark-omarchy !theme-light-omarchy", settings={"theme": "dark", "dark_theme": "omarchy"}, omarchy="everforest", at=1.6)
shot("13-omarchy", "omarchy-settings-light", "Settings with a light Omarchy theme's card", scene="settings", mode="preview",
     expect="set-nav theme-light-omarchy !theme-dark-omarchy", settings={"theme": "light", "light_theme": "omarchy"}, omarchy="flexoki-light")

# ---- HiDPI: three screens at twice the pixels ----
g = "14-hidpi"
shot(g, "hidpi-board", "Board at 2x", expect="board-canvas", scale="2")
shot(g, "hidpi-map", "Map at 2x", mode="map", expect="map-canvas", scale="2", at=1.6)
shot(g, "hidpi-preview", "Preview at 2x", mode="preview", expect="doc-col", scale="2")

# ---- Dark: the busiest screens again in the default dark theme ----
g = "12-dark"
for source in ("board-outline", "board-column-menu", "board-card-sheet", "board-card-menu", "board-card-menu-move", "board-tags-menu", "map", "source", "attachments", "palette-results", "settings-appearance",
               "map-fit", "preview-rich", "board-help", "board-empty", "welcome", "board-columns-folded", "board-lanes-column-folded"):
    base = next(s for s in SHOTS if s["id"] == source)
    SHOTS.append(dict(base, group=g, id="dark-" + source, title="Dark: " + base["title"], settings=dict(base["settings"], **theme("ink"))))


def card_ids(binary, work, demo):
    """{'card': [(id, text)], 'col': [(id, text)]} read off a board drawn large enough to hold
    every column."""
    state = json.dumps({"mode": "board", "left_open": False, "right_open": False})
    els, _ = probe.replay(binary, [], 1.0, "2600x2000", "1", None, work, folder=demo, open_note="Board.md", state=state)
    found = {"card": [], "col": []}
    for kind, prefix in (("card", "board-card:"), ("col", "board-head:")):
        for e in els:
            key = e.get("key") or ""
            if not key.startswith(prefix):
                continue
            inside = " ".join(d["text"] for d in els if d.get("text") and d.get("path", "").startswith(e["path"] + "/"))
            found[kind].append((key[len(prefix):], inside))
    return found


def fill(text, ids, lines, rich):
    def sub(m):
        kind, want = m.group(1), m.group(2).replace("~", " ")
        if kind == "rich":
            return str(next((n for n, line in enumerate(rich) if want in line), "missing"))
        if kind == "line":
            return str(next((n for n, line in enumerate(lines, 1) if want in line), "missing"))
        return next((i for i, inside in ids[kind] if want in inside), "missing")

    return re.sub(r"\{(card|col|line|rich):([^}]+)\}", sub, text)


def missing(expect, els):
    keys = {e.get("key") for e in els if e.get("key")}
    bad = []
    for want in expect:
        absent = want.startswith("!")
        name = want.lstrip("!")
        there = any(k.startswith(name[:-1]) for k in keys) if name.endswith("*") else name in keys
        if there == absent:
            bad.append(want)
    return bad


def omarchy_home(work, name):
    """A HOME whose current Omarchy theme is `name`."""
    home = os.path.join(work, "omarchy-" + name)
    theme_dir = os.path.join(home, ".config", "omarchy", "current", "theme")
    os.makedirs(theme_dir, exist_ok=True)
    source = os.path.join(OMARCHY_THEMES, name, "colors.toml")
    if not os.path.exists(source):
        raise SystemExit("no Omarchy theme at " + source)
    shutil.copy(source, theme_dir)
    return home


def capture(s, binary, work, demos, ids, lines, rich, scale, path, keys=False):
    events = probe.parse_events(fill(s["events"], ids, lines, rich))
    settings = dict(theme("paper"), **s["settings"])
    state = json.dumps({"mode": s["mode"], "left_open": s["left"], "right_open": s["right"], "settings": settings})
    env = {"HOME": omarchy_home(work, s["omarchy"])} if s["omarchy"] else None
    at = s["at"]
    if at is None:
        at = max([e.get("t", 0) for e in events] or [0]) + 0.8
    els, _ = probe.replay(binary, events, at, s["size"], s["scale"] or scale, None, work, snap=path, folder=demos[s["folder"]],
                          open_note=None if s["scene"] == "welcome" else s["open"], state=state, scene=s["scene"], env_add=env)
    if keys:
        print(" ".join(sorted({e["key"] for e in els if e.get("key")})))
    return missing([fill(w, ids, lines, rich) for w in s["expect"]], els)


def write_index(out, results):
    parts = ["<!doctype html><meta charset=utf-8><title>Tarn screens</title>",
             "<style>body{font:14px system-ui;margin:24px;background:#777;color:#fff}figure{display:inline-block;margin:0 16px 24px 0;width:480px;vertical-align:top}img{width:100%}b{color:#fd6}</style>"]
    group = None
    for r in results:
        if r["group"] != group:
            group = r["group"]
            parts.append("<h2>%s</h2>" % html.escape(group))
        note = "" if r["ok"] else " <b>FAIL: %s</b>" % html.escape(r["problem"])
        img = "<a href='%s'><img loading=lazy src='%s'></a>" % (r["file"], r["file"]) if r["file"] else ""
        parts.append("<figure>%s<figcaption>%s: %s%s</figcaption></figure>" % (img, r["id"], html.escape(r["title"]), note))
    with open(os.path.join(out, "index.html"), "w") as f:
        f.write("\n".join(parts))


def write_sheets(out, results):
    try:
        from PIL import Image, ImageDraw
    except ImportError:
        print("screens: no Pillow, so no contact sheets")
        return
    sheets = os.path.join(out, "sheets")
    shutil.rmtree(sheets, ignore_errors=True)
    os.makedirs(sheets)
    groups = {}
    for r in results:
        if r["file"]:
            groups.setdefault(r["group"], []).append(r)
    w, h, label = 640, 400, 22
    for group, rows in groups.items():
        for page in range(0, len(rows), 9):
            chunk = rows[page:page + 9]
            sheet = Image.new("RGB", (w * 3 + 16, (h + label + 8) * ((len(chunk) + 2) // 3)), "#808080")
            draw = ImageDraw.Draw(sheet)
            for i, r in enumerate(chunk):
                x, y = (i % 3) * (w + 8), (i // 3) * (h + label + 8)
                im = Image.open(os.path.join(out, r["file"])).convert("RGB")
                im.thumbnail((w, h))
                draw.text((x + 4, y + 6), r["id"] + ("" if r["ok"] else "  [FAIL]"), fill="#ffffff")
                sheet.paste(im, (x, y + label))
            sheet.save(os.path.join(sheets, "%s-%d.png" % (group, page // 9 + 1)))


def prepare(binary, tmp):
    """Copies of the demo folder under `tmp`, and what `fill` needs to name its cards and lines."""
    work = os.path.join(tmp, "work")
    os.makedirs(work)
    demo = shutil.copytree(DEMO, os.path.join(tmp, "plain", "Lumen Launch"))
    conflict_demo = shutil.copytree(DEMO, os.path.join(tmp, "conflict", "Lumen Launch"))
    long_demo = shutil.copytree(DEMO, os.path.join(tmp, "long", "Lumen Launch"))
    shutil.copy(LONG, long_demo)
    demos = {"plain": demo, "conflict": conflict_demo, "long": long_demo}
    with open(os.path.join(demo, "Board.md")) as f:
        board = f.read()
    with open(os.path.join(conflict_demo, CONFLICT), "w") as f:
        f.write(board.replace("Ship date is 14 January", "Ship date is 21 January").replace("- [ ] #a11y Contrast", "- [x] #a11y Contrast"))
    with open(os.path.join(demo, "Notes", "Metrics.md")) as f:
        rich = f.read().splitlines()
    return demos, card_ids(binary, work, demo), board.splitlines(), rich


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", default=os.path.join(DESKTOP, "target", "screens"))
    ap.add_argument("--only", help="a regular expression over `group/id`")
    ap.add_argument("--list", action="store_true")
    ap.add_argument("--keys", action="store_true", help="print the element keys each variant drew")
    ap.add_argument("--bin", default=os.environ.get("TARN_BIN") or os.path.join(DESKTOP, "target", "debug", "tarn"))
    ap.add_argument("--scale", default="1")
    ap.add_argument("--no-sheets", action="store_true")
    a = ap.parse_args()
    shots = [s for s in SHOTS if not a.only or re.search(a.only, s["group"] + "/" + s["id"])]
    if a.list:
        for s in shots:
            print("%-16s %-34s %s" % (s["group"], s["id"], s["title"]))
        print("%d variants" % len(shots))
        return 0
    if not os.path.exists(a.bin):
        raise SystemExit("screens: no binary at %s. Build it with `./dev app`." % a.bin)
    out = os.path.abspath(a.out)
    os.makedirs(out, exist_ok=True)
    # A full run starts clean, so a variant that was renamed or removed leaves no stale picture.
    if not a.only:
        for group in {s["group"] for s in SHOTS}:
            shutil.rmtree(os.path.join(out, group), ignore_errors=True)
    results = []
    with tempfile.TemporaryDirectory(prefix="tarn-screens-") as tmp:
        work = os.path.join(tmp, "work")
        demos, ids, lines, rich = prepare(a.bin, tmp)
        for n, s in enumerate(shots, 1):
            rel = os.path.join(s["group"], s["id"] + ".png")
            path = os.path.join(out, rel)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            if os.path.exists(path):
                os.remove(path)
            try:
                bad = capture(s, a.bin, work, demos, ids, lines, rich, a.scale, path, keys=a.keys)
                problem = "expected " + " ".join(bad) if bad else ""
            except SystemExit as e:
                problem = str(e)
            ok = not problem
            results.append(dict(id=s["id"], group=s["group"], title=s["title"], ok=ok, problem=problem,
                                file=rel if os.path.exists(path) else None, size=s["size"]))
            print("%3d/%d %-4s %s/%s %s" % (n, len(shots), "ok" if ok else "FAIL", s["group"], s["id"], problem), flush=True)
    # A partial run updates its own rows in the manifest and keeps the rest.
    manifest = os.path.join(out, "manifest.json")
    if a.only and os.path.exists(manifest):
        with open(manifest) as f:
            old = {(r["group"], r["id"]): r for r in json.load(f)}
        old.update({(r["group"], r["id"]): r for r in results})
        order = [(s["group"], s["id"]) for s in SHOTS]
        merged = [old[k] for k in order if k in old]
    else:
        merged = results
    with open(manifest, "w") as f:
        json.dump(merged, f, indent=1)
    write_index(out, merged)
    if not a.no_sheets:
        write_sheets(out, merged)
    failed = sum(not r["ok"] for r in results)
    print("screens: %d ok, %d failed, in %s" % (len(results) - failed, failed, out))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
