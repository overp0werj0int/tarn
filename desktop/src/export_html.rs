//! Standalone HTML document export and rich-text HTML clipboard rendering from `blocks::Doc`
//! (`P-MD-05`).
//!
//! Layer-0 pure module (zero `crate::ui::` imports): converts parsed Markdown blocks into either
//! a self-contained HTML5 document themed with the active Tarn `Pal` / `Roles` tokens (including
//! syntax-highlighted code blocks, GFM tables, alerts, task lists, footnotes, embedded data-URI
//! images, and KaTeX-compatible MathML when math is present) or a clean semantic HTML fragment
//! suitable for pasting into rich-text editors (Word, Google Docs, Mail, Notion).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use rune::Color;
use rune::color::srgb_encode;

use crate::blocks::{self, Alert, Align, Block, DiffKind, Doc, FieldKind, Kind, Link, List, Run, Table, Task};
use crate::highlight;
use crate::md::{self, Img};
use crate::roles::{Roles, Style};
use crate::theme::Pal;

/// Maximum local image file size embedded inline as a `data:` URI during standalone HTML export.
const MAX_EMBED_BYTES: u64 = 5 * 1024 * 1024;

/// Options controlling standalone HTML export and rich clipboard rendering.
pub struct ExportOpts<'a> {
    pub title: &'a str,
    pub pal: &'a Pal,
    pub prose_font: &'a str,
    pub code_font: &'a str,
    pub font_size: u32,
    pub vault_root: Option<&'a Path>,
    pub note_dir: &'a str,
    /// When true, local images under `MAX_EMBED_BYTES` are embedded as base64 `data:` URIs.
    pub embed_images: bool,
}

/// Renders `doc` as a standalone, self-contained HTML5 document styled with the active Tarn theme.
pub fn render_document(doc: &Doc, opts: &ExportOpts<'_>) -> String {
    let mut ctx = RenderCtx::new(opts);
    let mut body = String::with_capacity(2048);
    ctx.render_blocks(&doc.blocks, &mut body);

    let theme_kind = if opts.pal.dark { "dark" } else { "light" };
    let css = build_stylesheet(opts, ctx.has_math);
    let mut out = String::with_capacity(css.len() + body.len() + 512);
    let _ = write!(
        out,
        "<!DOCTYPE html>\n<html lang=\"en\" data-theme=\"{theme_kind}\"{}>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>",
        if ctx.has_math { " data-has-math=\"true\"" } else { "" }
    );
    push_escaped(&mut out, opts.title);
    out.push_str("</title>\n<style>\n");
    out.push_str(&css);
    out.push_str("</style>\n</head>\n<body>\n<article class=\"tarn-doc\">\n");
    out.push_str(&body);
    out.push_str("</article>\n</body>\n</html>\n");
    out
}

/// Renders `doc` as a clean semantic HTML fragment (for rich clipboard copy).
pub fn render_fragment(doc: &Doc, opts: &ExportOpts<'_>) -> String {
    render_blocks_fragment(&doc.blocks, opts)
}

/// Renders a slice of blocks as a clean semantic HTML fragment (for single-block or selection copy).
pub fn render_blocks_fragment(blocks: &[Block], opts: &ExportOpts<'_>) -> String {
    let mut ctx = RenderCtx::new(opts);
    let mut out = String::with_capacity(512);
    ctx.render_blocks(blocks, &mut out);
    out
}

/// Extracts readable plain text from `doc` (used as the plain-text fallback alongside rich HTML).
pub fn plain_text(doc: &Doc) -> String {
    plain_text_blocks(&doc.blocks)
}

/// Extracts readable plain text from a slice of blocks.
pub fn plain_text_blocks(blocks: &[Block]) -> String {
    let mut parts = Vec::new();
    for b in blocks {
        let s = plain_block(b);
        if !s.is_empty() {
            parts.push(s);
        }
    }
    parts.join("\n\n")
}

fn plain_block(b: &Block) -> String {
    match &b.kind {
        Kind::FrontMatter { title, .. } => title.clone(),
        Kind::Heading { runs, .. } | Kind::Paragraph { runs } => blocks::plain(runs),
        Kind::List(list) => plain_list(list, 0),
        Kind::Quote { blocks } | Kind::Alert { blocks, .. } => plain_text_blocks(blocks),
        Kind::Details { summary, blocks, .. } => {
            let head = blocks::plain(summary);
            let body = plain_text_blocks(blocks);
            if body.is_empty() { head } else if head.is_empty() { body } else { format!("{head}\n\n{body}") }
        }
        Kind::Code { text, .. } | Kind::Diff { text, .. } | Kind::Html { text } => text.clone(),
        Kind::Table(table) => table.to_tsv(),
        Kind::Rule => "---".into(),
        Kind::Image { img, .. } => img.alt.clone(),
        Kind::Gallery { items } => items.iter().map(|i| i.img.alt.as_str()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" "),
        Kind::Footnotes { items } => items
            .iter()
            .map(|f| format!("[{}] {}", f.number, plain_text_blocks(&f.blocks)))
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

fn plain_list(list: &List, depth: usize) -> String {
    let indent = "  ".repeat(depth);
    let mut lines = Vec::new();
    for item in &list.items {
        let marker = if list.ordered {
            format!("{}. ", item.number)
        } else {
            match item.task {
                Task::None => "• ".into(),
                Task::Todo => "[ ] ".into(),
                Task::Done => "[x] ".into(),
            }
        };
        let mut first = true;
        for blk in &item.blocks {
            if let Kind::List(sub) = &blk.kind {
                lines.push(plain_list(sub, depth + 1));
            } else {
                let text = plain_block(blk);
                if first {
                    lines.push(format!("{indent}{marker}{text}"));
                    first = false;
                } else if !text.is_empty() {
                    lines.push(format!("{indent}  {text}"));
                }
            }
        }
    }
    lines.join("\n")
}

// ---------- Theme CSS generation ----------

fn css_color(c: Color) -> String {
    let r = (srgb_encode(c.r).clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (srgb_encode(c.g).clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (srgb_encode(c.b).clamp(0.0, 1.0) * 255.0).round() as u8;
    if c.a >= 0.996 {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        format!("rgba({r}, {g}, {b}, {:.3})", c.a.clamp(0.0, 1.0))
    }
}

fn css_font_stack(primary: &str, fallback: &str) -> String {
    let trimmed = primary.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        format!("\"{}\", {fallback}", trimmed.replace('"', ""))
    }
}

fn build_stylesheet(opts: &ExportOpts<'_>, has_math: bool) -> String {
    let r = Roles::new(opts.pal);
    let prose = css_font_stack(opts.prose_font, "-apple-system, BlinkMacSystemFont, \"Segoe UI\", Roboto, sans-serif");
    let mono = css_font_stack(opts.code_font, "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace");
    let base_px = opts.font_size.clamp(12, 24);
    let mark_bg = if opts.pal.dark {
        css_color(r.yellow.alpha(0.26))
    } else {
        css_color(r.yellow.alpha(0.32))
    };
    let diff_add_bg = css_color(r.green.alpha(if opts.pal.dark { 0.16 } else { 0.14 }));
    let diff_del_bg = css_color(r.red.alpha(if opts.pal.dark { 0.16 } else { 0.14 }));
    let link_ink = css_color(r.readable_link());
    let dim_ink = css_color(r.readable_dim());
    let green_ink = css_color(r.readable_green());
    let red_ink = css_color(r.readable_red());

    let mut css = format!(
        ":root {{\n\
  --bg: {};\n\
  --surface: {};\n\
  --panel: {};\n\
  --ink: {};\n\
  --strong: {};\n\
  --dim: {};\n\
  --faint: {};\n\
  --accent: {};\n\
  --link: {};\n\
  --hairline: {};\n\
  --hairline-soft: {};\n\
  --code-bg: {};\n\
  --code-text: {};\n\
  --mark-bg: {};\n\
  --selection: {};\n\
  --hl-kw: {};\n\
  --hl-fn: {};\n\
  --hl-str: {};\n\
  --hl-num: {};\n\
  --hl-type: {};\n\
  --hl-builtin: {};\n\
  --hl-op: {};\n\
  --hl-comment: {};\n\
  --hl-err: {};\n\
  --alert-note: {};\n\
  --alert-tip: {};\n\
  --alert-important: {};\n\
  --alert-warning: {};\n\
  --alert-caution: {};\n\
  --diff-add-bg: {};\n\
  --diff-del-bg: {};\n\
  --diff-add: {};\n\
  --diff-del: {};\n\
  --font-prose: {};\n\
  --font-code: {};\n\
  --font-size: {}px;\n\
}}\n\
*, *::before, *::after {{ box-sizing: border-box; }}\n\
html {{ color-scheme: {}; background: var(--bg); color: var(--ink); }}\n\
body {{ margin: 0; padding: 48px 24px 80px; background: var(--bg); color: var(--ink); font-family: var(--font-prose); font-size: var(--font-size); line-height: 1.65; -webkit-font-smoothing: antialiased; }}\n\
::selection {{ background: var(--selection); }}\n\
.tarn-doc {{ max-width: 720px; margin: 0 auto; }}\n\
.tarn-doc > :first-child {{ margin-top: 0; }}\n\
h1, h2, h3, h4, h5, h6 {{ color: var(--strong); font-weight: 600; line-height: 1.28; margin: 1.6em 0 0.55em; letter-spacing: -0.015em; }}\n\
h1 {{ font-size: 1.9em; }} h2 {{ font-size: 1.45em; }} h3 {{ font-size: 1.2em; }} h4 {{ font-size: 1.05em; }} h5, h6 {{ font-size: 0.95em; color: var(--dim); }}\n\
p {{ margin: 0 0 1em; }}\n\
strong {{ color: var(--strong); font-weight: 600; }}\n\
a {{ color: var(--link); text-decoration: underline; text-decoration-thickness: 1px; text-underline-offset: 2px; }}\n\
a.wikilink {{ text-decoration-style: dotted; }}\n\
.tag {{ display: inline-block; padding: 1px 7px; border-radius: 999px; background: var(--code-bg); color: var(--accent); font-size: 0.88em; }}\n\
mark {{ background: var(--mark-bg); color: inherit; padding: 0 3px; border-radius: 3px; }}\n\
kbd {{ font-family: var(--font-code); font-size: 0.84em; background: var(--surface); color: var(--strong); border: 1px solid var(--hairline); border-radius: 4px; padding: 1px 5px; box-shadow: inset 0 -1px 0 var(--hairline); }}\n\
sub, sup {{ font-size: 0.75em; line-height: 0; position: relative; vertical-align: baseline; }}\n\
sup {{ top: -0.45em; }}\n\
sub {{ bottom: -0.25em; }}\n\
details {{ margin: 1.15em 0; border: 1px solid var(--hairline); border-radius: 6px; background: var(--surface); padding: 0; }}\n\
details > summary {{ cursor: pointer; font-weight: 500; padding: 8px 12px; color: var(--strong); }}\n\
details[open] > summary {{ border-bottom: 1px solid var(--hairline-soft); }}\n\
details > :not(summary) {{ margin-left: 12px; margin-right: 12px; }}\n\
details > :last-child {{ margin-bottom: 10px; }}\n\
.mermaid-diagram {{ margin: 1.15em 0; padding: 14px; border-radius: 8px; background: var(--panel); border: 1px solid var(--hairline-soft); overflow-x: auto; text-align: center; }}\n\
.mermaid-diagram svg {{ max-width: 100%; height: auto; }}\n\
del {{ color: var(--dim); }}\n\
code {{ font-family: var(--font-code); font-size: 0.88em; background: var(--code-bg); color: var(--code-text); padding: 0.12em 0.36em; border-radius: 4px; }}\n\
pre.code-block {{ background: var(--panel); border: 1px solid var(--hairline-soft); border-radius: 8px; padding: 14px 16px; overflow-x: auto; margin: 1.15em 0; line-height: 1.52; }}\n\
pre.code-block code {{ background: none; color: var(--ink); padding: 0; font-size: 0.86em; }}\n\
.hl-kw {{ color: var(--hl-kw); }}\n\
.hl-fn {{ color: var(--hl-fn); }}\n\
.hl-str {{ color: var(--hl-str); }}\n\
.hl-num {{ color: var(--hl-num); }}\n\
.hl-type {{ color: var(--hl-type); }}\n\
.hl-builtin {{ color: var(--hl-builtin); }}\n\
.hl-op {{ color: var(--hl-op); }}\n\
.hl-comment {{ color: var(--hl-comment); font-style: italic; }}\n\
.hl-alert {{ color: var(--hl-err); font-weight: 600; }}\n\
.hl-err {{ color: var(--hl-err); text-decoration: underline wavy; }}\n\
.diff-line {{ display: block; }}\n\
.diff-add {{ background: var(--diff-add-bg); color: var(--diff-add); }}\n\
.diff-del {{ background: var(--diff-del-bg); color: var(--diff-del); }}\n\
.diff-hunk {{ color: var(--hl-builtin); }}\n\
.diff-meta {{ color: var(--dim); }}\n\
blockquote {{ margin: 1.1em 0; padding: 2px 0 2px 16px; border-left: 3px solid var(--hairline); color: var(--dim); }}\n\
blockquote > :last-child {{ margin-bottom: 0; }}\n\
.alert {{ margin: 1.15em 0; padding: 12px 16px; border-radius: 8px; border-left: 3px solid var(--accent); background: var(--surface); }}\n\
.alert-title {{ font-weight: 600; font-size: 0.9em; margin: 0 0 6px; text-transform: uppercase; letter-spacing: 0.04em; }}\n\
.alert > :last-child {{ margin-bottom: 0; }}\n\
.alert-note {{ border-left-color: var(--alert-note); }} .alert-note .alert-title {{ color: var(--alert-note); }}\n\
.alert-tip {{ border-left-color: var(--alert-tip); }} .alert-tip .alert-title {{ color: var(--alert-tip); }}\n\
.alert-important {{ border-left-color: var(--alert-important); }} .alert-important .alert-title {{ color: var(--alert-important); }}\n\
.alert-warning {{ border-left-color: var(--alert-warning); }} .alert-warning .alert-title {{ color: var(--alert-warning); }}\n\
.alert-caution {{ border-left-color: var(--alert-caution); }} .alert-caution .alert-title {{ color: var(--alert-caution); }}\n\
ul, ol {{ margin: 0 0 1em; padding-left: 1.55em; }}\n\
li {{ margin: 0.25em 0; }}\n\
li > p {{ margin: 0 0 0.4em; }} li > p:last-child {{ margin-bottom: 0; }}\n\
ul.task-list {{ list-style: none; padding-left: 0.25em; }}\n\
ul.task-list li {{ display: flex; align-items: baseline; gap: 0.55em; }}\n\
ul.task-list input[type=\"checkbox\"] {{ accent-color: var(--accent); margin: 0; }}\n\
table {{ width: 100%; border-collapse: collapse; margin: 1.2em 0; font-size: 0.94em; font-variant-numeric: tabular-nums; }}\n\
th, td {{ padding: 8px 12px; border-bottom: 1px solid var(--hairline-soft); text-align: left; vertical-align: top; }}\n\
thead th {{ border-bottom: 1px solid var(--hairline); color: var(--strong); font-weight: 600; }}\n\
th.num, td.num {{ text-align: right; }}\n\
hr {{ border: 0; border-top: 1px solid var(--hairline); margin: 2em 0; }}\n\
figure {{ margin: 1.25em 0; }}\n\
img {{ max-width: 100%; height: auto; border-radius: 6px; display: block; }}\n\
p img {{ display: inline-block; vertical-align: middle; }}\n\
figcaption {{ margin-top: 6px; font-size: 0.85em; color: var(--dim); }}\n\
.gallery {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr)); gap: 12px; margin: 1.25em 0; }}\n\
.gallery figure {{ margin: 0; }}\n\
.front-matter {{ margin: 0 0 1.8em; padding: 12px 16px; border-radius: 8px; background: var(--surface); border: 1px solid var(--hairline-soft); font-size: 0.9em; }}\n\
.front-matter-title {{ font-size: 1.15em; font-weight: 600; color: var(--strong); margin: 0 0 8px; }}\n\
.front-matter dl {{ display: grid; grid-template-columns: auto 1fr; gap: 4px 16px; margin: 0; }}\n\
.front-matter dt {{ color: var(--dim); font-weight: 500; }}\n\
.front-matter dd {{ margin: 0; }}\n\
.footnotes {{ margin-top: 2.4em; font-size: 0.9em; color: var(--dim); }}\n\
.footnotes ol {{ padding-left: 1.4em; }}\n\
.fn-ref {{ text-decoration: none; font-size: 0.8em; padding: 0 2px; }}\n\
.fn-backref {{ text-decoration: none; margin-left: 6px; }}\n",
        css_color(r.bg),
        css_color(opts.pal.side),
        css_color(r.panel),
        css_color(r.text),
        css_color(r.strong),
        dim_ink,
        css_color(r.faint),
        css_color(r.accent),
        link_ink,
        css_color(r.hairline),
        css_color(r.hairline_soft),
        css_color(r.code_bg),
        css_color(r.code_text),
        mark_bg,
        css_color(r.selection),
        css_color(r.magenta),
        css_color(r.blue),
        css_color(r.green),
        css_color(r.orange),
        css_color(r.yellow),
        css_color(r.cyan),
        css_color(r.code_dim),
        css_color(r.code_faint),
        css_color(r.red),
        css_color(r.blue),
        css_color(r.green),
        css_color(r.magenta),
        css_color(r.orange),
        css_color(r.red),
        diff_add_bg,
        diff_del_bg,
        green_ink,
        red_ink,
        prose,
        mono,
        base_px,
        if opts.pal.dark { "dark" } else { "light" },
    );

    if has_math {
        css.push_str(
            ".math-display { margin: 1.25em 0; text-align: center; overflow-x: auto; font-size: 1.08em; }\n\
.math-inline { font-size: 1.02em; }\n\
math { font-family: \"STIX Two Math\", \"Cambria Math\", \"Latin Modern Math\", serif; }\n",
        );
    }

    css.push_str(
        "@media print {\n\
  html, body { background: #fff; color: #111; }\n\
  body { padding: 0; }\n\
  pre.code-block, .alert, .front-matter { break-inside: avoid; }\n\
}\n",
    );
    css
}

// ---------- Block & Inline Rendering ----------

struct RenderCtx<'a> {
    opts: &'a ExportOpts<'a>,
    has_math: bool,
    image_index: Option<Vec<String>>,
}

impl<'a> RenderCtx<'a> {
    fn new(opts: &'a ExportOpts<'a>) -> Self {
        Self { opts, has_math: false, image_index: None }
    }

    fn render_blocks(&mut self, blocks: &[Block], out: &mut String) {
        for b in blocks {
            self.render_block(b, out);
        }
    }

    fn render_block(&mut self, b: &Block, out: &mut String) {
        match &b.kind {
            Kind::FrontMatter { title, fields } => {
                let visible: Vec<_> = fields.iter().filter(|f| f.kind != FieldKind::Empty).collect();
                if title.is_empty() && visible.is_empty() {
                    return;
                }
                out.push_str("<header class=\"front-matter\">\n");
                if !title.is_empty() {
                    out.push_str("  <div class=\"front-matter-title\">");
                    push_escaped(out, title);
                    out.push_str("</div>\n");
                }
                if !visible.is_empty() {
                    out.push_str("  <dl>\n");
                    for f in visible {
                        out.push_str("    <dt>");
                        push_escaped(out, &f.key);
                        out.push_str("</dt><dd>");
                        match f.kind {
                            FieldKind::List => {
                                for (idx, item) in f.items.iter().enumerate() {
                                    if idx > 0 {
                                        out.push(' ');
                                    }
                                    out.push_str("<span class=\"tag\">");
                                    push_escaped(out, item);
                                    out.push_str("</span>");
                                }
                            }
                            FieldKind::Pill => {
                                out.push_str("<span class=\"tag\">");
                                push_escaped(out, &f.value);
                                out.push_str("</span>");
                            }
                            FieldKind::Link => {
                                out.push_str("<a href=\"");
                                push_escaped(out, &f.value);
                                out.push_str("\">");
                                push_escaped(out, &f.value);
                                out.push_str("</a>");
                            }
                            FieldKind::Text | FieldKind::Empty => push_escaped(out, &f.value),
                        }
                        out.push_str("</dd>\n");
                    }
                    out.push_str("  </dl>\n");
                }
                out.push_str("</header>\n");
            }
            Kind::Heading { level, runs, slug, .. } => {
                let n = (*level).clamp(1, 6);
                let _ = write!(out, "<h{n}");
                if !slug.is_empty() {
                    out.push_str(" id=\"");
                    push_escaped(out, slug);
                    out.push('"');
                }
                out.push('>');
                self.render_runs(runs, out);
                let _ = writeln!(out, "</h{n}>");
            }
            Kind::Paragraph { runs } => {
                if let Some(tex) = display_math_paragraph(runs) {
                    self.has_math = true;
                    render_display_math(&tex, out);
                } else {
                    out.push_str("<p>");
                    self.render_runs(runs, out);
                    out.push_str("</p>\n");
                }
            }
            Kind::List(list) => self.render_list(list, out),
            Kind::Quote { blocks } => {
                out.push_str("<blockquote>\n");
                self.render_blocks(blocks, out);
                out.push_str("</blockquote>\n");
            }
            Kind::Alert { kind, blocks } => {
                let slug = alert_slug(*kind);
                let _ = writeln!(out, "<aside class=\"alert alert-{slug}\">");
                let _ = writeln!(out, "  <p class=\"alert-title\">{}</p>", kind.title());
                self.render_blocks(blocks, out);
                out.push_str("</aside>\n");
            }
            Kind::Code { lang, text } => {
                let low = lang.trim().to_ascii_lowercase();
                if matches!(low.as_str(), "math" | "latex" | "tex") {
                    self.has_math = true;
                    render_display_math(text.trim(), out);
                } else if low == "mermaid" {
                    let style = rune_mermaid::DiagramStyle::neutral(self.opts.pal.dark);
                    if let Some(svg) = rune_mermaid::render_svg_bare(text, &style) {
                        out.push_str("<figure class=\"mermaid-diagram\">");
                        out.push_str(&svg);
                        out.push_str("</figure>\n");
                    } else {
                        self.render_code_block(lang, text, out);
                    }
                } else {
                    self.render_code_block(lang, text, out);
                }
            }
            Kind::Diff { lines, added, removed, .. } => {
                let _ = write!(out, "<pre class=\"code-block diff\" data-added=\"{added}\" data-removed=\"{removed}\"><code>");
                for line in lines {
                    let cls = match line.kind {
                        DiffKind::Add => "diff-add",
                        DiffKind::Del => "diff-del",
                        DiffKind::Hunk => "diff-hunk",
                        DiffKind::Meta => "diff-meta",
                        DiffKind::Ctx => "diff-ctx",
                    };
                    let _ = write!(out, "<span class=\"diff-line {cls}\">");
                    push_escaped(out, line.sign);
                    push_escaped(out, &line.text);
                    out.push_str("</span>\n");
                }
                out.push_str("</code></pre>\n");
            }
            Kind::Table(table) => self.render_table(table, out),
            Kind::Rule => out.push_str("<hr>\n"),
            Kind::Image { img, title } => {
                out.push_str("<figure>");
                self.render_img_tag(img, title, out);
                if !title.is_empty() {
                    out.push_str("<figcaption>");
                    push_escaped(out, title);
                    out.push_str("</figcaption>");
                }
                out.push_str("</figure>\n");
            }
            Kind::Gallery { items } => {
                out.push_str("<div class=\"gallery\">\n");
                for it in items {
                    out.push_str("  <figure>");
                    self.render_img_tag(&it.img, &it.title, out);
                    if !it.title.is_empty() {
                        out.push_str("<figcaption>");
                        push_escaped(out, &it.title);
                        out.push_str("</figcaption>");
                    }
                    out.push_str("</figure>\n");
                }
                out.push_str("</div>\n");
            }
            Kind::Html { text } => {
                out.push_str("<pre class=\"code-block raw-html\"><code>");
                push_escaped(out, text);
                out.push_str("</code></pre>\n");
            }
            Kind::Details { summary, open, blocks, .. } => {
                if *open {
                    out.push_str("<details open>\n");
                } else {
                    out.push_str("<details>\n");
                }
                out.push_str("  <summary>");
                self.render_runs(summary, out);
                out.push_str("</summary>\n");
                self.render_blocks(blocks, out);
                out.push_str("</details>\n");
            }
            Kind::Footnotes { items } => {
                out.push_str("<section class=\"footnotes\">\n<hr>\n<ol>\n");
                for f in items {
                    out.push_str("  <li id=\"");
                    push_escaped(out, &f.anchor);
                    out.push_str("\">\n");
                    self.render_blocks(&f.blocks, out);
                    let _ = writeln!(
                        out,
                        "    <a class=\"fn-backref\" href=\"#fnref-{}-1\" aria-label=\"Back to reference\">↩</a>",
                        f.number
                    );
                    out.push_str("  </li>\n");
                }
                out.push_str("</ol>\n</section>\n");
            }
        }
    }

    fn render_list(&mut self, list: &List, out: &mut String) {
        if list.ordered {
            if list.start != 1 {
                let _ = writeln!(out, "<ol start=\"{}\">", list.start);
            } else {
                out.push_str("<ol>\n");
            }
        } else if list.tasks {
            out.push_str("<ul class=\"task-list\">\n");
        } else {
            out.push_str("<ul>\n");
        }
        for item in &list.items {
            match item.task {
                Task::Todo => out.push_str("<li class=\"task-item\"><input type=\"checkbox\" disabled> <span>"),
                Task::Done => out.push_str("<li class=\"task-item task-done\"><input type=\"checkbox\" disabled checked> <span>"),
                Task::None => out.push_str("<li>"),
            }
            let single_tight_para = list.tight && item.blocks.len() == 1 && matches!(item.blocks[0].kind, Kind::Paragraph { .. });
            if single_tight_para {
                if let Kind::Paragraph { runs } = &item.blocks[0].kind {
                    self.render_runs(runs, out);
                }
            } else {
                for blk in &item.blocks {
                    self.render_block(blk, out);
                }
            }
            if item.task != Task::None {
                out.push_str("</span></li>\n");
            } else {
                out.push_str("</li>\n");
            }
        }
        if list.ordered {
            out.push_str("</ol>\n");
        } else {
            out.push_str("</ul>\n");
        }
    }

    fn render_code_block(&self, lang: &str, text: &str, out: &mut String) {
        out.push_str("<pre class=\"code-block\"");
        let trimmed = lang.trim();
        if !trimmed.is_empty() {
            out.push_str(" data-lang=\"");
            push_escaped(out, trimmed);
            out.push('"');
        }
        out.push_str("><code");
        if !trimmed.is_empty() {
            out.push_str(" class=\"language-");
            push_escaped(out, trimmed);
            out.push('"');
        }
        out.push('>');
        let spans = highlight::highlight(trimmed, text);
        if spans.is_empty() {
            push_escaped(out, text);
        } else {
            let mut pos = 0usize;
            for (range, style) in spans.iter() {
                if range.start > pos && range.start <= text.len() {
                    push_escaped(out, &text[pos..range.start]);
                }
                if range.start >= pos && range.end <= text.len() && range.start < range.end {
                    let cls = hl_class(*style);
                    let _ = write!(out, "<span class=\"{cls}\">");
                    push_escaped(out, &text[range.start..range.end]);
                    out.push_str("</span>");
                    pos = range.end;
                }
            }
            if pos < text.len() {
                push_escaped(out, &text[pos..]);
            }
        }
        out.push_str("</code></pre>\n");
    }

    fn render_table(&mut self, table: &Table, out: &mut String) {
        let cols = table.col_count();
        out.push_str("<table>\n<thead>\n<tr>");
        for c in 0..cols {
            let align = table.aligns.get(c).copied().unwrap_or(Align::None);
            let num = table.numeric.get(c).copied().unwrap_or(false);
            write_cell_open(out, "th", align, num);
            if let Some(runs) = table.header.get(c) {
                self.render_runs(runs, out);
            }
            out.push_str("</th>");
        }
        out.push_str("</tr>\n</thead>\n<tbody>\n");
        for row in &table.rows {
            out.push_str("<tr>");
            for c in 0..cols {
                let align = table.aligns.get(c).copied().unwrap_or(Align::None);
                let num = table.numeric.get(c).copied().unwrap_or(false);
                write_cell_open(out, "td", align, num);
                if let Some(runs) = row.get(c) {
                    self.render_runs(runs, out);
                }
                out.push_str("</td>");
            }
            out.push_str("</tr>\n");
        }
        out.push_str("</tbody>\n</table>\n");
    }

    fn render_runs(&mut self, runs: &[Run], out: &mut String) {
        for run in runs {
            self.render_run(run, out);
        }
    }

    fn render_run(&mut self, run: &Run, out: &mut String) {
        if run.br {
            out.push_str("<br>\n");
            return;
        }
        if run.soft {
            out.push('\n');
            return;
        }
        if let Some(img) = &run.img {
            self.render_img_tag(img, "", out);
            return;
        }
        if run.note {
            out.push_str("<sup");
            if let Some(an) = &run.anchor {
                out.push_str(" id=\"");
                push_escaped(out, an);
                out.push('"');
            }
            out.push('>');
            if let Some(Link::Anchor(target)) = &run.link {
                out.push_str("<a class=\"fn-ref\" href=\"#");
                push_escaped(out, target);
                out.push_str("\">");
                push_escaped(out, &run.t);
                out.push_str("</a>");
            } else {
                push_escaped(out, &run.t);
            }
            out.push_str("</sup>");
            return;
        }

        let mut close_link = false;
        let mut close_tag = false;
        if let Some(link) = &run.link {
            match link {
                Link::Url(u) if is_safe_href(u) => {
                    out.push_str("<a href=\"");
                    push_escaped(out, u);
                    out.push_str("\">");
                    close_link = true;
                }
                Link::Anchor(an) => {
                    out.push_str("<a href=\"#");
                    push_escaped(out, an);
                    out.push_str("\">");
                    close_link = true;
                }
                Link::Wiki(target) => {
                    let href = wiki_href(target);
                    out.push_str("<a class=\"wikilink\" data-wiki=\"");
                    push_escaped(out, target);
                    out.push_str("\" href=\"");
                    push_escaped(out, &href);
                    out.push_str("\">");
                    close_link = true;
                }
                Link::Tag(_) => {
                    out.push_str("<span class=\"tag\">");
                    close_tag = true;
                }
                Link::Url(_) => {}
            }
        }
        if run.mark {
            out.push_str("<mark>");
        }
        if run.sub {
            out.push_str("<sub>");
        }
        if run.sup {
            out.push_str("<sup>");
        }
        if run.s {
            out.push_str("<del>");
        }
        if run.b {
            out.push_str("<strong>");
        }
        if run.i {
            out.push_str("<em>");
        }

        if run.code {
            out.push_str("<code>");
            push_escaped(out, &run.t);
            out.push_str("</code>");
        } else if run.kbd {
            out.push_str("<kbd>");
            push_escaped(out, &run.t);
            out.push_str("</kbd>");
        } else if run.raw {
            out.push_str("<code class=\"raw-html\">");
            push_escaped(out, &run.t);
            out.push_str("</code>");
        } else if run.link.is_none() && run.t.contains('$') {
            self.render_text_with_inline_math(&run.t, out);
        } else {
            push_escaped(out, &run.t);
        }

        if run.i {
            out.push_str("</em>");
        }
        if run.b {
            out.push_str("</strong>");
        }
        if run.s {
            out.push_str("</del>");
        }
        if run.sup {
            out.push_str("</sup>");
        }
        if run.sub {
            out.push_str("</sub>");
        }
        if run.mark {
            out.push_str("</mark>");
        }
        if close_tag {
            out.push_str("</span>");
        }
        if close_link {
            out.push_str("</a>");
        }
    }

    fn render_text_with_inline_math(&mut self, text: &str, out: &mut String) {
        let bytes = text.as_bytes();
        let mut i = 0usize;
        let mut plain_start = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'$' && (i == 0 || bytes[i - 1] != b'\\') {
                // Ignore `$$` inside inline text here (display math handled at block level).
                if i + 1 < bytes.len() && bytes[i + 1] == b'$' {
                    i += 2;
                    continue;
                }
                if let Some((inner, end)) = find_inline_math(text, i) {
                    push_escaped(out, &text[plain_start..i]);
                    self.has_math = true;
                    out.push_str("<span class=\"math math-inline\" data-tex=\"");
                    push_escaped(out, inner);
                    out.push_str("\">");
                    out.push_str(&tex_to_mathml(inner, false));
                    out.push_str("</span>");
                    i = end;
                    plain_start = end;
                    continue;
                }
            }
            i += 1;
        }
        if plain_start < text.len() {
            push_escaped(out, &text[plain_start..]);
        }
    }

    fn render_img_tag(&mut self, img: &Img, title: &str, out: &mut String) {
        let src = self.resolve_image_src(img);
        out.push_str("<img src=\"");
        push_escaped(out, &src);
        out.push_str("\" alt=\"");
        push_escaped(out, &img.alt);
        out.push('"');
        if !title.is_empty() {
            out.push_str(" title=\"");
            push_escaped(out, title);
            out.push('"');
        }
        out.push('>');
    }

    fn resolve_image_src(&mut self, img: &Img) -> String {
        let raw = img.src.trim();
        if raw.starts_with("http://") || raw.starts_with("https://") || raw.starts_with("data:") {
            return raw.to_string();
        }
        if let Some(file_path) = self.find_local_image(img) {
            if self.opts.embed_images
                && let Some(uri) = encode_data_uri(&file_path)
            {
                return uri;
            }
            if let Some(root) = self.opts.vault_root
                && let Ok(rel) = file_path.strip_prefix(root)
            {
                return rel.to_string_lossy().replace('\\', "/");
            }
        }
        raw.to_string()
    }

    fn find_local_image(&mut self, img: &Img) -> Option<PathBuf> {
        let raw = img.src.trim();
        if let Some(p) = raw.strip_prefix("file://") {
            let pb = PathBuf::from(p);
            return pb.is_file().then_some(pb);
        }
        if Path::new(raw).is_absolute() {
            let pb = PathBuf::from(raw);
            return pb.is_file().then_some(pb);
        }
        let root = self.opts.vault_root?;
        if img.embed {
            let dir = self.opts.note_dir;
            let all = self.image_index.get_or_insert_with(|| scan_images(root));
            let want = raw.to_lowercase();
            let name = want.rsplit('/').next().unwrap_or(&want);
            let hit = all
                .iter()
                .find(|p| p.to_lowercase() == want)
                .or_else(|| all.iter().find(|p| md::dir(p) == dir && p.to_lowercase().ends_with(name)))
                .or_else(|| all.iter().find(|p| p.rsplit('/').next().is_some_and(|n| n.to_lowercase() == name)));
            return hit.map(|p| root.join(p));
        }
        for base in [self.opts.note_dir, ""] {
            if let Some(rel) = md::resolve(base, raw) {
                let p = root.join(&rel);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
        None
    }
}

fn scan_images(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, rel)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name == "node_modules" {
                continue;
            }
            let child = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push((e.path(), child)),
                Ok(t) if t.is_file() && md::is_image(&name) => out.push(child),
                _ => {}
            }
        }
    }
    out.sort();
    out
}

fn encode_data_uri(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > MAX_EMBED_BYTES {
        return None;
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        _ => return None,
    };
    let bytes = std::fs::read(path).ok()?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    Some(format!("data:{mime};base64,{encoded}"))
}

fn write_cell_open(out: &mut String, tag: &str, align: Align, numeric: bool) {
    let _ = write!(out, "<{tag}");
    if numeric && matches!(align, Align::None | Align::Right) {
        out.push_str(" class=\"num\"");
    }
    match align {
        Align::Left => out.push_str(" style=\"text-align:left\""),
        Align::Center => out.push_str(" style=\"text-align:center\""),
        Align::Right => out.push_str(" style=\"text-align:right\""),
        Align::None => {}
    }
    out.push('>');
}

fn alert_slug(a: Alert) -> &'static str {
    match a {
        Alert::Note => "note",
        Alert::Tip => "tip",
        Alert::Important => "important",
        Alert::Warning => "warning",
        Alert::Caution => "caution",
    }
}

fn hl_class(s: Style) -> &'static str {
    match s {
        Style::Keyword | Style::ControlFlow | Style::Import => "hl-kw",
        Style::Function | Style::Extension | Style::Information => "hl-fn",
        Style::String | Style::VerbatimString => "hl-str",
        Style::SpecialString | Style::BuiltIn | Style::Others => "hl-builtin",
        Style::DecVal | Style::BaseN | Style::Float | Style::Constant | Style::Char | Style::SpecialChar | Style::Preprocessor => "hl-num",
        Style::DataType | Style::Attribute | Style::Warning => "hl-type",
        Style::Operator | Style::Annotation => "hl-op",
        Style::Comment | Style::Documentation | Style::CommentVar | Style::RegionMarker => "hl-comment",
        Style::Alert => "hl-alert",
        Style::Error => "hl-err",
        Style::Normal | Style::Variable => "hl-plain",
    }
}

fn is_safe_href(u: &str) -> bool {
    let low = u.trim().to_ascii_lowercase();
    !low.starts_with("javascript:") && !low.starts_with("vbscript:") && !low.starts_with("data:text/html")
}

fn wiki_href(target: &str) -> String {
    let (note, heading) = target.split_once('#').map_or((target, None), |(n, h)| (n, Some(h)));
    let stem = md::strip_md(note.trim());
    let mut href = if stem.is_empty() { String::new() } else { format!("{stem}.html") };
    if let Some(h) = heading {
        let slug = slugify_anchor(h);
        if !slug.is_empty() {
            href.push('#');
            href.push_str(&slug);
        }
    }
    if href.is_empty() { "#".into() } else { href }
}

fn slugify_anchor(s: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in s.trim().chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

pub(crate) fn push_escaped(out: &mut String, s: &str) {
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
}

// ---------- MathML / KaTeX-compatible math rendering ----------

/// Recognizes a display math paragraph (`$$...$$` on one or multiple lines).
fn display_math_paragraph(runs: &[Run]) -> Option<String> {
    if runs.iter().any(|r| r.code || r.kbd || r.link.is_some() || r.img.is_some() || r.note || r.b || r.i || r.s || r.mark || r.sub || r.sup) {
        return None;
    }
    let joined = blocks::plain(runs);
    let trimmed = joined.trim();
    if trimmed.len() <= 4 || !trimmed.starts_with("$$") || !trimmed.ends_with("$$") {
        return None;
    }
    let inner = trimmed[2..trimmed.len() - 2].trim();
    if inner.is_empty() || inner.contains("$$") {
        return None;
    }
    Some(inner.to_string())
}

/// Finds a balanced inline `$...$` span starting at byte index `start` (where `text[start] == '$'`).
fn find_inline_math(text: &str, start: usize) -> Option<(&str, usize)> {
    let bytes = text.as_bytes();
    let after = start + 1;
    if after >= bytes.len() || bytes[after].is_ascii_whitespace() {
        return None;
    }
    let mut j = after;
    while j < bytes.len() {
        if bytes[j] == b'$' && bytes[j - 1] != b'\\' {
            if j > after && !bytes[j - 1].is_ascii_whitespace() {
                let next_is_digit = bytes.get(j + 1).is_some_and(u8::is_ascii_digit);
                if !next_is_digit {
                    let inner = &text[after..j];
                    // Avoid matching prose currency ranges like "$5 to $10" where the content has
                    // multiple spaces and no math tokens.
                    if looks_like_math(inner) {
                        return Some((inner, j + 1));
                    }
                }
            }
            return None;
        }
        if bytes[j] == b'\n' {
            return None;
        }
        j += 1;
    }
    None
}

fn looks_like_math(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let has_math_sym = s.contains(['\\', '^', '_', '=', '+', '-', '*', '/', '{', '}', '(', ')', '<', '>']);
    if has_math_sym {
        return true;
    }
    // Single-token identifier or short symbol like `$x$` or `$n$`.
    !s.contains(' ') && s.chars().any(char::is_alphabetic)
}

fn render_display_math(tex: &str, out: &mut String) {
    out.push_str("<div class=\"math math-display\" data-tex=\"");
    push_escaped(out, tex);
    out.push_str("\">");
    out.push_str(&tex_to_mathml(tex, true));
    out.push_str("</div>\n");
}

/// Converts TeX math into standards-compliant MathML 3 with a KaTeX-compatible
/// `<annotation encoding="application/x-tex">` inside `<semantics>`.
pub fn tex_to_mathml(tex: &str, display: bool) -> String {
    let mut parser = TexParser::new(tex);
    let body = parser.parse_seq(None);
    let disp = if display { "block" } else { "inline" };
    let mut out = String::with_capacity(body.len() + tex.len() + 128);
    let _ = write!(
        out,
        "<math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"{disp}\"><semantics><mrow>{body}</mrow><annotation encoding=\"application/x-tex\">"
    );
    push_escaped(&mut out, tex);
    out.push_str("</annotation></semantics></math>");
    out
}

struct TexParser<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> TexParser<'a> {
    fn new(src: &'a str) -> Self {
        Self { src, pos: 0 }
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn skip_ws(&mut self) {
        while let Some(ch) = self.peek() {
            if ch.is_whitespace() {
                self.bump();
            } else {
                break;
            }
        }
    }

    fn parse_seq(&mut self, stop: Option<char>) -> String {
        let mut out = String::new();
        while let Some(ch) = self.peek() {
            if stop == Some(ch) {
                self.bump();
                break;
            }
            if ch.is_whitespace() {
                self.bump();
                continue;
            }
            if let Some(atom) = self.parse_scripted() {
                out.push_str(&atom);
            }
        }
        out
    }

    fn parse_scripted(&mut self) -> Option<String> {
        let base = self.parse_atom()?;
        let mut sub: Option<String> = None;
        let mut sup: Option<String> = None;
        loop {
            self.skip_ws();
            match self.peek() {
                Some('^') if sup.is_none() => {
                    self.bump();
                    self.skip_ws();
                    sup = Some(self.parse_arg());
                }
                Some('_') if sub.is_none() => {
                    self.bump();
                    self.skip_ws();
                    sub = Some(self.parse_arg());
                }
                _ => break,
            }
        }
        Some(match (sub, sup) {
            (Some(lo), Some(hi)) => format!("<msubsup>{base}{lo}{hi}</msubsup>"),
            (Some(lo), None) => format!("<msub>{base}{lo}</msub>"),
            (None, Some(hi)) => format!("<msup>{base}{hi}</msup>"),
            (None, None) => base,
        })
    }

    fn parse_arg(&mut self) -> String {
        self.skip_ws();
        match self.peek() {
            Some('{') => {
                self.bump();
                let inner = self.parse_seq(Some('}'));
                format!("<mrow>{inner}</mrow>")
            }
            Some(_) => self.parse_atom().unwrap_or_else(|| "<mrow></mrow>".into()),
            None => "<mrow></mrow>".into(),
        }
    }

    fn parse_bracket_opt(&mut self) -> Option<String> {
        self.skip_ws();
        if self.peek() != Some('[') {
            return None;
        }
        self.bump();
        let inner = self.parse_seq(Some(']'));
        Some(format!("<mrow>{inner}</mrow>"))
    }

    fn parse_atom(&mut self) -> Option<String> {
        self.skip_ws();
        let ch = self.peek()?;
        match ch {
            '{' => {
                self.bump();
                let inner = self.parse_seq(Some('}'));
                Some(format!("<mrow>{inner}</mrow>"))
            }
            '\\' => Some(self.parse_command()),
            '0'..='9' => {
                let start = self.pos;
                while let Some(c) = self.peek() {
                    if c.is_ascii_digit() || c == '.' {
                        self.bump();
                    } else {
                        break;
                    }
                }
                let mut s = String::from("<mn>");
                push_escaped(&mut s, &self.src[start..self.pos]);
                s.push_str("</mn>");
                Some(s)
            }
            c if c.is_ascii_alphabetic() => {
                self.bump();
                let mut s = String::from("<mi>");
                s.push(c);
                s.push_str("</mi>");
                Some(s)
            }
            '+' | '-' | '=' | '<' | '>' | '(' | ')' | '[' | ']' | ',' | ';' | ':' | '!' | '/' | '|' | '*' => {
                self.bump();
                let mapped = if ch == '-' { "−" } else { "" };
                let mut s = String::from("<mo>");
                if !mapped.is_empty() {
                    s.push_str(mapped);
                } else {
                    let mut buf = [0u8; 4];
                    push_escaped(&mut s, ch.encode_utf8(&mut buf));
                }
                s.push_str("</mo>");
                Some(s)
            }
            _ => {
                self.bump();
                let mut s = String::from("<mo>");
                let mut buf = [0u8; 4];
                push_escaped(&mut s, ch.encode_utf8(&mut buf));
                s.push_str("</mo>");
                Some(s)
            }
        }
    }

    fn parse_command(&mut self) -> String {
        self.bump(); // consume '\'
        let Some(first) = self.peek() else {
            return String::new();
        };
        if !first.is_ascii_alphabetic() {
            self.bump();
            return match first {
                ',' | ';' | ':' | ' ' => "<mspace width=\"0.167em\"/>".into(),
                '!' => String::new(),
                _ => {
                    let mut s = String::from("<mo>");
                    let mut buf = [0u8; 4];
                    push_escaped(&mut s, first.encode_utf8(&mut buf));
                    s.push_str("</mo>");
                    s
                }
            };
        }
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_ascii_alphabetic() {
                self.bump();
            } else {
                break;
            }
        }
        let cmd = &self.src[start..self.pos];
        match cmd {
            "frac" | "dfrac" | "tfrac" => {
                let num = self.parse_arg();
                let den = self.parse_arg();
                format!("<mfrac>{num}{den}</mfrac>")
            }
            "sqrt" => {
                let opt = self.parse_bracket_opt();
                let rad = self.parse_arg();
                match opt {
                    Some(idx) => format!("<mroot>{rad}{idx}</mroot>"),
                    None => format!("<msqrt>{rad}</msqrt>"),
                }
            }
            "text" | "textrm" | "mbox" => {
                let raw = self.read_braced_raw();
                let mut s = String::from("<mtext>");
                push_escaped(&mut s, &raw);
                s.push_str("</mtext>");
                s
            }
            "mathbf" | "boldsymbol" => {
                let raw = self.read_braced_raw();
                let mut s = String::from("<mi mathvariant=\"bold\">");
                push_escaped(&mut s, &raw);
                s.push_str("</mi>");
                s
            }
            "mathrm" => {
                let raw = self.read_braced_raw();
                let mut s = String::from("<mi mathvariant=\"normal\">");
                push_escaped(&mut s, &raw);
                s.push_str("</mi>");
                s
            }
            "mathbb" => {
                let raw = self.read_braced_raw();
                let mut s = String::from("<mi mathvariant=\"double-struck\">");
                push_escaped(&mut s, &raw);
                s.push_str("</mi>");
                s
            }
            "left" | "right" => {
                self.skip_ws();
                match self.peek() {
                    Some('.') => {
                        self.bump();
                        String::new()
                    }
                    Some('\\') => self.parse_command(),
                    Some(c) => {
                        self.bump();
                        let mut s = String::from("<mo stretchy=\"true\">");
                        let mut buf = [0u8; 4];
                        push_escaped(&mut s, c.encode_utf8(&mut buf));
                        s.push_str("</mo>");
                        s
                    }
                    None => String::new(),
                }
            }
            "quad" => "<mspace width=\"1em\"/>".into(),
            "qquad" => "<mspace width=\"2em\"/>".into(),
            _ => {
                if let Some((tag, sym)) = tex_symbol(cmd) {
                    format!("<{tag}>{sym}</{tag}>")
                } else {
                    let mut s = String::from("<mi>");
                    push_escaped(&mut s, cmd);
                    s.push_str("</mi>");
                    s
                }
            }
        }
    }

    fn read_braced_raw(&mut self) -> String {
        self.skip_ws();
        if self.peek() != Some('{') {
            return self.bump().map(|c| c.to_string()).unwrap_or_default();
        }
        self.bump();
        let mut depth = 1usize;
        let mut out = String::new();
        while let Some(c) = self.bump() {
            match c {
                '{' => {
                    depth += 1;
                    out.push(c);
                }
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    out.push(c);
                }
                _ => out.push(c),
            }
        }
        out
    }
}

fn tex_symbol(cmd: &str) -> Option<(&'static str, &'static str)> {
    Some(match cmd {
        // Lowercase Greek
        "alpha" => ("mi", "α"),
        "beta" => ("mi", "β"),
        "gamma" => ("mi", "γ"),
        "delta" => ("mi", "δ"),
        "epsilon" | "varepsilon" => ("mi", "ε"),
        "zeta" => ("mi", "ζ"),
        "eta" => ("mi", "η"),
        "theta" | "vartheta" => ("mi", "θ"),
        "iota" => ("mi", "ι"),
        "kappa" => ("mi", "κ"),
        "lambda" => ("mi", "λ"),
        "mu" => ("mi", "μ"),
        "nu" => ("mi", "ν"),
        "xi" => ("mi", "ξ"),
        "pi" => ("mi", "π"),
        "rho" => ("mi", "ρ"),
        "sigma" => ("mi", "σ"),
        "tau" => ("mi", "τ"),
        "upsilon" => ("mi", "υ"),
        "phi" | "varphi" => ("mi", "φ"),
        "chi" => ("mi", "χ"),
        "psi" => ("mi", "ψ"),
        "omega" => ("mi", "ω"),
        // Uppercase Greek
        "Gamma" => ("mi", "Γ"),
        "Delta" => ("mi", "Δ"),
        "Theta" => ("mi", "Θ"),
        "Lambda" => ("mi", "Λ"),
        "Xi" => ("mi", "Ξ"),
        "Pi" => ("mi", "Π"),
        "Sigma" => ("mi", "Σ"),
        "Phi" => ("mi", "Φ"),
        "Psi" => ("mi", "Ψ"),
        "Omega" => ("mi", "Ω"),
        // Operators & relations
        "infty" => ("mi", "∞"),
        "partial" => ("mo", "∂"),
        "nabla" => ("mo", "∇"),
        "sum" => ("mo", "∑"),
        "prod" => ("mo", "∏"),
        "int" => ("mo", "∫"),
        "pm" => ("mo", "±"),
        "mp" => ("mo", "∓"),
        "times" => ("mo", "×"),
        "cdot" => ("mo", "·"),
        "div" => ("mo", "÷"),
        "le" | "leq" => ("mo", "≤"),
        "ge" | "geq" => ("mo", "≥"),
        "ne" | "neq" => ("mo", "≠"),
        "approx" => ("mo", "≈"),
        "equiv" => ("mo", "≡"),
        "sim" => ("mo", "∼"),
        "to" | "rightarrow" => ("mo", "→"),
        "leftarrow" => ("mo", "←"),
        "leftrightarrow" => ("mo", "↔"),
        "Rightarrow" => ("mo", "⇒"),
        "Leftarrow" => ("mo", "⇐"),
        "Leftrightarrow" => ("mo", "⇔"),
        "in" => ("mo", "∈"),
        "notin" => ("mo", "∉"),
        "subset" => ("mo", "⊂"),
        "subseteq" => ("mo", "⊆"),
        "cup" => ("mo", "∪"),
        "cap" => ("mo", "∩"),
        "forall" => ("mo", "∀"),
        "exists" => ("mo", "∃"),
        "neg" | "lnot" => ("mo", "¬"),
        "land" => ("mo", "∧"),
        "lor" => ("mo", "∨"),
        "ldots" | "dots" => ("mo", "…"),
        "cdots" => ("mo", "⋯"),
        "sin" => ("mi", "sin"),
        "cos" => ("mi", "cos"),
        "tan" => ("mi", "tan"),
        "log" => ("mi", "log"),
        "ln" => ("mi", "ln"),
        "exp" => ("mi", "exp"),
        "lim" => ("mo", "lim"),
        "max" => ("mo", "max"),
        "min" => ("mo", "min"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::theme_pal;

    fn opts<'a>(pal: &'a Pal) -> ExportOpts<'a> {
        ExportOpts {
            title: "Test Note",
            pal,
            prose_font: "iA Writer Quattro S",
            code_font: "iA Writer Mono S",
            font_size: 16,
            vault_root: None,
            note_dir: "",
            embed_images: true,
        }
    }

    #[test]
    fn standalone_document_includes_theme_tokens_and_blocks() {
        let md = "---\ntitle: Spec\ntags: [rust, html]\n---\n\n# Heading One\n\nA **bold**, *italic*, ~~struck~~, ==marked==, `code`, [[Other Note]], and #topic[^1].\n\n> [!TIP]\n> Remember to test.\n\n- [x] Done task\n- [ ] Open task\n\n| Item | Count |\n| :--- | ---: |\n| Alpha | 42 |\n\n```rust\nfn answer() -> u32 { 42 }\n```\n\n[^1]: Footnote body.\n";
        let doc = blocks::build(md);
        let html = render_document(&doc, &opts(theme_pal("paper", false)));

        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("data-theme=\"light\""));
        assert!(html.contains("--bg: #f8f5ef;"));
        assert!(html.contains("<h1 id=\"heading-one\">Heading One</h1>"));
        assert!(html.contains("<strong>bold</strong>"));
        assert!(html.contains("<em>italic</em>"));
        assert!(html.contains("<del>struck</del>"));
        assert!(html.contains("<mark>marked</mark>"));
        assert!(html.contains("<code>code</code>"));
        assert!(html.contains("class=\"wikilink\""));
        assert!(html.contains("class=\"tag\""));
        assert!(html.contains("class=\"alert alert-tip\""));
        assert!(html.contains("type=\"checkbox\" disabled checked"));
        assert!(html.contains("class=\"num\""));
        assert!(html.contains("<span class=\"hl-kw\">fn</span>"));
        assert!(html.contains("class=\"footnotes\""));
        assert!(html.contains("id=\"fn-1\""));
    }

    #[test]
    fn dark_theme_tokens_match_palette() {
        let doc = blocks::build("# Dark\n\nText.\n");
        let html = render_document(&doc, &opts(theme_pal("ink", true)));
        assert!(html.contains("data-theme=\"dark\""));
        assert!(html.contains("--bg: #1f1d1a;"));
        assert!(html.contains("color-scheme: dark;"));
    }

    #[test]
    fn math_blocks_and_inline_math_emit_katex_compatible_mathml() {
        let md = "Inline $E = mc^2$ and currency $5 to $10 stays plain.\n\n$$\n\\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}\n$$\n\n```math\n\\sum_{i=1}^{n} i\n```\n";
        let doc = blocks::build(md);
        let html = render_document(&doc, &opts(theme_pal("paper", false)));

        assert!(html.contains("data-has-math=\"true\""));
        assert!(html.contains("<math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"inline\">"));
        assert!(html.contains("<msup><mi>c</mi><mn>2</mn></msup>"));
        assert!(html.contains("<annotation encoding=\"application/x-tex\">E = mc^2</annotation>"));
        assert!(html.contains("currency $5 to $10 stays plain."), "currency must not be mistaken for math: {html}");
        assert!(html.contains("<mfrac>"));
        assert!(html.contains("<msqrt>"));
        assert!(html.contains("<msubsup><mo>∑</mo>"));
    }

    #[test]
    fn local_image_embeds_as_data_uri_when_enabled() {
        let dir = std::env::temp_dir().join(format!("tarn-export-img-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("attachments")).unwrap();
        let tiny_png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3, 4];
        std::fs::write(dir.join("attachments/dot.png"), tiny_png).unwrap();

        let doc = blocks::build("![Dot](attachments/dot.png)\n");
        let embed_opts = ExportOpts {
            title: "Img",
            pal: theme_pal("paper", false),
            prose_font: "iA Writer Quattro S",
            code_font: "iA Writer Mono S",
            font_size: 16,
            vault_root: Some(&dir),
            note_dir: "",
            embed_images: true,
        };
        let html = render_document(&doc, &embed_opts);
        assert!(html.contains("src=\"data:image/png;base64,"), "local image should embed as data URI: {html}");

        let rel_opts = ExportOpts { embed_images: false, ..embed_opts };
        let frag = render_fragment(&doc, &rel_opts);
        assert!(frag.contains("src=\"attachments/dot.png\""), "relative path kept when embed_images=false: {frag}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn raw_html_and_javascript_links_are_escaped_safely() {
        let doc = blocks::build("<script>alert(1)</script>\n\n[click](javascript:alert(1))\n");
        let html = render_document(&doc, &opts(theme_pal("paper", false)));
        assert!(!html.contains("<script>"), "raw script tag must be escaped");
        assert!(!html.contains("href=\"javascript:"), "javascript href must be stripped");
    }

    #[test]
    fn exports_sub_sup_kbd_mark_details_and_mermaid_svg() {
        let md = "H~2~O and x^2^ with <kbd>Ctrl</kbd>+<kbd>K</kbd> and <mark>key</mark>.\n\n<details open>\n<summary>Info</summary>\n\nBody.\n\n</details>\n\n```mermaid\nflowchart LR\n  A --> B\n```\n";
        let doc = blocks::build(md);
        let html = render_document(&doc, &opts(theme_pal("paper", false)));
        assert!(html.contains("H<sub>2</sub>O"), "sub exported: {html}");
        assert!(html.contains("x<sup>2</sup>"), "sup exported: {html}");
        assert!(html.contains("<kbd>Ctrl</kbd>+<kbd>K</kbd>"), "kbd exported: {html}");
        assert!(html.contains("<mark>key</mark>"), "mark exported: {html}");
        assert!(html.contains("<details open>\n  <summary>Info</summary>"), "details exported: {html}");
        assert!(html.contains("class=\"mermaid-diagram\"") && html.contains("<svg"), "mermaid exported as inline SVG: {html}");
    }
}
