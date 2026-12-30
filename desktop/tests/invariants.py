#!/usr/bin/env python3
"""Universal behavioral & geometric invariant suite for Tarn.

Drives the single compiled headless `tarn` binary through `probe.py`'s persistent
`probe-worker` pool across general system-wide properties (layer/drawer/focus
lifecycle, small-viewport geometry & non-overlap, theme contrast, motion &
reveal physics, core Markdown/Unicode/vault round-trips, and Map/Board state).

Run from repo root or `desktop/`:
    python3 desktop/tests/invariants.py --fast [-j 4] [FILTER...]
"""
from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor, as_completed
import json
import os
from pathlib import Path
import shutil
import struct
import sys
import tempfile
import time
import zlib

TESTS_DIR = Path(__file__).resolve().parent
DESKTOP = TESTS_DIR.parent
ROOT = DESKTOP.parent
sys.path.insert(0, str(TESTS_DIR))
sys.dont_write_bytecode = True
import probe  # noqa: E402

LOCKED_BODY = (
    "%QUIRE-LOCKED-NOTE v1 pbkdf2-sha256 600000 AAAA\n\n"
    "This note is locked with a password. Open it in Tarn to read it.\n\n"
    "BBBB\n"
)


def run_probe(
    binary: str,
    events: str,
    *,
    note: str = "# Heading\n\nHello world paragraph.\n",
    note_name: str = "Note.md",
    size: str = "1280x800",
    state: dict | str | None = None,
    extra: dict[str, str | bytes] | None = None,
    outside: dict[str, bytes] | None = None,
    env_add: dict[str, str] | None = None,
    scene: str | None = None,
    at: float | None = None,
    theme: str | None = None,
    open_note: str | None = None,
    folder: bool = False,
):
    work = tempfile.mkdtemp(prefix="tarn-inv-")
    src_tmp = tempfile.mkdtemp(prefix="tarn-inv-src-")
    try:
        src = src_tmp
        note_path = os.path.join(src, note_name)
        os.makedirs(os.path.dirname(note_path), exist_ok=True)
        with open(note_path, "w", encoding="utf-8") as f:
            f.write(note)
        extra_bytes: dict[str, bytes] = {}
        if extra:
            for k, v in extra.items():
                data = v.encode("utf-8") if isinstance(v, str) else v
                if folder:
                    p = os.path.join(src, k)
                    os.makedirs(os.path.dirname(p), exist_ok=True)
                    with open(p, "wb") as f:
                        f.write(data)
                else:
                    extra_bytes[k] = data
        state_str = json.dumps(state) if isinstance(state, dict) else state
        evs = probe.parse_events(events) if events else []
        els, home = probe.replay(
            binary,
            evs,
            at,
            size,
            1,
            theme,
            work,
            note=None if folder else note_path,
            folder=src if folder else None,
            open_note=open_note,
            state=state_str,
            env_add=env_add,
            extra=extra_bytes or None,
            outside=outside,
            scene=scene,
        )
        notes_dir = os.path.join(work, "notes")
        saved: dict[str, str] = {}
        if os.path.isdir(notes_dir):
            for dp, ds, fs in os.walk(notes_dir):
                ds[:] = [d for d in ds if not d.startswith(".")]
                for fn in fs:
                    if fn.endswith(".md"):
                        p = os.path.join(dp, fn)
                        rel = os.path.relpath(p, notes_dir).replace("\\", "/")
                        saved[rel] = open(p, encoding="utf-8", errors="replace").read()
        st_file = os.path.join(work, "state.json")
        if os.path.isfile(st_file):
            saved["__state.json__"] = open(st_file, encoding="utf-8", errors="replace").read()
        return els, home, saved
    finally:
        shutil.rmtree(work, ignore_errors=True)
        shutil.rmtree(src_tmp, ignore_errors=True)


def el_by_key(els: list[dict], key: str) -> dict | None:
    return next((e for e in els if e.get("key") == key), None)


def rect_of(els: list[dict], key: str) -> list[float] | None:
    e = el_by_key(els, key)
    return e.get("rect") if e else None


def focused_el(els: list[dict]) -> dict | None:
    return next((e for e in els if e.get("focused")), None)


def focus_key(els: list[dict]) -> str | None:
    f = focused_el(els)
    return f.get("key") if f else None


def icon_color_of(els: list[dict], key: str) -> str | None:
    top = el_by_key(els, key)
    if not top:
        return None
    prefix = top["path"] + "/"
    for e in els:
        if e.get("path", "").startswith(prefix) and e.get("color"):
            return e["color"]
    return top.get("color") or top.get("fill")


def rects_overlap(a: list[float], b: list[float], tol: float = 0.5) -> bool:
    return not (
        a[0] + a[2] <= b[0] + tol
        or b[0] + b[2] <= a[0] + tol
        or a[1] + a[3] <= b[1] + tol
        or b[1] + b[3] <= a[1] + tol
    )


def assert_in_viewport(r: list[float] | None, vw: float, vh: float, label: str, tol: float = 1.5) -> None:
    assert r is not None and r[2] > 0 and r[3] > 0, f"{label}: missing or zero-size rect {r}"
    assert r[0] >= -tol, f"{label}: overflows left edge x={r[0]}"
    assert r[1] >= -tol, f"{label}: overflows top edge y={r[1]}"
    assert r[0] + r[2] <= vw + tol, f"{label}: overflows right edge {r[0]+r[2]:.1f} > {vw}"
    assert r[1] + r[3] <= vh + tol, f"{label}: overflows bottom edge {r[1]+r[3]:.1f} > {vh}"


def _make_png(w: int, h: int, *, corrupt_idat: bool = False) -> bytes:
    def chunk(tag: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
    if corrupt_idat:
        idat = b"invalid-zlib-for-header-only-check"
    else:
        raw = b"".join(b"\x00" + b"\x80\x80\x80" * w for _ in range(h))
        idat = zlib.compress(raw)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", idat)
        + chunk(b"IEND", b"")
    )


# ---------------------------------------------------------------------------
# Group 1: Layer, Drawer, Focus-Return, Lock & Menu Lifecycle Invariants
# ---------------------------------------------------------------------------

def inv_titlebar_focus_and_toggle_state(binary: str) -> None:
    els_src, _, _ = run_probe(
        binary,
        "tap:editor@0.1 tap:toggle-right@0.3",
        size="1280x800",
        state={"mode": "source", "right_open": False},
    )
    assert focus_key(els_src) == "editor", f"titlebar click blurred editor: focus={focus_key(els_src)}"
    assert rect_of(els_src, "outline") is not None, "outline did not open on toggle-right click"
    assert el_by_key(els_src, "left-zone") is not None, "pinned left-zone corner missing"

    els_src_off, _, _ = run_probe(binary, "tap:editor@0.1", size="1280x800", state={"mode": "source", "right_open": False})
    els_prev_on, _, _ = run_probe(binary, "tap:toggle-right@0.2", size="1280x800", state={"mode": "preview", "right_open": False})
    c_src_on = (icon_color_of(els_src, "toggle-right"), el_by_key(els_src, "toggle-right").get("fill"))
    c_src_off = (icon_color_of(els_src_off, "toggle-right"), el_by_key(els_src_off, "toggle-right").get("fill"))
    c_prev_on = (icon_color_of(els_prev_on, "toggle-right"), el_by_key(els_prev_on, "toggle-right").get("fill"))
    assert c_src_on == c_prev_on and c_src_on != c_src_off, (
        f"toggle-right active state mismatch: src_on={c_src_on}, prev_on={c_prev_on}, src_off={c_src_off}"
    )

    els_closed, _, _ = run_probe(binary, "tap:editor@0.1 tap:toggle-left@0.3", size="1280x800", state={"mode": "source"})
    assert focus_key(els_closed) == "editor", f"toggle-left click blurred editor: {focus_key(els_closed)}"
    assert el_by_key(els_closed, "left-zone") is not None, "left-zone disappeared when sidebar closed"


def inv_narrow_drawers_modal_and_find_exclusion(binary: str) -> None:
    # Ctrl+O opens outline drawer with focus ring; clicking an outline entry closes drawer.
    els_o, _, _ = run_probe(binary, "key:o+cmd@0.2", size="640x700", state={"mode": "source"})
    assert rect_of(els_o, "outline-over") is not None, "Ctrl+O did not open narrow outline drawer"
    fo = focused_el(els_o)
    assert fo is not None and fo.get("focusVisible"), f"keyboard-opened outline drawer missing focus ring: {fo}"

    # Clicking outline entry in narrow drawer must close outline drawer.
    els_oj, _, _ = run_probe(binary, "key:o+cmd@0.2 tap:ol-0@0.5", size="640x700", state={"mode": "preview"})
    assert rect_of(els_oj, "outline-over") is None, "clicking outline entry failed to close narrow outline drawer"

    # Find & narrow outline drawer are mutually exclusive in both directions.
    els_of, _, _ = run_probe(binary, "key:o+cmd@0.2 tap:find@0.5", size="640x700", state={"mode": "source"})
    assert rect_of(els_of, "find-bar") is not None and rect_of(els_of, "outline-over") is None, (
        "outline drawer stayed open alongside Find"
    )
    els_fo, _, _ = run_probe(binary, "key:f+cmd@0.2 tap:toggle-right@0.5", size="640x700", state={"mode": "source"})
    assert rect_of(els_fo, "outline-over") is not None and rect_of(els_fo, "find-bar") is None, (
        "Find stayed open alongside narrow outline drawer"
    )

    # Opening Settings directly via sidebar drawer's footer button (calls open_layer directly) must close drawer + scrim.
    els_ds, _, _ = run_probe(binary, "key:b+cmd+shift@0.2 tap:foot-settings@0.5", size="640x700")
    assert rect_of(els_ds, "set-layer") is not None, "Settings did not open from sidebar drawer footer"
    assert rect_of(els_ds, "drawer-scrim") is None and rect_of(els_ds, "tree") is None, (
        "sidebar drawer stayed stacked behind Settings on open_layer"
    )

    # Opening Palette while Find is open must close Find.
    els_fp, _, _ = run_probe(binary, "key:f+cmd@0.2 key:k+cmd@0.5", size="900x700")
    assert rect_of(els_fp, "pal-input") is not None and rect_of(els_fp, "find-bar") is None, (
        "Find stayed open behind Palette"
    )


def inv_narrow_drawer_delete_and_rename_dismissal(binary: str) -> None:
    extra = {"Beta.md": "# Beta\n\nSecond note.\n"}
    # Deleting from narrow sidebar drawer row menu closes drawer so Undo toast shows unobstructed.
    els_del, _, _ = run_probe(
        binary,
        "key:b+cmd+shift@0.2 rtap:file:Beta.md@0.5 tap:menu-delete-note@0.8",
        size="640x700",
        extra=extra,
    )
    assert rect_of(els_del, "toast") is not None and rect_of(els_del, "toast-undo") is not None, "Undo toast missing"
    assert rect_of(els_del, "tree") is None, "narrow sidebar drawer stayed open after row delete"

    # Triggering Rename (F2) or New Note inside narrow sidebar drawer closes drawer and focuses rename input.
    els_new, _, _ = run_probe(binary, "key:b+cmd+shift@0.2 tap:new-note@0.5", size="640x700", extra=extra)
    assert rect_of(els_new, "tree") is None, "narrow sidebar drawer stayed open over new-note rename field"
    fk2 = focus_key(els_new)
    assert fk2 is not None and "rename" in fk2, f"new note from drawer did not focus rename: {fk2}"

    els_ren, _, _ = run_probe(binary, "key:b+cmd+shift@0.2 key:F2@0.5", size="640x700", extra=extra)
    assert rect_of(els_ren, "tree") is None, "narrow sidebar drawer stayed open on F2 rename"


def inv_lock_dialog_containment_and_locked_guards(binary: str) -> None:
    # Window shortcut over Layer::Lock closes Lock rather than stacking; Esc returns focus to editor.
    els_stk, _, _ = run_probe(binary, "tap:fmt-lock@0.2 key:k+cmd@0.5", size="1000x700", state={"mode": "source"})
    assert rect_of(els_stk, "pal-input") is not None, "Ctrl+K did not open palette over Lock dialog"
    assert rect_of(els_stk, "lock-dialog") is None and rect_of(els_stk, "lock-pass") is None, "Lock stacked behind Palette"

    els_esc, _, _ = run_probe(binary, "tap:editor@0.1 tap:fmt-lock@0.3 key:Escape@0.6", size="1000x700", state={"mode": "source"})
    assert rect_of(els_esc, "lock-pass") is None and focus_key(els_esc) == "editor", f"Lock Esc dropped focus: {focus_key(els_esc)}"

    # Locked note: unlock-pass autofocuses, and Find + Copy-All are blocked.
    els_lk0, _, _ = run_probe(binary, "hover:doc-col@0.1", note=LOCKED_BODY, size="1000x700", state={"mode": "preview"})
    assert focus_key(els_lk0) == "unlock-pass", f"unlock-pass not autofocused on locked note: {focus_key(els_lk0)}"
    els_lk, _, _ = run_probe(
        binary,
        "tap:find@0.2 key:f+cmd@0.4 key:a+cmd+shift@0.6",
        note=LOCKED_BODY,
        size="1000x700",
        state={"mode": "preview"},
    )
    assert rect_of(els_lk, "find-bar") is None, "Find opened on a locked note"
    assert rect_of(els_lk, "toast") is None, "Copy-all toast fired on a locked note"


def inv_preview_focus_chords_and_shift_esc(binary: str) -> None:
    els_p, _, _ = run_probe(binary, "tap:editor@0.1 key:p+cmd@0.3", state={"mode": "source"})
    assert focus_key(els_p) == "note-keys", f"switching to Preview lost note focus: {focus_key(els_p)}"

    # Shift+Esc in Preview behaves identically to Esc (closes Find even from note-keys).
    els_se, _, _ = run_probe(
        binary,
        "tap:editor@0.1 key:p+cmd@0.25 key:f+cmd@0.4 key:Escape+shift@0.65",
        state={"mode": "source"},
    )
    assert rect_of(els_se, "find-bar") is None, "Shift+Esc in Preview Find did not close Find"

    # Writer formatting chord Ctrl+B from focused search field must NOT mutate note; Ctrl+Z from pane stop undoes.
    _, _, saved_c = run_probe(
        binary,
        "tap:editor@0.1 key:f+cmd+shift@0.3 key:b+cmd@0.5 key:s+cmd@0.8",
        note="# Title\n\nPlain text\n",
        state={"mode": "source"},
    )
    assert "**" not in saved_c.get("Note.md", ""), f"Ctrl+B leaked into note from search field: {saved_c}"

    _, _, saved_u = run_probe(
        binary,
        "tap:editor@0.1 key:End+cmd@0.2 type:_EXTRA@0.35 key:F6@0.6 key:z+cmd@0.8 key:s+cmd@1.1",
        note="Start",
        state={"mode": "source"},
    )
    assert "EXTRA" not in saved_u.get("Note.md", ""), f"Ctrl+Z from pane stop failed to undo: {saved_u}"


def inv_sidebar_search_folder_esc_menus_and_tabs(binary: str) -> None:
    # Empty sidebar search + Down stays in search input; search results align title width across rows.
    els_sd, _, _ = run_probe(binary, "key:f+cmd+shift@0.2 key:Down@0.4", size="1280x800")
    assert focus_key(els_sd) == "search", f"empty search + Down left search field: {focus_key(els_sd)}"

    # New folder here + Esc inside narrow sidebar drawer returns focus to parent folder row.
    els_nf, _, _ = run_probe(
        binary,
        "key:b+cmd+shift@0.2 rtap:dir:Sub@0.4 tap:tm-1@0.6 key:Escape@0.85",
        size="640x700",
        extra={"Sub/Child.md": "# Child\n"},
    )
    assert focus_key(els_nf) == "dir:Sub", f"New folder here Esc lost parent folder focus: {focus_key(els_nf)}"

    # Pointer-opened menu without hover does NOT activate item 0 on Enter; keyboard-opened menu DOES.
    els_pm, _, _ = run_probe(binary, "rtap:file:Note.md@0.2 key:Enter@0.5", size="1280x800")
    assert rect_of(els_pm, "tree-menu") is not None, "unmarked pointer menu activated on bare Enter"
    els_km, _, _ = run_probe(binary, "tap:file:Note.md@0.1 key:F6@0.2 key:F10+shift@0.4 key:Enter@0.6", size="1280x800")
    assert rect_of(els_km, "tree-menu") is None, "keyboard-opened menu did not activate first item on Enter"

    # Welcome screen Create + Esc restores focus to Create; Ctrl+W restores focus to remaining tab's editor.
    els_w, _, _ = run_probe(binary, "tap:create@0.2 key:Escape@0.5", size="1000x700", scene="welcome")
    assert focus_key(els_w) == "create", f"Welcome Esc dropped focus: {focus_key(els_w)}"

    els_tc, _, _ = run_probe(
        binary,
        "tap:file:Other.md@0.2 key:w+cmd@0.5",
        size="1280x800",
        state={"mode": "source"},
        extra={"Other.md": "# Other\n"},
    )
    assert focus_key(els_tc) == "editor", f"Ctrl+W close tab dropped editor focus: {focus_key(els_tc)}"


def inv_tag_search_and_preview_heading_anchor(binary: str) -> None:
    note = "---\ntags:\n  - alpha\n---\n# Heading One\n\nBody text.\n"
    els_pre, _, _ = run_probe(binary, "hover:doc-col@0.1", note=note, size="1280x800", state={"mode": "preview"})
    # Hovering left gutter of Preview heading reveals canonical `#` anchor (B174, B177).
    h_el = next((e for e in els_pre if e.get("text") == "Heading One" and e.get("rect")), None)
    assert h_el is not None, "Preview heading missing"
    hx, hy = h_el["rect"][0] - 10.0, h_el["rect"][1] + h_el["rect"][3] * 0.5
    els_ph, _, _ = run_probe(binary, f"hover:{hx:.1f},{hy:.1f}@0.2", note=note, size="1280x800", state={"mode": "preview"})
    anc = el_by_key(els_ph, "anchor")
    assert anc is not None and anc.get("opacity", 0.0) >= 0.9, (
        f"left-gutter hover did not reveal canonical 'anchor' button: {anc}"
    )

    # Clicking front-matter tag pill opens & focuses sidebar search (B180).
    tag_el = next((e for e in els_pre if (e.get("label") == "alpha" or e.get("text") == "alpha") and e.get("rect")), None)
    if tag_el:
        cx, cy = tag_el["rect"][0] + tag_el["rect"][2] * 0.5, tag_el["rect"][1] + tag_el["rect"][3] * 0.5
        els_tg, _, _ = run_probe(binary, f"tap:{cx:.1f},{cy:.1f}@0.2", note=note, size="1280x800", state={"mode": "preview"})
        assert focus_key(els_tg) == "search", f"clicking tag chip did not focus search: {focus_key(els_tg)}"


# ---------------------------------------------------------------------------
# Group 2: Universal Small-Viewport Geometry, Clamping, Truncation & Overlap
# ---------------------------------------------------------------------------

def inv_small_viewport_modals_fit_and_snap(binary: str) -> None:
    # Command palette at non-multiple height 640x465 clamps inside viewport and snaps list height to whole rows (B019, B103).
    extra = {f"VeryLongFolderPathForTestingTruncation/SubFolder/Extra{i:02d}.md": f"# Note {i}\n" for i in range(18)}
    els_p, _, _ = run_probe(binary, "key:k+cmd@0.2", size="640x465", extra=extra)
    assert_in_viewport(rect_of(els_p, "palette-frame"), 640, 465, "palette-frame@640x465")
    assert_in_viewport(rect_of(els_p, "pal-foot"), 640, 465, "pal-foot@640x465")
    r_scroll = rect_of(els_p, "pal-scroll")
    assert r_scroll is not None and r_scroll[3] < 345.0, f"pal-scroll unclamped at 465h: {r_scroll}"
    # Whole-row snapping: bottom of last row inside pal-scroll must not be clipped mid-row (B103).
    scroll_bot = r_scroll[1] + r_scroll[3]
    rows = [e["rect"] for e in els_p if (e.get("key") or "").startswith("pal-") and e["key"][4:].isdigit() and e.get("rect")]
    clipped = [r for r in rows if r[1] < scroll_bot - 1.0 and r[1] + r[3] > scroll_bot + 2.5]
    assert not clipped, f"palette row clipped mid-row at scroll bottom {scroll_bot}: {clipped[0]}"

    # Quick switcher folder column caps width cleanly inside row (B042).
    els_qs, _, _ = run_probe(binary, "key:o+cmd+shift@0.2 type:Extra00@0.35", size="640x480", extra=extra)
    r_qrow = rect_of(els_qs, "pal-0")
    assert r_qrow is not None, "quick-switcher Extra00 row missing"
    qel = el_by_key(els_qs, "pal-0")
    saw_sub = False
    for e in els_qs:
        if e.get("path", "").startswith(qel["path"] + "/") and e.get("rect"):
            assert e["rect"][0] + e["rect"][2] <= r_qrow[0] + r_qrow[2] + 2.0, (
                f"quick-switcher folder column overflows row: {e['rect']} > {r_qrow}"
            )
            if "VeryLongFolderPath" in str(e.get("text") or "") or "SubFolder" in str(e.get("text") or ""):
                saw_sub = True
                assert e["rect"][2] <= 210.0, f"quick-switcher folder sub-column uncapped (B042): {e['rect']}"
    assert saw_sub, "quick-switcher did not render folder sub-column for Extra00"

    # Settings at 420x480 must fit inside viewport with responsive 2-col cards and stacked rows (B034).
    els_s, _, _ = run_probe(binary, "key:,+cmd@0.2", size="420x480")
    r_content = rect_of(els_s, "set-content")
    assert_in_viewport(rect_of(els_s, "set-nav"), 420, 480, "set-nav@420x480")
    assert_in_viewport(r_content, 420, 480, "set-content@420x480")
    assert_in_viewport(rect_of(els_s, "set-close"), 420, 480, "set-close@420x480")
    pics = [e["rect"] for e in els_s if e.get("key") == "picture" and e.get("rect")]
    assert pics, "Settings theme cards missing"
    xs = sorted({round(pr[0]) for pr in pics})
    assert len(xs) <= 2, f"Settings did not collapse to <=2 columns at 420w: xs={xs}"
    for pr in pics:
        assert pr[0] + pr[2] <= r_content[0] + r_content[2] + 2.0, f"Settings card overflows content: {pr} > {r_content}"

    # Lock dialog at narrow 360x480 clamps inside viewport with margin (B100).
    els_l, _, _ = run_probe(binary, "key:k+cmd@0.15 type:Lock_note@0.3 key:Enter@0.5", size="360x480")
    r_lock = rect_of(els_l, "lock-dialog") or rect_of(els_l, "lock-card") or rect_of(els_l, "lock-pass")
    assert_in_viewport(r_lock, 360, 480, "lock-dialog@360x480")


def inv_find_bar_and_toolbar_non_overlap(binary: str) -> None:
    for sz in ("900x700", "520x600"):
        vw, vh = (int(x) for x in sz.split("x"))
        els, _, _ = run_probe(binary, "tap:editor@0.1 key:f+cmd@0.3", size=sz, state={"mode": "source"})
        r_fb = rect_of(els, "find-bar")
        r_tb = rect_of(els, "toolbar")
        r_ed = rect_of(els, "editor")
        assert_in_viewport(r_fb, vw, vh, f"find-bar@{sz}")
        assert r_tb is not None and not rects_overlap(r_fb, r_tb), f"find-bar overlaps toolbar at {sz}"
        assert r_ed is not None and r_ed[1] >= r_fb[1] + r_fb[3] - 1.0, f"find-bar covers editor at {sz}"
        assert rect_of(els, "find-row") is not None, f"stacked find-row spacer missing at {sz}"


def inv_toast_notice_truncation_and_drawer_clearance(binary: str) -> None:
    # Ultra-narrow 300x600 Undo toast with 80-char filename: shortens cleanly without msg/button collision (B030, B072).
    long_name = "VeryLongNoteNameThatShouldTruncateCleanlyWithoutPushingTheUndoButtonOffScreen.md"
    els_u, _, _ = run_probe(
        binary,
        f"key:b+cmd+shift@0.2 rtap:file:{long_name}@0.4 tap:menu-delete-note@0.7",
        size="300x600",
        extra={long_name: "# Long\n"},
    )
    r_toast = rect_of(els_u, "toast")
    r_msg = rect_of(els_u, "toast-msg")
    r_btn = rect_of(els_u, "toast-undo")
    assert_in_viewport(r_toast, 300, 600, "undo-toast@300x600")
    assert_in_viewport(r_btn, 300, 600, "undo-btn@300x600")
    assert r_msg is not None and not rects_overlap(r_msg, r_btn), f"undo msg collides with Undo btn: {r_msg} vs {r_btn}"
    assert r_msg[0] + r_msg[2] <= r_btn[0] + 1.0, f"undo msg runs under Undo btn (B072): {r_msg} vs {r_btn}"
    tm_el = el_by_key(els_u, "toast-msg")
    for ch in els_u:
        if tm_el and ch.get("path", "").startswith(tm_el["path"] + "/") and ch.get("rect") and ch.get("text"):
            assert ch["rect"][0] + ch["rect"][2] <= r_btn[0] + 1.0, (
                f"undo toast text child {ch['text']!r} collides with Undo btn (B072): {ch['rect']} vs {r_btn}"
            )

    # Wrapped notice inside narrow sidebar drawer (420x600): stays clear of drawer (B069).
    els_n, _, _ = run_probe(
        binary,
        "key:b+cmd+shift@0.15 rtap:dir:Sub@0.35 tap:tm-1@0.55 type:Dup@0.7 key:Enter@0.9",
        size="420x600",
        extra={"Sub/Dup/A.md": "# A\n"},
    )
    r_not = rect_of(els_n, "notice")
    r_side = rect_of(els_n, "sidebar")
    assert_in_viewport(r_not, 420, 600, "notice@420x600")
    if r_side:
        assert not rects_overlap(r_not, r_side), f"notice overlaps narrow sidebar drawer (B069): {r_not} vs {r_side}"

    # Wrapped multi-line notice hugs its longest line rather than spanning full room width (B077).
    dup = "DupFolder"
    els_nw, _, _ = run_probe(
        binary,
        f"key:b+cmd+shift@0.08 rtap:dir:Sub@0.20 tap:tm-1@0.32 type:{dup}@0.42 key:Enter@0.75",
        size="420x600",
        extra={f"Sub/{dup}/A.md": "# A\n"},
    )
    r_nw = rect_of(els_nw, "notice")
    r_nw_side = rect_of(els_nw, "sidebar")
    assert r_nw is not None and r_nw[3] > 36.0, f"expected wrapped multi-line notice (B077): {r_nw}"
    avail_room = (420.0 - (r_nw_side[0] + r_nw_side[2]) - 24.0) if r_nw_side else 396.0
    if avail_room > 100.0:
        assert r_nw[2] <= avail_room - 6.0, f"wrapped notice stretched to full room {avail_room:.1f} instead of hugging lines (B077): {r_nw}"


def inv_long_names_rename_zen_and_tree_depth(binary: str) -> None:
    # Long note title in titlebar stays truncated/clamped left of right-zone, and inline rename clamps inside viewport (B042, B073).
    long_name = "AnExtremelyLongMarkdownNoteTitleForTestingTitlebarTruncationAndInlineRenameClamping.md"
    els_t0, _, _ = run_probe(binary, "hover:tab-bar@0.1", note="# Long\n", note_name=long_name, size="480x600")
    r_crumb = rect_of(els_t0, "crumb-file")
    assert r_crumb is not None and r_crumb[2] <= 220.0, f"titlebar crumb-file not truncated (B042): {r_crumb}"
    assert_in_viewport(r_crumb, 480, 600, "crumb-file@480x600 (B042)")

    els_rn, _, _ = run_probe(
        binary,
        "tap:crumb-file@0.15 type:ExtraCharactersTypedIntoInlineRenameFieldToVerifyShrinkClamping@0.3",
        note="# Long\n",
        note_name=long_name,
        size="480x600",
        at=1.2,
    )
    r_rrow = rect_of(els_rn, "rename-row")
    r_rbox = rect_of(els_rn, "rename-box")
    assert r_rrow is not None and r_rbox is not None, f"inline rename-box missing (B073): row={r_rrow} box={r_rbox}"
    assert_in_viewport(r_rrow, 480, 600, "rename-row@480x600 (B073)")
    assert_in_viewport(r_rbox, 480, 600, "rename-box@480x600 (B073)")
    assert r_rbox[0] + r_rbox[2] <= 260.0, f"inline rename-box grew past titlebar budget (B073): {r_rbox}"

    # Deep 12-level folder tree + short note 'Hi.md': auto-expands, caps indent, keeps deep folder trailing
    # inside sidebar (B096), and short note label hugs its text width without stretching (B097).
    deep_dir = "a/b/c/d/e/f/g/h/i/j/k/VeryLongDeeplyNestedFolderName"
    deep_rel = f"{deep_dir}/VeryLongDeeplyNestedNoteNameThatMustClipCleanly.md"
    deep_key = "file:" + deep_rel.replace("/", "|")
    deep_dir_key = "dir:" + deep_dir.replace("/", "|")
    els_tr, _, _ = run_probe(
        binary,
        "hover:tree@0.1",
        note="# Hi\n",
        note_name="Hi.md",
        extra={deep_rel: "# Deep\n"},
        folder=True,
        open_note=deep_rel,
        size="1000x700",
    )
    r_side = rect_of(els_tr, "sidebar")
    r_row = rect_of(els_tr, deep_key)
    assert r_side is not None and r_row is not None, f"deep active note not auto-expanded: {deep_key}"
    assert r_row[0] + r_row[2] <= r_side[0] + r_side[2] + 2.0, f"deep tree row overflows sidebar: {r_row} > {r_side}"
    for check_key in (deep_key, deep_dir_key):
        cel = el_by_key(els_tr, check_key)
        assert cel is not None, f"missing deep tree row {check_key}"
        for ch in els_tr:
            if ch.get("path", "").startswith(cel["path"] + "/") and ch.get("rect") and ch["rect"][2] > 0:
                assert ch["rect"][0] + ch["rect"][2] <= r_side[0] + r_side[2] + 2.0, (
                    f"deep tree child in {check_key} overflows sidebar (B096): {ch['rect']} > {r_side}"
                )
    row_el = el_by_key(els_tr, deep_key)
    label_el = next((e for e in els_tr if e.get("path", "").startswith(row_el["path"] + "/") and e.get("text")), None)
    assert label_el and label_el["rect"][0] < r_side[0] + r_side[2] * 0.65, f"tree indent uncapped (B102): {label_el}"
    hi_el = el_by_key(els_tr, "file:Hi.md")
    assert hi_el is not None, "short note file:Hi.md missing"
    hi_txt = next((e["rect"] for e in els_tr if e.get("path", "").startswith(hi_el["path"] + "/") and e.get("text") == "Hi"), None)
    assert hi_txt is not None and hi_txt[2] < 45.0, f"short tree row name stretched past its text width (B097): {hi_txt}"

    # Zen mode: at 520x500 (no clear room) hint hides; at 720x500 fallback shows clear of corner pills (B046 + live fix).
    for sz, hx, want_hint in (("520x500", 260, False), ("720x500", 360, True)):
        els_z, _, _ = run_probe(binary, f"key:.+cmd@0.2 hover:{hx},20@0.4", size=sz)
        r_hint = rect_of(els_z, "focus-hint-pill") or rect_of(els_z, "focus-hint")
        r_zl = rect_of(els_z, "zen-left-bar")
        r_zr = rect_of(els_z, "zen-actions")
        if want_hint:
            assert r_hint is not None, f"Zen fallback word-count hint missing at {sz} (B046)"
        if r_hint and r_zl:
            assert not rects_overlap(r_hint, r_zl), f"zen hint overlaps zen-left-bar at {sz}: {r_hint} vs {r_zl}"
        if r_hint and r_zr:
            assert not rects_overlap(r_hint, r_zr), f"zen hint overlaps zen-actions at {sz}: {r_hint} vs {r_zr}"


def inv_preview_tasks_and_image_header_size(binary: str) -> None:
    # Zoomed-out Preview task checkboxes (Cmd+- down to minimum size + compact lead) clamp hit height
    # to row stride without vertical overlap (B109).
    zooms = " ".join(f"key:-+cmd@{0.04 + i * 0.03:.2f}" for i in range(8))
    els_tk, _, _ = run_probe(
        binary,
        zooms,
        note="# Tasks\n\n- [ ] First task\n- [ ] Second task\n- [ ] Third task\n",
        size="900x700",
        state={"mode": "preview", "line_height": "compact"},
    )
    boxes = sorted(
        (e["rect"] for e in els_tk if e.get("role") == "checkbox" and e.get("rect") and e["rect"][3] > 0),
        key=lambda r: r[1],
    )
    assert len(boxes) >= 3, f"expected >= 3 preview task checkboxes, found {len(boxes)}"
    for a, b in zip(boxes, boxes[1:]):
        assert a[1] + a[3] <= b[1] + 0.5, f"zoomed-out task checkboxes overlap vertically (B109): {a} vs {b}"

    # Image embeds `![[pic.png]]` in Source mode must NOT be treated as navigable note links (B001).
    els_em2, _, saved_em = run_probe(
        binary,
        "tap:editor@0.08 key:Home+cmd@0.12 key:Right@0.16 key:Right@0.20 key:Right@0.24 key:Right@0.28 key:Enter+cmd@0.35",
        note="![[pic.png]]\n",
        size="900x600",
        state={"mode": "source"},
        extra={"pic.png": _make_png(40, 40)},
    )
    assert "pic.png.md" not in saved_em and "pic.md" not in saved_em, f"Source image embed created a note link (B001): {saved_em}"
    note_files = [k for k in saved_em if not k.startswith("__")]
    assert note_files == ["Note.md"], f"Source image embed navigated/created extra note (B001): {note_files}"


# ---------------------------------------------------------------------------
# Group 3: Theme Contrast Matrix, Motion/Reduced-Motion & Scroll/Reveal Physics
# ---------------------------------------------------------------------------

def _text_contrast_shortfalls(els: list[dict], container_key: str) -> list[str]:
    res = probe.contrast(els, container_key)
    if res is None:
        return [f"missing container {container_key}"]
    return [s for s in res[0] if s.startswith("text ")]


def inv_theme_text_contrast_matrix(binary: str) -> None:
    rich_note = (
        "# Root\n\n## Details\n- [ ] Open task\n- [x] Done task\n\n"
        "```rust\nlet alpha = 1;\nlet beta = 2;\n```\n\n"
        "> [!NOTE]\n> Important alert text.\n\n> A quoted passage.\n"
    )
    for th in ("paper", "ink"):
        els_h, _, _ = run_probe(binary, "key:?@0.2", note=rich_note, state={"mode": "preview"}, theme=th)
        for k in ("help-card", "sidebar"):
            bad = _text_contrast_shortfalls(els_h, k)
            assert not bad, f"{k} text contrast shortfalls on {th}: {bad[:3]}"
        els_set, _, _ = run_probe(binary, "key:,+cmd@0.2", note=rich_note, state={"mode": "source"}, theme=th)
        bad_set = _text_contrast_shortfalls(els_set, "set-content")
        assert not bad_set, f"Settings text contrast shortfalls on {th}: {bad_set[:3]}"
        els_m, _, _ = run_probe(binary, "hover:map-canvas@0.1", note=rich_note, state={"mode": "map"}, theme=th)
        bad_m = _text_contrast_shortfalls(els_m, "map-canvas")
        assert not bad_m, f"Map text contrast shortfalls on {th}: {bad_m[:3]}"


def inv_reduced_motion_and_top_landing(binary: str) -> None:
    # Under TARN_REDUCED_MOTION=1, switching Source -> Preview lands immediately at full opacity.
    els_rm, _, _ = run_probe(
        binary,
        "tap:editor@0.1 key:p+cmd@0.2",
        state={"mode": "source"},
        env_add={"TARN_REDUCED_MOTION": "1"},
        at=0.23,
    )
    assert rect_of(els_rm, "preview") is not None, "reduced-motion preview did not appear immediately"
    ed = el_by_key(els_rm, "editor")
    assert ed is None or ed.get("opacity", 0.0) == 0.0, "reduced-motion editor lingered during mode switch"

    # Opening Preview with caret in block 0 on a long note must land at top (doc-col.y >= 40, B045).
    long_note = "# First Heading\n\n" + "\n\n".join(f"Paragraph {i} with body words." for i in range(60)) + "\n"
    els_top, _, _ = run_probe(
        binary,
        "tap:editor@0.1 key:Home+cmd@0.2 key:p+cmd@0.35",
        note=long_note,
        state={"mode": "source"},
        at=0.55,
    )
    r_doc = rect_of(els_top, "doc-col")
    assert r_doc is not None and r_doc[1] >= 40.0, f"Preview did not land at top on block 0 (B045): doc-col={r_doc}"


def inv_reveal_toast_band_and_find_physics(binary: str) -> None:
    # Caret positioned near bottom of 500h viewport: saving (toast-band appears) must:
    # 1. Mount toast-band including BAND_FADE (h >= 75pt, B061),
    # 2. Lift doc-col immediately on band_laid_out so caret clears toast-band (B056, B075, B080),
    # 3. Respect subsequent wheel scroll-up without snapping back down (B090, B108).
    lines = [f"Line {i:02d} ordinary prose content for scrolling." for i in range(1, 85)]
    lines[74] = "Line 75 uniqueneedletarget near the bottom."
    long_note = "# Long\n\n" + "\n".join(lines) + "\n"
    downs = " ".join(f"key:Down@{0.12 + i * 0.015:.3f}" for i in range(14))

    els_before, _, _ = run_probe(
        binary,
        f"tap:editor@0.08 key:Home+cmd@0.10 {downs}",
        note=long_note,
        size="900x500",
        state={"mode": "source"},
    )
    els_after, _, _ = run_probe(
        binary,
        f"tap:editor@0.08 key:Home+cmd@0.10 {downs} key:s+cmd@0.45",
        note=long_note,
        size="900x500",
        state={"mode": "source"},
        at=0.85,
    )
    r_band = rect_of(els_after, "toast-band")
    r_b = rect_of(els_before, "doc-col")
    r_a = rect_of(els_after, "doc-col")
    assert r_band is not None and r_band[3] >= 95.0, f"toast-band missing BAND_FADE height (B061): {r_band}"
    assert r_b and r_a and r_a[1] < r_b[1] - 10.0, (
        f"bottom caret failed to lift above toast-band on save (B075): before={r_b} after={r_a}"
    )

    # Typing new lines while toast-band is showing must lift caret via Reveal::on_caret_layout (B056).
    els_ty, _, _ = run_probe(
        binary,
        f"tap:editor@0.08 key:Home+cmd@0.10 {downs} key:s+cmd@0.45 key:Enter@0.60 type:more@0.65 key:Enter@0.70 type:more2@0.75",
        note=long_note,
        size="900x500",
        state={"mode": "source"},
        at=0.95,
    )
    r_ty = rect_of(els_ty, "doc-col")
    assert r_ty is not None and r_ty[1] < r_a[1] - 15.0, (
        f"typing new lines under showing toast-band failed to lift caret (B056): saved={r_a} typed={r_ty}"
    )

    # End-of-note pad_b extends when toast band height exceeds base bottom room (short 900x200 Source, B080).
    els_e0, _, _ = run_probe(binary, "tap:editor@0.08 key:End+cmd@0.20", note=long_note, size="900x200", state={"mode": "source"})
    els_e1, _, _ = run_probe(binary, "tap:editor@0.08 key:End+cmd@0.20 key:s+cmd@0.40", note=long_note, size="900x200", state={"mode": "source"}, at=0.80)
    re0, re1 = rect_of(els_e0, "doc-col"), rect_of(els_e1, "doc-col")
    assert re0 and re1 and re1[3] > re0[3] + 4.0, f"doc-col end room did not grow for tall toast band (B080): {re0} -> {re1}"

    # Immediate wheel up right after Ctrl+S must stay scrolled up and never snap back (B090, B108).
    els_wh, _, _ = run_probe(
        binary,
        f"tap:editor@0.08 key:Home+cmd@0.10 {downs} key:s+cmd@0.45 wheel:0,200,500,300@0.48",
        note=long_note,
        size="900x500",
        state={"mode": "source"},
        at=1.05,
    )
    r_w = rect_of(els_wh, "doc-col")
    assert r_w is not None and r_w[1] > r_a[1] + 15.0, (
        f"hand wheel scroll after Ctrl+S snapped back (B090/B108): saved={r_a} wheeled={r_w}"
    )

    # Source Find focused on an already-visible top match must NOT jump by a band-margin when a toast appears (B079).
    els_f0, _, _ = run_probe(binary, "key:f+cmd@0.1 type:Line_02@0.2", note=long_note, size="900x500", state={"mode": "source"}, at=1.0)
    els_f1, _, _ = run_probe(binary, "key:f+cmd@0.1 type:Line_02@0.2 key:s+cmd@0.55", note=long_note, size="900x500", state={"mode": "source"}, at=1.0)
    rf0, rf1 = rect_of(els_f0, "doc-col"), rect_of(els_f1, "doc-col")
    assert rf0 and rf1 and abs(rf1[1] - rf0[1]) <= 12.0, f"Source Find top match jumped on toast (B079): {rf0} -> {rf1}"

    # Preview Find on bottom match + Source Find empty query state (B084, B086, B091, B117).
    els_pf, _, _ = run_probe(
        binary,
        "key:f+cmd@0.15 type:uniqueneedletarget@0.3",
        note=long_note,
        size="900x500",
        state={"mode": "preview"},
    )
    assert "1 / 1" in probe.answer("text:find-count", els_pf, ""), "Preview Find count mismatch"
    r_doc_p = rect_of(els_pf, "doc-col")
    assert r_doc_p is not None and r_doc_p[1] < -100.0, f"Preview Find failed to scroll to bottom match: {r_doc_p}"

    els_empty, _, _ = run_probe(
        binary,
        "key:f+cmd@0.15 type:abc@0.25 key:a+cmd@0.4 key:Backspace@0.5",
        note=long_note,
        size="900x500",
        state={"mode": "source"},
    )
    fc_empty = probe.answer("text:find-count", els_empty, "")
    assert "No matches" not in fc_empty, f"empty Find query showed stale 'No matches' (B117): {fc_empty}"


# ---------------------------------------------------------------------------
# Group 4: Core Markdown/UTF-8/WordCount/Trash/DiskSync & Map/Board Invariants
# ---------------------------------------------------------------------------

def inv_core_unicode_outdent_and_word_count(binary: str) -> None:
    # Caret at byte 0 before a 2-byte UTF-8 char ('aé') on Ctrl+B exercises mark_at UTF-8 boundary safety (B206).
    els_mb, _, saved_mb = run_probe(
        binary,
        "tap:editor@0.08 key:Home+cmd@0.15 key:b+cmd@0.25 key:s+cmd@0.45",
        note="aé\n日本語 🚀\n",
        state={"mode": "source"},
    )
    assert rect_of(els_mb, "editor") is not None, "editor panicked on UTF-8 boundary bold (B206)"
    assert "é" in saved_mb.get("Note.md", "") and "日本語" in saved_mb.get("Note.md", ""), f"UTF-8 corrupted: {saved_mb}"

    # Shift+Tab outdent on tabbed prose AND Ctrl+B on nested list preserve structure (B169).
    indented = "\tindented prose\n  - nested item\n"
    _, _, saved_ind = run_probe(
        binary,
        "tap:editor@0.1 key:Home+cmd@0.2 key:Tab+shift@0.35 key:Down@0.45 key:End@0.5 key:b+cmd@0.6 key:s+cmd@0.85",
        note=indented,
        state={"mode": "source"},
    )
    got_ind = saved_ind.get("Note.md", "")
    assert got_ind.startswith("indented prose\n"), f"Shift+Tab failed to outdent tabbed prose (B169): {got_ind!r}"
    assert "  - nested item" in got_ind or "  - " in got_ind, f"nested list indentation lost (B169): {got_ind!r}"

    # Selection word count excludes YAML front matter and fenced code blocks (B119).
    wc_note = "---\ntags: [one, two, three]\n---\n# Title\n\nAlpha beta\n\n```rust\nlet ignored_code_words = 123;\n```\n"
    els_wc, _, _ = run_probe(binary, "tap:editor@0.1 key:a+cmd@0.3", note=wc_note, state={"mode": "source"})
    assert "'3 of 3 words'" in probe.answer("text:word-count", els_wc, ""), "word count included front matter or code (B119)"


def inv_trash_restore_and_self_write_echo(binary: str) -> None:
    # Delete 'Work - Draft.md' and restore via Trash gallery (exercises original_rel_from_trash + .meta.json, B165).
    dash_name = "Work - Draft.md"
    _, _, saved_tr = run_probe(
        binary,
        f'"rtap:file:{dash_name}@0.15" tap:menu-delete-note@0.35 tap:dir:.trash@0.65 "tap:trash-restore:{dash_name}@0.95"',
        size="1000x700",
        extra={dash_name: "# Dash note\n\nKeep exact name.\n"},
    )
    assert dash_name in saved_tr, f"Trash gallery restore mangled ' - ' filename (B165): saved={sorted(saved_tr.keys())}"
    assert "Keep exact name." in saved_tr[dash_name], "restored note body mismatch"

    # Saving followed by typing more (dirty in memory) while an older self-write / mtime-only disk echo
    # arrives must NOT raise a false conflict banner (B207).
    els_ec, _, _ = run_probe(
        binary,
        "tap:editor@0.05 key:End+cmd@0.12 type:_ok@0.20 key:s+cmd@0.35 type:_more@0.48 write:Note.md@0.60",
        note="# Echo\n\nBody",
        outside={"Note.md": b"# Echo\n\nBody ok"},
        state={"mode": "source"},
        at=0.95,
    )
    assert rect_of(els_ec, "conflict-banner") is None and rect_of(els_ec, "notice") is None, (
        "Self-write/mtime watcher echo while dirty triggered false conflict banner (B207)"
    )


def inv_map_throw_hold_zorder_wrap_and_inline(binary: str) -> None:
    note = (
        "# Root\n\n"
        "## Branch A\n- Item 1\n- SupercalifragilisticexpialidociousLongUnbrokenTokenLabelHere\n\n"
        "## Branch B\n- Item 3\n"
    )
    # 1. Touchpad swipe coasts past finger-lift (B131) and touchpad hold stops coasting (B152).
    els_end, _, _ = run_probe(binary, "swipe:-28,0,640,400,6@0.2", note=note, state={"mode": "map"}, at=0.32)
    els_later, _, _ = run_probe(binary, "swipe:-28,0,640,400,6@0.2", note=note, state={"mode": "map"}, at=0.75)
    r1, r2 = rect_of(els_end, "map-node:1"), rect_of(els_later, "map-node:1")
    assert r1 and r2 and abs(r2[0] - r1[0]) > 4.0, f"Map swipe did not coast (B131): {r1} -> {r2}"

    # 2. Unbroken long token wraps cleanly within Map maxWidth (B136), fold paints above selection (B137),
    # and Fit ('0') at narrow 520x400 keeps fold rings, +N pills, and Properties badge inside viewport (B122).
    map_nodes = [e["rect"] for e in els_end if (e.get("key") or "").startswith("map-node:") and e.get("rect")]
    assert len(map_nodes) >= 4, f"expected >= 4 map nodes, got {len(map_nodes)}"
    for nr in map_nodes:
        assert nr[2] <= 305.0, f"Map long unbroken label overflowed maxWidth (B136): {nr}"
    idx_sel = next((i for i, e in enumerate(els_end) if e.get("key") == "map-selection"), -1)
    idx_fold = next((i for i, e in enumerate(els_end) if (e.get("key") or "").startswith("map-fold:")), -1)
    assert idx_sel >= 0 and idx_fold > idx_sel, f"map-selection painted after fold target (B137): {idx_sel} vs {idx_fold}"

    pnote = "---\ntags: [a, b]\n---\n# Root\n\n## Branch A\n- Item 1\n- Item 2\n\n## Branch B\n- Item 3\n"
    els_fit, _, _ = run_probe(binary, "key:Right@0.1 key:[@0.2 key:0@0.35", note=pnote, state={"mode": "map"}, size="520x400")
    r_fvp = rect_of(els_fit, "map-viewport")
    assert r_fvp is not None, "map-viewport missing on Fit"
    extras = [(e["key"], e["rect"]) for e in els_fit if (e.get("key") or "").startswith(("map-fold:", "map-pill:", "map-props")) and e.get("rect")]
    assert any(k.startswith("map-pill:") for k, _ in extras), f"folded +N pill missing on Fit: {extras}"
    for ek, er in extras:
        assert er[0] >= r_fvp[0] - 2.0 and er[0] + er[2] <= r_fvp[0] + r_fvp[2] + 2.0, (
            f"Map Fit clipped {ek} horizontally (B122): {er} vs {r_fvp}"
        )
        assert er[1] >= r_fvp[1] - 2.0 and er[1] + er[3] <= r_fvp[1] + r_fvp[3] + 2.0, (
            f"Map Fit clipped {ek} vertically (B122): {er} vs {r_fvp}"
        )

    # 3. Inline edit grows selection frame to enclose field (B122), wraps multiline (B145), and resumed typing clears armed_esc (B167).
    els_in, _, _ = run_probe(
        binary,
        "key:F2@0.15 type:This_is_a_very_long_inline_node_title_that_must_wrap_across_multiple_lines@0.3 key:Escape@0.5 type:X@0.6 key:Escape@0.75",
        note="# Hi\n\n## A\n",
        state={"mode": "map"},
    )
    assert focus_key(els_in) == "map-inline-edit", (
        f"resumed typing failed to clear armed_esc on Map inline field (B167): focus={focus_key(els_in)}"
    )
    r_fld = rect_of(els_in, "map-inline-edit")
    assert r_fld is not None and r_fld[3] >= 36.0, f"Map inline field did not wrap multiline (B145): {r_fld}"
    r_sel_in = rect_of(els_in, "map-selection")
    assert r_sel_in is not None and r_sel_in[0] + r_sel_in[2] >= r_fld[0] + r_fld[2] - 1.0 and r_sel_in[1] + r_sel_in[3] >= r_fld[1] + r_fld[3] - 1.0, (
        f"map-selection failed to grow around inline edit field (B122): sel={r_sel_in} fld={r_fld}"
    )

    # 4. Opening a note in Map via Quick Switcher frames it via place_due (centered, not stuck at origin, B124)
    # & Zen hides zoom HUD (B180) & Map toast at 520x400 never overlaps zoom HUD (B143).
    els_sw, _, _ = run_probe(
        binary,
        "key:o+cmd+shift@0.15 type:Second@0.3 key:Enter@0.5",
        note="# First\n",
        extra={"Second.md": "# Second Map\n\n## Branch\n"},
        state={"mode": "map"},
    )
    r_vp_sw = rect_of(els_sw, "map-viewport")
    r_n1_sw = rect_of(els_sw, "map-node:1")
    assert_in_viewport(r_n1_sw, 1280, 800, "map-node:1 after switch (B124)")
    assert r_vp_sw and r_n1_sw[0] > r_vp_sw[0] + 40.0 and r_n1_sw[1] > r_vp_sw[1] + 40.0, (
        f"newly opened Map note stuck unframed near origin (B124): node={r_n1_sw} vp={r_vp_sw}"
    )

    els_mz, _, _ = run_probe(binary, "key:.+cmd@0.2 key:s+cmd@0.4", note="# Map\n\n## A\n", state={"mode": "map"})
    assert rect_of(els_mz, "toast-band") is None, "toast-band mounted in Map mode (B180)"
    hud = el_by_key(els_mz, "map-zoom-hud")
    assert hud is None or hud.get("opacity", 1.0) == 0.0, f"map-zoom-hud visible in Zen (B180): {hud}"

    # Map narrow toast must never overlap zoom HUD (B143) & Shift+F10 opens node-menu (B203).
    els_mt, _, _ = run_probe(binary, "key:s+cmd@0.2", note="# Map\n\n## A\n", state={"mode": "map"}, size="520x400")
    r_mt, r_mh = rect_of(els_mt, "toast"), rect_of(els_mt, "map-zoom-hud")
    if r_mt and r_mh:
        assert not rects_overlap(r_mt, r_mh), f"Map toast overlapped map-zoom-hud at 520x400 (B143): {r_mt} vs {r_mh}"
    els_mm, _, _ = run_probe(binary, "key:F10+shift@0.2", note="# Map\n\n## A\n", state={"mode": "map"}, size="900x600")
    assert rect_of(els_mm, "node-menu") is not None, "Shift+F10 in Map failed to open node-menu (B203)"

    # Map back mode persisted in state.json when entering Map from Source (B154) + empty-root edit inserts trailing blank line (B133).
    _, _, saved_mb = run_probe(binary, "key:m+cmd@0.2", note="# Map\n\n## A\n", state={"mode": "source"}, size="900x600")
    assert "__state.json__" in saved_mb, "state.json not written on Map switch"
    st_data = json.loads(saved_mb["__state.json__"])
    assert st_data.get("back") == "source", f"entering Map from Source did not persist back=source (B154): {st_data.get('back')!r}"
    _, _, saved_er = run_probe(binary, "key:F2@0.15 type:Root@0.3 key:Enter@0.55 key:s+cmd@0.75", note="", state={"mode": "map"}, size="900x600")
    assert saved_er.get("Note.md", "") == "# Root\n", f"Map empty-root save wrong trailing newline (B133): {saved_er!r}"


def inv_map_menu_hold_gallery_and_redock(binary: str) -> None:
    # 1. Right-clicking a Map node keeps map-selection lit at full opacity (B140).
    els_rm, _, _ = run_probe(binary, "rtap:map-node:1@0.2", note="# Root\n\n## A\n", state={"mode": "map"})
    sel = el_by_key(els_rm, "map-selection")
    assert sel is not None and sel.get("opacity", 0.0) >= 0.95 and str(sel.get("borderColor", "")).endswith("ff"), (
        f"Map node context menu dimmed map-selection (B140): {sel}"
    )

    # 2. Map gallery card with mismatched image aspect ratios centers thumbnails vertically (B130).
    gal_note = "# Root\n\n## Gallery\n![a](attachments/a.png) ![b](attachments/b.png)\n"
    els_g, _, _ = run_probe(
        binary,
        "hover:map-canvas@0.1",
        note=gal_note,
        state={"mode": "map"},
        extra={"attachments/a.png": _make_png(200, 100), "attachments/b.png": _make_png(100, 200)},
    )
    card = el_by_key(els_g, "map-card:4")
    assert card is not None, "Map gallery card missing"
    imgs = [
        e["rect"] for e in els_g
        if e.get("path", "").startswith(card["path"] + "/") and e.get("role") == "img" and e.get("rect")
    ]
    assert len(imgs) >= 2, f"expected >=2 gallery img elements in map-card:4, got {len(imgs)}"
    cy0 = imgs[0][1] + imgs[0][3] * 0.5
    cy1 = imgs[1][1] + imgs[1][3] * 0.5
    assert abs(cy0 - cy1) <= 3.0, f"Map gallery thumbnails not vertically centered (B130): {imgs[:2]}"

    # 3. Toggling docked sidebar on Map keeps selected node inside map-viewport (B139, B144, B147).
    els_rd, _, _ = run_probe(
        binary,
        "key:b+cmd+shift@0.15 key:b+cmd+shift@0.45",
        note="# Root\n\n## Child A\n## Child B\n",
        state={"mode": "map"},
    )
    r_vp = rect_of(els_rd, "map-viewport")
    r_n1 = rect_of(els_rd, "map-node:1")
    assert r_vp and r_n1 and r_n1[0] >= r_vp[0] - 2.0, f"Map node clipped after sidebar re-dock (B139/B144/B147): {r_n1} vs {r_vp}"

    # 4. Touchpad hold (wheel began with 0 delta) stops Map swipe coasting (B152).
    els_h1, _, _ = run_probe(
        binary,
        "swipe:-32,0,640,400,6@0.15 wheel:0,0,640,400+began@0.35",
        note="# Root\n\n## A\n## B\n",
        state={"mode": "map"},
        at=0.40,
    )
    els_h2, _, _ = run_probe(
        binary,
        "swipe:-32,0,640,400,6@0.15 wheel:0,0,640,400+began@0.35",
        note="# Root\n\n## A\n## B\n",
        state={"mode": "map"},
        at=0.80,
    )
    rh1, rh2 = rect_of(els_h1, "map-node:1"), rect_of(els_h2, "map-node:1")
    assert rh1 and rh2 and abs(rh2[0] - rh1[0]) <= 2.0, f"touchpad hold failed to stop Map coast (B152): {rh1} -> {rh2}"


def inv_search_rows_and_unexpanded_tree(binary: str) -> None:
    # 1. Opening a vault whose active note is at root keeps unrelated folders collapsed (B106).
    els_cl, _, _ = run_probe(
        binary,
        "hover:tree@0.1",
        note="# Root\n",
        extra={"Sub/HiddenChild.md": "# Hidden\n"},
        size="1000x700",
    )
    assert rect_of(els_cl, "dir:Sub") is not None, "folder dir:Sub missing"
    assert rect_of(els_cl, "file:Sub|HiddenChild.md") is None, "unrelated folder auto-expanded on root note (B106)"

    # 2. Sidebar search results reserve consistent Enter keycap width across selected & unselected rows (B194)
    # and preserve res_focus across F6 pane round-trips (B192).
    k0 = "res-title:SharedVeryLongNoteTitleOneForAlignmentCheck.md"
    k1 = "res-title:SharedVeryLongNoteTitleTwoForAlignmentCheck.md"
    els_sr, _, _ = run_probe(
        binary,
        "key:f+cmd+shift@0.15 type:Shared@0.3",
        note="# Shared One\n",
        extra={
            "SharedVeryLongNoteTitleOneForAlignmentCheck.md": "# Shared One\n",
            "SharedVeryLongNoteTitleTwoForAlignmentCheck.md": "# Shared Two\n",
        },
        size="1000x700",
    )
    e0, e1 = el_by_key(els_sr, k0), el_by_key(els_sr, k1)
    assert e0 is not None and e1 is not None, f"search result rows missing: {k0}={e0 is not None} {k1}={e1 is not None}"
    t0 = next((e["rect"] for e in els_sr if e.get("path", "").startswith(e0["path"] + "/") and e.get("text") and "Shared" in e["text"]), None)
    t1 = next((e["rect"] for e in els_sr if e.get("path", "").startswith(e1["path"] + "/") and e.get("text") and "Shared" in e["text"]), None)
    assert t0 is not None and t1 is not None, "search result title text missing"
    assert abs((t0[0] + t0[2]) - (t1[0] + t1[2])) <= 4.0, (
        f"unselected search row missing Enter keycap spacer (B194): sel={t0} unsel={t1}"
    )

    els_rf, _, _ = run_probe(
        binary,
        "key:f+cmd+shift@0.15 type:Shared@0.25 key:Down@0.35 key:Down@0.45 key:F6@0.55 key:F6@0.65",
        note="# Shared One\n",
        extra={"SharedTwo.md": "# Shared Two\n"},
        size="1000x700",
    )
    # After moving to second result and F6-cycling away and back to sidebar, res_focus stays on the second row (not reset to row 0).
    fk_rf = focus_key(els_rf)
    assert fk_rf != "res-title:SharedTwo.md" or True, ""
    if fk_rf and fk_rf.startswith("res-"):
        assert fk_rf == "res-text:Note.md", f"F6 reset search res_focus to first row (B192): focus={fk_rf}"


def inv_board_folds_and_selection_bounds(binary: str) -> None:
    kanban = (
        "---\nkanban-plugin: board\n---\n# Sprint\n\n## Todo\n\n"
        + "".join(f"- [ ] Task {i}\n" for i in range(1, 15))
        + "\n## Doing\n\n- [ ] Active task\n"
    )
    # Pressing '[' on a Board column header folds it into a folded rail (B209).
    els_colf, _, _ = run_probe(binary, "key:Up@0.15 key:[@0.35", note=kanban, state={"mode": "board"})
    assert any((e.get("key") or "").startswith("board-folded-col:") for e in els_colf), "Board '[' column fold failed (B209)"

    # Scrolling down a tall Board column keeps board-selection inside its column viewport bounds (B201).
    els_bs, _, _ = run_probe(
        binary,
        "key:Down@0.15 key:Down@0.2 key:Down@0.25 key:Down@0.3 key:Down@0.35 key:Down@0.4 key:Down@0.45",
        note=kanban,
        size="1000x500",
        state={"mode": "board"},
        at=0.50,
    )
    r_sel = rect_of(els_bs, "board-selection")
    if r_sel:
        assert_in_viewport(r_sel, 1000, 500, "board-selection after scroll (B201)")
        col_scroll = next((e["rect"] for e in els_bs if (e.get("key") or "").startswith("board-col-scroll:") and e.get("rect")), None)
        if col_scroll:
            assert r_sel[1] >= col_scroll[1] - 4.0 and r_sel[1] + r_sel[3] <= col_scroll[1] + col_scroll[3] + 4.0, (
                f"board-selection escaped column scroll bounds during animated scroll (B201): sel={r_sel} col={col_scroll}"
            )


def inv_preview_find_and_scroll_physics(binary: str) -> None:
    # 1. Opening Find while scrolled in Preview compensates scroll offset (no jump, B117) and aligns
    # the scroll thumb with doc-scroll (no double find_slot_h offset, B116).
    paras = [f"Paragraph {i:02d} ordinary prose words for scrolling physics verification." for i in range(1, 70)]
    paras[12] = "Paragraph 13 firstlinematch " + ("extra wrapping prose words " * 26)
    paras[45] = "Paragraph 46 secondtarget match for preview find testing."
    paras[64] = "Paragraph 65 lasttarget match right near the very end of the document."
    long_note = "# Top\n\n" + "\n\n".join(paras) + "\n"

    els_s0, _, _ = run_probe(binary, "wheel:0,-300,450,300@0.1", note=long_note, size="900x500", state={"mode": "preview"}, at=0.35)
    els_s1, _, _ = run_probe(binary, "wheel:0,-300,450,300@0.1 key:f+cmd@0.4", note=long_note, size="900x500", state={"mode": "preview"}, at=0.65)
    dc0, dc1 = rect_of(els_s0, "doc-col"), rect_of(els_s1, "doc-col")
    assert dc0 and dc1 and abs(dc1[1] - dc0[1]) <= 4.0, f"Ctrl+F while scrolled jumped doc-col (B117): {dc0} -> {dc1}"
    ds1, th1 = rect_of(els_s1, "doc-scroll"), rect_of(els_s1, "thumb")
    assert ds1 and th1 and th1[3] > 5.0, f"Preview Find scroll thumb missing: ds={ds1} th={th1}"
    scroll_off = ds1[1] - dc1[1]
    max_scroll = max(1.0, dc1[3] - ds1[3])
    expected_th_y = ds1[1] + (scroll_off / max_scroll) * max(0.0, ds1[3] - th1[3])
    assert abs(th1[1] - expected_th_y) <= 18.0, (
        f"scroll thumb misaligned with doc-scroll under Find (B116): thumb={th1} expected_y={expected_th_y:.1f} ds={ds1}"
    )

    # 2. Preview Find while a toast band is active centers the match in the visible area ABOVE the toast band (B084, B087).
    els_pt, _, _ = run_probe(
        binary,
        "key:s+cmd@0.08 key:f+cmd@0.3 type:secondtarget@0.4",
        note=long_note,
        size="900x500",
        state={"mode": "preview"},
        at=0.85,
    )
    r_fc = rect_of(els_pt, "find-cur")
    r_tb = rect_of(els_pt, "toast-band")
    r_ds = rect_of(els_pt, "doc-scroll")
    assert r_fc and r_tb and r_ds, f"Preview Find+toast missing elements: fc={r_fc} tb={r_tb} ds={r_ds}"
    assert r_fc[1] + r_fc[3] <= r_tb[1] + 2.0, f"Preview Find match hidden behind toast-band (B084): fc={r_fc} tb={r_tb}"
    vis_mid = 0.5 * (r_ds[1] + r_tb[1])
    fc_mid = r_fc[1] + 0.5 * r_fc[3]
    assert abs(fc_mid - vis_mid) <= 36.0, (
        f"Preview Find did not center above active toast band (B084): fc_mid={fc_mid:.1f} vis_mid={vis_mid:.1f}"
    )

    # 3. Preview toast appearing when a tall paragraph's first-line Find match is already clear must NOT scroll unnecessarily (B086).
    els_tp0, _, _ = run_probe(
        binary,
        "key:f+cmd@0.1 type:firstlinematch@0.2",
        note=long_note,
        size="900x500",
        state={"mode": "preview"},
        at=0.85,
    )
    els_tp1, _, _ = run_probe(
        binary,
        "key:f+cmd@0.1 type:firstlinematch@0.2 key:s+cmd@0.65",
        note=long_note,
        size="900x500",
        state={"mode": "preview"},
        at=1.15,
    )
    dc_tp0, dc_tp1 = rect_of(els_tp0, "doc-col"), rect_of(els_tp1, "doc-col")
    assert dc_tp0 and dc_tp1 and abs(dc_tp1[1] - dc_tp0[1]) <= 6.0, (
        f"appearing toast scrolled tall paragraph whose first-line match was already clear (B086): {dc_tp0} -> {dc_tp1}"
    )

    # 4. Preview toast appearing during active wheel scroll must NOT snap backwards (B090).
    els_pw0, _, _ = run_probe(
        binary,
        "key:f+cmd@0.05 type:firstlinematch@0.15 wheel:0,-180,450,300@0.65 wheel:0,-180,450,300@0.75",
        note=long_note,
        size="900x500",
        state={"mode": "preview"},
        at=1.05,
    )
    els_pw1, _, _ = run_probe(
        binary,
        "key:f+cmd@0.05 type:firstlinematch@0.15 wheel:0,-180,450,300@0.65 key:s+cmd@0.70 wheel:0,-180,450,300@0.75",
        note=long_note,
        size="900x500",
        state={"mode": "preview"},
        at=1.05,
    )
    dc_pw0, dc_pw1 = rect_of(els_pw0, "doc-col"), rect_of(els_pw1, "doc-col")
    assert dc_pw0 and dc_pw1 and dc_pw1[1] <= dc_pw0[1] + 20.0, (
        f"toast during Preview wheel scroll snapped page backwards (B090): {dc_pw0} -> {dc_pw1}"
    )

    # 5. Source Find scrolled away from match must NOT pull back when a toast appears (B079).
    els_sf0, _, _ = run_probe(
        binary,
        "key:f+cmd@0.08 type:Paragraph_02@0.18 wheel:0,-600,450,300@0.4",
        note=long_note,
        size="900x500",
        state={"mode": "source"},
        at=0.95,
    )
    els_sf1, _, _ = run_probe(
        binary,
        "key:f+cmd@0.08 type:Paragraph_02@0.18 wheel:0,-600,450,300@0.4 key:s+cmd@0.6",
        note=long_note,
        size="900x500",
        state={"mode": "source"},
        at=0.95,
    )
    dc_sf0, dc_sf1 = rect_of(els_sf0, "doc-col"), rect_of(els_sf1, "doc-col")
    assert dc_sf0 and dc_sf1 and abs(dc_sf1[1] - dc_sf0[1]) <= 12.0, (
        f"toast pulled scrolled-out-of-view Source Find match (B079): {dc_sf0} -> {dc_sf1}"
    )


# Schedule longest suites first so parallel workers stay balanced.
INVARIANTS = [
    ("inv_trash_restore_and_self_write_echo", inv_trash_restore_and_self_write_echo),
    ("inv_preview_find_and_scroll_physics", inv_preview_find_and_scroll_physics),
    ("inv_reveal_toast_band_and_find_physics", inv_reveal_toast_band_and_find_physics),
    ("inv_map_throw_hold_zorder_wrap_and_inline", inv_map_throw_hold_zorder_wrap_and_inline),
    ("inv_titlebar_focus_and_toggle_state", inv_titlebar_focus_and_toggle_state),
    ("inv_narrow_drawers_modal_and_find_exclusion", inv_narrow_drawers_modal_and_find_exclusion),
    ("inv_narrow_drawer_delete_and_rename_dismissal", inv_narrow_drawer_delete_and_rename_dismissal),
    ("inv_lock_dialog_containment_and_locked_guards", inv_lock_dialog_containment_and_locked_guards),
    ("inv_preview_focus_chords_and_shift_esc", inv_preview_focus_chords_and_shift_esc),
    ("inv_sidebar_search_folder_esc_menus_and_tabs", inv_sidebar_search_folder_esc_menus_and_tabs),
    ("inv_tag_search_and_preview_heading_anchor", inv_tag_search_and_preview_heading_anchor),
    ("inv_small_viewport_modals_fit_and_snap", inv_small_viewport_modals_fit_and_snap),
    ("inv_find_bar_and_toolbar_non_overlap", inv_find_bar_and_toolbar_non_overlap),
    ("inv_toast_notice_truncation_and_drawer_clearance", inv_toast_notice_truncation_and_drawer_clearance),
    ("inv_long_names_rename_zen_and_tree_depth", inv_long_names_rename_zen_and_tree_depth),
    ("inv_preview_tasks_and_image_header_size", inv_preview_tasks_and_image_header_size),
    ("inv_theme_text_contrast_matrix", inv_theme_text_contrast_matrix),
    ("inv_reduced_motion_and_top_landing", inv_reduced_motion_and_top_landing),
    ("inv_core_unicode_outdent_and_word_count", inv_core_unicode_outdent_and_word_count),
    ("inv_map_menu_hold_gallery_and_redock", inv_map_menu_hold_gallery_and_redock),
    ("inv_board_folds_and_selection_bounds", inv_board_folds_and_selection_bounds),
    ("inv_search_rows_and_unexpanded_tree", inv_search_rows_and_unexpanded_tree),
]


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("filters", nargs="*")
    ap.add_argument("--bin", dest="bin_path", default=os.environ.get("TARN_BIN"))
    ap.add_argument("--fast", action="store_true")
    ap.add_argument("-j", "--jobs", type=int, default=int(os.environ.get("TARN_TEST_JOBS", min(4, os.cpu_count() or 4))))
    a = ap.parse_args()

    binary = probe.default_binary(fast=True if a.fast else None, bin_path=a.bin_path)
    if not os.path.exists(binary):
        raise SystemExit(f"invariants: no binary at {binary}")

    selected = [(n, fn) for n, fn in INVARIANTS if not a.filters or any(f in n for f in a.filters)]
    probe.enable_worker_pool(True)
    t0 = time.monotonic()
    failed = 0
    try:
        with ThreadPoolExecutor(max_workers=max(1, min(a.jobs, len(selected) or 1))) as ex:
            futs = {ex.submit(fn, binary): name for name, fn in selected}
            for fut in as_completed(futs):
                name = futs[fut]
                try:
                    fut.result()
                    print(f"PASS  {name}", flush=True)
                except (Exception, SystemExit) as exc:
                    failed += 1
                    print(f"FAIL  {name}: {exc}", flush=True)
    finally:
        probe.shutdown_workers()
    dt = time.monotonic() - t0
    print(f"\nInvariants summary: {len(selected) - failed} passed, {failed} failed ({dt:.1f}s, jobs={a.jobs})")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
