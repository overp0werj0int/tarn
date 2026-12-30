#!/usr/bin/env python3
"""Self-contained end-to-end eval for Tarn's agent surface (P-ENG-02).

Exercises the compiled `tarn` binary against an isolated temporary vault and
`TARN_STATE` file (never touching the user's notes or settings):
  - Thin CLI: ls, outline, read --section, search, edit (--dry-run, --section,
    --expect-rev, stale_rev, stale_section), move (--dry-run, wikilink rewrite)
  - Locked-note refusal across outline, read, edit, and move
  - Strictly validated navigation-only `tarn://open?doc=...&heading=...` links
  - MCP JSON-RPC stdio round-trip (`tarn mcp --folder <vault>`)
"""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


REPO_ROOT = Path(__file__).resolve().parents[2]
LOCKED_NOTE_BODY = (
    "%QUIRE-LOCKED-NOTE v1 pbkdf2-sha256 600000 AAAA\n\n"
    "This note is locked with a password. Open it in Tarn to read it.\n\n"
    "BBBB\n"
)


def find_binary(explicit: str | None, prefer_fast: bool) -> Path:
    if explicit:
        p = Path(explicit).expanduser().resolve()
        if p.is_file():
            return p
        raise SystemExit(f"tarn binary not found at --bin {p}")

    candidates = [
        REPO_ROOT / "desktop/target/fast/tarn",
        REPO_ROOT / "desktop/target/debug/tarn",
        REPO_ROOT / "desktop/target/release/tarn",
    ]
    if not prefer_fast:
        # Prefer newest existing build among fast/debug/release so `./dev build` works out of the box.
        existing = [c for c in candidates if c.is_file()]
        if existing:
            return max(existing, key=lambda c: c.stat().st_mtime)
    else:
        if candidates[0].is_file():
            return candidates[0]

    for c in candidates:
        if c.is_file():
            return c
    which = shutil.which("tarn")
    if which:
        return Path(which)
    raise SystemExit(
        "No compiled `tarn` binary found. Build one first with `cd desktop && ./dev build`."
    )


def run_cli(
    binary: Path, args: list[str], env: dict[str, str], stdin_text: str | None = None
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [str(binary), *args],
        input=stdin_text,
        text=True,
        capture_output=True,
        env=env,
        timeout=30,
        check=False,
    )


def assert_eq(actual, expected, label: str) -> None:
    if actual != expected:
        raise AssertionError(f"{label}: expected {expected!r}, got {actual!r}")


def assert_true(cond: bool, label: str) -> None:
    if not cond:
        raise AssertionError(label)


def seed_vault(vault: Path) -> None:
    (vault / "Drafts").mkdir(parents=True, exist_ok=True)
    (vault / "Drafts/Plan.md").write_text(
        "---\n"
        "title: Launch Plan\n"
        "tags: [release, agents]\n"
        "---\n\n"
        "# Launch Plan\n"
        "Top-level summary.\n\n"
        "## Goals\n"
        "- Fast edits\n"
        "- Safe links\n\n"
        "### Section Refs\n"
        "Address blocks by #id~hash.\n\n"
        "## Risks\n"
        "Stale writes overwrite human edits.\n",
        encoding="utf-8",
    )
    (vault / "Index.md").write_text(
        "# Index\n\n"
        "Track [[Drafts/Plan#Goals|launch goals]] and [[Plan]] #ops.\n",
        encoding="utf-8",
    )
    (vault / "Locked.md").write_text(LOCKED_NOTE_BODY, encoding="utf-8")


def write_mcp_state(state_path: Path, vault: Path) -> None:
    state = {
        "vaults": [{"name": vault.name, "path": str(vault)}],
        "last": str(vault),
        "settings": {
            "update_links": True,
            "mcp": {
                "enabled": True,
                "transport": "stdio",
                "access": "write",
                "confirm": False,
                "hidden": [],
                "tools": {
                    "list_notes": True,
                    "outline_note": True,
                    "read_note": True,
                    "search_notes": True,
                    "get_backlinks": True,
                    "create_note": True,
                    "update_note": True,
                    "rename_note": True,
                    "move_note": True,
                    "delete_note": True,
                },
            },
        },
    }
    state_path.write_text(json.dumps(state, indent=2), encoding="utf-8")


def run_eval(binary: Path) -> list[str]:
    passed: list[str] = []
    with tempfile.TemporaryDirectory(prefix="tarn-agent-eval-") as td:
        base = Path(td)
        vault = base / "Notes"
        vault.mkdir()
        seed_vault(vault)
        state_path = base / "state.json"
        write_mcp_state(state_path, vault)

        env = os.environ.copy()
        env["TARN_STATE"] = str(state_path)
        env.pop("TARN_FOLDER", None)

        # 1. `tarn ls`
        p = run_cli(binary, ["ls", "--folder", str(vault), "--json"], env)
        assert_eq(p.returncode, 0, f"tarn ls failed: {p.stderr}")
        ls_data = json.loads(p.stdout)
        assert_eq(ls_data["notes"], ["Drafts/Plan.md", "Index.md", "Locked.md"], "ls notes")
        assert_eq(ls_data["folders"], ["Drafts"], "ls folders")
        passed.append("cli: ls")

        # 2. `tarn outline`
        p = run_cli(binary, ["outline", "Drafts/Plan.md", "--folder", str(vault), "--json"], env)
        assert_eq(p.returncode, 0, f"tarn outline failed: {p.stderr}")
        outline = json.loads(p.stdout)
        rev1 = outline["rev"]
        assert_eq(len(rev1), 12, "outline rev length")
        secs = outline["sections"]
        assert_eq([s["id"] for s in secs], ["#1", "#1.1", "#1.1.1", "#1.2"], "outline hierarchy")
        sec_ref = secs[2]["ref"]
        assert_true(sec_ref.startswith("#1.1.1~") and len(sec_ref) == len("#1.1.1~") + 4, f"bad ref {sec_ref}")
        passed.append("cli: outline (hierarchical refs + fingerprints)")

        # 3. `tarn read --section` (valid ref, heading name, and tampered fingerprint)
        p = run_cli(binary, ["read", "Drafts/Plan.md", "--section", sec_ref, "--folder", str(vault), "--json"], env)
        assert_eq(p.returncode, 0, f"tarn read --section failed: {p.stderr}")
        sec_read = json.loads(p.stdout)
        assert_eq(sec_read["content"], "### Section Refs\nAddress blocks by #id~hash.", "section content")
        assert_eq(sec_read["section_ref"], sec_ref, "section_ref echoed")

        p_name = run_cli(binary, ["read", "Drafts/Plan.md", "--section", "Risks", "--folder", str(vault)], env)
        assert_eq(p_name.returncode, 0, f"tarn read by heading failed: {p_name.stderr}")
        assert_true("Stale writes overwrite human edits." in p_name.stdout, f"unexpected heading read: {p_name.stdout}")

        p_bad = run_cli(binary, ["read", "Drafts/Plan.md", "--section", "#1.1.1~0000", "--folder", str(vault), "--json"], env)
        assert_true(p_bad.returncode != 0, "tampered section fingerprint must fail")
        assert_eq(json.loads(p_bad.stderr)["error"], "stale_section", "stale_section error code")
        passed.append("cli: read --section (ref, title, stale_section guard)")

        # 4. `tarn search`
        p = run_cli(binary, ["search", "#ops", "--folder", str(vault), "--json"], env)
        assert_eq(p.returncode, 0, f"tarn search failed: {p.stderr}")
        s_data = json.loads(p.stdout)
        assert_eq([m["path"] for m in s_data["matches"]], ["Index.md"], "search #ops matches")
        p_lock_search = run_cli(binary, ["search", "pbkdf2", "--folder", str(vault), "--json"], env)
        assert_eq(p_lock_search.returncode, 0, "search locked keyword")
        assert_eq(json.loads(p_lock_search.stdout)["matches"], [], "locked note must not appear in search")
        passed.append("cli: search (tag + locked-note skip)")

        # 5. `tarn edit --dry-run` (unified diff, disk untouched)
        before_plan = (vault / "Drafts/Plan.md").read_text(encoding="utf-8")
        new_sec = "### Section Refs\nAddress blocks by #id~hash with rev guard."
        p = run_cli(
            binary,
            [
                "edit",
                "Drafts/Plan.md",
                "--section",
                sec_ref,
                "--expect-rev",
                rev1,
                "--content",
                new_sec,
                "--dry-run",
                "--folder",
                str(vault),
                "--json",
            ],
            env,
        )
        assert_eq(p.returncode, 0, f"tarn edit --dry-run failed: {p.stderr}")
        dry_edit = json.loads(p.stdout)
        assert_eq(dry_edit["dry_run"], True, "dry_run flag")
        assert_true("-Address blocks by #id~hash." in dry_edit["diff"], f"missing - line in diff: {dry_edit['diff']}")
        assert_true("+Address blocks by #id~hash with rev guard." in dry_edit["diff"], f"missing + line in diff: {dry_edit['diff']}")
        assert_eq((vault / "Drafts/Plan.md").read_text(encoding="utf-8"), before_plan, "dry_run must leave disk untouched")
        passed.append("cli: edit --dry-run (unified diff, zero disk writes)")

        # 6. `tarn edit` real section edit + stale_rev + stale_section guards
        p = run_cli(
            binary,
            [
                "edit",
                "Drafts/Plan.md",
                "--section",
                sec_ref,
                "--expect-rev",
                rev1,
                "--content",
                new_sec,
                "--folder",
                str(vault),
                "--json",
            ],
            env,
        )
        assert_eq(p.returncode, 0, f"tarn edit failed: {p.stderr}")
        edit_res = json.loads(p.stdout)
        rev2 = edit_res["rev"]
        assert_true(rev2 != rev1, "rev must advance after edit")
        updated_plan = (vault / "Drafts/Plan.md").read_text(encoding="utf-8")
        assert_true("Address blocks by #id~hash with rev guard." in updated_plan, "section edit persisted")
        assert_true("## Risks\nStale writes overwrite human edits.\n" in updated_plan, "neighboring section preserved")

        p_stale = run_cli(
            binary,
            ["edit", "Drafts/Plan.md", "--expect-rev", rev1, "--content", "clobber", "--folder", str(vault), "--json"],
            env,
        )
        assert_true(p_stale.returncode != 0, "stale expect-rev must fail")
        assert_eq(json.loads(p_stale.stderr)["error"], "stale_rev", "stale_rev error code")
        assert_eq((vault / "Drafts/Plan.md").read_text(encoding="utf-8"), updated_plan, "stale edit must not touch disk")
        passed.append("cli: edit --section --expect-rev + stale_rev refusal")

        # 7. `tarn move --dry-run` and real `tarn move` with wikilink rewrite
        p_mv_dry = run_cli(
            binary,
            ["move", "Drafts/Plan.md", "Archive/Roadmap.md", "--expect-rev", rev2, "--dry-run", "--folder", str(vault), "--json"],
            env,
        )
        assert_eq(p_mv_dry.returncode, 0, f"tarn move --dry-run failed: {p_mv_dry.stderr}")
        mv_dry = json.loads(p_mv_dry.stdout)
        assert_eq(mv_dry["dry_run"], True, "move dry_run flag")
        assert_eq(mv_dry["updated_links"], 1, "move dry_run updated_links count")
        assert_true("[[Archive/Roadmap#Goals|launch goals]]" in mv_dry["diff"], f"unexpected move diff: {mv_dry['diff']}")
        assert_true((vault / "Drafts/Plan.md").is_file() and not (vault / "Archive/Roadmap.md").exists(), "move dry_run must not move file")

        p_mv = run_cli(
            binary,
            ["move", "Drafts/Plan.md", "Archive/Roadmap.md", "--expect-rev", rev2, "--folder", str(vault), "--json"],
            env,
        )
        assert_eq(p_mv.returncode, 0, f"tarn move failed: {p_mv.stderr}")
        assert_true(not (vault / "Drafts/Plan.md").exists() and (vault / "Archive/Roadmap.md").is_file(), "file moved")
        idx_text = (vault / "Index.md").read_text(encoding="utf-8")
        assert_true("[[Archive/Roadmap#Goals|launch goals]]" in idx_text, f"path-qualified wikilink rewritten: {idx_text}")
        assert_true("[[Roadmap]]" in idx_text, f"bare wikilink rewritten: {idx_text}")
        stray_tmp = [x for x in vault.rglob("*tarn-tmp*")]
        assert_eq(stray_tmp, [], "no .tarn-tmp leftovers")
        passed.append("cli: move --dry-run + atomic wikilink rewrite")

        # 8. Locked-note refusal across CLI subcommands
        for cmd in [
            ["outline", "Locked.md", "--folder", str(vault)],
            ["read", "Locked.md", "--folder", str(vault)],
            ["edit", "Locked.md", "--content", "nope", "--folder", str(vault)],
            ["move", "Locked.md", "Archive/Locked.md", "--folder", str(vault)],
        ]:
            pr = run_cli(binary, cmd, env)
            assert_true(pr.returncode != 0, f"locked note must fail for {cmd}")
            assert_true("password-locked" in pr.stderr, f"expected lock message for {cmd}, got {pr.stderr!r}")
        passed.append("cli: locked-note refusal (outline/read/edit/move)")

        # 9. Strictly validated `tarn://` deep links via `tarn open --dry-run`
        p_ok = run_cli(
            binary,
            ["open", "tarn://open?doc=Archive/Roadmap.md&heading=Goals", "--dry-run", "--json"],
            env,
        )
        assert_eq(p_ok.returncode, 0, f"valid tarn:// open failed: {p_ok.stderr}")
        open_res = json.loads(p_ok.stdout)
        assert_eq(open_res["note"], "Archive/Roadmap.md", "deep link note")
        assert_eq(open_res["heading"], "Goals", "deep link heading")

        bad_uris = [
            "tarn://open?doc=../etc/passwd",
            "tarn://open?doc=Archive/%2e%2e/secret.md",
            "tarn://open?doc=/etc/passwd",
            "tarn://open?doc=.git/config",
            "tarn://delete?doc=Archive/Roadmap.md",
            "tarn://open?doc=Archive/Roadmap.md&content=pwn",
            "tarn://open?doc=Archive/Roadmap.md&mode=replace",
        ]
        for uri in bad_uris:
            p_rej = run_cli(binary, ["open", uri, "--dry-run"], env)
            assert_true(p_rej.returncode != 0, f"unsafe URI must be rejected by `tarn open`: {uri}")
            p_direct = run_cli(binary, [uri], env)
            assert_true(p_direct.returncode != 0, f"unsafe URI must be rejected directly: {uri}")

        # Standalone .md file outside known vaults must resolve to isolated Note mode (not its whole parent folder)
        solo_dir = base / "StandaloneOutside"
        solo_dir.mkdir()
        solo_file = solo_dir / "Solo.md"
        solo_file.write_text("# Solo\n", encoding="utf-8")
        (solo_dir / "Sibling.md").write_text("# Sibling\n", encoding="utf-8")
        p_solo = run_cli(binary, ["open", str(solo_file), "--dry-run", "--json"], env)
        assert_eq(p_solo.returncode, 0, f"standalone open --dry-run failed: {p_solo.stderr}")
        solo_res = json.loads(p_solo.stdout)
        assert_eq(solo_res.get("kind"), "note", f"standalone file outside known folders must open as note: {solo_res}")
        passed.append("cli: tarn:// navigation-only URI validation + standalone Note-mode target")

        # 10. MCP JSON-RPC stdio round-trip (`tarn mcp --folder <vault>`)
        mcp_requests = [
            {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}},
            {"jsonrpc": "2.0", "id": 2, "method": "tools/list"},
            {"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "outline_note", "arguments": {"path": "Archive/Roadmap.md"}}},
        ]
        stdin_payload = "\n".join(json.dumps(m) for m in mcp_requests) + "\n"
        p_mcp = run_cli(binary, ["mcp", "--folder", str(vault)], env, stdin_text=stdin_payload)
        assert_eq(p_mcp.returncode, 0, f"tarn mcp failed: {p_mcp.stderr}")
        replies = [json.loads(line) for line in p_mcp.stdout.splitlines() if line.strip()]
        assert_eq(len(replies), 3, f"expected 3 MCP replies, got {len(replies)}")
        tool_names = {t["name"] for t in replies[1]["result"]["tools"]}
        for required in ("outline_note", "read_note", "update_note", "move_note"):
            assert_true(required in tool_names, f"MCP tools/list missing {required}")
        mcp_outline = replies[2]["result"]["structuredContent"]
        mcp_rev = mcp_outline["rev"]
        risks_ref = mcp_outline["sections"][3]["ref"]

        # Second stdio session: section read, dry_run edit, real edit, move back, locked refusal
        mcp_requests2 = [
            {"jsonrpc": "2.0", "id": 10, "method": "tools/call", "params": {"name": "read_note", "arguments": {"path": "Archive/Roadmap.md", "ref": risks_ref}}},
            {"jsonrpc": "2.0", "id": 11, "method": "tools/call", "params": {"name": "update_note", "arguments": {"path": "Archive/Roadmap.md", "section": risks_ref, "content": "## Risks\nMitigated by rev guard.", "expect_rev": mcp_rev, "dry_run": True}}},
            {"jsonrpc": "2.0", "id": 12, "method": "tools/call", "params": {"name": "update_note", "arguments": {"path": "Archive/Roadmap.md", "section": risks_ref, "content": "## Risks\nMitigated by rev guard.", "expect_rev": mcp_rev}}},
            {"jsonrpc": "2.0", "id": 13, "method": "tools/call", "params": {"name": "update_note", "arguments": {"path": "Archive/Roadmap.md", "content": "clobber", "expect_rev": mcp_rev}}},
            {"jsonrpc": "2.0", "id": 14, "method": "tools/call", "params": {"name": "move_note", "arguments": {"path": "Archive/Roadmap.md", "to": "Docs/Ship.md"}}},
            {"jsonrpc": "2.0", "id": 15, "method": "tools/call", "params": {"name": "outline_note", "arguments": {"path": "Locked.md"}}},
        ]
        p_mcp2 = run_cli(
            binary,
            ["mcp", "--folder", str(vault)],
            env,
            stdin_text="\n".join(json.dumps(m) for m in mcp_requests2) + "\n",
        )
        assert_eq(p_mcp2.returncode, 0, f"tarn mcp round 2 failed: {p_mcp2.stderr}")
        r2 = {m["id"]: m["result"] for m in (json.loads(line) for line in p_mcp2.stdout.splitlines() if line.strip())}
        assert_eq(r2[10]["structuredContent"]["section_ref"], risks_ref, "MCP read_note section_ref")
        assert_eq(r2[11]["structuredContent"]["dry_run"], True, "MCP update_note dry_run")
        assert_true("+Mitigated by rev guard." in r2[11]["structuredContent"]["diff"], "MCP dry_run diff")
        assert_true(not r2[12].get("isError"), f"MCP real update failed: {r2[12]}")
        assert_eq(r2[13]["isError"], True, "MCP stale_rev must error")
        assert_eq(r2[13]["structuredContent"]["error"], "stale_rev", "MCP stale_rev code")
        assert_true(not r2[14].get("isError"), f"MCP move_note failed: {r2[14]}")
        assert_true((vault / "Docs/Ship.md").is_file() and not (vault / "Archive/Roadmap.md").exists(), "MCP moved file")
        idx_after = (vault / "Index.md").read_text(encoding="utf-8")
        assert_true("[[Docs/Ship#Goals|launch goals]]" in idx_after and "[[Ship]]" in idx_after, f"MCP move wikilink rewrite: {idx_after}")
        assert_eq(r2[15]["isError"], True, "MCP outline_note must refuse locked note")
        passed.append("mcp: stdio JSON-RPC round-trip (outline/read/update/dry_run/stale_rev/move/lock)")

        # 11. MCP security & boundary matrix: symlinks, node_modules, hidden folders,
        # locked-note rename_note, and legacy `confirm: true` write compatibility.
        outside_secret = base / "outside-secret.md"
        outside_secret.write_text("# Top Secret\nDo not leak.\n", encoding="utf-8")
        outside_dir = base / "outside-dir"
        outside_dir.mkdir()
        (outside_dir / "escape.md").write_text("# Escaped\n", encoding="utf-8")
        os.symlink(outside_secret, vault / "sym-escape.md")
        os.symlink(outside_dir, vault / "sym-dir")
        (vault / "node_modules" / "pkg").mkdir(parents=True)
        (vault / "node_modules" / "pkg" / "README.md").write_text("# Dep\n", encoding="utf-8")
        (vault / "Secret").mkdir(exist_ok=True)
        (vault / "Secret" / "Hidden.md").write_text("# Hidden\n", encoding="utf-8")

        # Update state with hidden folder + legacy `confirm: true` (must still allow write)
        sec_state = json.loads(state_path.read_text(encoding="utf-8"))
        sec_state["settings"]["mcp"]["hidden"] = ["Secret"]
        sec_state["settings"]["mcp"]["confirm"] = True
        state_path.write_text(json.dumps(sec_state, indent=2), encoding="utf-8")

        mcp_sec_reqs = [
            {"jsonrpc": "2.0", "id": 20, "method": "tools/call", "params": {"name": "read_note", "arguments": {"path": "sym-escape.md"}}},
            {"jsonrpc": "2.0", "id": 21, "method": "tools/call", "params": {"name": "create_note", "arguments": {"path": "sym-dir/pwn.md", "content": "x"}}},
            {"jsonrpc": "2.0", "id": 22, "method": "tools/call", "params": {"name": "read_note", "arguments": {"path": "node_modules/pkg/README.md"}}},
            {"jsonrpc": "2.0", "id": 23, "method": "tools/call", "params": {"name": "create_note", "arguments": {"path": "node_modules/pkg/new.md", "content": "x"}}},
            {"jsonrpc": "2.0", "id": 24, "method": "tools/call", "params": {"name": "create_note", "arguments": {"path": "Secret/new.md", "content": "x"}}},
            {"jsonrpc": "2.0", "id": 25, "method": "tools/call", "params": {"name": "move_note", "arguments": {"path": "Index.md", "to": "Secret/Index.md"}}},
            {"jsonrpc": "2.0", "id": 26, "method": "tools/call", "params": {"name": "rename_note", "arguments": {"path": "Locked.md", "new_name": "Unlocked"}}},
            {"jsonrpc": "2.0", "id": 27, "method": "tools/call", "params": {"name": "create_note", "arguments": {"path": "AllowedWrite.md", "content": "# Works with legacy confirm:true\n"}}},
        ]
        p_sec = run_cli(
            binary,
            ["mcp", "--folder", str(vault)],
            env,
            stdin_text="\n".join(json.dumps(m) for m in mcp_sec_reqs) + "\n",
        )
        assert_eq(p_sec.returncode, 0, f"tarn mcp security matrix failed: {p_sec.stderr}")
        r_sec = {m["id"]: m["result"] for m in (json.loads(line) for line in p_sec.stdout.splitlines() if line.strip())}
        for rid, label, needle in [
            (20, "MCP read_note must block symlink escape", ""),
            (21, "MCP create_note must block symlinked parent directory", ""),
            (22, "MCP read_note must block node_modules", ""),
            (23, "MCP create_note must block node_modules", ""),
            (24, "MCP create_note must block hidden folder", "hidden"),
            (25, "MCP move_note must block hidden folder target", "hidden"),
            (26, "MCP rename_note must refuse locked note", "locked"),
        ]:
            assert_eq(r_sec[rid].get("isError"), True, f"{label}: {r_sec[rid]}")
            if needle:
                msg = json.dumps(r_sec[rid]).lower()
                assert_true(needle in msg, f"{label} expected {needle!r} in error: {msg}")
        assert_true(not (outside_dir / "pwn.md").exists(), "symlink escape write must not touch outside dir")
        assert_true(not (vault / "Secret" / "new.md").exists(), "hidden folder create must not write")
        assert_true((vault / "Locked.md").is_file() and not (vault / "Unlocked.md").exists(), "locked note must not be renamed")
        assert_true(not r_sec[27].get("isError"), f"legacy confirm:true must not block write access: {r_sec[27]}")
        assert_true((vault / "AllowedWrite.md").is_file(), "AllowedWrite.md created")
        passed.append("mcp: security & boundary matrix (symlinks/node_modules/hidden/locked-rename/confirm)")

    return passed


def main() -> int:
    parser = argparse.ArgumentParser(description="Run Tarn agent CLI + MCP eval suite.")
    parser.add_argument("--bin", dest="binary", help="Explicit path to the tarn binary")
    parser.add_argument("--fast", action="store_true", help="Prefer desktop/target/fast/tarn")
    args = parser.parse_args()

    binary = find_binary(args.binary, args.fast)
    print(f"Using binary: {binary}")
    passed = run_eval(binary)
    for item in passed:
        print(f"  PASS  {item}")
    print(f"\nAll {len(passed)} agent-eval checks passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
