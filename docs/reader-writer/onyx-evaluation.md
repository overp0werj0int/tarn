# Evaluation of `kennethreitz/onyx` typography and Markdown linter ideas

This note audits `kennethreitz/onyx` at commit `90ce9fa03444` (2026-11-30) for proposal `P-ENG-06`. It extracts concrete, non-bloated ideas for Tarn's desktop reader and editor, grounded in Tarn's current Rust and Rune codebase, and records what Tarn should adopt, defer, or skip.

## Scope and exclusions

Onyx is a native macOS app built in Swift (`OnyxCore` and `Onyx`) with a WKWebView reader (`Resources/web/reader.js`, `reader.css`, `typeset.js`, `typeset.css`). Tarn renders directly to the GPU through Rune (`overp0werj0int/rune` at `1689a89`), parses Markdown with `pulldown-cmark` into `desktop/src/blocks.rs`, virtualizes Preview rows in `desktop/src/ui/preview.rs`, and writes notes through a background `Writer` thread in `desktop/src/vault.rs`.

Because of that split, this audit skips every macOS-only and WebView-specific subsystem in Onyx. Excluded areas include WKWebView DOM post-processing, `NotePrinter` WebKit PDF pagination, Safari and Share extensions, `AVSpeechSynthesizer` Read Aloud, `SFSpeechRecognizer` audio recording, `JavaScriptCore` DataviewJS, and Obsidian Sync wire sync.

## Summary of verdicts

| Onyx area | Onyx source | Verdict | Tarn follow-up |
| --- | --- | --- | --- |
| Collision-free margin sidenotes and `{-}` unnumbered notes | `Resources/web/reader.js`, `reader.css` | Adopt | `P-PRV-08` |
| Typographic ties (`\u{00A0}`), compact non-breaking table tokens, and `set_pretty_wrap` | `Resources/web/typeset.js`, `typeset.css` | Adopt | `P-PRV-09` |
| Built-in one-undo Markdown linter, folder preview, and opt-in lint-on-save | `Sources/OnyxCore/Linter.swift`, `Sources/Onyx/Linting.swift` | Adopt | `P-MD-09` |
| True OpenType small caps (`c2sc` and `smcp`) and old-style figures (`onum`) | `Resources/web/typeset.js`, `typeset.css` | Defer | Blocked on Rune `Span` features and font GSUB tables |
| Automatic dictionary hyphenation and justified prose | `Resources/web/typeset.css`, `typeset.js` | Defer | Blocked on Rune and Parley soft-hyphen glyph emission |
| Faux scaled-down small caps, drop caps, optical quote push and pull spans, numbered figure captions, bundled OpenDyslexic | `Resources/web/typeset.js`, `typeset.css` | Skip | Already superseded or out of character for Tarn |

## 1. Typeset reading and typography

### Collision-free margin sidenotes (adopt as `P-PRV-08`)

Onyx converts footnote references into right-margin `<aside class="sidenote">` notes when the viewport is at least `1120 px` wide (`Resources/web/reader.js`, `sidenotes` and `layoutSidenotes`). Each note targets its citation's vertical position and shifts down only enough to keep an `8 px` gap below the previous note. Onyx also recognizes a leading `{-}` inside a footnote body (`[^n]: {-} note text`) as an unnumbered margin note, while keeping numbered citations contiguous (`1, 2, 3`). On narrow viewports, notes collapse behind a tap and leave the reading column centered.

Tarn already ships in-place footnote and wikilink bloom cards (`P-PRV-05`, `desktop/src/ui/preview.rs::bloom_card` and `desktop/src/reader.rs::bloom_content`) and gathers definitions in `desktop/src/blocks.rs::Kind::Footnotes` with `fnref-N-M` anchors. Margin sidenotes pair directly with `P-PRV-05` on wide screens:

- Layout geometry fits `desktop/src/page.rs::column` and `desktop/src/ui/preview.rs::page`. `preview.rs` already computes `right_free = (doc_w - col_geom.gutter - col_geom.width).max(0.0)` and reports laid-out row rectangles into `reader::PageMap` via `App::row_laid_out`.
- Because `ui/preview.rs` virtualizes blocks with `virtual_rows`, Tarn cannot use CSS floats. Instead, when margin sidenotes are enabled and `right_free` holds a margin lane (`>= 260 pt` at readable measure, disabled in `wide` 100-character measure or narrow viewports), Preview can place visible citations' notes in a right-margin overlay lane anchored to each block's `PageMap` `y` coordinate.
- A pure stacking function `pack_sidenotes(anchors: &[(f32, f32)], gap: f32) -> Vec<f32>` enforces the `8 pt` minimum gap deterministically and can be unit-tested without a GPU.
- `desktop/src/blocks.rs` can strip a leading `{-}` in footnote definitions into `Footnote::unnumbered: bool`, renumbering only numbered citations while degrading cleanly to a normal footnote in other Markdown apps.
- Keep margin sidenotes opt-in (`Settings::margin_sidenotes`, default `false`) in **Settings** under **Appearance** so existing `1400 px` omarky parity baselines (`docs/reader-writer/tools/parity.py`, `BLK-80` to `BLK-84`) stay unchanged unless enabled. When a note is visible in the right margin, suppress the duplicate hover bloom for that citation and fall back to `P-PRV-05` blooms whenever the margin lane is hidden.

### Micro-typography polish (adopt as `P-PRV-09`)

Three small typography ideas from Onyx translate cleanly to Tarn with zero new dependencies and zero Rune fork changes:

1. **Typographic ties (`\u{00A0}`).** `typeset.js::tie` replaces spaces with non-breaking spaces after short single-letter words (`a`, `I`), common abbreviations (`Dr.`, `Mr.`, `Mrs.`, `Ms.`, `St.`, `No.`, `vol.`, `ch.`, `p.`, `pp.`, `fig.`, `cf.`, `vs.`, `§`, `¶`), and between numbers and short units (`100 ms`, `50 %`, `12 GB`). Tarn already runs `desktop/src/blocks.rs::typographer` strictly on `Run::plain()` runs (`PAGE-81`), which guarantees inline code, links, raw HTML, and tags are untouched. Adding conservative ties there prevents awkward line endings at negligible cost.
2. **Non-breaking dates and compact tokens in tables.** `typeset.js::isCompact` keeps ISO dates (`YYYY-MM-DD`) and short whitespace-free tokens on one line inside narrow table cells. Tarn already ships auto-numeric tabular columns (`blocks.rs::Table::numeric`, `ui/preview/table.rs::style_of` with `"'tnum' 1"`), proportional column minimums (`page::table_widths`), sticky headers, and `El::scroll_fade` (`P-PRV-04`). Rune already exposes `El::no_wrap_range` (`crates/rune/src/el/text/wrap.rs`), so `desktop/src/ui/preview/table.rs` can mark ISO date ranges non-breaking without inserting non-breaking characters into copied cell text.
3. **Pretty ragged-right wrapping (`rune::text::set_pretty_wrap`).** Onyx sets `text-wrap: pretty` to eliminate single-word last lines ("runts"). Inspecting Tarn's pinned Rune revision (`1689a89`, `crates/rune-text/src/layout/pretty.rs`) shows Rune already implements Chromium's `ScoreLineBreaker` behind `rune::text::set_pretty_wrap(true)`. Tarn does not call it anywhere in `desktop/src/`. It leaves line counts unchanged and automatically skips monospace, editors, justified text, and indented blocks. Because `PRETTY` is a process-wide atomic read before layout caching, `P-PRV-09` must verify it against `docs/reader-writer/tools/parity.py` and keep a clean gate if any parity golden shifts.

### Small caps and old-style figures (defer true OpenType, skip faux scaling)

Onyx applies true small caps (`smcp` and `c2sc`) to acronyms of two or more capital letters (skipping Roman numerals and three-word all-caps runs) and enables old-style figures (`onum`) in prose while keeping lining tabular figures (`tnum`) in tables (`typeset.js:42-55`, `typeset.css:35-42`, `91-106`).

Inspecting Tarn's real fonts and Rune's text engine reveals two hard blockers today:

1. **No bundled Tarn prose font contains `smcp`, `c2sc`, or `onum` GSUB tables.** Direct binary table inspection of `assets/fonts/` confirms:
   - `iAWriterQuattroS-Regular.ttf`: `aalt, ccmp, dnom, frac, numr, ordn, salt, sinf, ss01-ss05, sups, zero`
   - `Newsreader-VF.ttf`: `case, liga, locl, ordn, pnum, rvrn, sups, tnum`
   - `InstrumentSans-VF.ttf`: `aalt, case, ccmp, liga, locl, ordn, pnum, ss01-ss12, tnum`
   - `InterVariable.ttf`: `aalt, calt, case, ccmp, cv01-cv14, dlig, dnom, frac, locl, numr, ordn, pnum, salt, sinf, ss01-ss08, subs, sups, tnum, zero`
2. **Rune's `Span` does not carry per-span OpenType `features` or `tracking`.** `rune_core::TextStyle` supports `features: &'static str` and `tracking: f32` for an entire text element (`crates/rune-core/src/tok.rs`), which is how Tarn already sets `"'tnum' 1"` on numeric table cells (`ui/preview/table.rs`) and footnote numbers (`ui/preview.rs`). `rune_text::Span` (`crates/rune-text/src/layout/span.rs`) carries only `weight`, `mono`, `size`, `color`, `bg`, `bg_pad`, `underline`, `italic`, and `sup`.

Verdict:

- **Skip faux small caps.** Scaling uppercase spans down to ~82% via `Span::size` produces spindly strokes that look worse than full capitals. Onyx itself avoids faux small caps and disables them on OpenDyslexic.
- **Defer true `c2sc`, `smcp`, and `onum`.** Revisit only if upstream Rune adds per-span OpenType `features` and `tracking` to `Span` (without expanding Tarn's fork patch list in `desktop/Cargo.toml`) and Tarn either probes `GSUB` tables on system fonts chosen through `P-MD-08` or bundles a serif with real small-caps glyphs.

### Hyphenation and justified text (defer)

Onyx defaults to ragged-right text (`typeset.css:51`), sets `lang` from frontmatter `lang` or `language`, and relies on WebKit's OS hyphenation dictionaries (`-webkit-hyphens: auto`, `hyphenate-limit-chars: 6 3 3`, `hyphenate-limit-lines: 2`, `hyphenate-limit-last: always`). Justification is opt-in and activates only when hyphenation is also on, because justified lines without hyphenation create wide word-spacing rivers.

Inspecting Rune's text stack (`crates/rune-text/src/layout/shape.rs` and `vendor/parley_engine/src/shape/shaped_text.rs`) shows two facts:

- Parley breaks lines with `icu_segmenter::LineSegmenter` (Unicode UAX #14) and has no dictionary hyphenator.
- Soft hyphens (`U+00AD`) are treated as `default-ignorable` zero-width controls with empty glyph runs (`glyphs_range.is_empty()`). Breaking a line at `U+00AD` does not synthesize a visible trailing `-` glyph.

Supporting hyphenation today would require bundling multi-megabyte language pattern dictionaries (for example the `hyphenation` crate) and patching Rune and Parley to emit synthetic trailing hyphens on broken soft-hyphen clusters while stripping them during text copy. That fails Tarn's lean-fork rule (`docs/reader-writer/decisions/0009-stay-on-runes-defaults.md`). Tarn already uses ragged-right prose, and `rune::text::set_pretty_wrap` (`P-PRV-09`) smooths ragged edges with zero binary bloat. Defer dictionary hyphenation and justified prose until Parley and Rune support soft-hyphen glyph emission natively.

### Other Onyx reading features (skip or already covered)

- **Tables and Mermaid wide bleed.** Tarn already ships proportional table layout (`page::table_widths`), sticky headers, `El::scroll_fade`, and `Copy` and `Expand` (`P-PRV-04`), plus native GPU `rune-mermaid` with zoomable `MiniCard` expand (`P-MD-06`).
- **Drop caps, small-caps lead-ins, and numbered `Figure N.` captions (`typeset.js:137-229`).** Skip these features. Drop caps require float-around-glyph layout unavailable in Rune, and auto-rewriting image alt text into `Figure 1.` captions surprises technical note writers.
- **Optical quote push and pull spans (`typeset.js:113-131`).** Skip this technique. Negative-margin HTML spans are a WebKit workaround that breaks selection geometry.
- **Bundled OpenDyslexic typeface (`typeset.css:179-280`).** Skip bundling. `P-MD-08` already added a system font picker (`theme::SYSTEM_FONT_PREFIX` in `desktop/src/theme.rs`), so users can choose any installed typeface without growing Tarn's binary.

## 2. Built-in one-undo Markdown linter (adopt as `P-MD-09`)

Onyx's linter (`Sources/OnyxCore/Linter.swift`, ~360 lines of pure Swift, plus `Sources/Onyx/Linting.swift`, ~120 lines of UI) is small, dependency-free, conservative, and strictly idempotent (`lint(lint(x)) == lint(x)`). Its design fits Tarn's plain-Markdown architecture directly.

### Pure rule engine (`desktop/src/lint.rs`)

Adopt Onyx's two-stage architecture as a pure Rust module in `desktop/src/lint.rs`:

1. **Line protection classifier.** Split YAML frontmatter first (reusing `desktop/src/front_matter.rs`), preserve CRLF line endings if present, and classify body lines as `Prose`, `Quote`, `Field`, `Code`, `FenceOpen`, `FenceClose`, `Math`, or `Comment`. Track multi-line backtick and tilde fences, `$$` math blocks, `%% ... %%` comments, `<!-- ... -->` HTML comments, blockquotes and callouts (`>`), inline-field lines (`key:: value`), and multi-line inline code or `$math$` spans across line breaks (resetting on blank lines).
2. **Line-edge and structural rules only.** Rules touch only line prefixes, line ends, and blank lines between lines, so inline code, `$math$`, URLs, `#tags`, and `[[wikilinks]]` inside a line are never rewritten.

Carry over Onyx's 11 rules with the same conservative defaults:

| Rule id | Default | Behaviour |
| --- | --- | --- |
| `trailing-whitespace` | on | Trim trailing spaces and tabs; keep 2+ trailing spaces after non-empty text as exactly 2 spaces when `preserve_line_breaks` is on (default `true`) |
| `blank-lines` | on | Collapse runs of 2 or more blank lines into 1 |
| `trailing-newline` | on | End the note with exactly one `\n`, unless the note ends inside an unclosed protected block |
| `heading-blank-lines` | on | Ensure one blank line before and after ATX headings |
| `heading-space` | on | Turn `##Heading` into `## Heading`; leave single `#tag` untouched |
| `list-marker` | on | Normalize unordered bullets to `-` (configurable `*` or `+`), leaving thematic breaks (`---`, `***`, `___`) untouched |
| `code-blank-lines` | on | Ensure one blank line before and after top-level fenced code blocks (indent `0`); leave list-nested fences untouched |
| `checkbox` | on | Normalize `[]` to `[ ]` and `[X]` to `[x]`; keep custom statuses such as `[/]`, `[-]`, and `[>]` |
| `heading-increment` | off | Prevent skipped heading levels (`#` then `###` becomes `#` then `##`), keeping the first heading's level |
| `frontmatter-tidy` | off | Normalize top-level YAML `key :value` spacing to `key: value`; skip values, nested lines, and URL-like scalars |
| `timestamp` | off | Set `updated: YYYY-MM-DDTHH:mm` (or `modified:`) in local time; manual lint stamps only when another rule changed text; lint-on-save stamps any edited note |

Tarn-specific protection rules to keep in `lint.rs`:

- Never alter `kanban-plugin` or `markmap` frontmatter values.
- Never lint locked notes (skip encrypted `.md` payloads in folder lint and refuse locked active notes).
- Never walk `.trash/` or `attachments/` during folder lint.

### One-undo edit and caret mapping (`desktop/src/app.rs`, `desktop/src/writer_app.rs`)

Tarn's `App::splice_note` (`desktop/src/app.rs:2873`) already wraps replacements in `TextEdit::undo_group`, giving one-step `Ctrl+Z` undo across Source, Preview, Map, and Board modes. However, `splice_note`'s linear offset shift collapses the caret to `0` on a full-document replacement (`0..base.len()`).

Adopt Onyx's line-diff caret mapper (`Linter.mapCursor` in `Linter.swift:341-363`) as `lint::map_cursor(byte_offset, old, new) -> usize` in `desktop/src/lint.rs`, matching unchanged lines through a line diff and clamping the UTF-8 column onto the mapped line. Applying `Lint current note` through `TextEdit::undo_group` plus `map_cursor` restores both caret and selection onto the same line and keeps one-step `Ctrl+Z` undo.

### Explicit-save lint-on-save trigger

Follow Onyx's safety boundary (`Linting.swift:17-22`) strictly:

- `Settings::lint.on_save` defaults to `false` in `desktop/src/store.rs`.
- When enabled, lint the active unlocked note only on explicit save boundaries (`App::save_now` on `Ctrl+S`, leaving Source mode for Preview, Map, or Board, and switching away from an edited tab).
- Never run lint on Tarn's debounced typing autosave (`save_at` timer in `App::poll`), so spaces typed mid-sentence never vanish under the caret.
- Skip notes paused in `App::external_conflicts`.

### Folder lint preview and conflict-safe writes

Add `"Lint notes in folder..."` to the Command Palette (`desktop/src/commands.rs`) and folder tree context menu (`desktop/src/ui/menu.rs`):

- Run dry-run linting over the selected folder's clean, closed, unlocked `.md` notes, skipping open tabs, dirty buffers, locked notes, `.trash/`, `attachments/`, and symlinks resolving outside the vault root.
- Present a confirmation modal built from canonical `dialog_frame` and `DiffView` (`desktop/src/ui/components/`) showing `N of M notes would change`, skipped count, affected relative paths, and per-file diff preview before writing anything.
- On confirm, write through Tarn's existing background `Writer` thread (`Op::Write` with `expect_rev` in `desktop/src/vault.rs`), skipping any file whose `disk_rev` changed between preview and Apply, and report the final count via `toast_bar`.

## Extracted follow-up cards

Three concrete proposal cards were extracted into `## Ready`:

- **`P-PRV-08` (`Preview and reading.md`).** Collision-free wide-viewport margin sidenotes and `{-}` unnumbered margin notes as an opt-in companion to `P-PRV-05` footnote blooms.
- **`P-PRV-09` (`Preview and reading.md`).** Preview micro-typography pass covering `\u{00A0}` ties in `blocks.rs::typographer`, `El::no_wrap_range` for ISO dates in `ui/preview/table.rs`, and `rune::text::set_pretty_wrap` evaluation against `tools/parity.py`.
- **`P-MD-09` (`Markdown features.md`).** Pure Rust one-undo Markdown linter (`desktop/src/lint.rs`), line-diff caret preservation, folder dry-run preview modal with `Op::Write` conflict checks, and opt-in explicit-save lint-on-save.
