#!/usr/bin/env python3
"""Deterministic $0, <1s geometric layout, grid, symmetry, overflow, and overlap analyzer.

Operates directly on Tarn's post-layout Rune element trees (`tree.json`) captured for
every flow step:
  1. Subpixel (`0.5 pt`) & `4 pt` grid alignment on primary chrome and interactive controls
  2. Symmetry checks (centered reading column, centered modals, single-row bar/banner padding)
  3. Parent-bounds & text-ink overflow checks (`rect` & `inkBounds` vs parent/viewport)
  4. Sibling 2D bounding-box collisions (cards, pills, nodes, row children, sidenotes)
  5. Floating overlay collisions (toasts, selection mini-bars, autocomplete, tooltips, Zen bars)

Can run inline inside `tools/flow_walker.py` (zero extra disk I/O) or standalone over a
directory containing `.tree.json` files:
    python3 tools/flow_walker_pkg/analyzer.py /tmp/tarn-flows-...
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any, Dict, List, Optional, Sequence, Set, Tuple

Tree = List[Dict[str, Any]]
Rect = Tuple[float, float, float, float]  # x, y, w, h

INTERACTIVE_ROLES = frozenset(
    {
        "button",
        "switch",
        "checkbox",
        "textbox",
        "searchbox",
        "menuitem",
        "menuitemcheckbox",
        "menuitemradio",
        "tab",
        "radio",
        "option",
        "kbd",
    }
)

CHROME_GRID_KEYS = frozenset(
    {
        "titlebar",
        "left-zone",
        "right-zone",
        "toggle-left",
        "toggle-right",
        "vault-switcher",
        "side-search-btn",
        "new-note",
        "notes-sort",
        "mode-menu-btn",
        "sidebar",
        "outline",
        "toolbar",
        "find-bar",
        "conflict-banner",
        "zen-left-bar",
        "zen-actions",
        "focus-hint-pill",
        "canvas-toolbar",
        "canvas-overview",
        "map-zoom-hud",
    }
)

MODAL_KEYS = frozenset(
    {
        "settings-frame",
        "pal-layer",
        "help-card",
        "lock-dialog",
        "remove-pass-dialog",
        "sheet-card",
        "card-sheet",
        "table-modal-card",
        "mermaid-modal-card",
        "tag-picker",
    }
)

FLOATING_OVERLAY_KEYS = frozenset(
    {
        "toast",
        "sel-minibar",
        "ac-pop",
        "bloom-card",
        "zen-left-bar",
        "zen-actions",
        "canvas-play-hud",
        "canvas-find-bar",
    }
)

OVERLAY_CONFLICT_TARGETS = frozenset(
    {
        "tree-menu",
        "vault-menu",
        "edit-menu",
        "node-menu",
        "board-card-menu",
        "board-col-menu",
        "board-tags-menu",
        "tabs-menu",
        "sort-menu",
        "att-menu",
        "canvas-card-menu",
        "canvas-empty-menu",
        "canvas-edge-menu",
        "board-composer",
        "board-title-row",
        "att-row:0",
    }
)

SIBLING_COLLISION_PREFIXES = (
    "board-card:",
    "board-head:",
    "board-folded-col:",
    "map-node:",
    "att-tile:",
    "sidenote:",
)

SINGLE_ROW_SYMMETRY_KEYS = frozenset(
    {
        "titlebar",
        "side-head",
        "conflict-banner",
        "att-unlinked-bar",
        "sheet-header",
        "set-head",
        "board-tags-menu",
        "find-bar",
    }
)

SEV_RANK = {"P0": 0, "P1": 1, "P2": 2}


@dataclass
class GeometryIssue:
    severity: str
    category: str
    check: str
    key: str
    flow_id: str
    step_id: str
    screenshot: Optional[str]
    message: str
    magnitude_pt: float
    metrics: Dict[str, Any] = field(default_factory=dict)


def _normalize_key(key: str) -> str:
    """Collapse dynamic instance suffixes (`board-card:42` -> `board-card:*`) for deduplication."""
    if ":" in key:
        head, tail = key.split(":", 1)
        if tail.isdigit() or "|" in tail or head in (
            "board-card",
            "board-head",
            "board-folded-col",
            "board-fold",
            "board-subs",
            "board-lane",
            "board-lane-fold",
            "board-card-title",
            "board-card-more",
            "map-node",
            "map-card",
            "file",
            "dir",
            "canvas",
            "att-tile",
            "att-name",
            "att-name-wrap",
            "sidenote",
            "insp-detail",
            "insp-val",
            "canvas-card",
            "canvas-edge-label",
            "canvas-port",
            "pin-btn",
            "page-img",
            "table-frame",
            "mermaid-card",
            "tab-page",
        ):
            return f"{head}:*"
    return re.sub(r"\b\d+\b", "*", key)


def _rect_of(el: Dict[str, Any]) -> Optional[Rect]:
    r = el.get("rect")
    if isinstance(r, list) and len(r) == 4:
        x, y, w, h = (float(v) for v in r)
        if w > 0.0 and h > 0.0:
            return (x, y, w, h)
    return None


def _ink_rect_of(el: Dict[str, Any]) -> Optional[Rect]:
    r = el.get("inkBounds")
    if isinstance(r, list) and len(r) == 4:
        x, y, w, h = (float(v) for v in r)
        if w > 0.0 and h > 0.0:
            return (x, y, w, h)
    return None


def _intersect(a: Rect, b: Rect) -> Tuple[float, float]:
    ox = min(a[0] + a[2], b[0] + b[2]) - max(a[0], b[0])
    oy = min(a[1] + a[3], b[1] + b[3]) - max(a[1], b[1])
    return (max(0.0, ox), max(0.0, oy))


def _visible_elements(els: Tree, viewport: Tuple[int, int]) -> Tuple[List[Dict[str, Any]], Dict[str, Rect], Dict[str, List[Dict[str, Any]]]]:
    """Filter out hidden subtrees (`opacity <= 0.001`), compute active ancestor clip rects,
    and build parent -> direct visible children adjacency."""
    vw, vh = float(viewport[0]), float(viewport[1])
    hidden_prefixes: List[str] = []
    clip_by_path: Dict[str, Rect] = {}
    visible: List[Dict[str, Any]] = []
    children_by_parent: Dict[str, List[Dict[str, Any]]] = {}

    for el in els:
        path = el.get("path") or ""
        if any(path == hp or path.startswith(hp + "/") for hp in hidden_prefixes):
            continue
        if float(el.get("opacity", 1.0)) <= 0.001 or float(el.get("layerOpacity", 1.0)) <= 0.001:
            hidden_prefixes.append(path)
            continue

        parent = path.rsplit("/", 1)[0] if "/" in path else ""
        pclip = clip_by_path.get(parent, (0.0, 0.0, vw, vh))
        r = _rect_of(el)
        if el.get("clips") and r is not None:
            nx0 = max(pclip[0], r[0])
            ny0 = max(pclip[1], r[1])
            nx1 = min(pclip[0] + pclip[2], r[0] + r[2])
            ny1 = min(pclip[1] + pclip[3], r[1] + r[3])
            clip_by_path[path] = (nx0, ny0, max(0.0, nx1 - nx0), max(0.0, ny1 - ny0))
        else:
            clip_by_path[path] = pclip

        visible.append(el)
        if parent:
            children_by_parent.setdefault(parent, []).append(el)

    return visible, clip_by_path, children_by_parent


def _in_clip(r: Rect, clip: Rect) -> bool:
    ox, oy = _intersect(r, clip)
    return ox > 1.0 and oy > 1.0


def _check_subpixel_and_grid(
    visible: List[Dict[str, Any]],
    flow_id: str,
    step_id: str,
    screenshot: Optional[str],
) -> List[GeometryIssue]:
    issues: List[GeometryIssue] = []
    for el in visible:
        key = el.get("key") or ""
        if key not in CHROME_GRID_KEYS:
            continue
        if key == "toolbar" and el.get("role") != "toolbar":
            continue
        r = _rect_of(el)
        if not r:
            continue
        x, y, w, h = r
        # Tarn's design grid uses 0.5 pt (`1 physical px` at 2x Retina) hairlines (`border::HAIRLINE`),
        # so integer and exact half-point coordinates are on-grid; flag genuine sub-physical-pixel drift.
        fx = abs(x * 2.0 - round(x * 2.0)) * 0.5
        fy = abs(y * 2.0 - round(y * 2.0)) * 0.5
        if fx >= 0.12 or fy >= 0.12:
            mag = max(fx, fy)
            issues.append(
                GeometryIssue(
                    severity="P2",
                    category="grid",
                    check="subpixel_offset",
                    key=key,
                    flow_id=flow_id,
                    step_id=step_id,
                    screenshot=screenshot,
                    message=f"{key} sits off the 0.5pt Retina pixel grid at ({x:.2f}, {y:.2f}) — {mag:.2f}pt drift",
                    magnitude_pt=round(mag, 2),
                    metrics={"rect": [round(v, 2) for v in r], "fx": round(fx, 2), "fy": round(fy, 2)},
                )
            )
    return issues


def _check_symmetry(
    visible: List[Dict[str, Any]],
    children_by_parent: Dict[str, List[Dict[str, Any]]],
    viewport: Tuple[int, int],
    flow_id: str,
    step_id: str,
    screenshot: Optional[str],
) -> List[GeometryIssue]:
    issues: List[GeometryIssue] = []
    vw, vh = float(viewport[0]), float(viewport[1])
    by_key = {e["key"]: e for e in visible if e.get("key")}

    # 1. Reading column centering inside the main content pane (skip when Typeset sidenotes exist)
    has_sidenotes = any((e.get("key") or "").startswith("sidenote:") for e in visible)
    doc_el = by_key.get("doc-col")
    if doc_el and not has_sidenotes:
        dr = _rect_of(doc_el)
        sb = _rect_of(by_key["sidebar"]) if "sidebar" in by_key else None
        ol = _rect_of(by_key["outline"]) if "outline" in by_key else None
        pane_l = (sb[0] + sb[2]) if (sb and sb[0] < 10.0) else 0.0
        pane_r = ol[0] if (ol and ol[0] > vw * 0.5) else vw
        if dr and (pane_r - pane_l) > dr[2] + 40.0:
            left_m = dr[0] - pane_l
            right_m = pane_r - (dr[0] + dr[2])
            asym = abs(left_m - right_m)
            if asym >= 24.0:
                issues.append(
                    GeometryIssue(
                        severity="P2",
                        category="symmetry",
                        check="column_centering",
                        key="doc-col",
                        flow_id=flow_id,
                        step_id=step_id,
                        screenshot=screenshot,
                        message=(
                            f"doc-col is shifted {asym / 2.0:.1f}pt off pane center "
                            f"(left={left_m:.1f}pt vs right={right_m:.1f}pt in pane [{pane_l:.0f}..{pane_r:.0f}])"
                        ),
                        magnitude_pt=round(asym / 2.0, 1),
                        metrics={"left_margin": round(left_m, 1), "right_margin": round(right_m, 1), "pane": [round(pane_l, 1), round(pane_r, 1)]},
                    )
                )

    # 2. Single-row bars & headers horizontal padding symmetry
    for key in SINGLE_ROW_SYMMETRY_KEYS:
        el = by_key.get(key)
        if not el:
            continue
        pr = _rect_of(el)
        if not pr or pr[2] < 80.0:
            continue
        kids = children_by_parent.get(el["path"], [])
        kid_rects = []
        for k in kids:
            if k.get("inert"):
                continue
            kk = k.get("key") or ""
            # `corner-room` in `side-head` is a placeholder whose visible button is the window-level `toggle-left`.
            if kk == "corner-room":
                tl = by_key.get("toggle-left")
                tr = _rect_of(tl) if tl else None
                if tr:
                    kid_rects.append(tr)
                continue
            kr = _rect_of(k)
            if kr is not None and kr[2] < pr[2] - 2.0:
                kid_rects.append(kr)
        if len(kid_rects) < 2:
            continue
        min_x = min(kr[0] for kr in kid_rects)
        max_x = max(kr[0] + kr[2] for kr in kid_rects)
        l_pad = min_x - pr[0]
        r_pad = (pr[0] + pr[2]) - max_x
        asym = abs(l_pad - r_pad)
        if l_pad >= 0.0 and r_pad >= 0.0 and asym >= 10.0:
            # Skip known intentional corner-aligned Settings header (16pt close button vs 32pt body pad)
            if key == "set-head" and abs(r_pad - 16.0) <= 2.0:
                continue
            issues.append(
                GeometryIssue(
                    severity="P2",
                    category="padding",
                    check="bar_padding_asymmetry",
                    key=key,
                    flow_id=flow_id,
                    step_id=step_id,
                    screenshot=screenshot,
                    message=f"{key} has asymmetric horizontal padding (left={l_pad:.1f}pt vs right={r_pad:.1f}pt, delta={asym:.1f}pt)",
                    magnitude_pt=round(asym, 1),
                    metrics={"left_pad": round(l_pad, 1), "right_pad": round(r_pad, 1)},
                )
            )

    # 3. Modal centering within viewport (check modals don't clip into sidebar / viewport)
    for mkey in MODAL_KEYS:
        mel = by_key.get(mkey)
        if not mel:
            continue
        mr = _rect_of(mel)
        if not mr:
            continue
        left_m = mr[0]
        right_m = vw - (mr[0] + mr[2])
        if left_m < 0.0 or right_m < 0.0:
            over = max(-left_m, -right_m)
            issues.append(
                GeometryIssue(
                    severity="P0",
                    category="overlap-clip",
                    check="modal_viewport_clip",
                    key=mkey,
                    flow_id=flow_id,
                    step_id=step_id,
                    screenshot=screenshot,
                    message=f"modal {mkey} clips outside viewport by {over:.1f}pt (rect={[round(v, 1) for v in mr]})",
                    magnitude_pt=round(over, 1),
                    metrics={"rect": [round(v, 1) for v in mr]},
                )
            )

    return issues


def _check_overflows(
    visible: List[Dict[str, Any]],
    clip_by_path: Dict[str, Rect],
    children_by_parent: Dict[str, List[Dict[str, Any]]],
    viewport: Tuple[int, int],
    flow_id: str,
    step_id: str,
    screenshot: Optional[str],
) -> List[GeometryIssue]:
    issues: List[GeometryIssue] = []
    vw, vh = float(viewport[0]), float(viewport[1])
    by_path = {e["path"]: e for e in visible if e.get("path")}

    # Check child rect overflow past non-clipping, non-scrolling parent container (catches pills/headers/titles breaking out!)
    for parent_path, kids in children_by_parent.items():
        par = by_path.get(parent_path)
        if not par:
            continue
        pkey = par.get("key") or ""
        if not pkey or pkey in ("root", "frame", "map-canvas", "canvas-world", "canvas-stage", "board-canvas"):
            continue
        if par.get("clips"):
            continue
        # Skip scroll containers, mind-map / canvas worlds, floating menus/popovers, and hover anchors
        if pkey.startswith("hover:") or any(
            tok in pkey for tok in ("scroll", "world", "canvas", "menu", "layer", "stage", "host", "wrap", "row:", "layouts")
        ):
            continue
        pr = _rect_of(par)
        if not pr:
            continue
        pclip = clip_by_path.get(parent_path, (0.0, 0.0, vw, vh))
        if not _in_clip(pr, pclip):
            continue
        px0, py0, pw, ph = pr
        px1, py1 = px0 + pw, py0 + ph

        for kid in kids:
            if kid.get("inert"):
                continue
            kkey = kid.get("key") or ""
            # Ignore intentional floating popups/submenus/badges/hanging list markers pinned outside parent
            if kkey == "marker" or any(
                tok in kkey for tok in ("sub", "bloom", "pop", "tooltip", "badge", "anchor", "page-fold", "port-", "drag", "ghost")
            ):
                continue
            kr = _rect_of(kid)
            if not kr:
                continue
            kx0, ky0, kw, kh = kr
            kx1, ky1 = kx0 + kw, ky0 + kh
            over_r = kx1 - px1
            over_l = px0 - kx0
            over_b = ky1 - py1
            # Intentional horizontal negative-margin hover highlight bleed (-mx(6..16)) inside the active clip
            if over_b <= 2.0 and max(over_l, over_r) <= 16.0:
                cx0, cy0, cw, ch = pclip
                if kx0 >= cx0 - 1.0 and kx1 <= cx0 + cw + 1.0:
                    continue
            over_max = max(over_r, over_l, over_b)
            if over_max >= 6.0:
                label_key = kkey or f"{pkey}/{kid.get('role', 'child')}"
                issues.append(
                    GeometryIssue(
                        severity="P0" if over_max >= 20.0 else "P1",
                        category="overlap-clip",
                        check="child_overflow_parent",
                        key=f"{pkey}->{label_key}",
                        flow_id=flow_id,
                        step_id=step_id,
                        screenshot=screenshot,
                        message=(
                            f"child {label_key} overflows parent {pkey} by {over_max:.1f}pt "
                            f"(left={over_l:.1f}, right={over_r:.1f}, bottom={over_b:.1f})"
                        ),
                        magnitude_pt=round(over_max, 1),
                        metrics={
                            "parent_rect": [round(v, 1) for v in pr],
                            "child_rect": [round(v, 1) for v in kr],
                        },
                    )
                )

    # Check text inkBounds overflow against parent box (catches Canvas sticky notes & headings clipping text!)
    for el in visible:
        if el.get("role") != "text":
            continue
        ink = _ink_rect_of(el)
        r = _rect_of(el)
        if not ink or not r:
            continue
        path = el.get("path") or ""
        pclip = clip_by_path.get(path.rsplit("/", 1)[0] if "/" in path else "", (0.0, 0.0, vw, vh))
        if not _in_clip(r, pclip):
            continue
        # Compare inkBounds bottom/right against element's own rect + active clip
        over_r = (ink[0] + ink[2]) - (r[0] + r[2])
        over_b = (ink[1] + ink[3]) - (r[1] + r[3])
        over = max(over_r, over_b)
        if over >= 4.0 and not el.get("truncate"):
            k = el.get("key") or path.rsplit("/", 2)[-2] if "/" in path else "text"
            txt = (el.get("text") or "")[:40]
            issues.append(
                GeometryIssue(
                    severity="P1" if over >= 10.0 else "P2",
                    category="overlap-clip",
                    check="text_ink_overflow",
                    key=k,
                    flow_id=flow_id,
                    step_id=step_id,
                    screenshot=screenshot,
                    message=f"text ink in {k} ({txt!r}) overflows its box by {over:.1f}pt (right={over_r:.1f}, bottom={over_b:.1f})",
                    magnitude_pt=round(over, 1),
                    metrics={"rect": [round(v, 1) for v in r], "ink": [round(v, 1) for v in ink]},
                )
            )

    return issues


def _check_sibling_and_overlay_collisions(
    visible: List[Dict[str, Any]],
    clip_by_path: Dict[str, Rect],
    children_by_parent: Dict[str, List[Dict[str, Any]]],
    viewport: Tuple[int, int],
    flow_id: str,
    step_id: str,
    screenshot: Optional[str],
) -> List[GeometryIssue]:
    issues: List[GeometryIssue] = []
    vw, vh = float(viewport[0]), float(viewport[1])
    by_key = {e["key"]: e for e in visible if e.get("key")}

    # 1. Sibling card/node/tile/sidenote collisions within same prefix
    buckets: Dict[str, List[Tuple[str, Rect]]] = {}
    for el in visible:
        key = el.get("key") or ""
        if not key:
            continue
        for pref in SIBLING_COLLISION_PREFIXES:
            if key.startswith(pref):
                r = _rect_of(el)
                path = el.get("path") or ""
                parent_path = path.rsplit("/", 1)[0] if "/" in path else ""
                # Exclude floating held cards being actively dragged directly over `board-canvas`
                if pref == "board-card:" and parent_path.rsplit("/", 1)[-1] == "board-canvas":
                    break
                pclip = clip_by_path.get(parent_path, (0.0, 0.0, vw, vh))
                if r and _in_clip(r, pclip):
                    buckets.setdefault(pref, []).append((key, r))
                break

    for pref, items in buckets.items():
        if len(items) < 2 or len(items) > 80:
            continue
        reported_pairs = 0
        for i in range(len(items)):
            k1, r1 = items[i]
            for j in range(i + 1, len(items)):
                k2, r2 = items[j]
                ox, oy = _intersect(r1, r2)
                if ox >= 4.0 and oy >= 4.0:
                    # Skip nested parent/child board-card subtasks where one fully contains the other
                    area1 = r1[2] * r1[3]
                    area2 = r2[2] * r2[3]
                    if ox * oy >= 0.85 * min(area1, area2):
                        continue
                    mag = min(ox, oy)
                    issues.append(
                        GeometryIssue(
                            severity="P0" if mag >= 10.0 else "P1",
                            category="overlap-clip",
                            check="sibling_card_overlap",
                            key=f"{pref}overlap",
                            flow_id=flow_id,
                            step_id=step_id,
                            screenshot=screenshot,
                            message=f"{k1} overlaps {k2} by {ox:.1f}x{oy:.1f}pt",
                            magnitude_pt=round(mag, 1),
                            metrics={"a": k1, "b": k2, "overlap": [round(ox, 1), round(oy, 1)]},
                        )
                    )
                    reported_pairs += 1
                    if reported_pairs >= 5:
                        break
            if reported_pairs >= 5:
                break

    # 2. Horizontal row sibling overlaps (e.g. sidebar tag pill colliding with note count!)
    for parent_path, kids in children_by_parent.items():
        if len(kids) < 2 or len(kids) > 12:
            continue
        parent_key = parent_path.rsplit("/", 1)[-1]
        if any(tok in parent_key for tok in ("layer", "canvas", "map", "board-canvas", "root", "frame", "stage")):
            continue
        # Only check direct non-inert interactive/text children that sit in a horizontal row
        # (exclude inline rich-text link/tag hit overlays pinned over their own text node)
        row_kids = []
        for k in kids:
            if k.get("inert"):
                continue
            kk = k.get("key") or ""
            if kk == "marker" or kk.startswith(("tag:", "url:", "wiki:", "anchor:")):
                continue
            kr = _rect_of(k)
            if not kr:
                continue
            if k.get("role") in ("text", "button", "switch", "checkbox", "kbd") or kk.startswith(("pill", "lbl:")):
                row_kids.append((kk or k.get("role") or "el", kr))
        for i in range(len(row_kids)):
            k1, r1 = row_kids[i]
            for j in range(i + 1, len(row_kids)):
                k2, r2 = row_kids[j]
                ox, oy = _intersect(r1, r2)
                if ox >= 3.0 and oy >= 4.0:
                    issues.append(
                        GeometryIssue(
                            severity="P0" if ox >= 10.0 else "P1",
                            category="overlap-clip",
                            check="row_child_overlap",
                            key=f"{parent_key}:{k1}+{k2}",
                            flow_id=flow_id,
                            step_id=step_id,
                            screenshot=screenshot,
                            message=f"in {parent_key}, {k1} overlaps {k2} by {ox:.1f}x{oy:.1f}pt",
                            magnitude_pt=round(ox, 1),
                            metrics={"parent": parent_key, "overlap": [round(ox, 1), round(oy, 1)]},
                        )
                    )

    # 3. Floating overlay collisions with active menus / composers / Zen headers
    for okey in FLOATING_OVERLAY_KEYS:
        oel = by_key.get(okey)
        if not oel:
            continue
        orect = _rect_of(oel)
        if not orect:
            continue
        for tkey in OVERLAY_CONFLICT_TARGETS:
            tel = by_key.get(tkey)
            if not tel:
                continue
            trect = _rect_of(tel)
            if not trect:
                continue
            ox, oy = _intersect(orect, trect)
            if ox >= 6.0 and oy >= 6.0:
                issues.append(
                    GeometryIssue(
                        severity="P0" if min(ox, oy) >= 12.0 else "P1",
                        category="overlap-clip",
                        check="overlay_collision",
                        key=f"{okey}x{tkey}",
                        flow_id=flow_id,
                        step_id=step_id,
                        screenshot=screenshot,
                        message=f"floating {okey} overlaps {tkey} by {ox:.1f}x{oy:.1f}pt",
                        magnitude_pt=round(min(ox, oy), 1),
                        metrics={"overlay_rect": [round(v, 1) for v in orect], "target_rect": [round(v, 1) for v in trect]},
                    )
                )

    return issues


def _check_vertical_grid_and_corners(
    visible: List[Dict[str, Any]],
    viewport: Tuple[int, int],
    flow_id: str,
    step_id: str,
    screenshot: Optional[str],
) -> List[GeometryIssue]:
    """Verify main-area corner symmetry, cross-pane bands, column centering, bottom HUDs, and 4pt vertical grid."""
    issues: List[GeometryIssue] = []
    vw, vh = float(viewport[0]), float(viewport[1])
    by_key = {e["key"]: e for e in visible if e.get("key") and _rect_of(e)}

    mf = _rect_of(by_key["main-frame"]) if "main-frame" in by_key else None
    sb = _rect_of(by_key["sidebar"]) if "sidebar" in by_key else None
    ol = _rect_of(by_key["outline"]) if "outline" in by_key else None
    tb = _rect_of(by_key["titlebar"]) if "titlebar" in by_key else None
    sf = _rect_of(by_key["side-foot"]) if "side-foot" in by_key else None
    dm = _rect_of(by_key["doc-main"]) if "doc-main" in by_key else (
        _rect_of(by_key["doc-area"]) if "doc-area" in by_key else None
    )

    # 1. Main-area outer frame corner inset symmetry (top == bottom == outer exposed sides; flush against docked panels)
    if mf:
        mx, my, mw, mh = mf
        gap_top = my
        gap_bot = vh - (my + mh)
        if abs(gap_top - gap_bot) > 0.5:
            issues.append(
                GeometryIssue(
                    severity="P1",
                    category="symmetry",
                    check="main_frame_corner_symmetry",
                    key="main-frame",
                    flow_id=flow_id,
                    step_id=step_id,
                    screenshot=screenshot,
                    message=f"main-frame vertical inset asymmetric (top={gap_top:.1f}pt vs bottom={gap_bot:.1f}pt)",
                    magnitude_pt=round(abs(gap_top - gap_bot), 1),
                )
            )
        if not sb:
            gap_l = mx
            if abs(gap_l - gap_top) > 0.5:
                issues.append(
                    GeometryIssue(
                        severity="P1",
                        category="symmetry",
                        check="main_frame_corner_symmetry",
                        key="main-frame",
                        flow_id=flow_id,
                        step_id=step_id,
                        screenshot=screenshot,
                        message=f"main-frame exposed left inset {gap_l:.1f}pt != top inset {gap_top:.1f}pt",
                        magnitude_pt=round(abs(gap_l - gap_top), 1),
                    )
                )
        if not ol:
            gap_r = vw - (mx + mw)
            if abs(gap_r - gap_top) > 0.5:
                issues.append(
                    GeometryIssue(
                        severity="P1",
                        category="symmetry",
                        check="main_frame_corner_symmetry",
                        key="main-frame",
                        flow_id=flow_id,
                        step_id=step_id,
                        screenshot=screenshot,
                        message=f"main-frame exposed right inset {gap_r:.1f}pt != top inset {gap_top:.1f}pt",
                        magnitude_pt=round(abs(gap_r - gap_top), 1),
                    )
                )

    # 2. Titlebar inner top-left vs top-right corner padding symmetry
    if tb and tb[3] >= 24.0:
        tx, ty, tw, th = tb
        tpath = by_key["titlebar"].get("path") or ""
        leaves: List[Tuple[str, Rect]] = []
        for e in visible:
            p = e.get("path") or ""
            # A bar button behind an open popover is inert, and still holds its corner.
            if not p.startswith(tpath + "/") or (e.get("inert") and e.get("role") not in ("button", "switch")):
                continue
            er = _rect_of(e)
            if not er or er[2] <= 0.5 or er[3] <= 0.5:
                continue
            ek = e.get("key") or ""
            if ek == "corner-room":
                tl = _rect_of(by_key["toggle-left"]) if "toggle-left" in by_key else None
                if tl and tl[0] >= tx - 1.0:
                    leaves.append(("toggle-left", tl))
                continue
            if e.get("role") in ("button", "switch", "text", "textbox", "img") or ek in (
                "att-crumb", "copy-path", "tabs-menu-btn", "mode-menu-btn", "toggle-right"
            ):
                if er[0] >= tx - 1.0 and er[0] + er[2] <= tx + tw + 1.0 and er[1] >= ty - 1.0 and er[1] + er[3] <= ty + th + 1.0:
                    leaves.append((ek or e.get("role") or "el", er))
        if len(leaves) >= 2:
            leftmost = min(leaves, key=lambda x: x[1][0])
            rightmost = max(leaves, key=lambda x: x[1][0] + x[1][2])
            l_pad = leftmost[1][0] - tx
            r_pad = (tx + tw) - (rightmost[1][0] + rightmost[1][2])
            delta = abs(l_pad - r_pad)
            # An empty corner (the Trash tab has no tools once it is empty) has no padding to match.
            if delta >= 6.0 and max(l_pad, r_pad) < tw / 4:
                issues.append(
                    GeometryIssue(
                        severity="P1" if delta >= 10.0 else "P2",
                        category="padding",
                        check="titlebar_corner_padding",
                        key="titlebar",
                        flow_id=flow_id,
                        step_id=step_id,
                        screenshot=screenshot,
                        message=(
                            f"titlebar inner corner padding asymmetric "
                            f"(left={l_pad:.1f}pt [{leftmost[0]}] vs right={r_pad:.1f}pt [{rightmost[0]}], delta={delta:.1f}pt)"
                        ),
                        magnitude_pt=round(delta, 1),
                    )
                )

    # 3. Cross-pane top-band & bottom-footer alignment (sidebar vs main vs outline)
    top_bands = [(k, _rect_of(by_key[k])) for k in ("side-head", "left-zone", "titlebar", "right-zone", "outline-head") if k in by_key]
    top_bands = [(k, r) for k, r in top_bands if r and r[3] >= 24.0]
    if len(top_bands) >= 2:
        dy = max(r[1] for _, r in top_bands) - min(r[1] for _, r in top_bands)
        dh = max(r[3] for _, r in top_bands) - min(r[3] for _, r in top_bands)
        if dy > 0.5 or dh > 0.5:
            issues.append(
                GeometryIssue(
                    severity="P1",
                    category="symmetry",
                    check="cross_pane_band_alignment",
                    key="top-band",
                    flow_id=flow_id,
                    step_id=step_id,
                    screenshot=screenshot,
                    message=f"cross-pane top bands misaligned (dy={dy:.1f}pt, dh={dh:.1f}pt)",
                    magnitude_pt=round(max(dy, dh), 1),
                )
            )
    # Compare docked side-foot vs docked right outline footer bar (`status`, `counts`, `insp-footer`)
    if sf and ol:
        ol_foot_k = next((k for k in ("status", "insp-footer", "counts") if k in by_key), None)
        if ol_foot_k:
            of = _rect_of(by_key[ol_foot_k])
            if of and abs(of[3] - sf[3]) <= 2.0:
                dy = abs(of[1] - sf[1])
                if dy > 1.0:
                    issues.append(
                        GeometryIssue(
                            severity="P1",
                            category="symmetry",
                            check="cross_pane_band_alignment",
                            key=f"side-foot vs {ol_foot_k}",
                            flow_id=flow_id,
                            step_id=step_id,
                            screenshot=screenshot,
                            message=f"footer bars misaligned across panes (side-foot y={sf[1]:.1f} vs {ol_foot_k} y={of[1]:.1f}, dy={dy:.1f}pt)",
                            magnitude_pt=round(dy, 1),
                        )
                    )

    # 4. Reading / writing column horizontal centering inside `doc-main`
    has_sidenotes = any((e.get("key") or "").startswith("sidenote:") for e in visible)
    if dm and not has_sidenotes:
        dx, dy, dw, dh = dm
        for ck in ("block", "toolbar", "board-strips-stack"):
            if ck not in by_key:
                continue
            cr = _rect_of(by_key[ck])
            cpath = by_key[ck].get("path") or ""
            if not cr or cr[2] >= dw - 40.0 or cr[1] + cr[3] < dy or cr[1] > dy + dh:
                continue
            # Only check primary document blocks (not embedded Canvas cards) and real formatting toolbars
            if ck == "block" and "/canvas-card:" in cpath:
                continue
            if ck == "toolbar" and (by_key[ck].get("role") != "toolbar" or "find-row" in by_key):
                continue
            lm = cr[0] - dx
            rm = (dx + dw) - (cr[0] + cr[2])
            shift = abs(lm - rm) * 0.5
            if shift >= 16.0:
                issues.append(
                    GeometryIssue(
                        severity="P1" if shift >= 32.0 else "P2",
                        category="symmetry",
                        check="main_column_centering",
                        key=ck,
                        flow_id=flow_id,
                        step_id=step_id,
                        screenshot=screenshot,
                        message=f"{ck} is shifted {shift:.1f}pt off doc-main center (L={lm:.1f}pt vs R={rm:.1f}pt in {dw:.1f}pt)",
                        magnitude_pt=round(shift, 1),
                    )
                )

    # 5. Canvas bottom HUD centerline & bottom-edge alignment
    ct = _rect_of(by_key["canvas-toolbar"]) if "canvas-toolbar" in by_key else None
    cz = _rect_of(by_key["canvas-zoom-hud"]) if "canvas-zoom-hud" in by_key else None
    if ct and cz:
        # Only check centerline when side-by-side (not vertically stacked)
        if abs((ct[1] + ct[3] * 0.5) - (cz[1] + cz[3] * 0.5)) < 24.0:
            d_cy = abs((ct[1] + ct[3] * 0.5) - (cz[1] + cz[3] * 0.5))
            if d_cy > 1.0:
                issues.append(
                    GeometryIssue(
                        severity="P1" if d_cy >= 4.0 else "P2",
                        category="symmetry",
                        check="bottom_hud_alignment",
                        key="canvas-toolbar vs canvas-zoom-hud",
                        flow_id=flow_id,
                        step_id=step_id,
                        screenshot=screenshot,
                        message=f"canvas-toolbar (cy={ct[1]+ct[3]*0.5:.1f}) and canvas-zoom-hud (cy={cz[1]+cz[3]*0.5:.1f}) centerlines differ by {d_cy:.1f}pt",
                        magnitude_pt=round(d_cy, 1),
                    )
                )

    # 6. Vertical 4pt grid rhythm for major layout bands (anchored to bar_top = 8.5 or 0.0)
    origin_y = 8.5 if mf else 0.0
    for gk in ("titlebar", "doc-area", "toolbar", "find-bar", "board-title-row", "board-scroll", "gallery-header"):
        if gk not in by_key:
            continue
        gr = _rect_of(by_key[gk])
        if not gr or gr[3] <= 0.5:
            continue
        # Skip settings switch rows sharing key 'toolbar' and dynamic heights for unfolded board-scroll
        if gk == "toolbar" and by_key[gk].get("role") != "toolbar":
            continue
        if gk == "board-scroll" and "board-title-body" in by_key:
            continue
        if gk == "board-title-row" and gr[3] > 36.0:
            continue
        rel_y = (gr[1] - origin_y) % 4.0
        dist_y = min(rel_y, 4.0 - rel_y)
        rel_h = gr[3] % 4.0
        dist_h = min(rel_h, 4.0 - rel_h)
        # Only check height quantization on fixed chrome bars (`titlebar`, `toolbar`, `gallery-header`, `board-title-row`)
        check_h = gk in ("titlebar", "toolbar", "gallery-header", "board-title-row")
        worst = max(dist_y, dist_h if check_h else 0.0)
        if worst > 0.6:
            issues.append(
                GeometryIssue(
                    severity="P2",
                    category="grid",
                    check="vertical_grid_4pt",
                    key=gk,
                    flow_id=flow_id,
                    step_id=step_id,
                    screenshot=screenshot,
                    message=f"{gk} sits off 4pt vertical grid (y={gr[1]:.2f} [off {dist_y:.2f}pt], h={gr[3]:.2f} [off {dist_h:.2f}pt])",
                    magnitude_pt=round(worst, 2),
                )
            )

    return issues


def _check_menu_and_keycap_alignment(
    visible: List[Dict[str, Any]],
    children_by_parent: Dict[str, List[Dict[str, Any]]],
    flow_id: str,
    step_id: str,
    screenshot: Optional[str],
) -> List[GeometryIssue]:
    """Verify menu chevron/keycap shared right-edge alignment and 0 pt ghost keycap chord gaps."""
    issues: List[GeometryIssue] = []

    # 1. Menu right-edge alignment: in menus without a row carrying BOTH a keycap and a check
    #    slot (e.g. `MenuOf::Edit`), standalone keycaps and submenu chevrons share one right edge.
    for el in visible:
        if el.get("role") != "menu":
            continue
        menu_key = el.get("key") or "menu"
        menu_path = el.get("path") or ""
        if not menu_path:
            continue
        nested_menu_paths = [
            e.get("path") or ""
            for e in visible
            if e.get("role") == "menu" and (e.get("path") or "").startswith(menu_path + "/")
        ]
        rows = [
            e
            for e in visible
            if (e.get("path") or "").startswith(menu_path + "/")
            and not any((e.get("path") or "").startswith(np + "/") for np in nested_menu_paths)
            and e.get("role") in ("menuitem", "menuitemradio", "menuitemcheckbox")
        ]
        if not rows:
            continue
        has_mixed_check_and_kbd = False
        kbd_rights: List[Tuple[str, float]] = []
        chevron_rights: List[Tuple[str, float]] = []
        for r_el in rows:
            rp = r_el.get("path") or ""
            rk = r_el.get("key") or "row"
            kids = [e for e in visible if (e.get("path") or "").startswith(rp + "/")]
            row_kbds = [k for k in kids if k.get("role") == "kbd" and _rect_of(k)]
            row_slots = [k for k in kids if (k.get("key") or "").startswith("slot:") and _rect_of(k)]
            if r_el.get("role") in ("menuitemradio", "menuitemcheckbox") and row_kbds and row_slots:
                has_mixed_check_and_kbd = True
                break
            if row_slots and r_el.get("expanded") is not None:
                sr = _rect_of(row_slots[-1])
                if sr:
                    chevron_rights.append((rk, sr[0] + sr[2]))
            elif row_kbds and not row_slots:
                kr = _rect_of(row_kbds[-1])
                if kr:
                    kbd_rights.append((rk, kr[0] + kr[2]))
        if has_mixed_check_and_kbd or not kbd_rights or not chevron_rights:
            continue
        ref_k, ref_r = kbd_rights[0]
        for ck, cr in chevron_rights:
            delta = abs(cr - ref_r)
            if delta > 1.0:
                issues.append(
                    GeometryIssue(
                        severity="P1",
                        category="symmetry",
                        check="menu_chevron_keycap_right_align",
                        key=f"{menu_key}:{ck}",
                        flow_id=flow_id,
                        step_id=step_id,
                        screenshot=screenshot,
                        message=(
                            f"in {menu_key}, chevron {ck} right edge ({cr:.1f}pt) differs from "
                            f"keycap {ref_k} right edge ({ref_r:.1f}pt) by {delta:.1f}pt"
                        ),
                        magnitude_pt=round(delta, 1),
                        metrics={"chevron_right": round(cr, 1), "kbd_right": round(ref_r, 1)},
                    )
                )

    # 2. Ghost keycap intra-chord 0 pt gap check (exclude opt-in `gallery-kbd-surface` specimen).
    for el in visible:
        if el.get("role") != "kbd":
            continue
        kkey = el.get("key") or ""
        if "surface" in kkey:
            continue
        kids = children_by_parent.get(el.get("path") or "", [])
        caps = [
            (k.get("key") or "", _rect_of(k))
            for k in kids
            if (k.get("key") or "").startswith("cap-") and _rect_of(k)
        ]
        # Only check directly adjacent cap-i and cap-(i+1) pairs (skip across sep-j).
        for idx in range(len(caps) - 1):
            k1, r1 = caps[idx]
            k2, r2 = caps[idx + 1]
            try:
                i1 = int(k1.split("-", 1)[1])
                i2 = int(k2.split("-", 1)[1])
            except (IndexError, ValueError):
                continue
            if i2 != i1 + 1 or not r1 or not r2:
                continue
            gap = r2[0] - (r1[0] + r1[2])
            if abs(gap) > 0.5:
                issues.append(
                    GeometryIssue(
                        severity="P1",
                        category="padding",
                        check="ghost_kbd_zero_gap",
                        key=kkey or (el.get("label") or "kbd"),
                        flow_id=flow_id,
                        step_id=step_id,
                        screenshot=screenshot,
                        message=f"ghost keycap {el.get('label')!r} has {gap:.1f}pt gap between {k1} and {k2} (expected 0pt)",
                        magnitude_pt=round(abs(gap), 1),
                        metrics={"gap": round(gap, 2)},
                    )
                )

    return issues


def analyze_tree(
    els: Tree,
    viewport: Tuple[int, int],
    *,
    flow_id: str,
    step_id: str,
    screenshot: Optional[str] = None,
) -> List[GeometryIssue]:
    """Run all deterministic geometry, grid, symmetry, overflow, and overlap checks on one frame."""
    visible, clip_by_path, children_by_parent = _visible_elements(els, viewport)
    issues: List[GeometryIssue] = []
    issues.extend(_check_subpixel_and_grid(visible, flow_id, step_id, screenshot))
    issues.extend(_check_symmetry(visible, children_by_parent, viewport, flow_id, step_id, screenshot))
    issues.extend(_check_vertical_grid_and_corners(visible, viewport, flow_id, step_id, screenshot))
    issues.extend(_check_overflows(visible, clip_by_path, children_by_parent, viewport, flow_id, step_id, screenshot))
    issues.extend(_check_sibling_and_overlay_collisions(visible, clip_by_path, children_by_parent, viewport, flow_id, step_id, screenshot))
    issues.extend(_check_menu_and_keycap_alignment(visible, children_by_parent, flow_id, step_id, screenshot))
    return issues


def summarize_issues(issues: Sequence[GeometryIssue]) -> Dict[str, Any]:
    """Deduplicate issues across all frames into a ranked agent-ready audit summary."""
    groups: Dict[Tuple[str, str, str], Dict[str, Any]] = {}
    for iss in issues:
        nk = _normalize_key(iss.key)
        gk = (iss.category, iss.check, nk)
        g = groups.get(gk)
        if g is None:
            g = {
                "severity": iss.severity,
                "category": iss.category,
                "check": iss.check,
                "key": nk,
                "occurrences": 0,
                "max_magnitude_pt": 0.0,
                "sample_message": iss.message,
                "sample_flow": f"{iss.flow_id}/{iss.step_id}",
                "sample_screenshot": iss.screenshot,
                "flows": set(),
            }
            groups[gk] = g
        g["occurrences"] += 1
        if SEV_RANK[iss.severity] < SEV_RANK[g["severity"]]:
            g["severity"] = iss.severity
        if iss.magnitude_pt > g["max_magnitude_pt"]:
            g["max_magnitude_pt"] = iss.magnitude_pt
            g["sample_message"] = iss.message
            g["sample_flow"] = f"{iss.flow_id}/{iss.step_id}"
            g["sample_screenshot"] = iss.screenshot
        g["flows"].add(iss.flow_id)

    ranked = sorted(
        groups.values(),
        key=lambda g: (SEV_RANK[g["severity"]], -g["max_magnitude_pt"], -g["occurrences"]),
    )
    for g in ranked:
        g["flow_count"] = len(g["flows"])
        g["flows"] = sorted(g["flows"])

    by_sev = {"P0": 0, "P1": 0, "P2": 0}
    by_cat: Dict[str, int] = {}
    for g in ranked:
        by_sev[g["severity"]] = by_sev.get(g["severity"], 0) + 1
        by_cat[g["category"]] = by_cat.get(g["category"], 0) + 1

    return {
        "raw_issue_count": len(issues),
        "unique_issue_count": len(ranked),
        "by_severity": by_sev,
        "by_category": by_cat,
        "findings": ranked,
    }


def main(argv: Optional[List[str]] = None) -> int:
    ap = argparse.ArgumentParser(description="Analyze saved .tree.json files from a flow_walker output directory.")
    ap.add_argument("dir", help="Output directory containing .tree.json files")
    ap.add_argument("--size", default="1440x900", help="Logical viewport WxH (default: 1440x900)")
    ap.add_argument("--top", type=int, default=25, help="Max findings to print (default: 25)")
    args = ap.parse_args(argv)

    root = Path(args.dir).resolve()
    vw, vh = (int(x) for x in args.size.split("x"))
    tree_files = sorted(root.rglob("*.tree.json"))
    if not tree_files:
        print(f"analyzer: no .tree.json files found in {root} (run flow_walker.py with --save-trees)", file=sys.stderr)
        return 2

    all_issues: List[GeometryIssue] = []
    for tf in tree_files:
        rel = tf.relative_to(root)
        parts = rel.parts
        flow_id = "/".join(parts[:-1]) if len(parts) >= 2 else "root"
        step_id = tf.name.removesuffix(".tree.json")
        els = json.loads(tf.read_text(encoding="utf-8")).get("elements", [])
        png = tf.with_name(step_id + ".png")
        shot = png.relative_to(root).as_posix() if png.is_file() else None
        all_issues.extend(analyze_tree(els, (vw, vh), flow_id=flow_id, step_id=step_id, screenshot=shot))

    report = summarize_issues(all_issues)
    out_json = root / "geometry_audit.json"
    out_json.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")

    print(
        f"geometry_audit: {len(tree_files)} trees -> {report['unique_issue_count']} unique findings "
        f"({report['by_severity']['P0']} P0, {report['by_severity']['P1']} P1, {report['by_severity']['P2']} P2; "
        f"{report['raw_issue_count']} raw) -> {out_json}"
    )
    for idx, f in enumerate(report["findings"][: args.top], 1):
        print(
            f"  {idx:2d}. [{f['severity']}] [{f['category']}:{f['check']}] {f['key']} "
            f"(x{f['occurrences']} in {f['flow_count']} flows, max {f['max_magnitude_pt']}pt): {f['sample_message']}"
        )
    return 0


if __name__ == "__main__":
    sys.exit(main())
