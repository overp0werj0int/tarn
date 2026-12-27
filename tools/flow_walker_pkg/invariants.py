"""Typed invariant and movement-check engine for Tarn headless flow verification."""

from __future__ import annotations

import fnmatch
import math
from dataclasses import dataclass
from typing import Any, Callable, Dict, Iterable, List, Optional, Sequence, Tuple

Tree = List[Dict[str, Any]]

CORE_CHROME_KEYS: Tuple[str, ...] = (
    "titlebar",
    "mode-menu-btn",
    "sidebar",
    "outline",
    "vault-menu",
    "tree-menu",
    "edit-menu",
    "node-menu",
    "board-card-menu",
    "board-col-menu",
    "board-tags-menu",
    "tabs-menu",
    "sort-menu",
    "layouts",
    "pal-layer",
    "help-card",
    "trash-dialog",
    "lock-dialog",
)

SELECTED_PREFIXES: Tuple[str, ...] = (
    "map-node:",
    "board-card:",
    "board-subtask:",
    "board-head:",
    "board-folded-col:",
)


@dataclass
class CheckResult:
    name: str
    ok: bool
    detail: str = ""


@dataclass
class EvalContext:
    prev_tree: Optional[Tree]
    curr_tree: Tree
    step_trees: Dict[str, Tree]
    prev_img_bytes: Optional[bytes]
    curr_img_bytes: bytes
    viewport: Tuple[int, int]


@dataclass
class Invariant:
    name: str
    fn: Callable[[EvalContext], CheckResult]

    def evaluate(self, ctx: EvalContext) -> CheckResult:
        try:
            return self.fn(ctx)
        except Exception as exc:  # pragma: no cover - defensive
            return CheckResult(self.name, False, f"exception: {exc}")


def _key_matches(pattern: str, key: str) -> bool:
    if "*" in pattern or "?" in pattern:
        return fnmatch.fnmatchcase(key, pattern)
    return key == pattern


def _all_keys(tree: Tree) -> List[str]:
    return [e["key"] for e in tree if e.get("key")]


def _find_el(tree: Tree, key: str) -> Optional[Dict[str, Any]]:
    for e in tree:
        if e.get("key") == key:
            return e
    if "*" in key or "?" in key:
        for e in tree:
            k = e.get("key")
            if k and fnmatch.fnmatchcase(k, key):
                return e
    return None


def _find_rect(tree: Tree, key: str) -> Optional[List[float]]:
    el = _find_el(tree, key)
    if not el:
        return None
    r = el.get("rect")
    if isinstance(r, list) and len(r) == 4:
        return [float(v) for v in r]
    return None


def _focused_key(tree: Tree) -> Optional[str]:
    for e in tree:
        if e.get("focused"):
            return e.get("key")
    return None


def _element_text(tree: Tree, key: str) -> str:
    el = _find_el(tree, key)
    if not el:
        return ""
    if el.get("text") is not None:
        return str(el["text"])
    if el.get("role") == "kbd" and el.get("label") is not None:
        return str(el["label"])
    prefix = (el.get("path") or "") + "/"
    parts: List[str] = []
    for d in tree:
        if (d.get("path") or "").startswith(prefix):
            if d.get("text") is not None:
                parts.append(str(d["text"]))
            elif d.get("role") == "kbd" and d.get("label") is not None:
                parts.append(str(d["label"]))
    return " ".join(parts)


def _selection_signature(tree: Tree) -> Tuple[Optional[str], Optional[Tuple[float, ...]]]:
    for e in tree:
        k = e.get("key") or ""
        if e.get("itemSelected") and k.startswith(SELECTED_PREFIXES):
            r = e.get("rect")
            return k, tuple(round(float(v), 1) for v in r) if r else None
    for sel_key in ("board-selection", "map-selection", "wysiwym-active"):
        r = _find_rect(tree, sel_key)
        if r is not None:
            return sel_key, tuple(round(v, 1) for v in r)
    fk = _focused_key(tree)
    if fk:
        r = _find_rect(tree, fk)
        return fk, tuple(round(v, 1) for v in r) if r else None
    return None, None


def present(*patterns: str) -> Invariant:
    name = f"present({', '.join(patterns)})"

    def _check(ctx: EvalContext) -> CheckResult:
        keys = _all_keys(ctx.curr_tree)
        missing = [p for p in patterns if not any(_key_matches(p, k) for k in keys)]
        if missing:
            return CheckResult(name, False, f"missing keys: {', '.join(missing)}")
        return CheckResult(name, True)

    return Invariant(name, _check)


def absent(*patterns: str) -> Invariant:
    name = f"absent({', '.join(patterns)})"

    def _check(ctx: EvalContext) -> CheckResult:
        keys = _all_keys(ctx.curr_tree)
        found = [p for p in patterns if any(_key_matches(p, k) for k in keys)]
        if found:
            return CheckResult(name, False, f"unexpectedly present: {', '.join(found)}")
        return CheckResult(name, True)

    return Invariant(name, _check)


def inside_viewport(*keys: str, margin: float = 0.0, tol: float = 2.0) -> Invariant:
    name = f"inside_viewport({', '.join(keys)})"

    def _check(ctx: EvalContext) -> CheckResult:
        vw, vh = ctx.viewport
        problems: List[str] = []
        for k in keys:
            r = _find_rect(ctx.curr_tree, k)
            if r is None:
                problems.append(f"{k}: missing")
                continue
            x, y, w, h = r
            if w <= 0 or h <= 0:
                problems.append(f"{k}: degenerate rect {r}")
                continue
            if (
                x < margin - tol
                or y < margin - tol
                or (x + w) > (vw - margin + tol)
                or (y + h) > (vh - margin + tol)
            ):
                problems.append(f"{k}: rect {[round(v, 1) for v in r]} outside {vw}x{vh}")
        if problems:
            return CheckResult(name, False, "; ".join(problems))
        return CheckResult(name, True)

    return Invariant(name, _check)


def chrome_unclipped(tol: float = 2.0, extra_keys: Sequence[str] = ()) -> Invariant:
    name = "chrome_unclipped()"

    def _check(ctx: EvalContext) -> CheckResult:
        vw, vh = ctx.viewport
        by_key = {e["key"]: e for e in ctx.curr_tree if e.get("key")}
        problems: List[str] = []
        for k in tuple(CORE_CHROME_KEYS) + tuple(extra_keys):
            el = by_key.get(k)
            if not el:
                continue
            if el.get("opacity", 1.0) == 0:
                continue
            r = el.get("rect")
            if not r or len(r) != 4:
                continue
            x, y, w, h = [float(v) for v in r]
            if w <= 0 or h <= 0:
                continue
            if x < -tol or y < -tol or (x + w) > (vw + tol) or (y + h) > (vh + tol):
                problems.append(f"{k} {[round(v, 1) for v in (x, y, w, h)]} clips {vw}x{vh}")
        if problems:
            return CheckResult(name, False, "; ".join(problems))
        return CheckResult(name, True)

    return Invariant(name, _check)


def moved(
    key: str,
    axis: str = "y",
    direction: str = "any",
    min_delta: float = 1.0,
) -> Invariant:
    name = f"moved({key}, axis={axis}, dir={direction}, min={min_delta})"

    def _check(ctx: EvalContext) -> CheckResult:
        if ctx.prev_tree is None:
            return CheckResult(name, False, "no previous step tree")
        r0 = _find_rect(ctx.prev_tree, key)
        r1 = _find_rect(ctx.curr_tree, key)
        if r0 is None or r1 is None:
            return CheckResult(name, False, f"rect missing (prev={r0}, curr={r1})")
        dx = r1[0] - r0[0]
        dy = r1[1] - r0[1]
        if axis == "x":
            delta = dx
        elif axis == "y":
            delta = dy
        else:
            dist = math.hypot(dx, dy)
            if dist >= min_delta:
                return CheckResult(name, True, f"dx={dx:.1f}, dy={dy:.1f}")
            return CheckResult(name, False, f"moved only {dist:.1f}px < {min_delta}px")

        if direction == "pos":
            ok = delta >= min_delta
        elif direction == "neg":
            ok = delta <= -min_delta
        else:
            ok = abs(delta) >= min_delta
        detail = f"delta_{axis}={delta:.1f}px (prev={r0[:2]}, curr={r1[:2]})"
        return CheckResult(name, ok, detail if not ok else "")

    return Invariant(name, _check)


def scrolled(direction: str = "down", min_delta: float = 20.0, key: str = "doc-col") -> Invariant:
    """Verify scroll movement on `key` (default `doc-col`).
    Scrolling down moves document content upward (negative Y delta); scrolling up moves it downward."""
    want_dir = "neg" if direction == "down" else "pos"
    base = moved(key, axis="y", direction=want_dir, min_delta=min_delta)
    return Invariant(f"scrolled({direction}, key={key}, min={min_delta})", base.fn)


def resized(
    key: str,
    axis: str = "any",
    direction: str = "any",
    min_delta: float = 2.0,
) -> Invariant:
    name = f"resized({key}, axis={axis}, dir={direction}, min={min_delta})"

    def _check(ctx: EvalContext) -> CheckResult:
        if ctx.prev_tree is None:
            return CheckResult(name, False, "no previous step tree")
        r0 = _find_rect(ctx.prev_tree, key)
        r1 = _find_rect(ctx.curr_tree, key)
        if r0 is None or r1 is None:
            return CheckResult(name, False, f"rect missing (prev={r0}, curr={r1})")
        dw = r1[2] - r0[2]
        dh = r1[3] - r0[3]
        if axis == "w":
            delta = dw
        elif axis == "h":
            delta = dh
        else:
            delta = dw if abs(dw) >= abs(dh) else dh
        if direction == "grow":
            ok = delta >= min_delta
        elif direction == "shrink":
            ok = delta <= -min_delta
        else:
            ok = abs(delta) >= min_delta
        detail = f"dw={dw:.1f}, dh={dh:.1f}"
        return CheckResult(name, ok, detail if not ok else "")

    return Invariant(name, _check)


def anchored_near(key: str, anchor_key: str, max_dist: float = 200.0) -> Invariant:
    name = f"anchored_near({key}, {anchor_key}, max={max_dist})"

    def _check(ctx: EvalContext) -> CheckResult:
        r = _find_rect(ctx.curr_tree, key)
        a = _find_rect(ctx.curr_tree, anchor_key)
        if r is None or a is None:
            return CheckResult(name, False, f"rect missing ({key}={r}, {anchor_key}={a})")
        # Distance between the two rectangles (0 when touching/overlapping)
        dx = max(0.0, a[0] - (r[0] + r[2]), r[0] - (a[0] + a[2]))
        dy = max(0.0, a[1] - (r[1] + r[3]), r[1] - (a[1] + a[3]))
        dist = math.hypot(dx, dy)
        if dist > max_dist:
            return CheckResult(name, False, f"gap {dist:.1f}px > {max_dist}px (el={r}, anchor={a})")
        return CheckResult(name, True)

    return Invariant(name, _check)


def focus_is(key: str) -> Invariant:
    name = f"focus_is({key})"

    def _check(ctx: EvalContext) -> CheckResult:
        fk = _focused_key(ctx.curr_tree)
        if fk is None or not _key_matches(key, fk):
            return CheckResult(name, False, f"focused={fk!r}")
        return CheckResult(name, True)

    return Invariant(name, _check)


def focus_returned(ref_step_id: str) -> Invariant:
    name = f"focus_returned({ref_step_id})"

    def _check(ctx: EvalContext) -> CheckResult:
        ref = ctx.step_trees.get(ref_step_id)
        if ref is None:
            return CheckResult(name, False, f"unknown reference step {ref_step_id!r}")
        want = _focused_key(ref)
        got = _focused_key(ctx.curr_tree)
        if want != got:
            return CheckResult(name, False, f"expected focus {want!r}, got {got!r}")
        return CheckResult(name, True)

    return Invariant(name, _check)


def selection_changed() -> Invariant:
    name = "selection_changed()"

    def _check(ctx: EvalContext) -> CheckResult:
        if ctx.prev_tree is None:
            return CheckResult(name, False, "no previous step tree")
        s0 = _selection_signature(ctx.prev_tree)
        s1 = _selection_signature(ctx.curr_tree)
        if s0 == s1:
            return CheckResult(name, False, f"selection unchanged: {s1!r}")
        return CheckResult(name, True)

    return Invariant(name, _check)


def text_contains(key: str, substr: str) -> Invariant:
    name = f"text_contains({key}, {substr!r})"

    def _check(ctx: EvalContext) -> CheckResult:
        txt = _element_text(ctx.curr_tree, key)
        if substr not in txt:
            return CheckResult(name, False, f"{key} text={txt[:120]!r} missing {substr!r}")
        return CheckResult(name, True)

    return Invariant(name, _check)


def frame_changed() -> Invariant:
    name = "frame_changed()"

    def _check(ctx: EvalContext) -> CheckResult:
        if ctx.prev_img_bytes is None:
            return CheckResult(name, True)
        if ctx.prev_img_bytes == ctx.curr_img_bytes:
            return CheckResult(name, False, "1-bit frame pixels identical to previous step")
        return CheckResult(name, True)

    return Invariant(name, _check)


def key_count_delta(prefix: str, direction: str = "changed") -> Invariant:
    name = f"key_count_delta({prefix}, {direction})"

    def _check(ctx: EvalContext) -> CheckResult:
        if ctx.prev_tree is None:
            return CheckResult(name, False, "no previous step tree")
        c0 = sum(1 for k in _all_keys(ctx.prev_tree) if k.startswith(prefix))
        c1 = sum(1 for k in _all_keys(ctx.curr_tree) if k.startswith(prefix))
        if direction == "grow":
            ok = c1 > c0
        elif direction == "shrink":
            ok = c1 < c0
        else:
            ok = c1 != c0
        if not ok:
            return CheckResult(name, False, f"count({prefix}): {c0} -> {c1}")
        return CheckResult(name, True)

    return Invariant(name, _check)


def evaluate_invariants(invariants: Iterable[Invariant], ctx: EvalContext) -> List[CheckResult]:
    return [inv.evaluate(ctx) for inv in invariants]
