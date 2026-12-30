#!/usr/bin/env python3
"""Historical bug-replay harness for Tarn.

Reintroduces source-only bug patches from `tools/bug-replay/manifest.json` one at a
time inside an isolated git worktree with a dedicated `CARGO_TARGET_DIR`, runs Tarn's
external check suite (fail-fast), and fails if any expected-RED bug stops being caught.

Examples:
    python3 tools/bug-replay/replay.py --ids B029,B164
    python3 tools/bug-replay/replay.py --ci --shard 1/4
"""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parents[1].resolve()
MAIN_TARGET = (REPO_ROOT / "desktop" / "target").resolve()
DEFAULT_MANIFEST = SCRIPT_DIR / "manifest.json"

CASE_DIRS = (
    "attachments", "board", "canvas", "editor", "help", "map", "outline",
    "palette", "reader", "search", "settings", "sheet", "sidebar", "tabs",
    "trash", "ui", "welcome", "writer", "zen",
)

FILE_TO_CASE_HINTS = {
    "board": ["board"],
    "map": ["map"],
    "canvas": ["canvas"],
    "preview": ["reader", "ui"],
    "reader": ["reader", "help"],
    "editor": ["editor", "writer"],
    "writer": ["writer", "editor"],
    "wysiwym": ["editor", "writer"],
    "sidebar": ["sidebar", "search"],
    "outline": ["outline"],
    "palette": ["palette"],
    "settings": ["settings"],
    "sheet": ["sheet"],
    "tabs": ["tabs"],
    "trash": ["trash"],
    "welcome": ["welcome"],
    "help": ["help"],
    "attach": ["attachments"],
    "image": ["attachments", "reader"],
    "zen": ["zen"],
    "search": ["search"],
    "find": ["editor", "reader"],
    "layer": ["ui", "palette", "sidebar"],
    "menu": ["ui", "sidebar"],
    "titlebar": ["tabs", "ui"],
    "focus": ["ui", "sidebar", "editor"],
    "keys": ["ui", "editor", "reader"],
    "keymap": ["settings", "help"],
    "lock": ["ui", "editor"],
    "roles": ["ui", "reader"],
    "theme": ["settings", "ui"],
    "tokens": ["ui"],
    "components": ["ui"],
    "front_matter": ["reader", "board", "map"],
    "blocks": ["reader", "map"],
    "md": ["reader", "writer"],
    "format": ["writer", "editor"],
}


def infer_case_filters(patch_text: str) -> list[str]:
    files = re.findall(r"^\+\+\+ b/(.+)$", patch_text, flags=re.M)
    joined = " ".join(files).lower()
    found: list[str] = []
    for key, dirs in FILE_TO_CASE_HINTS.items():
        if key in joined:
            for d in dirs:
                if d not in found and d in CASE_DIRS:
                    found.append(d)
    return found[:3]


def run_cmd(cmd: list[str], cwd: Path, env: dict[str, str], timeout: int = 300) -> tuple[int, str]:
    p = subprocess.run(
        cmd,
        cwd=cwd,
        env=env,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        timeout=timeout,
    )
    return p.returncode, p.stdout


def run_cmd_fail_fast(
    cmd: list[str],
    cwd: Path,
    env: dict[str, str],
    fail_prefix: str = "FAIL  ",
    timeout: int = 300,
) -> tuple[int, str]:
    proc = subprocess.Popen(
        cmd,
        cwd=cwd,
        env=env,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        start_new_session=True,
    )
    lines: list[str] = []
    deadline = time.monotonic() + timeout
    early_fail = False
    try:
        assert proc.stdout is not None
        for line in proc.stdout:
            lines.append(line)
            if line.startswith(fail_prefix):
                early_fail = True
                break
            if time.monotonic() > deadline:
                break
    finally:
        if proc.poll() is None:
            try:
                os.killpg(proc.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                try:
                    os.killpg(proc.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                proc.wait(timeout=5)
    rc = 1 if early_fail else (proc.returncode if proc.returncode is not None else 1)
    return rc, "".join(lines)


def extract_failure_line(output: str) -> str:
    lines = [l.strip() for l in output.splitlines() if l.strip()]
    for l in lines:
        if any(k in l for k in ("FAIL", "error[", "error:", "AssertionError", "panicked")):
            return l[:240]
    return (lines[-1] if lines else "")[:240]


def reset_wt(wt: Path) -> None:
    subprocess.run(["git", "-C", str(wt), "reset", "--hard", "HEAD"], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    subprocess.run(["git", "-C", str(wt), "clean", "-fd"], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def build_binary(wt: Path, target_dir: Path, env: dict[str, str], use_dev_fast: bool) -> tuple[int, str, Path]:
    if use_dev_fast:
        rc, out = run_cmd(["./dev", "build"], wt / "desktop", env, timeout=600)
        return rc, out, target_dir / "fast" / "tarn"
    rc, out = run_cmd(["cargo", "build", "--locked"], wt / "desktop", env, timeout=900)
    return rc, out, target_dir / "debug" / "tarn"


def replay_one(
    bug_id: str,
    patch_path: Path,
    wt: Path,
    target_dir: Path,
    jobs: int,
    use_dev_fast: bool,
) -> dict:
    t0 = time.monotonic()
    patch_text = patch_path.read_text(encoding="utf-8")
    env = os.environ.copy()
    env["CARGO_TARGET_DIR"] = str(target_dir)
    py = sys.executable

    reset_wt(wt)
    try:
        touched = re.findall(r"^\+\+\+ b/(.+)$", patch_text, flags=re.M)
        for tf in touched:
            if tf.startswith(("desktop/tests/", "tools/", "docs/", "design/", "site/")) or "gui_tests" in tf:
                return {
                    "id": bug_id,
                    "verdict": "INVALID_PATCH",
                    "caught_by": None,
                    "excerpt": f"Non-source path in patch: {tf}",
                    "elapsed_s": round(time.monotonic() - t0, 2),
                }

        rc, out = run_cmd(["git", "apply", str(patch_path)], wt, env, timeout=30)
        if rc != 0:
            return {
                "id": bug_id,
                "verdict": "APPLY_ERROR",
                "caught_by": None,
                "excerpt": extract_failure_line(out),
                "elapsed_s": round(time.monotonic() - t0, 2),
            }

        # Stage 1: lint.py
        rc, out = run_cmd([py, str(wt / "desktop/tests/lint.py")], wt, env, timeout=60)
        if rc != 0:
            return {"id": bug_id, "verdict": "RED", "caught_by": "lint", "excerpt": extract_failure_line(out), "elapsed_s": round(time.monotonic() - t0, 2)}

        # Stage 2: specs
        rc, out = run_cmd([py, str(wt / "docs/reader-writer/tools/check-specs.py")], wt, env, timeout=60)
        if rc != 0:
            return {"id": bug_id, "verdict": "RED", "caught_by": "specs", "excerpt": extract_failure_line(out), "elapsed_s": round(time.monotonic() - t0, 2)}

        # Stage 3: compile
        rc, out, bin_path = build_binary(wt, target_dir, env, use_dev_fast)
        if rc != 0:
            return {"id": bug_id, "verdict": "RED", "caught_by": "compile", "excerpt": extract_failure_line(out), "elapsed_s": round(time.monotonic() - t0, 2)}

        # Stage 4: agent-eval
        rc, out = run_cmd([py, str(wt / "tools/agent-eval/check.py"), "--bin", str(bin_path)], wt, env, timeout=120)
        if rc != 0:
            return {"id": bug_id, "verdict": "RED", "caught_by": "agent-eval", "excerpt": extract_failure_line(out), "elapsed_s": round(time.monotonic() - t0, 2)}

        # Stage 5: universal invariants
        rc, out = run_cmd_fail_fast([py, str(wt / "desktop/tests/invariants.py"), "--bin", str(bin_path), "-j", str(jobs)], wt / "desktop", env, timeout=180)
        if rc != 0:
            return {"id": bug_id, "verdict": "RED", "caught_by": "invariants", "excerpt": extract_failure_line(out), "elapsed_s": round(time.monotonic() - t0, 2)}

        # Stage 6: targeted behavior cases
        filters = infer_case_filters(patch_text)
        if filters:
            rc, out = run_cmd_fail_fast([py, str(wt / "desktop/tests/cases.py"), "--bin", str(bin_path), "-j", str(jobs), "-q", *filters], wt / "desktop", env, timeout=240)
            if rc != 0:
                return {"id": bug_id, "verdict": "RED", "caught_by": f"behavior-cases({','.join(filters)})", "excerpt": extract_failure_line(out), "elapsed_s": round(time.monotonic() - t0, 2)}

        # Stage 7: component FSM
        rc, out = run_cmd_fail_fast([py, str(wt / "desktop/tests/component_fsm.py"), "--bin", str(bin_path), "-j", str(jobs)], wt / "desktop", env, timeout=180)
        if rc != 0:
            return {"id": bug_id, "verdict": "RED", "caught_by": "component-fsm", "excerpt": extract_failure_line(out), "elapsed_s": round(time.monotonic() - t0, 2)}

        # Stage 8: remaining behavior cases
        remaining = [d for d in CASE_DIRS if d not in filters] if filters else []
        rc, out = run_cmd_fail_fast([py, str(wt / "desktop/tests/cases.py"), "--bin", str(bin_path), "-j", str(jobs), "-q", *remaining], wt / "desktop", env, timeout=300)
        if rc != 0:
            return {"id": bug_id, "verdict": "RED", "caught_by": "behavior-cases", "excerpt": extract_failure_line(out), "elapsed_s": round(time.monotonic() - t0, 2)}

        return {"id": bug_id, "verdict": "GREEN", "caught_by": None, "excerpt": "", "elapsed_s": round(time.monotonic() - t0, 2)}
    finally:
        reset_wt(wt)


def has_dev_nightly() -> bool:
    toolchain = os.environ.get("TARN_DEV_TOOLCHAIN", "nightly-2026-11-17")
    p = subprocess.run(["rustup", "run", toolchain, "rustc", "-V"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return p.returncode == 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--manifest", type=Path, default=DEFAULT_MANIFEST)
    ap.add_argument("--wt", type=Path, help="Existing isolated git worktree (default: auto temp worktree)")
    ap.add_argument("--target", type=Path, help="Isolated CARGO_TARGET_DIR (default: auto temp target)")
    ap.add_argument("--out", type=Path, help="Write JSON results here")
    ap.add_argument("-j", "--jobs", type=int, default=min(4, os.cpu_count() or 4))
    ap.add_argument("--ids", default="", help="Comma-separated bug IDs to replay")
    ap.add_argument("--all", action="store_true", help="Replay both expected-red and expected-green bugs")
    ap.add_argument("--ci", action="store_true", help="Fail if any expected-red bug goes GREEN or errors")
    ap.add_argument("--shard", default="", help="Run shard I/N (1-indexed), e.g. 1/4")
    ap.add_argument("--cargo", action="store_true", help="Use stable `cargo build` instead of `./dev build`")
    a = ap.parse_args()

    manifest = json.loads(a.manifest.read_text(encoding="utf-8"))
    entries = manifest["bugs"]
    if a.ids:
        wanted = {x.strip() for x in a.ids.split(",") if x.strip()}
        entries = [e for e in entries if e["id"] in wanted]
    elif not a.all:
        entries = [e for e in entries if e["expected"] == "red"]

    if a.shard:
        i_str, n_str = a.shard.split("/", 1)
        si, sn = int(i_str), int(n_str)
        assert 1 <= si <= sn, f"invalid shard {a.shard}"
        entries = [e for idx, e in enumerate(entries) if idx % sn == (si - 1)]

    use_dev_fast = (not a.cargo) and has_dev_nightly()
    temp_root: Path | None = None
    created_wt = False
    try:
        if a.wt:
            wt = a.wt.resolve()
        else:
            temp_root = Path(tempfile.mkdtemp(prefix="tarn-bug-replay-"))
            wt = temp_root / "wt"
            subprocess.run(["git", "-C", str(REPO_ROOT), "worktree", "add", "--detach", str(wt), "HEAD"], check=True)
            created_wt = True
        if a.target:
            target = a.target.resolve()
        else:
            if temp_root is None:
                temp_root = Path(tempfile.mkdtemp(prefix="tarn-bug-replay-"))
            target = temp_root / "target"
            target.mkdir(parents=True, exist_ok=True)

        if wt == REPO_ROOT:
            raise SystemExit(f"REFUSED: --wt must not be main repo {REPO_ROOT}")
        if target == MAIN_TARGET or MAIN_TARGET in target.parents:
            raise SystemExit(f"REFUSED: --target must not be inside {MAIN_TARGET}")

        results: list[dict] = []
        regressions: list[dict] = []
        errors: list[dict] = []
        t0 = time.monotonic()
        for idx, entry in enumerate(entries, 1):
            patch_path = a.manifest.parent / entry["patch"]
            res = replay_one(entry["id"], patch_path, wt, target, a.jobs, use_dev_fast)
            res["expected"] = entry["expected"]
            results.append(res)
            if res["verdict"] not in ("RED", "GREEN"):
                errors.append(res)
            elif entry["expected"] == "red" and res["verdict"] == "GREEN":
                regressions.append(res)
            print(
                f"[{idx:3d}/{len(entries)}] {entry['id']}: {res['verdict']:11s} "
                f"(expected={entry['expected']:5s}, {res['elapsed_s']:5.1f}s) by={res['caught_by'] or '-'}",
                flush=True,
            )

        if a.out:
            a.out.parent.mkdir(parents=True, exist_ok=True)
            a.out.write_text(json.dumps({
                "elapsed_s": round(time.monotonic() - t0, 1),
                "total": len(results),
                "red": sum(1 for r in results if r["verdict"] == "RED"),
                "green": sum(1 for r in results if r["verdict"] == "GREEN"),
                "regressions": [r["id"] for r in regressions],
                "errors": [r["id"] for r in errors],
                "results": results,
            }, indent=2) + "\n", encoding="utf-8")

        print(
            f"\nReplay complete ({time.monotonic() - t0:.1f}s): "
            f"RED={sum(1 for r in results if r['verdict']=='RED')}, "
            f"GREEN={sum(1 for r in results if r['verdict']=='GREEN')}, "
            f"REGRESSIONS={len(regressions)}, ERRORS={len(errors)}"
        )
        if regressions:
            print("REGRESSIONS (expected RED but went GREEN):", ", ".join(r["id"] for r in regressions))
        if errors:
            print("ERRORS:", ", ".join(f"{r['id']}({r['verdict']})" for r in errors))
        if a.ci and (regressions or errors):
            return 1
        return 0 if not errors else 1
    finally:
        if created_wt:
            subprocess.run(["git", "-C", str(REPO_ROOT), "worktree", "remove", "--force", str(wt)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        if temp_root:
            shutil.rmtree(temp_root, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
