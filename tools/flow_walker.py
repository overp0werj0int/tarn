#!/usr/bin/env python3
"""Headless end-to-end flow walker and geometric wireframe suite for Tarn.

Boots Tarn's genuine `Field Notes` sample vault, augments it with overflowing-text
fixtures across all surfaces, drives every mode/layout/menu/fold/dialog via
continuous multi-step `ProbeWorker` sessions with native `TARN_WIREFRAME=1`,
verifies structural & movement invariants, composites every frame as a lossless
pixel-to-pixel B&W geometric wireframe with a 0.5 pt red design grid (`1440x900 @2x`
= `2880x1800`, 4-color indexed PNG), and reports exact wall-clock runtime and
total image library size.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import html
import json
import math
import os
import re
import shutil
import sys
import tempfile
import threading
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

sys.dont_write_bytecode = True

REPO_ROOT = Path(__file__).resolve().parents[1]
DESKTOP_TESTS = REPO_ROOT / "desktop" / "tests"
if str(DESKTOP_TESTS) not in sys.path:
    sys.path.insert(0, str(DESKTOP_TESTS))
if str(REPO_ROOT / "tools") not in sys.path:
    sys.path.insert(0, str(REPO_ROOT / "tools"))

from PIL import Image  # noqa: E402
import probe  # noqa: E402

from flow_walker_pkg.analyzer import GeometryIssue, analyze_tree, summarize_issues  # noqa: E402
from flow_walker_pkg.bounded import (  # noqa: E402
    areas_for_files,
    format_area_table,
    git_changed_files,
    parse_csv_args,
    select_flows_for_areas,
)
from flow_walker_pkg.flows import FlowSpec, StepSpec, build_flows  # noqa: E402
from flow_walker_pkg.invariants import CheckResult, EvalContext, chrome_unclipped, evaluate_invariants  # noqa: E402
from flow_walker_pkg.vault import VaultContext, bootstrap_sample_vault  # noqa: E402
from flow_walker_pkg.wireframe import encode_wireframe_grid  # noqa: E402

FPS = 20
EVERY = 10  # 10 frames @ 20 FPS = 0.5 s capture grid
GRID_S = EVERY / FPS


def _ceil_grid(t: float) -> float:
    return math.ceil((t - 1e-9) / GRID_S) * GRID_S


@dataclass
class PlannedStep:
    index: int
    spec: StepSpec
    t_start: float
    t_snap: float
    frame_index: int


def plan_flow(flow: FlowSpec) -> Tuple[List[Dict[str, Any]], List[PlannedStep], float]:
    """Compile all steps in a flow into one continuous timeline on the 0.5 s frame grid."""
    all_events: List[Dict[str, Any]] = []
    planned: List[PlannedStep] = []
    cursor_t = 0.0

    for idx, step in enumerate(flow.steps):
        t_start = cursor_t
        raw_events = probe.parse_events(step.events) if step.events.strip() else []
        max_ev_t = t_start
        max_end_t = t_start

        for ev in raw_events:
            shifted = dict(ev)
            ev_t = round(t_start + float(ev.get("t", 0.0)), 4)
            shifted["t"] = ev_t
            all_events.append(shifted)
            if ev_t > max_ev_t:
                max_ev_t = ev_t
            end_t = ev_t
            if shifted.get("type") == "drag":
                end_t += float(shifted.get("dur", 0.3))
            elif shifted.get("type") == "type":
                end_t += len(shifted.get("text", "")) / 28.0
            if end_t > max_end_t:
                max_end_t = end_t

        if step.snap_offset is not None:
            t_snap = _ceil_grid(t_start + step.snap_offset)
        else:
            t_snap = _ceil_grid(max(max_ev_t, max_end_t) + step.settle)

        if planned and t_snap <= planned[-1].t_snap:
            t_snap = round(planned[-1].t_snap + GRID_S, 4)
        elif not planned and t_snap < GRID_S:
            t_snap = GRID_S

        t_snap = round(t_snap, 4)
        frame_index = int(round(t_snap * FPS))
        planned.append(PlannedStep(index=idx, spec=step, t_start=t_start, t_snap=t_snap, frame_index=frame_index))

        next_start = max(t_snap, max_end_t + step.post_hold)
        cursor_t = round(_ceil_grid(next_start), 4)
        if cursor_t <= t_snap:
            cursor_t = round(t_snap + GRID_S, 4)

    last_snap = planned[-1].t_snap if planned else GRID_S
    duration = round(max(last_snap + 0.25, cursor_t), 3)
    all_events.append({"t": round(duration - 0.05, 4), "type": "mark", "name": "flow-end"})
    return all_events, planned, duration


def encode_one_bit(src_rgba: Path, dst_1bit: Path, dither: str) -> Tuple[int, str, Tuple[int, int]]:
    """Convert an RGBA PNG into a 1-bit black-and-white (`mode == "1"`) PNG."""
    with Image.open(src_rgba) as im:
        gray = im.convert("L")
        if dither == "none":
            bw = gray.point(lambda p: 255 if p >= 205 else 0, mode="1")
        else:
            bw = gray.convert("1")
        dst_1bit.parent.mkdir(parents=True, exist_ok=True)
        bw.save(dst_1bit, format="PNG", optimize=True)
        size = bw.size
        mode = bw.mode
    return dst_1bit.stat().st_size, mode, size


class WorkerPool:
    """Thread-local persistent `ProbeWorker` manager with guaranteed cleanup."""

    def __init__(self, binary: str) -> None:
        self.binary = binary
        self._local = threading.local()
        self._lock = threading.Lock()
        self._workers: List[probe.ProbeWorker] = []

    def get(self) -> probe.ProbeWorker:
        w: Optional[probe.ProbeWorker] = getattr(self._local, "worker", None)
        if w is not None and (w.closed or w.proc.poll() is not None):
            w.close(force=True)
            w = None
            self._local.worker = None
        if w is None:
            w = probe.ProbeWorker(self.binary)
            if not w.wait_ready(20.0):
                w.close(force=True)
                raise RuntimeError(f"ProbeWorker failed to start for binary {self.binary}")
            self._local.worker = w
            with self._lock:
                self._workers.append(w)
        return w

    def reset_current(self) -> None:
        w: Optional[probe.ProbeWorker] = getattr(self._local, "worker", None)
        if w is not None:
            w.close(force=True)
            self._local.worker = None

    def close_all(self) -> None:
        with self._lock:
            workers = list(self._workers)
            self._workers.clear()
        for w in workers:
            w.close()


def run_single_flow(
    flow: FlowSpec,
    vault_ctx: VaultContext,
    pool: WorkerPool,
    out_dir: Path,
    work_root: Path,
    *,
    size: str,
    scale: int,
    render_mode: str,
    dither: str,
    grid_minor_pt: float,
    grid_major_pt: float,
    save_trees: bool,
    keep_rgba: bool,
    tree_only: bool = False,
) -> Dict[str, Any]:
    """Execute one continuous flow, render wireframe/1-bit PNGs, and evaluate all step invariants."""
    t0 = time.perf_counter()
    vw, vh = (int(x) for x in size.split("x"))
    expected_px = (vw * scale, vh * scale)
    events, planned, duration = plan_flow(flow)
    tree_at_arg = ",".join(f"{p.t_snap:.3f}" for p in planned)

    safe_name = f"{flow.group}__{flow.id}"
    flow_work = work_root / safe_name
    if flow_work.exists():
        shutil.rmtree(flow_work)
    flow_work.mkdir(parents=True, exist_ok=True)

    run_err: Optional[str] = None
    frames_dir = flow_work / "frames"
    tree_path = flow_work / "tree.json"

    for attempt in range(4):
        home_dir = flow_work / "home"
        vault_copy = flow_work / "Field Notes"
        shutil.rmtree(home_dir, ignore_errors=True)
        shutil.rmtree(vault_copy, ignore_errors=True)
        shutil.rmtree(frames_dir, ignore_errors=True)
        home_dir.mkdir(parents=True, exist_ok=True)
        frames_dir.mkdir(parents=True, exist_ok=True)
        shutil.copytree(vault_ctx.template_dir, vault_copy)

        script_path = flow_work / "script.json"
        state_path = flow_work / "state.json"
        script_path.write_text(json.dumps({"events": events}), encoding="utf-8")
        state_obj: Dict[str, Any] = {
            "mode": flow.mode,
            "left_open": flow.left_open,
            "right_open": flow.right_open,
            "settings": flow.settings,
        }
        state_path.write_text(json.dumps(state_obj), encoding="utf-8")

        argv = [
            "--script",
            str(script_path),
            "--size",
            size,
            "--scale",
            str(scale),
            "--fps",
            str(FPS),
            "--every",
            str(EVERY),
            "--duration",
            f"{duration:.3f}",
            "--tree",
            str(tree_path),
            "--tree-at",
            tree_at_arg,
        ]
        if not tree_only:
            argv += ["--out", str(frames_dir)]
        if flow.scene:
            argv += ["--scene", flow.scene]
        if flow.realtime:
            argv.append("--realtime")

        env_overrides: Dict[str, str] = {
            "HOME": str(home_dir),
            "XDG_CONFIG_HOME": str(home_dir / ".config"),
            "XDG_DATA_HOME": str(home_dir / ".local" / "share"),
            "TARN_STATE": str(state_path),
            "TARN_PROBE_STATE": str(flow_work / "probe-state.json"),
            "TARN_WIREFRAME": "1" if render_mode == "wireframe" else "0",
            "RUNE_PERF_WARN": "0",
        }
        if flow.scene not in ("welcome", "components"):
            env_overrides["TARN_FOLDER"] = str(vault_copy)
            if flow.open_note is not None:
                env_overrides["TARN_NOTE"] = flow.open_note

        timeout = max(60.0, duration * 3.5 + 30.0)
        try:
            worker = pool.get()
            res = worker.run(argv, env_overrides, timeout=timeout)
        except (BrokenPipeError, EOFError, OSError, TimeoutError) as exc:
            pool.reset_current()
            run_err = f"worker error: {exc}"
            if attempt < 3:
                time.sleep(0.5 * (attempt + 1))
                continue
            break

        if res.returncode == 0:
            run_err = None
            break

        err_text = (res.stderr or "").strip()
        run_err = (err_text.splitlines() or ["unknown headless failure"])[-1]
        if "Out of Memory" in err_text and attempt < 3:
            pool.reset_current()
            time.sleep(1.0 + attempt * 0.5)
            continue
        break

    step_results: List[Dict[str, Any]] = []
    flow_geo_issues: List[GeometryIssue] = []
    flow_ok = run_err is None
    total_img_bytes = 0
    invariants_passed = 0
    invariants_failed = 0

    if run_err is None:
        step_trees: Dict[str, List[Dict[str, Any]]] = {}
        prev_tree: Optional[List[Dict[str, Any]]] = None
        prev_img_bytes: Optional[bytes] = None

        for p in planned:
            tree_file = flow_work / f"tree.{p.index}.json"
            frame_file = frames_dir / f"frame_{p.frame_index:04d}.png"
            rel_img = Path(flow.group) / flow.id / f"{p.index + 1:02d}-{p.spec.id}.png"
            dst_img = out_dir / rel_img

            checks: List[CheckResult] = []
            img_bytes = 0
            img_mode = ""
            img_dims: Tuple[int, int] = (0, 0)
            curr_tree: List[Dict[str, Any]] = []
            curr_raw_bytes = b""

            if not tree_file.is_file():
                checks.append(CheckResult("tree_exists", False, f"missing {tree_file.name}"))
            else:
                curr_tree = json.loads(tree_file.read_text(encoding="utf-8")).get("elements", [])
                step_trees[p.spec.id] = curr_tree

            if tree_only:
                if save_trees and tree_file.is_file():
                    tree_dst = dst_img.with_suffix(".tree.json")
                    tree_dst.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(tree_file, tree_dst)
            elif not frame_file.is_file():
                checks.append(CheckResult("frame_exists", False, f"missing {frame_file.name} at t={p.t_snap:.2f}s"))
            else:
                if keep_rgba:
                    rgba_dst = out_dir / "_rgba" / rel_img
                    rgba_dst.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(frame_file, rgba_dst)
                if save_trees and tree_file.is_file():
                    tree_dst = dst_img.with_suffix(".tree.json")
                    tree_dst.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(tree_file, tree_dst)
                if render_mode == "wireframe":
                    img_bytes, img_mode, img_dims = encode_wireframe_grid(
                        frame_file,
                        curr_tree,
                        dst_img,
                        scale=scale,
                        grid_minor_pt=grid_minor_pt,
                        grid_major_pt=grid_major_pt,
                    )
                    want_mode = "P"
                else:
                    img_bytes, img_mode, img_dims = encode_one_bit(frame_file, dst_img, dither)
                    want_mode = "1"
                total_img_bytes += img_bytes
                curr_raw_bytes = dst_img.read_bytes()
                if img_mode != want_mode:
                    checks.append(CheckResult("png_mode", False, f"expected mode {want_mode!r}, got {img_mode!r}"))
                if img_dims != expected_px:
                    checks.append(CheckResult("png_size", False, f"expected {expected_px}, got {img_dims}"))

            step_geo_issues: List[GeometryIssue] = []
            if curr_tree and (tree_only or curr_raw_bytes):
                ctx = EvalContext(
                    prev_tree=prev_tree,
                    curr_tree=curr_tree,
                    step_trees=step_trees,
                    prev_img_bytes=prev_img_bytes,
                    curr_img_bytes=curr_raw_bytes,
                    viewport=(vw, vh),
                )
                invs = [iv for iv in p.spec.invariants if not (tree_only and iv.name == "frame_changed")]
                if p.spec.check_chrome:
                    invs.append(chrome_unclipped())
                checks.extend(evaluate_invariants(invs, ctx))
                step_geo_issues = analyze_tree(
                    curr_tree,
                    (vw, vh),
                    flow_id=flow.full_id,
                    step_id=p.spec.id,
                    screenshot=rel_img.as_posix() if dst_img.is_file() else None,
                )
                flow_geo_issues.extend(step_geo_issues)

            step_ok = all(c.ok for c in checks)
            invariants_passed += sum(1 for c in checks if c.ok)
            invariants_failed += sum(1 for c in checks if not c.ok)
            if not step_ok:
                flow_ok = False

            step_results.append(
                {
                    "index": p.index + 1,
                    "id": p.spec.id,
                    "title": p.spec.title,
                    "t_snap": p.t_snap,
                    "frame_index": p.frame_index,
                    "file": rel_img.as_posix() if dst_img.is_file() else None,
                    "bytes": img_bytes,
                    "mode": img_mode,
                    "dimensions": list(img_dims),
                    "ok": step_ok,
                    "checks": [{"name": c.name, "ok": c.ok, "detail": c.detail} for c in checks],
                    "geometry_issues": [
                        {
                            "severity": gi.severity,
                            "category": gi.category,
                            "check": gi.check,
                            "key": gi.key,
                            "magnitude_pt": gi.magnitude_pt,
                            "message": gi.message,
                        }
                        for gi in step_geo_issues
                    ],
                }
            )
            if curr_tree:
                prev_tree = curr_tree
            if curr_raw_bytes:
                prev_img_bytes = curr_raw_bytes

    # Always remove temporary RGBA frames and per-flow workdir right away.
    shutil.rmtree(flow_work, ignore_errors=True)
    elapsed = time.perf_counter() - t0

    return {
        "group": flow.group,
        "id": flow.id,
        "full_id": flow.full_id,
        "title": flow.title,
        "mode": flow.mode,
        "open_note": flow.open_note,
        "scene": flow.scene,
        "duration_virtual_s": duration,
        "runtime_s": round(elapsed, 3),
        "ok": flow_ok,
        "error": run_err,
        "step_count": len(step_results),
        "image_bytes": total_img_bytes,
        "invariants_passed": invariants_passed,
        "invariants_failed": invariants_failed,
        "steps": step_results,
        "_geo_issues": flow_geo_issues,
    }


def write_gallery_html(out_dir: Path, manifest: Dict[str, Any]) -> None:
    parts = [
        "<!doctype html>",
        "<meta charset='utf-8'>",
        "<title>Tarn Flow Walker (1-bit B&amp;W)</title>",
        "<style>"
        "body{font:14px/1.45 system-ui,-apple-system,sans-serif;margin:24px;background:#f4f4f4;color:#111}"
        "header{margin-bottom:24px;padding:16px 20px;background:#fff;border:1px solid #ccc}"
        "h1{margin:0 0 8px;font-size:20px}"
        "h2{margin:28px 0 12px;font-size:17px;border-bottom:1px solid #bbb;padding-bottom:4px}"
        "h3{margin:16px 0 8px;font-size:14px;color:#333}"
        ".grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(440px,1fr));gap:14px}"
        "figure{margin:0;background:#fff;border:1px solid #ccc;padding:8px}"
        "figure.fail{border-color:#b00020;background:#fff5f5}"
        "img{width:100%;height:auto;display:block;border:1px solid #ddd;image-rendering:pixelated}"
        "figcaption{margin-top:6px;font-size:12px}"
        ".meta{color:#555;font-family:ui-monospace,monospace;font-size:11px}"
        ".failtxt{color:#b00020;font-weight:600;margin-top:4px;font-family:ui-monospace,monospace;font-size:11px}"
        "</style>",
    ]
    s = manifest["summary"]
    parts.append(
        "<header>"
        f"<h1>Tarn Flow Walker &mdash; {html.escape(s['render_mode'].upper())} Capture Library</h1>"
        f"<div class='meta'>Flows: {s['flows_passed']}/{s['flows_total']} &middot; "
        f"Screenshots: {s['screenshots_total']} ({s['size']} @{s['scale']}x = {s['pixel_size']}, mode={s['expected_mode']}) &middot; "
        f"Grid: {s['grid_minor_pt']}pt / {s['grid_major_pt']}pt red 0.5pt &middot; "
        f"Invariants: {s['invariants_passed']} passed / {s['invariants_failed']} failed &middot; "
        f"Total size: {s['image_bytes']:,} B ({s['image_mib']:.2f} MiB, mean {s['mean_image_bytes']:,} B) &middot; "
        f"Runtime: {s['timing_s']['total']:.2f}s</div>"
        "</header>"
    )

    cur_group = None
    for fl in manifest["flows"]:
        if fl["group"] != cur_group:
            cur_group = fl["group"]
            parts.append(f"<h2>{html.escape(cur_group)}</h2>")
        status = "OK" if fl["ok"] else "FAIL"
        err = f" &mdash; {html.escape(fl['error'])}" if fl.get("error") else ""
        parts.append(
            f"<h3>[{status}] {html.escape(fl['full_id'])}: {html.escape(fl['title'])} "
            f"<span class='meta'>({fl['step_count']} shots, {fl['runtime_s']:.2f}s, {fl['image_bytes']:,} B)</span>{err}</h3>"
        )
        parts.append("<div class='grid'>")
        for st in fl["steps"]:
            cls = "" if st["ok"] else " class='fail'"
            img = (
                f"<a href='{html.escape(st['file'])}'><img loading='lazy' src='{html.escape(st['file'])}'></a>"
                if st.get("file")
                else ""
            )
            fails = [c for c in st["checks"] if not c["ok"]]
            fail_html = ""
            if fails:
                msgs = "; ".join(f"{c['name']}: {c['detail']}" for c in fails)
                fail_html = f"<div class='failtxt'>FAIL: {html.escape(msgs)}</div>"
            geo = st.get("geometry_issues") or []
            geo_html = ""
            if geo:
                g_msgs = " · ".join(f"[{g['severity']}] {g['check']}: {g['key']} ({g['magnitude_pt']}pt)" for g in geo[:4])
                more = f" (+{len(geo) - 4} more)" if len(geo) > 4 else ""
                geo_html = f"<div class='meta'>GEO: {html.escape(g_msgs + more)}</div>"
            parts.append(
                f"<figure{cls}>{img}<figcaption>"
                f"<strong>{st['index']:02d}. {html.escape(st['id'])}</strong> &mdash; {html.escape(st['title'])} "
                f"<div class='meta'>t={st['t_snap']:.1f}s &middot; {st['bytes']:,} B &middot; mode={st['mode']} &middot; "
                f"{st['dimensions'][0]}x{st['dimensions'][1]}</div>"
                f"{geo_html}{fail_html}</figcaption></figure>"
            )
        parts.append("</div>")

    (out_dir / "index.html").write_text("\n".join(parts) + "\n", encoding="utf-8")


def parse_args(argv: Optional[List[str]] = None) -> argparse.Namespace:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", help="Output directory (default: fresh temp dir tarn-flows-*)")
    ap.add_argument("--only", help="Regex filter on `group/flow_id`")
    ap.add_argument(
        "--area",
        action="append",
        help="Bounded UI area(s) to run (repeatable or comma-separated; see --list-areas)",
    )
    ap.add_argument(
        "--files",
        action="append",
        help="Bounded mode: map repo-relative file path(s) to affected UI flows (repeatable or comma-separated)",
    )
    ap.add_argument(
        "--changed",
        nargs="?",
        const="HEAD",
        default=None,
        metavar="REF",
        help="Bounded mode: map git-changed files vs REF (default: HEAD, plus untracked) to affected UI flows",
    )
    ap.add_argument("--list", action="store_true", help="List matching flows & step counts and exit")
    ap.add_argument("--list-areas", action="store_true", help="List named --area bounded presets and exit")
    ap.add_argument(
        "--tree-only",
        action="store_true",
        help="Fast no-GPU agent loop: skip PNG rendering, evaluate invariants + deterministic $0 geometry audit only",
    )
    ap.add_argument(
        "--fail-on",
        choices=("none", "P0", "P1", "P2"),
        default="none",
        help="Exit non-zero if deterministic geometry audit reports issues at or above this severity (default: none)",
    )
    bin_grp = ap.add_mutually_exclusive_group()
    bin_grp.add_argument("--fast", action="store_true", help="Use target/fast/tarn")
    bin_grp.add_argument("--debug", action="store_true", help="Use target/debug/tarn")
    bin_grp.add_argument("--bin", dest="bin_path", help="Explicit path to Tarn binary")
    ap.add_argument(
        "-j",
        "--jobs",
        type=int,
        default=min(4, os.cpu_count() or 4),
        help="Parallel ProbeWorker threads (default: min(4, cpu_count))",
    )
    ap.add_argument("--size", default="1440x900", help="Window size WxH in logical pt (default: 1440x900)")
    ap.add_argument("--scale", type=int, default=2, help="Display scale factor (default: 2 -> 2880x1800 so 0.5pt = 1px)")
    ap.add_argument("--render", choices=("wireframe", "1bit"), default="wireframe", help="Render mode (default: wireframe)")
    ap.add_argument("--grid-minor", type=float, default=8.0, help="Minor red 0.5pt design grid spacing in pt (default: 8.0)")
    ap.add_argument("--grid-major", type=float, default=32.0, help="Major red 0.5pt design grid spacing in pt (default: 32.0)")
    ap.add_argument("--save-trees", action="store_true", help="Save per-step .tree.json geometry next to each PNG")
    ap.add_argument("--dither", choices=("floyd", "none"), default="floyd", help="1-bit conversion mode when --render 1bit")
    ap.add_argument("--keep-rgba", action="store_true", help="Keep temporary RGBA frames under <out>/_rgba")
    return ap.parse_args(argv)


def main(argv: Optional[List[str]] = None) -> int:
    t_wall_start = time.perf_counter()
    args = parse_args(argv)

    def _filter_flows(all_flows: List[FlowSpec]) -> Tuple[List[FlowSpec], List[str]]:
        selected = list(all_flows)
        notes: List[str] = []
        requested_areas = parse_csv_args(args.area)
        file_list = parse_csv_args(args.files)
        if args.changed is not None:
            changed = git_changed_files(REPO_ROOT, args.changed)
            notes.append(f"git changed vs {args.changed}: {len(changed)} file(s)")
            file_list.extend(changed)
        if file_list:
            mapped_areas, unmatched_ui = areas_for_files(file_list)
            for a in mapped_areas:
                if a not in requested_areas:
                    requested_areas.append(a)
            if mapped_areas:
                notes.append(f"mapped areas: {', '.join(mapped_areas)}")
            elif not requested_areas:
                notes.append("no UI files mapped -> running 0 flows")
                return [], notes
            if unmatched_ui:
                notes.append(f"unmatched UI files: {', '.join(unmatched_ui[:5])}")
        if requested_areas:
            selected = select_flows_for_areas(selected, requested_areas)
        if args.only:
            selected = [f for f in selected if re.search(args.only, f.full_id)]
        return selected, notes

    if args.list_areas:
        dummy_ctx = VaultContext(template_dir=Path("."))
        print("Named --area bounded presets:\n" + format_area_table(build_flows(dummy_ctx)))
        return 0

    if args.list:
        dummy_ctx = VaultContext(template_dir=Path("."))
        flows, notes = _filter_flows(build_flows(dummy_ctx))
        for note in notes:
            print(f"[bounded] {note}")
        total_steps = 0
        for fl in flows:
            total_steps += len(fl.steps)
            print(f"{fl.full_id:<56} {len(fl.steps):>3} steps  {fl.title}")
        print(f"\n{len(flows)} flows, {total_steps} steps total")
        return 0

    fast_flag: Optional[bool] = True if args.fast else (False if args.debug else None)
    binary = probe.default_binary(fast=fast_flag, bin_path=args.bin_path)
    if not os.path.isfile(binary):
        print(f"flow_walker: binary not found at {binary} (build with `cd desktop && ./dev build`)", file=sys.stderr)
        return 2

    if args.out:
        out_dir = Path(args.out).resolve()
        out_dir.mkdir(parents=True, exist_ok=True)
    else:
        out_dir = Path(tempfile.mkdtemp(prefix="tarn-flows-")).resolve()

    work_root = Path(tempfile.mkdtemp(prefix="tarn-flow-work-")).resolve()
    pool = WorkerPool(binary)

    try:
        # 1. Bootstrap real sample vault & augment with overflowing stress fixtures
        t_boot0 = time.perf_counter()
        boot_worker = pool.get()
        vault_ctx = bootstrap_sample_vault(binary, work_root / "bootstrap", worker=boot_worker)
        t_boot = time.perf_counter() - t_boot0

        flows, bound_notes = _filter_flows(build_flows(vault_ctx))
        for note in bound_notes:
            print(f"[bounded] {note}", flush=True)
        if not flows:
            if args.changed is not None or args.files:
                print("flow_walker: no UI flows affected by the specified files/changes (pass).", flush=True)
                return 0
            print("flow_walker: no flows matched selection filters", file=sys.stderr)
            return 2

        # 2. Run flows in parallel (longest virtual durations first to minimize tail latency)
        t_cap0 = time.perf_counter()
        jobs = max(1, min(args.jobs, len(flows)))
        results_by_id: Dict[str, Dict[str, Any]] = {}
        scheduled = sorted(flows, key=lambda fl: (1 if fl.realtime else 0, plan_flow(fl)[2]), reverse=True)

        with concurrent.futures.ThreadPoolExecutor(max_workers=jobs) as ex:
            fut_map = {
                ex.submit(
                    run_single_flow,
                    fl,
                    vault_ctx,
                    pool,
                    out_dir,
                    work_root / "runs",
                    size=args.size,
                    scale=args.scale,
                    render_mode=args.render,
                    dither=args.dither,
                    grid_minor_pt=args.grid_minor,
                    grid_major_pt=args.grid_major,
                    save_trees=args.save_trees,
                    keep_rgba=args.keep_rgba,
                    tree_only=args.tree_only,
                ): fl
                for fl in scheduled
            }
            done_count = 0
            for fut in concurrent.futures.as_completed(fut_map):
                fl = fut_map[fut]
                res = fut.result()
                results_by_id[fl.full_id] = res
                done_count += 1
                tag = "OK  " if res["ok"] else "FAIL"
                extra = ""
                if res.get("error"):
                    extra = f" | {res['error']}"
                elif not res["ok"]:
                    bad_steps = [st["id"] for st in res["steps"] if not st["ok"]]
                    extra = f" | failed steps: {', '.join(bad_steps)}"
                print(
                    f"[{done_count:2d}/{len(flows):2d}] {tag} {fl.full_id:<54} "
                    f"{res['step_count']:2d} shots  {res['invariants_passed']:3d} ok / {res['invariants_failed']:2d} fail  "
                    f"{res['runtime_s']:5.2f}s  {res['image_bytes'] / 1024:6.1f} KiB{extra}",
                    flush=True,
                )

        t_capture = time.perf_counter() - t_cap0

        # Preserve declarative order and aggregate deterministic geometry audit
        ordered_results = [results_by_id[fl.full_id] for fl in flows]
        all_geo_issues: List[GeometryIssue] = []
        for r in ordered_results:
            all_geo_issues.extend(r.pop("_geo_issues", []))
        geo_summary = summarize_issues(all_geo_issues)

        # 3. Verify image library directly on disk & write reports
        t_rep0 = time.perf_counter()
        disk_pngs = [] if args.tree_only else sorted(p for p in out_dir.rglob("*.png") if "_rgba" not in p.parts)
        disk_bytes = 0
        want_mode = "tree-only" if args.tree_only else ("P" if args.render == "wireframe" else "1")
        verified_mode = True
        verified_dims = True
        vw, vh = (int(x) for x in args.size.split("x"))
        want_px = (vw * args.scale, vh * args.scale)
        for png in disk_pngs:
            disk_bytes += png.stat().st_size
            with Image.open(png) as im:
                if im.mode != want_mode:
                    verified_mode = False
                if im.size != want_px:
                    verified_dims = False

        flows_passed = sum(1 for r in ordered_results if r["ok"])
        flows_failed = len(ordered_results) - flows_passed
        screenshots_total = sum(r["step_count"] for r in ordered_results) if args.tree_only else len(disk_pngs)
        inv_passed = sum(r["invariants_passed"] for r in ordered_results)
        inv_failed = sum(r["invariants_failed"] for r in ordered_results)
        mean_bytes = int(round(disk_bytes / screenshots_total)) if screenshots_total else 0

        t_report = time.perf_counter() - t_rep0
        t_total = time.perf_counter() - t_wall_start

        manifest = {
            "binary": binary,
            "output_dir": str(out_dir),
            "render_mode": args.render,
            "size": args.size,
            "scale": args.scale,
            "pixel_size": f"{want_px[0]}x{want_px[1]}",
            "grid_minor_pt": args.grid_minor,
            "grid_major_pt": args.grid_major,
            "dither": args.dither,
            "jobs": jobs,
            "summary": {
                "flows_total": len(ordered_results),
                "flows_passed": flows_passed,
                "flows_failed": flows_failed,
                "screenshots_total": screenshots_total,
                "invariants_passed": inv_passed,
                "invariants_failed": inv_failed,
                "image_bytes": disk_bytes,
                "image_kib": round(disk_bytes / 1024.0, 2),
                "image_mib": round(disk_bytes / (1024.0 * 1024.0), 3),
                "mean_image_bytes": mean_bytes,
                "render_mode": args.render,
                "size": args.size,
                "scale": args.scale,
                "pixel_size": f"{want_px[0]}x{want_px[1]}",
                "expected_mode": want_mode,
                "grid_minor_pt": args.grid_minor,
                "grid_major_pt": args.grid_major,
                "verified_mode": verified_mode,
                "verified_dimensions": verified_dims,
                "geometry_audit": {
                    "unique_issues": geo_summary["unique_issue_count"],
                    "raw_issues": geo_summary["raw_issue_count"],
                    "by_severity": geo_summary["by_severity"],
                    "by_category": geo_summary["by_category"],
                },
                "timing_s": {
                    "vault_bootstrap": round(t_boot, 3),
                    "capture_and_encode": round(t_capture, 3),
                    "report": round(t_report, 3),
                    "total": round(t_total, 3),
                },
            },
            "flows": ordered_results,
        }
        (out_dir / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
        (out_dir / "geometry_audit.json").write_text(json.dumps(geo_summary, indent=2) + "\n", encoding="utf-8")
        if not args.tree_only:
            write_gallery_html(out_dir, manifest)

        sev_rank = {"none": -1, "P0": 0, "P1": 1, "P2": 2}
        fail_rank = sev_rank[args.fail_on]
        geo_gate_failed = [f for f in geo_summary["findings"] if sev_rank.get(f["severity"], 99) <= fail_rank]

        # Print concise summary table
        print("\n" + "=" * 78)
        print("TARN FLOW WALKER SUMMARY")
        print("=" * 78)
        print(f"  Flows              : {flows_passed} passed / {flows_failed} failed ({len(ordered_results)} total)")
        print(
            f"  Screenshots        : {screenshots_total} "
            f"({args.size} @{args.scale}x = {want_px[0]}x{want_px[1]}, render={args.render})"
        )
        if args.render == "wireframe":
            print(f"  Design grid        : 0.5pt (1px @{args.scale}x) red, minor={args.grid_minor:g}pt / major={args.grid_major:g}pt")
        print(f"  Invariants         : {inv_passed} passed / {inv_failed} failed")
        print(
            f"  Geometry audit ($0): {geo_summary['unique_issue_count']} unique findings "
            f"({geo_summary['by_severity']['P0']} P0, {geo_summary['by_severity']['P1']} P1, {geo_summary['by_severity']['P2']} P2; "
            f"{geo_summary['raw_issue_count']} raw across {screenshots_total} frames)"
        )
        print(f"  Verified mode/dim  : mode=={want_mode!r}={verified_mode}, dims=={want_px[0]}x{want_px[1]}={verified_dims}")
        print(f"  Output directory   : {out_dir}")
        print(
            f"  Image library size : {disk_bytes:,} bytes "
            f"({disk_bytes / 1024.0:.1f} KiB / {disk_bytes / (1024.0 * 1024.0):.3f} MiB, "
            f"mean {mean_bytes:,} bytes/image)"
        )
        print(
            f"  Wall-clock runtime : {t_total:.2f}s total "
            f"(vault bootstrap: {t_boot:.2f}s, capture+encode: {t_capture:.2f}s, report: {t_report:.2f}s)"
        )
        print("=" * 78)
        if geo_summary["findings"]:
            print("\nTOP GEOMETRY AUDIT FINDINGS (deterministic, $0):")
            for idx, gf in enumerate(geo_summary["findings"][:15], 1):
                print(
                    f"  {idx:2d}. [{gf['severity']}] [{gf['category']}:{gf['check']}] {gf['key']} "
                    f"(x{gf['occurrences']}, {gf['flow_count']} flows, max {gf['max_magnitude_pt']}pt) -> {gf['sample_message']}"
                )

        if flows_failed > 0 or inv_failed > 0 or not verified_mode or not verified_dims or geo_gate_failed:
            if geo_gate_failed:
                print(f"\nGEOMETRY GATE FAILED (--fail-on {args.fail_on}): {len(geo_gate_failed)} unique issue(s)")
            if flows_failed > 0 or inv_failed > 0 or not verified_mode or not verified_dims:
                print("\nFAILED CHECKS:")
            for fl in ordered_results:
                if fl["ok"]:
                    continue
                if fl.get("error"):
                    print(f"  - {fl['full_id']}: ERROR: {fl['error']}")
                for st in fl["steps"]:
                    if st["ok"]:
                        continue
                    for c in st["checks"]:
                        if not c["ok"]:
                            print(f"  - {fl['full_id']} [{st['index']:02d}-{st['id']}] {c['name']}: {c['detail']}")
            return 1
        return 0
    finally:
        pool.close_all()
        shutil.rmtree(work_root, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
