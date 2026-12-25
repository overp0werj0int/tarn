#!/usr/bin/env python3
"""Run Rune fork checks and tests sequentially, file-by-file, strictly single-threaded.

Prevents multi-rustc and multi-test memory spikes on the large `rune` crate by:
  1. Forcing CARGO_BUILD_JOBS=1, RUST_TEST_THREADS=1, RAYON_NUM_THREADS=1,
     CARGO_INCREMENTAL=0, and low CPU/IO priority.
  2. Never building the full 1,171-file `rune --lib --test` monolith at once: for
     `rune` unit tests, stages a zero-copy btrfs reflink workspace in
     `<rune-dir>/target/rune-test-stage` (leaving the git tree untouched) and stubs
     all unrelated leaf `*_tests.rs` / `runtime/tests/*.rs` files so rustc compiles
     only the requested file(s) or small shard at a time.
  3. Building at most one Cargo target at a time (`--no-run`, `--profile test-quick`).
  4. Running each test file/module in its own fresh process with `--test-threads=1`,
     so all heap, font, layout, and GPU memory is reclaimed by the OS between files.
  5. Monitoring live rustc RSS and SIGSTOP state during builds, enforcing timeouts,
     and printing a per-file summary with elapsed time and peak RSS.

Examples:
  tools/rune-test.py check -p rune-text -p rune
  tools/rune-test.py file crates/rune/tests/integration/modal_keeps.rs \\
                          crates/rune/src/runtime/input/field_menu_tests.rs
  tools/rune-test.py integration modal_keeps field_menu_key_caret
  tools/rune-test.py unit -p rune-text layout::cache_tests
  tools/rune-test.py unit -p rune runtime::input::field_menu_tests
"""

import argparse
import json
import os
import re
import selectors
import shutil
import signal
import subprocess
import sys
import time
from pathlib import Path


DEFAULT_RUNE_DIR = Path("/home/p0werj0int/Projects/rune-quire")
DEFAULT_CRANELIFT_TOOLCHAIN = os.environ.get("TARN_DEV_TOOLCHAIN", "nightly-2026-11-17")
STALL_RE = re.compile(r"^test (\S+) has been running for over \d+ seconds")
TEST_RESULT_RE = re.compile(
    r"test result:\s+(\w+)\.\s+(\d+) passed;\s+(\d+) failed;\s+(\d+) ignored;"
)
PUB_OR_MOD_RE = re.compile(
    r"^\s*(?:"
    r"pub(?:\([^)]*\))?\s+(?:fn|struct|enum|type|const|static|trait|mod|use|macro_rules)\b"
    r"|(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*;"
    r"|macro_rules!"
    r")",
    re.M,
)
INCLUDE_RE = re.compile(r"\binclude!\s*\(")
STUB_BYTES = b"// stubbed by rune-test.py\n"


def find_real_cargo():
    """Prefer the direct rustup/cargo binary over any kache shim so systemd-run
    MemoryMax / MemorySwapMax cgroup limits actually apply to rustc children."""
    direct = Path.home() / ".cargo" / "bin" / "cargo"
    if direct.is_file() and os.access(direct, os.X_OK):
        return str(direct)
    return shutil.which("cargo") or "cargo"


def make_env(target_dir=None, extra=None, incremental=True):
    env = os.environ.copy()
    env["CARGO_BUILD_JOBS"] = "1"
    env["RUST_TEST_THREADS"] = "1"
    env["RAYON_NUM_THREADS"] = "1"
    env["TOKIO_WORKER_THREADS"] = "1"
    # Incremental compilation retains the full dep-graph in rustc RAM and pushes
    # `rune` compiles past desktop memory limits; keep it enabled for smaller crates.
    if not incremental:
        env["CARGO_INCREMENTAL"] = "0"
    # Do not forward rustc outside our systemd-run cgroup via kache/sccache wrappers.
    env.pop("RUSTC_WRAPPER", None)
    env.pop("RUSTC_WORKSPACE_WRAPPER", None)
    if target_dir is not None:
        env["CARGO_TARGET_DIR"] = str(target_dir)
    else:
        env.pop("CARGO_TARGET_DIR", None)
    if extra:
        env.update(extra)
    return env


def has_systemd_scope():
    if not shutil.which("systemd-run"):
        return False
    r = subprocess.run(
        ["systemd-run", "--user", "--scope", "--quiet", "true"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    return r.returncode == 0


def _memory_high(mem_limit):
    m = re.fullmatch(r"(\d+(?:\.\d+)?)\s*([KMGkmg])", str(mem_limit).strip())
    if not m:
        return None
    val = float(m.group(1))
    unit = m.group(2).upper()
    scale = {"K": 1 / 1024.0, "M": 1.0, "G": 1024.0}[unit]
    mb = int(val * scale * 0.75)
    return f"{mb}M" if mb > 0 else None


def wrap_low_priority(cmd, mem_limit, use_systemd, swap_limit="2G"):
    wrapped = list(cmd)
    if shutil.which("nice"):
        wrapped = ["nice", "-n", "19"] + wrapped
    if shutil.which("ionice"):
        wrapped = ["ionice", "-c", "3"] + wrapped
    if use_systemd and mem_limit and mem_limit != "0":
        systemd_cmd = [
            "systemd-run",
            "--user",
            "--scope",
            "--quiet",
            "-p",
            f"MemoryMax={mem_limit}",
        ]
        mem_high = _memory_high(mem_limit)
        if mem_high:
            systemd_cmd.extend(["-p", f"MemoryHigh={mem_high}"])
        if swap_limit is not None and str(swap_limit) != "":
            systemd_cmd.extend(["-p", f"MemorySwapMax={swap_limit}"])
        systemd_cmd.extend([
            "-p",
            "CPUWeight=20",
            "-p",
            "IOWeight=20",
            "--",
        ])
        wrapped = systemd_cmd + wrapped
    return wrapped


def terminate_group(proc):
    try:
        pgid = os.getpgid(proc.pid)
    except ProcessLookupError:
        return
    for sig, wait_s in ((signal.SIGTERM, 2.0), (signal.SIGKILL, 2.0)):
        try:
            os.killpg(pgid, sig)
        except ProcessLookupError:
            return
        deadline = time.monotonic() + wait_s
        while time.monotonic() < deadline:
            if proc.poll() is not None:
                return
            time.sleep(0.05)


def active_rustc_stats(marker_dir):
    """Inspect active rustc/linker processes working inside marker_dir: (total_rss_mb, stopped)."""
    marker = str(marker_dir)
    total_kb = 0
    stopped = []
    try:
        entries = os.listdir("/proc")
    except OSError:
        return 0.0, []
    for entry in entries:
        if not entry.isdigit():
            continue
        pid = int(entry)
        try:
            with open(f"/proc/{pid}/comm", "r", encoding="utf-8", errors="replace") as f:
                comm = f.read().strip()
            if comm not in ("rustc", "rust-lld", "ld", "lld", "cargo"):
                continue
            with open(f"/proc/{pid}/cmdline", "rb") as f:
                cmdline = f.read().decode("utf-8", errors="replace")
            if marker not in cmdline:
                continue
            rss_kb = 0
            state = ""
            with open(f"/proc/{pid}/status", "r", encoding="utf-8", errors="replace") as f:
                for line in f:
                    if line.startswith("VmRSS:"):
                        rss_kb = int(line.split()[1])
                    elif line.startswith("State:"):
                        state = line.split()[1]
            total_kb += rss_kb
            if state == "T":
                stopped.append((pid, comm, rss_kb / 1024.0))
        except (OSError, ValueError, IndexError):
            continue
    return total_kb / 1024.0, stopped


def run_bounded(
    cmd,
    cwd,
    env,
    stall_secs=180.0,
    max_secs=600.0,
    stream=True,
    capture_lines=False,
):
    """Run cmd in its own process group, streaming output and measuring peak RSS (MB)."""
    start = time.monotonic()
    last_progress = start
    proc = subprocess.Popen(
        cmd,
        cwd=str(cwd),
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        start_new_session=True,
        bufsize=0,
    )
    sel = selectors.DefaultSelector()
    sel.register(proc.stdout, selectors.EVENT_READ)
    buf = b""
    captured = []
    timed_out = None

    def on_line(raw_line):
        nonlocal last_progress
        text = raw_line.decode("utf-8", errors="replace")
        if capture_lines:
            captured.append(text)
        if stream:
            sys.stdout.write(text)
            sys.stdout.flush()
        if not STALL_RE.match(text.strip()):
            last_progress = time.monotonic()

    try:
        while True:
            now = time.monotonic()
            if stall_secs > 0 and now - last_progress >= stall_secs:
                timed_out = f"stalled for {now - last_progress:.0f}s (limit {stall_secs:.0f}s)"
                break
            if max_secs > 0 and now - start >= max_secs:
                timed_out = f"exceeded wall limit {max_secs:.0f}s"
                break
            events = sel.select(timeout=0.5)
            if not events:
                if proc.poll() is not None:
                    break
                continue
            chunk = os.read(proc.stdout.fileno(), 4096)
            if not chunk:
                break
            buf += chunk
            while b"\n" in buf:
                line, buf = buf.split(b"\n", 1)
                on_line(line + b"\n")
        if buf:
            on_line(buf)
    finally:
        sel.close()
        if proc.stdout:
            proc.stdout.close()

    if timed_out is not None:
        terminate_group(proc)
        try:
            _, _, rusage = os.wait4(proc.pid, 0)
            rss_mb = rusage.ru_maxrss / 1024.0
        except ChildProcessError:
            rss_mb = 0.0
        sys.stderr.write(f"\nrune-test: aborted: {timed_out}\n")
        sys.stderr.flush()
        return 124, time.monotonic() - start, rss_mb, captured

    try:
        _, status, rusage = os.wait4(proc.pid, 0)
        rc = os.waitstatus_to_exitcode(status)
        rss_mb = rusage.ru_maxrss / 1024.0
    except ChildProcessError:
        rc = proc.wait()
        rss_mb = 0.0
    return rc, time.monotonic() - start, rss_mb, captured


def has_cranelift_toolchain(toolchain):
    """Return True if the nightly toolchain with Cranelift is installed."""
    rustup = shutil.which("rustup")
    if not rustup:
        return False
    r = subprocess.run(
        [rustup, "run", toolchain, "rustc", "-V"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    return r.returncode == 0


def cranelift_cargo_args(profile, pkg="rune"):
    """Extra cargo args to compile `pkg` (and `rune`) with Cranelift (far lower RAM and faster
    than LLVM) while keeping third-party dependencies on LLVM. Forces `codegen-units=1` so
    rustc never holds multiple parallel CGUs in RAM simultaneously."""
    args = [
        f"+{DEFAULT_CRANELIFT_TOOLCHAIN}",
        "--config",
        "unstable.codegen-backend=true",
        "--config",
        f'profile.{profile}.codegen-backend="cranelift"',
        "--config",
        f'profile.{profile}.package."*".codegen-backend="llvm"',
        "--config",
        f'profile.{profile}.package.rune.codegen-backend="cranelift"',
        "--config",
        f"profile.{profile}.package.rune.codegen-units=1",
    ]
    if pkg and pkg != "rune":
        args.extend([
            "--config",
            f'profile.{profile}.package.{pkg}.codegen-backend="cranelift"',
            "--config",
            f"profile.{profile}.package.{pkg}.codegen-units=1",
        ])
    args.extend([
        "--config",
        'build.rustflags=["-Clink-arg=-fuse-ld=lld", "-Cunsafe-allow-abi-mismatch=target-feature"]',
    ])
    return args


def build_test_binary(
    work_dir,
    pkg,
    target_args,
    profile,
    env,
    mem_limit,
    use_systemd,
    max_secs,
    use_cranelift=False,
    swap_limit="2G",
):
    """Build a single test target with -j 1 and return its executable path."""
    build_env = env.copy()
    if pkg == "rune":
        build_env["CARGO_INCREMENTAL"] = "0"
    extra_cargo = []
    if use_cranelift:
        extra_cargo = cranelift_cargo_args(profile, pkg)
        base_target = build_env.get("CARGO_TARGET_DIR")
        if base_target:
            build_env["CARGO_TARGET_DIR"] = str(Path(base_target) / "cranelift")
        else:
            build_env["CARGO_TARGET_DIR"] = str(Path(work_dir) / "target" / "cranelift")
    cmd = (
        [find_real_cargo()]
        + extra_cargo
        + [
            "test",
            "-j",
            "1",
            "-p",
            pkg,
            "--profile",
            profile,
            "--no-run",
            "--message-format=json-render-diagnostics",
        ]
        + list(target_args)
    )
    full_cmd = wrap_low_priority(cmd, mem_limit, use_systemd, swap_limit=swap_limit)
    print(f"[build] {' '.join(cmd)}", flush=True)

    start = time.monotonic()
    last_heartbeat = start
    peak_live_rss = 0.0
    proc = subprocess.Popen(
        full_cmd,
        cwd=str(work_dir),
        env=build_env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        start_new_session=True,
        bufsize=0,
    )
    sel = selectors.DefaultSelector()
    sel.register(proc.stdout, selectors.EVENT_READ, "out")
    sel.register(proc.stderr, selectors.EVENT_READ, "err")
    out_buf = b""
    err_buf = b""
    exe_path = None
    timed_out = None

    def handle_out(line_bytes):
        nonlocal exe_path
        try:
            msg = json.loads(line_bytes.decode("utf-8", errors="replace"))
        except json.JSONDecodeError:
            return
        if msg.get("reason") == "compiler-artifact":
            if msg.get("executable") and msg.get("profile", {}).get("test"):
                exe_path = msg["executable"]
        elif msg.get("reason") == "compiler-message":
            rendered = msg.get("message", {}).get("rendered")
            if rendered:
                sys.stderr.write(rendered)
                sys.stderr.flush()

    def handle_err(line_bytes):
        sys.stderr.write(line_bytes.decode("utf-8", errors="replace"))
        sys.stderr.flush()

    open_streams = 2
    try:
        while open_streams > 0:
            now = time.monotonic()
            if max_secs > 0 and now - start >= max_secs:
                timed_out = f"build exceeded {max_secs:.0f}s"
                break
            if now - last_heartbeat >= 20.0:
                live_rss, stopped = active_rustc_stats(work_dir)
                peak_live_rss = max(peak_live_rss, live_rss)
                stop_note = ""
                if stopped:
                    desc = ", ".join(f"{c}({p})@{mb:.0f}MB" for p, c, mb in stopped)
                    stop_note = f" STOPPED=[{desc}]"
                print(
                    f"[build] compiling... elapsed={now - start:.0f}s live_rss={live_rss:.0f}MB{stop_note}",
                    flush=True,
                )
                last_heartbeat = now
            events = sel.select(timeout=0.5)
            if not events:
                if proc.poll() is not None:
                    break
                continue
            for key, _ in events:
                chunk = os.read(key.fd, 8192)
                if not chunk:
                    sel.unregister(key.fileobj)
                    open_streams -= 1
                    continue
                if key.data == "out":
                    out_buf += chunk
                    while b"\n" in out_buf:
                        line, out_buf = out_buf.split(b"\n", 1)
                        handle_out(line)
                else:
                    err_buf += chunk
                    while b"\n" in err_buf:
                        line, err_buf = err_buf.split(b"\n", 1)
                        handle_err(line + b"\n")
        if out_buf:
            handle_out(out_buf)
        if err_buf:
            handle_err(err_buf)
    finally:
        sel.close()
        if proc.stdout:
            proc.stdout.close()
        if proc.stderr:
            proc.stderr.close()

    if timed_out is not None:
        terminate_group(proc)
        try:
            _, _, rusage = os.wait4(proc.pid, 0)
            rss_mb = max(rusage.ru_maxrss / 1024.0, peak_live_rss)
        except ChildProcessError:
            rss_mb = peak_live_rss
        sys.stderr.write(f"\nrune-test: {timed_out}\n")
        return None, 124, time.monotonic() - start, rss_mb

    try:
        _, status, rusage = os.wait4(proc.pid, 0)
        rc = os.waitstatus_to_exitcode(status)
        rss_mb = max(rusage.ru_maxrss / 1024.0, peak_live_rss)
    except ChildProcessError:
        rc = proc.wait()
        rss_mb = peak_live_rss
    elapsed = time.monotonic() - start
    print(f"[build] done rc={rc} elapsed={elapsed:.1f}s peak_rss={rss_mb:.0f}MB", flush=True)
    return exe_path, rc, elapsed, rss_mb


def list_tests_in_binary(exe_path, cwd, env):
    r = subprocess.run(
        [exe_path, "--list", "--format", "terse"],
        cwd=str(cwd),
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    if r.returncode != 0:
        sys.stderr.write(r.stderr)
        return []
    tests = []
    for line in r.stdout.splitlines():
        if line.endswith(": test"):
            tests.append(line[:-6])
    return tests


def group_tests_by_module(tests, depth=None):
    groups = {}
    for name in tests:
        parts = name.split("::")
        if len(parts) == 1:
            mod = "<root>"
        elif depth is not None:
            mod = "::".join(parts[: min(depth, len(parts) - 1)])
        else:
            mod = "::".join(parts[:-1])
        groups.setdefault(mod, []).append(name)
    return groups


def run_module_batch(
    exe_path,
    mod_label,
    test_names,
    cwd,
    env,
    mem_limit,
    use_systemd,
    stall_secs,
    file_timeout,
    swap_limit="2G",
):
    """Run one file/module's tests in a single dedicated, single-threaded OS process."""
    cmd = [exe_path, "--test-threads=1", "--exact"] + list(test_names)
    full_cmd = wrap_low_priority(cmd, mem_limit, use_systemd, swap_limit=swap_limit)
    print(f"\n[run] {mod_label} ({len(test_names)} test(s))", flush=True)
    rc, elapsed, rss_mb, lines = run_bounded(
        full_cmd,
        cwd=cwd,
        env=env,
        stall_secs=stall_secs,
        max_secs=file_timeout,
        stream=True,
        capture_lines=True,
    )
    passed = failed = ignored = 0
    for line in lines:
        m = TEST_RESULT_RE.search(line)
        if m:
            passed = int(m.group(2))
            failed = int(m.group(3))
            ignored = int(m.group(4))
    return {
        "module": mod_label,
        "rc": rc,
        "passed": passed,
        "failed": failed,
        "ignored": ignored,
        "elapsed": elapsed,
        "rss_mb": rss_mb,
    }


def print_summary(results):
    print("\n=== rune-test summary ===", flush=True)
    total_passed = sum(r["passed"] for r in results)
    total_failed = sum(r["failed"] for r in results)
    total_ignored = sum(r["ignored"] for r in results)
    peak_rss = max((r["rss_mb"] for r in results), default=0.0)
    total_secs = sum(r["elapsed"] for r in results)
    for r in results:
        status = "PASS" if r["rc"] == 0 else f"FAIL(rc={r['rc']})"
        print(
            f"  {status:12s} {r['module']:48s} "
            f"{r['passed']:3d} ok / {r['failed']:2d} fail / {r['ignored']:2d} ign "
            f"{r['elapsed']:6.2f}s  rss={r['rss_mb']:5.0f}MB",
            flush=True,
        )
    print(
        f"TOTAL: {len(results)} module(s), {total_passed} passed, {total_failed} failed, "
        f"{total_ignored} ignored, {total_secs:.1f}s, max_rss={peak_rss:.0f}MB",
        flush=True,
    )


def classify_rune_inline_tests(rune_src_dir):
    """Return (leaf_rel_paths, helper_rel_paths) under crates/rune/src."""
    leaves = []
    helpers = []
    for p in sorted(rune_src_dir.rglob("*.rs")):
        rel = p.relative_to(rune_src_dir)
        rel_str = rel.as_posix()
        is_test_file = (
            p.name.endswith("_tests.rs")
            or rel_str.startswith("runtime/tests/")
            or p.name == "tests.rs"
        )
        if not is_test_file:
            continue
        txt = p.read_text(encoding="utf-8", errors="replace")
        if (
            p.name in ("mod.rs", "tests.rs")
            or PUB_OR_MOD_RE.search(txt)
            or INCLUDE_RE.search(txt)
        ):
            helpers.append(rel)
        else:
            leaves.append(rel)
    return leaves, helpers


def rel_path_to_module_key(rel_path):
    """Convert e.g. runtime/input/field_menu_tests.rs -> runtime::input::field_menu_tests."""
    parts = list(rel_path.parts)
    stem = Path(parts[-1]).stem
    if stem in ("mod", "lib"):
        parts = parts[:-1]
    else:
        parts[-1] = stem
    return "::".join(parts)


def prepare_rune_stage(rune_dir, keep_leaf_rels):
    """Build or refresh a disposable staged workspace where only `keep_leaf_rels`
    (plus non-test code and shared test helpers) are present in crates/rune/src.

    Uses symlinks for every untouched crate/vendor dir and btrfs reflink copy for
    crates/rune/src, leaving the real git working tree 100% untouched.
    """
    stage_dir = rune_dir / "target" / "rune-test-stage"
    stage_dir.mkdir(parents=True, exist_ok=True)

    # Symlink top-level entries except `target` and `crates`.
    for entry in rune_dir.iterdir():
        if entry.name in ("target", "crates", ".git"):
            continue
        dst = stage_dir / entry.name
        if dst.is_symlink():
            if dst.resolve() != entry.resolve():
                dst.unlink()
                dst.symlink_to(entry)
        elif not dst.exists():
            dst.symlink_to(entry)

    # Symlink every crate under crates/ except `rune`.
    stage_crates = stage_dir / "crates"
    stage_crates.mkdir(exist_ok=True)
    for entry in (rune_dir / "crates").iterdir():
        if entry.name == "rune":
            continue
        dst = stage_crates / entry.name
        if dst.is_symlink():
            if dst.resolve() != entry.resolve():
                dst.unlink()
                dst.symlink_to(entry)
        elif not dst.exists():
            dst.symlink_to(entry)

    # Inside crates/rune, symlink everything except `src`.
    stage_rune = stage_crates / "rune"
    stage_rune.mkdir(exist_ok=True)
    real_rune = rune_dir / "crates" / "rune"
    for entry in real_rune.iterdir():
        if entry.name == "src":
            continue
        dst = stage_rune / entry.name
        if dst.is_symlink():
            if dst.resolve() != entry.resolve():
                dst.unlink()
                dst.symlink_to(entry)
        elif not dst.exists():
            dst.symlink_to(entry)

    # Refresh crates/rune/src cleanly via reflink copy (fast, 0 extra bytes on btrfs).
    stage_src = stage_rune / "src"
    if stage_src.exists() or stage_src.is_symlink():
        shutil.rmtree(stage_src)
    subprocess.run(
        ["cp", "-a", "--reflink=auto", str(real_rune / "src"), str(stage_src)],
        check=True,
    )

    real_src = real_rune / "src"
    leaves, helpers = classify_rune_inline_tests(real_src)
    keep_set = set(keep_leaf_rels)
    # Keep only `mod ...;` declarations in non-active container `tests.rs` files that
    # hold no `pub` helpers, stripping all inline `#[test]` bodies from them too.
    mod_decl_re = re.compile(
        r"^(?:\s*#\[(?:cfg|path)[^\]]*\]\s*\n)*\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*;\s*$",
        re.M,
    )
    stubbed = 0
    for rel in leaves:
        if rel in keep_set:
            continue
        target_file = stage_src / rel
        target_file.write_bytes(STUB_BYTES)
        stubbed += 1
    for rel in helpers:
        if rel in keep_set or rel.name != "tests.rs":
            continue
        txt = (real_src / rel).read_text(encoding="utf-8", errors="replace")
        if re.search(r"^\s*pub(?:\([^)]*\))?\s+(?:fn|struct|enum|type|const|static|trait|use|macro_rules)\b", txt, re.M):
            continue
        kept_mods = "\n".join(m.group(0) for m in mod_decl_re.finditer(txt))
        (stage_src / rel).write_text(
            "// container stubbed by rune-test.py\n" + kept_mods + "\n",
            encoding="utf-8",
        )
        stubbed += 1

    print(
        f"[stage] prepared {stage_dir} (kept {len(keep_set)} leaf test file(s) + "
        f"{len(helpers)} helper file(s); stubbed {stubbed} leaf test file(s))",
        flush=True,
    )
    return stage_dir


def resolve_file_spec(rune_dir, raw_path):
    """Map a .rs path inside rune_dir to (pkg, target_args, module_filter_or_None, rel_to_src)."""
    p = Path(raw_path)
    if p.is_absolute():
        rel = p.relative_to(rune_dir)
    else:
        rel = p
    parts = rel.parts
    if len(parts) < 3 or parts[0] != "crates":
        raise ValueError(f"cannot infer crate from path: {raw_path}")
    pkg = parts[1]
    rest = parts[2:]
    if rest[0] == "tests":
        if len(rest) >= 3 and rest[1] == "integration" and rest[2].endswith(".rs"):
            stem = Path(rest[2]).stem
            if stem == "main":
                return pkg, ("--test", "integration"), None, None
            return pkg, ("--test", "integration"), stem, None
        if len(rest) == 2 and rest[1].endswith(".rs"):
            return pkg, ("--test", Path(rest[1]).stem), None, None
        raise ValueError(f"unsupported test file layout: {raw_path}")
    if rest[0] == "src":
        rel_to_src = Path(*rest[1:])
        return pkg, ("--lib",), rel_path_to_module_key(rel_to_src), rel_to_src
    raise ValueError(f"path is neither under src/ nor tests/: {raw_path}")


def cmd_check(args, rune_dir, env, use_systemd):
    pkgs = args.packages or ["rune-text", "rune-gpu", "rune"]
    targets = args.target or ["--lib"]
    for pkg in pkgs:
        check_env = env.copy()
        if pkg == "rune":
            check_env["CARGO_INCREMENTAL"] = "0"
        for tgt in targets:
            tgt_args = tgt.split()
            cmd = [find_real_cargo(), "check", "-j", "1", "-p", pkg] + tgt_args
            full_cmd = wrap_low_priority(cmd, args.mem, use_systemd, swap_limit=args.swap)
            print(f"[check] {' '.join(cmd)}", flush=True)
            rc, elapsed, rss_mb, _ = run_bounded(
                full_cmd,
                cwd=rune_dir,
                env=check_env,
                stall_secs=args.stall_secs,
                max_secs=args.build_timeout,
                stream=True,
            )
            print(
                f"[check] {pkg} {tgt}: rc={rc} elapsed={elapsed:.1f}s peak_rss={rss_mb:.0f}MB",
                flush=True,
            )
            if rc != 0:
                return rc
    return 0


def match_rune_leaf_files(rune_src, filters):
    """Find leaf test files matching the given module/file filters (or all if empty)."""
    leaves, helpers = classify_rune_inline_tests(rune_src)
    if not filters:
        return leaves, False

    matched_leaves = []
    matched_non_leaf = False
    for f in filters:
        norm = f.removesuffix(".rs")
        found_here = False
        for rel in leaves:
            mod_key = rel_path_to_module_key(rel)
            rel_posix = rel.as_posix()
            if (
                rel_posix == f
                or rel_posix == norm + ".rs"
                or mod_key == norm
                or mod_key.endswith("::" + norm)
                or rel.stem == norm
            ):
                if rel not in matched_leaves:
                    matched_leaves.append(rel)
                found_here = True
        if not found_here:
            # Might be a test inside a helper file or a non-*_tests.rs module (kept unstubbed).
            for rel in helpers:
                mod_key = rel_path_to_module_key(rel)
                if mod_key == norm or mod_key.endswith("::" + norm) or rel.stem == norm:
                    matched_non_leaf = True
                    found_here = True
                    break
            if not found_here:
                # Could be a `#[cfg(test)] mod tests` inline inside a regular source file.
                matched_non_leaf = True
    return matched_leaves, matched_non_leaf


def run_grouped_target(
    work_dir,
    pkg,
    target_args,
    filters,
    args,
    env,
    use_systemd,
    group_depth=None,
    exact_module_prefix=False,
):
    use_cranelift = (
        not getattr(args, "llvm", False)
        and has_cranelift_toolchain(DEFAULT_CRANELIFT_TOOLCHAIN)
    )
    exe_path, rc, _, _ = build_test_binary(
        work_dir,
        pkg,
        target_args,
        args.profile,
        env,
        args.mem,
        use_systemd,
        args.build_timeout,
        use_cranelift=use_cranelift,
        swap_limit=args.swap,
    )
    if rc != 0 or not exe_path:
        return rc or 1, []

    all_tests = list_tests_in_binary(exe_path, work_dir, env)
    if not all_tests:
        sys.stderr.write(f"rune-test: no tests listed in {exe_path}\n")
        return 1, []

    groups = group_tests_by_module(all_tests, depth=group_depth)
    if filters:
        selected = []
        for f in filters:
            norm = f.removesuffix(".rs")
            if "/" in norm:
                norm = Path(norm).stem
            matched = []
            for mod_name, tnames in groups.items():
                if exact_module_prefix:
                    if mod_name == norm or mod_name.startswith(norm + "::"):
                        matched.append((mod_name, tnames))
                else:
                    if (
                        mod_name == norm
                        or mod_name.startswith(norm + "::")
                        or mod_name.endswith("::" + norm)
                    ):
                        matched.append((mod_name, tnames))
            if not matched:
                # Handles `#[path = "foo_tests.rs"] mod tests;` where Rust exposes `...::tests::*`
                # instead of `foo_tests`: match parent module prefix or substring.
                parent = "::".join(norm.split("::")[:-1]) if "::" in norm else ""
                if parent:
                    for mod_name, tnames in groups.items():
                        if mod_name == f"{parent}::tests" or mod_name.startswith(f"{parent}::"):
                            matched.append((mod_name, tnames))
                if not matched:
                    direct = [t for t in all_tests if norm in t]
                    if direct:
                        sub = group_tests_by_module(direct, depth=group_depth)
                        matched = list(sub.items())
            if not matched:
                sys.stderr.write(
                    f"rune-test: filter '{f}' matched 0 tests in {pkg} {' '.join(target_args)}\n"
                )
                return 2, []
            for item in matched:
                if item[0] not in [m[0] for m in selected]:
                    selected.append(item)
    else:
        selected = sorted(groups.items(), key=lambda kv: kv[0])

    results = []
    any_fail = False
    for mod_name, tnames in selected:
        res = run_module_batch(
            exe_path,
            f"{pkg}:{mod_name}",
            tnames,
            work_dir,
            env,
            args.mem,
            use_systemd,
            args.stall_secs,
            args.file_timeout,
            swap_limit=args.swap,
        )
        results.append(res)
        if res["rc"] != 0:
            any_fail = True
            if not args.keep_going:
                break

    return (1 if any_fail else 0), results


def run_rune_unit_sharded(rune_dir, filters, args, use_systemd):
    """Always split `rune --lib` unit tests into small staged shards so rustc never
    compiles all 1,171 inline test files in one process."""
    rune_src = rune_dir / "crates" / "rune" / "src"
    matched_leaves, matched_non_leaf = match_rune_leaf_files(rune_src, filters)
    stage_target = rune_dir / "target"
    stage_env = make_env(target_dir=stage_target, incremental=False)

    # Shard leaf files sequentially (default shard_size=1 for targeted runs, or args.shard_size).
    shard_size = max(1, args.shard_size)
    shards = []
    if matched_leaves:
        for i in range(0, len(matched_leaves), shard_size):
            shards.append(matched_leaves[i : i + shard_size])
    elif matched_non_leaf or not filters:
        shards.append([])

    all_results = []
    any_fail = False
    for idx, shard_leaves in enumerate(shards, 1):
        print(
            f"\n=== rune unit shard {idx}/{len(shards)} ({len(shard_leaves)} leaf file(s)) ===",
            flush=True,
        )
        stage_dir = prepare_rune_stage(rune_dir, shard_leaves)
        shard_filters = (
            filters
            if filters and len(shards) == 1
            else ([rel_path_to_module_key(r) for r in shard_leaves] if shard_leaves else filters)
        )
        rc, results = run_grouped_target(
            stage_dir,
            "rune",
            ("--lib",),
            shard_filters,
            args,
            stage_env,
            use_systemd,
            group_depth=None,
            exact_module_prefix=False,
        )
        all_results.extend(results)
        if rc != 0:
            any_fail = True
            if not args.keep_going:
                break

    print_summary(all_results)
    return 1 if any_fail else 0


def cmd_integration(args, rune_dir, env, use_systemd):
    rc, results = run_grouped_target(
        rune_dir,
        args.package,
        ("--test", "integration"),
        args.modules,
        args,
        env,
        use_systemd,
        group_depth=1,
        exact_module_prefix=True,
    )
    print_summary(results)
    return rc


def cmd_unit(args, rune_dir, env, use_systemd):
    if args.package == "rune":
        return run_rune_unit_sharded(rune_dir, args.modules, args, use_systemd)
    rc, results = run_grouped_target(
        rune_dir,
        args.package,
        ("--lib",),
        args.modules,
        args,
        env,
        use_systemd,
        group_depth=None,
        exact_module_prefix=False,
    )
    print_summary(results)
    return rc


def cmd_file(args, rune_dir, env, use_systemd):
    batches = []
    for raw in args.paths:
        pkg, target_args, filt, _ = resolve_file_spec(rune_dir, raw)
        key = (pkg, target_args)
        if batches and batches[-1][0] == key:
            batches[-1][1].append(filt)
        else:
            batches.append((key, [filt]))

    for (pkg, target_args), filts in batches:
        clean_filts = [f for f in filts if f is not None]
        if pkg == "rune" and target_args == ("--lib",):
            rc = run_rune_unit_sharded(rune_dir, clean_filts, args, use_systemd)
            if rc != 0:
                return rc
            continue
        is_integration = target_args == ("--test", "integration")
        rc, results = run_grouped_target(
            rune_dir,
            pkg,
            target_args,
            clean_filts,
            args,
            env,
            use_systemd,
            group_depth=1 if is_integration else None,
            exact_module_prefix=is_integration,
        )
        print_summary(results)
        if rc != 0:
            return rc
    return 0


def main():
    parser = argparse.ArgumentParser(
        description="Sequential single-threaded Rune fork test runner with sharded rune unit builds."
    )
    parser.add_argument(
        "--rune-dir",
        type=Path,
        default=Path(os.environ.get("RUNE_DIR", str(DEFAULT_RUNE_DIR))),
        help="Path to the rune fork checkout (default: /home/p0werj0int/Projects/rune-quire)",
    )
    parser.add_argument(
        "--profile",
        default="test-quick",
        help="Cargo profile for test builds (default: test-quick)",
    )
    parser.add_argument(
        "--mem",
        default=os.environ.get("RUNE_TEST_MEM", "4200M"),
        help="systemd-run MemoryMax cap (default: 4200M, env RUNE_TEST_MEM)",
    )
    parser.add_argument(
        "--swap",
        default=os.environ.get("RUNE_TEST_SWAP", "2G"),
        help="systemd-run MemorySwapMax cap (default: 2G, env RUNE_TEST_SWAP)",
    )
    parser.add_argument(
        "--shard-size",
        type=int,
        default=1,
        help="Number of rune leaf unit-test files per staged compile shard (default: 1)",
    )
    parser.add_argument(
        "--stall-secs",
        type=float,
        default=180.0,
        help="Per-test stall timeout in seconds (default: 180)",
    )
    parser.add_argument(
        "--build-timeout",
        type=float,
        default=1200.0,
        help="Build wall timeout in seconds (default: 1200)",
    )
    parser.add_argument(
        "--file-timeout",
        type=float,
        default=180.0,
        help="Per-file test timeout in seconds (default: 180)",
    )
    parser.add_argument(
        "--keep-going",
        action="store_true",
        help="Continue running remaining modules/shards after a failure",
    )
    parser.add_argument(
        "--llvm",
        action="store_true",
        help="Force LLVM backend instead of Cranelift for test builds",
    )

    sub = parser.add_subparsers(dest="cmd", required=True)

    p_check = sub.add_parser(
        "check", help="Run cargo check sequentially one crate/target at a time"
    )
    p_check.add_argument(
        "-p", "--package", dest="packages", action="append", help="Crate(s) to check"
    )
    p_check.add_argument(
        "--target", action="append", help="Target flag(s), e.g. '--lib' or '--test integration'"
    )

    p_int = sub.add_parser(
        "integration",
        help="Run integration test modules sequentially, one process per module",
    )
    p_int.add_argument("-p", "--package", default="rune", help="Package name (default: rune)")
    p_int.add_argument("modules", nargs="*", help="Module/file names (omit for all)")

    p_unit = sub.add_parser(
        "unit",
        help="Run unit test modules sequentially (sharded staged builds for `rune`)",
    )
    p_unit.add_argument("-p", "--package", default="rune", help="Package name (default: rune)")
    p_unit.add_argument("modules", nargs="*", help="Module path filters (omit for all)")

    p_file = sub.add_parser("file", help="Run one or more specific .rs test files sequentially")
    p_file.add_argument(
        "paths", nargs="+", help="Paths to .rs test files relative to rune-dir (or absolute)"
    )

    args = parser.parse_args()
    rune_dir = args.rune_dir.resolve()
    if not (rune_dir / "Cargo.toml").is_file():
        sys.stderr.write(f"rune-test: no Cargo.toml at {rune_dir}\n")
        return 2

    env = make_env()
    use_systemd = has_systemd_scope()

    if args.cmd == "check":
        return cmd_check(args, rune_dir, env, use_systemd)
    if args.cmd == "integration":
        return cmd_integration(args, rune_dir, env, use_systemd)
    if args.cmd == "unit":
        return cmd_unit(args, rune_dir, env, use_systemd)
    if args.cmd == "file":
        return cmd_file(args, rune_dir, env, use_systemd)
    return 2


if __name__ == "__main__":
    sys.exit(main())
