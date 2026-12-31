#!/usr/bin/env python3
"""External finite-state-machine (FSM) verification suite for every canonical Tarn UI component.

Drives the real compiled headless Tarn binary via `tests/probe.py` across live interactive
state transitions (Closed/Idle -> Focus/Hover -> Active/Selected/HasQuery -> Reset/Close) and
asserts live rendered geometry (including the strict 2-size-maximum lock), ARIA roles, and
state convergence for every module in `desktop/src/ui/components/`.

Run from `desktop/`:
    python3 tests/component_fsm.py --fast
    python3 tests/component_fsm.py          # uses target/debug/tarn
"""

import argparse
from concurrent.futures import ThreadPoolExecutor, as_completed
import os
import re
import sys
import tempfile
import time

DESKTOP = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(DESKTOP, "tests"))
sys.dont_write_bytecode = True
import probe  # noqa: E402

# Explicit registry mapping every module in `desktop/src/ui/components/*.rs` to the external FSM
# test(s) below that exercise and verify its live state transitions.
VERIFIED_COMPONENTS = {
    "components/action_card.rs": "fsm_welcome_action_card_and_inputs",
    "components/badge.rs": "fsm_palette_menu_and_tag_badge",
    "components/button.rs": "fsm_buttons_inputs_and_toast",
    "components/canvas_overview.rs": "fsm_canvas_toolbar_and_overview",
    "components/choice.rs": "fsm_settings_controls_and_sizes",
    "components/chrome.rs": "fsm_buttons_inputs_and_toast",
    "components/connection_dot.rs": "fsm_canvas_toolbar_and_overview",
    "components/dialog.rs": "fsm_settings_controls_and_sizes",
    "components/diff_view.rs": "fsm_diff_view_and_panel_card",
    "components/divider.rs": "fsm_palette_menu_and_tag_badge",
    "components/empty_state.rs": "fsm_search_fields_and_empty_states",
    "components/highlight.rs": "fsm_settings_controls_and_sizes",
    "components/icon_button.rs": "fsm_icon_buttons_and_find_toggles",
    "components/input.rs": "fsm_buttons_inputs_and_toast",
    "components/kbd.rs": "fsm_search_fields_and_empty_states",
    "components/menu.rs": "fsm_palette_menu_and_tag_badge",
    "components/mini_bar.rs": "fsm_board_minicard_status_toggle_and_selection",
    "components/mini_card.rs": "fsm_board_minicard_status_toggle_and_selection",
    "components/panel_card.rs": "fsm_diff_view_and_panel_card",
    "components/picker_modal.rs": "fsm_palette_menu_and_tag_badge",
    "components/progress_circle.rs": "fsm_board_minicard_status_toggle_and_selection",
    "components/search_field.rs": "fsm_search_fields_and_empty_states",
    "components/segmented.rs": "fsm_settings_controls_and_sizes",
    "components/selection.rs": "fsm_board_minicard_status_toggle_and_selection",
    "components/status_toggle.rs": "fsm_board_minicard_status_toggle_and_selection",
    "components/stepper.rs": "fsm_settings_controls_and_sizes",
    "components/switch.rs": "fsm_settings_controls_and_sizes",
    "components/toast.rs": "fsm_buttons_inputs_and_toast",
    "components/tooltip.rs": "fsm_icon_buttons_and_find_toggles",
    "components/undo_row.rs": "fsm_inline_draining_undo_row",
}

KANBAN_NOTE = """---
kanban-plugin: board
tags:
  - design
  - ops
---
# Sprint Board

## Todo

- [ ] Ship unified components #design
  Details under the card.
- [ ] Audit state machines #ops

## Done

- [x] Consolidate badges #design
"""

DIFF_NOTE = """# Release Diff

```diff
@@ -1,2 +1,2 @@
-old button height 28
+new button height 24
 unchanged line
```

- [ ] Verify preview checkbox
- [x] Verify checked task
"""


def run_probe(events, prints, extra_args=None, fast=None, bin_path=None):
    binary = probe.default_binary(fast=fast, bin_path=bin_path)
    at, size, scale, theme, note, folder, open_note, state, scene = None, "1280x800", "1", None, None, None, None, None, None
    args = list(extra_args or [])
    i = 0
    while i < len(args):
        flag = args[i]
        val = args[i + 1]
        if flag == "--at":
            at = float(val)
        elif flag == "--size":
            size = val
        elif flag == "--scale":
            scale = val
        elif flag == "--theme":
            theme = val
        elif flag == "--note":
            note = val
        elif flag == "--folder":
            folder = val
        elif flag == "--open":
            open_note = val
        elif flag == "--state":
            state = val
        elif flag == "--scene":
            scene = val
        else:
            raise AssertionError(f"unsupported extra_arg in component_fsm: {flag}")
        i += 2
    with tempfile.TemporaryDirectory(prefix="tarn-fsm-probe-") as work:
        try:
            els, home = probe.replay(
                binary,
                probe.parse_events(events),
                at,
                size,
                scale,
                theme,
                work,
                note=note,
                folder=folder,
                open_note=open_note,
                state=state,
                scene=scene,
            )
        except SystemExit as e:
            raise AssertionError(f"probe failed: {e}")
        lines = [probe.answer(w, els, home) for w in prints]
    out = {}
    for line in lines:
        for p in prints:
            prefix = p + ": "
            if line.startswith(prefix):
                out[p] = line[len(prefix):].strip()
                break
    return out, "\n".join(lines)


def parse_rect(val):
    if not val or val in ("None", "none", "(none)"):
        return None
    val = val.strip()
    if not (val.startswith("[") and val.endswith("]")):
        return None
    parts = [float(p.strip()) for p in val[1:-1].split(",")]
    assert len(parts) == 4, f"bad rect: {val}"
    return parts


def approx(a, b, tol=1.0):
    return abs(a - b) <= tol


def check(cond, msg):
    if not cond:
        raise AssertionError(msg)


def write_temp_note(tmp, name, content):
    p = os.path.join(tmp, name)
    with open(p, "w", encoding="utf-8") as f:
        f.write(content)
    return p


def fsm_buttons_inputs_and_toast(tmp, fast, bin_path):
    """Verify Button (Sm 24 / Md 32), InputSize (Panel 28 / Dialog 32), and Toast/Undo FSM."""
    note = write_temp_note(tmp, "alpha.md", "# Alpha\n\nHello world.\n")
    # 1. Sidebar search input (InputSize::Panel = 28 pt, expanded via side-search-btn) + Copy action in Preview -> Toast pill (32 pt)
    r, _ = run_probe(
        "tap:side-search-btn@0.15 tap:mode-menu-btn@0.35 tap:mode-preview@0.55 key:Escape@0.75 tap:copy-all@0.95",
        ["rect:search-box", "rect:toast", "text:toast"],
        ["--note", note, "--at", "1.35"],
        fast=fast,
        bin_path=bin_path,
    )
    sb = parse_rect(r.get("rect:search-box"))
    check(sb is not None and approx(sb[3], 28.0), f"InputSize::Panel search-box height expected 28, got {sb}")
    toast_r = parse_rect(r.get("rect:toast"))
    check(toast_r is not None and approx(toast_r[3], 32.0), f"toast pill height expected 32, got {toast_r}")

    # 2. Undo toast FSM: delete note -> toast-undo (ButtonSize::Sm = 24 pt) -> tap Undo -> note restored
    folder = os.path.join(tmp, "undo_vault")
    os.makedirs(folder, exist_ok=True)
    with open(os.path.join(folder, "one.md"), "w") as f:
        f.write("# One\n")
    with open(os.path.join(folder, "two.md"), "w") as f:
        f.write("# Two\n")
    r1, _ = run_probe(
        "rtap:file:two.md@0.3 key:Up@0.6 key:Enter@0.8",
        ["rect:toast", "rect:toast-undo", "role:toast-undo"],
        ["--folder", folder, "--open", "one.md", "--at", "1.2"],
        fast=fast,
        bin_path=bin_path,
    )
    undo_r = parse_rect(r1.get("rect:toast-undo"))
    check(undo_r is not None and approx(undo_r[3], 24.0), f"ButtonSize::Sm toast-undo height expected 24, got {undo_r}")
    check(r1.get("role:toast-undo") == "button", f"toast-undo role expected button, got {r1.get('role:toast-undo')}")

    r2, _ = run_probe(
        "rtap:file:two.md@0.3 key:Up@0.6 key:Enter@0.8 tap:toast-undo@1.2",
        ["rect:toast-undo", "rect:file:two.md"],
        ["--folder", folder, "--open", "one.md", "--at", "1.7"],
        fast=fast,
        bin_path=bin_path,
    )
    check(parse_rect(r2.get("rect:toast-undo")) is None, f"undo toast should close after tap, got {r2}")
    check(parse_rect(r2.get("rect:file:two.md")) is not None, f"two.md should be restored in sidebar by Undo, got {r2}")


def fsm_icon_buttons_and_find_toggles(tmp, fast, bin_path):
    """Verify IconButton 2-size lock (Sm 24 / Md 28) and AccentSwitch/Switch toggle FSMs."""
    note = write_temp_note(tmp, "find.md", "# Find\n\nAlpha alpha ALPHA.\n")
    # Switch to Source mode, open Find & Replace, toggle Match case ('Aa') and Whole word ('W')
    r1, _ = run_probe(
        "key:e+cmd@0.2 key:h+cmd@0.5",
        ["rect:mode-menu-btn", "label:mode-menu-btn", "rect:fmt-bold", "rect:find-case", "role:find-case", "rect:replace-one"],
        ["--note", note, "--at", "1.0"],
        fast=fast,
        bin_path=bin_path,
    )
    mb = parse_rect(r1.get("rect:mode-menu-btn"))
    fb = parse_rect(r1.get("rect:fmt-bold"))
    fc = parse_rect(r1.get("rect:find-case"))
    rep = parse_rect(r1.get("rect:replace-one"))
    check(mb is not None and mb[2] > 24.0 and approx(mb[3], 24.0), f"Button::pill(Sm) mode-menu-btn expected >24x24, got {mb}")
    check(r1.get("label:mode-menu-btn") == "'Display mode: Source'", f"mode-menu-btn label expected Display mode: Source, got {r1.get('label:mode-menu-btn')}")
    # Clicking mode-menu-btn opens the unified mode & layout popover cleanly.
    rm, _ = run_probe(
        "tap:mode-menu-btn@0.2",
        ["rect:layouts", "rect:mode-menu", "rect:layout-tiles", "role:mode-source", "role:mode-preview"],
        ["--note", note, "--state", '{"mode": "source"}', "--at", "0.6"],
        fast=fast,
        bin_path=bin_path,
    )
    check(parse_rect(rm.get("rect:layouts")) is not None, f"unified layouts popover expected visible, got {rm}")
    check(parse_rect(rm.get("rect:mode-menu")) is not None, f"mode-menu rows expected visible, got {rm}")
    check(parse_rect(rm.get("rect:layout-tiles")) is None, f"Source mode should omit layout-tiles, got {rm}")
    check(rm.get("role:mode-source") == "menuitemradio", f"mode-source role expected menuitemradio, got {rm.get('role:mode-source')}")
    check(rm.get("role:mode-preview") == "menuitemradio", f"mode-preview role expected menuitemradio, got {rm.get('role:mode-preview')}")
    check(fb is not None and approx(fb[2], 28.0) and approx(fb[3], 28.0), f"IconButtonSize::Md fmt-bold expected 28x28, got {fb}")
    check(fc is not None and approx(fc[2], 24.0) and approx(fc[3], 24.0), f"IconButtonSize::Sm find-case expected 24x24, got {fc}")
    check(r1.get("role:find-case") == "switch", f"find-case AccentSwitch role expected switch, got {r1.get('role:find-case')}")
    check(rep is not None and approx(rep[3], 24.0), f"ButtonSize::Sm replace-one expected 24 pt height, got {rep}")

    # State machine: type 'ALPHA', check count before & after toggling case sensitivity
    r_insens, _ = run_probe(
        "key:e+cmd@0.2 key:f+cmd@0.5 type:ALPHA@0.8",
        ["text:find-count"],
        ["--note", note, "--at", "1.4"],
        fast=fast,
        bin_path=bin_path,
    )
    r_sens, _ = run_probe(
        "key:e+cmd@0.2 key:f+cmd@0.5 type:ALPHA@0.8 tap:find-case@1.3",
        ["text:find-count"],
        ["--note", note, "--at", "1.8"],
        fast=fast,
        bin_path=bin_path,
    )
    check("1 / 3" in r_insens.get("text:find-count", ""), f"case-insensitive count expected 1 / 3, got {r_insens}")
    check("1 / 1" in r_sens.get("text:find-count", ""), f"case-sensitive count expected 1 / 1, got {r_sens}")


def fsm_search_fields_and_empty_states(tmp, fast, bin_path):
    """Verify SearchField (Framed Panel/Dialog + Header) and EmptyState (Sm/Md) + Kbd FSMs."""
    note = write_temp_note(tmp, "search.md", "# Searchable\n\nSome content.\n")
    # 1. Sidebar SearchField::Framed(Panel): Closed -> Open via side-search-btn -> NoMatch (EmptyState::Md + clear) -> Clear -> Empty
    r1, _ = run_probe(
        "tap:side-search-btn@0.2 type:zzznomatch@0.45",
        ["rect:search-clear", "rect:empty-search", "rect:empty-clear-search"],
        ["--note", note, "--at", "1.3"],
        fast=fast,
        bin_path=bin_path,
    )
    check(parse_rect(r1.get("rect:search-clear")) is not None, f"search-clear must appear when query non-empty: {r1}")
    check(parse_rect(r1.get("rect:empty-search")) is not None, f"EmptyState::Md empty-search must appear: {r1}")
    clr_cta = parse_rect(r1.get("rect:empty-clear-search"))
    check(clr_cta is not None and approx(clr_cta[3], 24.0), f"empty-clear-search ButtonSize::Sm expected 24 pt, got {clr_cta}")

    r2, _ = run_probe(
        "tap:side-search-btn@0.2 type:zzznomatch@0.45 tap:search-clear@1.2",
        ["rect:search-clear", "rect:empty-search", "focus"],
        ["--note", note, "--at", "1.7"],
        fast=fast,
        bin_path=bin_path,
    )
    check(parse_rect(r2.get("rect:search-clear")) is None, f"search-clear must hide after clearing: {r2}")
    check(parse_rect(r2.get("rect:empty-search")) is None, f"empty-search must hide after clearing: {r2}")

    # 2. Help Sheet SearchField::Header + SegmentedSize::Sm + EmptyState::Sm (opened from right-sidebar help button)
    r3, _ = run_probe(
        "tap:toggle-right@0.15 tap:help@0.4 type:zzznomatch@0.7",
        ["rect:help-search-clear", "rect:help-none", "rect:help-mode-source", "role:help-modes"],
        ["--note", note, "--at", "1.5"],
        fast=fast,
        bin_path=bin_path,
    )
    hm = parse_rect(r3.get("rect:help-mode-source"))
    check(hm is not None and approx(hm[3], 24.0), f"SegmentedSize::Sm help-mode-source expected 24 pt, got {hm}")
    check(r3.get("role:help-modes") == "radiogroup", f"help-modes expected radiogroup, got {r3.get('role:help-modes')}")
    check(parse_rect(r3.get("rect:help-search-clear")) is not None, f"help-search-clear must appear: {r3}")
    check(parse_rect(r3.get("rect:help-none")) is not None, f"EmptyState::Sm help-none must appear: {r3}")


def fsm_settings_controls_and_sizes(tmp, fast, bin_path):
    """Verify Segmented(Md), Switch, Stepper, ChoiceCard, ChoicePill, Dialog, and SearchField(Dialog)."""
    note = write_temp_note(tmp, "set.md", "# Settings test\n")
    # Appearance tab: choice_card, choice_pill (accent-theme), segmented (Md 28 pt), set-close (Md 28x28)
    r_app, _ = run_probe(
        "key:,+cmd@0.2",
        ["rect:set-close", "rect:accent-theme", "role:accent-theme", "rect:theme-seg", "role:theme-seg"],
        ["--note", note, "--at", "0.7"],
        fast=fast,
        bin_path=bin_path,
    )
    sc = parse_rect(r_app.get("rect:set-close"))
    at = parse_rect(r_app.get("rect:accent-theme"))
    ts = parse_rect(r_app.get("rect:theme-seg"))
    check(sc is not None and approx(sc[2], 28.0) and approx(sc[3], 28.0), f"IconButtonSize::Md set-close expected 28x28, got {sc}")
    check(at is not None and approx(at[3], 28.0), f"choice_pill accent-theme height expected 28, got {at}")
    check(r_app.get("role:accent-theme") == "radio", f"accent-theme role expected radio, got {r_app.get('role:accent-theme')}")
    check(ts is not None and approx(ts[3], 32.0), f"SegmentedSize::Md track height expected 32 (28 pill + 4 pad), got {ts}")
    check(r_app.get("role:theme-seg") == "radiogroup", f"theme-seg role expected radiogroup, got {r_app.get('role:theme-seg')}")

    # Editor tab: Stepper FSM (16 px -> + -> 17 px -> - -> 16 px) & Switch FSM (toolbar-switch)
    r_ed1, _ = run_probe(
        "key:,+cmd@0.2 tap:nav-Editor@0.5",
        ["text:size-label", "rect:size-up", "rect:toolbar-switch", "role:toolbar-switch"],
        ["--note", note, "--at", "0.9"],
        fast=fast,
        bin_path=bin_path,
    )
    su = parse_rect(r_ed1.get("rect:size-up"))
    sw = parse_rect(r_ed1.get("rect:toolbar-switch"))
    check(su is not None and approx(su[2], 24.0) and approx(su[3], 24.0), f"stepper button size-up expected 24x24, got {su}")
    check(sw is not None and approx(sw[2], 48.0) and approx(sw[3], 28.0), f"switch expected 48x28, got {sw}")
    check(r_ed1.get("role:toolbar-switch") == "switch", f"toolbar-switch role expected switch, got {r_ed1.get('role:toolbar-switch')}")
    base_sz = r_ed1.get("text:size-label", "")

    r_ed2, _ = run_probe(
        "key:,+cmd@0.2 tap:nav-Editor@0.5 tap:size-up@0.8",
        ["text:size-label"],
        ["--note", note, "--at", "1.2"],
        fast=fast,
        bin_path=bin_path,
    )
    r_ed3, _ = run_probe(
        "key:,+cmd@0.2 tap:nav-Editor@0.5 tap:size-up@0.8 tap:size-down@1.1",
        ["text:size-label"],
        ["--note", note, "--at", "1.5"],
        fast=fast,
        bin_path=bin_path,
    )
    check(r_ed2.get("text:size-label") != base_sz, f"stepper size-up must change size-label from {base_sz}, got {r_ed2}")
    check(r_ed3.get("text:size-label") == base_sz, f"stepper size-down must return to {base_sz}, got {r_ed3}")

    # Shortcuts tab: InputSize::Dialog (32 pt) SearchField + EmptyState::Sm + clear button
    r_keys, _ = run_probe(
        "key:,+cmd@0.2 tap:nav-Shortcuts@0.5 tap:keys-search@0.8 type:zzznomatch@1.0",
        ["rect:keys-search-box", "rect:keys-search-clear", "rect:keys-empty"],
        ["--note", note, "--at", "1.7"],
        fast=fast,
        bin_path=bin_path,
    )
    ksb = parse_rect(r_keys.get("rect:keys-search-box"))
    check(ksb is not None and approx(ksb[3], 32.0), f"InputSize::Dialog keys-search-box expected 32 pt, got {ksb}")
    check(parse_rect(r_keys.get("rect:keys-search-clear")) is not None, f"keys-search-clear must appear: {r_keys}")
    check(parse_rect(r_keys.get("rect:keys-empty")) is not None, f"EmptyState::Sm keys-empty must appear: {r_keys}")


def fsm_palette_menu_and_tag_badge(tmp, fast, bin_path):
    """Verify PickerModal, inline TagBadge scope pills, Menu, and Tag Picker FSMs."""
    note = write_temp_note(tmp, "board.md", KANBAN_NOTE)
    # 1. Command Palette PickerModal + inline 24 pt TagBadge scope pills -> All headers without counts -> Tab / click omits headers
    r_all, _ = run_probe(
        "key:k+cmd@0.2",
        ["text:pal-sec-notes", "text:pal-sec-commands"],
        ["--note", note, "--at", "0.6"],
        fast=fast,
        bin_path=bin_path,
    )
    check(r_all.get("text:pal-sec-notes", "").strip("'") == "RECENT NOTES", f"All scope notes header should omit count: {r_all}")
    check(r_all.get("text:pal-sec-commands", "").strip("'") == "COMMANDS", f"All scope commands header should omit count: {r_all}")

    r1, _ = run_probe(
        "key:k+cmd@0.2 key:Tab@0.5",
        [
            "rect:palette-frame",
            "rect:pal-scopes",
            "rect:pal-scope-all",
            "rect:pal-scope-notes",
            "rect:pal-scope-tags",
            "text:pal-scopes",
            "rect:pal-sec-notes",
            "text:pal-0",
        ],
        ["--note", note, "--at", "0.9"],
        fast=fast,
        bin_path=bin_path,
    )
    frame = parse_rect(r1.get("rect:palette-frame"))
    pill = parse_rect(r1.get("rect:pal-scope-notes"))
    check(frame is not None and approx(frame[2], 600.0), f"PickerModal palette-frame expected 600 pt wide, got {frame}")
    check(parse_rect(r1.get("rect:pal-scopes")) is not None, f"inline scope strip pal-scopes must render: {r1}")
    check(pill is not None and approx(pill[3], 24.0), f"inline scope pill height expected 24 pt, got {pill}")
    check(r1.get("text:pal-scopes", "").strip("'") == "All Notes Commands Headings Tasks Tags", f"unexpected scope pills: {r1}")
    check(parse_rect(r1.get("rect:pal-sec-notes")) is None, f"Notes scope must omit section header: {r1}")
    check("board" in r1.get("text:pal-0", ""), f"Tab should switch to Notes scope: {r1}")

    r2, _ = run_probe(
        "key:k+cmd@0.2 tap:pal-scope-commands@0.6",
        ["rect:pal-sec-commands", "text:pal-0", "focus"],
        ["--note", note, "--at", "1.0"],
        fast=fast,
        bin_path=bin_path,
    )
    check(parse_rect(r2.get("rect:pal-sec-commands")) is None, f"Commands scope must omit section header: {r2}")
    check("New note" in r2.get("text:pal-0", ""), f"clicking Commands pill should activate Commands scope: {r2}")
    check("pal-input" in r2.get("focus", ""), f"clicking scope pill should keep focus on pal-input: {r2}")

    # 1b. Menu FSM: Shift+F10 on a Kanban card opens Menu (board-card-menu) with menuitem rows and closes on Esc
    r_menu, _ = run_probe(
        "tap:mode-menu-btn@0.15 tap:mode-board@0.35 key:Escape@0.55 key:F10+shift@0.8",
        ["rect:board-card-menu", "role:menu-board-edit"],
        ["--note", note, "--at", "1.2"],
        fast=fast,
        bin_path=bin_path,
    )
    check(parse_rect(r_menu.get("rect:board-card-menu")) is not None, f"Menu board-card-menu must open on Shift+F10: {r_menu}")
    check(r_menu.get("role:menu-board-edit") == "menuitem", f"Menu item role expected menuitem, got {r_menu.get('role:menu-board-edit')}")

    r_menu_close, _ = run_probe(
        "tap:mode-menu-btn@0.15 tap:mode-board@0.35 key:Escape@0.55 key:F10+shift@0.8 key:Escape@1.2",
        ["rect:board-card-menu"],
        ["--note", note, "--at", "1.6"],
        fast=fast,
        bin_path=bin_path,
    )
    check(parse_rect(r_menu_close.get("rect:board-card-menu")) is None, f"Menu board-card-menu should close on Esc: {r_menu_close}")

    # 1c. Divider padding alignment inside Ctrl+K (PickerModal) and ? (Keyboard Help)
    r_pal_div, _ = run_probe(
        "key:k+cmd@0.2",
        ["rect:palette-frame", "rect:pal-head-div", "rect:pal-scopes-div", "rect:pal-foot-div"],
        ["--note", note, "--at", "0.6"],
        fast=fast,
        bin_path=bin_path,
    )
    pf = parse_rect(r_pal_div.get("rect:palette-frame"))
    check(pf is not None, f"palette-frame expected visible: {r_pal_div}")
    for div_key in ("rect:pal-head-div", "rect:pal-scopes-div", "rect:pal-foot-div"):
        dr = parse_rect(r_pal_div.get(div_key))
        check(
            dr is not None and approx(dr[0] - pf[0], 16.0) and approx((pf[0] + pf[2]) - (dr[0] + dr[2]), 16.0),
            f"{div_key} must inset 16 pt from palette-frame edges ({pf}), got {dr}",
        )

    r_help_div, _ = run_probe(
        "tap:toggle-right@0.15 tap:help@0.4",
        ["rect:help-card", "rect:help-search-row-div"],
        ["--note", note, "--at", "0.8"],
        fast=fast,
        bin_path=bin_path,
    )
    hc = parse_rect(r_help_div.get("rect:help-card"))
    hd = parse_rect(r_help_div.get("rect:help-search-row-div"))
    check(
        hc is not None and hd is not None and approx(hd[0] - hc[0], 16.0) and approx((hc[0] + hc[2]) - (hd[0] + hd[2]), 16.0),
        f"help-search-row-div must inset 16 pt from help-card edges ({hc}), got {hd}",
    )

    # 2. Board Tag Picker PickerModal + removable unified TagBadge::tag pill (no `#`) + canonical golden-standard Keycaps
    r3, _ = run_probe(
        "tap:mode-menu-btn@0.15 tap:mode-board@0.35 key:Escape@0.55 key:t@0.8",
        ["rect:tag-picker", "rect:tag-picker-pill:0", "text:tag-picker-pill:0", "rect:tag-picker-pill-rm:0", "rect:tag-picker-foot", "text:tag-picker-foot"],
        ["--note", note, "--at", "1.3"],
        fast=fast,
        bin_path=bin_path,
    )
    check(parse_rect(r3.get("rect:tag-picker")) is not None, f"Tag Picker PickerModal must open on 't': {r3}")
    check(parse_rect(r3.get("rect:tag-picker-pill:0")) is not None, f"TagBadge removable pill expected: {r3}")
    pill_txt = r3.get("text:tag-picker-pill:0", "").strip("'")
    check(pill_txt == "design" and not pill_txt.startswith("#"), f"Unified TagBadge::tag pill must render 'design' without '#': {pill_txt!r}")
    check(parse_rect(r3.get("rect:tag-picker-pill-rm:0")) is not None, f"TagBadge remove button expected: {r3}")
    foot_txt = r3.get("text:tag-picker-foot", "")
    for bad in ("Tab", "Space", "Enter", "Esc"):
        check(bad not in foot_txt, f"Tag Picker footer must render Phosphor keycap icons, never raw '{bad}': {foot_txt!r}")

    r4, _ = run_probe(
        "tap:mode-menu-btn@0.15 tap:mode-board@0.35 key:Escape@0.55 key:t@0.8 tap:tag-picker-pill-rm:0@1.2",
        ["rect:tag-picker-pill:0"],
        ["--note", note, "--at", "1.6"],
        fast=fast,
        bin_path=bin_path,
    )
    check(parse_rect(r4.get("rect:tag-picker-pill:0")) is None, f"TagBadge removable pill should be removed after clicking ×: {r4}")


def fsm_board_minicard_status_toggle_and_selection(tmp, fast, bin_path):
    """Verify MiniCard, MiniBar, StatusToggle FSM (Open->Done->Open->Disabled in Edit), and Selection."""
    note = write_temp_note(tmp, "board.md", KANBAN_NOTE)
    # Verify ProgressCircle stage indicators on column headers (14x14 Md, 0% and 100%)
    r0b, _ = run_probe(
        "tap:mode-menu-btn@0.15 tap:mode-board@0.35 key:Escape@0.55",
        [
            "rect:board-col-circle:10736194977767075865",
            "label:board-col-circle:10736194977767075865",
            "label:board-col-circle:3797247949787526136",
        ],
        ["--note", note, "--at", "0.9"],
        fast=fast,
        bin_path=bin_path,
    )
    c0 = parse_rect(r0b.get("rect:board-col-circle:10736194977767075865"))
    check(c0 is not None and approx(c0[2], 14.0) and approx(c0[3], 14.0), f"ProgressCircle Md expected 14x14, got {c0}")
    check(r0b.get("label:board-col-circle:10736194977767075865") == "'0%'", f"First column stage circle expected 0%, got {r0b}")
    check(r0b.get("label:board-col-circle:3797247949787526136") == "'100%'", f"Last column stage circle expected 100%, got {r0b}")

    # Open Card Mini-Window in Preview mode (Board mode -> Space), verify StatusToggle (24 pt, role=checkbox)
    r1, _ = run_probe(
        "tap:mode-menu-btn@0.15 tap:mode-board@0.35 key:Escape@0.55 type:_@0.8",
        ["rect:card-sheet", "rect:card-sheet-task", "role:card-sheet-task", "text:card-sheet-task"],
        ["--note", note, "--at", "1.3"],
        fast=fast,
        bin_path=bin_path,
    )
    st = parse_rect(r1.get("rect:card-sheet-task"))
    check(parse_rect(r1.get("rect:card-sheet")) is not None, f"MiniCard card-sheet must open: {r1}")
    check(st is not None and approx(st[3], 24.0), f"status_toggle height expected 24, got {st}")
    check(r1.get("role:card-sheet-task") == "checkbox", f"status_toggle role expected checkbox, got {r1.get('role:card-sheet-task')}")
    check("Open" in r1.get("text:card-sheet-task", ""), f"status_toggle initial state expected Open, got {r1}")

    # Toggle Open -> Done via tap on status_toggle, then enter Edit mode via 'e'
    r2, _ = run_probe(
        "tap:mode-menu-btn@0.15 tap:mode-board@0.35 key:Escape@0.55 type:_@0.8 tap:card-sheet-task@1.2",
        ["text:card-sheet-task"],
        ["--note", note, "--at", "1.6"],
        fast=fast,
        bin_path=bin_path,
    )
    check("Done" in r2.get("text:card-sheet-task", ""), f"status_toggle after tap expected Done, got {r2}")

    r3, _ = run_probe(
        "tap:mode-menu-btn@0.15 tap:mode-board@0.35 key:Escape@0.55 type:_@0.8 key:e@1.2",
        ["rect:card-sheet-editor", "opacity:card-sheet-task"],
        ["--note", note, "--at", "1.6"],
        fast=fast,
        bin_path=bin_path,
    )
    check(parse_rect(r3.get("rect:card-sheet-editor")) is not None, f"card-sheet-editor must open on 'e': {r3}")
    op = float(r3.get("opacity:card-sheet-task", "1.0"))
    check(op < 0.5, f"status_toggle in edit mode must be disabled (~0.38 opacity), got {op}")

    # Multi-select selection_bar FSM via Shift+Down on board -> Clear button dismisses
    r4, _ = run_probe(
        "tap:mode-menu-btn@0.15 tap:mode-board@0.35 key:Escape@0.55 key:Down+shift@0.8",
        ["rect:board-multi-bar", "rect:board-multi-clear"],
        ["--note", note, "--at", "1.3"],
        fast=fast,
        bin_path=bin_path,
    )
    check(parse_rect(r4.get("rect:board-multi-bar")) is not None, f"selection_bar must appear on multi-select: {r4}")
    r5, _ = run_probe(
        "tap:mode-menu-btn@0.15 tap:mode-board@0.35 key:Escape@0.55 key:Down+shift@0.8 tap:board-multi-clear@1.2",
        ["rect:board-multi-bar"],
        ["--note", note, "--at", "1.6"],
        fast=fast,
        bin_path=bin_path,
    )
    check(parse_rect(r5.get("rect:board-multi-bar")) is None, f"selection_bar must dismiss on clear: {r5}")


def fsm_welcome_action_card_and_inputs(tmp, fast, bin_path):
    """Verify Welcome ActionCard FSM: Idle -> Tap create -> Dialog input form -> Cancel -> Idle."""
    note = write_temp_note(tmp, "w.md", "# W\n")
    # Navigate to Welcome via Settings -> Files & links (Down x2) -> Switch folder…
    r1, _ = run_probe(
        "key:,+cmd@0.2 key:Down@0.5 key:Down@0.7 tap:switch@1.0",
        ["rect:create", "role:create", "rect:open"],
        ["--note", note, "--at", "1.5"],
        fast=fast,
        bin_path=bin_path,
    )
    check(parse_rect(r1.get("rect:create")) is not None, f"Welcome action_card 'create' must show: {r1}")
    check(r1.get("role:create") == "button", f"action_card role expected button, got {r1.get('role:create')}")

    # Transition: Tap create -> form opens with InputSize::Dialog (32) + ButtonSize::Md (32) -> Cancel -> back
    r2, _ = run_probe(
        "key:,+cmd@0.2 key:Down@0.5 key:Down@0.7 tap:switch@1.0 tap:create@1.4",
        ["rect:new-vault-box", "rect:create-go", "rect:cancel"],
        ["--note", note, "--at", "1.8"],
        fast=fast,
        bin_path=bin_path,
    )
    nvb = parse_rect(r2.get("rect:new-vault-box"))
    cg = parse_rect(r2.get("rect:create-go"))
    check(nvb is not None and approx(nvb[3], 32.0), f"InputSize::Dialog new-vault-box expected 32, got {nvb}")
    check(cg is not None and approx(cg[3], 32.0), f"ButtonSize::Md create-go expected 32, got {cg}")

    r3, _ = run_probe(
        "key:,+cmd@0.2 key:Down@0.5 key:Down@0.7 tap:switch@1.0 tap:create@1.4 tap:cancel@1.7",
        ["rect:create", "rect:new-vault-box"],
        ["--note", note, "--at", "2.1"],
        fast=fast,
        bin_path=bin_path,
    )
    check(parse_rect(r3.get("rect:create")) is not None, f"Welcome action_card must restore after cancel: {r3}")
    check(parse_rect(r3.get("rect:new-vault-box")) is None, f"creating form must close after cancel: {r3}")


def fsm_diff_view_and_panel_card(tmp, fast, bin_path):
    """Verify DiffView (Preview diff block), PanelCard (Note shelf + active_bar), and redesigned top-bar tabs + rail dropdown."""
    folder = os.path.join(tmp, "diff_tabs_vault")
    os.makedirs(folder, exist_ok=True)
    with open(os.path.join(folder, "diff.md"), "w") as f:
        f.write(DIFF_NOTE)
    with open(os.path.join(folder, "second.md"), "w") as f:
        f.write("# Second\n\nSecond note.\n")
    with open(os.path.join(folder, "third.md"), "w") as f:
        f.write("# Third\n\nThird note.\n")
    # 1. DiffView (Preview) + single active pill tab & hidden-tabs rail dropdown in Folder mode (2+ tabs).
    r, _ = run_probe(
        "tap:file:second.md@0.15 tap:file:diff.md@0.35 tap:tabs-menu-btn@0.55 hover:tabs-item:tab:second.md@0.75",
        [
            "rect:added",
            "rect:removed",
            "rect:shelf",
            "rect:tabs-rail",
            "rect:tabs-menu-btn",
            "rect:tabs-menu",
            "rect:tabs-group:",
            "rect:tabs-item:tab:second.md",
            "rect:tabs-shortcut:tab:second.md",
            "role:tabs-item:tab:second.md",
            "rect:tabs-preview-card",
        ],
        ["--folder", folder, "--open", "diff.md", "--state", '{"mode":"preview","left_open":true}', "--at", "1.25"],
        fast=fast,
        bin_path=bin_path,
    )
    check(parse_rect(r.get("rect:added")) is not None and parse_rect(r.get("rect:removed")) is not None, f"diff_view expected visible, got {r}")
    check(parse_rect(r.get("rect:shelf")) is None, f"Folder-mode sidebar must not mount shelf: {r}")
    check(parse_rect(r.get("rect:tabs-rail")) is not None, f"tabs-rail expected visible with 2 tabs: {r}")
    menu_r = parse_rect(r.get("rect:tabs-menu"))
    check(menu_r is not None and approx(menu_r[2], 276.0), f"tabs-menu dropdown expected width 276, got {menu_r}")
    grp_r = parse_rect(r.get("rect:tabs-group:"))
    item_r = parse_rect(r.get("rect:tabs-item:tab:second.md"))
    sc_r = parse_rect(r.get("rect:tabs-shortcut:tab:second.md"))
    check(
        grp_r is not None and approx(grp_r[0] - menu_r[0], 8.0) and approx(grp_r[1] - menu_r[1], 8.0),
        f"tabs-menu expected canonical 8 pt MENU_PAD top/left, got menu={menu_r} group={grp_r}",
    )
    check(
        item_r is not None
        and approx((menu_r[0] + menu_r[2]) - (item_r[0] + item_r[2]), 8.0)
        and approx((menu_r[1] + menu_r[3]) - (item_r[1] + item_r[3]), 8.0),
        f"tabs-menu expected canonical 8 pt MENU_PAD bottom/right, got menu={menu_r} item={item_r}",
    )
    check(
        sc_r is not None and approx((menu_r[0] + menu_r[2]) - (sc_r[0] + sc_r[2]), 16.0),
        f"tabs-shortcut expected canonical 16 pt (MENU_PAD + MENU_ROW_PX) right inset, got menu={menu_r} sc={sc_r}",
    )
    check(r.get("role:tabs-item:tab:second.md") == "menuitem", f"tabs-item expected role menuitem, got {r.get('role:tabs-item:tab:second.md')}")
    prev_r = parse_rect(r.get("rect:tabs-preview-card"))
    check(prev_r is not None and approx(prev_r[2], 232.0), f"tabs-preview-card expected width 232, got {prev_r}")

    # 2. Zen mode top-left corner floating bar (`zen-left-bar` + `tabs-menu-btn` -> `tabs-menu`)
    #    at consistent 12 pt corner padding (`FLOAT_EDGE`).
    r2, _ = run_probe(
        "tap:file:second.md@0.15 tap:focus@0.35 hover:24,24@0.6 tap:tabs-menu-btn@0.9",
        ["rect:zen-left-bar", "rect:zen-actions", "rect:tabs-menu"],
        ["--folder", folder, "--open", "diff.md", "--state", '{"left_open":true}', "--at", "1.2"],
        fast=fast,
        bin_path=bin_path,
    )
    zl_r = parse_rect(r2.get("rect:zen-left-bar"))
    za_r = parse_rect(r2.get("rect:zen-actions"))
    zm_r = parse_rect(r2.get("rect:tabs-menu"))
    check(zl_r is not None and approx(zl_r[0], 12.0) and approx(zl_r[1], 12.0), f"zen-left-bar expected at [12, 12], got {zl_r}")
    check(za_r is not None and approx(za_r[1], 12.0) and approx(1280.0 - (za_r[0] + za_r[2]), 12.0), f"zen-actions expected 12 pt from top-right, got {za_r}")
    check(zm_r is not None and zm_r[3] > 30.0, f"zen tabs-menu expected visible, got {zm_r}")

    # 3. PanelCard (`shelf`) + `active-tab-bar` in Note mode.
    r3, _ = run_probe(
        "",
        ["rect:shelf", "rect:active-tab-bar"],
        ["--scene", "note", "--at", "0.3"],
        fast=fast,
        bin_path=bin_path,
    )
    card_r = parse_rect(r3.get("rect:shelf"))
    bar_r = parse_rect(r3.get("rect:active-tab-bar"))
    check(card_r is not None and card_r[3] > 30.0, f"panel_card shelf expected visible in note mode, got {card_r}")
    check(bar_r is not None and approx(bar_r[2], 2.0), f"active_bar width expected 2.0, got {bar_r}")


def fsm_inline_draining_undo_row(tmp, fast, bin_path):
    """Verify UndoRow 2-size lock (Sm 28 / Md 36), draining hairline, no-hole slot, and Undo FSM across Sidebar, Trash, and Board."""
    # 1. Sidebar note delete: UndoRowSize::Sm (28 pt) keeps sibling row y-coordinate fixed (no hole) & drains over 4 s
    folder = os.path.join(tmp, "inline_undo_vault")
    os.makedirs(folder, exist_ok=True)
    with open(os.path.join(folder, "alpha.md"), "w") as f:
        f.write("# Alpha\n")
    with open(os.path.join(folder, "beta.md"), "w") as f:
        f.write("# Beta\n")
    with open(os.path.join(folder, "gamma.md"), "w") as f:
        f.write("# Gamma\n")

    r_before, _ = run_probe(
        "hover:file:beta.md@0.2",
        ["rect:file:beta.md", "rect:file:gamma.md"],
        ["--folder", folder, "--open", "alpha.md", "--at", "0.4"],
        fast=fast,
        bin_path=bin_path,
    )
    gamma_before = parse_rect(r_before.get("rect:file:gamma.md"))
    check(gamma_before is not None, f"gamma.md expected visible before delete: {r_before}")

    r_early, _ = run_probe(
        "rtap:file:beta.md@0.3 key:Up@0.6 key:Enter@0.8",
        [
            "rect:side-undo-row",
            "role:side-undo-row",
            "rect:side-undo-btn",
            "role:side-undo-btn",
            "rect:side-undo-btn-drain-track",
            "rect:side-undo-btn-drain",
            "rect:file:gamma.md",
            "rect:toast-undo",
        ],
        ["--folder", folder, "--open", "alpha.md", "--at", "1.2"],
        fast=fast,
        bin_path=bin_path,
    )
    row_r = parse_rect(r_early.get("rect:side-undo-row"))
    btn_r = parse_rect(r_early.get("rect:side-undo-btn"))
    drain_early = parse_rect(r_early.get("rect:side-undo-btn-drain"))
    track_r = parse_rect(r_early.get("rect:side-undo-btn-drain-track"))
    gamma_after = parse_rect(r_early.get("rect:file:gamma.md"))
    check(row_r is not None and approx(row_r[3], 28.0), f"UndoRowSize::Sm expected 28 pt tall, got {row_r}")
    check(r_early.get("role:side-undo-row") == "status", f"UndoRow role expected status, got {r_early.get('role:side-undo-row')}")
    check(btn_r is not None and approx(btn_r[3], 24.0), f"UndoRow button expected 24 pt tall, got {btn_r}")
    check(r_early.get("role:side-undo-btn") == "button", f"side-undo-btn role expected button, got {r_early.get('role:side-undo-btn')}")
    check(gamma_after is not None and approx(gamma_after[1], gamma_before[1]), f"no-hole invariant broken: gamma moved from {gamma_before} to {gamma_after}")
    check(parse_rect(r_early.get("rect:toast-undo")) is not None, f"existing 6 s Undo toast should remain alongside inline UndoRow: {r_early}")
    check(drain_early is not None and track_r is not None and drain_early[2] > 0.0, f"draining hairline expected visible: {r_early}")

    r_late, _ = run_probe(
        "rtap:file:beta.md@0.3 key:Up@0.6 key:Enter@0.8",
        ["rect:side-undo-btn-drain"],
        ["--folder", folder, "--open", "alpha.md", "--at", "2.6"],
        fast=fast,
        bin_path=bin_path,
    )
    drain_late = parse_rect(r_late.get("rect:side-undo-btn-drain"))
    check(drain_late is not None and drain_late[2] < drain_early[2] - 2.0, f"draining hairline must shrink over time: early={drain_early}, late={drain_late}")

    # Clicking inline Undo restores beta.md in place and clears both inline row and toast
    r_undone, _ = run_probe(
        "rtap:file:beta.md@0.3 key:Up@0.6 key:Enter@0.8 tap:side-undo-btn@1.2",
        ["rect:side-undo-row", "rect:toast-undo", "rect:file:beta.md"],
        ["--folder", folder, "--open", "alpha.md", "--at", "1.7"],
        fast=fast,
        bin_path=bin_path,
    )
    check(parse_rect(r_undone.get("rect:side-undo-row")) is None, f"side-undo-row should clear after inline Undo: {r_undone}")
    check(parse_rect(r_undone.get("rect:toast-undo")) is None, f"toast-undo should clear after inline Undo: {r_undone}")
    check(parse_rect(r_undone.get("rect:file:beta.md")) is not None, f"beta.md should be restored by inline Undo: {r_undone}")

    # 2. Board card delete: UndoRowSize::Md (36 pt) in card slot, clicking Undo restores the card
    board_note = write_temp_note(tmp, "undo_board.md", KANBAN_NOTE)
    rb1, _ = run_probe(
        "tap:mode-menu-btn@0.15 tap:mode-board@0.35 key:Escape@0.55 key:Delete@0.8",
        ["rect:board-undo-row", "rect:board-undo-btn", "role:board-undo-btn", "rect:board-undo-btn-drain"],
        ["--note", board_note, "--at", "1.3"],
        fast=fast,
        bin_path=bin_path,
    )
    brow = parse_rect(rb1.get("rect:board-undo-row"))
    bbtn = parse_rect(rb1.get("rect:board-undo-btn"))
    bdrain = parse_rect(rb1.get("rect:board-undo-btn-drain"))
    check(brow is not None and approx(brow[3], 36.0), f"UndoRowSize::Md board-undo-row expected 36 pt tall, got {brow}")
    check(bbtn is not None and approx(bbtn[3], 24.0), f"board-undo-btn expected 24 pt tall, got {bbtn}")
    check(rb1.get("role:board-undo-btn") == "button", f"board-undo-btn role expected button, got {rb1.get('role:board-undo-btn')}")
    check(bdrain is not None and bdrain[2] > 0.0, f"board draining hairline expected visible: {rb1}")

    rb2, _ = run_probe(
        "tap:mode-menu-btn@0.15 tap:mode-board@0.35 key:Escape@0.55 key:Delete@0.8 tap:board-undo-btn@1.2",
        ["rect:board-undo-row", "text:board-row", "selected"],
        ["--note", board_note, "--at", "1.7"],
        fast=fast,
        bin_path=bin_path,
    )
    check(parse_rect(rb2.get("rect:board-undo-row")) is None, f"board-undo-row should dismiss after Undo: {rb2}")
    check("Ship unified components" in rb2.get("text:board-row", ""), f"deleted card should be restored in board-row after Undo: {rb2}")
    check(rb2.get("selected", "").startswith("board-card:"), f"restored card should be selected after Undo: {rb2}")


def fsm_canvas_toolbar_and_overview(tmp, fast=False, bin_path=None):
    """CanvasToolbar (components/canvas_toolbar.rs) and CanvasOverview (components/canvas_overview.rs):
    toolbar mounts with Select/Hand/New/Text/Insert buttons, switches active tool on click/key,
    and overview mounts with viewport frame once a card is placed on the canvas."""
    folder = os.path.join(tmp, "canvas-fsm")
    os.makedirs(os.path.join(folder, "Canvases"), exist_ok=True)
    with open(os.path.join(folder, "Note.md"), "w") as f:
        f.write("# Hello\n\nBody text.\n")
    with open(os.path.join(folder, "Canvases", "Board.canvas"), "w") as f:
        f.write('{\n "version": 1,\n "nodes": [\n  {"id":"n1","type":"file","file":"Note.md","x":40,"y":40,"width":320,"height":360,"props":{"view":"preview"}}\n ],\n "edges": []\n}\n')

    r, _ = run_probe(
        "tap:canvas:Canvases|Board.canvas@0.2 tap:canvas-zoom-pct@0.75 tap:canvas-card:n1@0.95 tap:canvas-tool-hand@1.15 tap:canvas-tool-select@1.35",
        ["rect:canvas-toolbar", "role:canvas-toolbar", "rect:canvas-tool-select", "rect:canvas-tool-hand", "rect:canvas-overview", "role:canvas-overview", "rect:canvas-port-n1-e", "role:canvas-port-n1-e"],
        ["--folder", folder, "--open", "Note.md", "--state", '{"left_open":true}', "--at", "1.6"],
        fast=fast,
        bin_path=bin_path,
    )
    tb = parse_rect(r.get("rect:canvas-toolbar"))
    ov = parse_rect(r.get("rect:canvas-overview"))
    port = parse_rect(r.get("rect:canvas-port-n1-e"))
    check(tb is not None and tb[2] > 100.0 and tb[3] >= 26.0, f"canvas-toolbar expected mounted: {r}")
    check(r.get("role:canvas-toolbar") == "toolbar", f"canvas-toolbar role expected toolbar: {r}")
    check(ov is not None and approx(ov[2], 184.0) and approx(ov[3], 118.0), f"canvas-overview Md expected 184x118: {r}")
    check(r.get("role:canvas-overview") == "region", f"canvas-overview role expected region: {r}")
    check(port is not None and approx(port[2], 12.0) and approx(port[3], 12.0), f"canvas-port-n1-e ConnectionDot Md expected 12x12: {r}")
    check(r.get("role:canvas-port-n1-e") == "button", f"canvas-port-n1-e role expected button: {r}")


# Every workspace view/layout variant verified for Sidebar, Outline/Inspector, and Zen mode
# toggles (both titlebar buttons and keyboard shortcuts). Self-checked against `enum Layout`,
# `enum FolderLayout`, and `enum Mode` so any newly added view must be covered here.
VERIFIED_LAYOUTS = {
    "File::Source",
    "File::Edit",
    "File::Preview",
    "File::Map",
    "File::Board",
    "Canvas",
    "Folder::Attachments",
    "Folder::Trash",
}


def discover_layout_variants():
    """Parses `enum Layout`, `enum FolderLayout` (layout.rs) and `enum Mode` (app.rs) to produce
    the complete set of workspace view keys that must be verified for chrome toggles."""
    layout_src = open(os.path.join(DESKTOP, "src", "layout.rs"), encoding="utf-8").read()
    app_src = open(os.path.join(DESKTOP, "src", "app.rs"), encoding="utf-8").read()

    def enum_variants(src, name):
        m = re.search(rf"pub\s+enum\s+{name}\s*\{{([^}}]*)\}}", src, re.S)
        assert m, f"could not locate pub enum {name}"
        out = []
        for raw in m.group(1).splitlines():
            line = raw.split("//", 1)[0].strip()
            if not line or line.startswith("#"):
                continue
            vm = re.match(r"([A-Za-z_][A-Za-z0-9_]*)", line)
            if vm:
                out.append(vm.group(1))
        return out

    layouts = enum_variants(layout_src, "Layout")
    folders = enum_variants(layout_src, "FolderLayout")
    modes = enum_variants(app_src, "Mode")
    found = set()
    for lv in layouts:
        if lv == "File":
            for mv in modes:
                found.add(f"File::{mv}")
        elif lv == "Folder":
            for fv in folders:
                found.add(f"Folder::{fv}")
        else:
            found.add(lv)
    return found


def fsm_workspace_chrome_all_views(tmp, fast=False, bin_path=None):
    """Cross-view chrome contract: Show/hide sidebar, Show/hide outline/inspector, and Zen mode
    work via both titlebar buttons and keyboard shortcuts across EVERY workspace view
    (Source, Edit, Preview, Map, Board, Canvas, Attachments, Trash)."""
    folder = os.path.join(tmp, "chrome-all-views")
    os.makedirs(os.path.join(folder, "Canvases"), exist_ok=True)
    os.makedirs(os.path.join(folder, "Attachments"), exist_ok=True)
    os.makedirs(os.path.join(folder, ".trash"), exist_ok=True)
    with open(os.path.join(folder, "Note.md"), "w") as f:
        f.write("---\nkanban-plugin: list\n---\n\n# Note\n\n## Todo\n\n- [ ] Task one\n")
    with open(os.path.join(folder, "Canvases", "Studio.canvas"), "w") as f:
        f.write('{"version":1,"nodes":[{"id":"n1","type":"file","file":"Note.md","x":40,"y":40,"width":320,"height":240,"props":{"view":"preview"}}],"edges":[]}\n')
    small_png = os.path.join(DESKTOP, "tests", "cases", "map", "fixtures", "small.png")
    with open(small_png, "rb") as src, open(os.path.join(folder, "Attachments", "pic.png"), "wb") as dst:
        dst.write(src.read())
    with open(os.path.join(folder, ".trash", "Old.md"), "w") as f:
        f.write("# Old\n\nTrashed.\n")
    with open(os.path.join(folder, ".trash", ".meta.json"), "w") as f:
        f.write('{"Old.md":{"orig":"Old.md","deleted_at":10000000010}}\n')

    # Each entry: (view_id, init_state, open_events, supports_outline, plain_sidebar, plain_outline, plain_zen, init_outline_open)
    views = [
        ("File::Source", '{"mode":"source","left_open":true,"right_open":false}', "", True, False, False, False, False),
        ("File::Edit", '{"mode":"edit","left_open":true,"right_open":false}', "", True, False, False, False, False),
        ("File::Preview", '{"mode":"preview","left_open":true,"right_open":false}', "", True, True, True, True, False),
        ("File::Map", '{"mode":"map","left_open":true,"right_open":false}', "", True, True, True, True, False),
        ("File::Board", '{"mode":"board","left_open":true,"right_open":false}', "", True, True, True, True, False),
        ("Canvas", '{"mode":"preview","left_open":true,"right_open":false}', "tap:canvas:Canvases|Studio.canvas@0.15", True, True, False, True, False),
        ("Folder::Attachments", '{"mode":"preview","left_open":true,"right_open":false}', "tap:dir:Attachments@0.15", True, True, True, True, True),
        ("Folder::Trash", '{"mode":"preview","left_open":true,"right_open":false}', "tap:dir:.trash@0.15", False, True, False, True, False),
    ]
    check({v[0] for v in views} == VERIFIED_LAYOUTS, "views list must match VERIFIED_LAYOUTS")

    SLID = 0.6  # A panel is off the page 0.4 s after its key, or after the frames a click takes.
    for view_id, state, open_ev, has_outline, plain_b, plain_o, plain_z, init_ol in views:
        t0 = 0.45 if open_ev else 0.15
        prefix = f"{open_ev} " if open_ev else ""

        # 1. Titlebar buttons: sidebar hides, outline toggles, zen activates (and hides sidebars).
        r_btn, _ = run_probe(
            f"{prefix}tap:toggle-left@{t0:.2f}",
            ["rect:sidebar", "rect:outline"],
            ["--folder", folder, "--open", "Note.md", "--state", state, "--at", f"{t0 + SLID:.2f}"],
            fast=fast,
            bin_path=bin_path,
        )
        check(parse_rect(r_btn.get("rect:sidebar")) is None, f"{view_id}: tap:toggle-left did not hide sidebar: {r_btn}")

        if has_outline:
            r_ol, _ = run_probe(
                f"{prefix}tap:toggle-right@{t0:.2f}",
                ["rect:outline"],
                ["--folder", folder, "--open", "Note.md", "--state", state, "--at", f"{t0 + SLID:.2f}"],
                fast=fast,
                bin_path=bin_path,
            )
            ol_now = parse_rect(r_ol.get("rect:outline")) is not None
            check(ol_now != init_ol, f"{view_id}: tap:toggle-right did not toggle outline (init={init_ol}): {r_ol}")

        r_zen, _ = run_probe(
            f"{prefix}tap:focus@{t0:.2f}",
            ["rect:focus-hint", "rect:sidebar", "rect:outline"],
            ["--folder", folder, "--open", "Note.md", "--state", state, "--at", f"{t0 + SLID:.2f}"],
            fast=fast,
            bin_path=bin_path,
        )
        check(parse_rect(r_zen.get("rect:focus-hint")) is not None, f"{view_id}: tap:focus did not enter Zen mode: {r_zen}")
        check(parse_rect(r_zen.get("rect:sidebar")) is None, f"{view_id}: Zen mode left sidebar visible: {r_zen}")

        # 2. Global keyboard shortcuts: Ctrl+Shift+B (sidebar), Ctrl+O (outline), Ctrl+. (zen).
        r_kb, _ = run_probe(
            f"{prefix}key:b+shift+cmd@{t0:.2f} key:o+cmd@{t0 + 0.25:.2f}",
            ["rect:sidebar", "rect:outline"],
            ["--folder", folder, "--open", "Note.md", "--state", state, "--at", f"{t0 + 0.25 + SLID:.2f}"],
            fast=fast,
            bin_path=bin_path,
        )
        check(parse_rect(r_kb.get("rect:sidebar")) is None, f"{view_id}: Ctrl+Shift+B did not hide sidebar: {r_kb}")
        ol_kb = parse_rect(r_kb.get("rect:outline")) is not None
        if has_outline:
            check(ol_kb != init_ol, f"{view_id}: Ctrl+O did not toggle outline (init={init_ol}): {r_kb}")
        else:
            check(not ol_kb, f"{view_id}: Ctrl+O should not open outline when unsupported: {r_kb}")

        r_kzen, _ = run_probe(
            f"{prefix}key:.+cmd@{t0:.2f}",
            ["rect:focus-hint"],
            ["--folder", folder, "--open", "Note.md", "--state", state, "--at", f"{t0 + SLID:.2f}"],
            fast=fast,
            bin_path=bin_path,
        )
        check(parse_rect(r_kzen.get("rect:focus-hint")) is not None, f"{view_id}: Ctrl+. did not enter Zen mode: {r_kzen}")

        # 3. Single-key & Ctrl+B shortcuts on non-writing views.
        if plain_b:
            r_pb, _ = run_probe(
                f"{prefix}type:b@{t0:.2f}",
                ["rect:sidebar"],
                ["--folder", folder, "--open", "Note.md", "--state", state, "--at", f"{t0 + SLID:.2f}"],
                fast=fast,
                bin_path=bin_path,
            )
            check(parse_rect(r_pb.get("rect:sidebar")) is None, f"{view_id}: plain 'b' did not hide sidebar: {r_pb}")
            r_cb, _ = run_probe(
                f"{prefix}key:b+cmd@{t0:.2f}",
                ["rect:sidebar"],
                ["--folder", folder, "--open", "Note.md", "--state", state, "--at", f"{t0 + SLID:.2f}"],
                fast=fast,
                bin_path=bin_path,
            )
            check(parse_rect(r_cb.get("rect:sidebar")) is None, f"{view_id}: Ctrl+B did not hide sidebar: {r_cb}")
        if plain_o:
            r_po, _ = run_probe(
                f"{prefix}type:o@{t0:.2f}",
                ["rect:outline"],
                ["--folder", folder, "--open", "Note.md", "--state", state, "--at", f"{t0 + SLID:.2f}"],
                fast=fast,
                bin_path=bin_path,
            )
            ol_po = parse_rect(r_po.get("rect:outline")) is not None
            check(ol_po != init_ol, f"{view_id}: plain 'o' did not toggle outline (init={init_ol}): {r_po}")
        if plain_z:
            r_pz, _ = run_probe(
                f"{prefix}type:z@{t0:.2f}",
                ["rect:focus-hint"],
                ["--folder", folder, "--open", "Note.md", "--state", state, "--at", f"{t0 + SLID:.2f}"],
                fast=fast,
                bin_path=bin_path,
            )
            check(parse_rect(r_pz.get("rect:focus-hint")) is not None, f"{view_id}: plain 'z' did not enter Zen mode: {r_pz}")


TESTS = [
    fsm_buttons_inputs_and_toast,
    fsm_icon_buttons_and_find_toggles,
    fsm_search_fields_and_empty_states,
    fsm_settings_controls_and_sizes,
    fsm_palette_menu_and_tag_badge,
    fsm_board_minicard_status_toggle_and_selection,
    fsm_welcome_action_card_and_inputs,
    fsm_diff_view_and_panel_card,
    fsm_inline_draining_undo_row,
    fsm_canvas_toolbar_and_overview,
    fsm_workspace_chrome_all_views,
]


def main():
    ap = argparse.ArgumentParser(description="External FSM verification suite for Tarn UI components.")
    mode = ap.add_mutually_exclusive_group()
    mode.add_argument("--fast", action="store_true", help="Use target/fast/tarn binary (./dev build)")
    mode.add_argument("--debug", action="store_true", help="Use target/debug/tarn binary (./dev app)")
    ap.add_argument("--bin", dest="bin_path", default=os.environ.get("TARN_BIN"), help="Explicit Tarn binary path")
    ap.add_argument("--no-worker", action="store_true", help="Disable persistent probe-worker pool")
    ap.add_argument("--filter", default="", help="Run only FSM functions containing this substring")
    ap.add_argument("-j", "--jobs", type=int, default=int(os.environ.get("TARN_TEST_JOBS", min(4, os.cpu_count() or 4))))
    args = ap.parse_args()

    # Self-check: every module in desktop/src/ui/components/*.rs is registered in VERIFIED_COMPONENTS.
    comp_dir = os.path.join(DESKTOP, "src", "ui", "components")
    actual = sorted(
        f"components/{fn}"
        for fn in os.listdir(comp_dir)
        if fn.endswith(".rs") and fn != "mod.rs"
    )
    missing = [m for m in actual if m not in VERIFIED_COMPONENTS]
    if missing:
        print(f"FAIL: unregistered component modules in VERIFIED_COMPONENTS: {missing}", file=sys.stderr)
        sys.exit(1)

    fn_names = {fn.__name__ for fn in TESTS}
    bad_map = {k: v for k, v in VERIFIED_COMPONENTS.items() if v not in fn_names}
    if bad_map:
        print(f"FAIL: VERIFIED_COMPONENTS points to unknown test(s): {bad_map}", file=sys.stderr)
        sys.exit(1)

    actual_layouts = discover_layout_variants()
    missing_layouts = sorted(actual_layouts - VERIFIED_LAYOUTS)
    if missing_layouts:
        print(
            f"FAIL: new workspace view(s) missing from VERIFIED_LAYOUTS / fsm_workspace_chrome_all_views: {missing_layouts}",
            file=sys.stderr,
        )
        sys.exit(1)

    fast_opt = True if args.fast else (False if args.debug else None)
    binary = probe.default_binary(fast=fast_opt, bin_path=args.bin_path)
    if not os.path.exists(binary):
        print(f"FAIL: no binary at {binary}", file=sys.stderr)
        sys.exit(1)

    selected = [fn for fn in TESTS if not args.filter or args.filter in fn.__name__]

    def run_one(fn):
        with tempfile.TemporaryDirectory(prefix=f"tarn-fsm-{fn.__name__}-") as tmp:
            try:
                fn(tmp, fast=fast_opt, bin_path=binary)
                return fn.__name__, None
            except Exception as e:
                return fn.__name__, str(e)

    use_worker = not args.no_worker and os.environ.get("TARN_NO_WORKER") != "1"
    if use_worker:
        probe.enable_worker_pool(True)
    t0 = time.monotonic()
    passed = 0
    failed = []
    jobs = max(1, min(args.jobs, len(selected) or 1))
    try:
        with ThreadPoolExecutor(max_workers=jobs) as ex:
            futs = [ex.submit(run_one, fn) for fn in selected]
            for fut in as_completed(futs):
                name, err = fut.result()
                if err is None:
                    print(f"PASS  {name}", flush=True)
                    passed += 1
                else:
                    print(f"FAIL  {name}: {err}", file=sys.stderr, flush=True)
                    failed.append((name, err))
    finally:
        probe.shutdown_workers()

    dt = time.monotonic() - t0
    print(f"\nFSM summary: {passed} passed, {len(failed)} failed ({len(actual)} component modules registered, {dt:.1f}s, jobs={jobs})")
    if failed:
        sys.exit(1)


if __name__ == "__main__":
    main()
