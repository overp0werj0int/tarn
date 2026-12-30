#!/usr/bin/env python3
"""Tab through every screen of Tarn, headless, and measure the keyboard focus ring at each stop.

    tests/focus_tour.py [--out DIR] [--only REGEX] [--scale N] [--theme NAME] [--tabs N] [--bin PATH]

For each scene it presses Tab one stop at a time, walks each bar, list and radio group it lands in
with the arrow keys, and reads the focused element from the tree. In the picture it looks for the
accent ring along all four edges of that element and prints one line per stop:

    scene  key  ring px [top right bottom left]  coverage %  contrast against what surrounds it

A stop FAILs when it has the keyboard but no ring, when an edge is cut off or covered, when a
corner is clipped, when it is drawn over a neighbour, or when the ring is under the 3:1 contrast
WCAG 2.2 asks for. Each scene stops after N tabs (12); the long pages repeat themselves after that,
and `--tabs 70` walks them to the end. DIR gets one crop of every stop and contact sheets (needs Pillow and numpy). The exit code is
1 if a stop failed.
"""
import argparse
import json
import os
import re
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.dont_write_bytecode = True
import probe  # noqa: E402
import screens  # noqa: E402

SCENES = []


def scene(id, mode="board", events="", keys=None, start=None, **kw):
    """`keys` presses that list in turn instead of Tab."""
    SCENES.append(dict(id=id, mode=mode, events=events, keys=keys, start=start, kw=kw))


SPLIT = dict(left=True, right=True)
scene("board", **SPLIT)
scene("map", "map", start=1.0, **SPLIT)
scene("preview", "preview", **SPLIT)
scene("preview-rich", "preview", open="Notes/Metrics.md", start=1.0, **SPLIT)
scene("edit", "edit", **SPLIT)
scene("source", "source", **SPLIT)
scene("board-arrows", keys=["Down", "Down", "Right", "Down", "Up", "Up", "Up", "Right", "Right", "Right"], events="key:F6@0.3")
scene("sidebar-arrows", keys=["Down"] * 9, events="key:Tab@0.3 key:Tab@0.4")
scene("map-arrows", "map", keys=["Right", "Right", "Down", "Left", "Down"], events="tap:map-canvas@0.8", start=1.2)
scene("settings", "preview", scene="settings")
for n in range(1, 5):
    scene("settings-%d" % n, "preview", scene="settings", events=" ".join("key:Down@%.1f" % (0.4 + 0.2 * i) for i in range(n)))
scene("settings-keys", "preview", scene="keys")
scene("welcome", scene="welcome")
scene("welcome-create", scene="welcome", events="tap:create@0.3")
scene("palette", events="key:k+cmd@0.3", keys=["Down", "Down", "Down"])
scene("help", events="key:F1@0.3")
scene("lock", events="key:l+cmd+alt@0.3")
scene("find", events="key:f+cmd@0.3 type:the@0.6", start=1.0)
scene("find-replace", "source", events="key:h+cmd@0.3 type:launch@0.6", start=1.2)
scene("search", events="key:f+cmd+shift@0.3 type:launch@0.8", start=1.4)
scene("card-menu", events="rtap:board-card:{card:Pricing~page}@0.3", keys=["Down"] * 4)
scene("card-sheet", events="type:_@0.3", start=1.2)
scene("tags-menu", events="tap:board-tags-btn@0.3", keys=["Down"] * 3)
scene("tag-picker", events="key:t@0.3", keys=["Down"] * 2)
scene("board-multi", events="key:Down+shift@0.3 key:Down+shift@0.5")
scene("map-sheet", "map", events="tap:map-props@0.8", start=1.6)
scene("layouts", "map", events="key:L@0.8", start=1.4)
scene("attachments", events="tap:dir:Attachments@0.4", start=1.4)
scene("attachments-arrows", events="tap:dir:Attachments@0.4", start=1.4, keys=["Right", "Right", "Down"])
scene("trash", events="rtap:file:Roadmap.md@0.3 tap:menu-delete-note@0.8 tap:dir:.trash@1.6", start=2.4)
scene("zen", events="key:.+cmd@0.3 hover:720,16@0.9", start=1.6)
scene("empty-board", open="Empty.md")
scene("conflict", "preview", open=screens.CONFLICT, folder="conflict")
scene("canvas", events="tap:new-canvas@0.4", start=1.6)
scene("swimlanes", events="tap:board-swimlanes@0.3", start=1.2)
scene("narrow", "preview", size="640x820", left=False)


def run_stop(sc, presses, ctx, path):
    """Replays scene `sc` with the keys `presses`; returns (focused element, elements, picture)."""
    kw = dict(sc["kw"])
    events = screens.fill(sc["events"], ctx["ids"], ctx["lines"], ctx["rich"])
    parsed = probe.parse_events(events) if events else []
    t = sc["start"] or max([e.get("t", 0) for e in parsed] or [0]) + 0.4
    if presses:
        parsed += probe.parse_events(" ".join("key:%s@%.3f" % (n, t + 0.08 * i) for i, n in enumerate(presses)))
    settings = dict(screens.theme(ctx["theme"]), **kw.get("settings", {}))
    state = json.dumps({"mode": sc["mode"], "left_open": kw.get("left", True), "right_open": kw.get("right", False), "settings": settings})
    env = {"HOME": ctx["home"]} if ctx["home"] else None
    with tempfile.TemporaryDirectory(prefix="tarn-tour-") as work:
        welcome = kw.get("scene") == "welcome"
        els, _ = probe.replay(ctx["bin"], parsed, t + 0.08 * len(presses) + 0.7, kw.get("size", "1440x900"), ctx["scale"], None, work,
                              snap=path, folder=ctx["demos"][kw.get("folder", "plain")], open_note=None if welcome else kw.get("open", "Board.md"),
                              state=state, scene=kw.get("scene"), env_add=env)
    return next((e for e in els if e.get("focused")), None), els


GROUPED = ("button", "switch", "radio", "tab", "treeitem", "checkbox", "menuitem", "option")


def name_of(f):
    return f.get("key") or f.get("path")


def frame_of(field, els):
    """The keyed box drawn round a text field, which shows its ring."""
    path = field.get("path", "")
    around = [e for e in els if e.get("key") and e.get("rect") and path.startswith(e.get("path", "?") + "/")
              and any(w in e["key"] for w in ("box", "bar", "new-vault", "search")) and e["rect"][3] <= 90]
    return min(around, key=lambda e: e["rect"][2] * e["rect"][3], default=None)


def lum(c):
    import numpy as np
    c = np.asarray(c, dtype=float) / 255.0
    c = np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)
    return float(c @ [0.2126, 0.7152, 0.0722])


def ratio(a, b):
    a, b = lum(a), lum(b)
    return (max(a, b) + 0.05) / (min(a, b) + 0.05)


def accent_at(img, rect, scale):
    """The colour on the top edge of `rect` that stands out most from the surface above it."""
    import numpy as np
    x, y, w = [int(v * scale) for v in rect[:3]]
    band = img[max(y - int(9 * scale), 0):y + int(3 * scale), x + w // 2].astype(int)
    return max(band, key=lambda c: np.abs(c - band[0]).max())


def measure(img, rect, scale, accent):
    """For each edge: ring thickness in pixels, how much of it is there, its worst contrast, and how
    many points outside the element it reaches."""
    import numpy as np
    h, w, _ = img.shape
    x0, y0, x1, y1 = [int(round(v * scale)) for v in (rect[0], rect[1], rect[0] + rect[2], rect[1] + rect[3])]
    reach = int(round(8 * scale))  # the farthest ring's outer edge; bars and grids leave 8 between controls
    hit = np.abs(img.astype(int) - np.asarray(accent)).max(axis=2) <= 40
    out = []
    for side in ("top", "right", "bottom", "left"):
        horiz = side in ("top", "bottom")
        a0, a1 = (x0, x1) if horiz else (y0, y1)
        # Away from the corners; a short edge may be the end of a pill, straight only at its middle.
        keep = max(4, (a1 - a0) - int(18 * scale)) if a1 - a0 > 40 * scale else 4
        mid = (a0 + a1) // 2
        a0, a1 = max(mid - keep // 2, 0), min(mid + keep // 2, w if horiz else h)
        edge = {"top": y0, "right": x1, "bottom": y1, "left": x0}[side]
        lim = h if horiz else w
        b0, b1 = max(edge - reach, 0), min(edge + reach, lim)
        if a1 <= a0 or b1 <= b0:
            out.append((0, 0.0, None, 0.0))
            continue
        band = hit[b0:b1, a0:a1] if horiz else hit[a0:a1, b0:b1].T
        px = img[b0:b1, a0:a1] if horiz else img[a0:a1, b0:b1].transpose(1, 0, 2)
        rows = band.mean(axis=1)
        solid = [i for i, r in enumerate(rows) if r > 0.5]
        if not solid:
            out.append((0, float(rows.max()), None, 0.0))
            continue
        # Beside the ring there may be a neighbour's thinner border, the control's own, or its fill:
        # that is thicker than any ring, or runs on past the inner end of the band.
        runs = [[solid[0]]]
        for i in solid[1:]:
            if i == runs[-1][-1] + 1:
                runs[-1].append(i)
            else:
                runs.append([i])
        inner = len(rows) - 1 if side in ("top", "left") else 0
        runs = [r for r in runs if inner not in r and len(r) <= 3 * scale] or runs
        # Of equals, the outer one: a switch's track shows as a second band beside its knob.
        thick = [r for r in runs if len(r) >= 0.9 * max(map(len, runs))]
        solid = thick[0 if side in ("top", "left") else -1]
        around = [np.median(px[j], axis=0) for j in (solid[0] - 2, solid[-1] + 2) if 0 <= j < len(px)]
        ink = np.median(px[solid[len(solid) // 2]], axis=0)
        reach_out = edge - b0 - solid[0] if side in ("top", "left") else b0 + solid[-1] + 1 - edge
        out.append((len(solid), float(rows.max()), min((ratio(ink, c) for c in around), default=None), reach_out / scale))
    return out


def runs_into(me, rect, sides, els):
    """What the ring is drawn over or cut by: a neighbour's box or words, or a clipping parent."""
    top, right, bottom, left = [max(s[3], 0.0) for s in sides]
    x0, y0, x1, y1 = rect[0] - left, rect[1] - top, rect[0] + rect[2] + right, rect[1] + rect[3] + bottom
    if not (top or right or bottom or left):
        return []  # inside the element's own box
    layer, hits = me.split("/")[1:2], []
    for e in els:
        path, r = e.get("path", ""), e.get("rect")
        if not r or path == me or path.startswith(me + "/") or path.split("/")[1:2] != layer:
            continue
        name = e.get("key") or e.get("text") or path.split("/")[-1]
        ex0, ey0, ex1, ey1 = r[0], r[1], r[0] + r[2], r[1] + r[3]
        if me.startswith(path + "/"):
            if e.get("clips") and (x0 < ex0 - 0.3 or y0 < ey0 - 0.3 or x1 > ex1 + 0.3 or y1 > ey1 + 0.3):
                hits.append("cut by " + name)
        elif (e.get("role") in GROUPED + ("textbox", "text", "link") and e.get("opacity", 1) * e.get("layerOpacity", 1) > 0.05
              and min(x1, ex1) - max(x0, ex0) > 0.3 and min(y1, ey1) - max(y0, ey0) > 0.3):
            hits.append("over " + name)
    return hits


def corners_gone(img, rect, scale, accent, sides):
    """Corners where the diagonal meets no ring: a square ring inside a rounded clip."""
    import numpy as np
    h, w, _ = img.shape
    x0, y0, x1, y1 = [v * scale for v in (rect[0], rect[1], rect[0] + rect[2], rect[1] + rect[3])]
    px = min(s[0] for s in sides)
    # The diagonal crosses the end of a full pill 0.15 of its height in; a tighter radius, sooner.
    deep = int(0.15 * min(x1 - x0, y1 - y0) + px + scale)
    gone = []
    for name, cx, cy, dx, dy in (("top left", x0, y0, 1, 1), ("top right", x1 - 1, y0, -1, 1),
                                 ("bottom right", x1 - 1, y1 - 1, -1, -1), ("bottom left", x0, y1 - 1, 1, -1)):
        met = 0
        for i in range(-int(9 * scale), deep + 1):
            x, y = int(round(cx + dx * i)), int(round(cy + dy * i))
            if 0 <= x < w - 1 and 0 <= y < h:  # two pixels wide: at 1x the curve can fall between them
                met += np.abs(img[y, x:x + 2].astype(int) - np.asarray(accent)).max(axis=1).min() <= 60
        if met < max(1, 0.4 * px):
            gone.append(name)
    return gone


def judge(f, key, sides, corners, hits):
    if not f.get("focusVisible"):
        return ""
    if not any(s[0] for s in sides):
        # A dialog's search line has no frame: its caret shows the focus.
        return "" if key.endswith("help-search-row") else "NO RING"
    if f.get("role") == "link":
        return ""  # the ring hugs the words, line by line, not the box in the tree
    gone = [n for n, s in zip(("top", "right", "bottom", "left"), sides) if s[1] < 0.9]
    if gone:
        return "cut: " + ",".join(gone)
    if max(s[0] for s in sides) - min(s[0] for s in sides) > 2:
        return "uneven"
    if corners:
        return "corner cut: " + ",".join(corners)
    if hits:
        return "; ".join(hits[:3])
    low = [s[2] for s in sides if s[2] and s[2] < 3.0]
    return "contrast %.1f" % min(low) if low else ""


def sheet(out, rows, scale):
    from PIL import Image, ImageDraw
    cols, w, h, label = 5, 380, 190, 34
    for page in range(0, len(rows), 40):
        chunk = rows[page:page + 40]
        im = Image.new("RGB", (cols * (w + 8), ((len(chunk) + cols - 1) // cols) * (h + label + 6)), "#808080")
        d = ImageDraw.Draw(im)
        for i, r in enumerate(chunk):
            x, y = (i % cols) * (w + 8), (i // cols) * (h + label + 6)
            d.text((x + 3, y + 2), "%s | %s" % (r["scene"], r["key"][:40]), fill="#fff")
            d.text((x + 3, y + 16), "%s %s" % (r["px"], r["why"] or "ok"), fill="#ff6" if r["why"] else "#cfc")
            im.paste(Image.open(r["crop"]), (x, y + label))
        im.save(os.path.join(out, "sheet-%02d.png" % (page // 40 + 1)))


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out")
    ap.add_argument("--only")
    ap.add_argument("--scale", default="2")
    ap.add_argument("--theme", default="paper")
    ap.add_argument("--omarchy", help="use this Omarchy theme (dark side)")
    ap.add_argument("--tabs", type=int, default=12)
    ap.add_argument("--grid", action="store_true", help="also write each stop to DIR/grid as tools/flow_walker.py draws it: a wireframe on the 0.5 pt grid")
    ap.add_argument("--no-walk", action="store_true", help="Tab stops only: skip what the arrow keys reach inside a bar or a list")
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--bin", default=os.environ.get("TARN_BIN"))
    a = ap.parse_args()
    import numpy as np
    from PIL import Image
    binary = probe.default_binary(bin_path=a.bin)
    out = os.path.abspath(a.out or os.path.join(screens.DESKTOP, "target", "focus-tour"))
    os.makedirs(os.path.join(out, "crops"), exist_ok=True)
    scale = float(a.scale)
    if a.grid:
        sys.path.insert(0, os.path.join(os.path.dirname(screens.DESKTOP), "tools"))
        from flow_walker_pkg.wireframe import encode_wireframe_grid
        os.makedirs(os.path.join(out, "grid"), exist_ok=True)
    rows, walked = [], set()
    with tempfile.TemporaryDirectory(prefix="tarn-tour-ctx-") as tmp:
        demos, ids, lines, rich = screens.prepare(binary, tmp)
        ctx = dict(bin=binary, demos=demos, ids=ids, lines=lines, rich=rich, scale=a.scale,
                   theme="omarchy" if a.omarchy else a.theme, home=screens.omarchy_home(tmp, a.omarchy) if a.omarchy else None)
        pool = ThreadPoolExecutor(a.jobs)

        def one(sc, presses):
            png = os.path.join(tmp, "%s-%s.png" % (sc["id"], "".join(p[0] for p in presses) or "0"))
            try:
                f, els = run_stop(sc, presses, ctx, png)
            except SystemExit as e:
                return None, None, str(e)
            return f, els, png

        def record(sc, step, f, els, png):
            img = np.asarray(Image.open(png).convert("RGB"))
            rect, owner, key = f["rect"], f["path"], f.get("key") or f.get("path", "?").split("/")[-1]
            # The board and the map draw a sliding outline over the selected card or node,
            # and an input bar draws the ring for its field.
            base = key.split(":")[-1]
            named = {e.get("key"): e for e in els if e.get("key")}
            proxy = {"board-columns": "board-selection", "map-canvas": "map-selection", "note-keys": "map-selection"}.get(base)
            if proxy and proxy in named:
                rect = named[proxy]["rect"]
                key += " > " + proxy
            elif f.get("role") == "textbox":
                box = frame_of(f, els)
                if box:
                    rect, owner, key = box["rect"], box["path"], key + " > " + box["key"]
            # An arrow onto one of these applies it, and so changes the accent.
            ring = accent_at(img, rect, scale) if key.startswith(("theme-", "accent-")) else accent
            sides = measure(img, rect, scale, ring)
            why = judge(f, key, sides, corners_gone(img, rect, scale, ring, sides), runs_into(owner, rect, sides, els))
            crop = os.path.join(out, "crops", "%s-%s.png" % (sc["id"], step.zfill(2)))
            cx, cy = (rect[0] + rect[2] / 2) * scale, (rect[1] + rect[3] / 2) * scale
            x, y, w, h = [v * scale for v in rect]
            zoom = max((w + 40) / 380, (h + 30) / 190, 0.5)
            bw, bh = 380 * zoom, 190 * zoom
            Image.fromarray(img).crop((int(cx - bw / 2), int(cy - bh / 2), int(cx + bw / 2), int(cy + bh / 2))).resize((380, 190), Image.LANCZOS).save(crop)
            if a.grid:
                encode_wireframe_grid(png, els, Path(out, "grid", "%s-%s.png" % (sc["id"], step.zfill(2))), scale=int(scale))
            con = min((s[2] for s in sides if s[2]), default=0)
            rows.append(dict(scene=sc["id"], k=step, key=key, role=f.get("role"), px=[s[0] for s in sides], why=why, crop=crop, rect=rect, contrast=round(con, 2)))
            print("%-18s %5s %-41s %-14s %-14s %3d%%  %.1f:1  %s" % (sc["id"], step, key[:41], f.get("role"), [s[0] for s in sides], min(s[1] for s in sides) * 100, con, why), flush=True)

        # The accent as drawn: the ring on a plain button on the page.
        ref = next(s for s in SCENES if s["id"] == "welcome")
        for k in (1, 2, 3):
            f, _, png = one(ref, ["Tab"] * k)
            if f and f.get("rect"):
                accent = accent_at(np.asarray(Image.open(png).convert("RGB")), f["rect"], scale)
        print("accent as drawn: #%02x%02x%02x" % tuple(accent))
        for sc in [s for s in SCENES if not a.only or re.search(a.only, s["id"])]:
            seen, stops, done = {}, [], False
            total = len(sc["keys"]) if sc["keys"] else a.tabs
            for lo in range(1 if not sc["keys"] else 0, total + 1, a.jobs * 2):
                ks = range(lo, min(lo + a.jobs * 2, total + 1))
                for k, (f, els, png) in zip(ks, pool.map(lambda k: one(sc, (sc["keys"] or ["Tab"] * k)[:k]), ks)):
                    if els is None:
                        print("%-18s %2d ERROR %s" % (sc["id"], k, png))
                        done = True
                        break
                    if f is None:
                        continue
                    ident = (f.get("key") or f.get("path"), tuple(f["rect"] or ()))
                    if ident in seen and not sc["keys"]:
                        if seen[ident] == min(seen.values()):
                            done = True
                            break
                        continue
                    seen[ident] = k
                    record(sc, str(k), f, els, png)
                    stops.append((k, f))
                if done:
                    break
            # A bar, a list or a set of radios is one Tab stop: the arrows reach the rest of it.
            for k, f in stops if not (sc["keys"] or a.no_walk) else []:
                if f.get("role") not in GROUPED or name_of(f) in walked:
                    continue
                walked.add(name_of(f))
                for arrow in ("Right", "Down"):
                    met, more, n = False, True, 1
                    while more:
                        # One press tells whether the arrow moves at all; then a batch at a time.
                        ns = range(n, n + (a.jobs if n > 1 else 1))
                        more, n = False, ns[-1] + 1
                        for i, (g, els, png) in zip(ns, pool.map(lambda i: one(sc, ["Tab"] * k + [arrow] * i), ns)):
                            if g is None or name_of(g) in walked:
                                continue
                            walked.add(name_of(g))
                            record(sc, "%d%s%d" % (k, arrow[0], i), g, els, png)
                            met = more = True
                    if met:
                        break
    with open(os.path.join(out, "tour.json"), "w") as fh:
        json.dump(rows, fh, indent=1)
    sheet(out, rows, scale)
    failed = sum(bool(r["why"]) for r in rows)
    print("%d stops, %d to look at. %s" % (len(rows), failed, out))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
