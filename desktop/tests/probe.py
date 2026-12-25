#!/usr/bin/env python3
"""Replay input in a headless Tarn and print what you asked about: where focus is, where an
element sits, how far the page has scrolled, what is on disk. No window opens.

    tests/probe.py EVENTS [--print WHAT[,WHAT...]] [--at T] [--series T0:T1:STEP]
                   [--size WxH] [--scale N] [--theme light|dark] [--note FILE.md]
                   [--snap OUT.png] [--fast | --debug | --bin PATH]

Run it from anywhere. Without `--fast`, `--debug`, or `--bin`, it picks whichever of
target/fast/tarn (`./dev build`) and target/debug/tarn (`./dev app`) was built more recently.
Linked git worktrees automatically check the main repo's `desktop/target`.

EVENTS is a JSON file of script events, or `-` for stdin, or a short form:

    tests/probe.py "tap:editor@0.1 key:End+cmd@0.4 type:hello_there@0.8 key:s+cmd@1.6"

    tap:KEY@T         a click on the element keyed KEY          tap:700,300@T   a click at a point
    rtap:KEY@T        a right-click (alias `right:KEY@T`)
    dbl:KEY@T         a double-click (alias `dbltap:KEY@T`, taps at T and T+0.05)
    hover:KEY@T       move the pointer over KEY (alias `move:KEY@T`)
                      Quote tokens containing spaces (e.g. `'tap:file:A B.md@0.2'`) or use `%20`.
    key:NAME[+cmd][+shift][+alt]@T                               type:TEXT@T     (use _ for a space)
    scroll:DY,X,Y@T   a wheel turn (positive DY moves towards the note's top)
    drag:FROM>DX,DY[,DUR][+MOD]@T   a press at FROM (a KEY or X,Y), moved by DX,DY over DUR
                      seconds (default 0.3), then released; MOD is middle or a key modifier
    wheel:DX,DY[,X,Y][+MOD]@T       one raw wheel delta, at X,Y or where the pointer is; MOD is a
                      key modifier or the touchpad phase (began, moved, ended)
    pinch:DELTA[,X,Y]@T             a touchpad pinch (0.1 zooms in by about a tenth)
    swipe:DX,DY[,X,Y][,N]@T         a two-finger touchpad swipe: N frames (default 8) of DX,DY
                      16 ms apart, then the fingers lift, which throws the page or the map on
    drop:FILE[,FILE...]>WHERE@T     image files from another app, held over WHERE (a KEY or
                      X,Y) for 0.4 s, then dropped; FILE is a path from desktop/
    pastepng:FILE@T   a paste of a copied image: FILE's PNG bytes on the clipboard
    pastehtml:HTML@T  a paste of HTML clipboard content (use _ for space, or notes/FILE)
    pick:FILE@T       FILE picked in the open/save file dialog (notes/NAME resolves in the temp notes dir)
    write:NAME@T      another app writes NAME in the notes folder (its text from --outside)
    delete:NAME@T     another app deletes NAME from the notes folder

T is seconds on the app's own clock. `cmd` is Ctrl on Linux and Windows. Typed text arrives at
about 30 letters a second, so leave it time before the next event.

A replay with `write` or `delete` runs on the wall clock (Rune's --realtime), so the app's
watcher sees the file change as it would one a sync tool made: it looks every 1.5 s, so leave
2 s after the change before the next event.

WHAT is any of (default `focus,doc-y`):

    focus             the focused element's key, and whether its ring shows
    rect:KEY          an element's rectangle [x, y, w, h] in points
    text:KEY          an element's text, or the text inside it joined by spaces
    doc-y             the page's top edge, which tells you how far it has scrolled
    label:KEY         an element's accessible label (a map node's reads its text and state)
    role:KEY          an element's accessible role
    scale:KEY         how much an element is drawn scaled (a map node's is the map's zoom)
    tilt:KEY          an element's rotation in radians (for tilted board cards/columns)
    opacity:KEY       how opaque an element is drawn: sample it with --series to see a fade
    color:KEY         an element's text colour, or that of the first text inside it
    contrast:KEY      the text inside an element against the fills behind it (WCAG 4.5:1) and
                      the marks drawn there, such as underlines and icons (3:1): how many it
                      measured, or what falls short
    selected          the map's selected node, by key (a board card, subtask row, column header or
                      folded column's rail)
    nodes             the map nodes built now, by key, in the order drawn: what culling kept
    keys              every keyed element with its rectangle: the way to find a KEY
    notes             the first 60 characters of each note on disk after the replay
    state:KEY         a top-level value in the state file the app saved, as JSON
    file:GLOB         the files in the notes folder that match GLOB, with their sizes

--at takes the reading at that time; without it, 0.8 s after the last event.

--series samples the same replay at each time from T0 to T1 and prints one line per sample
with the change in doc-y since the one before. That shows a jump, a glide or a bounce, which
one reading cannot. Each sample is a fresh process: a 20-second script sampled 40 times takes
a few minutes.

--note opens a folder holding only that note. --folder opens a copy of a whole folder of notes,
and --open names the note in it to open, by its path inside the folder; opening a note opens the
folders above it. Without either the app writes its sample notes.

--outside NAME=FILE gives the text a `write:NAME` event writes: FILE's bytes. Repeat it for
more files.

--scene NAME starts the app in one of its scenes: `note` opens the note in Note mode, as a
file of its own.

--state starts the app with that JSON as its state file, for settings: '{"settings":
{"panel_font": "mono"}}'. What it leaves out keeps its default.

Every run gets a fresh, empty home folder in the system's temporary folder, so it never reads
or changes your own notes and settings. Run one probe at a time: each is a whole copy of the
app.

Python library API:
    probe.parse(events_dsl)              parse a short-form string / path into event dicts
    probe.run(events, prints=..., ...)   run a headless replay in a temp dir and return
                                         {"elements": [...], "answers": {what: reading}}
    probe.query(els, home, what)         evaluate one reading string or a list/tuple of them
                                         (alias: probe.ask)
"""
import argparse
import atexit
import collections
import json
import os
import re
import selectors
import shutil
import subprocess
import sys
import tempfile
import threading
import time

DESKTOP = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ROOT = os.path.dirname(DESKTOP)

_VALID_VERBS = (
    "tap, rtap, dbl, hover, key, keyup, type, scroll, drag, wheel, pinch, "
    "swipe, drop, pick, paste, pastepng, pastehtml, write, delete"
)

_WORKER_ENABLED = False
_WORKER_LOCK = threading.Lock()
_UNSUPPORTED_BINARIES = set()
_LIVE_WORKERS = set()
_THREAD_LOCAL = threading.local()


def resolve_path(f):
    """Resolve a path from CWD, falling back to `desktop/` so callers work from any directory."""
    if os.path.exists(f):
        return os.path.abspath(f)
    cand = os.path.join(DESKTOP, f)
    return cand if os.path.exists(cand) else os.path.abspath(f)


def resolve_target_dir():
    """Resolve Cargo target dir, sharing the main repo's `desktop/target` in linked worktrees."""
    env_dir = os.environ.get("CARGO_TARGET_DIR")
    if env_dir:
        return os.path.abspath(os.path.expanduser(env_dir))
    dot_git = os.path.join(ROOT, ".git")
    if os.path.isfile(dot_git):
        try:
            lines = open(dot_git, encoding="utf-8").read().splitlines()
        except OSError:
            lines = []
        if lines and lines[0].strip().startswith("gitdir:"):
            raw = lines[0].split(":", 1)[1].strip()
            gitdir = raw if os.path.isabs(raw) else os.path.join(ROOT, raw)
            gitdir = os.path.realpath(gitdir)
            parent = os.path.dirname(gitdir)
            grandparent = os.path.dirname(parent)
            if os.path.basename(parent) == "worktrees" and os.path.basename(grandparent) == ".git":
                main_target = os.path.join(os.path.dirname(grandparent), "desktop", "target")
                if os.path.isdir(main_target):
                    return main_target
    return os.path.join(DESKTOP, "target")


def default_binary(fast=None, bin_path=None):
    """Pick the Tarn binary: explicit `bin_path`, fast/debug if requested, or newer mtime."""
    if bin_path:
        return resolve_path(os.path.expanduser(bin_path))
    target_dir = resolve_target_dir()
    fast_bin = os.path.join(target_dir, "fast", "tarn")
    debug_bin = os.path.join(target_dir, "debug", "tarn")
    if fast is True:
        return fast_bin
    if fast is False:
        return debug_bin
    has_fast = os.path.exists(fast_bin)
    has_debug = os.path.exists(debug_bin)
    if has_fast and has_debug:
        return fast_bin if os.path.getmtime(fast_bin) >= os.path.getmtime(debug_bin) else debug_bin
    if has_fast:
        return fast_bin
    return debug_bin


def at(where):
    """A short form's place: X,Y in points, or an element's key (`%20` decodes to a space)."""
    if re.fullmatch(r"[0-9.]+,[0-9.]+", where):
        x, y = where.split(",")
        return {"x": float(x), "y": float(y)}
    return {"key": where.replace("%20", " ")}


def _split_event_tokens(arg):
    """Split an event DSL string on whitespace, preserving spaces inside quoted tokens
    like `'tap:file:Boards|Release roadmap.md@0.2'` without mangling backslashes or
    literal quotes in `type:` / `paste:` / `pastehtml:` payloads."""
    tokens = []
    i, n = 0, len(arg)
    while i < n:
        while i < n and arg[i].isspace():
            i += 1
        if i >= n:
            break
        if arg[i] in ("'", '"'):
            q = arg[i]
            j = i + 1
            while j < n and arg[j] != q:
                j += 1
            if j >= n:
                return arg.split()
            buf = [arg[i + 1:j]]
            j += 1
            while j < n and not arg[j].isspace():
                buf.append(arg[j])
                j += 1
            tokens.append("".join(buf))
            i = j
            continue
        buf = []
        colon = arg.find(":", i)
        verb = arg[i:colon] if colon != -1 else ""
        preserve_quotes = verb in ("type", "paste", "pastehtml")
        j = i
        while j < n and not arg[j].isspace():
            if not preserve_quotes and arg[j] in ("'", '"'):
                q = arg[j]
                k = j + 1
                while k < n and arg[k] != q:
                    k += 1
                if k >= n:
                    return arg.split()
                buf.append(arg[j + 1:k])
                j = k + 1
            else:
                buf.append(arg[j])
                j += 1
        tokens.append("".join(buf))
        i = j
    return tokens


def parse_events(arg):
    if arg == "-":
        return json.load(sys.stdin)
    if os.path.exists(arg):
        d = json.load(open(arg))
        return d["events"] if isinstance(d, dict) else d
    events = []
    for tok in _split_event_tokens(arg):
        m = re.fullmatch(
            r"(tap|rtap|right|dbl|dbltap|hover|move|key|keyup|type|pastepng|pastehtml|paste|pick|scroll|drag|wheel|pinch|swipe|drop|write|delete):(.*)@([0-9.]+)",
            tok,
        )
        if not m:
            raise SystemExit(
                "probe: cannot read %r (valid verbs: %s; quote tokens containing spaces, or see --help)"
                % (tok, _VALID_VERBS)
            )
        kind, body, t = m.group(1), m.group(2), float(m.group(3))
        if kind == "move":
            kind = "hover"
        elif kind == "right":
            kind = "rtap"
        if kind in ("dbl", "dbltap"):
            place = at(body)
            events.append(dict({"t": t, "type": "tap"}, **place))
            events.append(dict({"t": round(t + 0.05, 4), "type": "tap"}, **place))
        elif kind in ("tap", "rtap", "hover"):
            events.append(dict({"t": t, "type": {"tap": "tap", "rtap": "secondary-click", "hover": "move"}[kind]}, **at(body)))
        elif kind in ("key", "keyup"):
            if body == "+":
                name, mods = "+", []
            elif body.startswith("++"):
                name, mods = "+", body[2:].split("+")
            else:
                name, *mods = body.split("+")
            if name == "Space":
                name = " "
            ev_type = "key-up" if kind == "keyup" else "key"
            events.append(dict({"t": t, "type": ev_type, "name": name}, **{m: True for m in mods}))
        elif kind == "drag":
            body, *mods = body.split("+")
            src, _, by = body.partition(">")
            dx, dy, dur = (by.split(",") + ["0.3"])[:3]
            ev = {"t": t, "type": "drag", "dx": float(dx), "dy": float(dy), "dur": float(dur)}
            ev.update(at(src))
            for m in mods:
                ev.update({"button": "middle"} if m == "middle" else {m: True})
            events.append(ev)
        elif kind == "wheel":
            body, *mods = body.split("+")
            dx, dy, *xy = body.split(",")
            phases = [m for m in mods if m in ("began", "moved", "ended")]
            ev = dict({"t": t, "type": "wheel", "dx": float(dx), "dy": float(dy)}, **{m: True for m in mods if m not in phases})
            if phases:
                ev["phase"] = phases[0]
            if xy:
                ev.update(x=float(xy[0]), y=float(xy[1]))
            events.append(ev)
        elif kind == "swipe":
            parts = body.split(",")
            dx, dy = float(parts[0]), float(parts[1])
            xy = {"x": float(parts[2]), "y": float(parts[3])} if len(parts) >= 4 else {}
            n = int(parts[4]) if len(parts) == 5 else int(parts[2]) if len(parts) == 3 else 8
            for i in range(n):
                events.append(dict({"t": round(t + i * 0.016, 4), "type": "wheel", "dx": dx, "dy": dy, "phase": "began" if i == 0 else "moved"}, **xy))
            events.append(dict({"t": round(t + n * 0.016, 4), "type": "wheel", "dx": 0.0, "dy": 0.0, "phase": "ended"}, **xy))
        elif kind == "pinch":
            delta, *xy = body.split(",")
            ev = {"t": t, "type": "magnify", "delta": float(delta)}
            if xy:
                ev.update(x=float(xy[0]), y=float(xy[1]))
            events.append(ev)
        elif kind == "type":
            events.append({"t": t, "type": "type", "text": body.replace("_", " ")})
        elif kind == "drop":
            files, _, where = body.partition(">")
            spec = {"paths": [resolve_path(f) for f in files.split(",")], "hover": 0.4}
            place = at(where)
            spec.update({"key": place["key"]} if "key" in place else {"at": [place["x"], place["y"]]})
            events.append({"t": t, "drop_files": spec})
        elif kind == "pick":
            if body.startswith("notes/"):
                events.append({"t": t, "type": "file-dialog", "note_path": body[6:]})
            else:
                events.append({"t": t, "type": "file-dialog", "path": resolve_path(body)})
        elif kind in ("write", "delete"):
            events.append({"t": t, "type": "mark", "name": "probe-%s:%s" % (kind, body)})
        elif kind == "pastepng":
            events.append({"t": t, "type": "paste", "png": resolve_path(body)})
        elif kind == "pastehtml":
            if body.startswith("notes/"):
                events.append({"t": t, "paste_note_html": body[6:]})
            else:
                html = body.replace("_", " ").replace("\\n", "\n")
                events.append({"t": t, "paste": {"text": html, "html": html}})
        elif kind == "paste":
            events.append({"t": t, "type": "paste", "text": body.replace("_", " ").replace("\\n", "\n")})
        else:
            dy, x, y = (body.split(",") + ["700", "400"])[:3]
            events.append({"t": t, "type": "scroll", "dy": float(dy), "x": float(x), "y": float(y)})
    return events


parse = parse_events


class ProbeWorker:
    """Persistent `tarn probe-worker` child process for fast headless replay."""

    def __init__(self, binary):
        self.binary = binary
        self.closed = False
        self._err_lines = collections.deque(maxlen=200)
        self.proc = subprocess.Popen(
            [binary, "probe-worker", "--tree", os.devnull],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            bufsize=1,
            start_new_session=True,
        )
        self._err_thread = threading.Thread(target=self._drain_stderr, daemon=True)
        self._err_thread.start()
        with _WORKER_LOCK:
            _LIVE_WORKERS.add(self)

    def _drain_stderr(self):
        try:
            for line in self.proc.stderr:
                self._err_lines.append(line.rstrip("\n"))
        except Exception:
            pass

    def wait_ready(self, timeout=15.0):
        sel = selectors.DefaultSelector()
        sel.register(self.proc.stdout, selectors.EVENT_READ)
        deadline = time.monotonic() + timeout
        try:
            while True:
                wait = max(0.0, deadline - time.monotonic())
                if wait <= 0.0:
                    return False
                if not sel.select(timeout=wait):
                    return False
                line = self.proc.stdout.readline()
                if not line:
                    return False
                if line.startswith("TARN-WORKER-READY:"):
                    return True
        finally:
            sel.close()

    def run(self, argv, env_overrides, timeout=None):
        self._err_lines.clear()
        req = json.dumps({"argv": argv, "env": env_overrides}) + "\n"
        self.proc.stdin.write(req)
        self.proc.stdin.flush()
        sel = selectors.DefaultSelector()
        sel.register(self.proc.stdout, selectors.EVENT_READ)
        deadline = (time.monotonic() + timeout) if timeout else None
        try:
            while True:
                wait = None if deadline is None else max(0.0, deadline - time.monotonic())
                if deadline is not None and wait <= 0.0:
                    raise TimeoutError("timed out")
                if not sel.select(timeout=wait):
                    raise TimeoutError("timed out")
                line = self.proc.stdout.readline()
                if not line:
                    err = "\n".join(self._err_lines) or "probe-worker exited unexpectedly"
                    raise EOFError(err)
                if line.startswith("TARN-WORKER-RES:"):
                    res = json.loads(line[len("TARN-WORKER-RES:"):])
                    if res.get("ok"):
                        return subprocess.CompletedProcess([self.binary] + argv, 0, "", "")
                    err = res.get("error") or "\n".join(self._err_lines) or "probe-worker failed"
                    return subprocess.CompletedProcess([self.binary] + argv, 1, "", err)
        finally:
            sel.close()

    def close(self, force=False):
        if self.closed:
            return
        self.closed = True
        with _WORKER_LOCK:
            _LIVE_WORKERS.discard(self)
        try:
            if self.proc.stdin and not self.proc.stdin.closed:
                self.proc.stdin.close()
        except Exception:
            pass
        if force:
            self._kill_pg()
        else:
            try:
                self.proc.wait(timeout=2.0)
            except subprocess.TimeoutExpired:
                self._kill_pg()
        for pipe in (self.proc.stdout, self.proc.stderr):
            try:
                if pipe and not pipe.closed:
                    pipe.close()
            except Exception:
                pass

    def _kill_pg(self):
        try:
            os.killpg(os.getpgid(self.proc.pid), 9)
        except (ProcessLookupError, OSError):
            try:
                self.proc.kill()
            except Exception:
                pass
        try:
            self.proc.wait(timeout=2.0)
        except Exception:
            pass


def enable_worker_pool(enabled=True):
    """Enable or disable the persistent `tarn probe-worker` pool for `replay()`."""
    global _WORKER_ENABLED
    _WORKER_ENABLED = bool(enabled)


def shutdown_workers():
    """Cleanly shut down all live `ProbeWorker` instances."""
    with _WORKER_LOCK:
        workers = list(_LIVE_WORKERS)
        _LIVE_WORKERS.clear()
    for w in workers:
        w.close()


atexit.register(shutdown_workers)


def _get_worker(binary):
    with _WORKER_LOCK:
        if binary in _UNSUPPORTED_BINARIES:
            return None
    w = getattr(_THREAD_LOCAL, "worker", None)
    if w is not None and (w.closed or w.binary != binary or w.proc.poll() is not None):
        w.close(force=True)
        _THREAD_LOCAL.worker = None
        w = None
    if w is None:
        w = ProbeWorker(binary)
        if not w.wait_ready(15.0):
            w.close(force=True)
            with _WORKER_LOCK:
                _UNSUPPORTED_BINARIES.add(binary)
            return None
        _THREAD_LOCAL.worker = w
    return w


def _run_via_worker(binary, argv, env_overrides, timeout=None):
    for attempt in range(2):
        w = _get_worker(binary)
        if w is None:
            return None
        try:
            return w.run(argv, env_overrides, timeout=timeout)
        except (BrokenPipeError, OSError) as e:
            w.close(force=True)
            _THREAD_LOCAL.worker = None
            if attempt == 0:
                continue
            return subprocess.CompletedProcess([binary] + argv, 1, "", str(e))
        except EOFError as e:
            w.close(force=True)
            _THREAD_LOCAL.worker = None
            return subprocess.CompletedProcess([binary] + argv, 1, "", str(e))
        except TimeoutError:
            w.close(force=True)
            _THREAD_LOCAL.worker = None
            raise SystemExit("probe: timed out after %.0fs" % timeout)
    return None


def probe_timeout(extra=0.0):
    raw = os.environ.get("TARN_PROBE_TIMEOUT", "45")
    base = max(0.0, float(raw))
    return None if base == 0.0 else base + extra


def run_outside(cmd, env, notes, outside, timeout=None):
    """A --realtime run that acts on its `probe-write:NAME` and `probe-delete:NAME` marks as
    the app reaches them, writing `outside[NAME]` to the notes folder or deleting NAME."""
    import selectors
    with tempfile.TemporaryFile("w+") as err:
        p = subprocess.Popen(cmd + ["--realtime"], env=env, stdout=subprocess.PIPE, stderr=err, text=True, start_new_session=True)
        sel = selectors.DefaultSelector()
        sel.register(p.stdout, selectors.EVENT_READ)
        deadline = (time.monotonic() + timeout) if timeout else None
        try:
            while True:
                wait = None if deadline is None else max(0.0, deadline - time.monotonic())
                if deadline is not None and wait <= 0.0:
                    try:
                        os.killpg(os.getpgid(p.pid), 9)
                    except ProcessLookupError:
                        pass
                    p.wait()
                    raise SystemExit("probe: timed out after %.0fs" % timeout)
                if not sel.select(timeout=min(0.5, wait) if wait is not None else 0.5):
                    if p.poll() is not None:
                        break
                    continue
                line = p.stdout.readline()
                if not line:
                    break
                m = re.match(r"rune-mark probe-(write|delete):(\S+) ", line)
                if not m:
                    continue
                path = os.path.join(notes, m.group(2))
                if m.group(1) == "delete":
                    os.remove(path)
                    continue
                if m.group(2) not in outside:
                    p.kill()
                    raise SystemExit("probe: no text for write:%s (see --outside)" % m.group(2))
                with open(path + ".probe-tmp", "wb") as f:
                    f.write(outside[m.group(2)])
                os.replace(path + ".probe-tmp", path)
            p.wait(timeout=max(1.0, deadline - time.monotonic()) if deadline else None)
        except subprocess.TimeoutExpired:
            try:
                os.killpg(os.getpgid(p.pid), 9)
            except ProcessLookupError:
                pass
            p.wait()
            raise SystemExit("probe: timed out after %.0fs" % timeout)
        finally:
            sel.close()
        err.seek(0)
        return subprocess.CompletedProcess(cmd, p.returncode, "", err.read())


def replay(binary, events, at, size, scale, theme, work, snap=None, note=None, folder=None, open_note=None, state=None, env_add=None, extra=None, outside=None, scene=None, use_worker=None):
    """One headless run; returns the element tree (a list of dicts) and the home folder.
    `extra` maps paths in the notes folder, or in the home folder for one starting `~/`, to the
    bytes written there beside `note`; `outside` maps them to the bytes a `write` event writes
    mid-run."""
    home = os.path.join(work, "home")
    script = os.path.join(work, "events.json")
    tree = os.path.join(work, "tree.json")
    last = max([e.get("t", 0) for e in events] or [0])
    at = last + 0.8 if at is None else at
    notes_dir = os.path.join(work, "notes")
    resolved_events = []
    for e in events:
        if "note_path" in e:
            ev = dict(e)
            ev["path"] = os.path.join(notes_dir, ev.pop("note_path"))
            resolved_events.append(ev)
        elif "paste_note_html" in e:
            rel = e["paste_note_html"]
            raw = (extra or {}).get(rel, b"").decode("utf-8", errors="replace")
            resolved_events.append({"t": e["t"], "paste": {"text": "plain fallback", "html": raw}})
        else:
            resolved_events.append(e)
    with open(script, "w") as f:
        json.dump({"events": resolved_events + [{"t": max(at, last) + 0.1, "type": "mark", "name": "probe-end"}]}, f)
    cmd = [binary, "--script", script, "--tree", tree, "--at", "%.3f" % at, "--size", size, "--scale", str(scale)]
    if theme:
        cmd += ["--theme", theme]
    if snap:
        cmd += ["--snap", snap]
    if scene:
        cmd += ["--scene", scene]
    for attempt in range(6):
        shutil.rmtree(home, ignore_errors=True)
        os.makedirs(home)
        env_overrides = {
            "HOME": home,
            "XDG_CONFIG_HOME": home + "/.config",
            "XDG_DATA_HOME": home + "/.local/share",
            "TARN_PROBE_STATE": os.path.join(work, "probe-state.json"),
            "RUNE_PERF_WARN": "0",
        }
        env_overrides.update(env_add or {})
        if note:
            notes = os.path.join(work, "notes")
            shutil.rmtree(notes, ignore_errors=True)
            os.makedirs(notes)
            shutil.copy(note, notes)
            for rel, data in (extra or {}).items():
                path = os.path.join(home, rel[2:]) if rel.startswith("~/") else os.path.join(notes, rel)
                os.makedirs(os.path.dirname(path), exist_ok=True)
                with open(path, "wb") as f:
                    f.write(data)
            env_overrides.update(TARN_FOLDER=notes, TARN_NOTE=os.path.basename(note))
        elif folder:
            name = os.path.basename(os.path.normpath(folder)) or "notes"
            notes = os.path.join(work, name)
            shutil.rmtree(notes, ignore_errors=True)
            shutil.copytree(folder, notes)
            env_overrides.update(TARN_FOLDER=notes)
            if open_note:
                env_overrides.update(TARN_NOTE=open_note)
        if state:
            with open(os.path.join(work, "state.json"), "w") as f:
                f.write(state)
            env_overrides.update(TARN_STATE=os.path.join(work, "state.json"))
        env = dict(os.environ, **env_overrides)
        timed = any(e.get("type") == "mark" and e.get("name", "").startswith(("probe-write:", "probe-delete:")) for e in events)
        if timed and not (note or folder):
            raise SystemExit("probe: write and delete need --note or --folder")
        limit = probe_timeout(extra=at if timed else 0.0)
        want_worker = _WORKER_ENABLED if use_worker is None else bool(use_worker)
        if timed:
            r = run_outside(cmd, env, notes, outside or {}, timeout=limit)
        else:
            r = _run_via_worker(binary, cmd[1:], env_overrides, timeout=limit) if want_worker else None
            if r is None:
                try:
                    r = subprocess.run(cmd, env=env, capture_output=True, text=True, timeout=limit)
                except subprocess.TimeoutExpired:
                    raise SystemExit("probe: timed out after %.0fs" % limit)
        if not r.returncode:
            return json.load(open(tree))["elements"], home
        if "Out of Memory" not in r.stderr:  # the GPU's memory runs out now and then: retry that, nothing else
            break
        time.sleep(1.0 + attempt * 0.5)
    full_err = r.stderr.strip()
    err_msg = (full_err.splitlines() or ["?"])[-1]
    if "no element with key" in full_err or "is not shown" in full_err:
        err_msg += " (tip: run with --print keys to list live element keys)"
    raise SystemExit("probe: the run failed: %s" % err_msg)


def luminance(c):
    lin = [v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4 for v in c[:3]]
    return 0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2]


def ratio(a, b):
    la, lb = luminance(a) + 0.05, luminance(b) + 0.05
    return max(la, lb) / min(la, lb)


def contrast(els, key):
    """Each text and mark drawn inside the element `key`, against what is behind it: the fills
    of the elements it sits in, laid over each other from `key` down. A mark is an icon, a
    shape's stroke, as a map's branch with its node's underline is, or a filled element with
    nothing in it drawn straight on `key`'s own fill, as the root's underline is. A map card draws its block as Preview does, so a quote's bar in it
    is the block's decoration, not a mark, and the selection's glass is a surface under a node.
    Returns (shortfalls, texts, marks, lowest text, lowest mark)."""
    top = next((e for e in els if e.get("key") == key), None)
    if not top:
        return None
    rgba = lambda h: [int(h[i:i + 2], 16) / 255 for i in (1, 3, 5, 7)]
    over = lambda a, b: [a[i] * a[3] + b[i] * (1 - a[3]) for i in range(3)] + [1.0]
    at = {e["path"]: e for e in els}
    parents = {e["path"].rsplit("/", 1)[0] for e in els}
    low, texts, marks = [], [], []
    for e in els:
        path = e.get("path", "")
        if not path.startswith(top["path"] + "/"):
            continue
        tail = path[len(top["path"]):].split("/")
        chain = [at[top["path"] + "/".join(tail[:k])] for k in range(1, len(tail) + 1) if top["path"] + "/".join(tail[:k]) in at]
        if any(a.get("opacity", 1.0) == 0 for a in chain + [top]):
            continue
        back = rgba(top.get("fill") or "#000000ff")
        for a in chain[:-1]:
            back = over(rgba(a.get("fill") or "#00000000"), back)
        if e.get("text") is not None and e.get("color"):
            back = over(rgba(e.get("fill") or "#00000000"), back)
            kind, ink, need, into = "text", rgba(e["color"]), 4.5, texts
        elif e.get("role") == "icon" and e.get("color"):
            back = over(rgba(e.get("fill") or "#00000000"), back)
            kind, ink, need, into = "icon", rgba(e["color"]), 3.0, marks
        elif e.get("stroke") and path not in parents:
            back = over(rgba(e.get("fill") or "#00000000"), back)
            kind, ink, need, into = "line", rgba(e["stroke"]), 3.0, marks
        elif path not in parents and not (e.get("key") or "").endswith("-sep") and e.get("key") != "map-glass" and e.get("fill") and rgba(e["fill"])[3] > 0 and over(rgba(e["fill"]), back) != back and not any(rgba(a.get("fill") or "#00000000")[3] > 0 or a.get("key", "").startswith("map-card:") for a in chain[1:-1]):
            kind, ink, need, into = "mark", rgba(e["fill"]), 3.0, marks
        else:
            continue
        r = ratio(over(ink, back), back)
        into.append(r)
        if r < need:
            low.append("%s %s %s %.2f:1 on #%02x%02x%02x" % (kind, path[len(top["path"]) + 1:], repr(e["text"]) if kind == "text" else e.get("color") or e.get("stroke") or e.get("fill"), r, *[round(v * 255) for v in back[:3]]))
    return low, len(texts), len(marks), min(texts, default=None), min(marks, default=None)


def _png_has_color(path, hexcol):
    """True if the 8-bit RGB/RGBA PNG at `path` contains >= 12 pixels near `#RRGGBB`."""
    import struct, zlib
    if not os.path.exists(path):
        return False
    h = hexcol.lstrip("#")
    if len(h) != 6:
        return False
    tr, tg, tb = int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16)
    data = open(path, "rb").read()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        return False
    pos, w, ht, ct, idat = 8, 0, 0, 0, bytearray()
    while pos + 8 <= len(data):
        ln, kind = struct.unpack(">I4s", data[pos:pos + 8])
        chunk = data[pos + 8:pos + 8 + ln]
        pos += 12 + ln
        if kind == b"IHDR":
            w, ht, bd, ct = struct.unpack(">IIBB", chunk[:10])
            if bd != 8 or ct not in (2, 6):
                return False
        elif kind == b"IDAT":
            idat.extend(chunk)
        elif kind == b"IEND":
            break
    bpp = 4 if ct == 6 else 3
    stride = w * bpp
    raw = zlib.decompress(bytes(idat))
    prev = bytearray(stride)
    hits = 0
    idx = 0
    for _ in range(ht):
        ft = raw[idx]
        idx += 1
        row = bytearray(raw[idx:idx + stride])
        idx += stride
        if ft == 1:
            for i in range(bpp, stride):
                row[i] = (row[i] + row[i - bpp]) & 0xFF
        elif ft == 2:
            for i in range(stride):
                row[i] = (row[i] + prev[i]) & 0xFF
        elif ft == 3:
            for i in range(stride):
                a = row[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + ((a + prev[i]) >> 1)) & 0xFF
        elif ft == 4:
            for i in range(stride):
                a = row[i - bpp] if i >= bpp else 0
                b = prev[i]
                c = prev[i - bpp] if i >= bpp else 0
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pr = a if pa <= pb and pa <= pc else (b if pb <= pc else c)
                row[i] = (row[i] + pr) & 0xFF
        for i in range(0, stride, bpp):
            if abs(row[i] - tr) <= 18 and abs(row[i + 1] - tg) <= 18 and abs(row[i + 2] - tb) <= 18:
                hits += 1
                if hits >= 12:
                    return True
        prev = row
    return False


def rect(els, key):
    e = next((e for e in els if e.get("key") == key), None)
    return e.get("rect") if e else None


def answer(what, els, home):
    if what == "focus":
        f = next((e for e in els if e.get("focused")), None)
        return "focus: %s%s" % ((f.get("key"), " (ring shown)" if f.get("focusVisible") else " (no ring)") if f else ("nothing", ""))
    if what.startswith("rect:"):
        return "%s: %s" % (what, rect(els, what[5:]))
    if what.startswith("text:"):
        e = next((e for e in els if e.get("key") == what[5:]), None)
        if e and e.get("text") is None:
            if e.get("role") == "kbd" and e.get("label") is not None:
                return "%s: %r" % (what, e["label"])
            prefix = e.get("path", "") + "/"
            inner = []
            kbd_prefixes = []
            for d in els:
                p = d.get("path", "")
                if not p.startswith(prefix):
                    continue
                if any(p.startswith(kp) for kp in kbd_prefixes):
                    continue
                if d.get("role") == "kbd" and d.get("label") is not None:
                    inner.append(d["label"])
                    kbd_prefixes.append(p + "/")
                elif d.get("text") is not None:
                    inner.append(d["text"])
            return "%s: %r" % (what, " ".join(inner) if inner else None)
        return "%s: %r" % (what, e.get("text") if e else None)
    if what.startswith("label:"):
        e = next((e for e in els if e.get("key") == what[6:]), None)
        return "%s: %r" % (what, e.get("label") if e else None)
    if what.startswith("role:"):
        e = next((e for e in els if e.get("key") == what[5:]), None)
        return "%s: %s" % (what, e.get("role") if e else None)
    if what.startswith("scale:"):
        e = next((e for e in els if e.get("key") == what[6:]), None)
        return "%s: %s" % (what, e.get("scale") if e else None)
    if what.startswith("tilt:"):
        key = what[5:]
        e = next((e for e in els if e.get("key") == key), None)
        if not e:
            return "%s: None" % what
        rot = e.get("rotation")
        if rot is None:
            ps = os.path.join(os.path.dirname(home), "probe-state.json")
            saved = json.load(open(ps)) if os.path.exists(ps) else {}
            rot = saved.get("tilt", 0.0) if saved.get("tilt_key") == key else 0.0
        return "%s: %.4f" % (what, rot)
    if what.startswith("color:"):
        e = next((e for e in els if e.get("key") == what[6:]), None)
        if e and e.get("color") is None:
            e = next((d for d in els if d.get("color") and d.get("text") is not None and d.get("path", "").startswith(e.get("path", "") + "/")), None)
        return "%s: %s" % (what, e.get("color") if e else None)
    if what.startswith("contrast:"):
        got = contrast(els, what[9:])
        if got is None:
            return "%s: None" % what
        low, texts, marks = got[:3]
        return "%s: %s" % (what, "; ".join(low) if low else "%d texts at 4.5:1 or more, %d marks at 3:1 or more" % (texts, marks))
    if what.startswith("opacity:"):
        e = next((e for e in els if e.get("key") == what[8:]), None)
        return "%s: %s" % (what, e.get("opacity") if e else None)
    if what == "selected":
        e = next((e for e in els if e.get("itemSelected") and e.get("key", "").startswith(("map-node:", "board-card:", "board-subtask:", "board-head:", "board-folded-col:"))), None)
        return "selected: %s" % (e.get("key") if e else None)
    if what == "nodes":
        return "nodes: %s" % " ".join(e["key"][9:] for e in els if e.get("key", "").startswith("map-node:"))
    if what.startswith("file:"):
        import glob
        pat = what[5:]
        if pat.startswith("~/"):
            hits = sorted(glob.glob(os.path.join(home, pat[2:])))
            return "%s: %s" % (what, ", ".join("~/%s (%d bytes)" % (os.path.relpath(h, home), os.path.getsize(h)) for h in hits) or "none")
        notes = os.path.join(os.path.dirname(home), "notes")
        hits = sorted(glob.glob(os.path.join(notes, pat)))
        return "%s: %s" % (what, ", ".join("%s (%d bytes)" % (os.path.relpath(h, notes), os.path.getsize(h)) for h in hits) or "none")
    if what.startswith("filehas:"):
        spec = what[8:]
        rel, _, needle = spec.partition("=")
        path = os.path.join(os.path.dirname(home), "notes", rel)
        found = os.path.exists(path) and needle in open(path, errors="replace").read()
        return "%s: %s" % (what, "true" if found else "false")
    if what.startswith("pnghas:"):
        spec = what[7:]
        rel, _, hexcol = spec.partition("=")
        path = os.path.join(os.path.dirname(home), "notes", rel)
        return "%s: %s" % (what, "true" if _png_has_color(path, hexcol) else "false")
    if what.startswith("state:"):
        import glob
        found = glob.glob(os.path.join(os.path.dirname(home), "state.json")) + glob.glob(os.path.join(home, ".config", "*", "state.json"))
        val = json.load(open(found[0])) if found else None
        for part in what[6:].split("."):
            val = val.get(part) if isinstance(val, dict) else None
        return "%s: %s" % (what, json.dumps(val) if found else None)
    if what == "doc-y":
        r = rect(els, "doc-col")
        return "doc-y: %s" % (r[1] if r else None)
    if what == "keys":
        return "\n".join("%-28s %s" % (e["key"], e.get("rect")) for e in els if e.get("key"))
    if what == "notes":
        out = []
        work = os.path.dirname(home)
        roots = [os.path.join(home, "Documents")]
        for entry in sorted(os.listdir(work)):
            p = os.path.join(work, entry)
            if entry != "home" and os.path.isdir(p):
                roots.append(p)
        for top in roots:
            for dp, ds, fs in sorted(os.walk(top)):
                ds[:] = [d for d in ds if not d.startswith(".")]
                for f in sorted(fs):
                    if f.endswith(".md"):
                        out.append("%-24s %r" % (os.path.relpath(os.path.join(dp, f), top), open(os.path.join(dp, f)).read()[:60]))
        return "\n".join(out) or "notes: none found"
    raise SystemExit("probe: don't know %r (see --help)" % what)


def query(els, home, *whats):
    """Evaluate one or more probe readings on `(els, home)`.
    Pass a single reading string to get one answer string, or a list/tuple (or multiple
    positional reading strings) to get `{what: answer}`."""
    if len(whats) == 1:
        w = whats[0]
        if isinstance(w, (list, tuple)):
            return {item: answer(item, els, home) for item in w}
        return answer(w, els, home)
    return {item: answer(item, els, home) for item in whats}


ask = query


def run(
    events,
    prints=("focus", "doc-y"),
    *,
    at=None,
    size="1280x800",
    scale=1,
    theme=None,
    snap=None,
    note=None,
    folder=None,
    open_note=None,
    state=None,
    env_add=None,
    extra=None,
    outside=None,
    scene=None,
    binary=None,
    fast=None,
):
    """Run one headless Tarn replay in an isolated temporary directory.
    Accepts `events` as a DSL string or list of event dicts, evaluates `prints`, cleans up,
    and returns `{"elements": els, "answers": {w: answer(w, els, home)}}`."""
    parsed = parse_events(events) if isinstance(events, str) else list(events)
    print_list = [w for w in prints.split(",") if w] if isinstance(prints, str) else list(prints)
    resolved_bin = default_binary(fast=fast, bin_path=binary)
    resolved_note = resolve_path(note) if note else None
    resolved_folder = resolve_path(folder) if folder else None
    work = tempfile.mkdtemp(prefix="tarn-probe-run-")
    try:
        els, home = replay(
            resolved_bin,
            parsed,
            at,
            size,
            scale,
            theme,
            work,
            snap=snap,
            note=resolved_note,
            folder=resolved_folder,
            open_note=open_note,
            state=state,
            env_add=env_add,
            extra=extra,
            outside=outside,
            scene=scene,
        )
        return {"elements": els, "answers": {w: answer(w, els, home) for w in print_list}}
    finally:
        shutil.rmtree(work, ignore_errors=True)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("events")
    ap.add_argument("--at", type=float)
    ap.add_argument("--size", default="1280x800")
    ap.add_argument("--scale", default="1")
    ap.add_argument("--theme")
    ap.add_argument("--bin", default=os.environ.get("TARN_BIN"))
    mode = ap.add_mutually_exclusive_group()
    mode.add_argument("--fast", action="store_true")
    mode.add_argument("--debug", action="store_true")
    ap.add_argument("--print", dest="what", default="focus,doc-y")
    ap.add_argument("--series")
    ap.add_argument("--snap")
    ap.add_argument("--note")
    ap.add_argument("--folder")
    ap.add_argument("--open")
    ap.add_argument("--state")
    ap.add_argument("--outside", action="append", default=[])
    ap.add_argument("--scene")
    a = ap.parse_args()
    outside = {}
    for spec in a.outside:
        name, _, path = spec.partition("=")
        outside[name] = open(resolve_path(path), "rb").read()
    if a.note:
        a.note = resolve_path(a.note)
    if a.folder:
        a.folder = resolve_path(a.folder)
    fast_opt = True if a.fast else (False if a.debug else None)
    a.bin = default_binary(fast=fast_opt, bin_path=a.bin)
    if not os.path.exists(a.bin):
        raise SystemExit("probe: no binary at %s. Build it with `./dev %s`." % (a.bin, "build" if fast_opt is not False else "app"))
    a.work = tempfile.mkdtemp(prefix="tarn-probe-")
    events = parse_events(a.events)
    whats = [w for w in a.what.split(",") if w]
    try:
        if a.series:
            t0, t1, step = [float(v) for v in a.series.split(":")]
            prev, t = None, t0
            while t <= t1 + 1e-9:
                els, home = replay(a.bin, events, t, a.size, a.scale, a.theme, a.work, note=a.note, folder=a.folder, open_note=a.open, state=a.state, outside=outside, scene=a.scene)
                y = (rect(els, "doc-col") or [0, None])[1]
                move = "" if prev is None or y is None else "  moved %+.1f" % (y - prev)
                rest = "  ".join(answer(w, els, home) for w in whats if w != "doc-y")
                print("t %.3f  doc-y %s%s  %s" % (t, y, move, rest))
                prev, t = y, t + step
        else:
            els, home = replay(a.bin, events, a.at, a.size, a.scale, a.theme, a.work, snap=a.snap, note=a.note, folder=a.folder, open_note=a.open, state=a.state, outside=outside, scene=a.scene)
            for w in whats:
                print(answer(w, els, home))
    finally:
        shutil.rmtree(a.work, ignore_errors=True)


if __name__ == "__main__":
    main()
