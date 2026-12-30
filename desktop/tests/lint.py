#!/usr/bin/env python3
"""Static structural guardrails for Tarn's architecture and design system.

Replaces in-crate Rust source-scanning tests (`arch_tests.rs`, `ui/tokens.rs`
guardrails) with a single external checker that runs in milliseconds without
compiling a Rust test binary.

Run from repo root or `desktop/`:
    python3 desktop/tests/lint.py
"""
from __future__ import annotations

import json
from pathlib import Path
import re
import sys

DESKTOP = Path(__file__).resolve().parents[1]
ROOT = DESKTOP.parent
SRC = DESKTOP / "src"
UI = SRC / "ui"
CORE = ROOT / "crates" / "tarn-core"
CORE_SRC = CORE / "src"


def prod_lines(path: Path) -> list[str]:
    lines: list[str] = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.strip() == "#[cfg(test)]":
            break
        lines.append(line)
    return lines


def walk_rs(directory: Path) -> list[Path]:
    return sorted(p for p in directory.rglob("*.rs"))


def strip_comment(line: str) -> str:
    return line.split("//", 1)[0].strip()


def check_no_tokens(root: Path, label: str, rels: list[str], forbidden: list[str]) -> list[str]:
    errors: list[str] = []
    for rel in rels:
        path = root / rel
        if not path.is_file():
            errors.append(f"missing expected module {label}/{rel}")
            continue
        for idx, line in enumerate(prod_lines(path), 1):
            code = line.split("//", 1)[0]
            for tok in forbidden:
                if tok in code:
                    errors.append(
                        f"{label}/{rel}:{idx} violates lower-triangular boundary by referencing `{tok}`: {line.strip()}"
                    )
    return errors


def check_no_rust_unit_tests() -> list[str]:
    """Enforce external-only testing: no #[test] or #[cfg(test)] in Rust sources."""
    errors: list[str] = []
    for root in (CORE_SRC, SRC):
        for path in walk_rs(root):
            rel = path.relative_to(ROOT).as_posix()
            for idx, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
                code = strip_comment(line)
                if code == "#[cfg(test)]" or code.startswith("#[test]") or "#[cfg(test)]" in code:
                    errors.append(f"{rel}:{idx}: Rust test attribute `{code}` found (tests must live externally)")
    return errors


def check_tarn_core_ui_free() -> list[str]:
    errors: list[str] = []
    cargo = (CORE / "Cargo.toml").read_text(encoding="utf-8")
    for dep in ("rune", "winit", "wgpu", "accesskit", "limn-hl", "html5ever"):
        if dep in cargo:
            errors.append(f"crates/tarn-core/Cargo.toml must stay UI-free (found `{dep}`)")
    errors += check_no_tokens(
        CORE_SRC,
        "crates/tarn-core/src",
        [
            "lib.rs", "front_matter.rs", "md.rs", "blocks.rs", "format.rs", "writer.rs",
            "map.rs", "map_geom.rs", "map_fold.rs", "board.rs",
            "canvas.rs", "lock.rs", "vault.rs",
            "sync/mod.rs", "sync/store.rs", "sync/sign.rs", "sync/crypto.rs",
        ],
        ["rune::", "winit::", "wgpu::", "crate::ui::"],
    )
    return errors


def check_layer_boundaries() -> list[str]:
    errors: list[str] = []
    errors += check_no_tokens(CORE_SRC, "crates/tarn-core/src", ["front_matter.rs"], ["crate::"])
    errors += check_no_tokens(CORE_SRC, "crates/tarn-core/src", ["md.rs"], ["crate::blocks", "crate::ui::"])
    errors += check_no_tokens(CORE_SRC, "crates/tarn-core/src", ["map_fold.rs"], ["crate::map_layout", "crate::ui::"])
    errors += check_no_tokens(
        SRC,
        "desktop/src",
        [
            "export_html.rs", "map_layout.rs", "writer.rs", "page.rs", "search.rs",
            "keymap.rs", "reveal.rs", "viewport.rs", "vault.rs", "store.rs", "crash.rs", "mcp.rs",
        ],
        ["crate::ui::"],
    )
    errors += check_no_tokens(
        SRC,
        "desktop/src",
        [
            "sync/mod.rs", "sync/app.rs", "lock_app.rs", "layer.rs", "layout.rs",
            "keys.rs", "commands.rs", "focus.rs", "writer_app.rs", "wysiwym.rs",
            "reader.rs", "board_app.rs", "board_drag.rs", "attachments.rs", "trash.rs",
            "canvas_app.rs", "note_view.rs", "tabs.rs",
        ],
        ["crate::ui::"],
    )
    errors += check_no_tokens(
        CORE_SRC,
        "crates/tarn-core/src",
        ["map.rs", "map_fold.rs", "map_geom.rs"],
        ["crate::board", "self.board", "Mode::Board"],
    )
    errors += check_no_tokens(
        SRC,
        "desktop/src",
        ["map_layout.rs", "map_app.rs", "map_drag.rs", "map_find.rs", "map_motion.rs", "viewport.rs"],
        ["crate::board", "self.board", "Mode::Board"],
    )
    errors += check_no_tokens(
        SRC,
        "desktop/src",
        [
            "map_find.rs", "board_app.rs", "ui/map.rs",
            "ui/board/mod.rs", "ui/board/column.rs", "ui/board/drag.rs",
            "ui/board/header.rs", "ui/board/swimlanes.rs", "ui/board/tags.rs",
        ],
        ["crate::writer_app"],
    )
    return errors


def check_ui_guardrails() -> list[str]:
    errors: list[str] = []
    ui_files = walk_rs(UI)

    # 1. Field placeholders must go through components::Hint::hint.
    for path in ui_files:
        rel = path.relative_to(UI).as_posix()
        if rel == "tokens.rs":
            continue
        for idx, line in enumerate(prod_lines(path), 1):
            code = strip_comment(line)
            bare = code.replace("self.placeholder(", "").replace("cx.placeholder(", "")
            if ".placeholder(" in bare:
                errors.append(f"ui/{rel}:{idx}: set placeholder via components::Hint::hint: {code}")

    # 2. No raw drop shadows outside tokens.rs.
    for path in ui_files:
        rel = path.relative_to(UI).as_posix()
        if rel == "tokens.rs":
            continue
        for idx, line in enumerate(prod_lines(path), 1):
            code = strip_comment(line)
            if not code:
                continue
            if "_shadows(" in code:
                errors.append(f"ui/{rel}:{idx}: retired shadow helper: {code}")
            if ".shadow(" in code:
                errors.append(f"ui/{rel}:{idx}: raw .shadow() outside tokens.rs: {code}")
            if "Shadow {" in code and "blur: 0.0" not in code and "inset: true" not in code:
                errors.append(f"ui/{rel}:{idx}: raw drop shadow outside tokens.rs: {code}")

    # 3. Legacy widgets/chip stay deleted.
    for legacy in ("ui/widgets.rs", "ui/chip.rs"):
        if (SRC / legacy).exists():
            errors.append(f"desktop/src/{legacy} must stay deleted")
    for path in walk_rs(SRC):
        rel = path.relative_to(SRC).as_posix()
        if rel == "ui/tokens.rs":
            continue
        for idx, line in enumerate(prod_lines(path), 1):
            for bad in ("ui::widgets", "super::widgets", "mod widgets;", "ui::chip::", "super::chip::", "mod chip;"):
                if bad in line:
                    errors.append(f"src/{rel}:{idx}: legacy module reference `{bad}`")

    # 4. Dialogs use shared dialog_frame / MiniCard / PickerModal.
    for rel in ("lock.rs", "settings.rs", "palette.rs", "tag_picker.rs", "reader.rs", "sheet.rs", "map/lightbox.rs"):
        body = (UI / rel).read_text(encoding="utf-8")
        if not any(t in body for t in ("dialog_frame(", "MiniCard::new(", "PickerModal::new(")):
            errors.append(f"ui/{rel}: must use dialog_frame, MiniCard, or PickerModal")

    # 5. Mini cards use shared MiniCard component.
    for rel in ("sheet.rs", "map/lightbox.rs"):
        lines = prod_lines(UI / rel)
        body = "\n".join(lines)
        if "MiniCard::new(" not in body:
            errors.append(f"ui/{rel}: must build mini-cards via components::MiniCard")
        for idx, line in enumerate(lines, 1):
            if "Button::" in line and '"card-sheet-column"' not in line and '"card-sheet-tags"' not in line:
                errors.append(f"ui/{rel}:{idx}: mini-card must use mini_button, not Button::")
        if "IconButton::close(" in body:
            errors.append(f"ui/{rel}: put close in MiniCard::close, not standalone IconButton::close")

    # 6. Form dialogs use shared input components.
    lock_src = "\n".join(prod_lines(UI / "lock.rs"))
    if "password_field(" not in lock_src or "text_input(" in lock_src:
        errors.append("ui/lock.rs: must use components::password_field, not raw text_input")
    if "input_frame(" not in "\n".join(prod_lines(UI / "welcome.rs")):
        errors.append("ui/welcome.rs: must use components::input_frame")

    # 7. No retired SelectionGlass / .glass() in menus, settings, palette, help.
    for rel in ("settings.rs", "settings_sync.rs", "palette.rs", "reader.rs", "menu.rs"):
        body = "\n".join(prod_lines(UI / rel))
        if "SelectionGlass" in body or ".glass(" in body:
            errors.append(f"ui/{rel}: must use unified Highlight, not SelectionGlass/.glass()")

    # 8. Chrome highlights use unified Highlight codepath.
    for path in ui_files:
        rel = path.relative_to(UI).as_posix()
        if rel in ("tokens.rs", "components/highlight.rs", "mod.rs"):
            continue
        for idx, line in enumerate(prod_lines(path), 1):
            code = strip_comment(line)
            for raw in (
                ".focus_ring(", ".focus_highlight(", ".focus_fill(", ".focus_border(",
                ".fill(c.selected)", ".fill(p.act)", "c.accent.alpha(0.1)",
            ):
                if raw in code:
                    errors.append(f"ui/{rel}:{idx}: raw `{raw}` bypasses components::Highlight")

    # 9. Directional transitions use motion helpers; hover_motion respects reduced motion.
    for path in ui_files:
        rel = path.relative_to(UI).as_posix()
        if rel == "tokens.rs":
            continue
        for idx, line in enumerate(prod_lines(path), 1):
            code = strip_comment(line)
            for raw in ("Transition::move_edge(", "Transition::push(", "Transition::roll(", "Transition::slide("):
                if raw in code:
                    errors.append(f"ui/{rel}:{idx}: raw `{raw}` bypasses ui::tokens::motion helpers")
            if ".hover_motion(" in code:
                after = code.split(".hover_motion(", 1)[1]
                if "hover" not in after and "INSTANT" not in after:
                    errors.append(f"ui/{rel}:{idx}: hover_motion must use ui::tokens::motion::hover: {code}")

    return errors


def check_component_contracts() -> list[str]:
    errors: list[str] = []
    comp_dir = UI / "components"
    size_enums = 0

    # 1. Every *Size enum under ui/components/ locks to at most 2 variants.
    for path in walk_rs(comp_dir):
        rel = path.relative_to(comp_dir).as_posix()
        lines = prod_lines(path)
        i = 0
        while i < len(lines):
            trimmed = lines[i].strip()
            m = re.match(r"pub enum (\w+Size)\b", trimmed)
            if m:
                name = m.group(1)
                variants = []
                j = i + 1
                while j < len(lines) and not lines[j].strip().startswith("}"):
                    code = strip_comment(lines[j])
                    if code and not code.startswith("#"):
                        v = re.match(r"(\w+)", code)
                        if v:
                            variants.append(v.group(1))
                    j += 1
                size_enums += 1
                if len(variants) > 2:
                    errors.append(f"components/{rel}: `pub enum {name}` has {len(variants)} sizes ({variants}); max is 2")
                i = j
            i += 1
    if size_enums < 6:
        errors.append(f"expected at least 6 component *Size enums, found {size_enums}")

    # 2. No hand-rolled components outside ui/components/.
    retired = (
        "reader::cap", "reader::popup", "pill_group(", "PillItem", "ui_tag_chip(",
        "fn tag_chip(", "front::pill", "fn token_box(", "fn pill_button(",
        "IconButtonSize::Mini", "IconButtonSize::Bar", "IconButtonSize::Panel",
        "IconButtonSize::Toolbar", "styles::keys(", "KbdSize::",
    )
    forbidden_roles = ('.role("kbd")', '.role("switch")', '.role("menuitem")', '.role("menuitemradio")', '.role("radio")')
    button_ceiling = {
        "board/column.rs": 2, "editor.rs": 3, "layouts.rs": 1, "map.rs": 2,
        "outline.rs": 2, "preview.rs": 3, "settings.rs": 2,
        "sidebar/results.rs": 2, "sidebar/sections.rs": 2, "welcome.rs": 1,
    }
    checkbox_ceiling = {"board/tags.rs": 2, "map.rs": 1, "preview/list.rs": 1, "settings_mcp.rs": 1}

    for path in walk_rs(UI):
        rel = path.relative_to(UI).as_posix()
        if rel.startswith("components/") or rel == "tokens.rs":
            continue
        btn_count = 0
        chk_count = 0
        for idx, line in enumerate(prod_lines(path), 1):
            code = strip_comment(line)
            if not code:
                continue
            for tok in retired:
                if tok in code:
                    errors.append(f"ui/{rel}:{idx}: retired helper `{tok}`")
            for role in forbidden_roles:
                if role in code:
                    errors.append(f"ui/{rel}:{idx}: hand-rolled `{role}` outside components/")
            if '.role("button")' in code:
                btn_count += 1
            if '.role("checkbox")' in code:
                chk_count += 1
        if btn_count > button_ceiling.get(rel, 0):
            errors.append(f"ui/{rel}: {btn_count} raw .role(\"button\") calls (ceiling {button_ceiling.get(rel, 0)})")
        if chk_count > checkbox_ceiling.get(rel, 0):
            errors.append(f"ui/{rel}: {chk_count} raw .role(\"checkbox\") calls (ceiling {checkbox_ceiling.get(rel, 0)})")

    # 3. Every component module is registered in DESIGN.md, build.py, and component_fsm.py.
    design_md = (ROOT / "design/system/DESIGN.md").read_text(encoding="utf-8")
    build_py = (ROOT / "design/system/build.py").read_text(encoding="utf-8")
    fsm_py = (DESKTOP / "tests/component_fsm.py").read_text(encoding="utf-8")
    for path in sorted(comp_dir.glob("*.rs")):
        if path.stem == "mod":
            continue
        ref = f"components/{path.stem}.rs"
        if ref not in design_md:
            errors.append(f"design/system/DESIGN.md does not declare `{ref}`")
        if ref not in build_py:
            errors.append(f"design/system/build.py does not declare `{ref}`")
        if ref not in fsm_py:
            errors.append(f"desktop/tests/component_fsm.py does not verify `{ref}`")

    # 4. Every Elevation variant is documented in DESIGN.md and tokens.json.
    tokens_lines = prod_lines(UI / "tokens.rs")
    elev_variants: list[str] = []
    for i, line in enumerate(tokens_lines):
        if line.strip().startswith("pub enum Elevation"):
            j = i + 1
            while j < len(tokens_lines) and not tokens_lines[j].strip().startswith("}"):
                code = strip_comment(tokens_lines[j])
                if code and not code.startswith("#"):
                    v = re.match(r"(\w+)", code)
                    if v:
                        elev_variants.append(v.group(1))
                j += 1
            break
    if len(elev_variants) < 7:
        errors.append(f"expected >= 7 Elevation variants, found {elev_variants}")
    elev_sec = design_md.split("## Elevation", 1)[1].split("\n## ", 1)[0] if "## Elevation" in design_md else ""
    shadows = json.loads((ROOT / "design/system/tokens.json").read_text(encoding="utf-8")).get("shadow", [])
    for variant in elev_variants:
        qual = f"Elevation::{variant}"
        if f"`{variant}`" not in elev_sec and qual not in elev_sec:
            errors.append(f"design/system/DESIGN.md `## Elevation` missing `{qual}`")
        if not any(s.get("name", "").startswith("--q-sh-") and qual in s.get("note", "") for s in shadows):
            errors.append(f"design/system/tokens.json `shadow` missing `--q-sh-*` for `{qual}`")

    return errors


def check_hygiene_guardrails() -> list[str]:
    """Keep removed bloat, duplicate types, and dead re-exports from returning."""
    errors: list[str] = []
    desktop_cargo = (DESKTOP / "Cargo.toml").read_text(encoding="utf-8")
    deps_sec = desktop_cargo.split("[dependencies]", 1)[1].split("\n[", 1)[0] if "[dependencies]" in desktop_cargo else ""
    for dep in ("sha2", "hmac", "pbkdf2", "aes-gcm", "rsa", "pulldown-cmark"):
        if re.search(rf"(?m)^\s*{re.escape(dep)}\s*=", deps_sec):
            errors.append(f"desktop/Cargo.toml must not directly depend on tarn-core-only crate `{dep}`")

    comp_mod = UI / "components/mod.rs"
    for idx, line in enumerate(prod_lines(comp_mod), 1):
        if "unused_imports" in strip_comment(line):
            errors.append(f"ui/components/mod.rs:{idx}: do not blanket-allow unused_imports on component re-exports")

    hl_body = "\n".join(prod_lines(UI / "components/highlight.rs"))
    for retired in ("GlassConfig", "DEFAULT_GLASS", "GlassBackdrop"):
        if retired in hl_body:
            errors.append(f"ui/components/highlight.rs: retired glass symbol `{retired}` must not return")

    menu_body = "\n".join(prod_lines(UI / "menu.rs"))
    if "into_component_entries" in menu_body:
        errors.append("ui/menu.rs: alias ui::components::menu types directly instead of converting via into_component_entries")

    return errors


def check_escape_discipline() -> list[str]:
    """Repo-wide Escape discipline: no Key::Escape handler may exclude Shift+Esc."""
    errors: list[str] = []
    for path in walk_rs(SRC):
        rel = path.relative_to(SRC).as_posix()
        for idx, line in enumerate(prod_lines(path), 1):
            code = strip_comment(line)
            if "Key::Escape" in code and ("!ev.mods.shift" in code or "!mods.shift" in code or "!m.shift" in code):
                errors.append(f"src/{rel}:{idx}: Escape handler excludes Shift (allow Shift+Esc): {code}")
    return errors


def check_keymap_toggle_completeness() -> list[str]:
    """Every mode-scoped toggle action in keymap.rs must be wired in keys.rs, layer.rs, and focus.rs."""
    errors: list[str] = []
    keymap_body = "\n".join(prod_lines(SRC / "keymap.rs"))
    declared = sorted(set(re.findall(r'"([a-z]+\.(?:toggle-sidebar|toggle-outline|settings|help|layout))"', keymap_body)))
    if not declared:
        errors.append("src/keymap.rs: failed to extract toggle action IDs")
        return errors

    keys_body = "\n".join(prod_lines(SRC / "keys.rs"))
    layer_body = "\n".join(prod_lines(SRC / "layer.rs"))
    focus_body = "\n".join(prod_lines(SRC / "focus.rs"))

    toggles_layer = layer_body.split("pub fn toggles(", 1)[1] if "pub fn toggles(" in layer_body else ""
    toggles_focus = focus_body.split("fn toggles(", 1)[1].split("impl App", 1)[0] if "fn toggles(" in focus_body else ""

    for aid in declared:
        quoted = f'"{aid}"'
        if quoted not in keys_body:
            errors.append(f"src/keys.rs: missing handler dispatch for keymap action {quoted}")
        if quoted not in toggles_layer:
            errors.append(f"src/layer.rs::toggles: missing toggle mapping for keymap action {quoted}")
        if aid.endswith((".toggle-sidebar", ".toggle-outline")) and quoted not in toggles_focus:
            errors.append(f"src/focus.rs::toggles: missing pane toggle mapping for keymap action {quoted}")
    return errors


def check_modal_and_chrome_contracts() -> list[str]:
    """Repo-wide modal focus-return, symmetric drawer exemptions, and explicit motion springs."""
    errors: list[str] = []
    for path in walk_rs(UI):
        rel = path.relative_to(UI).as_posix()
        for idx, line in enumerate(prod_lines(path), 1):
            code = strip_comment(line)
            if ".modal_tx(" in code and ".focus_return(" not in code:
                errors.append(f"ui/{rel}:{idx}: modal_tx() must chain .focus_return() so closing never drops focus")
            if ".modal_exempt(" in code and ("Drawer::Outline" in code or "Drawer::Sidebar" in code):
                errors.append(f"ui/{rel}:{idx}: modal_exempt() must apply symmetrically to Kind::Drawer(_), not one side")
            if "Transition::opacity()" in code and ".springs(" not in code:
                errors.append(f"ui/{rel}:{idx}: bare Transition::opacity() cross-fades symmetrically (use super::swap() or explicit .springs()): {code}")
    return errors


def check_surface_and_color_contracts() -> list[str]:
    """Repo-wide opaque floating surfaces and palette/role color discipline across all ui/ files."""
    errors: list[str] = []
    hex_color_re = re.compile(r'"#[0-9a-fA-F]{6}(?:[0-9a-fA-F]{2})?"')
    hex_allowed = {"tokens.rs", "canvas.rs", "settings.rs", "preview/code.rs"}
    for path in walk_rs(UI):
        rel = path.relative_to(UI).as_posix()
        if rel == "tokens.rs":
            continue
        for idx, line in enumerate(prod_lines(path), 1):
            code = strip_comment(line)
            if ".backdrop_blur(" in code:
                errors.append(f"ui/{rel}:{idx}: floating surfaces must stay opaque (no .backdrop_blur()): {code}")
            if re.search(r"\bColor::(?:rgb|rgba|from_rgb)\s*\(", code):
                errors.append(f"ui/{rel}:{idx}: raw hardcoded Color::rgb literal outside tokens/roles: {code}")
            if rel not in hex_allowed and not code.startswith("svg!(") and hex_color_re.search(code):
                errors.append(f"ui/{rel}:{idx}: raw hex color string outside palette/roles: {code}")
    return errors


def main() -> int:
    checks = [
        ("no_rust_unit_tests", check_no_rust_unit_tests),
        ("tarn_core_ui_free", check_tarn_core_ui_free),
        ("layer_boundaries", check_layer_boundaries),
        ("ui_guardrails", check_ui_guardrails),
        ("component_contracts", check_component_contracts),
        ("hygiene_guardrails", check_hygiene_guardrails),
        ("escape_key_discipline", check_escape_discipline),
        ("keymap_toggle_completeness", check_keymap_toggle_completeness),
        ("modal_and_chrome_contracts", check_modal_and_chrome_contracts),
        ("surface_and_color_contracts", check_surface_and_color_contracts),
    ]
    failed = 0
    for name, fn in checks:
        errs = fn()
        if errs:
            failed += 1
            print(f"FAIL  {name} ({len(errs)} issues)")
            for e in errs[:25]:
                print(f"  - {e}")
            if len(errs) > 25:
                print(f"  ... and {len(errs) - 25} more")
        else:
            print(f"PASS  {name}")
    print(f"lint: {len(checks) - failed} passed, {failed} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
