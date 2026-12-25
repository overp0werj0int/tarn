#!/usr/bin/env python3
"""Run behaviour cases: each replays input in a headless Tarn on one note and checks the note
saved on disk, and any probe readings, against what the case expects.

    tests/cases.py [FILTER...] [--fast | --debug | --bin PATH] [--keep] [--no-worker]

Run it from anywhere. Without `--fast`, `--debug`, or `--bin`, it picks whichever of
target/fast/tarn (`./dev build`) and target/debug/tarn (`./dev app`) was built more recently.
Cases live in tests/cases/**/*.case; FILTER keeps the cases whose path contains any of the words. A case file:

    Tab on a heading adds a child and Enter commits it.
    note: Plan.md
    state: {"mode": "map"}
    events: key:m+cmd@0.3 key:Tab@0.8 type:Budget@1.0 key:Enter@1.6 key:s+cmd@2.0
    expect: focus: note-keys (no ring)
    --- before
    # Plan
    --- after
    # Plan

    ## Budget

The first line says what the case checks. `note` names the file (default Note.md), `state` is
the state file as for probe.py --state, `scene` a scene as for probe.py --scene (`note` for
Note mode), `events` is probe.py's short form (it may run over several `events:` lines), `size`
is WxH, and each `expect` is one line probe.py would print for that reading (`focus`,
`rect:KEY`, `text:KEY`, `doc-y`, `label:KEY`, `role:KEY`, `scale:KEY`, `opacity:KEY`,
`color:KEY`, `contrast:KEY`, `selected`, `nodes`, `file:GLOB`, `state:KEY`), compared exactly.
`at` takes the readings at that time instead of 0.8 s after the last event, to read the app
mid-gesture: a drag's drop zone before the release, or a node part way through a glide. Each
`env` line is NAME=VALUE for the app's environment, such as TARN_REDUCED_MOTION=1. With
`password`, the note on disk must be a locked note (SYNC.md), and its text opened with that
password is what `--- after` holds. The text after `--- before` is the note as it starts. The
text after `--- after` is the note expected on disk after the replay; without that section the
note must be unchanged. Each line of a section is a line of the note, ended by a newline, so
both notes end in one.

Other files can sit beside the note. Each `file` line is NAME SOURCE: the file's path in the
notes folder, then `base64:DATA` or a path from the case's own folder, such as
`file: attachments/wide.png fixtures/wide.png`. A NAME starting `~/` is a path in the app's
home folder instead, for what the app reads there, such as an Omarchy theme. A `--- file NAME`
section, after `--- before`, is one more note, written as `--- before` is. A `--- outside NAME`
section is the text another app writes to NAME when the replay reaches a `write:NAME@T` event;
a case whose note another app deletes says so with `expect: file:NOTE: none`. `{any}` in an `--- after` line or an `expect` line stands for any text on that line, for what
the app names by the clock (a pasted image). For `rect:KEY`, `expect: rect:KEY: present`
matches any non-zero `[x, y, w, h]`, and `expect: rect:KEY: ~[x, y, w, h]` (or with `+-TOL`,
default `4.0`) matches each coordinate within `+-TOL` points.

Each case is a whole copy of the app (reusing persistent `tarn probe-worker` processes when
supported, unless `--no-worker` or `TARN_NO_WORKER=1` is set). --keep leaves each run's folder.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor, as_completed
import difflib
import glob
import os
import shutil
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import probe  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
READINGS = ("focus", "rect:", "text:", "doc-y", "label:", "role:", "scale:", "tilt:", "opacity:", "color:", "contrast:", "selected", "nodes", "file:", "filehas:", "pnghas:", "state:")


class Case:
    def __init__(self, path):
        self.path = path
        self.name = os.path.relpath(path, os.path.join(HERE, "cases"))
        self.note, self.state, self.size, self.password, self.at, self.scene = "Note.md", None, "1280x800", None, None, None
        self.events, self.expect, self.before, self.after, self.env = [], [], None, None, {}
        self.files, self.outside = {}, {}
        text = open(path).read()
        lines = (text[:-1] if text.endswith("\n") else text).split("\n")
        self.says = lines[0]
        section, body = None, []
        for line in lines[1:]:
            if line in ("--- before", "--- after") or line.startswith(("--- file ", "--- outside ")):
                self._close(section, body)
                section, body = line[4:], []
            elif section:
                body.append(line)
            elif line.strip():
                key, _, value = line.partition(":")
                value = value.strip()
                if key == "note":
                    self.note = value
                elif key == "state":
                    self.state = value
                elif key == "scene":
                    self.scene = value
                elif key == "size":
                    self.size = value
                elif key == "password":
                    self.password = value
                elif key == "at":
                    self.at = float(value)
                elif key == "env":
                    name, _, v = value.partition("=")
                    self.env[name.strip()] = v.strip()
                elif key == "events":
                    self.events.append(value)
                elif key == "expect":
                    self.expect.append(value)
                elif key == "file":
                    name, source = value.split(None, 1)
                    if source.startswith("base64:"):
                        import base64
                        self.files[name] = base64.b64decode(source[7:])
                    else:
                        self.files[name] = open(os.path.join(os.path.dirname(path), source), "rb").read()
                else:
                    raise SystemExit("%s: unknown line %r" % (self.name, line))
        self._close(section, body)
        if self.before is None or not self.events:
            raise SystemExit("%s: a case needs events and a --- before section" % self.name)

    def _close(self, section, body):
        text = "".join(line + "\n" for line in body)
        if section and section.startswith("file "):
            self.files[section[5:]] = text.encode()
        elif section and section.startswith("outside "):
            self.outside[section[8:]] = text.encode()
        elif section:
            setattr(self, section, text)


def unlock(text, password):
    """A locked note's text (SYNC.md, "Locked notes"), or a line saying it is not locked."""
    import base64
    import hashlib

    from cryptography.hazmat.primitives.ciphers.aead import AESGCM

    lines = text.split("\n")
    head = lines[0].split()
    if head[:3] != ["%QUIRE-LOCKED-NOTE", "v1", "pbkdf2-sha256"]:
        return "(not locked)\n" + text
    key = hashlib.pbkdf2_hmac("sha256", password.encode(), base64.b64decode(head[4]), int(head[3]), 64)[:32]
    blob = base64.b64decode("".join(lines[3:]))
    return AESGCM(key).decrypt(blob[6:18], blob[18:], None).decode()


def _parse_rect(val):
    val = val.strip()
    if not (val.startswith("[") and val.endswith("]")):
        return None
    parts = val[1:-1].split(",")
    if len(parts) != 4:
        return None
    try:
        return [float(p.strip()) for p in parts]
    except ValueError:
        return None


def same(want, got):
    """`got` matches `want`, supporting `{any}` wildcards, `rect:KEY: present`, and
    `rect:KEY: ~[x, y, w, h]` (optional `+-TOL`, default 4.0)."""
    import re
    if want.startswith("rect:") and got.startswith("rect:"):
        w_key, w_sep, w_val = want.partition(": ")
        g_key, g_sep, g_val = got.partition(": ")
        if w_sep and g_sep and w_key == g_key:
            w_val = w_val.strip()
            if w_val == "present":
                r = _parse_rect(g_val)
                return r is not None and r[2] > 0.0 and r[3] > 0.0
            m = re.fullmatch(r"~\[\s*([^\]]+)\s*\](?:\s*\+-\s*([0-9]+(?:\.[0-9]+)?))?", w_val)
            if m:
                want_r = _parse_rect("[" + m.group(1) + "]")
                got_r = _parse_rect(g_val)
                if want_r is None or got_r is None:
                    return False
                tol = float(m.group(2)) if m.group(2) is not None else 4.0
                return all(abs(g - w) <= tol for g, w in zip(got_r, want_r))
    if "{any}" not in want:
        return got == want
    return re.fullmatch(".*?".join(re.escape(p) for p in want.split("{any}")), got) is not None


def reading(line):
    # A key may hold a colon (`map-node:12`), never a space: the reading ends at the first ": ".
    what = line.split(": ", 1)[0]
    if not what.startswith(READINGS):
        raise SystemExit("cases: cannot read an expectation from %r" % line)
    return what


def run(case, binary, keep):
    work = tempfile.mkdtemp(prefix="tarn-case-")
    try:
        src = os.path.join(work, "src")
        os.makedirs(src)
        with open(os.path.join(src, case.note), "w") as f:
            f.write(case.before)
        events = probe.parse_events(" ".join(case.events))
        els, home = probe.replay(binary, events, case.at, case.size, 1, None, work, note=os.path.join(src, case.note), state=case.state, env_add=case.env, extra=case.files, outside=case.outside, scene=case.scene)
        problems = []
        path = os.path.join(work, "notes", case.note)
        if not os.path.exists(path):
            # A case about the note going says so with `expect: file:NOTE: none`.
            if "file:%s: none" % case.note not in case.expect:
                problems.append("the note is not on disk")
            saved = want = None
        else:
            saved = open(path).read()
            want = case.before if case.after is None else case.after
        if saved is not None and case.password:
            saved = unlock(saved, case.password)
        if saved is not None and not same(want, saved):
            diff = difflib.unified_diff(want.splitlines(True), saved.splitlines(True), "expected", "on disk")
            problems.append("the note on disk differs:\n" + "".join(diff).rstrip("\n"))
        for line in case.expect:
            got = probe.answer(reading(line), els, home)
            if not same(line, got):
                problems.append("expected %r, got %r" % (line, got))
        return problems
    finally:
        if keep:
            print("  kept %s" % work)
        else:
            shutil.rmtree(work, ignore_errors=True)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("filters", nargs="*")
    ap.add_argument("--bin", default=os.environ.get("TARN_BIN"))
    mode = ap.add_mutually_exclusive_group()
    mode.add_argument("--fast", action="store_true")
    mode.add_argument("--debug", action="store_true")
    ap.add_argument("--keep", action="store_true")
    ap.add_argument("--no-worker", action="store_true", help="Disable persistent probe-worker pool")
    ap.add_argument("-j", "--jobs", type=int, default=int(os.environ.get("TARN_TEST_JOBS", min(4, os.cpu_count() or 4))))
    ap.add_argument("-q", "--quiet", action="store_true", help="print only failing cases and the summary")
    a = ap.parse_args()
    fast_opt = True if a.fast else (False if a.debug else None)
    binary = probe.default_binary(fast=fast_opt, bin_path=a.bin)
    if not os.path.exists(binary):
        raise SystemExit("cases: no binary at %s" % binary)
    paths = sorted(glob.glob(os.path.join(HERE, "cases", "**", "*.case"), recursive=True))
    cases = [Case(p) for p in paths if not a.filters or any(w in p for w in a.filters)]
    # Schedule slower --realtime (write:/delete:) cases first so workers stay balanced.
    order = sorted(
        cases,
        key=lambda c: (0 if any(("write:" in e or "delete:" in e) for e in c.events) else 1, c.name),
    )

    def exec_case(case):
        try:
            return case, run(case, binary, a.keep)
        except SystemExit as e:
            return case, [str(e)]

    use_worker = not a.no_worker and os.environ.get("TARN_NO_WORKER") != "1"
    if use_worker:
        probe.enable_worker_pool(True)
    t0 = time.monotonic()
    failed = 0
    jobs = max(1, min(a.jobs, len(order) or 1))
    try:
        if jobs == 1:
            results = [exec_case(c) for c in order]
            for case, problems in results:
                if problems or not a.quiet:
                    print("%s  %s  (%s)" % ("FAIL" if problems else "ok  ", case.name, case.says))
                    for p in problems:
                        print("    " + p.replace("\n", "\n    "))
                failed += bool(problems)
        else:
            with ThreadPoolExecutor(max_workers=jobs) as ex:
                futs = [ex.submit(exec_case, c) for c in order]
                for fut in as_completed(futs):
                    case, problems = fut.result()
                    if problems or not a.quiet:
                        print("%s  %s  (%s)" % ("FAIL" if problems else "ok  ", case.name, case.says), flush=True)
                        for p in problems:
                            print("    " + p.replace("\n", "\n    "), flush=True)
                    failed += bool(problems)
    finally:
        probe.shutdown_workers()
    dt = time.monotonic() - t0
    print("%d cases, %d failed (%.1fs, jobs=%d)" % (len(cases), failed, dt, jobs))
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
