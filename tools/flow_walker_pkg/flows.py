"""Declarative catalog of end-to-end Tarn user flows across all 13 product areas."""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, Dict, List, Optional

from . import invariants as inv
from .vault import (
    CONFLICT_NOTE_REL,
    EMPTY_BOARD_REL,
    LONG_COLUMN_BOARD_REL,
    LONG_NOTE_REL,
    OVERFLOW_BOARD_REL,
    OVERFLOW_CANVAS_REL,
    OVERFLOW_MAP_REL,
    VaultContext,
)

LIGHT_WHITE: Dict[str, Any] = {"theme": "light", "light_theme": "white"}
DARK_INK: Dict[str, Any] = {"theme": "dark", "dark_theme": "ink"}


@dataclass
class StepSpec:
    """One interactive user step inside a continuous flow."""

    id: str
    title: str
    events: str = ""
    invariants: List[inv.Invariant] = field(default_factory=list)
    settle: float = 0.5
    snap_offset: Optional[float] = None
    post_hold: float = 0.0
    check_chrome: bool = True


@dataclass
class FlowSpec:
    """A continuous multi-step flow executed inside one headless Tarn session."""

    group: str
    id: str
    title: str
    mode: str = "source"
    open_note: Optional[str] = LONG_NOTE_REL
    left_open: bool = True
    right_open: bool = False
    scene: Optional[str] = None
    settings: Dict[str, Any] = field(default_factory=lambda: dict(LIGHT_WHITE))
    realtime: bool = False
    steps: List[StepSpec] = field(default_factory=list)

    @property
    def full_id(self) -> str:
        return f"{self.group}/{self.id}"


def build_flows(ctx: VaultContext) -> List[FlowSpec]:
    """Build the complete flow catalog with vault-specific placeholders resolved."""
    r = ctx.resolve_placeholders

    def step(
        sid: str,
        title: str,
        events: str = "",
        checks: Optional[List[inv.Invariant]] = None,
        *,
        settle: float = 0.5,
        snap_offset: Optional[float] = None,
        post_hold: float = 0.0,
        check_chrome: bool = True,
    ) -> StepSpec:
        return StepSpec(
            id=sid,
            title=title,
            events=r(events),
            invariants=list(checks or []),
            settle=settle,
            snap_offset=snap_offset,
            post_hold=post_hold,
            check_chrome=check_chrome,
        )

    flows: List[FlowSpec] = []

    # ------------------------------------------------------------------
    # 01-source
    # ------------------------------------------------------------------
    flows.append(
        FlowSpec(
            group="01-source",
            id="source-overflow-editing",
            title="Source mode on overflowing note: toolbar, menus, find/replace, wikilink, focus, scroll, outline",
            mode="source",
            open_note=LONG_NOTE_REL,
            left_open=True,
            right_open=False,
            steps=[
                step(
                    "initial",
                    "Source mode initial with overflowing document and breadcrumbs",
                    "tap:editor@0.2",
                    [inv.present("editor", "titlebar", "sidebar", "fmt-bold"), inv.focus_is("editor")],
                    settle=0.8,
                ),
                step(
                    "fmt-bold-italic",
                    "Format toolbar clicks: bold and italic on typed word",
                    "key:End+cmd@0.1 key:Enter@0.2 type:OverflowWord@0.3 key:Left+shift@0.9 key:Left+shift@0.95 key:Left+shift@1.0 key:Left+shift@1.05 tap:fmt-bold@1.2 tap:fmt-italic@1.5",
                    [inv.present("editor", "fmt-bold", "fmt-italic"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "fmt-heading-list-quote-code",
                    "Format toolbar clicks: heading, bullets, quote, inline code",
                    "key:End+cmd@0.1 key:Enter@0.2 type:Toolbar_line@0.3 tap:fmt-heading@0.9 tap:fmt-bullets@1.1 tap:fmt-quote@1.3 tap:fmt-code@1.5",
                    [inv.present("editor"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "context-menu",
                    "Editor context menu via Shift+F10",
                    "tap:editor@0.1 key:F10+shift@0.3",
                    [inv.present("edit-menu"), inv.inside_viewport("edit-menu"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "context-menu-close",
                    "Dismiss editor context menu",
                    "key:Escape@0.1",
                    [inv.absent("edit-menu"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "find-replace",
                    "Open Find & Replace (Ctrl+H) and type search query",
                    "key:h+cmd@0.1 type:overflow@0.3",
                    [inv.present("find-bar", "replace-input"), inv.inside_viewport("find-bar"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "find-replace-close",
                    "Close Find & Replace with Esc",
                    "key:Escape@0.1",
                    [inv.absent("replace-input"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "wikilink-ac",
                    "Wikilink autocomplete popup via [[",
                    "tap:editor@0.1 key:End+cmd@0.2 type:_[[On@0.4",
                    [inv.present("ac-pop"), inv.inside_viewport("ac-pop"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "paragraph-focus",
                    "Dismiss autocomplete and enable paragraph focus (Ctrl+Shift+D)",
                    "key:Escape@0.1 key:d+cmd+shift@0.3",
                    [inv.absent("ac-pop"), inv.present("editor"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "scroll-down",
                    "Disable paragraph focus and scroll down overflowing source document",
                    "key:d+cmd+shift@0.1 key:Home+cmd@0.2 scroll:-1000,820,450@0.4",
                    [inv.present("editor"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "scroll-up",
                    "Scroll back up overflowing source document",
                    "scroll:1000,820,450@0.2",
                    [inv.present("editor"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "outline-dock",
                    "Dock right outline panel",
                    "tap:toggle-right@0.1",
                    [inv.present("outline", "outline-heads", "outline-filter-btn"), inv.inside_viewport("outline"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "outline-filter",
                    "Open and filter docked outline headings",
                    "tap:outline-filter-btn@0.1 type:Wide@0.4",
                    [inv.present("outline-filter-box"), inv.frame_changed()],
                    settle=0.6,
                ),
            ],
        )
    )

    # ------------------------------------------------------------------
    # 02-edit-wysiwym
    # ------------------------------------------------------------------
    flows.append(
        FlowSpec(
            group="02-edit-wysiwym",
            id="edit-wysiwym-overflow",
            title="Live WYSIWYM Edit mode: mode switch, activate block, type, arrow nav, checkbox, focus, find, scroll",
            mode="source",
            open_note=LONG_NOTE_REL,
            left_open=True,
            right_open=False,
            steps=[
                step(
                    "mode-popover",
                    "Open unified mode/layout popover via mode-menu-btn",
                    "tap:mode-menu-btn@0.2",
                    [inv.present("layouts", "mode-edit"), inv.anchored_near("layouts", "mode-menu-btn")],
                    settle=0.6,
                ),
                step(
                    "switch-to-edit",
                    "Switch to WYSIWYM Edit mode",
                    "tap:mode-edit@0.1",
                    [inv.absent("layouts"), inv.present("doc-col", "wysiwym-active"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "activate-block",
                    "Click rendered prose block below heading to activate live WYSIWYM editor",
                    "tap:700,560@0.1",
                    [
                        inv.present("wysiwym-active", "editor"),
                        inv.moved("wysiwym-active", axis="y", direction="pos", min_delta=20.0),
                        inv.frame_changed(),
                    ],
                    settle=0.6,
                ),
                step(
                    "type-in-block",
                    "Type live text inside active WYSIWYM block",
                    "key:End@0.1 type:_live_edit_token@0.2",
                    [inv.present("wysiwym-active", "editor"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "arrow-next-block",
                    "Arrow-navigate down out of prose block into the next rendered block",
                    "key:End+cmd@0.1 key:Down@0.25 key:Down@0.35 key:Down@0.45 key:Down@0.55 key:Down@0.65 key:Down@0.75 key:Down@0.85 key:Down@0.95",
                    [
                        inv.present("wysiwym-active"),
                        inv.moved("wysiwym-active", axis="y", direction="pos", min_delta=5.0),
                        inv.frame_changed(),
                    ],
                    settle=0.6,
                ),
                step(
                    "toggle-task",
                    "Scroll to task list and toggle task checkbox in Edit mode",
                    "scroll:-420,760,450@0.1 tap:700,420@0.5 key:Enter+cmd@0.8",
                    [inv.present("doc-col"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "paragraph-focus",
                    "Toggle paragraph focus in Edit mode",
                    "key:d+cmd+shift@0.1",
                    [inv.present("doc-col"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "find-in-edit",
                    "Open Find bar in Edit mode and search",
                    "key:d+cmd+shift@0.1 key:f+cmd@0.2 type:overflow@0.4",
                    [inv.present("find-bar"), inv.inside_viewport("find-bar"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "scroll-down",
                    "Close Find and scroll down Edit mode",
                    "key:Escape@0.1 scroll:-900,760,450@0.3",
                    [inv.absent("find-bar"), inv.scrolled("down", min_delta=40.0), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "scroll-up",
                    "Scroll back up in Edit mode",
                    "scroll:900,760,450@0.2",
                    [inv.scrolled("up", min_delta=40.0), inv.frame_changed()],
                    settle=0.7,
                ),
            ],
        )
    )

    # ------------------------------------------------------------------
    # 03-preview-layouts
    # ------------------------------------------------------------------
    flows.append(
        FlowSpec(
            group="03-preview-layouts",
            id="preview-overflow-interactions",
            title="Preview mode on overflowing note: mode switch, front-matter, wide width, scroll, fold, menus & sheets",
            mode="source",
            open_note=LONG_NOTE_REL,
            left_open=True,
            right_open=False,
            steps=[
                step(
                    "switch-to-preview",
                    "Switch from Source to Preview via mode-menu-btn and dismiss layout popover",
                    "tap:mode-menu-btn@0.2 tap:mode-preview@0.6 key:Escape@0.9",
                    [inv.present("doc-col", "fm-toggle"), inv.absent("layouts")],
                    settle=0.7,
                ),
                step(
                    "fm-unfold",
                    "Unfold front-matter properties card",
                    "tap:fm-toggle@0.1",
                    [inv.present("fm-card"), inv.inside_viewport("fm-card"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "fm-fold",
                    "Fold front-matter properties card back up",
                    "tap:fm-toggle@0.1",
                    [inv.absent("fm-card"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "wide-toggle",
                    "Focus reading pane and toggle wide reading width (w)",
                    "tap:820,380@0.1 key:w@0.3",
                    [inv.present("doc-col"), inv.resized("doc-col", axis="h", direction="shrink", min_delta=50.0), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "wide-restore",
                    "Restore standard reading width (w)",
                    "key:w@0.1",
                    [inv.resized("doc-col", axis="h", direction="grow", min_delta=50.0), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "scroll-down",
                    "Scroll down overflowing preview document",
                    "scroll:-900,820,450@0.1",
                    [inv.scrolled("down", min_delta=40.0), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "scroll-up",
                    "Scroll back up overflowing preview document",
                    "scroll:900,820,450@0.1",
                    [inv.scrolled("up", min_delta=40.0), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "heading-fold",
                    "Hover heading and fold section via anchor button",
                    "hover:anchor@0.1 tap:anchor@0.3",
                    [inv.present("page-fold:0"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "heading-unfold",
                    "Click folded heading +N pill to unfold section",
                    "tap:page-fold:0@0.1",
                    [inv.absent("page-fold:0"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "block-menu",
                    "Right-click preview block for context menu",
                    "rtap:820,380@0.1",
                    [inv.present("block-menu"), inv.inside_viewport("block-menu"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "block-edit-sheet",
                    "Dismiss menu and open block edit sheet (e)",
                    "key:Escape@0.1 hover:820,380@0.3 key:e@0.5",
                    [inv.absent("block-menu"), inv.present("sheet-*"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "section-edit-sheet",
                    "Close block sheet and open section edit sheet (Shift+E)",
                    "key:Escape@0.1 hover:820,380@0.3 key:E+shift@0.5",
                    [inv.present("sheet-card"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "section-sheet-close",
                    "Close section edit sheet with Esc",
                    "key:Escape@0.1",
                    [inv.absent("sheet-card"), inv.frame_changed()],
                    settle=0.5,
                ),
            ],
        )
    )

    flows.append(
        FlowSpec(
            group="03-preview-layouts",
            id="preview-rich-modals-typeset",
            title="Preview rich elements & layouts: footnote bloom, lightbox, table copy/modal, Mermaid modal, Typeset",
            mode="preview",
            open_note="Drafts/On digital typesetting.md",
            left_open=True,
            right_open=False,
            steps=[
                step(
                    "typeset-initial",
                    "On digital typesetting in Typeset layout with Tufte sidenotes",
                    "hover:1400,860@0.2",
                    [inv.present("doc-col", "anchor:fn-1")],
                    settle=0.8,
                ),
                step(
                    "layout-picker-open",
                    "Open unified layout picker (L)",
                    "key:L@0.1",
                    [inv.present("layouts", "layout-card", "layout-default", "layout-typeset"), inv.inside_viewport("layouts", "layout-card"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "switch-default-layout",
                    "Switch to Default preview layout via layout-default tile",
                    "tap:layout-default@0.1",
                    [inv.absent("layouts"), inv.present("doc-col"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "footnote-bloom",
                    "Hover footnote reference for bloom popover",
                    "hover:anchor:fn-1@0.1",
                    [inv.present("bloom-card"), inv.inside_viewport("bloom-card"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "image-lightbox",
                    "Click inline image to open full lightbox",
                    "tap:page-img:{typeset:![Villard}@0.2",
                    [inv.present("lightbox-*"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "lightbox-close",
                    "Close image lightbox with Esc",
                    "key:Escape@0.1",
                    [inv.absent("lightbox-*"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "scroll-to-table",
                    "Scroll down to table and Mermaid diagram",
                    "scroll:-1200,820,450@0.1",
                    [inv.scrolled("down", min_delta=40.0), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "table-copy-submenu",
                    "Right-click table and hover Copy submenu",
                    "rtap:table-frame:{typeset:|~Element}@0.1 hover:menu-table-copy@0.4",
                    [inv.present("menu-table-copy-md"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "table-modal",
                    "Expand table into modal",
                    "tap:menu-table-expand@0.1",
                    [inv.present("table-modal-card"), inv.inside_viewport("table-modal-card"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "table-modal-close",
                    "Close table modal and scroll to Mermaid diagram",
                    "key:Escape@0.1 scroll:-600,820,450@0.3",
                    [inv.absent("table-modal-card"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "mermaid-modal",
                    "Right-click Mermaid diagram and expand modal",
                    "rtap:mermaid-card:{typeset:```mermaid}@0.1 tap:menu-mermaid-expand@0.4",
                    [inv.present("mermaid-modal-card"), inv.inside_viewport("mermaid-modal-card"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "switch-back-typeset",
                    "Close Mermaid modal and switch back to Typeset layout via L",
                    "key:Escape@0.1 key:L@0.3 tap:layout-typeset@0.6",
                    [inv.absent("mermaid-modal-card", "layouts"), inv.present("doc-col"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "typeset-scroll-down",
                    "Scroll Typeset layout with Tufte sidenotes",
                    "scroll:-500,820,450@0.1",
                    [inv.present("doc-col"), inv.frame_changed()],
                    settle=0.7,
                ),
            ],
        )
    )

    # ------------------------------------------------------------------
    # 04-mindmap-layouts
    # ------------------------------------------------------------------
    flows.append(
        FlowSpec(
            group="04-mindmap-layouts",
            id="map-layouts-nav-fold",
            title="Mind map layouts (all 5), zoom-fit, branch fold/unfold, branch isolation, arrow nav, multi-select",
            mode="map",
            open_note=OVERFLOW_MAP_REL,
            left_open=True,
            right_open=False,
            steps=[
                step(
                    "map-initial",
                    "Overflow mind map initial Both layout",
                    "hover:1400,860@0.2",
                    [inv.present("map-canvas", "zoom-fit")],
                    settle=0.8,
                ),
                step(
                    "map-fit",
                    "Click zoom-fit button",
                    "tap:zoom-fit@0.1 hover:1400,860@0.4",
                    [inv.present("map-canvas"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "layout-picker",
                    "Open Mind map layout picker (L)",
                    "key:L@0.1",
                    [
                        inv.present("layouts", "layout-both", "layout-right", "layout-left", "layout-down", "layout-up"),
                        inv.inside_viewport("layouts", "layout-card"),
                        inv.frame_changed(),
                    ],
                    settle=0.5,
                ),
                step(
                    "layout-right",
                    "Switch Mind map to Right layout",
                    "tap:layout-right@0.1 tap:zoom-fit@0.5",
                    [inv.absent("layouts"), inv.present("map-canvas"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "layout-left",
                    "Switch Mind map to Left layout",
                    "key:L@0.1 tap:layout-left@0.4 tap:zoom-fit@0.8",
                    [inv.absent("layouts"), inv.present("map-canvas"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "layout-down",
                    "Switch Mind map to Down layout",
                    "key:L@0.1 tap:layout-down@0.4 tap:zoom-fit@0.8",
                    [inv.absent("layouts"), inv.present("map-canvas"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "layout-up",
                    "Switch Mind map to Up layout",
                    "key:L@0.1 tap:layout-up@0.4 tap:zoom-fit@0.8",
                    [inv.absent("layouts"), inv.present("map-canvas"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "layout-both-back",
                    "Switch Mind map back to Both layout",
                    "key:L@0.1 tap:layout-both@0.4 tap:zoom-fit@0.8",
                    [inv.absent("layouts"), inv.present("map-canvas"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "fold-branches",
                    "Fold branches ({)",
                    "key:{@0.1",
                    [inv.present("map-canvas"), inv.key_count_delta("map-node:", "shrink"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "unfold-branches",
                    "Unfold branches (})",
                    "key:}@0.1",
                    [inv.present("map-canvas"), inv.key_count_delta("map-node:", "grow"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "select-and-arrow-nav",
                    "Select branch node and prepare for arrow nav",
                    "tap:map-node:{mapline:##~Deeply~Nested}@0.1",
                    [inv.present("map-canvas"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "arrow-nav-move",
                    "Arrow Down changes selected map node",
                    "key:Down@0.1",
                    [inv.selection_changed(), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "branch-isolate",
                    "Isolate selected branch (Ctrl+;)",
                    "key:;+cmd@0.1",
                    [inv.present("map-branch-back"), inv.inside_viewport("map-branch-back"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "branch-isolate-back",
                    "Click map-branch-back to exit isolation",
                    "tap:map-branch-back@0.1",
                    [inv.absent("map-branch-back"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "multi-select",
                    "Multi-select sibling nodes (Shift+Down)",
                    "tap:map-node:{mapline:##~Deeply~Nested}@0.1 key:Down+shift@0.4",
                    [inv.present("map-multi-bar"), inv.inside_viewport("map-multi-bar"), inv.frame_changed()],
                    settle=0.6,
                ),
            ],
        )
    )

    flows.append(
        FlowSpec(
            group="04-mindmap-layouts",
            id="map-editing-menus-hud",
            title="Mind map editing: rename, add child, node menu, move picker, sheets, lightbox, zoom HUD, find, outline, drag",
            mode="map",
            open_note=OVERFLOW_MAP_REL,
            left_open=True,
            right_open=False,
            steps=[
                step(
                    "map-image-lightbox",
                    "Fit map and open image lightbox from map card",
                    "tap:zoom-fit@0.2 rtap:map-card:{mapline:![Pricing}@0.8 tap:menu-map-expand@1.2",
                    [inv.present("lightbox-pic")],
                    settle=0.7,
                ),
                step(
                    "select-branch",
                    "Close lightbox, fit map, and select branch node",
                    "key:Escape@0.1 tap:zoom-fit@0.3 tap:map-node:{mapline:##~Deeply~Nested}@0.8",
                    [inv.absent("lightbox-pic"), inv.present("map-canvas"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "inline-rename",
                    "Start inline rename (F2)",
                    "key:F2@0.1",
                    [inv.present("map-inline-edit"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "add-child",
                    "Cancel rename and add child node (Tab)",
                    "key:Escape@0.1 key:Tab@0.3 type:Overflow_child@0.6",
                    [inv.present("map-inline-edit"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "node-context-menu",
                    "Cancel add child and open node context menu (Shift+F10)",
                    "key:Escape@0.1 tap:map-node:{mapline:##~Deeply~Nested}@0.4 key:F10+shift@0.7",
                    [inv.present("node-menu"), inv.inside_viewport("node-menu"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "move-picker",
                    "Dismiss menu and open Move picker (Shift+M)",
                    "key:Escape@0.1 key:M+shift@0.3",
                    [inv.present("map-move-menu"), inv.inside_viewport("map-move-menu"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "node-mini-window",
                    "Close Move picker and open node mini-window (Space)",
                    "key:Escape@0.1 type:_@0.3",
                    [inv.present("card-sheet"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "branch-edit-sheet",
                    "Close mini-window and open branch edit sheet (Shift+E)",
                    "key:Escape@0.1 key:E+shift@0.3",
                    [inv.absent("card-sheet"), inv.present("sheet-card"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "map-properties",
                    "Close branch sheet and open front-matter properties sheet",
                    "key:Escape@0.1 tap:map-props@0.3",
                    [inv.present("sheet-card"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "zoom-out-hud",
                    "Close properties and click zoom-out HUD button",
                    "key:Escape@0.1 tap:zoom-out@0.4 tap:zoom-out@0.6",
                    [inv.absent("sheet-card"), inv.present("zoom-out", "zoom-in", "zoom-reset"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "zoom-in-reset-hud",
                    "Click zoom-in then zoom-reset HUD buttons",
                    "tap:zoom-in@0.1 tap:zoom-reset@0.4",
                    [inv.present("zoom-reset"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "find-inside-folded",
                    "Find hidden-needle-overflow inside pre-folded branch (Ctrl+F)",
                    "key:f+cmd@0.1 type:hidden-needle@0.3",
                    [inv.present("find-bar"), inv.inside_viewport("find-bar"), inv.frame_changed()],
                    settle=0.9,
                ),
                step(
                    "map-outline-dock",
                    "Close find and dock outline sidebar",
                    "key:Escape@0.1 tap:toggle-right@0.3",
                    [inv.absent("find-bar"), inv.present("outline", "outline-heads"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "drag-node",
                    "Fit map and drag node capturing map-ghost mid-drag",
                    "tap:zoom-fit@0.1 drag:map-node:{mapline:##~Rich~Embedded}>40,140,1.4@0.6",
                    [inv.present("map-ghost"), inv.frame_changed()],
                    snap_offset=1.3,
                    post_hold=1.0,
                ),
            ],
        )
    )

    # ------------------------------------------------------------------
    # 05-board-columns-folds
    # ------------------------------------------------------------------
    flows.append(
        FlowSpec(
            group="05-board-columns-folds",
            id="board-columns-folds-filters",
            title="Board columns: preamble, col selection & menu, column fold/unfold, subtasks, hide-done, tags, swimlanes, solo tag",
            mode="board",
            open_note=OVERFLOW_BOARD_REL,
            left_open=True,
            right_open=False,
            steps=[
                step(
                    "board-initial",
                    "Overflow board initial Columns layout",
                    "hover:1400,860@0.2",
                    [inv.present("board-canvas", "sidebar")],
                    settle=0.7,
                ),
                step(
                    "col-header-select",
                    "Select column header with Up",
                    "key:Up@0.1",
                    [inv.present("board-selection"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "col-context-menu",
                    "Right-click column header for context menu",
                    "rtap:board-head:{col:Next~Up}@0.1",
                    [inv.present("board-col-menu"), inv.inside_viewport("board-col-menu"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "fold-first-col",
                    "Dismiss menu and fold first column to rail ([)",
                    "key:Escape@0.1 key:Home@0.4 key:[@0.7",
                    [inv.absent("board-col-menu"), inv.present("board-folded-col:*"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "fold-second-col",
                    "Fold a second column to rail",
                    "key:Right@0.1 key:[@0.4",
                    [inv.key_count_delta("board-folded-col:", "grow"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "unfold-cols",
                    "Unfold folded columns (])",
                    "key:]@0.1 key:Home@0.4 key:]@0.7",
                    [inv.key_count_delta("board-folded-col:", "shrink"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "preamble-unfold",
                    "Unfold board header preamble",
                    "tap:board-title-fold@0.1",
                    [inv.present("board-title-body"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "preamble-fold",
                    "Fold board header preamble back",
                    "tap:board-title-fold@0.1",
                    [inv.absent("board-title-body"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "subtasks-unfold",
                    "Unfold card subtasks checklist",
                    "tap:board-fold:{card:Realtime~sync}@0.1",
                    [inv.present(r("board-subs:{card:Realtime~sync}")), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "subtasks-fold",
                    "Fold card subtasks checklist back",
                    "tap:board-fold:{card:Realtime~sync}@0.1",
                    [inv.absent(r("board-subs:{card:Realtime~sync}")), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "hide-done",
                    "Toggle Hide Done filter",
                    "tap:board-filter-done@0.1 hover:1400,860@0.4",
                    [inv.present("board-filter-done"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "tags-menu",
                    "Open Tags menu",
                    "tap:board-tags-btn@0.1",
                    [inv.present("board-tags-menu"), inv.inside_viewport("board-tags-menu"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "tags-toggle",
                    "Toggle design tag off and dismiss Tags menu",
                    "tap:board-tag-toggle:design@0.1 key:Escape@0.4",
                    [inv.absent("board-tags-menu"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "swimlanes-on",
                    "Re-enable design tag and switch to Swimlanes view",
                    "tap:board-tags-btn@0.1 tap:board-tag-toggle:design@0.3 key:Escape@0.5 tap:board-swimlanes@0.7 hover:1400,860@1.0",
                    [inv.present("board-lanes-scroll"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "swimlane-fold",
                    "Fold one swimlane",
                    "tap:board-lane-fold:tag:eng@0.1 hover:1400,860@0.4",
                    [inv.present("board-lanes-scroll"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "swimlane-unfold-and-solo",
                    "Unfold swimlane, exit swimlanes, and solo a tag from card",
                    "tap:board-lane-fold:tag:eng@0.1 tap:board-swimlanes@0.4 tap:board-card-tag:{card:Pricing~page}:0@0.8 hover:1400,860@1.1",
                    [inv.present("board-canvas"), inv.absent("board-lanes-scroll"), inv.frame_changed()],
                    settle=0.7,
                ),
            ],
        )
    )

    flows.append(
        FlowSpec(
            group="05-board-columns-folds",
            id="board-long-column-scroll",
            title="Long column (36 cards): vertical scroll down and scroll up movement invariants",
            mode="board",
            open_note=LONG_COLUMN_BOARD_REL,
            left_open=True,
            right_open=False,
            steps=[
                step(
                    "long-initial",
                    "Long column initial top position",
                    "hover:500,500@0.2",
                    [inv.present("board-canvas")],
                    settle=0.7,
                ),
                step(
                    "long-scroll-down",
                    "Scroll down the 36-card column",
                    "scroll:-900,500,500@0.1",
                    [inv.present("board-canvas"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "long-scroll-up",
                    "Scroll back up to top of column",
                    "scroll:900,500,500@0.1",
                    [inv.present("board-canvas"), inv.frame_changed()],
                    settle=0.7,
                ),
            ],
        )
    )

    # ------------------------------------------------------------------
    # 06-board-interactions
    # ------------------------------------------------------------------
    flows.append(
        FlowSpec(
            group="06-board-interactions",
            id="board-sheets-composers-menus-undo",
            title="Board interactions: multi-select, card/col mini-windows, composer, add col, menus, pickers, find, delete+undo",
            mode="board",
            open_note=OVERFLOW_BOARD_REL,
            left_open=True,
            right_open=False,
            steps=[
                step(
                    "delete-card-undo-row",
                    "Delete first selected card showing inline UndoRow",
                    "key:Delete@0.2",
                    [inv.present("board-undo-row", "board-undo-btn")],
                    settle=0.6,
                ),
                step(
                    "click-board-undo",
                    "Click inline Undo button to restore deleted card",
                    "tap:board-undo-btn@0.1",
                    [inv.absent("board-undo-row"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "multi-select",
                    "Multi-select cards with Shift+Down",
                    "key:Down+shift@0.1 key:Down+shift@0.3",
                    [inv.present("board-multi-bar"), inv.inside_viewport("board-multi-bar"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "card-mini-preview",
                    "Clear multi-select and open card mini-window preview (Space)",
                    "key:Escape@0.1 type:_@0.3",
                    [inv.present("card-sheet"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "card-mini-edit",
                    "Switch card mini-window to edit mode (e)",
                    "key:e@0.1",
                    [inv.present("card-sheet-editor"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "card-edit-context-menu",
                    "Right-click inside card editor for context menu",
                    "rtap:card-sheet-editor@0.1",
                    [inv.present("card-sheet-editor", "edit-menu"), inv.inside_viewport("edit-menu"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "col-mini-window",
                    "Close card sheet and open whole column mini-window (Up + Space)",
                    "key:Escape@0.1 key:Escape@0.3 key:Up@0.5 type:_@0.7",
                    [inv.present("card-sheet"), inv.absent("card-sheet-editor"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "new-task-composer-tag",
                    "Close column sheet, open new task composer (c) with #tag autocomplete",
                    "key:Escape@0.1 key:Down@0.3 key:c@0.5 type:Overflow_audit_#des@0.7",
                    [inv.present("board-composer", "ac-pop"), inv.absent("card-sheet"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "add-column-draft",
                    "Cancel composer and open Add Column draft",
                    "key:Escape@0.1 key:Escape@0.3 tap:board-add-column@0.5 type:Verification@0.8",
                    [inv.present("board-new-col"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "card-context-menu",
                    "Cancel column draft and right-click card for context menu",
                    "key:Escape@0.1 rtap:board-card:{card:Pricing~page}@0.4",
                    [inv.present("menu-board-open", "board-card-menu"), inv.inside_viewport("board-card-menu"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "card-menu-move-sub",
                    "Open Move-to submenu from card context menu",
                    "tap:menu-board-move@0.1",
                    [inv.present("menu-board-move-sub"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "quick-move-picker",
                    "Dismiss menu and open Quick Move picker (Shift+M)",
                    "key:Escape@0.1 key:M+shift@0.3",
                    [inv.present("board-move-menu"), inv.inside_viewport("board-move-menu"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "tag-picker",
                    "Close move picker and open Tag picker (t)",
                    "key:Escape@0.1 key:t@0.3",
                    [inv.present("tag-picker"), inv.inside_viewport("tag-picker"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "board-find-match",
                    "Close tag picker and Find matching query on board",
                    "key:Escape@0.1 key:f+cmd@0.3 type:sync@0.5",
                    [inv.present("find-bar"), inv.inside_viewport("find-bar"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "board-find-nomatch",
                    "Type non-matching query in board Find bar",
                    "key:a+cmd@0.1 type:zzzzoverflow@0.3",
                    [inv.present("find-bar"), inv.frame_changed()],
                    settle=0.7,
                ),
            ],
        )
    )

    flows.append(
        FlowSpec(
            group="06-board-interactions",
            id="board-drag-card-and-col",
            title="Board drag interactions: dragging a card (board-slot) and dragging a column (board-col-slot)",
            mode="board",
            open_note=OVERFLOW_BOARD_REL,
            left_open=True,
            right_open=False,
            steps=[
                step(
                    "drag-card",
                    "Drag card across columns showing board-slot",
                    "drag:board-card:{card:Pricing~page}>380,100,1.4@0.2",
                    [inv.present("board-slot")],
                    snap_offset=1.0,
                    post_hold=1.0,
                ),
                step(
                    "drag-column",
                    "Drag column header showing board-col-slot",
                    "drag:board-head:{col:Next~Up}>340,20,1.4@0.2",
                    [inv.present("board-col-slot"), inv.frame_changed()],
                    snap_offset=1.0,
                    post_hold=1.0,
                ),
            ],
        )
    )

    flows.append(
        FlowSpec(
            group="06-board-interactions",
            id="board-empty-state",
            title="Empty Kanban board state with Add Column action",
            mode="board",
            open_note=EMPTY_BOARD_REL,
            left_open=True,
            right_open=False,
            steps=[
                step(
                    "empty-board",
                    "Empty board displays board-empty and board-empty-add",
                    "hover:1400,860@0.2",
                    [inv.present("board-empty", "board-empty-add"), inv.inside_viewport("board-empty-add")],
                    settle=0.7,
                ),
            ],
        )
    )

    # ------------------------------------------------------------------
    # 07-board-all-layouts
    # ------------------------------------------------------------------
    flows.append(
        FlowSpec(
            group="07-board-all-layouts",
            id="board-four-layouts-overflow",
            title="All 4 Board layouts on Overflow board: Columns, Dense, Strips, Lens + swimlanes",
            mode="board",
            open_note=OVERFLOW_BOARD_REL,
            left_open=True,
            right_open=False,
            steps=[
                step(
                    "layout-picker-open",
                    "Open Board layout picker (L) showing all 4 tiles in 2x2 grid",
                    "key:L@0.2",
                    [
                        inv.present(
                            "layouts",
                            "layout-columns",
                            "layout-dense",
                            "layout-strips",
                            "layout-lens",
                        ),
                        inv.inside_viewport("layouts", "layout-card"),
                    ],
                    settle=0.6,
                ),
                step(
                    "layout-dense",
                    "Switch to Dense layout",
                    "tap:layout-dense@0.1",
                    [inv.absent("layouts"), inv.present("board-canvas"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "layout-dense-expand",
                    "Navigate selection in Dense layout to expand focused card",
                    "key:Down@0.1",
                    [inv.present("board-canvas"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "layout-dense-swimlanes",
                    "Toggle Swimlanes in Dense layout",
                    "tap:board-swimlanes@0.1 hover:1400,860@0.4",
                    [inv.present("board-lanes-scroll"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "layout-strips",
                    "Turn off swimlanes and switch to Strips layout",
                    "tap:board-swimlanes@0.1 key:L@0.4 tap:layout-strips@0.7",
                    [inv.absent("layouts", "board-lanes-scroll"), inv.present("board-canvas", "board-strips-stack"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "layout-strips-nav",
                    "Up/Down navigation in Strips layout",
                    "key:Down@0.1 key:Down@0.3",
                    [inv.selection_changed(), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "layout-strips-swimlanes",
                    "Toggle Swimlanes in Strips layout",
                    "tap:board-swimlanes@0.1 hover:1400,860@0.4",
                    [inv.present("board-lane:*"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "layout-lens",
                    "Turn off swimlanes and switch to Lens layout",
                    "tap:board-swimlanes@0.1 key:L@0.4 tap:layout-lens@0.7",
                    [inv.absent("layouts"), inv.present("board-canvas"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "layout-lens-shift",
                    "Shift column focus Right in Lens layout",
                    "key:Right@0.1 key:Right@0.4",
                    [inv.present("board-canvas"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "layout-lens-swimlanes",
                    "Toggle Swimlanes in Lens layout",
                    "tap:board-swimlanes@0.1 hover:1400,860@0.4",
                    [inv.present("board-lanes-scroll"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "layout-columns-back",
                    "Exit swimlanes and return to Columns layout",
                    "tap:board-swimlanes@0.1 key:L@0.4 tap:layout-columns@0.7",
                    [inv.absent("layouts", "board-lanes-scroll"), inv.present("board-canvas"), inv.frame_changed()],
                    settle=0.8,
                ),
            ],
        )
    )

    # ------------------------------------------------------------------
    # 08-canvas-studio
    # ------------------------------------------------------------------
    flows.append(
        FlowSpec(
            group="08-canvas-studio",
            id="canvas-overflow-studio",
            title="Infinite Canvas studio: minimap, toolbar tools, card selection, zoom, pan, step-in, menus, Story Path, find",
            mode="preview",
            open_note="Welcome.md",
            left_open=True,
            right_open=False,
            steps=[
                step(
                    "canvas-initial",
                    "Open Overflow studio.canvas from sidebar with minimap and toolbar",
                    "tap:canvas:Canvases|Overflow%20studio.canvas@0.2",
                    [inv.present("canvas-stage", "canvas-toolbar", "canvas-overview", "canvas-card:ov_preview")],
                    settle=1.0,
                ),
                step(
                    "toolbar-tools",
                    "Click Hand tool on canvas toolbar",
                    "tap:canvas-tool-hand@0.1",
                    [inv.present("canvas-toolbar"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "pan-movement",
                    "Pan canvas via hand drag and verify card moves",
                    "drag:760,460>120,60,0.4@0.1",
                    [inv.moved("canvas-card:ov_preview", axis="x", direction="pos", min_delta=20.0), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "select-card",
                    "Switch back to Select tool and click preview card (ports + format bar)",
                    "tap:canvas-tool-select@0.1 tap:canvas-card:ov_preview@0.4",
                    [inv.present("canvas-port-ov_preview-n", "canvas-format-bar"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "zoom-hud",
                    "Zoom out then zoom in via HUD controls",
                    "tap:canvas-zoom-out@0.1 tap:canvas-zoom-out@0.3",
                    [inv.present("canvas-zoom-pct"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "zoom-reset",
                    "Reset canvas zoom to 100% and fit view",
                    "tap:canvas-zoom-pct@0.1 key:0+cmd@0.4",
                    [inv.present("canvas-zoom-pct"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "step-into-card",
                    "Step into selected live card (Enter)",
                    "tap:canvas-card:ov_preview@0.1 key:Enter@0.4",
                    [inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "step-out-card",
                    "Step back out to canvas (Esc)",
                    "key:Escape@0.1",
                    [inv.present("canvas-stage"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "card-context-menu",
                    "Right-click card for canvas-card-menu",
                    "rtap:canvas-card:ov_preview@0.1",
                    [inv.present("canvas-card-menu"), inv.inside_viewport("canvas-card-menu"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "empty-context-menu",
                    "Dismiss card menu and right-click empty space for canvas-empty-menu",
                    "key:Escape@0.1 rtap:270,860@0.3",
                    [inv.present("canvas-empty-menu"), inv.inside_viewport("canvas-empty-menu"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "edge-context-menu",
                    "Dismiss empty menu and right-click labeled Story Path edge",
                    "key:Escape@0.1 rtap:canvas-edge-label:ov_e1@0.3",
                    [inv.present("canvas-edge-menu"), inv.inside_viewport("canvas-edge-menu"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "story-path-inspector",
                    "Dismiss edge menu and open Story Path inspector (toggle-right)",
                    "key:Escape@0.1 tap:toggle-right@0.3",
                    [inv.present("canvas-panel"), inv.inside_viewport("canvas-panel"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "story-path-play",
                    "Launch Story Path Play HUD (Ctrl+Shift+P)",
                    "key:p+cmd+shift@0.1",
                    [inv.present("canvas-play-hud"), inv.inside_viewport("canvas-play-hud"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "story-path-step-next",
                    "Advance Story Path to next card (Right)",
                    "key:Right@0.1",
                    [inv.present("canvas-play-hud"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "canvas-find",
                    "Exit Story Path Play HUD and open Canvas Find (Ctrl+F)",
                    "key:Escape@0.1 key:f+cmd@0.4 type:Overflow@0.6",
                    [inv.absent("canvas-play-hud"), inv.present("canvas-find-bar"), inv.inside_viewport("canvas-find-bar"), inv.frame_changed()],
                    settle=0.7,
                ),
            ],
        )
    )

    # ------------------------------------------------------------------
    # 09-sidebar-outline-tabs
    # ------------------------------------------------------------------
    flows.append(
        FlowSpec(
            group="09-sidebar-outline-tabs",
            id="sidebar-tree-menus-tabs-trash",
            title="Sidebar with overflowing names: switcher, sort, fold/unfold, menus, pin, delete+undo, tabs, search, tags, trash, outline, collapse",
            mode="preview",
            open_note=LONG_NOTE_REL,
            left_open=True,
            right_open=False,
            steps=[
                step(
                    "sidebar-initial",
                    "Sidebar showing overflowing folder and document titles",
                    "hover:1400,860@0.2",
                    [inv.present("sidebar", "vault-switcher", "notes-sort")],
                    settle=0.7,
                ),
                step(
                    "vault-switcher-menu",
                    "Open folder switcher menu",
                    "tap:vault-switcher@0.1",
                    [inv.present("vault-menu"), inv.inside_viewport("vault-menu"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "sort-menu",
                    "Close switcher and open note sort menu",
                    "key:Escape@0.1 tap:notes-sort@0.3",
                    [inv.present("sort-menu"), inv.inside_viewport("sort-menu"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "sort-pick",
                    "Change note sort order",
                    "tap:menu-sort-modified@0.1",
                    [inv.absent("sort-menu"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "tree-expand-boards",
                    "Expand Boards folder in tree (file count grows)",
                    "tap:dir:Boards@0.1",
                    [inv.key_count_delta("file:", "grow"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "tree-collapse-boards",
                    "Collapse Boards folder in tree (file count shrinks)",
                    "tap:dir:Boards@0.1",
                    [inv.key_count_delta("file:", "shrink"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "folder-context-menu",
                    "Right-click Journal folder for folder menu",
                    "rtap:dir:Journal@0.1",
                    [inv.present("tree-menu", "menu-rename-folder"), inv.inside_viewport("tree-menu"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "new-folder-box",
                    "Select New folder here from folder menu",
                    "tap:200,434@0.1",
                    [inv.present("new-folder-box"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "note-context-menu",
                    "Cancel new folder and right-click Welcome.md for note context menu",
                    "key:Escape@0.1 rtap:file:Welcome.md@0.3",
                    [inv.present("tree-menu", "menu-pin-note"), inv.inside_viewport("tree-menu"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "note-export-submenu",
                    "Hover Export submenu",
                    "hover:menu-export@0.1",
                    [inv.present("menu-export-sub"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "note-move-submenu",
                    "Hover Move-to submenu",
                    "hover:menu-move-folder@0.1",
                    [inv.present("menu-move-folder-sub"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "pin-note",
                    "Click Pin note to show pinned section",
                    "tap:menu-pin-note@0.1",
                    [inv.absent("tree-menu"), inv.present("pinned-section"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "delete-note-undo-row",
                    "Delete Welcome.md showing inline UndoRow + toast",
                    "rtap:file:Welcome.md@0.1 tap:menu-delete-note@0.4",
                    [inv.present("side-undo-row", "toast-undo"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "undo-delete-note",
                    "Click inline Undo to restore Welcome.md",
                    "tap:side-undo-btn@0.1",
                    [inv.absent("side-undo-row"), inv.present("file:Welcome.md"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "open-tabs-dropdown",
                    "Open second note and click top-bar tabs dropdown",
                    "tap:file:Welcome.md@0.1 tap:tabs-menu-btn@0.5",
                    [inv.present("tabs-menu"), inv.inside_viewport("tabs-menu"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "sidebar-search-results",
                    "Dismiss tabs menu, open sidebar search, and search overflow",
                    "key:Escape@0.1 tap:side-search-btn@0.3 type:overflow@0.6",
                    [inv.present("search", "results"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "sidebar-search-nomatch",
                    "Search for non-matching string",
                    "key:a+cmd@0.1 type:zzzzoverflow@0.3",
                    [inv.present("search"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "sidebar-tags",
                    "Close search and open sidebar Tags view",
                    "key:Escape@0.1 key:Escape@0.3 tap:foot-tags@0.5",
                    [inv.present("sec-tags"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "trash-modal",
                    "Return to notes, delete Welcome.md, open Trash modal",
                    "tap:foot-tags@0.1 rtap:file:Welcome.md@0.4 tap:menu-delete-note@0.7 tap:foot-trash@1.1",
                    [inv.present("trash-dialog", "trash-restore:Welcome.md"), inv.inside_viewport("trash-dialog"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "trash-restore-inline-undo",
                    "Restore Welcome.md from Trash showing inline draining UndoRow",
                    "tap:trash-restore:Welcome.md@0.1",
                    [inv.present("trash-undo-row:*", "trash-undo-btn:*"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "trash-undo-click",
                    "Click Trash inline Undo to move Welcome.md back to Trash",
                    "tap:trash-undo-btn:1@0.1",
                    [inv.absent("trash-undo-row:*"), inv.present("trash-restore:Welcome.md"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "outline-dock-and-filter",
                    "Close Trash, toggle right outline, filter headings",
                    "key:Escape@0.1 tap:toggle-right@0.4 tap:outline-filter-btn@0.7 type:Wide@1.0",
                    [inv.absent("trash-dialog"), inv.present("outline", "outline-filter-box"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "sidebar-collapse",
                    "Collapse left sidebar",
                    "tap:toggle-left@0.1",
                    [inv.absent("sidebar"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "sidebar-expand",
                    "Expand left sidebar back",
                    "tap:toggle-left@0.1",
                    [inv.present("sidebar"), inv.frame_changed()],
                    settle=0.6,
                ),
            ],
        )
    )

    flows.append(
        FlowSpec(
            group="09-sidebar-outline-tabs",
            id="sync-conflict-diff",
            title="Sync conflict banner and inline conflict diff view",
            mode="preview",
            open_note=CONFLICT_NOTE_REL,
            left_open=True,
            right_open=False,
            steps=[
                step(
                    "conflict-banner",
                    "Open conflict sibling showing conflict-banner",
                    "hover:1400,860@0.2",
                    [inv.present("conflict-banner"), inv.inside_viewport("conflict-banner")],
                    settle=0.7,
                ),
                step(
                    "conflict-diff-view",
                    "Click Compare/Diff to open conflict-diff-view",
                    "tap:conflict-diff@0.1",
                    [inv.present("conflict-diff-view"), inv.frame_changed()],
                    settle=0.7,
                ),
            ],
        )
    )

    # ------------------------------------------------------------------
    # 10-overlays-dialogs-lock
    # ------------------------------------------------------------------
    flows.append(
        FlowSpec(
            group="10-overlays-dialogs-lock",
            id="palette-switcher-rename-help",
            title="Command palette scopes/results/no-match/move, inline rename, quick switcher, help shortcuts sheet",
            mode="preview",
            open_note=LONG_NOTE_REL,
            left_open=True,
            right_open=False,
            steps=[
                step(
                    "palette-open",
                    "Open Command Palette (Ctrl+K)",
                    "key:k+cmd@0.2",
                    [inv.present("pal-layer"), inv.inside_viewport("pal-layer")],
                    settle=0.6,
                ),
                step(
                    "palette-tab-scopes",
                    "Cycle Command Palette scopes with Tab",
                    "key:Tab@0.1 key:Tab@0.3",
                    [inv.present("pal-layer"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "palette-results",
                    "Filter Command Palette with matching query",
                    "key:Tab@0.1 type:overflow@0.3",
                    [inv.present("pal-layer", "pal-items"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "palette-nomatch",
                    "Filter Command Palette with non-matching query",
                    "key:a+cmd@0.1 type:zzzzoverflow@0.3",
                    [inv.present("pal-layer"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "palette-move-folder",
                    "Invoke Move to folder picker from Command Palette",
                    "key:a+cmd@0.1 type:Move_to_folder@0.3 key:Enter@1.0",
                    [inv.present("pal-layer", "pal-items"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "rename-note-inline",
                    "Dismiss Move picker and invoke inline Rename note",
                    "key:Escape@0.1 key:k+cmd@0.3 type:Rename_note@0.5 key:Enter@1.2",
                    [inv.present("rename-box"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "quick-switcher",
                    "Cancel rename and open Quick Switcher (Ctrl+Shift+O)",
                    "key:Escape@0.1 key:o+cmd+shift@0.3",
                    [inv.present("pal-layer"), inv.inside_viewport("pal-layer"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "help-sheet",
                    "Close Quick Switcher and open Help shortcuts sheet (F1)",
                    "key:Escape@0.1 key:F1@0.3",
                    [inv.present("help-card"), inv.inside_viewport("help-card"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "help-filter",
                    "Filter Help shortcuts sheet by typing tab",
                    "type:tab@0.1",
                    [inv.present("help-card"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "help-close",
                    "Clear Help filter and dismiss Help sheet with Esc Esc",
                    "key:Escape@0.1 key:Escape@0.3",
                    [inv.absent("help-card"), inv.frame_changed()],
                    settle=0.5,
                ),
            ],
        )
    )

    flows.append(
        FlowSpec(
            group="10-overlays-dialogs-lock",
            id="lock-note-lifecycle",
            title="Note encryption lock lifecycle: set password, lock panel, unlock, lock menu, change/remove password",
            mode="preview",
            open_note="Welcome.md",
            left_open=True,
            right_open=False,
            realtime=True,
            steps=[
                step(
                    "lock-dialog-open",
                    "Open Set Note Password dialog (Ctrl+Alt+L)",
                    "key:l+cmd+alt@0.2",
                    [inv.present("lock-dialog", "lock-pass", "lock-repeat"), inv.inside_viewport("lock-dialog")],
                    settle=0.6,
                ),
                step(
                    "lock-set-and-lock",
                    "Set password and lock the note showing lock-panel",
                    "tap:lock-pass@0.1 paste:hunter22@0.3 tap:lock-repeat@0.6 paste:hunter22@0.8 key:Enter@1.1 key:l+cmd+alt@14.0",
                    [inv.present("lock-panel", "unlock-pass"), inv.frame_changed()],
                    settle=1.0,
                ),
                step(
                    "lock-unlock",
                    "Unlock note by pasting password into lock-panel",
                    "tap:unlock-pass@0.1 paste:hunter22@0.3 key:Enter@0.6",
                    [inv.absent("lock-panel"), inv.present("doc-col"), inv.frame_changed()],
                    settle=12.0,
                ),
                step(
                    "lock-context-menu",
                    "Right-click unlocked locked note showing menu-lock-now",
                    "rtap:file:Welcome.md@0.1",
                    [inv.present("menu-lock-now", "menu-change-pass", "menu-remove-pass"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "lock-change-dialog",
                    "Open Change Password dialog",
                    "tap:menu-change-pass@0.1",
                    [inv.present("lock-dialog"), inv.inside_viewport("lock-dialog"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "lock-remove-dialog",
                    "Cancel change password and open Remove Password dialog",
                    "key:Escape@0.1 rtap:file:Welcome.md@0.3 tap:menu-remove-pass@0.6",
                    [inv.present("remove-pass-dialog"), inv.frame_changed()],
                    settle=0.6,
                ),
            ],
        )
    )

    # ------------------------------------------------------------------
    # 11-settings
    # ------------------------------------------------------------------
    flows.append(
        FlowSpec(
            group="11-settings",
            id="settings-all-sections",
            title="Settings modal walking all 6 sections: Appearance, Editor, Files, Sync, MCP, Shortcuts",
            mode="preview",
            open_note=LONG_NOTE_REL,
            left_open=True,
            right_open=False,
            steps=[
                step(
                    "settings-appearance",
                    "Open Settings (Ctrl+,) on Appearance section",
                    "key:,+cmd@0.2",
                    [inv.present("set-nav", "swatches", "appearance"), inv.inside_viewport("set-nav")],
                    settle=0.7,
                ),
                step(
                    "appearance-swatch-and-font-picker",
                    "Scroll down, click Green accent swatch, and expand system font picker",
                    "scroll:-500,820,450@0.1 tap:accent-green@0.5 scroll:-500,820,450@0.8 tap:prev-sys-font-toggle@1.2",
                    [inv.present("prev-sys-font-panel"), inv.frame_changed()],
                    settle=2.0,
                ),
                step(
                    "settings-editor",
                    "Switch to Editor settings section",
                    "tap:nav-Editor@0.1",
                    [inv.present("editor-set"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "settings-files",
                    "Switch to Files & links settings section",
                    "tap:nav-Files%20&%20links@0.1",
                    [inv.present("files-set"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "settings-sync",
                    "Switch to Sync & backup settings section",
                    "tap:nav-Sync%20&%20backup@0.1",
                    [inv.present("providers"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "settings-mcp",
                    "Switch to MCP settings section",
                    "tap:nav-MCP@0.1",
                    [inv.present("mcp-set"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "settings-shortcuts",
                    "Switch to Shortcuts settings section",
                    "tap:nav-Shortcuts@0.1",
                    [inv.present("keys-search"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "settings-shortcuts-rebind",
                    "Search shortcuts for find and enter key capture mode",
                    "tap:keys-search@0.1 type:find@0.3 scroll:-350,820,450@0.7 tap:key-edit-board.find@1.1",
                    [inv.present("keys-search"), inv.frame_changed()],
                    settle=0.7,
                ),
            ],
        )
    )

    # ------------------------------------------------------------------
    # 12-attachments
    # ------------------------------------------------------------------
    flows.append(
        FlowSpec(
            group="12-attachments",
            id="attachments-gallery-flow",
            title="Attachments gallery: filter/unlinked overflow, sort, tile menu, inspector, lightbox, find, help, zen",
            mode="preview",
            open_note="Welcome.md",
            left_open=True,
            right_open=False,
            steps=[
                step(
                    "gallery-open",
                    "Open Attachments gallery from sidebar",
                    "tap:dir:Attachments@0.2",
                    [inv.present("att-gallery")],
                    settle=0.9,
                ),
                step(
                    "filter-menu",
                    "Open Attachments filter menu",
                    "tap:att-filter-btn@0.1",
                    [inv.present("att-filter-menu"), inv.inside_viewport("att-filter-menu"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "filter-unlinked",
                    "Filter to Unlinked attachments showing overflowing filename",
                    "tap:att-filter-unlinked@0.1",
                    [inv.absent("att-filter-menu"), inv.present("att-unlinked-bar"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "filter-all",
                    "Return filter to All attachments",
                    "tap:att-filter-btn@0.1 tap:att-filter-all@0.4",
                    [inv.absent("att-unlinked-bar"), inv.present("att-gallery"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "sort-menu",
                    "Open Attachments sort dropdown",
                    "tap:att-sort-btn@0.1",
                    [inv.present("att-sort-menu"), inv.inside_viewport("att-sort-menu"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "tile-context-menu",
                    "Dismiss sort menu and right-click chart.png tile",
                    "key:Escape@0.1 rtap:att-tile:Attachments|chart.png@0.3",
                    [inv.present("menu-att-open"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "inspector-sidebar",
                    "Dismiss menu, select chart.png tile showing inspector backlinks & details",
                    "key:Escape@0.1 tap:att-tile:Attachments|chart.png@0.3",
                    [inv.present("insp-body", "insp-details"), inv.inside_viewport("insp-body"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "inspector-toggle-off",
                    "Toggle Attachments inspector sidebar closed via toggle-right",
                    "tap:toggle-right@0.1",
                    [inv.absent("insp-body"), inv.frame_changed()],
                    settle=0.5,
                ),
                step(
                    "gallery-lightbox",
                    "Open attachment in Lightbox (Space)",
                    "tap:att-tile:Attachments|chart.png@0.1 type:_@0.4",
                    [inv.present("lightbox-*"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "gallery-find",
                    "Close lightbox and search gallery (Ctrl+F)",
                    "key:Escape@0.1 key:f+cmd@0.3 type:extremely@0.5",
                    [inv.absent("lightbox-*"), inv.present("att-gallery", "find-*"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "gallery-help",
                    "Close find and open gallery Help sheet (F1)",
                    "key:Escape@0.1 key:F1@0.3",
                    [inv.present("help-card"), inv.inside_viewport("help-card"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "gallery-zen",
                    "Close help and enter Zen gallery (Ctrl+.)",
                    "key:Escape@0.1 key:.+cmd@0.3",
                    [inv.absent("help-card", "sidebar"), inv.present("att-gallery"), inv.frame_changed()],
                    settle=0.7,
                ),
            ],
        )
    )

    # ------------------------------------------------------------------
    # 13-zen-note-welcome-components-dark
    # ------------------------------------------------------------------
    flows.append(
        FlowSpec(
            group="13-zen-note-welcome-components-dark",
            id="zen-across-modes",
            title="Zen mode across Source, Preview, Map, Board with edge chrome hovers and selection mini-bars",
            mode="source",
            open_note=OVERFLOW_BOARD_REL,
            left_open=True,
            right_open=False,
            steps=[
                step(
                    "zen-source",
                    "Enter Zen mode in Source view",
                    "key:.+cmd@0.2",
                    [inv.absent("sidebar"), inv.present("editor", "focus-hint-pill")],
                    settle=0.7,
                ),
                step(
                    "zen-source-selection-bar",
                    "Select text in Zen Source showing floating selection mini-bar",
                    "tap:editor@0.1 key:End+cmd@0.3 key:Left@0.4 key:Left+shift@0.5 key:Left+shift@0.55 key:Left+shift@0.6 key:Left+shift@0.65 key:Left+shift@0.7",
                    [inv.present("sel-bar-bold"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "zen-hover-top-left",
                    "Hover top-left edge in Zen mode to reveal zen-left-bar",
                    "hover:40,16@0.1",
                    [inv.present("zen-left-bar"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "zen-hover-top-right",
                    "Hover top-right edge in Zen mode to reveal zen-actions",
                    "hover:720,16@0.1",
                    [inv.present("zen-actions"), inv.frame_changed()],
                    settle=0.6,
                ),
                step(
                    "zen-preview",
                    "Switch to Zen Preview mode (Ctrl+P) and scroll to top",
                    "key:p+cmd@0.1 scroll:3000,720,450@0.4 hover:1400,860@0.7",
                    [inv.absent("sidebar"), inv.present("doc-col"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "zen-preview-selection-bar",
                    "Drag-select text in Zen Preview showing floating selection mini-bar",
                    "drag:480,300>180,0,0.25@0.1",
                    [inv.present("sel-bar-copy-md"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "zen-map",
                    "Switch to Zen Mind map mode (Ctrl+M) and reveal top-right actions",
                    "key:m+cmd@0.1 hover:720,16@0.6",
                    [inv.absent("sidebar"), inv.present("map-canvas", "zen-actions"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "zen-board",
                    "Switch to Zen Board mode (k) and reveal top-left bar",
                    "key:k@0.1 hover:40,16@0.6",
                    [inv.absent("sidebar"), inv.present("board-canvas", "zen-left-bar"), inv.frame_changed()],
                    settle=0.8,
                ),
            ],
        )
    )

    flows.append(
        FlowSpec(
            group="13-zen-note-welcome-components-dark",
            id="note-mode-shelf",
            title="Note mode (--scene note) with Open shelf switching Source, Edit, Preview, Map, Board",
            mode="source",
            open_note=OVERFLOW_BOARD_REL,
            left_open=True,
            right_open=False,
            scene="note",
            steps=[
                step(
                    "note-source",
                    "Note mode in Source view with sidebar Open shelf",
                    "hover:1400,860@0.2",
                    [inv.present("sidebar", "shelf", "editor")],
                    settle=0.7,
                ),
                step(
                    "note-edit",
                    "Switch Note mode to Edit view",
                    "tap:mode-menu-btn@0.1 tap:mode-edit@0.4",
                    [inv.present("sidebar", "shelf", "doc-col"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "note-preview",
                    "Switch Note mode to Preview view",
                    "tap:mode-menu-btn@0.1 tap:mode-preview@0.4 key:Escape@0.7",
                    [inv.present("sidebar", "shelf", "doc-col"), inv.absent("layouts"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "note-map",
                    "Switch Note mode to Map view",
                    "tap:mode-menu-btn@0.1 tap:mode-map@0.4 key:Escape@0.7",
                    [inv.present("sidebar", "shelf", "map-canvas"), inv.absent("layouts"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "note-board",
                    "Switch Note mode to Board view",
                    "tap:mode-menu-btn@0.1 tap:mode-board@0.4 key:Escape@0.7",
                    [inv.present("sidebar", "shelf", "board-canvas"), inv.absent("layouts"), inv.frame_changed()],
                    settle=0.8,
                ),
            ],
        )
    )

    flows.append(
        FlowSpec(
            group="13-zen-note-welcome-components-dark",
            id="welcome-screen",
            title="Welcome screen: initial state, Create folder input, Cancel back",
            mode="preview",
            open_note=None,
            left_open=True,
            right_open=False,
            scene="welcome",
            steps=[
                step(
                    "welcome-initial",
                    "Welcome screen initial view",
                    "hover:1400,860@0.2",
                    [inv.present("welcome", "create"), inv.inside_viewport("create")],
                    settle=0.7,
                ),
                step(
                    "welcome-create-open",
                    "Tap Create folder to open new-vault-box",
                    "tap:create@0.1 type:My_Overflow_Notes@0.4",
                    [inv.present("new-vault-box", "new-vault", "cancel"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "welcome-create-cancel",
                    "Tap Cancel to return to initial Welcome actions",
                    "tap:cancel@0.1",
                    [inv.absent("new-vault-box"), inv.present("create"), inv.frame_changed()],
                    settle=0.6,
                ),
            ],
        )
    )

    flows.append(
        FlowSpec(
            group="13-zen-note-welcome-components-dark",
            id="component-gallery",
            title="Component Gallery (--scene components): theme toggles, segmented control, search input",
            mode="preview",
            open_note=None,
            left_open=True,
            right_open=False,
            scene="components",
            steps=[
                step(
                    "gallery-initial",
                    "Component Gallery initial view",
                    "hover:1400,860@0.2",
                    [inv.present("gallery-root", "gallery-seg-sm-1", "gallery-search-input")],
                    settle=0.8,
                ),
                step(
                    "gallery-search",
                    "Type into gallery search input and edit input",
                    "tap:gallery-search-input@0.1 type:Overflow_specimen@0.3",
                    [inv.present("gallery-root"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "gallery-scroll-mid",
                    "Scroll Component Gallery down to badges, keycaps, and controls",
                    "scroll:-700,720,450@0.1",
                    [inv.present("gallery-root"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "gallery-scroll-bottom",
                    "Scroll Component Gallery further down to popups and diff view",
                    "scroll:-900,720,450@0.1",
                    [inv.present("gallery-root"), inv.frame_changed()],
                    settle=0.7,
                ),
            ],
        )
    )

    flows.append(
        FlowSpec(
            group="13-zen-note-welcome-components-dark",
            id="dark-theme-pass",
            title="Dark ink theme pass across Source, Preview, Map, Board, and Canvas at 1440x900 1-bit B&W",
            mode="source",
            open_note=OVERFLOW_BOARD_REL,
            left_open=True,
            right_open=False,
            settings=dict(DARK_INK),
            steps=[
                step(
                    "dark-source",
                    "Dark theme: Source view on overflowing board markdown",
                    "hover:1400,860@0.2",
                    [inv.present("editor", "sidebar")],
                    settle=0.7,
                ),
                step(
                    "dark-preview",
                    "Dark theme: Preview view",
                    "tap:mode-menu-btn@0.1 tap:mode-preview@0.4 key:Escape@0.7",
                    [inv.present("doc-col"), inv.absent("layouts"), inv.frame_changed()],
                    settle=0.7,
                ),
                step(
                    "dark-map",
                    "Dark theme: Mind map view",
                    "tap:mode-menu-btn@0.1 tap:mode-map@0.4 key:Escape@0.7",
                    [inv.present("map-canvas"), inv.absent("layouts"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "dark-board",
                    "Dark theme: Board view",
                    "tap:mode-menu-btn@0.1 tap:mode-board@0.4 key:Escape@0.7",
                    [inv.present("board-canvas"), inv.absent("layouts"), inv.frame_changed()],
                    settle=0.8,
                ),
                step(
                    "dark-canvas",
                    "Dark theme: Infinite Canvas view",
                    "tap:canvas:Canvases|Overflow%20studio.canvas@0.1",
                    [inv.present("canvas-stage"), inv.frame_changed()],
                    settle=0.9,
                ),
            ],
        )
    )

    return flows
