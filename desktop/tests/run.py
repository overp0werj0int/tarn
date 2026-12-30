#!/usr/bin/env python3
"""Unified external test runner for Tarn.

Drives a single compiled `tarn` binary through its external APIs (CLI, MCP,
headless `--script`/`--tree`) plus static structural lints, with parallel
execution and zero Rust test compilation.

Usage:
    python3 desktop/tests/run.py [--fast | --bin PATH] [-j JOBS] [FILTER...]
"""
from __future__ import annotations

import argparse
import os
from pathlib import Path
import subprocess
import sys
import time

DESKTOP = Path(__file__).resolve().parents[1]
ROOT = DESKTOP.parent


def resolve_target_dir() -> Path:
    if env_dir := os.environ.get("CARGO_TARGET_DIR"):
        return Path(env_dir).expanduser().resolve()
    dot_git = ROOT / ".git"
    if dot_git.is_file():
        lines = dot_git.read_text(encoding="utf-8").splitlines()
        if lines and lines[0].strip().startswith("gitdir:"):
            raw = lines[0].split(":", 1)[1].strip()
            gitdir = Path(raw)
            if not gitdir.is_absolute():
                gitdir = ROOT / gitdir
            gitdir = gitdir.resolve()
            if gitdir.parent.name == "worktrees" and gitdir.parent.parent.name == ".git":
                main_target = gitdir.parent.parent.parent / "desktop" / "target"
                if main_target.is_dir():
                    return main_target
    return DESKTOP / "target"


def run_step(label: str, cmd: list[str], cwd: Path) -> tuple[bool, float]:
    t0 = time.monotonic()
    print(f"=== {label} ===", flush=True)
    r = subprocess.run(cmd, cwd=cwd)
    dt = time.monotonic() - t0
    status = "PASS" if r.returncode == 0 else "FAIL"
    print(f"--- {label}: {status} ({dt:.1f}s) ---\n", flush=True)
    return r.returncode == 0, dt


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("filters", nargs="*", help="Filter behavior cases (skips unrelated suites when set)")
    ap.add_argument("--fast", action="store_true", help="Use target/fast/tarn (./dev build)")
    ap.add_argument("--bin", dest="bin_path", default=os.environ.get("TARN_BIN"), help="Explicit tarn binary path")
    ap.add_argument("-j", "--jobs", type=int, default=int(os.environ.get("TARN_TEST_JOBS", min(4, os.cpu_count() or 4))))
    ap.add_argument("-v", "--verbose", action="store_true", help="Print every passing behavior case")
    a = ap.parse_args()

    target_dir = resolve_target_dir()
    binary = Path(a.bin_path).expanduser().resolve() if a.bin_path else (target_dir / ("fast" if a.fast else "debug") / "tarn")
    if not binary.is_file():
        raise SystemExit(
            f"run.py: no binary at {binary}. Build it once with `cd desktop && ./dev {'build' if a.fast else 'app'}`."
        )
    mtime = time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(binary.stat().st_mtime))
    print(f"Using binary: {binary} (built {mtime})", flush=True)

    py = sys.executable
    t_total = time.monotonic()
    failed: list[str] = []

    if a.filters:
        cases_cmd = [py, str(DESKTOP / "tests/cases.py"), "--bin", str(binary), "-j", str(a.jobs), *a.filters]
        if not a.verbose:
            cases_cmd.append("-q")
        ok, _ = run_step("behavior cases", cases_cmd, DESKTOP)
        if not ok:
            failed.append("behavior cases")
    else:
        steps: list[tuple[str, list[str], Path]] = [
            ("lint", [py, str(DESKTOP / "tests/lint.py")], ROOT),
            ("specs", [py, str(ROOT / "docs/reader-writer/tools/check-specs.py")], ROOT),
            ("agent-eval (CLI + MCP)", [py, str(ROOT / "tools/agent-eval/check.py"), "--bin", str(binary)], ROOT),
            ("component FSM", [py, str(DESKTOP / "tests/component_fsm.py"), "--bin", str(binary), "-j", str(a.jobs)], DESKTOP),
            ("invariants", [py, str(DESKTOP / "tests/invariants.py"), "--bin", str(binary), "-j", str(a.jobs)], DESKTOP),
            (
                "behavior cases",
                [py, str(DESKTOP / "tests/cases.py"), "--bin", str(binary), "-j", str(a.jobs)]
                + ([] if a.verbose else ["-q"]),
                DESKTOP,
            ),
        ]
        for label, cmd, cwd in steps:
            ok, _ = run_step(label, cmd, cwd)
            if not ok:
                failed.append(label)

    wall = time.monotonic() - t_total
    if failed:
        print(f"SUITE FAILED ({wall:.1f}s): {', '.join(failed)}", file=sys.stderr)
        return 1
    print(f"ALL SUITES PASSED ({wall:.1f}s)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
