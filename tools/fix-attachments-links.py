#!/usr/bin/env python3
"""Rewrite vault-relative `attachments/` links to `Attachments/` in Markdown notes.

Handles:
  - Markdown links and images: `![alt](...attachments/...)`, `[text](...attachments/...)`
  - Wiki links and embeds: `![[attachments/...]]`, `[[attachments/...]]`
  - HTML attributes: `src="...attachments/..."`, `href="...attachments/..."`

Skips hidden directories (`.git`, `.trash`, `.obsidian`, etc.), fenced code blocks,
and prose/inline-code mentions of `attachments/`.
"""

from __future__ import annotations

import argparse
import os
import re
import sys
from pathlib import Path
from urllib.parse import unquote

# Markdown link/image target: ](<optional < > + path + optional title)
MD_LINK_RE = re.compile(
    r"(\]\(\s*)(<?)((?:\.\./|\./)*)attachments/([^\s)>]+)(>?)(\s*(?:\"[^\"]*\"|'[^']*')?\s*\))"
)

# Wiki link/embed target: [[...attachments/...]]
WIKI_LINK_RE = re.compile(
    r"(\[\[)((?:\.\./|\./)*)attachments/([^\]|#]+)((?:[|#][^\]]*)?\]\])"
)

# HTML src="..." or href="..."
HTML_ATTR_RE = re.compile(
    r"""(\b(?:src|href)\s*=\s*)(["'])((?:\.\./|\./)*)attachments/([^"']+)\2"""
)

FENCE_RE = re.compile(r"^\s*(`{3,}|~{3,})")


def resolves_to_vault_attachments(vault_root: Path, note_path: Path, prefix: str) -> bool:
    """True when `prefix + 'Attachments'` from `note_path.parent` resolves to `vault_root/Attachments`."""
    resolved = os.path.normpath(str(note_path.parent / f"{prefix}Attachments"))
    expected = os.path.normpath(str(vault_root / "Attachments"))
    return resolved == expected


def rewrite_text(vault_root: Path, note_path: Path, text: str) -> tuple[str, list[tuple[int, str, str]]]:
    changes: list[tuple[int, str, str]] = []
    out_lines: list[str] = []
    in_fence = False
    fence_char = ""
    fence_len = 0

    for lineno, line in enumerate(text.splitlines(keepends=True), start=1):
        m_fence = FENCE_RE.match(line)
        if m_fence:
            marker = m_fence.group(1)
            if not in_fence:
                in_fence = True
                fence_char = marker[0]
                fence_len = len(marker)
            elif marker[0] == fence_char and len(marker) >= fence_len:
                in_fence = False
            out_lines.append(line)
            continue

        if in_fence:
            out_lines.append(line)
            continue

        new_line = line

        def sub_md(m: re.Match[str]) -> str:
            prefix = m.group(3)
            if not resolves_to_vault_attachments(vault_root, note_path, prefix):
                return m.group(0)
            old = f"{prefix}attachments/{m.group(4)}"
            new = f"{prefix}Attachments/{m.group(4)}"
            changes.append((lineno, old, new))
            return f"{m.group(1)}{m.group(2)}{new}{m.group(5)}{m.group(6)}"

        def sub_wiki(m: re.Match[str]) -> str:
            prefix = m.group(2)
            if not resolves_to_vault_attachments(vault_root, note_path, prefix):
                return m.group(0)
            old = f"{prefix}attachments/{m.group(3)}"
            new = f"{prefix}Attachments/{m.group(3)}"
            changes.append((lineno, old, new))
            return f"{m.group(1)}{new}{m.group(4)}"

        def sub_html(m: re.Match[str]) -> str:
            prefix = m.group(3)
            if not resolves_to_vault_attachments(vault_root, note_path, prefix):
                return m.group(0)
            old = f"{prefix}attachments/{m.group(4)}"
            new = f"{prefix}Attachments/{m.group(4)}"
            changes.append((lineno, old, new))
            return f"{m.group(1)}{m.group(2)}{new}{m.group(2)}"

        new_line = MD_LINK_RE.sub(sub_md, new_line)
        new_line = WIKI_LINK_RE.sub(sub_wiki, new_line)
        new_line = HTML_ATTR_RE.sub(sub_html, new_line)
        out_lines.append(new_line)

    return "".join(out_lines), changes


def iter_notes(vault_root: Path):
    for root, dirs, files in os.walk(vault_root):
        dirs[:] = sorted(d for d in dirs if not d.startswith(".") and d != "node_modules")
        for name in sorted(files):
            if name.lower().endswith(".md"):
                yield Path(root) / name


def main() -> int:
    ap = argparse.ArgumentParser(description="Rewrite attachments/ links to Attachments/ in a Tarn vault.")
    ap.add_argument("vault", type=Path, help="Path to the vault root directory")
    ap.add_argument("--dry-run", action="store_true", help="Report changes without writing files")
    args = ap.parse_args()

    vault_root = args.vault.expanduser().resolve()
    if not vault_root.is_dir():
        print(f"error: vault not found: {vault_root}", file=sys.stderr)
        return 1

    att_dir = vault_root / "Attachments"
    files_changed = 0
    total_links = 0
    missing_targets: list[tuple[str, int, str]] = []

    for note in iter_notes(vault_root):
        raw = note.read_text(encoding="utf-8")
        updated, changes = rewrite_text(vault_root, note, raw)
        if not changes:
            continue
        files_changed += 1
        total_links += len(changes)
        rel_note = note.relative_to(vault_root)
        print(f"{rel_note}: {len(changes)} link(s)")
        for lineno, old, new in changes:
            print(f"  L{lineno}: {old} -> {new}")
            # Check target file existence (strip optional #fragment / ?query)
            target_rel = unquote(new.split("#", 1)[0].split("?", 1)[0])
            target_path = Path(os.path.normpath(str(note.parent / target_rel)))
            if att_dir.is_dir() and not target_path.exists():
                missing_targets.append((str(rel_note), lineno, target_rel))
        if not args.dry_run:
            note.write_text(updated, encoding="utf-8")

    mode = "DRY RUN" if args.dry_run else "UPDATED"
    print(f"\n[{mode}] {total_links} link(s) across {files_changed} file(s) in {vault_root}")
    if missing_targets:
        print(f"Warning: {len(missing_targets)} rewritten link(s) have no file on disk:")
        for rel_note, lineno, target in missing_targets:
            print(f"  {rel_note}:{lineno} -> {target}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
