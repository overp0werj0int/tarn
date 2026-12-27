"""Pixel-to-pixel geometric B&W wireframe renderer with a 0.5 pt red design grid.

Composites Tarn's native `TARN_WIREFRAME=1` GPU frame (pure black text, icons,
vector paths, and existing borders on pure white) with exact clipped geometric
wireframe outlines from the same frame's Rune element tree (`tree.json`), then
lays a 1-physical-pixel (0.5 pt at @2x Retina) red design grid underneath black
pixels. Output is a lossless 4-color indexed PNG (`mode == "P"`) with zero
dithering and exact deterministic pixel values for offset/symmetry analysis.
"""

from __future__ import annotations

import threading
from pathlib import Path
from typing import Any, Dict, List, Set, Tuple

from PIL import Image, ImageChops, ImageDraw

# Strict 4-color indexed palette:
#   0 = #FFFFFF pure white background
#   1 = #000000 pure black wireframe lines, glyphs, icons, vectors
#   2 = #FFA8A8 minor 0.5 pt red design grid (every 8 pt = 16 px at @2x)
#   3 = #FF0000 major 0.5 pt red design grid (every 32 pt = 64 px at @2x)
WIREFRAME_PALETTE: List[int] = [
    255, 255, 255,
    0, 0, 0,
    255, 168, 168,
    255, 0, 0,
] + [0] * (256 * 3 - 12)

# Threshold for snapping Tarn's monochrome GPU pixels to pure black (index 1) vs white (index 0).
# Pure black strokes/glyphs sit near luma 0; faint <30% surface washes sit above 175 and stay white.
INK_LUMA_THRESHOLD = 175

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

STRUCTURAL_ROLES = INTERACTIVE_ROLES | frozenset(
    {
        "dialog",
        "menu",
        "toolbar",
        "list",
        "region",
        "status",
        "alert",
    }
)

_GRID_CACHE_LOCK = threading.Lock()
_GRID_CACHE: Dict[Tuple[int, int, int, int], Image.Image] = {}


def _cached_red_grid(w: int, h: int, minor_px: int, major_px: int) -> Image.Image:
    """Return a cached `L`-mode image containing index 0 (white), 2 (minor red), 3 (major red)."""
    key = (w, h, minor_px, major_px)
    with _GRID_CACHE_LOCK:
        cached = _GRID_CACHE.get(key)
        if cached is not None:
            return cached
        grid = Image.new("L", (w, h), 0)
        draw = ImageDraw.Draw(grid)
        if minor_px > 0:
            for x in range(0, w, minor_px):
                col = 3 if (major_px > 0 and x % major_px == 0) else 2
                draw.line([(x, 0), (x, h - 1)], fill=col, width=1)
            for y in range(0, h, minor_px):
                col = 3 if (major_px > 0 and y % major_px == 0) else 2
                draw.line([(0, y), (w - 1, y)], fill=col, width=1)
        _GRID_CACHE[key] = grid
        return grid


def _fill_alpha(fill: str) -> int:
    if len(fill) == 9 and fill.startswith("#"):
        try:
            return int(fill[7:9], 16)
        except ValueError:
            return 0
    return 0


def _compute_visible_subtrees(els: List[Dict[str, Any]]) -> Tuple[Set[str], Set[str]]:
    """Return `(visible_paths, has_visible_content_paths)`.

    Excludes hidden subtrees (`opacity <= 0.001` or `layerOpacity <= 0.001`) and marks every
    ancestor of a visible leaf (`text`, `icon`, interactive control, bordered or opaque element)
    so empty transparent spacers/hover-zones (e.g. `slot:tm-*`, closed `sheet-actions-zone`)
    never produce phantom wireframe boxes.
    """
    visible: Set[str] = set()
    has_content: Set[str] = set()
    hidden_prefixes: List[str] = []

    for el in els:
        path = el.get("path") or ""
        if any(path == hp or path.startswith(hp + "/") for hp in hidden_prefixes):
            continue
        if float(el.get("opacity", 1.0)) <= 0.001 or float(el.get("layerOpacity", 1.0)) <= 0.001:
            hidden_prefixes.append(path)
            continue
        visible.add(path)

        role = el.get("role") or ""
        has_text = bool(el.get("text"))
        is_leaf_visual = (
            has_text
            or role in ("icon", "img", "image")
            or role in INTERACTIVE_ROLES
            or bool(el.get("borderColor"))
            or (_fill_alpha(el.get("fill") or "") >= 16 and path != "root")
        )
        if is_leaf_visual:
            cur = path
            while cur:
                if cur in has_content:
                    break
                has_content.add(cur)
                if "/" not in cur:
                    break
                cur = cur.rsplit("/", 1)[0]

    return visible, has_content


def _build_geometry_mask(
    els: List[Dict[str, Any]],
    w: int,
    h: int,
    scale: int,
) -> Image.Image:
    """Draw exact 1-physical-pixel (0.5 pt at @2x) wireframe boxes in tree/paint order,
    skipping invisible hover-zones/empty spacers, respecting rounded borders, clipping to
    ancestor `clips` bounds, and occluding behind opaque elevated surfaces."""
    mask = Image.new("L", (w, h), 0)
    draw = ImageDraw.Draw(mask)

    visible_paths, has_content = _compute_visible_subtrees(els)
    clip_by_path: Dict[str, Tuple[int, int, int, int]] = {}

    for el in els:
        path = el.get("path") or ""
        if path not in visible_paths:
            continue

        parent = path.rsplit("/", 1)[0] if "/" in path else ""
        pclip = clip_by_path.get(parent, (0, 0, w, h))
        r = el.get("rect")
        if not r or len(r) != 4:
            clip_by_path[path] = pclip
            continue

        x0 = int(round(float(r[0]) * scale))
        y0 = int(round(float(r[1]) * scale))
        x1 = int(round((float(r[0]) + float(r[2])) * scale)) - 1
        y1 = int(round((float(r[1]) + float(r[3])) * scale)) - 1

        if el.get("clips"):
            clip_by_path[path] = (
                max(pclip[0], x0),
                max(pclip[1], y0),
                min(pclip[2], x1 + 1),
                min(pclip[3], y1 + 1),
            )
        else:
            clip_by_path[path] = pclip

        if x1 <= x0 or y1 <= y0:
            continue

        cx0, cy0, cx1, cy1 = pclip
        if x1 < cx0 or y1 < cy0 or x0 >= cx1 or y0 >= cy1:
            continue

        bx0 = max(x0, cx0)
        by0 = max(y0, cy0)
        bx1 = min(x1, cx1 - 1)
        by1 = min(y1, cy1 - 1)
        if bx1 <= bx0 or by1 <= by0:
            continue

        # Opaque fills (menus, submenus, popups, dialogs, cards, panels) occlude underlying wireframe lines.
        fill_a = _fill_alpha(el.get("fill") or "")
        if fill_a >= 240 and path != "root":
            draw.rectangle([bx0, by0, bx1, by1], fill=0)

        role = el.get("role") or ""
        if role in ("text", "icon"):
            continue

        key = el.get("key") or ""
        has_border = bool(el.get("borderColor"))
        rad = float(el.get("radius") or 0.0)

        # Skip empty transparent layout/hover wrappers (e.g. `slot:tm-*`, closed `sheet-actions-zone`,
        # `zen-right-zone`, inert seat markers) that contain zero visible descendants.
        if role == "group" and not has_border and fill_a < 16 and path not in has_content:
            continue
        if el.get("inert") and not has_border and fill_a < 16 and path not in has_content:
            continue

        should_box = (
            role in STRUCTURAL_ROLES
            or has_border
            or (bool(key) and key not in ("root", "frame"))
        )
        if not should_box:
            continue

        # If Tarn already rendered an explicit rounded border in crisp black pixels, don't
        # overdraw a conflicting sharp 90° outer rectangle over its rounded corners.
        if has_border and rad >= 2.0:
            continue

        unclipped = (bx0 == x0 and by0 == y0 and bx1 == x1 and by1 == y1)
        if unclipped and rad >= 2.0:
            rad_px = min(int(round(rad * scale)), (bx1 - bx0) // 2, (by1 - by0) // 2)
            if rad_px >= 2:
                draw.rounded_rectangle([bx0, by0, bx1, by1], radius=rad_px, outline=255, width=1)
                continue

        if cy0 <= y0 < cy1:
            draw.line([(bx0, y0), (bx1, y0)], fill=255, width=1)
        if cy0 <= y1 < cy1:
            draw.line([(bx0, y1), (bx1, y1)], fill=255, width=1)
        if cx0 <= x0 < cx1:
            draw.line([(x0, by0), (x0, by1)], fill=255, width=1)
        if cx0 <= x1 < cx1:
            draw.line([(x1, by0), (x1, by1)], fill=255, width=1)

    return mask


def encode_wireframe_grid(
    src_rgba: Path,
    els: List[Dict[str, Any]],
    dst_png: Path,
    *,
    scale: int = 2,
    grid_minor_pt: float = 8.0,
    grid_major_pt: float = 32.0,
) -> Tuple[int, str, Tuple[int, int]]:
    """Composite Tarn's wireframe render + geometric boxes + red 0.5 pt design grid into a 4-color PNG."""
    with Image.open(src_rgba) as im:
        w, h = im.size
        gray = im.convert("L")
        tarn_ink_mask = gray.point(lambda p: 255 if p < INK_LUMA_THRESHOLD else 0, mode="L")

    geom_mask = _build_geometry_mask(els, w, h, scale)
    black_mask = ImageChops.lighter(tarn_ink_mask, geom_mask)

    minor_px = max(1, int(round(grid_minor_pt * scale))) if grid_minor_pt > 0 else 0
    major_px = max(1, int(round(grid_major_pt * scale))) if grid_major_pt > 0 else 0
    grid_idx = _cached_red_grid(w, h, minor_px, major_px)

    # Pure C composite: where black_mask == 255 pick index 1 (black), else keep grid_idx (0/2/3).
    black_fill = Image.new("L", (w, h), 1)
    idx_img = Image.composite(black_fill, grid_idx, black_mask)

    out = idx_img.convert("P")
    out.putpalette(WIREFRAME_PALETTE)
    dst_png.parent.mkdir(parents=True, exist_ok=True)
    out.save(dst_png, format="PNG", optimize=True)
    return dst_png.stat().st_size, out.mode, out.size
