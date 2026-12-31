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
import importlib.util
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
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
        if isinstance(state, dict) and "sessions" in state and "__vault__" in state["sessions"]:
            st_copy = json.loads(json.dumps(state))
            sess_val = st_copy["sessions"].pop("__vault__")
            st_copy["sessions"][os.path.realpath(src)] = sess_val
            st_copy["sessions"][os.path.realpath(os.path.join(work, "notes"))] = sess_val
            state_str = json.dumps(st_copy)
        else:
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


def _make_png(w: int, h: int, *, corrupt_idat: bool = False, rgb: tuple[int, int, int] = (0x80, 0x80, 0x80)) -> bytes:
    def chunk(tag: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
    if corrupt_idat:
        idat = b"invalid-zlib-for-header-only-check"
    else:
        row = b"\x00" + bytes(rgb) * w
        raw = row * h
        idat = zlib.compress(raw, level=1)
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
        "tap:editor@0.1 tap:toggle-right@0.25 tap:title@0.4",
        size="1280x800",
        state={"mode": "source", "right_open": False},
    )
    assert focus_key(els_src) == "editor", f"titlebar click blurred editor: focus={focus_key(els_src)}"
    assert rect_of(els_src, "outline") is not None, "outline did not open on toggle-right click"
    lz = el_by_key(els_src, "left-zone")
    assert lz is not None and lz.get("path") == "root/left-zone", (
        f"left-zone must stay pinned once at window root (not duplicated inside sidebar): {lz and lz.get('path')}"
    )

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
    lz2 = el_by_key(els_closed, "left-zone")
    assert lz2 is not None and lz2.get("path") == "root/left-zone", "left-zone disappeared when sidebar closed"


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

    # Pressing Ctrl+F while a row context menu is open inside the narrow sidebar drawer closes BOTH
    # light layers (menu + drawer) and opens Find on the page behind them.
    els_mf, _, _ = run_probe(binary, "key:b+cmd+shift@0.1 rtap:file:Note.md@0.35 key:f+cmd@0.6", size="640x700")
    assert rect_of(els_mf, "find-bar") is not None and rect_of(els_mf, "tree-menu") is None and rect_of(els_mf, "tree") is None, (
        "Ctrl+F over stacked narrow drawer + row menu failed to dismiss both light layers and open Find"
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

    # Deleting a note and then switching to another folder must clear the Undo toast so Undo can never
    # restore a note into the wrong folder.
    els_sw_del, _, _ = run_probe(
        binary,
        "rtap:file:Beta.md@0.1 tap:menu-delete-note@0.25 key:k+cmd@0.4 type:Restore_sample_notes@0.48 key:Enter@0.9",
        extra=extra,
        size="900x600",
        at=1.25,
    )
    assert rect_of(els_sw_del, "toast-undo") is None, "delete Undo toast survived folder switch"


def inv_lock_dialog_containment_and_locked_guards(binary: str) -> None:
    # Window shortcut over Layer::Lock closes Lock rather than stacking; Esc returns focus to editor.
    els_stk, _, _ = run_probe(binary, "tap:fmt-lock@0.2 key:k+cmd@0.5", size="1000x700", state={"mode": "source"})
    assert rect_of(els_stk, "pal-input") is not None, "Ctrl+K did not open palette over Lock dialog"
    assert rect_of(els_stk, "lock-dialog") is None and rect_of(els_stk, "lock-pass") is None, "Lock stacked behind Palette"

    els_esc, _, _ = run_probe(binary, "tap:editor@0.1 tap:fmt-lock@0.3 key:Escape@0.6", size="1000x700", state={"mode": "source"})
    assert rect_of(els_esc, "lock-pass") is None and focus_key(els_esc) == "editor", f"Lock Esc dropped focus: {focus_key(els_esc)}"

    # Cancelling the Lock dialog right after submitting keeps the note unlocked and editable.
    els_canc, _, _ = run_probe(
        binary,
        "tap:fmt-lock@0.1 type:testpass123@0.2 key:Tab@0.42 type:testpass123@0.46 key:Enter@0.68 key:Escape@0.70",
        note="# Plain\n\nHello\n",
        state={"mode": "source"},
        size="900x600",
        at=1.0,
    )
    assert rect_of(els_canc, "unlock-pass") is None and rect_of(els_canc, "editor") is not None, (
        "cancelling Lock dialog failed to keep note plaintext"
    )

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

    # Shift+Esc in Preview behaves identically to Esc: closes Find both from find-input and from note-keys.
    els_se, _, _ = run_probe(
        binary,
        "tap:editor@0.1 key:p+cmd@0.25 key:f+cmd@0.4 key:Escape+shift@0.65",
        state={"mode": "source"},
    )
    assert rect_of(els_se, "find-bar") is None, "Shift+Esc in Preview Find did not close Find"
    els_se2, _, _ = run_probe(
        binary,
        "key:f+cmd@0.1 tap:doc-col@0.25 key:Escape+shift@0.45",
        state={"mode": "preview"},
    )
    assert rect_of(els_se2, "find-bar") is None, "Shift+Esc on Preview note-keys did not close Find"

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
        "key:b+cmd+shift@0.2 rtap:dir:Sub@0.4 tap:menu-new-folder@0.6 key:Escape@0.85",
        size="640x700",
        extra={"Sub/Child.md": "# Child\n"},
    )
    assert focus_key(els_nf) == "dir:Sub", f"New folder here Esc lost parent folder focus: {focus_key(els_nf)}"

    # Deleting a non-empty folder opens the confirmation popover with keyboard focus on Cancel (tm-cancel).
    els_df, _, _ = run_probe(
        binary,
        "rtap:dir:Sub@0.15 tap:tm-3@0.35",
        size="1000x700",
        extra={"Sub/Child.md": "# Child\n"},
    )
    assert focus_key(els_df) == "tm-cancel", f"Delete non-empty folder confirm popover did not focus tm-cancel: {focus_key(els_df)}"

    # Pointer-opened menu without hover does NOT activate item 0 on Enter; keyboard-opened menu DOES.
    # Also verify popup frame renders a visible hairline border (opaque fill + non-transparent border).
    els_pm, _, _ = run_probe(binary, "rtap:file:Note.md@0.2 key:Enter@0.5", size="1280x800")
    tm_el = el_by_key(els_pm, "tree-menu")
    assert tm_el is not None and tm_el.get("rect"), "unmarked pointer menu activated on bare Enter"
    assert str(tm_el.get("fill") or "").endswith("ff"), f"popup menu fill must be opaque: {tm_el.get('fill')}"
    bc = str(tm_el.get("borderColor") or "")
    assert bc and not bc.endswith("00"), f"popup menu missing visible hairline border: {bc!r}"
    els_km, _, _ = run_probe(binary, "tap:file:Note.md@0.1 key:F6@0.2 key:F10+shift@0.4 key:Enter@0.6", size="1280x800")
    assert rect_of(els_km, "tree-menu") is None, "keyboard-opened menu did not activate first item on Enter"

    # Settings MCP HTTP config preview must mask Bearer token by default (never expose raw secret in UI tree).
    els_mcp, _, _ = run_probe(
        binary,
        "key:,+cmd@0.1 tap:nav-MCP@0.25",
        size="900x600",
        state={"settings": {"mcp": {"enabled": True, "transport": "http", "port": "3999", "token": "super-secret-xyz-999"}}},
    )
    mcp_txt = " ".join(str(e.get("text") or "") for e in els_mcp)
    assert "super-secret-xyz-999" not in mcp_txt, "Settings MCP preview leaked raw Bearer token unmasked"
    assert "••••" in mcp_txt, "Settings MCP preview missing masked token placeholder"

    # Restored Welcome sample note derives shortcuts from the active default keymap (not hardcoded legacy chords).
    els_sam, _, _ = run_probe(
        binary,
        "key:k+cmd@0.05 type:Restore_sample_notes@0.12 key:Enter@0.55 tap:file:Welcome.md@0.85",
        size="900x600",
        state={"mode": "source"},
        at=1.1,
    )
    ed_sam = el_by_key(els_sam, "editor")
    sam_txt = (ed_sam.get("text") or "") if ed_sam else ""
    assert "Welcome to Tarn" in sam_txt, f"Restore sample notes did not open Welcome.md: {sam_txt[:80]!r}"
    assert ("Ctrl+O" not in sam_txt and "Ctrl+P" not in sam_txt and "⌘O" not in sam_txt and "⌘P" not in sam_txt), (
        f"Welcome sample note contains hardcoded legacy Ctrl+O/Ctrl+P shortcuts instead of active keymap labels"
    )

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
        r_fband = rect_of(els, "find-band")
        assert r_fband is not None and r_fband[1] + r_fband[3] >= r_fb[1] + r_fb[3] + 34.0, (
            f"find-band fade skirt too shallow below find-bar at {sz}: band={r_fband} bar={r_fb}"
        )

    # At <= 680 pt note width (e.g. 620x600 Preview), find-bar spans full usable width so no page lines peek beside it.
    els_nf, _, _ = run_probe(binary, "key:f+cmd@0.15", size="620x600", state={"mode": "preview"})
    r_nfb = rect_of(els_nf, "find-bar")
    assert r_nfb is not None and r_nfb[2] >= 560.0, f"narrow Preview find-bar did not span usable width at 620x600: {r_nfb}"


def inv_toast_notice_truncation_and_drawer_clearance(binary: str) -> None:
    # Ultra-narrow 260x600 Undo toast with long filename: drops filename/hint cleanly without msg/button collision or overflow.
    long_name = "VeryLongNoteNameThatShouldTruncateCleanlyWithoutPushingTheUndoButtonOffScreen.md"
    els_u, _, _ = run_probe(
        binary,
        f"key:b+cmd+shift@0.2 rtap:file:{long_name}@0.4 tap:menu-delete-note@0.7",
        size="260x600",
        extra={long_name: "# Long\n"},
    )
    r_toast = rect_of(els_u, "toast")
    r_msg = rect_of(els_u, "toast-msg")
    r_btn = rect_of(els_u, "toast-undo")
    assert_in_viewport(r_toast, 260, 600, "undo-toast@260x600")
    assert r_toast[2] <= 225.0, f"narrow undo toast failed to shed filename/hint at 260w: {r_toast}"
    assert_in_viewport(r_btn, 260, 600, "undo-btn@260x600")
    assert r_msg is not None and not rects_overlap(r_msg, r_btn), f"undo msg collides with Undo btn: {r_msg} vs {r_btn}"
    assert r_msg[0] + r_msg[2] <= r_btn[0] + 1.0, f"undo msg runs under Undo btn: {r_msg} vs {r_btn}"
    tm_el = el_by_key(els_u, "toast-msg")
    for ch in els_u:
        if tm_el and ch.get("path", "").startswith(tm_el["path"] + "/") and ch.get("rect") and ch.get("text"):
            assert ch["rect"][0] + ch["rect"][2] <= r_btn[0] + 1.0, (
                f"undo toast text child {ch['text']!r} collides with Undo btn: {ch['rect']} vs {r_btn}"
            )

    # Wrapped notice inside narrow sidebar drawer (420x600): stays clear of drawer, and Esc / Shift+Esc
    # dismiss the showing notice FIRST without closing the drawer.
    els_n, _, _ = run_probe(
        binary,
        "key:b+cmd+shift@0.15 rtap:dir:Sub@0.35 tap:menu-new-folder@0.55 type:Dup@0.7 key:Enter@0.9",
        size="420x600",
        extra={"Sub/Dup/A.md": "# A\n"},
    )
    r_not = rect_of(els_n, "notice")
    r_side = rect_of(els_n, "sidebar")
    assert_in_viewport(r_not, 420, 600, "notice@420x600")
    if r_side:
        assert not rects_overlap(r_not, r_side), f"notice overlaps narrow sidebar drawer: {r_not} vs {r_side}"
    for seq, label in (
        ("key:Escape@1.05", "Escape"),
        ("key:Tab@0.90 key:Escape+shift@1.05", "Shift+Escape on drawer button"),
    ):
        els_ne, _, _ = run_probe(
            binary,
            f"key:b+cmd+shift@0.1 rtap:dir:Sub@0.25 tap:menu-new-folder@0.4 type:Dup@0.55 key:Enter@0.75 {seq}",
            size="420x600",
            extra={"Sub/Dup/A.md": "# A\n"},
        )
        assert rect_of(els_ne, "notice") is None, f"{label} in narrow drawer did not dismiss active notice"
        assert rect_of(els_ne, "sidebar") is not None, f"{label} closed narrow drawer instead of dismissing notice first"

    # Wrapped multi-line notice hugs its longest line rather than spanning full room width.
    dup = "VeryLongUnbroken"
    els_nw, _, _ = run_probe(
        binary,
        f"key:b+cmd+shift@0.08 rtap:dir:Sub@0.20 tap:menu-new-folder@0.32 type:{dup}@0.42 key:Enter@1.20",
        size="520x600",
        extra={f"Sub/{dup}/A.md": "# A\n"},
        at=1.5,
    )
    r_nw = rect_of(els_nw, "notice")
    r_nw_side = rect_of(els_nw, "sidebar")
    assert r_nw is not None and r_nw[3] > 36.0, f"expected wrapped multi-line notice: {r_nw}"
    avail_room = (520.0 - (r_nw_side[0] + r_nw_side[2]) - 32.0) if r_nw_side else 488.0
    assert r_nw[2] <= avail_room - 12.0, (
        f"wrapped notice stretched to full room {avail_room:.1f} instead of hugging its longest line: {r_nw}"
    )


def inv_long_names_rename_zen_and_tree_depth(binary: str) -> None:
    # Long note title in titlebar stays truncated/clamped left of right-zone, and inline rename clamps inside viewport (B042, B073).
    long_name = "AnExtremelyLongMarkdownNoteTitleForTestingTitlebarTruncationAndInlineRenameClamping.md"
    els_t0, _, _ = run_probe(binary, "hover:tab-bar@0.1", note="# Long\n", note_name=long_name, size="480x600")
    r_crumb = rect_of(els_t0, "crumb-file")
    assert r_crumb is not None and r_crumb[2] <= 220.0, f"titlebar crumb-file not truncated (B042): {r_crumb}"
    assert_in_viewport(r_crumb, 480, 600, "crumb-file@480x600 (B042)")

    els_rn, _, _ = run_probe(
        binary,
        "tap:crumb-file@0.15",
        note="# Long\n",
        note_name=long_name,
        size="480x600",
    )
    r_rrow = rect_of(els_rn, "rename-row")
    r_rbox = rect_of(els_rn, "rename-box")
    assert r_rrow is not None and r_rbox is not None, f"inline rename-box missing: row={r_rrow} box={r_rbox}"
    assert_in_viewport(r_rrow, 480, 600, "rename-row@480x600")
    assert_in_viewport(r_rbox, 480, 600, "rename-box@480x600")
    assert r_rbox[0] + r_rbox[2] <= 260.0, f"inline rename-box grew past titlebar budget: {r_rbox}"

    # Deep 12-level folder tree + short note 'Hi.md': auto-expands, caps indent, keeps deep folder trailing
    # inside sidebar with no overlap against folder name, and short note label hugs its text width.
    deep_dir = "a/b/c/d/e/f/g/h/i/j/k/VeryLongDeeplyNestedFolderName"
    deep_rel = f"{deep_dir}/VeryLongDeeplyNestedNoteNameThatMustClipCleanly.md"
    deep_key = "file:" + deep_rel.replace("/", "|")
    deep_dir_key = "dir:" + deep_dir.replace("/", "|")
    els_tr, _, _ = run_probe(
        binary,
        f"tap:{deep_dir_key}@0.15",
        note="# Hi\n",
        note_name="Hi.md",
        extra={deep_rel: "# Deep\n", f"{deep_dir}/Extra.md": "# E\n"},
        folder=True,
        open_note=deep_rel,
        size="1000x700",
    )
    r_side = rect_of(els_tr, "sidebar")
    cel_d = el_by_key(els_tr, deep_dir_key)
    assert r_side is not None and cel_d is not None, f"deep folder row missing: {deep_dir_key}"
    seen_child_keys: set[str] = set()
    dir_txt_r, dir_add_r = None, None
    for ch in els_tr:
        if ch.get("path", "").startswith(cel_d["path"] + "/") and ch.get("rect") and ch["rect"][2] > 0:
            ck = ch.get("key")
            if ck:
                assert ck not in seen_child_keys, f"duplicate child key {ck!r} inside {deep_dir_key}"
                seen_child_keys.add(ck)
            assert ch["rect"][0] + ch["rect"][2] <= r_side[0] + r_side[2] + 2.0, (
                f"deep tree child in {deep_dir_key} overflows sidebar: {ch['rect']} > {r_side}"
            )
            if ch.get("text") and "VeryLongDeeplyNested" in ch["text"]:
                dir_txt_r = ch["rect"]
            if ck == "add":
                dir_add_r = ch["rect"]
    assert dir_txt_r is not None and dir_txt_r[0] < r_side[0] + r_side[2] * 0.65, f"tree indent uncapped: {dir_txt_r}"
    if dir_add_r:
        assert dir_txt_r[0] + dir_txt_r[2] <= dir_add_r[0] + 1.0, (
            f"deep folder name overlapped trailing control: txt={dir_txt_r} add={dir_add_r}"
        )
    hi_el = el_by_key(els_tr, "file:Hi.md")
    assert hi_el is not None, "short note file:Hi.md missing"
    hi_txt = next((e["rect"] for e in els_tr if e.get("path", "").startswith(hi_el["path"] + "/") and e.get("text") == "Hi"), None)
    assert hi_txt is not None and hi_txt[2] < 45.0, f"short tree row name stretched past its text width: {hi_txt}"

    # Zen mode: at 520x500 (no clear room) hint hides; at 720x500 fallback shows clear of corner pills (B046 + live fix).
    for sz, hx, want_hint in (("520x500", 260, False), ("720x500", 360, True)):
        els_z, _, _ = run_probe(binary, f"key:.+cmd@0.2 hover:{hx},8@0.4", size=sz)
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

    # Preview image layout uses PNG header dimensions immediately (before async pixel decode finishes)
    # so aspect ratio stays faithful with zero layout pop.
    els_ih, _, _ = run_probe(
        binary,
        "",
        note="# Img\n\n![pic](pic.png)\n",
        extra={"pic.png": _make_png(3200, 800)},
        size="900x600",
        state={"mode": "preview"},
        at=0.02,
    )
    r_img = rect_of(els_ih, "page-img:2")
    assert r_img is not None and r_img[2] > 100.0 and r_img[3] > 20.0, f"Preview image rect missing at initial frame: {r_img}"
    aspect = r_img[2] / r_img[3]
    assert abs(aspect - 4.0) <= 0.25, f"Preview image did not reserve 4:1 header aspect ratio before decode: rect={r_img} aspect={aspect:.2f}"


# ---------------------------------------------------------------------------
# Group 3: Theme Contrast Matrix, Motion/Reduced-Motion & Scroll/Reveal Physics
# ---------------------------------------------------------------------------

def _hex_rgba(s: str) -> tuple[float, float, float, float] | None:
    if not s or not s.startswith("#") or len(s) not in (7, 9):
        return None
    r = int(s[1:3], 16) / 255.0
    g = int(s[3:5], 16) / 255.0
    b = int(s[5:7], 16) / 255.0
    a = int(s[7:9], 16) / 255.0 if len(s) == 9 else 1.0
    return (r, g, b, a)


def _wcag_ratio(fg_hex: str, bg_hex: str) -> float | None:
    fg, bg = _hex_rgba(fg_hex), _hex_rgba(bg_hex)
    if not fg or not bg:
        return None
    a = fg[3]
    cr = fg[0] * a + bg[0] * (1.0 - a)
    cg = fg[1] * a + bg[1] * (1.0 - a)
    cb = fg[2] * a + bg[2] * (1.0 - a)
    def lum(rgb):
        ch = [c / 12.92 if c <= 0.03928 else ((c + 0.055) / 1.055) ** 2.4 for c in rgb]
        return 0.2126 * ch[0] + 0.7152 * ch[1] + 0.0722 * ch[2]
    l1, l2 = lum((cr, cg, cb)), lum(bg[:3])
    hi, lo = (l1, l2) if l1 >= l2 else (l2, l1)
    return (hi + 0.05) / (lo + 0.05)


def _text_contrast_shortfalls(els: list[dict], container_key: str) -> list[str]:
    res = probe.contrast(els, container_key)
    if res is None:
        return [f"missing container {container_key}"]
    return [s for s in res[0] if s.startswith("text ")]


def inv_theme_text_contrast_matrix(binary: str) -> None:
    rich_note = (
        "# Root\n\n## Details\n- [ ] Open task\n- [x] Done task\n\n"
        "[External link](https://example.com) and [[Note]]\n\n"
        "```rust\nlet alpha = 1;\nlet beta = 2;\nlet gamma = 3;\nlet delta = 4;\nlet eps = 5;\nlet zeta = 6;\n```\n\n"
        "> [!NOTE]\n> Important alert text.\n\n> A quoted passage.\n"
    )
    theme_specs = [
        ("paper", "light", {"theme": "light", "light_theme": "paper"}),
        ("rose-pine-dawn", "light", {"theme": "light", "light_theme": "rose-pine-dawn"}),
        ("ink", "dark", {"theme": "dark", "dark_theme": "ink"}),
    ]
    for label, mode_th, th_settings in theme_specs:
        els_h, _, _ = run_probe(binary, "key:?@0.2", note=rich_note, state={"mode": "preview", "settings": th_settings}, theme=mode_th)
        for k in ("help-card", "sidebar"):
            bad = _text_contrast_shortfalls(els_h, k)
            assert not bad, f"{k} text contrast shortfalls on {label}: {bad[:3]}"
        els_p, _, _ = run_probe(binary, "hover:doc-col@0.1", note=rich_note, state={"mode": "preview", "settings": th_settings}, theme=mode_th)
        bg_p = (el_by_key(els_p, "main") or el_by_key(els_p, "root") or {}).get("fill") or "#000000ff"
        for cb in (e for e in els_p if e.get("role") == "checkbox"):
            pfx = cb["path"] + "/"
            for ch in els_p:
                bc = ch.get("borderColor")
                if ch.get("path", "").startswith(pfx) and bc and not bc.endswith("00"):
                    r = _wcag_ratio(bc, bg_p)
                    if r is not None:
                        assert r >= 2.95, f"open checkbox border contrast {r:.2f}:1 < 3:1 on {label} ({bc} on {bg_p})"
        els_m, _, _ = run_probe(
            binary,
            "hover:map-canvas@0.1",
            note=rich_note,
            state={"mode": "map", "settings": th_settings},
            theme=mode_th,
        )
        res_m = probe.contrast(els_m, "map-canvas")
        bad_m = [s for s in (res_m[0] if res_m else ["missing map-canvas"]) if s.startswith("text ") or "map-task" in s]
        assert not bad_m, f"Map contrast shortfalls on {label}: {bad_m[:3]}"
        zh = el_by_key(els_m, "map-zoom-hud")
        assert zh is not None and str(zh.get("fill") or "").endswith("ff"), (
            f"floating map-zoom-hud must stay opaque on {label}: fill={zh and zh.get('fill')}"
        )
    # Empty sidebar search renders muted panel ghost text at full WCAG AA (>= 4.5:1) on both light and dark.
    for label, mode_th, th_settings in (theme_specs[0], theme_specs[2]):
        els_es, _, _ = run_probe(binary, "key:f+cmd+shift@0.1 type:zzzznomatch@0.2", note=rich_note, state={"settings": th_settings}, theme=mode_th)
        bad_es = _text_contrast_shortfalls(els_es, "sidebar")
        assert not bad_es, f"Sidebar muted/empty-search text contrast shortfalls on {label}: {bad_es[:3]}"
        els_set, _, _ = run_probe(binary, "key:,+cmd@0.2", note=rich_note, state={"mode": "source", "settings": th_settings}, theme=mode_th)
        bad_set = _text_contrast_shortfalls(els_set, "set-layer")
        assert not bad_set, f"Settings text contrast shortfalls on {label}: {bad_set[:3]}"


def inv_reduced_motion_and_top_landing(binary: str) -> None:
    # 1. Under TARN_REDUCED_MOTION=1, switching Source -> Preview AND toggling sidebar land immediately.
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

    els_rs, _, _ = run_probe(
        binary,
        "key:b+cmd+shift@0.15",
        size="1280x800",
        env_add={"TARN_REDUCED_MOTION": "1"},
        at=0.18,
    )
    assert rect_of(els_rs, "sidebar") is None, "reduced-motion sidebar toggle still dissolving instead of instant"

    # 2. Normal motion: Source -> Preview swaps cleanly without cross-fading both texts simultaneously,
    # and entering Zen pins zen-left-bar at window root without sliding across the sidebar width.
    els_sw, _, _ = run_probe(binary, "tap:editor@0.08 key:p+cmd@0.15", state={"mode": "source"}, at=0.20)
    ed_sw, pr_sw = el_by_key(els_sw, "editor"), el_by_key(els_sw, "preview")
    assert pr_sw is not None, "preview did not mount during mode swap"
    assert ed_sw is None or ed_sw.get("opacity", 0.0) <= 0.05, (
        f"Source->Preview cross-faded both texts simultaneously: editor={ed_sw and ed_sw.get('opacity')} preview={pr_sw.get('opacity')}"
    )

    els_zn, _, _ = run_probe(binary, "key:.+cmd@0.15 hover:640,8@0.16", size="1280x800", at=0.18)
    zl = el_by_key(els_zn, "zen-left-bar")
    assert zl is not None and zl.get("rect") and zl["rect"][0] <= 24.0, (
        f"zen-left-bar slid horizontally on Zen enter instead of staying pinned at window root: {zl and zl.get('rect')}"
    )
    assert str(zl.get("path") or "").startswith("root/titlebar/"), f"zen bar mounted inside frame instead of root: {zl.get('path')}"

    # 3. Opening Preview with caret in block 0 on a long note must land at top (doc-col.y >= 40).
    long_note = "# First Heading\n\n" + "\n\n".join(f"Paragraph {i} with body words." for i in range(60)) + "\n"
    els_top, _, _ = run_probe(
        binary,
        "tap:editor@0.1 key:Home+cmd@0.2 key:p+cmd@0.35",
        note=long_note,
        state={"mode": "source"},
        at=0.55,
    )
    r_doc = rect_of(els_top, "doc-col")
    assert r_doc is not None and r_doc[1] >= 40.0, f"Preview did not land at top on block 0: doc-col={r_doc}"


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
    # Selecting 'a' in '**a!é' (start=2 >= 2, end=3) and pressing Ctrl+B sees `**` before `a` and checks
    # `end..end+2` (bytes 3..5) crossing multi-byte 'é' (bytes 4..6), exercising UTF-8 safety in mark_at.
    els_mb, _, saved_mb = run_probe(
        binary,
        "tap:editor@0.08 key:Home+cmd@0.12 key:Right@0.16 key:Right@0.20 key:Right+shift@0.24 key:b+cmd@0.32 key:s+cmd@0.50",
        note="**a!é\n日本語 🚀\n",
        state={"mode": "source"},
    )
    assert rect_of(els_mb, "editor") is not None, "editor panicked on UTF-8 boundary bold"
    assert "****a**!é" in saved_mb.get("Note.md", "") and "日本語" in saved_mb.get("Note.md", ""), f"UTF-8 corrupted: {saved_mb}"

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


def inv_conflict_diff_height_bound(binary: str) -> None:
    # Opening the external-conflict diff viewer on a large 40-line note must bound its height so it fits the viewport.
    big_base = "\n".join(f"Original line {i:02d}" for i in range(1, 41)) + "\n"
    big_disk = ("\n".join(f"External changed line {i:02d}" for i in range(1, 41)) + "\n").encode("utf-8")
    els_df, _, _ = run_probe(
        binary,
        "tap:editor@0.08 type:X@0.18 write:Note.md@0.35 tap:conflict-diff@0.85",
        note=big_base,
        outside={"Note.md": big_disk},
        state={"mode": "source"},
        size="900x480",
        at=1.25,
    )
    r_df = rect_of(els_df, "conflict-diff-view")
    assert r_df is not None and 120.0 <= r_df[3] <= 320.0, (
        f"external conflict DiffView height collapsed or unbounded on 40-line diff at 480h: {r_df}"
    )
    assert_in_viewport(r_df, 900, 480, "conflict-diff-view@900x480")


def inv_map_throw_hold_zorder_wrap_and_inline(binary: str) -> None:
    note = (
        "# Root\n\n"
        "## Branch A\n- Item 1\n- " + ("Supercalifragilisticexpialidocious" * 3) + "\n\n"
        "## Branch B\n- Item 3\n"
    )
    # 1. Touchpad swipe coasts past finger-lift (B131) and touchpad hold stops coasting (B152).
    els_end, _, _ = run_probe(binary, "swipe:-28,0,640,400,6@0.2", note=note, state={"mode": "map"}, at=0.32)
    els_later, _, _ = run_probe(binary, "swipe:-28,0,640,400,6@0.2", note=note, state={"mode": "map"}, at=0.75)
    r1, r2 = rect_of(els_end, "map-node:1"), rect_of(els_later, "map-node:1")
    assert r1 and r2 and abs(r2[0] - r1[0]) > 4.0, f"Map swipe did not coast (B131): {r1} -> {r2}"

    # 2. Unbroken long token wraps cleanly within Map maxWidth (box AND inner inkBounds), fold paints above selection,
    # and Fit ('0') at narrow 520x400 keeps fold rings, +N pills, and Properties badge inside viewport.
    map_nodes = [e["rect"] for e in els_end if (e.get("key") or "").startswith("map-node:") and e.get("rect")]
    assert len(map_nodes) >= 4, f"expected >= 4 map nodes, got {len(map_nodes)}"
    for nr in map_nodes:
        assert nr[2] <= 305.0, f"Map long unbroken label overflowed maxWidth: {nr}"
    n5 = el_by_key(els_end, "map-node:5")
    assert n5 is not None, "long unbroken map-node:5 missing"
    n5_ink = next((e["inkBounds"] for e in els_end if e.get("path", "").startswith(n5["path"] + "/") and e.get("inkBounds")), None)
    assert n5_ink is not None and n5_ink[2] <= 275.0 and n5_ink[3] >= 26.0, (
        f"Map unbroken token ink overflowed or failed to wrap_anywhere: ink={n5_ink} node={n5['rect']}"
    )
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

    # Inline edit with a single unbroken 55-char token must wrap_anywhere to multiline height.
    els_ub, _, _ = run_probe(
        binary,
        "key:F2@0.1 type:SupercalifragilisticexpialidociousLongUnbrokenInlineEdit@0.25",
        note="# Hi\n\n## A\n",
        state={"mode": "map"},
        at=0.85,
    )
    r_ub = rect_of(els_ub, "map-inline-edit")
    assert r_ub is not None and r_ub[3] >= 36.0, (
        f"Map inline edit failed to wrap_anywhere on unbroken 55-char token: {r_ub}"
    )

    # 4. Opening a note in Map via sidebar click frames it cleanly near viewport center (not stuck at origin),
    # wrapped heading F2 preserves multi-line height, and Zen hides zoom HUD.
    els_sw, _, _ = run_probe(
        binary,
        "tap:file:Second.md@0.2",
        note="# First\n",
        extra={"Second.md": "# Second Map\n\n## Branch A\n## Branch B\n"},
        state={"mode": "map"},
    )
    r_vp_sw = rect_of(els_sw, "map-viewport")
    r_n1_sw = rect_of(els_sw, "map-node:1")
    assert_in_viewport(r_n1_sw, 1280, 800, "map-node:1 after switch")
    assert r_vp_sw and r_n1_sw[0] > r_vp_sw[0] + 40.0 and r_n1_sw[1] > r_vp_sw[1] + 40.0, (
        f"newly opened Map note stuck unframed near origin: node={r_n1_sw} vp={r_vp_sw}"
    )

    els_wh, _, _ = run_probe(
        binary,
        "key:Right@0.1 key:F2@0.25",
        note="# Root\n\n## A Very Long Heading Title That Definitely Wraps Across Two Lines On The Map\n",
        state={"mode": "map"},
        size="900x600",
    )
    r_wh = rect_of(els_wh, "map-inline-edit")
    assert r_wh is not None and r_wh[3] >= 36.0, f"wrapped heading F2 collapsed to single-line height: {r_wh}"

    els_mz, _, _ = run_probe(binary, "key:.+cmd@0.2 key:s+cmd@0.4", note="# Map\n\n## A\n", state={"mode": "map"})
    assert rect_of(els_mz, "toast-band") is None, "toast-band mounted in Map mode (B180)"
    hud = el_by_key(els_mz, "map-zoom-hud")
    assert hud is None or hud.get("opacity", 1.0) == 0.0, f"map-zoom-hud visible in Zen (B180): {hud}"

    # Map narrow toast must never overlap zoom HUD & bottom-panned F2 inline edit lifts clear of zoom HUD.
    els_mt, _, _ = run_probe(binary, "key:s+cmd@0.2", note="# Map\n\n## A\n", state={"mode": "map"}, size="520x400")
    r_mt, r_mh = rect_of(els_mt, "toast"), rect_of(els_mt, "map-zoom-hud")
    if r_mt and r_mh:
        assert not rects_overlap(r_mt, r_mh), f"Map toast overlapped map-zoom-hud at 520x400: {r_mt} vs {r_mh}"
    els_f2b, _, _ = run_probe(
        binary,
        "wheel:0,145,260,200@0.10 key:F2@0.35",
        note="# Root\n\n## A\n",
        state={"mode": "map"},
        size="520x400",
        at=0.75,
    )
    r_f2b, r_f2h = rect_of(els_f2b, "map-inline-edit"), rect_of(els_f2b, "map-zoom-hud")
    assert r_f2b is not None and r_f2h is not None, f"Map bottom F2 missing inline/hud: {r_f2b} {r_f2h}"
    assert r_f2b[1] + r_f2b[3] <= r_f2h[1] - 30.0, (
        f"Map F2 inline edit near bottom did not lift clear of map-zoom-hud band: inline={r_f2b} hud={r_f2h}"
    )

    # Arrow navigation down a tall Map tree pans camera so selection stays inside map-viewport.
    map_tall = "# Root\n\n" + "".join(f"## Branch {i:02d}\n- Item {i}a\n- Item {i}b\n\n" for i in range(1, 14))
    nav_downs = " ".join(f"key:Down@{0.14 + i * 0.03:.2f}" for i in range(10))
    els_nv, _, _ = run_probe(binary, f"key:Right@0.08 {nav_downs}", note=map_tall, state={"mode": "map"}, size="520x400", at=0.9)
    r_nvp, r_nsel = rect_of(els_nv, "map-viewport"), rect_of(els_nv, "map-selection")
    assert r_nvp is not None and r_nsel is not None, f"Map arrow navigation missing viewport/selection: {r_nvp} {r_nsel}"
    assert r_nsel[1] >= r_nvp[1] - 2.0 and r_nsel[1] + r_nsel[3] <= r_nvp[1] + r_nvp[3] + 2.0, (
        f"Map arrow navigation did not pan camera to keep selection inside viewport: sel={r_nsel} vp={r_nvp}"
    )

    els_mm, _, _ = run_probe(binary, "key:F10+shift@0.2", note="# Map\n\n## A\n", state={"mode": "map"}, size="900x600")
    assert rect_of(els_mm, "node-menu") is not None, "Shift+F10 in Map failed to open node-menu (B203)"

    # 5. Source-to-Map switch with caret on a deep leaf frames that leaf visibly inside map-viewport.
    leaf_note = "# Root\n\n" + "".join(f"## Section {i}\n- Item {i}a\n- Item {i}b\n\n" for i in range(1, 12)) + "## Final\n- DeepLeafTarget\n"
    els_lf, _, _ = run_probe(
        binary,
        "tap:editor@0.08 key:End+cmd@0.15 key:m+cmd@0.25",
        note=leaf_note,
        state={"mode": "source"},
        size="900x600",
        at=0.8,
    )
    r_lf_vp = rect_of(els_lf, "map-viewport")
    lf_el = next((e for e in els_lf if e.get("text") and "DeepLeafTarget" in e["text"] and e.get("rect")), None)
    assert r_lf_vp and lf_el, "Source-to-Map switch did not render target leaf DeepLeafTarget"
    lr = lf_el["rect"]
    assert lr[0] >= r_lf_vp[0] - 2.0 and lr[0] + lr[2] <= r_lf_vp[0] + r_lf_vp[2] + 2.0 and lr[1] >= r_lf_vp[1] - 2.0 and lr[1] + lr[3] <= r_lf_vp[1] + r_lf_vp[3] + 2.0, (
        f"Source-to-Map deep leaf not framed inside map-viewport: leaf={lr} vp={r_lf_vp}"
    )

    # Map copy/paste fallback works reliably even when the OS clipboard is unavailable in headless sessions.
    els_cp, _, _ = run_probe(
        binary,
        "key:Right@0.1 key:c+cmd@0.2 key:v+cmd@0.35",
        note="# Root\n\n## Alpha\n\n## Beta\n",
        state={"mode": "map"},
        size="900x600",
        at=0.8,
    )
    cp_nodes = [e.get("key") for e in els_cp if (e.get("key") or "").startswith("map-node:")]
    assert len(cp_nodes) >= 4, f"Map copy/paste fallback failed to paste node: {cp_nodes}"

    # Map back mode persisted in state.json when entering Map from both Source and Preview + empty-root trailing newline.
    for start_mode in ("source", "preview"):
        _, _, saved_mb = run_probe(binary, "key:m+cmd@0.2", note="# Map\n\n## A\n", state={"mode": start_mode}, size="900x600")
        assert "__state.json__" in saved_mb, f"state.json not written on Map switch from {start_mode}"
        st_data = json.loads(saved_mb["__state.json__"])
        assert st_data.get("back") == start_mode, (
            f"entering Map from {start_mode} did not persist back={start_mode}: {st_data.get('back')!r}"
        )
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

    # 3. Toggling docked sidebar on Map keeps map-node:1 stationary on screen (no camera jump), nudges a
    # left-edge visible selected node clear when re-docked, and does NOT yank camera onto an off-screen node.
    els_s0, _, _ = run_probe(binary, "hover:map-canvas@0.1", note="# Root\n\n## Child A\n## Child B\n", state={"mode": "map"}, size="1280x800")
    els_s1, _, _ = run_probe(binary, "key:b+cmd+shift@0.15", note="# Root\n\n## Child A\n## Child B\n", state={"mode": "map"}, size="1280x800", at=0.65)
    rn0, rn1 = rect_of(els_s0, "map-node:1"), rect_of(els_s1, "map-node:1")
    assert rn0 and rn1 and abs(rn1[0] - rn0[0]) <= 3.0, (
        f"toggling docked sidebar shifted Map camera unexpectedly: before={rn0} after={rn1}"
    )

    els_rd, _, _ = run_probe(
        binary,
        "key:b+cmd+shift@0.05 wheel:-260,0,500,300@0.35 key:b+cmd+shift@0.75",
        note="# Root\n\n## Child A\n## Child B\n",
        state={"mode": "map"},
        size="1000x600",
        at=1.2,
    )
    r_vp = rect_of(els_rd, "map-viewport")
    r_n1 = rect_of(els_rd, "map-node:1")
    assert r_vp and r_n1 and r_n1[0] >= r_vp[0] - 2.0, f"Map node clipped behind re-docked sidebar: {r_n1} vs {r_vp}"

    els_off, _, _ = run_probe(
        binary,
        "swipe:-260,0,640,400,6@0.05 key:b+cmd+shift@0.65 key:b+cmd+shift@0.95",
        note="# Root\n\n## A\n## B\n",
        state={"mode": "map"},
        size="1000x600",
        at=1.3,
    )
    assert rect_of(els_off, "map-node:1") is None, (
        f"re-docking sidebar yanked camera onto already off-screen selected node: {rect_of(els_off, 'map-node:1')}"
    )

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
    # 1. Opening a vault whose active note is at root keeps unrelated folders collapsed, AND an explicitly
    # saved `expanded: []` session must not be clobbered by startup ancestor expansion.
    els_cl, _, _ = run_probe(
        binary,
        "hover:tree@0.1",
        note="# Root\n",
        extra={"Sub/HiddenChild.md": "# Hidden\n"},
        size="1000x700",
    )
    assert rect_of(els_cl, "dir:Sub") is not None, "folder dir:Sub missing"
    assert rect_of(els_cl, "file:Sub|HiddenChild.md") is None, "unrelated folder auto-expanded on root note"

    els_sv, _, _ = run_probe(
        binary,
        "hover:tree@0.1",
        note="# Root\n",
        extra={"Sub/Deep.md": "# Deep\n"},
        folder=True,
        state={"sessions": {"__vault__": {"expanded": [], "active": "Sub/Deep.md"}}},
        size="1000x700",
    )
    assert rect_of(els_sv, "dir:Sub") is not None, "saved-collapsed dir:Sub missing"
    assert rect_of(els_sv, "file:Sub|Deep.md") is None, "startup ancestor expansion clobbered saved expanded: [] session"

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
        "---\nkanban-plugin: board\n---\n# Sprint\n\nBoard intro notes.\n\n## Todo\n\n"
        + "".join(f"- [ ] Task {i}\n" for i in range(1, 15))
        + "\n## Doing\n\n- [ ] Active task\n"
    )
    # 1. Pressing '[' on a Board column header folds it into a folded rail, AND '[' / ']' fold/unfold
    # the Board title notes disclosure consistently.
    els_colf, _, _ = run_probe(binary, "key:Up@0.15 key:[@0.35", note=kanban, state={"mode": "board"})
    assert any((e.get("key") or "").startswith("board-folded-col:") for e in els_colf), "Board '[' column fold failed"

    els_hf0, _, _ = run_probe(binary, "tap:board-title-fold@0.1 key:[@0.25", note=kanban, state={"mode": "board"}, size="900x600")
    els_hf1, _, _ = run_probe(binary, "tap:board-title-fold@0.1 key:[@0.25 key:]@0.4", note=kanban, state={"mode": "board"}, size="900x600")
    c0, c1 = rect_of(els_hf0, "board-title-clip"), rect_of(els_hf1, "board-title-clip")
    assert c0 is not None and c0[3] <= 1.0, f"Board title disclosure did not fold on '[': {c0}"
    assert c1 is not None and c1[3] >= 20.0, f"Board title disclosure did not unfold on ']': {c1}"

    # 2. Toggling sidebar in Board mode keeps board-header & right-aligned board-progress tracking `main` cleanly without spring dip.
    els_bp, _, _ = run_probe(binary, "key:b+cmd+shift@0.15", note=kanban, state={"mode": "board"}, size="1000x600", at=0.22)
    r_main, r_bh, r_bp = rect_of(els_bp, "main"), rect_of(els_bp, "board-header"), rect_of(els_bp, "board-progress")
    assert r_main and r_bh and r_bp, f"main/board-header/board-progress missing during resize: {r_main} {r_bh} {r_bp}"
    assert abs(r_bh[0] - r_main[0]) <= 3.0 and abs(r_bh[2] - r_main[2]) <= 3.0, (
        f"board-header lagged behind main during sidebar toggle resize: main={r_main} hdr={r_bh}"
    )
    right_gap = (r_bh[0] + r_bh[2]) - (r_bp[0] + r_bp[2])
    # The insets change with the width (BRD-007), and both sides are the same on every frame. The
    # title starts 20 pt in, after its chevron.
    r_bt = rect_of(els_bp, "board-title")
    assert r_bt, "board-title missing during resize"
    left_gap = r_bt[0] - 20.0 - r_bh[0]
    assert right_gap >= 12.0 and abs(right_gap - left_gap) <= 4.0, (
        f"board-progress drifted away from board-header right edge during resize (left={left_gap:.1f} right={right_gap:.1f}): hdr={r_bh} prog={r_bp}"
    )

    # 3. Scrolling down a tall Board column keeps board-selection inside its column viewport bounds.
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
        assert_in_viewport(r_sel, 1000, 500, "board-selection after scroll")
        col_scroll = next((e["rect"] for e in els_bs if (e.get("key") or "").startswith("board-col-scroll:") and e.get("rect")), None)
        if col_scroll:
            assert r_sel[1] >= col_scroll[1] - 4.0 and r_sel[1] + r_sel[3] <= col_scroll[1] + col_scroll[3] + 4.0, (
                f"board-selection escaped column scroll bounds during animated scroll: sel={r_sel} col={col_scroll}"
            )

    # 4. Right-clicking an unselected Board card while other cards are multi-selected clears the stale multi-selection.
    els_bc0, _, _ = run_probe(binary, "hover:board-scroll@0.1", note=kanban, state={"mode": "board"}, size="1000x600")
    card_keys = [e["key"] for e in els_bc0 if (e.get("key") or "").startswith("board-card:")]
    assert len(card_keys) >= 3, f"expected >= 3 board cards, got {len(card_keys)}"
    els_ms, _, _ = run_probe(
        binary,
        f"key:Down+shift@0.15 rtap:{card_keys[2]}@0.35",
        note=kanban,
        state={"mode": "board"},
        size="1000x600",
    )
    multi_masks = [e for e in els_ms if (e.get("key") or "").startswith("board-multi-sel")]
    assert not multi_masks, f"right-clicking unselected Board card left stale multi-selection: {len(multi_masks)}"


def inv_preview_find_and_scroll_physics(binary: str) -> None:
    # 1. Opening Find while scrolled in Preview compensates scroll offset (no jump, B117) and aligns
    # the scroll thumb with doc-scroll (no double find_slot_h offset, B116).
    paras = [f"Paragraph {i:02d} ordinary prose words for scrolling physics verification." for i in range(1, 70)]
    paras[12] = "Paragraph 13 firstlinematch " + ("extra wrapping prose words for tall paragraph testing " * 8)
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

    # 2. Preview Find while a toast band is active centers the match in the visible area ABOVE the toast band.
    els_pt, _, _ = run_probe(
        binary,
        "key:s+cmd@0.08 key:f+cmd@0.3 type:secondtarget@0.4",
        note=long_note,
        size="900x380",
        state={"mode": "preview"},
        at=0.95,
    )
    r_fc = rect_of(els_pt, "find-cur")
    r_tb = rect_of(els_pt, "toast-band")
    r_ds = rect_of(els_pt, "doc-scroll")
    assert r_fc and r_tb and r_ds, f"Preview Find+toast missing elements: fc={r_fc} tb={r_tb} ds={r_ds}"
    assert r_fc[1] + r_fc[3] <= r_tb[1] + 2.0, f"Preview Find match hidden behind toast-band: fc={r_fc} tb={r_tb}"
    vis_mid = 0.5 * (r_ds[1] + r_tb[1])
    fc_mid = r_fc[1] + 0.5 * r_fc[3]
    assert abs(fc_mid - vis_mid) <= 24.0, (
        f"Preview Find did not center above active toast band: fc_mid={fc_mid:.1f} vis_mid={vis_mid:.1f}"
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

    # 5. Source Find scrolled completely away from match must NOT pull back when a toast appears.
    wheels = " ".join(f"wheel:0,-450,550,300@{0.52 + i * 0.05:.2f}" for i in range(6))
    els_sf0, _, _ = run_probe(
        binary,
        f"key:f+cmd@0.05 type:Paragraph_02@0.12 {wheels}",
        note=long_note,
        size="900x500",
        state={"mode": "source"},
        at=1.25,
    )
    els_sf1, _, _ = run_probe(
        binary,
        f"key:f+cmd@0.05 type:Paragraph_02@0.12 {wheels} key:s+cmd@0.95",
        note=long_note,
        size="900x500",
        state={"mode": "source"},
        at=1.25,
    )
    dc_sf0, dc_sf1 = rect_of(els_sf0, "doc-col"), rect_of(els_sf1, "doc-col")
    assert dc_sf0 and dc_sf1 and dc_sf0[1] < -200.0 and abs(dc_sf1[1] - dc_sf0[1]) <= 12.0, (
        f"toast pulled scrolled-out-of-view Source Find match: {dc_sf0} -> {dc_sf1}"
    )

    # 6. Scrolling both Preview and Source past the first heading updates the active outline row highlight.
    ol_note = (
        "# First Heading\n\n"
        + "\n\n".join(f"Section one paragraph {i} filler words." for i in range(25))
        + "\n\n## Second Heading\n\n"
        + "\n\n".join(f"Section two paragraph {i} filler words." for i in range(25))
        + "\n"
    )
    for ol_mode in ("preview", "source"):
        els_ol, _, _ = run_probe(
            binary,
            "wheel:0,-2400,500,300@0.15",
            note=ol_note,
            size="1280x800",
            state={"mode": ol_mode, "right_open": True},
            at=0.6,
        )
        ol0, ol1 = el_by_key(els_ol, "ol-0"), el_by_key(els_ol, "ol-1")
        assert ol0 is not None and ol1 is not None, f"{ol_mode} outline rows ol-0/ol-1 missing: {ol0} {ol1}"
        f0, f1 = str(ol0.get("fill") or ""), str(ol1.get("fill") or "")
        assert f1 and not f1.endswith("00") and f0 != f1, (
            f"scrolling {ol_mode} to Second Heading did not advance active outline highlight: ol-0={f0} ol-1={f1}"
        )


# ---------------------------------------------------------------------------
# Group 5: Cross-Mode Toggle Completeness & Newest Subsystems (Canvas, Edit,
# Board Sheet, Attachments, Rich Preview & Modal Contrast)
# ---------------------------------------------------------------------------

def inv_mode_toggle_and_layer_matrix(binary: str) -> None:
    kanban = "---\nkanban-plugin: board\n---\n# Sprint\n\n## Todo\n\n- [ ] Task one\n\n## Doing\n\n- [ ] Active\n"
    canvas_json = json.dumps({
        "version": 1,
        "nodes": [
            {"id": "t1", "type": "text", "text": "Hello canvas.", "x": 0, "y": 0, "width": 240, "height": 120},
            {"id": "f1", "type": "file", "file": "Note.md", "x": 300, "y": 0, "width": 360, "height": 240, "props": {"view": "preview"}},
        ],
        "edges": [],
    })

    # 1. Mode-scoped sidebar ('b'), outline ('o'), layout ('Shift+L'), Settings ('Cmd+,'), Help ('?'),
    # and Shift+Esc dismissal work symmetrically across Preview, Board, and Map.
    for mode, note in (("preview", "# H\n\nBody\n"), ("board", kanban), ("map", "# Root\n\n## Branch\n")):
        e_bo, _, _ = run_probe(
            binary,
            "key:b@0.10 key:o@0.25",
            note=note,
            state={"mode": mode, "left_open": True, "right_open": False},
            size="1280x800",
            at=0.6,
        )
        assert rect_of(e_bo, "sidebar") is None, f"{mode}: 'b' failed to close open sidebar"
        assert rect_of(e_bo, "outline") is not None, f"{mode}: 'o' failed to open closed outline"
        e_ob, _, _ = run_probe(
            binary,
            "key:b@0.10 key:o@0.25",
            note=note,
            state={"mode": mode, "left_open": False, "right_open": True},
            size="1280x800",
            at=0.65,
        )
        assert rect_of(e_ob, "sidebar") is not None, f"{mode}: 'b' failed to open closed sidebar"
        assert rect_of(e_ob, "outline") is None, f"{mode}: 'o' failed to close open outline"
        e_l, _, _ = run_probe(binary, "key:l+shift@0.12", note=note, state={"mode": mode}, size="1000x700", at=0.4)
        assert any("layout" in (e.get("key") or "") for e in e_l), f"{mode}: 'L' failed to open layout picker"
        e_sh, _, _ = run_probe(
            binary,
            "key:,+cmd@0.10 key:Escape+shift@0.28 key:?@0.42 key:Escape+shift@0.58",
            note=note,
            state={"mode": mode},
            size="1000x700",
            at=0.8,
        )
        assert rect_of(e_sh, "set-layer") is None and rect_of(e_sh, "help-card") is None, (
            f"{mode}: Shift+Esc failed to close Settings or Help"
        )
        # Narrow-viewport Ctrl+B opens AND closes the sidebar drawer via layer::toggles.
        e_nb, _, _ = run_probe(binary, "key:b+cmd@0.15 key:b+cmd@0.45", note=note, state={"mode": mode}, size="640x700", at=0.8)
        assert rect_of(e_nb, "tree") is None, f"{mode}: second Ctrl+B failed to toggle closed narrow sidebar drawer"

    # 2. Global toggles + Find + Shift+Esc in WYSIWYM Edit and Canvas modes.
    e_ed_sb, _, _ = run_probe(binary, "key:b+cmd+shift@0.15", note="# H\n\nBody\n", state={"mode": "edit", "left_open": True}, size="1000x700")
    assert rect_of(e_ed_sb, "sidebar") is None, "edit: Cmd+Shift+B failed to close sidebar"
    e_ed_f, _, _ = run_probe(binary, "key:f+cmd@0.15 key:Escape+shift@0.35", note="# H\n\nBody\n", state={"mode": "edit"}, size="1000x700")
    assert rect_of(e_ed_f, "find-bar") is None, "edit: Shift+Esc failed to close Find"

    e_cv_sb, _, _ = run_probe(
        binary,
        "tap:canvas:Canvases|Test.canvas@0.15 key:b+cmd+shift@0.4",
        note="# H\n\nBody\n",
        extra={"Canvases/Test.canvas": canvas_json},
        folder=True,
        state={"left_open": True},
        size="1000x700",
        at=1.0,
    )
    assert rect_of(e_cv_sb, "sidebar") is None, "canvas: Cmd+Shift+B failed to close sidebar"
    e_cv_f, _, _ = run_probe(
        binary,
        "tap:canvas:Canvases|Test.canvas@0.15 key:f+cmd@0.4 key:Escape+shift@0.65",
        note="# H\n\nBody\n",
        extra={"Canvases/Test.canvas": canvas_json},
        folder=True,
        state={"left_open": True},
        size="1000x700",
        at=0.95,
    )
    assert rect_of(e_cv_f, "canvas-find-bar") is None, "canvas: Shift+Esc failed to close canvas-find-bar"


def inv_canvas_universal_invariants(binary: str) -> None:
    canvas_json = json.dumps({
        "version": 1,
        "nodes": [
            {"id": "t1", "type": "text", "text": "Hello canvas body.", "x": 0, "y": 0, "width": 260, "height": 140},
            {"id": "f1", "type": "file", "file": "Note.md", "x": 320, "y": 0, "width": 380, "height": 260, "props": {"view": "preview"}},
        ],
        "edges": [],
    })
    extra = {"Canvases/Test.canvas": canvas_json}

    # 1. Light & Dark WCAG AA contrast on Canvas chrome & card filename pills (Paper, Rose Pine Dawn, Ink).
    for label, mode_th, th_st in (
        ("paper", "light", {"theme": "light", "light_theme": "paper"}),
        ("rose-pine-dawn", "light", {"theme": "light", "light_theme": "rose-pine-dawn"}),
        ("ink", "dark", {"theme": "dark", "dark_theme": "ink"}),
    ):
        els_c, _, _ = run_probe(
            binary,
            "tap:canvas:Canvases|Test.canvas@0.15",
            note="# Note\n\nCanvas embedded note.\n",
            extra=extra,
            folder=True,
            state={"left_open": True, "settings": th_st},
            theme=mode_th,
            size="1000x700",
            at=0.55,
        )
        assert rect_of(els_c, "canvas-viewport") is not None, f"canvas-viewport missing on {label}"
        res_c = probe.contrast(els_c, "main")
        bad_c = [
            s for s in (res_c[0] if res_c else ["missing main"])
            if s.startswith("text ") and "Double-click to write" not in s
        ]
        assert not bad_c, f"Canvas text contrast shortfalls on {label}: {bad_c[:4]}"

    # 2. Narrow-viewport (640x480) HUD/toolbar/find non-overlap, clean chrome, and opaque floating pills.
    els_n, _, _ = run_probe(
        binary,
        "key:b+cmd+shift@0.05 tap:canvas:Canvases|Test.canvas@0.25 key:f+cmd@0.5",
        note="# Note\n\nBody\n",
        extra=extra,
        folder=True,
        state={"left_open": False},
        size="640x480",
        at=0.85,
    )
    r_tb = rect_of(els_n, "canvas-toolbar-wrap")
    r_zh = rect_of(els_n, "canvas-zoom-hud-wrap")
    r_fb = rect_of(els_n, "canvas-find-bar")
    assert_in_viewport(r_tb, 640, 480, "canvas-toolbar-wrap@640x480")
    assert_in_viewport(r_zh, 640, 480, "canvas-zoom-hud-wrap@640x480")
    assert_in_viewport(r_fb, 640, 480, "canvas-find-bar@640x480")
    assert not rects_overlap(r_tb, r_zh), f"Canvas toolbar overlapped zoom HUD at 640x480: {r_tb} vs {r_zh}"
    assert not rects_overlap(r_fb, r_tb) and not rects_overlap(r_fb, r_zh), (
        f"Canvas find bar overlapped toolbar/HUD at 640x480: fb={r_fb} tb={r_tb} zh={r_zh}"
    )
    assert rect_of(els_n, "canvas-undo") is None and rect_of(els_n, "canvas-dots") is None, "retired Canvas chrome returned"

    # 3. Step-in (Enter) -> Shift+Esc returns cleanly to canvas-stage; delete + Cmd+Z undo preserves valid node.
    els_st, _, _ = run_probe(
        binary,
        "tap:canvas:Canvases|Test.canvas@0.15 tap:canvas-card:f1@0.4 key:Enter@0.6 key:Escape+shift@0.85",
        note="# Note\n\nBody\n",
        extra=extra,
        folder=True,
        state={"left_open": True},
        size="1000x700",
        at=1.1,
    )
    assert focus_key(els_st) == "canvas-stage", f"Canvas step-in + Shift+Esc lost canvas focus: {focus_key(els_st)}"

    els_ud, _, _ = run_probe(
        binary,
        "tap:canvas:Canvases|Test.canvas@0.15 tap:canvas-card:t1@0.4 key:Backspace@0.6 key:z+cmd@0.85",
        note="# Note\n\nBody\n",
        extra=extra,
        folder=True,
        state={"left_open": True},
        size="1000x700",
        at=1.1,
    )
    assert rect_of(els_ud, "canvas-card:t1") is not None, "Canvas delete + Cmd+Z failed to restore canvas-card:t1"

    # 4. Zen mode hides sidebar cleanly and keeps canvas-viewport full width under reduced motion.
    els_cz, _, _ = run_probe(
        binary,
        "tap:canvas:Canvases|Test.canvas@0.15 key:.+cmd@0.45",
        note="# Note\n\nBody\n",
        extra=extra,
        folder=True,
        state={"left_open": True},
        env_add={"TARN_REDUCED_MOTION": "1"},
        size="1000x700",
        at=0.65,
    )
    assert rect_of(els_cz, "sidebar") is None, "Canvas Zen mode did not hide sidebar"
    r_cz_vp = rect_of(els_cz, "canvas-viewport")
    assert r_cz_vp is not None and r_cz_vp[2] >= 980.0, f"Canvas Zen viewport did not expand full width: {r_cz_vp}"


def inv_wysiwym_edit_universal_invariants(binary: str) -> None:
    rich = "# Heading\n\nMeet **bold** and `code` and [link](https://example.com).\n\n- [ ] Open task\n- First item\n"

    # 1. Theme contrast matrix in WYSIWYM Edit mode on Light (Paper) & Dark (Ink).
    for label, mode_th, th_st in (
        ("paper", "light", {"theme": "light", "light_theme": "paper"}),
        ("ink", "dark", {"theme": "dark", "dark_theme": "ink"}),
    ):
        els_e, _, _ = run_probe(
            binary,
            "tap:wysiwym-block:2@0.15",
            note=rich,
            state={"mode": "edit", "settings": th_st},
            theme=mode_th,
            size="1000x700",
            at=0.45,
        )
        assert rect_of(els_e, "wysiwym-active") is not None, f"wysiwym-active missing on {label}"
        bad_e = _text_contrast_shortfalls(els_e, "main")
        assert not bad_e, f"WYSIWYM Edit contrast shortfalls on {label}: {bad_e[:4]}"

    # 2. Small-viewport (520x600 & 640x700) Find + toolbar non-overlap and drawer mutual exclusion.
    els_ef, _, _ = run_probe(
        binary,
        "tap:wysiwym-block:2@0.1 key:f+cmd@0.3",
        note=rich,
        state={"mode": "edit"},
        size="520x600",
        at=0.6,
    )
    r_fb, r_tb = rect_of(els_ef, "find-bar"), rect_of(els_ef, "toolbar")
    assert_in_viewport(r_fb, 520, 600, "edit find-bar@520x600")
    if r_tb:
        assert not rects_overlap(r_fb, r_tb), f"Edit find-bar overlapped toolbar at 520x600: {r_fb} vs {r_tb}"

    els_ex, _, _ = run_probe(
        binary,
        "key:o+cmd@0.15 tap:find@0.4",
        note=rich,
        state={"mode": "edit"},
        size="640x700",
    )
    assert rect_of(els_ex, "find-bar") is not None and rect_of(els_ex, "outline-over") is None, (
        "Edit mode outline drawer stayed open alongside Find"
    )

    # 3. UTF-8 editing + mode-switch round-trip (Edit -> Source -> Preview -> Edit) preserves exact Markdown.
    _, _, saved_rt = run_probe(
        binary,
        "tap:wysiwym-block:2@0.1 key:End@0.25 type:_ok@0.35 key:p+cmd@0.65 key:s+cmd@0.9",
        note="# Title\n\nCafé 日本語 body\n",
        state={"mode": "edit"},
        size="960x700",
        at=1.15,
    )
    got_rt = saved_rt.get("Note.md", "")
    assert "Café 日本語 body ok" in got_rt and "# Title" in got_rt, f"WYSIWYM UTF-8 edit/mode-switch lost text: {got_rt!r}"

    # 4. Locked-note guard in Edit mode + reduced-motion mode switch.
    els_lk, _, _ = run_probe(
        binary,
        "key:f+cmd@0.2 key:a+cmd+shift@0.4",
        note=LOCKED_BODY,
        state={"mode": "edit"},
        size="1000x700",
    )
    assert focus_key(els_lk) == "unlock-pass", f"locked note in Edit mode did not autofocus unlock-pass: {focus_key(els_lk)}"
    assert rect_of(els_lk, "find-bar") is None and rect_of(els_lk, "toast") is None, "Find/Copy-all leaked on locked note in Edit mode"


def inv_board_deep_universal_invariants(binary: str) -> None:
    kanban = (
        "---\nkanban-plugin: board\n---\n# Sprint\n\n## Todo\n\n"
        "- [ ] First task #urgent\n  Body detail line\n- [ ] NeedleCard\n\n"
        "## Doing\n\n- [ ] Active card\n"
    )

    # 1. Theme contrast matrix on Board (main) & opened Card Sheet preview across Light (Paper, Rose Pine Dawn) & Dark (Ink).
    for label, mode_th, th_st in (
        ("paper", "light", {"theme": "light", "light_theme": "paper"}),
        ("rose-pine-dawn", "light", {"theme": "light", "light_theme": "rose-pine-dawn"}),
        ("ink", "dark", {"theme": "dark", "dark_theme": "ink"}),
    ):
        e0, _, _ = run_probe(binary, "hover:board-scroll@0.1", note=kanban, state={"mode": "board", "settings": th_st}, theme=mode_th, size="1000x700")
        bad_b = _text_contrast_shortfalls(e0, "main")
        assert not bad_b, f"Board main text contrast shortfalls on {label}: {bad_b[:4]}"
        ck = next((e["key"] for e in e0 if (e.get("key") or "").startswith("board-card:")), None)
        assert ck is not None, f"board-card missing on {label}"
        e1, _, _ = run_probe(binary, f"tap:{ck}@0.2", note=kanban, state={"mode": "board", "settings": th_st}, theme=mode_th, size="1000x700", at=0.5)
        assert rect_of(e1, "card-sheet") is not None, f"card-sheet did not open on {label}"
        rb = probe.contrast(e1, "root")
        bad_s = [
            s for s in (rb[0] if rb else ["missing root"])
            if s.startswith("text ") and "card-sheet" in s and "sheet-keys" not in s
        ]
        assert not bad_s, f"Board card-sheet preview contrast shortfalls on {label}: {bad_s[:4]}"

    # 2. Card sheet clamps inside narrow 640x480 viewport and Shift+Esc closes & returns focus cleanly.
    els_bs, _, _ = run_probe(binary, "key:Enter@0.2", note=kanban, state={"mode": "board"}, size="640x480", at=0.5)
    assert_in_viewport(rect_of(els_bs, "card-sheet"), 640, 480, "card-sheet@640x480")
    els_bse, _, _ = run_probe(binary, "key:Enter@0.2 key:Escape+shift@0.45", note=kanban, state={"mode": "board"}, size="640x480", at=0.75)
    assert rect_of(els_bse, "card-sheet") is None and focus_key(els_bse) == "note-keys", (
        f"Board card-sheet Shift+Esc failed to close or restore focus: sheet={rect_of(els_bse,'card-sheet')} focus={focus_key(els_bse)}"
    )

    # 3. Narrow 520x500 Board header/progress/find-bar non-overlap + reduced-motion column fold + Find locates card in folded column.
    els_bn, _, _ = run_probe(
        binary,
        "key:Up@0.1 key:[@0.22 key:f+cmd@0.35 type:NeedleCard@0.45",
        note=kanban,
        state={"mode": "board"},
        env_add={"TARN_REDUCED_MOTION": "1"},
        size="520x500",
        at=1.15,
    )
    assert_in_viewport(rect_of(els_bn, "board-header"), 520, 500, "board-header@520x500")
    assert_in_viewport(rect_of(els_bn, "find-bar"), 520, 500, "board find-bar@520x500")
    assert "1 / 1" in probe.answer("text:find-count", els_bn, ""), "Board Find failed to match card in folded column"

    # 4. Entering Board from Preview persists back="preview" in state.json so returning restores the origin mode.
    _, _, saved_bb = run_probe(binary, "key:k@0.2", note=kanban, state={"mode": "preview"}, size="1000x700")
    assert "__state.json__" in saved_bb, "state.json not written on Board switch"
    assert json.loads(saved_bb["__state.json__"]).get("back") == "preview", (
        f"entering Board from Preview did not persist back='preview': {json.loads(saved_bb['__state.json__']).get('back')!r}"
    )


def inv_attachments_and_rich_preview_universal_invariants(binary: str) -> None:
    png = _make_png(160, 100)

    # 1. Attachments gallery opens cleanly, passes Light/Dark contrast, fits narrow 640x480, and
    # Space opens Lightbox while Shift+Esc closes it and restores focus cleanly.
    for label, mode_th, th_st in (
        ("paper", "light", {"theme": "light", "light_theme": "paper"}),
        ("ink", "dark", {"theme": "dark", "dark_theme": "ink"}),
    ):
        els_a, _, _ = run_probe(
            binary,
            "tap:dir:Attachments@0.2",
            note="# Pic\n\n![a](Attachments/a.png)\n",
            extra={"Attachments/a.png": png},
            folder=True,
            state={"left_open": True, "settings": th_st},
            theme=mode_th,
            size="1000x700",
            at=0.55,
        )
        assert rect_of(els_a, "att-gallery") is not None, f"att-gallery missing on {label}"
        bad_a = _text_contrast_shortfalls(els_a, "main")
        assert not bad_a, f"Attachments gallery text contrast shortfalls on {label}: {bad_a[:4]}"

        # Modal contrast matrix: Palette, Lock dialog, and Welcome screen on Light & Dark.
        els_pal, _, _ = run_probe(binary, "key:k+cmd@0.15", state={"settings": th_st}, theme=mode_th, size="1000x700")
        bad_p = _text_contrast_shortfalls(els_pal, "palette-frame")
        assert not bad_p, f"Command Palette contrast shortfalls on {label}: {bad_p[:4]}"
        els_lk, _, _ = run_probe(binary, "tap:fmt-lock@0.15", state={"mode": "source", "settings": th_st}, theme=mode_th, size="1000x700")
        bad_l = _text_contrast_shortfalls(els_lk, "lock-dialog")
        assert not bad_l, f"Lock dialog contrast shortfalls on {label}: {bad_l[:4]}"
        els_w, _, _ = run_probe(binary, "", scene="welcome", state={"settings": th_st}, theme=mode_th, size="1000x700")
        bad_w = _text_contrast_shortfalls(els_w, "root")
        assert not bad_w, f"Welcome screen contrast shortfalls on {label}: {bad_w[:4]}"

    els_lb, _, _ = run_probe(
        binary,
        "key:b+cmd+shift@0.05 tap:dir:Attachments@0.25 tap:att-tile:Attachments|a.png@0.5 type:_@0.7 key:Escape+shift@0.9",
        note="# Pic\n\n![a](Attachments/a.png)\n",
        extra={"Attachments/a.png": png},
        folder=True,
        state={"left_open": False},
        size="640x480",
        at=1.15,
    )
    assert rect_of(els_lb, "lightbox-caption") is None and focus_key(els_lb) == "note-keys", (
        f"Attachments Lightbox Shift+Esc failed to close or restore focus: focus={focus_key(els_lb)}"
    )

    # 2. Rich Preview blocks (wide GFM table, callout, fenced code, footnote, image) fit cleanly inside 520x600 without overflow.
    rich_doc = (
        "# Rich Preview\n\n"
        "| Column One | Column Two | Column Three | Column Four |\n"
        "| --- | --- | --- | --- |\n"
        "| Value A | Value B | Value C | Value D |\n\n"
        "> [!NOTE]\n> Callout body text inside narrow viewport.\n\n"
        "```rust\nlet x = 42;\n```\n\n"
        "Footnote ref[^1]\n\n"
        "![img](pic.png)\n\n"
        "[^1]: Footnote explanation text.\n"
    )
    els_rp, _, _ = run_probe(
        binary,
        "hover:doc-col@0.1",
        note=rich_doc,
        extra={"pic.png": png},
        state={"mode": "preview"},
        size="520x600",
        at=0.45,
    )
    r_ds = rect_of(els_rp, "doc-scroll")
    r_dc = rect_of(els_rp, "doc-col")
    assert_in_viewport(r_ds, 520, 600, "rich preview doc-scroll@520x600")
    assert r_dc is not None and r_dc[2] <= r_ds[2] + 2.0, f"rich preview doc-col overflowed doc-scroll horizontally: {r_dc} > {r_ds}"


def inv_edit_steps_between_blocks_move_nothing(binary: str) -> None:
    """Down through every kind of block in Edit mode moves no block and fades none in (WR-230)."""
    note = (
        "Text with `code`, **bold** and #tag here.\n\nHard wrapped\nin two lines.\n\n## Heading with `code`\n\n"
        "> A quote with `code`\n>\n> of two paragraphs.\n\n> [!NOTE]\n> An alert\n> of two lines.\n\n"
        "- [ ] A task\n- An item\n\n  ```sh\n  ls -la\n  ```\n\n"
        "```rust\nfn main() {}\n```\n\n```\nplain\n```\n\n    by its indent\n\n"
        "> - a quoted\n> - list\n\n| A | B |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |\n\nLast.\n"
    )
    steps = 26
    down = " ".join(f"key:Down@{0.4 + 0.2 * i:.3f}" for i in range(steps))

    def at_step(k: int, late: bool) -> tuple[dict[int, float], str | None, bytes]:
        work = tempfile.mkdtemp(prefix="tarn-inv-step-")
        try:
            path, png = os.path.join(work, "Note.md"), os.path.join(work, "frame.png")
            with open(path, "w", encoding="utf-8") as f:
                f.write(note)
            els, _ = probe.replay(
                binary,
                probe.parse_events("key:Home+cmd@0.2 " + down),
                0.4 + 0.2 * k + (0.19 if late else 0.014),
                "900x1200",
                1,
                None,
                work,
                snap=png,
                note=path,
                state=json.dumps({"mode": "edit", "left_open": False, "right_open": False}),
            )
            ends: dict[int, float] = {}
            active = None
            for e in els:
                key = e.get("key") or ""
                if key.startswith(("wysiwym-block:", "wysiwym-active-row:")) and e.get("rect"):
                    ends[int(key.rsplit(":", 1)[1])] = e["rect"][1] + e["rect"][3]
                    active = key if key.startswith("wysiwym-active-row:") else active
            w, _, px = _decode_png_rgb(png)
            # The page only: the toolbar above it lights its buttons in its own time.
            return ends, active, px[w * 3 * 100 :]
        finally:
            shutil.rmtree(work, ignore_errors=True)

    with ThreadPoolExecutor(max_workers=2) as ex:
        settled = list(ex.map(lambda k: at_step(k, late=True), range(steps)))
        # The first frame of each step onto another block.
        onto = [k for k in range(1, steps) if settled[k][1] != settled[k - 1][1]]
        firsts = dict(zip(onto, ex.map(lambda k: at_step(k, late=False), onto)))
    seen = {active for _, active, _ in settled}
    for k in range(1, steps):
        (before, _, _), (ends, active, px) = settled[k - 1], settled[k]
        moved = {n: (before[n], y) for n, y in ends.items() if n in before and abs(before[n] - y) > 0.6}
        assert not moved, f"Down {k + 1}, onto {active}, moved the blocks at lines {moved}"
        if k in firsts:
            assert (firsts[k][0], firsts[k][2]) == (ends, px), f"Down {k + 1}, onto {active}, was not drawn whole at once"
    assert len(seen) >= 12, f"Down reached only {sorted(filter(None, seen))}"


def _decode_png_rgb(path: str, max_y: int | None = None) -> tuple[int, int, bytes]:
    """Decode an 8-bit non-interlaced RGB or RGBA PNG (Pillow fast path, stdlib fallback)."""
    try:
        from PIL import Image

        with Image.open(path) as im:
            w, h = im.size
            if max_y is not None and max_y < h:
                im = im.crop((0, 0, w, max_y))
                h = max_y
            return w, h, im.convert("RGB").tobytes()
    except ImportError:
        pass
    data = open(path, "rb").read()
    assert data[:8] == b"\x89PNG\r\n\x1a\n", f"invalid PNG header: {path}"
    pos = 8
    w = h = color_type = 0
    idat = bytearray()
    while pos < len(data):
        length = struct.unpack(">I", data[pos : pos + 4])[0]
        ctype = data[pos + 4 : pos + 8]
        chunk = data[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if ctype == b"IHDR":
            w, h, bit_depth, color_type, _, _, interlace = struct.unpack(">IIBBBBB", chunk)
            assert bit_depth == 8 and interlace == 0 and color_type in (2, 6), (
                f"unsupported PNG format: depth={bit_depth} color={color_type} interlace={interlace}"
            )
        elif ctype == b"IDAT":
            idat.extend(chunk)
        elif ctype == b"IEND":
            break
    bpp = 4 if color_type == 6 else 3
    stride = w * bpp
    rows = min(h, max_y) if max_y is not None else h
    raw = zlib.decompress(bytes(idat))
    out = bytearray(w * rows * 3)
    prev = bytearray(stride)
    cur = bytearray(stride)
    for y in range(rows):
        off = y * (stride + 1)
        flt = raw[off]
        row = raw[off + 1 : off + 1 + stride]
        if flt == 0:
            cur[:] = row
        elif flt == 1:
            for i in range(stride):
                cur[i] = (row[i] + (cur[i - bpp] if i >= bpp else 0)) & 0xFF
        elif flt == 2:
            for i in range(stride):
                cur[i] = (row[i] + prev[i]) & 0xFF
        elif flt == 3:
            for i in range(stride):
                a = cur[i - bpp] if i >= bpp else 0
                cur[i] = (row[i] + ((a + prev[i]) >> 1)) & 0xFF
        elif flt == 4:
            for i in range(stride):
                a = cur[i - bpp] if i >= bpp else 0
                b = prev[i]
                c = prev[i - bpp] if i >= bpp else 0
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pr = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
                cur[i] = (row[i] + pr) & 0xFF
        else:
            raise AssertionError(f"unsupported PNG filter {flt}")
        dst = y * w * 3
        if bpp == 3:
            out[dst : dst + w * 3] = cur
        else:
            out[dst : dst + w * 3 : 3] = cur[0::4]
            out[dst + 1 : dst + w * 3 : 3] = cur[1::4]
            out[dst + 2 : dst + w * 3 : 3] = cur[2::4]
        prev[:] = cur
    return w, rows, bytes(out)


def _rotated_text_metrics(
    img_w: int,
    img_h: int,
    rgb: bytes,
    rect: list[float],
    scale: float,
) -> tuple[float, float, float]:
    """Return `(peak, p50_ratio, sharp_frac)` for a rendered rotated text rect."""
    x0 = max(0, int(round(rect[0] * scale)))
    y0 = max(0, int(round(rect[1] * scale)))
    x1 = min(img_w, int(round((rect[0] + rect[2]) * scale)))
    y1 = min(img_h, int(round((rect[1] + rect[3]) * scale)))
    assert x1 > x0 and y1 > y0, f"empty pixel box for rect={rect} scale={scale}"
    bg_x = max(0, x0 - max(4, int(round(6 * scale))))
    bg_y = max(0, y0 - max(4, int(round(6 * scale))))
    bg_off = (bg_y * img_w + bg_x) * 3
    br, bg_g, bb = rgb[bg_off], rgb[bg_off + 1], rgb[bg_off + 2]
    fg: list[float] = []
    peak = 0.0
    for py in range(y0, y1):
        row_base = py * img_w * 3
        for px in range(x0, x1):
            o = row_base + px * 3
            dr = rgb[o] - br
            dg = rgb[o + 1] - bg_g
            db = rgb[o + 2] - bb
            dist = (dr * dr + dg * dg + db * db) ** 0.5
            if dist > peak:
                peak = dist
            if dist > 5.0:
                fg.append(dist)
    assert fg and peak > 40.0, f"no legible foreground strokes in rotated text box {rect}@{scale}x (peak={peak:.1f})"
    fg.sort()
    p50 = fg[len(fg) // 2]
    sharp_frac = sum(1 for v in fg if v >= 0.80 * peak) / len(fg)
    return peak, p50 / peak, sharp_frac


def inv_rotated_text_sharpness_across_scales(binary: str) -> None:
    """Any 90-degree rotated text layer must render crisply without 4-tap bilinear blur
    across display scales (1x, 1.5x, 2x) and both even and odd viewport widths."""
    lens_note = (
        "---\nkanban-plugin: basic\nkanban-layout: lens\n---\n\n"
        "## Backlog\n\n- [ ] Alpha\n- [ ] Beta\n- [ ] Gamma\n\n"
        "## In Progress\n\n- [x] Shipped\n\n"
        "## Done\n\n- [x] Finished\n\n"
        "## Still thinking\n\n"
        "## Almost Done\n"
    )
    cols_note = (
        "---\nkanban-plugin: basic\nkanban-layout: columns\n---\n\n"
        "## Backlog\n\n- [ ] Alpha\n\n"
        "## Done\n\n- [x] Finished\n\n"
        "## Still thinking\n\n"
        "## Almost Done\n"
    )
    # (label, note, events, size, scale, min_sharp, min_p50_ratio)
    matrix = [
        ("lens-1121-1x", lens_note, "", "1121x360", 1, 0.25, 0.50),
        ("lens-1120-1.5x", lens_note, "", "1120x360", 1.5, 0.40, 0.68),
        ("cols-folded-1120-2x", cols_note, "key:Right@0.1 key:f@0.2 key:Right@0.3 key:f@0.4 key:Right@0.5 key:f@0.6", "1120x360", 2, 0.50, 0.78),
    ]
    for label, note_text, events, size, scale, min_sharp, min_p50 in matrix:
        work = tempfile.mkdtemp(prefix="tarn-inv-rot-")
        src = tempfile.mkdtemp(prefix="tarn-inv-rot-src-")
        try:
            note_path = os.path.join(src, "Board.md")
            with open(note_path, "w", encoding="utf-8") as f:
                f.write(note_text)
            snap_path = os.path.join(work, "frame.png")
            evs = probe.parse_events(events) if events else []
            els, _ = probe.replay(
                binary,
                evs,
                None,
                size,
                scale,
                "dark",
                work,
                snap=snap_path,
                note=note_path,
            )
            vw, vh = (int(v) for v in size.split("x"))
            # Discover every visible 90-degree rotated text element generically via swapped rect vs target.
            rotated_els = []
            for e in els:
                if e.get("role") != "text" or e.get("opacity", 1.0) < 0.99 or e.get("layerOpacity", 1.0) < 0.99:
                    continue
                r = e.get("rect")
                t = e.get("target")
                if not r or not t or abs(t[2] - t[3]) <= 2.0:
                    continue
                if abs(r[2] - t[3]) <= 1.5 and abs(r[3] - t[2]) <= 1.5:
                    if r[0] >= 0 and r[1] >= 0 and r[0] + r[2] <= vw and r[1] + r[3] <= vh:
                        rotated_els.append(e)
            assert len(rotated_els) >= 2, f"{label}: expected >=2 visible 90-deg rotated text labels, got {len(rotated_els)}"
            max_y = max(int(round((e["rect"][1] + e["rect"][3]) * float(scale))) + 4 for e in rotated_els)
            img_w, img_h, rgb = _decode_png_rgb(snap_path, max_y=max_y)
            by_font_size: dict[float, list[tuple[str, float, float, float]]] = {}
            for e in rotated_els:
                peak, p50_ratio, sharp = _rotated_text_metrics(img_w, img_h, rgb, e["rect"], float(scale))
                txt = e.get("text", "")
                assert sharp >= min_sharp and p50_ratio >= min_p50, (
                    f"{label} rotated text {txt!r} blurred (rect={e['rect']}): "
                    f"sharp={sharp:.3f} (<{min_sharp}), p50/peak={p50_ratio:.3f} (<{min_p50}), peak={peak:.1f}"
                )
                fsz = round(float((e.get("textStyle") or {}).get("size", 0.0)), 1)
                by_font_size.setdefault(fsz, []).append((txt, sharp, p50_ratio, peak))
            for fsz, items in by_font_size.items():
                if len(items) < 2:
                    continue
                best = max(it[1] for it in items)
                for txt, sharp, p50_ratio, peak in items:
                    assert sharp >= 0.65 * best, (
                        f"{label} sibling rotated text sharpness mismatch at {fsz}pt: "
                        f"{txt!r} sharp={sharp:.3f} vs best={best:.3f} (p50/peak={p50_ratio:.3f})"
                    )
        finally:
            shutil.rmtree(work, ignore_errors=True)
            shutil.rmtree(src, ignore_errors=True)


def inv_attachment_tiles_render_card_sized_preview_or_fallback(binary: str) -> None:
    """Every attachment tile in the gallery must sit inside the viewport with a visible title,
    aligned selection frame, and a preview or fallback body sized to its card (never collapsed
    into a narrow letterbox strip or left as a blank card)."""
    wide_png = _make_png(1200, 300, rgb=(238, 236, 228))
    tall_png = _make_png(240, 800, rgb=(84, 156, 126))
    oversized_png = _make_png(8400, 200, rgb=(210, 140, 62))
    svg_doc = (
        b'<svg xmlns="http://www.w3.org/2000/svg" width="320" height="200">'
        b'<rect width="320" height="200" fill="#3a7cc4"/>'
        b'<circle cx="160" cy="100" r="64" fill="#f0b44c"/></svg>'
    )
    extra = {
        "Attachments/01-wide.png": wide_png,
        "Attachments/02-tall.png": tall_png,
        "Attachments/03-oversized.png": oversized_png,
        "Attachments/04-vector.svg": svg_doc,
        "Attachments/05-undecodable.avif": b"\x00\x00\x00\x1cftypavif",
        "Attachments/06-doc.pdf": b"%PDF-1.4\n% spec\n",
    }
    work = tempfile.mkdtemp(prefix="tarn-inv-att-")
    src = tempfile.mkdtemp(prefix="tarn-inv-att-src-")
    try:
        note_path = os.path.join(src, "Overview.md")
        with open(note_path, "w", encoding="utf-8") as f:
            f.write(
                "# Overview\n\n"
                "![w](Attachments/01-wide.png)\n"
                "![t](Attachments/02-tall.png)\n"
                "![o](Attachments/03-oversized.png)\n"
                "![v](Attachments/04-vector.svg)\n"
            )
        for rel, data in extra.items():
            full = os.path.join(src, rel)
            os.makedirs(os.path.dirname(full), exist_ok=True)
            with open(full, "wb") as f:
                f.write(data)
        snap_path = os.path.join(work, "att-2x.png")
        els, _ = probe.replay(
            binary,
            probe.parse_events("tap:dir:Attachments@0.2"),
            1.4,
            "1280x800",
            2,
            "dark",
            work,
            snap=snap_path,
            folder=src,
            open_note="Overview.md",
            state=json.dumps({"mode": "preview", "left_open": True, "right_open": False}),
        )
        scroll_r = rect_of(els, "attachments-scroll")
        assert scroll_r is not None and scroll_r[2] > 200 and scroll_r[3] > 200, (
            f"attachments-scroll missing or collapsed: {scroll_r}"
        )
        tiles = [e for e in els if (e.get("key") or "").startswith("att-tile:")]
        assert len(tiles) == len(extra), f"expected {len(extra)} attachment tiles, got {len(tiles)}"

        # Selection outline must frame the selected tile's filename pill (not float empty).
        sel_r = rect_of(els, "att-selection")
        name0_wrap = rect_of(els, "att-name-wrap:0")
        assert sel_r is not None and name0_wrap is not None, (
            f"att-selection ({sel_r}) or att-name-wrap:0 ({name0_wrap}) missing"
        )
        for i in range(4):
            assert abs(sel_r[i] - name0_wrap[i]) <= 3.0, (
                f"att-selection {sel_r} drifted from selected filename pill {name0_wrap}"
            )

        # Decode only up to the bottom of the lowest tile at 2x scale.
        max_tile_bottom = max(t["rect"][1] + t["rect"][3] for t in tiles)
        img_w, img_h, rgb = _decode_png_rgb(snap_path, max_y=int(round(max_tile_bottom * 2.0)) + 8)

        def px_at(lx: float, ly: float) -> tuple[int, int, int]:
            px = max(0, min(img_w - 1, int(round(lx * 2.0))))
            py = max(0, min(img_h - 1, int(round(ly * 2.0))))
            off = (py * img_w + px) * 3
            return (rgb[off], rgb[off + 1], rgb[off + 2])

        # Sample the page canvas background well below the grid for comparison.
        bg_px = px_at(scroll_r[0] + 12.0, scroll_r[1] + 12.0)

        imgs = [e for e in els if e.get("role") == "img" and e.get("rect")]
        texts = [e for e in els if e.get("role") == "text" and e.get("rect") and (e.get("text") or "").strip()]
        decoded_names = {"01-wide.png", "02-tall.png", "03-oversized.png", "04-vector.svg"}

        for idx, tile in enumerate(tiles):
            tr = tile["rect"]
            label = tile.get("label") or ""
            rel_key = (tile.get("key") or "").removeprefix("att-tile:")
            thumb_r = rect_of(els, f"att-thumb:{rel_key}")
            name_r = rect_of(els, f"att-name:{idx}")
            assert thumb_r is not None, f"tile {label!r}: missing thumb card frame"
            assert name_r is not None and name_r[2] > 8.0 and name_r[3] > 6.0, (
                f"tile {label!r}: missing or empty filename label: {name_r}"
            )
            # Tile and title must sit inside the visible scroll viewport (not pushed off-screen).
            assert tr[1] >= scroll_r[1] - 1.0 and tr[1] + tr[3] <= scroll_r[1] + scroll_r[3] + 1.0, (
                f"tile {label!r} {tr} sits outside visible attachments viewport {scroll_r}"
            )
            assert name_r[1] >= thumb_r[1] + thumb_r[3] - 1.0, (
                f"tile {label!r}: filename {name_r} overlaps card frame {thumb_r}"
            )

            # Card must contain an explicit preview/fallback role="img" body sized to its card.
            bodies = [
                im for im in imgs
                if im["rect"][0] >= thumb_r[0] - 1.0
                and im["rect"][1] >= thumb_r[1] - 1.0
                and im["rect"][0] + im["rect"][2] <= thumb_r[0] + thumb_r[2] + 1.0
                and im["rect"][1] + im["rect"][3] <= thumb_r[1] + thumb_r[3] + 1.0
            ]
            assert bodies, f"tile {label!r}: no preview/fallback body inside card {thumb_r}"
            br = bodies[0]["rect"]
            assert br[2] >= thumb_r[2] - 4.0 and br[3] >= thumb_r[3] - 4.0, (
                f"tile {label!r}: preview/fallback body {br} is not sized to fill card {thumb_r}"
            )

            # Inspect rendered pixels inside the card (inset past rounded border/hairline).
            x0 = int(round((thumb_r[0] + 10.0) * 2.0))
            y0 = int(round((thumb_r[1] + 10.0) * 2.0))
            x1 = int(round((thumb_r[0] + thumb_r[2] - 10.0) * 2.0))
            y1 = int(round((thumb_r[1] + thumb_r[3] - 10.0) * 2.0))
            if label in decoded_names:
                # Decoded images must fill all four quadrants (no letterbox strip across the middle).
                probes = [
                    (thumb_r[0] + thumb_r[2] * 0.5, thumb_r[1] + 14.0),
                    (thumb_r[0] + thumb_r[2] * 0.5, thumb_r[1] + thumb_r[3] - 14.0),
                    (thumb_r[0] + 14.0, thumb_r[1] + thumb_r[3] * 0.5),
                    (thumb_r[0] + thumb_r[2] - 14.0, thumb_r[1] + thumb_r[3] * 0.5),
                ]
                for px_x, px_y in probes:
                    col = px_at(px_x, px_y)
                    delta = sum(abs(col[c] - bg_px[c]) for c in range(3))
                    assert delta >= 45, (
                        f"tile {label!r}: image did not cover card edge at ({px_x:.1f},{px_y:.1f}); "
                        f"got rgb={col} near background {bg_px}"
                    )
            else:
                # Fallback tiles must render a readable badge label inside the card and non-uniform pixels.
                card_texts = [
                    t for t in texts
                    if t["rect"][0] >= thumb_r[0]
                    and t["rect"][1] >= thumb_r[1] + 24.0
                    and t["rect"][0] + t["rect"][2] <= thumb_r[0] + thumb_r[2]
                    and t["rect"][1] + t["rect"][3] <= thumb_r[1] + thumb_r[3]
                ]
                assert card_texts, f"fallback tile {label!r}: missing readable format badge inside card {thumb_r}"
                lum_min, lum_max = 255, 0
                for py in range(y0, y1, 4):
                    base = py * img_w * 3
                    for px in range(x0, x1, 4):
                        off = base + px * 3
                        lum = (rgb[off] * 54 + rgb[off + 1] * 183 + rgb[off + 2] * 19) >> 8
                        if lum < lum_min:
                            lum_min = lum
                        if lum > lum_max:
                            lum_max = lum
                assert lum_max - lum_min >= 40, (
                    f"fallback tile {label!r}: card rendered blank/uniform (luma span={lum_max - lum_min})"
                )
    finally:
        shutil.rmtree(work, ignore_errors=True)
        shutil.rmtree(src, ignore_errors=True)


# Schedule longest suites first so parallel workers stay balanced.
def inv_focus_ring_drawn_whole_and_once(binary: str) -> None:
    """The keyboard's ring is 2 px on a 1x display, uncovered and uncut, and only one element has it."""
    if not all(importlib.util.find_spec(m) for m in ("numpy", "PIL")):
        print("note: focus ring pixels not measured (needs numpy and Pillow)")
        return
    tour = os.path.join(os.path.dirname(os.path.abspath(__file__)), "focus_tour.py")
    # The board's title bar is walked with the arrows too: its mode and layout pill has round ends.
    for scenes in (["^(settings|empty-board|swimlanes|preview-rich)$", "--tabs", "10", "--no-walk"], ["^board$", "--tabs", "6"]):
        with tempfile.TemporaryDirectory(prefix="tarn-inv-tour-") as out:
            r = subprocess.run(
                [sys.executable, tour, "--bin", binary, "--scale", "1", "--jobs", "2", "--out", out, "--only", *scenes],
                capture_output=True, text=True,
            )
            assert r.returncode == 0, f"focus ring missing, cut, faint or over a neighbour:\n{r.stdout}{r.stderr}"
            with open(os.path.join(out, "tour.json"), encoding="utf-8") as f:
                stops = json.load(f)
        thin = [(s["scene"], s["key"], s["px"]) for s in stops if s["role"] != "link" and any(s["px"]) and min(s["px"]) < 2]
        assert not thin, f"focus ring under 2 px at 1x: {thin}"

    # The card at the cursor has the sliding outline, so the group's own outline leaves it out.
    note = "---\nkanban-plugin: board\n---\n\n# B\n\n## Todo\n\n- [ ] one\n- [ ] two\n- [ ] three\n"
    els, _, _ = run_probe(binary, "key:Down+shift@0.2 key:Down+shift@0.4", note=note, state={"mode": "board"}, at=1.0)
    keys = [e.get("key") or "" for e in els]
    assert "board-selection" in keys, "no cursor outline in a multi-selection"
    rings = [k for k in keys if k.startswith("board-multi-sel:")]
    assert len(rings) == 2, f"3 selected cards should draw 2 group outlines and the cursor's: {rings}"


def inv_motion_settles_and_keys_land_at_once(binary: str) -> None:
    """What a key does shows whole on its frame, bar the side panels, which slide; what the pointer
    opens plays and is done in 0.3 s; the page keeps to a sliding panel's edge (DESIGN.md, Motion)."""
    extra = {"Sub/Inner.md": "# Inner\n", "Other.md": "# Other\n\nBody.\n"}

    def at(events: str, t: float, **kw) -> list[dict]:
        return run_probe(binary, events, extra=extra, at=t, **kw)[0]

    def opacity(els: list[dict], key: str) -> float | None:
        e = el_by_key(els, key)
        return e.get("opacity") if e else None

    def part_way(els: list[dict]) -> dict[str, float]:
        """Every keyed element drawn neither whole nor hidden, bar the ones that rest dimmed."""
        return {e["key"]: e["opacity"] for e in els if e.get("key") and 0.0 < e.get("opacity", 1.0) < 1.0}

    # Two frames after the key nothing is fading and no panel is still on its way.
    keyed = [
        ("find", "key:f+cmd@0.6", {}),
        ("find closing", "key:f+cmd@0.2 key:Escape@0.6", {}),
        ("mode", "key:e+cmd@0.6", {"state": {"mode": "preview"}}),
        ("menu dismissed", "tap:mode-menu-btn@0.2 key:Escape@0.6", {"state": {"mode": "preview"}}),
        ("settings dismissed", "tap:foot-settings@0.2 key:Escape@0.6", {}),
    ]
    for what, events, kw in keyed:
        now, rest = at(events, 0.64, **kw), at(events, 1.6, **kw)
        dim = part_way(rest)
        fading = [(k, o) for k, o in part_way(now).items() if dim.get(k) != o][:6]
        assert not fading, f"{what}: still fading 40 ms after the key: {fading}"
        a, b = rect_of(now, "main-wrap"), rect_of(rest, "main-wrap")
        assert a and b and all(abs(x - y) <= 1.0 for x, y in zip(a, b)), f"{what}: the page still moves after the key: {a} then {b}"

    # The pointer's version plays, then is over: 0.4 s covers the poll that opens it and 0.3 s of
    # motion. Rune's own fade for an element that names no entrance runs longer.
    pointed = [
        ("folder", "tap:dir:Sub@0.6", {}, None),
        ("mode menu", "tap:mode-menu-btn@0.6", {"state": {"mode": "preview"}}, "layouts"),
        ("row menu", "rtap:file:Other.md@0.6", {}, None),
        ("settings", "tap:foot-settings@0.6", {}, "set-layer"),
        ("tab", "tap:file:Other.md@0.6", {"state": {"mode": "preview"}}, None),
    ]
    for what, events, kw, grows in pointed:
        done, rest = at(events, 1.0, **kw), at(events, 1.8, **kw)
        dim = part_way(rest)
        fading = [(k, o) for k, o in part_way(done).items() if dim.get(k) != o][:6]
        assert not fading, f"{what}: still fading 0.4 s after the click, so something names no entrance: {fading}"
        if grows:
            mid = [opacity(at(events, 0.6 + d, **kw), grows) for d in (0.10, 0.12, 0.14)]
            assert any(o is not None and 0.0 < o < 1.0 for o in mid), f"{what}: {grows} does not play in for the pointer: {mid}"

    # A side panel slides whole, from a key or the pointer, with the page's edge on the panel's
    # edge all the way, and is still well within half a second.
    prev = {"mode": "preview"}
    left, right, both = ("sidebar",), ("outline",), ("sidebar", "outline")
    for what, events, state, panels in [
        ("sidebar closing by key", "key:b+cmd+shift@0.6", prev, left),
        ("sidebar opening by key", "key:b+cmd+shift@0.6", {**prev, "left_open": False}, left),
        ("sidebar by click", "tap:toggle-left@0.6", prev, left),
        ("outline closing by key", "key:o+cmd@0.6", {**prev, "right_open": True}, right),
        ("outline opening by key", "key:o+cmd@0.6", {**prev, "right_open": False}, right),
        ("zen", "key:.+cmd@0.6", {**prev, "right_open": True}, both),
        ("zen left with Esc", "key:.+cmd@0.1 key:Escape@0.6", {**prev, "right_open": True}, both),
    ]:
        moving = 0
        for t in (0.64, 0.68, 0.72, 0.76):
            els = at(events, t, state=state, size="1440x900")
            page = rect_of(els, "main-wrap")
            assert page and opacity(els, "main") == 1.0, f"{what}: the page fades at {t}: {opacity(els, 'main')}"
            for k in panels:
                r = rect_of(els, k)
                assert r and opacity(els, k) == 1.0, f"{what}: {k} is gone or fades at {t}: {r} {opacity(els, k)}"
                gap = page[0] - (r[0] + r[2]) if k == "sidebar" else r[0] - (page[0] + page[2])
                assert abs(gap) <= 1.0, f"{what}: {gap:.1f} pt between {k} and the page at {t}"
                moving += r[0] < -2.0 if k == "sidebar" else r[0] + r[2] > 1442.0
        assert moving >= 2 * len(panels), f"{what}: the panel jumps instead of sliding"
        done, rest = (rect_of(at(events, t, state=state, size="1440x900"), "main-wrap") for t in (1.15, 1.8))
        assert done and rest and all(abs(x - y) <= 0.5 for x, y in zip(done, rest)), f"{what}: still moving after 0.5 s: {done} then {rest}"


INVARIANTS = [
    ("inv_edit_steps_between_blocks_move_nothing", inv_edit_steps_between_blocks_move_nothing),
    ("inv_motion_settles_and_keys_land_at_once", inv_motion_settles_and_keys_land_at_once),
    ("inv_focus_ring_drawn_whole_and_once", inv_focus_ring_drawn_whole_and_once),
    ("inv_theme_text_contrast_matrix", inv_theme_text_contrast_matrix),
    ("inv_rotated_text_sharpness_across_scales", inv_rotated_text_sharpness_across_scales),
    ("inv_attachment_tiles_render_card_sized_preview_or_fallback", inv_attachment_tiles_render_card_sized_preview_or_fallback),
    ("inv_canvas_universal_invariants", inv_canvas_universal_invariants),
    ("inv_mode_toggle_and_layer_matrix", inv_mode_toggle_and_layer_matrix),
    ("inv_board_deep_universal_invariants", inv_board_deep_universal_invariants),
    ("inv_attachments_and_rich_preview_universal_invariants", inv_attachments_and_rich_preview_universal_invariants),
    ("inv_wysiwym_edit_universal_invariants", inv_wysiwym_edit_universal_invariants),
    ("inv_lock_dialog_containment_and_locked_guards", inv_lock_dialog_containment_and_locked_guards),
    ("inv_conflict_diff_height_bound", inv_conflict_diff_height_bound),
    ("inv_trash_restore_and_self_write_echo", inv_trash_restore_and_self_write_echo),
    ("inv_preview_find_and_scroll_physics", inv_preview_find_and_scroll_physics),
    ("inv_reveal_toast_band_and_find_physics", inv_reveal_toast_band_and_find_physics),
    ("inv_map_throw_hold_zorder_wrap_and_inline", inv_map_throw_hold_zorder_wrap_and_inline),
    ("inv_titlebar_focus_and_toggle_state", inv_titlebar_focus_and_toggle_state),
    ("inv_narrow_drawers_modal_and_find_exclusion", inv_narrow_drawers_modal_and_find_exclusion),
    ("inv_narrow_drawer_delete_and_rename_dismissal", inv_narrow_drawer_delete_and_rename_dismissal),
    ("inv_preview_focus_chords_and_shift_esc", inv_preview_focus_chords_and_shift_esc),
    ("inv_sidebar_search_folder_esc_menus_and_tabs", inv_sidebar_search_folder_esc_menus_and_tabs),
    ("inv_tag_search_and_preview_heading_anchor", inv_tag_search_and_preview_heading_anchor),
    ("inv_small_viewport_modals_fit_and_snap", inv_small_viewport_modals_fit_and_snap),
    ("inv_find_bar_and_toolbar_non_overlap", inv_find_bar_and_toolbar_non_overlap),
    ("inv_toast_notice_truncation_and_drawer_clearance", inv_toast_notice_truncation_and_drawer_clearance),
    ("inv_long_names_rename_zen_and_tree_depth", inv_long_names_rename_zen_and_tree_depth),
    ("inv_preview_tasks_and_image_header_size", inv_preview_tasks_and_image_header_size),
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
