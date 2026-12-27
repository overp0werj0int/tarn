//! Markdown analysis shared by the editor, the preview, the panels and the MCP server.
//! It is a port of the design prototype's logic, so the results match it line for line.

use std::collections::BTreeMap;

/// The file name of a note without its folder and without `.md`.
pub fn base(p: &str) -> &str {
    let name = p.rsplit('/').next().unwrap_or(p);
    strip_md(name)
}

/// The folder part of a note path, or an empty string for a root note.
pub fn dir(p: &str) -> &str {
    p.rfind('/').map_or("", |i| &p[..i])
}

pub fn join(d: &str, n: &str) -> String {
    if d.is_empty() { n.to_string() } else { format!("{d}/{n}") }
}

pub fn strip_md(p: &str) -> &str {
    if p.len() >= 3 && p[p.len() - 3..].eq_ignore_ascii_case(".md") { &p[..p.len() - 3] } else { p }
}

/// If `rel` is a sync conflict copy (`<stem> (conflict <device>).md`, including numbered copies
/// `<stem> (conflict <device> 2).md`), returns `(original_rel, device)`.
pub fn conflict_origin(rel: &str) -> Option<(String, String)> {
    let d = dir(rel);
    let file = rel.rsplit('/').next().unwrap_or(rel);
    let (stem, ext) = file.rsplit_once('.')?;
    let without_close = stem.strip_suffix(')')?;
    let idx = without_close.rfind(" (conflict ")?;
    let orig_stem = &without_close[..idx];
    let device = without_close[idx + " (conflict ".len()..].trim();
    if orig_stem.is_empty() || device.is_empty() {
        return None;
    }
    Some((join(d, &format!("{orig_stem}.{ext}")), device.to_string()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffKind {
    Context,
    Removed,
    Added,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffKind,
    pub text: String,
}

/// Computes a line-by-line unified diff from `old` (local) to `new` (conflict/remote).
pub fn line_diff(old: &str, new: &str) -> Vec<DiffLine> {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let mut prefix = 0;
    while prefix < a.len() && prefix < b.len() && a[prefix] == b[prefix] {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < a.len() - prefix && suffix < b.len() - prefix && a[a.len() - 1 - suffix] == b[b.len() - 1 - suffix] {
        suffix += 1;
    }
    let mut out = Vec::with_capacity(a.len().max(b.len()));
    for line in &a[..prefix] {
        out.push(DiffLine { kind: DiffKind::Context, text: (*line).to_string() });
    }
    let ma = &a[prefix..a.len() - suffix];
    let mb = &b[prefix..b.len() - suffix];
    let (na, nb) = (ma.len(), mb.len());
    if na == 0 && nb == 0 {
        // identical middle
    } else if na.saturating_mul(nb) <= 400_000 {
        let cols = nb + 1;
        let mut dp = vec![0u32; (na + 1) * cols];
        for i in (0..na).rev() {
            for j in (0..nb).rev() {
                dp[i * cols + j] = if ma[i] == mb[j] {
                    dp[(i + 1) * cols + (j + 1)] + 1
                } else {
                    dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < na && j < nb {
            if ma[i] == mb[j] {
                out.push(DiffLine { kind: DiffKind::Context, text: ma[i].to_string() });
                i += 1;
                j += 1;
            } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
                out.push(DiffLine { kind: DiffKind::Removed, text: ma[i].to_string() });
                i += 1;
            } else {
                out.push(DiffLine { kind: DiffKind::Added, text: mb[j].to_string() });
                j += 1;
            }
        }
        while i < na {
            out.push(DiffLine { kind: DiffKind::Removed, text: ma[i].to_string() });
            i += 1;
        }
        while j < nb {
            out.push(DiffLine { kind: DiffKind::Added, text: mb[j].to_string() });
            j += 1;
        }
    } else {
        for line in ma {
            out.push(DiffLine { kind: DiffKind::Removed, text: (*line).to_string() });
        }
        for line in mb {
            out.push(DiffLine { kind: DiffKind::Added, text: (*line).to_string() });
        }
    }
    for line in &a[a.len() - suffix..] {
        out.push(DiffLine { kind: DiffKind::Context, text: (*line).to_string() });
    }
    out
}

/// Formats `line_diff(old, new)` as a standard unified diff with 3 lines of context.
/// Returns an empty string when `old` and `new` have identical lines.
pub fn unified_diff(path: &str, old: &str, new: &str) -> String {
    let diff = line_diff(old, new);
    if !diff.iter().any(|l| l.kind != DiffKind::Context) {
        return String::new();
    }
    let mut coords = Vec::with_capacity(diff.len());
    let (mut old_ln, mut new_ln) = (1usize, 1usize);
    for d in &diff {
        coords.push((old_ln, new_ln));
        match d.kind {
            DiffKind::Context => {
                old_ln += 1;
                new_ln += 1;
            }
            DiffKind::Removed => old_ln += 1,
            DiffKind::Added => new_ln += 1,
        }
    }
    const CTX: usize = 3;
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for (idx, d) in diff.iter().enumerate() {
        if d.kind == DiffKind::Context {
            continue;
        }
        let s = idx.saturating_sub(CTX);
        let e = (idx + CTX + 1).min(diff.len());
        if let Some(last) = ranges.last_mut()
            && s <= last.1
        {
            last.1 = last.1.max(e);
        } else {
            ranges.push((s, e));
        }
    }
    use std::fmt::Write;
    let mut out = String::new();
    let _ = writeln!(&mut out, "--- a/{path}");
    let _ = writeln!(&mut out, "+++ b/{path}");
    for (s, e) in ranges {
        let old_count = diff[s..e].iter().filter(|l| l.kind != DiffKind::Added).count();
        let new_count = diff[s..e].iter().filter(|l| l.kind != DiffKind::Removed).count();
        let old_start = if old_count == 0 { coords[s].0.saturating_sub(1) } else { coords[s].0 };
        let new_start = if new_count == 0 { coords[s].1.saturating_sub(1) } else { coords[s].1 };
        let _ = writeln!(&mut out, "@@ -{old_start},{old_count} +{new_start},{new_count} @@");
        for l in &diff[s..e] {
            let prefix = match l.kind {
                DiffKind::Context => ' ',
                DiffKind::Removed => '-',
                DiffKind::Added => '+',
            };
            let _ = writeln!(&mut out, "{prefix}{}", l.text);
        }
    }
    out
}

/// One Markdown heading section with hierarchical ref (`#3.1~k7f2`) and byte/line spans.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// Hierarchical section id without fingerprint, e.g. `"#1"`, `"#3.1"`.
    pub id: String,
    /// 4-char lowercase base36 content fingerprint, e.g. `"k7f2"`.
    pub fingerprint: String,
    /// Fingerprinted section ref, e.g. `"#3.1~k7f2"`.
    pub section_ref: String,
    /// Heading level (`1..=6`).
    pub level: usize,
    /// Cleaned heading title.
    pub title: String,
    /// 1-based inclusive start line of the heading.
    pub line_start: usize,
    /// 1-based inclusive end line of the section content.
    pub line_end: usize,
    /// Full byte range of the section (including trailing separator newlines before the next section).
    pub bytes: std::ops::Range<usize>,
    /// Byte range of the section content without trailing newlines.
    pub content_bytes: std::ops::Range<usize>,
}

/// Failure when resolving a section selector against a note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SectionError {
    NotFound(String),
    StaleFingerprint { section_ref: String, expected: String, current: String },
}

/// Short 4-char lowercase base36 content fingerprint for a section (`#3.1~k7f2`).
pub fn section_fingerprint(content: &str) -> String {
    use sha2::{Digest, Sha256};
    const ALPH: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let hash = Sha256::digest(content.as_bytes());
    let mut v = u32::from_be_bytes([hash[0], hash[1], hash[2], hash[3]]);
    let mut out = [b'0'; 4];
    for slot in out.iter_mut().rev() {
        *slot = ALPH[(v % 36) as usize];
        v /= 36;
    }
    String::from_utf8(out.to_vec()).unwrap_or_default()
}

fn clean_heading_title(raw: &str) -> String {
    let mut t = raw.to_string();
    while let Some(a) = t.find("<!--")
        && let Some(b) = t[a..].find("-->")
    {
        t.replace_range(a..a + b + 3, "");
    }
    let t = t.trim_end().trim_end_matches('#').trim_end();
    let clean = t.replace("**", "").replace("__", "").replace("[[", "").replace("]]", "");
    clean.chars().filter(|c| !matches!(c, '*' | '_' | '`')).collect()
}

fn heading_slug(s: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in s.trim().to_lowercase().chars() {
        if c.is_alphanumeric() {
            if dash && !out.is_empty() {
                out.push('-');
            }
            dash = false;
            out.push(c);
        } else if !out.is_empty() {
            dash = true;
        }
    }
    out
}

/// Parses every heading section in `text` with hierarchical IDs (`#1`, `#1.1`, ...),
/// short fingerprints (`#1.1~k7f2`), 1-based line ranges, and byte spans.
/// Skips leading YAML front matter and fenced code blocks.
pub fn sections(text: &str) -> Vec<Section> {
    let mut raw_heads: Vec<(usize, String, usize, usize)> = Vec::new();
    let mut fence = false;
    let mut in_front_matter = false;
    let mut off = 0usize;
    for (line_idx, seg) in text.split_inclusive('\n').enumerate() {
        let ln = seg.strip_suffix('\n').unwrap_or(seg);
        if line_idx == 0 && ln.trim_end() == "---" {
            in_front_matter = true;
            off += seg.len();
            continue;
        }
        if in_front_matter {
            if matches!(ln.trim_end(), "---" | "...") {
                in_front_matter = false;
            }
            off += seg.len();
            continue;
        }
        if ln.trim_start().starts_with("```") {
            fence = !fence;
            off += seg.len();
            continue;
        }
        if !fence
            && let Some((level, start)) = heading_line(ln)
        {
            let title = clean_heading_title(&ln[start..]);
            if !title.is_empty() {
                raw_heads.push((level, title, line_idx, off));
            }
        }
        off += seg.len();
    }

    let mut ancestors: Vec<(usize, usize, usize)> = Vec::new();
    let mut root_count = 0usize;
    let mut out = Vec::with_capacity(raw_heads.len());

    for (i, (level, title, line_idx, start_byte)) in raw_heads.iter().enumerate() {
        while ancestors.last().is_some_and(|&(lv, _, _)| lv >= *level) {
            ancestors.pop();
        }
        let my_idx = if let Some(parent) = ancestors.last_mut() {
            parent.2 += 1;
            parent.2
        } else {
            root_count += 1;
            root_count
        };
        ancestors.push((*level, my_idx, 0));
        let mut id = String::from("#");
        for (k, (_, idx, _)) in ancestors.iter().enumerate() {
            if k > 0 {
                id.push('.');
            }
            id.push_str(&idx.to_string());
        }

        let end_byte = raw_heads[i + 1..]
            .iter()
            .find(|(next_lv, _, _, _)| *next_lv <= *level)
            .map_or(text.len(), |(_, _, _, b)| *b);
        let raw_slice = &text[*start_byte..end_byte];
        let trimmed = raw_slice.trim_end_matches('\n');
        let content_end = *start_byte + trimmed.len();
        let line_start = line_idx + 1;
        let line_end = line_start + trimmed.bytes().filter(|&b| b == b'\n').count();
        let fingerprint = section_fingerprint(trimmed);
        let section_ref = format!("{id}~{fingerprint}");

        out.push(Section {
            id,
            fingerprint,
            section_ref,
            level: *level,
            title: title.clone(),
            line_start,
            line_end,
            bytes: *start_byte..end_byte,
            content_bytes: *start_byte..content_end,
        });
    }
    out
}

fn is_numeric_section_id(s: &str) -> bool {
    let body = s.strip_prefix('#').unwrap_or(s);
    !body.is_empty() && body.split('.').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

/// Resolves a section selector: fingerprinted ref (`#3.1~k7f2`), numeric id (`#3.1` or `3.1`),
/// or heading name/slug (optionally with `~xxxx` fingerprint).
pub fn resolve_section(text: &str, query: &str) -> Result<Section, SectionError> {
    let q = query.trim();
    if q.is_empty() {
        return Err(SectionError::NotFound(q.to_string()));
    }
    let (target, expected_fp) = match q.rsplit_once('~') {
        Some((head, fp)) if !head.is_empty() && fp.len() == 4 && fp.bytes().all(|b| b.is_ascii_alphanumeric()) => {
            (head.trim(), Some(fp))
        }
        _ => (q, None),
    };
    let all = sections(text);
    let found = if is_numeric_section_id(target) {
        let want = if target.starts_with('#') { target.to_string() } else { format!("#{target}") };
        all.into_iter().find(|s| s.id == want)
    } else {
        let clean_q = target.trim_start_matches('#').trim();
        let q_lower = clean_q.to_lowercase();
        let q_slug = heading_slug(clean_q);
        all.iter()
            .find(|s| s.title.to_lowercase() == q_lower)
            .or_else(|| {
                (!q_slug.is_empty())
                    .then(|| all.iter().find(|s| heading_slug(&s.title) == q_slug))
                    .flatten()
            })
            .cloned()
    };
    let Some(sec) = found else {
        return Err(SectionError::NotFound(q.to_string()));
    };
    if let Some(expected) = expected_fp
        && !sec.fingerprint.eq_ignore_ascii_case(expected)
    {
        return Err(SectionError::StaleFingerprint {
            section_ref: sec.section_ref,
            expected: expected.to_string(),
            current: sec.fingerprint,
        });
    }
    Ok(sec)
}

/// Replaces or appends within `sec`, preserving surrounding sections and original blank-line spacing.
pub fn splice_section(text: &str, sec: &Section, content: &str, append: bool) -> String {
    let body = content.replace("\r\n", "\n");
    let body = body.trim_end_matches('\n');
    let sep = &text[sec.content_bytes.end..sec.bytes.end];
    let replacement = if append {
        let old = &text[sec.content_bytes.clone()];
        let joined = if body.is_empty() {
            old.to_string()
        } else if old.is_empty() {
            body.to_string()
        } else {
            format!("{old}\n{body}")
        };
        format!("{joined}{sep}")
    } else if body.is_empty() {
        String::new()
    } else {
        let eff_sep = if sec.bytes.end < text.len() && sep.is_empty() { "\n" } else { sep };
        format!("{body}{eff_sep}")
    };
    let mut out = String::with_capacity(text.len() - (sec.bytes.end - sec.bytes.start) + replacement.len());
    out.push_str(&text[..sec.bytes.start]);
    out.push_str(&replacement);
    out.push_str(&text[sec.bytes.end..]);
    out
}


/// Makes a name safe as a file name: path separators and colons become dashes.
pub fn clean_name(s: &str) -> String {
    s.chars().map(|c| if matches!(c, '\\' | '/' | ':') { '-' } else { c }).collect::<String>().trim().to_string()
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Lowercased lookup from a note name (or a path without `.md`) to its path.
#[derive(Default, Clone, Hash)]
pub struct Names(BTreeMap<String, String>);

impl Names {
    pub fn build(files: &BTreeMap<String, String>) -> Names {
        let mut m = BTreeMap::new();
        for p in files.keys() {
            m.entry(base(p).to_lowercase()).or_insert_with(|| p.clone());
            m.insert(strip_md(p).to_lowercase(), p.clone());
        }
        Names(m)
    }
    pub fn resolve(&self, name: &str) -> Option<&str> {
        self.0.get(&name.trim().to_lowercase()).map(String::as_str)
    }
}

/// The target of a `[[link|alias]]`, without the alias.
pub fn link_target(inner: &str) -> String {
    inner.split('|').next().unwrap_or("").trim().replace('\u{a0}', " ")
}

/// A wiki link's note name and heading: `[[note#Heading|alias]]` gives ("note", "Heading").
/// An empty name points into the note the link is in.
pub fn wiki_parts(inner: &str) -> (String, Option<String>) {
    let t = link_target(inner);
    match t.split_once('#') {
        Some((name, frag)) => (name.trim().to_string(), Some(frag.trim().to_string()).filter(|f| !f.is_empty())),
        None => (t, None),
    }
}

/// CSS `text-wrap: pretty` keeps a paragraph from ending on one word. Joining the last two
/// words with a no-break space has the same effect on the last line.
pub fn pretty(t: &str) -> String {
    let t = t.trim_end();
    match t.rfind(' ') {
        Some(i) if t[..i].trim_end().contains(' ') => format!("{}\u{a0}{}", &t[..i], &t[i + 1..]),
        _ => t.to_string(),
    }
}

// ---------- Inline tokens ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tok {
    Code,
    Wiki,
    Bold,
    Italic,
    Strike,
    Link,
    Tag,
}

/// Finds inline Markdown tokens in one line, as the prototype's `inlineRe` does: the leftmost
/// match wins, and at one position the first kind in this order.
pub fn inline_tokens(s: &str) -> Vec<(Tok, std::ops::Range<usize>)> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if let Some((t, end)) = token_at(s, i) {
            out.push((t, i..end));
            i = end;
        } else {
            i += s[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out
}

fn prev_char(s: &str, i: usize) -> Option<char> {
    s[..i].chars().next_back()
}

/// Index of the first byte at or after `from` that is `stop`, scanning while `ok` holds.
fn scan(b: &[u8], from: usize, ok: impl Fn(u8) -> bool) -> usize {
    let mut j = from;
    while j < b.len() && ok(b[j]) {
        j += 1;
    }
    j
}

fn token_at(s: &str, i: usize) -> Option<(Tok, usize)> {
    let b = s.as_bytes();
    let at = |k: usize| b.get(k).copied();
    let c = b[i];
    // `code`
    if c == b'`' {
        let j = scan(b, i + 1, |x| x != b'`' && x != b'\n');
        if j > i + 1 && at(j) == Some(b'`') {
            return Some((Tok::Code, j + 1));
        }
    }
    // [[wiki]]
    if c == b'[' && at(i + 1) == Some(b'[') {
        let j = scan(b, i + 2, |x| x != b']' && x != b'\n');
        if j > i + 2 && at(j) == Some(b']') && at(j + 1) == Some(b']') {
            return Some((Tok::Wiki, j + 2));
        }
    }
    // **bold** or __bold__
    if (c == b'*' || c == b'_') && at(i + 1) == Some(c) {
        let j = scan(b, i + 2, |x| x != c && x != b'\n');
        if j > i + 2 && at(j) == Some(c) && at(j + 1) == Some(c) {
            return Some((Tok::Bold, j + 2));
        }
    }
    // *italic*
    if c == b'*'
        && let Some(n) = at(i + 1)
        && n != b'*'
        && !(n as char).is_whitespace()
    {
        let j = scan(b, i + 2, |x| x != b'*' && x != b'\n');
        if at(j) == Some(b'*') {
            return Some((Tok::Italic, j + 1));
        }
    }
    // _italic_ with no word character on either side
    if c == b'_'
        && !prev_char(s, i).is_some_and(is_word)
        && let Some(n) = at(i + 1)
        && n != b'_'
        && !(n as char).is_whitespace()
    {
        let j = scan(b, i + 2, |x| x != b'_' && x != b'\n');
        if at(j) == Some(b'_') && !s[j + 1..].chars().next().is_some_and(is_word) {
            return Some((Tok::Italic, j + 1));
        }
    }
    // ~~strike~~
    if c == b'~' && at(i + 1) == Some(b'~') {
        let j = scan(b, i + 2, |x| x != b'~' && x != b'\n');
        if j > i + 2 && at(j) == Some(b'~') && at(j + 1) == Some(b'~') {
            return Some((Tok::Strike, j + 2));
        }
    }
    // [text](url)
    if c == b'[' {
        let j = scan(b, i + 1, |x| x != b']' && x != b'\n');
        if j > i + 1 && at(j) == Some(b']') && at(j + 1) == Some(b'(') {
            let k = scan(b, j + 2, |x| x != b')' && !(x as char).is_whitespace());
            if k > j + 2 && at(k) == Some(b')') {
                return Some((Tok::Link, k + 1));
            }
        }
    }
    // #tag
    if c == b'#'
        && !prev_char(s, i).is_some_and(|p| is_word(p) || p == '#' || p == '&' || p == '/')
        && at(i + 1).is_some_and(|x| x.is_ascii_alphabetic())
    {
        let j = scan(b, i + 2, |x| x.is_ascii_alphanumeric() || x == b'_' || x == b'/' || x == b'-');
        return Some((Tok::Tag, j));
    }
    None
}

// ---------- Line kinds (source highlighting and list continuation) ----------

/// `^(#{1,6})(\s+)(.*)$`: the marker with its spaces, and the heading text.
pub fn heading_line(ln: &str) -> Option<(usize, usize)> {
    let h = ln.bytes().take_while(|&c| c == b'#').count();
    if !(1..=6).contains(&h) {
        return None;
    }
    let sp = ln[h..].chars().take_while(|c| c.is_whitespace()).map(char::len_utf8).sum::<usize>();
    if sp == 0 {
        return None;
    }
    Some((h, h + sp))
}

/// A list line: `^(\s*)([-*+]|\d+[.)])(\s+)(\[[ xX]\]\s)?(.*)$`.
#[derive(Clone, Debug)]
pub struct ListLine {
    pub indent: usize,
    /// The marker's byte range.
    pub marker: std::ops::Range<usize>,
    /// The end of the spaces after the marker.
    pub after: usize,
    /// The task box `[ ] ` byte range, with one trailing space.
    pub task: Option<std::ops::Range<usize>>,
    pub done: bool,
    /// The number of an ordered marker and its closing `.` or `)`.
    pub number: Option<(u64, char)>,
}

pub fn list_line(ln: &str) -> Option<ListLine> {
    let b = ln.as_bytes();
    let indent = ln.len() - ln.trim_start().len();
    let mut i = indent;
    let start = i;
    let mut number = None;
    match b.get(i) {
        Some(b'-' | b'*' | b'+') => i += 1,
        Some(c) if c.is_ascii_digit() => {
            let j = scan(b, i, |x| x.is_ascii_digit());
            match b.get(j) {
                Some(&p @ (b'.' | b')')) => {
                    number = Some((ln[i..j].parse::<u64>().unwrap_or(0), p as char));
                    i = j + 1;
                }
                _ => return None,
            }
        }
        _ => return None,
    }
    let marker = start..i;
    let sp = ln[i..].chars().take_while(|c| c.is_whitespace()).map(char::len_utf8).sum::<usize>();
    if sp == 0 {
        return None;
    }
    let after = i + sp;
    let mut task = None;
    let mut done = false;
    if b.get(after) == Some(&b'[')
        && b.get(after + 2) == Some(&b']')
        && let Some(&m) = b.get(after + 1)
        && matches!(m, b' ' | b'x' | b'X')
        && let Some(c) = ln[after + 3..].chars().next()
        && c.is_whitespace()
    {
        task = Some(after..after + 3 + c.len_utf8());
        done = m != b' ';
    }
    Some(ListLine { indent, marker, after, task, done, number })
}

// ---------- Document facts ----------

#[derive(Clone, Debug, PartialEq)]
pub struct Heading {
    pub level: usize,
    pub text: String,
    pub line: usize,
}

pub fn headings(text: &str) -> Vec<Heading> {
    let mut out = Vec::new();
    let mut fence = false;
    for (i, ln) in text.split('\n').enumerate() {
        if ln.trim_start().starts_with("```") {
            fence = !fence;
            continue;
        }
        if fence {
            continue;
        }
        if let Some((h, start)) = heading_line(ln) {
            let mut t = ln[start..].to_string();
            // Preview hides a comment in a heading, such as a map's `<!-- markmap: fold -->`.
            while let Some(a) = t.find("<!--")
                && let Some(b) = t[a..].find("-->")
            {
                t.replace_range(a..a + b + 3, "");
            }
            let t = t.trim_end().trim_end_matches('#').trim_end();
            if t.is_empty() {
                continue;
            }
            let clean = t.replace("**", "").replace("__", "").replace("[[", "").replace("]]", "");
            let clean: String = clean.chars().filter(|c| !matches!(c, '*' | '_' | '`')).collect();
            out.push(Heading { level: h, text: clean, line: i });
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub text: String,
    pub done: bool,
    pub line: usize,
}

/// Every Markdown task item (`- [ ] ...`, `- [x] ...`) outside front matter and fenced code blocks.
pub fn tasks(text: &str) -> Vec<Task> {
    let mut out = Vec::new();
    let mut fence = false;
    let mut lines = text.split('\n').enumerate().peekable();
    // Skip leading YAML front matter (`---` ... `---`).
    if let Some((_, first)) = lines.peek()
        && first.trim_end() == "---"
    {
        lines.next();
        for (_, ln) in lines.by_ref() {
            if matches!(ln.trim_end(), "---" | "...") {
                break;
            }
        }
    }
    for (i, ln) in lines {
        if ln.trim_start().starts_with("```") {
            fence = !fence;
            continue;
        }
        if fence {
            continue;
        }
        if let Some(l) = list_line(ln)
            && let Some(task) = l.task
        {
            let mut t = ln[task.end..].to_string();
            while let Some(a) = t.find("<!--")
                && let Some(b) = t[a..].find("-->")
            {
                t.replace_range(a..a + b + 3, "");
            }
            let clean = t.trim().replace("**", "").replace("__", "").replace("[[", "").replace("]]", "");
            let clean: String = clean.chars().filter(|c| !matches!(c, '*' | '_' | '`')).collect();
            let clean = clean.trim().to_string();
            if !clean.is_empty() {
                out.push(Task { text: clean, done: l.done, line: i });
            }
        }
    }
    out
}

fn strip_code(t: &str) -> std::borrow::Cow<'_, str> {
    if !t.contains('`') {
        return std::borrow::Cow::Borrowed(t);
    }
    // Remove fenced blocks, then inline code spans.
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    while let Some(a) = rest.find("```") {
        out.push_str(&rest[..a]);
        match rest[a + 3..].find("```") {
            Some(b) => rest = &rest[a + 3 + b + 3..],
            None => {
                rest = &rest[a..];
                break;
            }
        }
    }
    out.push_str(rest);
    let mut res = String::with_capacity(out.len());
    for line in out.split_inclusive('\n') {
        let mut l = line;
        while let Some(a) = l.find('`') {
            let Some(b) = l[a + 1..].find('`') else { break };
            if b == 0 {
                res.push_str(&l[..a + 1]);
                l = &l[a + 1..];
                continue;
            }
            res.push_str(&l[..a]);
            l = &l[a + 1 + b + 1..];
        }
        res.push_str(l);
    }
    std::borrow::Cow::Owned(res)
}

/// Every `#tag` in a note, lowercased and once each.
pub fn note_tags(text: &str) -> Vec<String> {
    let t = strip_code(text);
    let mut seen: Vec<String> = Vec::new();
    let b = t.as_bytes();
    for (i, c) in t.char_indices() {
        if c != '#' {
            continue;
        }
        let ok_before = match prev_char(&t, i) {
            None => true,
            Some(p) => p.is_whitespace() || p == '(',
        };
        if !ok_before || !b.get(i + 1).is_some_and(|x| x.is_ascii_alphabetic()) {
            continue;
        }
        let j = scan(b, i + 2, |x| x.is_ascii_alphanumeric() || x == b'_' || x == b'/' || x == b'-');
        let tag = t[i + 1..j].to_lowercase();
        if !seen.contains(&tag) {
            seen.push(tag);
        }
    }
    seen
}

/// Lowercased, deduplicated tag names from YAML front matter `tags:` / `tag:` fields
/// (inline `[a, b]`, comma-separated, single value, or bulleted list; leading `#` stripped).
pub fn frontmatter_tags(text: &str) -> Vec<String> {
    let Some(raw) = crate::front_matter::raw(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for f in crate::front_matter::parse(&raw) {
        if !matches!(f.key.to_ascii_lowercase().as_str(), "tags" | "tag") {
            continue;
        }
        let mut push = |s: &str| {
            let tag = s.trim().trim_start_matches('#').to_lowercase();
            if !tag.is_empty() && !out.contains(&tag) {
                out.push(tag);
            }
        };
        if let Some(items) = f.items {
            for it in items {
                push(&it);
            }
        } else {
            for part in f.value.split(',') {
                push(part);
            }
        }
    }
    out
}

/// Every tag carried by a note: inline `#tags` plus YAML front matter `tags:` / `tag:` values,
/// lowercased and deduplicated without a leading `#`.
pub fn all_tags(text: &str) -> Vec<String> {
    let mut out = note_tags(text);
    for t in frontmatter_tags(text) {
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// The `[[...]]` links in a text, as inner text.
pub fn wiki_links(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    let mut off = 0;
    while let Some(a) = rest.find("[[") {
        let after = &rest[a + 2..];
        let end = after.find([']', '\n']);
        match end {
            Some(e) if e > 0 && after[e..].starts_with("]]") => {
                out.push(&text[off + a + 2..off + a + 2 + e]);
                let adv = a + 2 + e + 2;
                off += adv;
                rest = &rest[adv..];
            }
            _ => {
                off += a + 2;
                rest = &rest[a + 2..];
            }
        }
    }
    out
}

/// One note linking to the active note, with its link count and a stripped 1-line context snippet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BacklinkInfo {
    pub path: String,
    pub count: usize,
    pub snippet: String,
}

/// Notes that link to `active`, with link count and a plain-text snippet from the first matching line.
pub fn backlink_infos(files: &BTreeMap<String, String>, active: &str) -> Vec<BacklinkInfo> {
    let b = base(active).to_lowercase();
    let full = strip_md(active).to_lowercase();
    let matches_target = |x: &str| {
        let t = wiki_parts(x).0.to_lowercase();
        !t.is_empty() && (t == b || t == full)
    };
    let mut out = Vec::new();
    for (p, t) in files {
        if p == active {
            continue;
        }
        let n = wiki_links(t).iter().filter(|x| matches_target(x)).count();
        if n == 0 {
            continue;
        }
        let snippet = t
            .split('\n')
            .find(|ln| wiki_links(ln).iter().any(|x| matches_target(x)))
            .map(|ln| {
                let (plain, _) = strip_line(ln);
                plain.split_whitespace().collect::<Vec<_>>().join(" ")
            })
            .unwrap_or_default();
        out.push(BacklinkInfo { path: p.clone(), count: n, snippet });
    }
    out
}

/// Notes that link to `active`, with the number of links in each.
pub fn backlinks(files: &BTreeMap<String, String>, active: &str) -> Vec<(String, usize)> {
    backlink_infos(files, active).into_iter().map(|b| (b.path, b.count)).collect()
}

/// The paragraph (run of non-blank lines) around byte `pos`, as first and last line index.
pub fn para_range(text: &str, pos: usize) -> (usize, usize) {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut li = 0;
    let mut acc = 0;
    while li < lines.len() - 1 {
        if pos <= acc + lines[li].len() {
            break;
        }
        acc += lines[li].len() + 1;
        li += 1;
    }
    if lines[li].trim().is_empty() {
        return (li, li);
    }
    let (mut a, mut b) = (li, li);
    while a > 0 && !lines[a - 1].trim().is_empty() {
        a -= 1;
    }
    while b < lines.len() - 1 && !lines[b + 1].trim().is_empty() {
        b += 1;
    }
    (a, b)
}

/// Fuzzy match of `q` in `s`: a score and the matched character indices.
pub fn fuzzy(q: &str, s: &str) -> Option<(f32, Vec<usize>)> {
    let ql: Vec<char> = q.to_lowercase().chars().collect();
    let sl: Vec<char> = s.to_lowercase().chars().collect();
    if ql.is_empty() {
        return Some((0.0, vec![]));
    }
    let slen = s.chars().count() as f32;
    if let Some(sub) = sl.windows(ql.len()).position(|w| w == ql.as_slice()) {
        let idx = (sub..sub + ql.len()).collect();
        let score = 1000.0 - sub as f32 * 2.0 - slen * 0.1 + if sub == 0 { 50.0 } else { 0.0 };
        return Some((score, idx));
    }
    let (mut j, mut prev, mut score) = (0usize, -2i64, 0.0f32);
    let mut idx = Vec::new();
    for (i, &c) in sl.iter().enumerate() {
        if j >= ql.len() {
            break;
        }
        if c == ql[j] {
            idx.push(i);
            let boundary = i == 0 || matches!(sl[i - 1], ' ' | '\t' | '/' | '_' | '-');
            score += if i as i64 == prev + 1 { 4.0 } else { 1.0 } + if boundary { 3.0 } else { 0.0 };
            prev = i as i64;
            j += 1;
        }
    }
    (j == ql.len()).then_some((score, idx))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub line: usize,
    /// Byte offset of the match in its line.
    pub col: usize,
    /// Byte offset of the match in the note.
    pub pos: usize,
}

#[derive(Clone, Debug)]
pub struct SearchResult {
    pub path: String,
    pub hits: Vec<Hit>,
    pub name_hit: bool,
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn whole_word_ok(text: &str, start: usize, end: usize) -> bool {
    !text[..start].chars().next_back().is_some_and(is_word_char)
        && !text[end..].chars().next().is_some_and(is_word_char)
}

/// Hard cap on returned in-note Find matches so pathological patterns never stall the UI.
pub const FIND_MATCH_CAP: usize = 10_000;
/// Raw regex match scan cap before whole-word filtering so dense patterns stay bounded.
const FIND_SCAN_CAP: usize = 100_000;
/// Guarded `regex::RegexBuilder` compiled program and DFA cache limits (`P-MD-03`).
const REGEX_SIZE_LIMIT: usize = 1 << 20;
const REGEX_DFA_SIZE_LIMIT: usize = 2 << 20;

/// Options controlling in-note Find (`Aa` case sensitivity, `W` whole word, `.*` regex).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FindOpts {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

/// Compiled in-note Find matcher: literal or guarded `regex::Regex`, built once per `(query, opts)`.
#[derive(Clone, Debug)]
pub struct FindMatcher {
    opts: FindOpts,
    kind: FindMatcherKind,
}

#[derive(Clone, Debug)]
enum FindMatcherKind {
    Empty,
    Literal(String),
    Regex(regex::Regex),
}

fn format_regex_error(err: regex::Error) -> String {
    let raw = match err {
        regex::Error::CompiledTooBig(_) => return "Regex too large".to_string(),
        regex::Error::Syntax(s) => s,
        other => other.to_string(),
    };
    let reason = raw
        .lines()
        .rev()
        .find_map(|ln| {
            let t = ln.trim();
            t.strip_prefix("error:").map(str::trim).filter(|s| !s.is_empty())
        })
        .or_else(|| raw.lines().rev().map(str::trim).find(|s| !s.is_empty()))
        .unwrap_or("invalid pattern");
    let msg = format!("Invalid regex: {reason}");
    let chars: Vec<char> = msg.chars().collect();
    if chars.len() > 54 {
        format!("{}…", chars[..53].iter().collect::<String>().trim_end())
    } else {
        msg
    }
}

impl FindMatcher {
    /// Compiles `q` under `opts`. Invalid or oversized regexes return a concise single-line error
    /// message for the Find bar's inline `error_line`.
    pub fn compile(q: &str, opts: FindOpts) -> Result<Self, String> {
        if q.is_empty() {
            return Ok(Self { opts, kind: FindMatcherKind::Empty });
        }
        if !opts.regex {
            return Ok(Self { opts, kind: FindMatcherKind::Literal(q.to_string()) });
        }
        let re = regex::RegexBuilder::new(q)
            .case_insensitive(!opts.case_sensitive)
            .multi_line(true)
            .size_limit(REGEX_SIZE_LIMIT)
            .dfa_size_limit(REGEX_DFA_SIZE_LIMIT)
            .build()
            .map_err(format_regex_error)?;
        Ok(Self { opts, kind: FindMatcherKind::Regex(re) })
    }

    /// Non-overlapping match byte ranges in `text`, capped at [`FIND_MATCH_CAP`].
    pub fn find_ranges(&self, text: &str) -> Vec<std::ops::Range<usize>> {
        match &self.kind {
            FindMatcherKind::Empty => Vec::new(),
            FindMatcherKind::Literal(q) => find_in_opts(text, q, self.opts.case_sensitive, self.opts.whole_word),
            FindMatcherKind::Regex(re) => {
                let mut out = Vec::new();
                for m in re.find_iter(text).take(FIND_SCAN_CAP) {
                    let r = m.range();
                    if !self.opts.whole_word || whole_word_ok(text, r.start, r.end) {
                        out.push(r);
                        if out.len() >= FIND_MATCH_CAP {
                            break;
                        }
                    }
                }
                out
            }
        }
    }

    /// True if `text` contains at least one match under this matcher.
    pub fn is_match(&self, text: &str) -> bool {
        match &self.kind {
            FindMatcherKind::Empty => false,
            FindMatcherKind::Literal(q) => !find_in_opts(text, q, self.opts.case_sensitive, self.opts.whole_word).is_empty(),
            FindMatcherKind::Regex(re) => {
                if !self.opts.whole_word {
                    return re.is_match(text);
                }
                re.find_iter(text).take(FIND_SCAN_CAP).any(|m| whole_word_ok(text, m.start(), m.end()))
            }
        }
    }

    /// Expands `replacement` for the single match at `range` (`$1`, `${name}`, `$0`, `$$` in regex
    /// mode; verbatim `replacement` in literal mode).
    pub fn expand_match(&self, text: &str, range: std::ops::Range<usize>, replacement: &str) -> Option<String> {
        match &self.kind {
            FindMatcherKind::Empty => None,
            FindMatcherKind::Literal(_) => Some(replacement.to_string()),
            FindMatcherKind::Regex(re) => {
                if range.start > text.len() || range.end > text.len() || !text.is_char_boundary(range.start) {
                    return None;
                }
                let caps = re.captures_at(text, range.start)?;
                let m = caps.get(0)?;
                if m.start() != range.start || m.end() != range.end {
                    return None;
                }
                let mut out = String::new();
                caps.expand(replacement, &mut out);
                Some(out)
            }
        }
    }

    /// All `(range, expanded_replacement)` pairs for Replace All, capped at [`FIND_MATCH_CAP`].
    pub fn replace_all_edits(&self, text: &str, replacement: &str) -> Vec<(std::ops::Range<usize>, String)> {
        match &self.kind {
            FindMatcherKind::Empty => Vec::new(),
            FindMatcherKind::Literal(q) => find_in_opts(text, q, self.opts.case_sensitive, self.opts.whole_word)
                .into_iter()
                .map(|r| (r, replacement.to_string()))
                .collect(),
            FindMatcherKind::Regex(re) => {
                let mut out = Vec::new();
                for caps in re.captures_iter(text).take(FIND_SCAN_CAP) {
                    let Some(m) = caps.get(0) else { continue };
                    let r = m.range();
                    if !self.opts.whole_word || whole_word_ok(text, r.start, r.end) {
                        let mut dst = String::new();
                        caps.expand(replacement, &mut dst);
                        out.push((r, dst));
                        if out.len() >= FIND_MATCH_CAP {
                            break;
                        }
                    }
                }
                out
            }
        }
    }
}

/// Literal, non-overlapping matches of `q` in `text`, at most 10000, with optional case-sensitive
/// and whole-word filtering (WR-116).
pub fn find_in_opts(text: &str, q: &str, case_sensitive: bool, whole_word: bool) -> Vec<std::ops::Range<usize>> {
    if q.is_empty() {
        return Vec::new();
    }
    let lower = if case_sensitive { String::new() } else { text.to_lowercase() };
    let ql = if case_sensitive { String::new() } else { q.to_lowercase() };
    // Lowercasing keeps byte offsets for nearly all text; where it would not, match ASCII case
    // only, on the text itself.
    let (hay, needle, ascii) = if case_sensitive {
        (text, q, false)
    } else if lower.len() == text.len() {
        (lower.as_str(), ql.as_str(), false)
    } else {
        (text, q, true)
    };
    let mut out = Vec::new();
    let mut at = 0;
    while at + needle.len() <= hay.len() && out.len() < FIND_MATCH_CAP {
        let hit = if ascii { hay.get(at..at + needle.len()).is_some_and(|w| w.eq_ignore_ascii_case(needle)) } else { hay[at..].starts_with(needle) };
        if hit && text.is_char_boundary(at) && text.is_char_boundary(at + needle.len()) {
            let end = at + needle.len();
            if !whole_word || whole_word_ok(text, at, end) {
                out.push(at..end);
                at = end;
            } else {
                at += hay[at..].chars().next().map_or(1, char::len_utf8);
            }
        } else {
            at += hay[at..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out
}

/// Case-insensitive full-text search, sorted as the prototype sorts.
pub fn search(files: &BTreeMap<String, String>, q: &str) -> Vec<SearchResult> {
    let ql = q.to_lowercase();
    let mut out = Vec::new();
    if ql.is_empty() {
        return out;
    }
    for (p, t) in files {
        // A locked note's text is sealed, so search has nothing to find in it.
        if t.starts_with(crate::lock::MAGIC) {
            continue;
        }
        let mut hits = Vec::new();
        let mut off = 0;
        for (li, ln) in t.split('\n').enumerate() {
            let low = ln.to_lowercase();
            // Lowercasing can change byte lengths; only trust offsets when it does not.
            if low.len() == ln.len() {
                let mut from = 0;
                while let Some(i) = low[from..].find(&ql) {
                    let col = from + i;
                    hits.push(Hit { line: li, col, pos: off + col });
                    from = col + ql.len().max(1);
                    if from >= low.len() {
                        break;
                    }
                }
            } else if low.contains(&ql) {
                hits.push(Hit { line: li, col: 0, pos: off });
            }
            off += ln.len() + 1;
        }
        let name_hit = base(p).to_lowercase().contains(&ql);
        if !hits.is_empty() || name_hit {
            out.push(SearchResult { path: p.clone(), hits, name_hit });
        }
    }
    out.sort_by(|a, b| {
        (b.name_hit as u8).cmp(&(a.name_hit as u8)).then(b.hits.len().cmp(&a.hits.len())).then_with(|| a.path.cmp(&b.path))
    });
    out
}

/// A search hit's line as the sidebar shows it (C17): its Markdown syntax gone, cut at word
/// edges to what `rows` lines of `cols` monospaced characters hold, with whole words ahead of
/// the match while they fit `before` characters, and "…" where it was cut. Returns the text and
/// the match's byte range in it. A match that is all syntax, such as a link's address, shows in
/// the line as written, so it is still marked.
pub fn snippet(line: &str, col: usize, len: usize, before: usize, cols: usize, rows: usize) -> (String, std::ops::Range<usize>) {
    let within = |plain: &str, map: &[usize]| -> Vec<usize> { (0..plain.len()).filter(|&i| plain.is_char_boundary(i) && (col..col + len).contains(&map[i])).collect() };
    let (mut plain, mut map) = strip_line(line);
    let mut inside = within(&plain, &map);
    if inside.is_empty() && len > 0 {
        let lead = line.len() - line.trim_start().len();
        plain = line.trim().to_string();
        map = (lead..lead + plain.len()).collect();
        inside = within(&plain, &map);
    }
    let m0 = inside.first().copied().unwrap_or_else(|| (0..plain.len()).find(|&i| map[i] >= col).unwrap_or(plain.len()));
    let m1 = inside.last().map_or(m0, |&i| i + plain[i..].chars().next().map_or(1, char::len_utf8));
    let space = |i: usize| plain.as_bytes()[i] == b' ';
    let starts: Vec<usize> = (0..=plain.len()).filter(|&i| plain.is_char_boundary(i) && (i == 0 || (i < plain.len() && !space(i) && space(i - 1)))).collect();
    let ends: Vec<usize> = (0..=plain.len()).filter(|&i| plain.is_char_boundary(i) && (i == plain.len() || (i > 0 && space(i) && !space(i - 1)))).collect();
    let show = |a: usize, b: usize| format!("{}{}{}", if a > 0 { "…" } else { "" }, &plain[a..b], if b < plain.len() { "…" } else { "" });
    // The match's own words always show.
    let first = starts.iter().rev().find(|&&a| a <= m0).copied().unwrap_or(0);
    let last = ends.iter().find(|&&b| b >= m1).copied().unwrap_or(plain.len());
    let a = starts
        .iter()
        .copied()
        .rev()
        .filter(|&a| a <= first)
        .take_while(|&a| plain[a..m0].chars().count() <= before && wrapped(&show(a, last), cols) <= rows)
        .last()
        .unwrap_or(first);
    let b = ends
        .iter()
        .copied()
        .filter(|&b| b >= last)
        .take_while(|&b| wrapped(&show(a, b), cols) <= rows)
        .last()
        .unwrap_or(last);
    let lead = if a > 0 { "…".len() } else { 0 };
    (show(a, b), m0 - a + lead..m1 - a + lead)
}

/// How many lines of `cols` monospaced characters `text` takes, broken at spaces.
fn wrapped(text: &str, cols: usize) -> usize {
    let (mut lines, mut used) = (1, 0);
    for w in text.split(' ').map(|w| w.chars().count()) {
        let need = if used == 0 { w } else { used + 1 + w };
        if need <= cols || used == 0 {
            used = need;
        } else {
            lines += 1 + (w.saturating_sub(1)) / cols.max(1);
            used = w % cols.max(1);
        }
    }
    lines
}

/// One line of Markdown as text: no heading, quote, list or task marks, and inline syntax
/// reduced to what it shows. Each byte of the text comes with its byte in `ln`.
fn strip_line(ln: &str) -> (String, Vec<usize>) {
    let mut i = ln.len() - ln.trim_start().len();
    loop {
        let rest = &ln[i..];
        let hashes = rest.len() - rest.trim_start_matches('#').len();
        if (1..=6).contains(&hashes) && rest[hashes..].starts_with(' ') {
            i += hashes + 1;
        } else if let Some(r) = rest.strip_prefix('>') {
            i += 1 + (r.len() - r.trim_start().len());
        } else if let Some(l) = list_line(rest) {
            i += l.task.map_or(l.after, |t| t.end).max(l.after);
        } else {
            break;
        }
    }
    let (mut out, mut map) = (String::new(), Vec::new());
    strip_inline(&ln[i..], i, &mut out, &mut map);
    let lead = out.len() - out.trim_start().len();
    (out.trim().to_string(), map[lead..lead + out.trim().len()].to_vec())
}

fn strip_inline(s: &str, base: usize, out: &mut String, map: &mut Vec<usize>) {
    let keep = |from: usize, to: usize, out: &mut String, map: &mut Vec<usize>| {
        out.push_str(&s[from..to]);
        map.extend((from..to).map(|k| base + k));
    };
    let mut at = 0;
    for (tok, r) in inline_tokens(s) {
        let mut upto = r.start;
        // An image's "!" goes with its link.
        if matches!(tok, Tok::Link) && s[..r.start].ends_with('!') {
            upto -= 1;
        }
        keep(at, upto, out, map);
        let t = &s[r.clone()];
        let inner = match tok {
            Tok::Tag => Some(0..t.len()),
            Tok::Code => {
                let n = t.len() - t.trim_start_matches('`').len();
                Some(n..t.len() - n)
            }
            Tok::Bold | Tok::Strike => Some(2..t.len() - 2),
            Tok::Italic => Some(1..t.len() - 1),
            Tok::Wiki => {
                let body = 2..t.len() - 2;
                Some(t[body.clone()].find('|').map_or(body.clone(), |bar| body.start + bar + 1..body.end))
            }
            Tok::Link => t.find("](").map(|close| 1..close),
        };
        match inner {
            Some(x) if x.start <= x.end && matches!(tok, Tok::Code | Tok::Tag) => keep(r.start + x.start, r.start + x.end, out, map),
            Some(x) if x.start <= x.end => strip_inline(&t[x.clone()], base + r.start + x.start, out, map),
            _ => keep(r.start, r.end, out, map),
        }
        at = r.end;
    }
    keep(at, s.len(), out, map);
}

/// Line index and byte offset of the line start for byte `pos`.
pub fn line_col(text: &str, pos: usize) -> (usize, usize) {
    let pos = pos.min(text.len());
    let mut line = 0;
    let mut ls = 0;
    for (i, b) in text.as_bytes()[..pos].iter().enumerate() {
        if *b == b'\n' {
            line += 1;
            ls = i + 1;
        }
    }
    (line, ls)
}

/// Byte offset where line `line` starts.
pub fn line_start(text: &str, line: usize) -> usize {
    let mut pos = 0;
    for _ in 0..line {
        match text[pos..].find('\n') {
            Some(n) => pos += n + 1,
            None => break,
        }
    }
    pos
}

/// Rewrites `[[old]]`, `[[old#Heading]]`, `[[old|alias]]`, and `[[old#Heading|alias]]` links to `new`, case-insensitively.
pub fn rewrite_links(text: &str, old: &str, new: &str) -> String {
    let old_l = old.trim().to_lowercase();
    rewrite_markdown_links_and_wikis(
        text,
        |target| target.trim().to_lowercase().eq(&old_l).then(|| new.to_string()),
        |_| None,
    )
}

/// Rewrites wiki links in `text` after moving a note from `old_path` to `new_path`.
/// Handles both path-qualified links (`[[Drafts/Plan]]`) and bare links (`[[Plan]]`) when the
/// note's basename also changes, preserving `#Heading` fragments and `|alias` labels.
pub fn rewrite_links_for_move(text: &str, old_path: &str, new_path: &str, new_base_unique: bool) -> String {
    rewrite_links_for_rename_in_note(text, "", "", old_path, new_path, true, new_base_unique)
}

/// Smart link rewriter for renaming or moving any file (`old_path` -> `new_path`, whether `.md`,
/// `.canvas`, or attachment) across a note currently at `source_old_path` (becoming
/// `source_new_path`). Updates:
/// - path-qualified and bare wikilinks & wiki embeds (`[[...]]`, `![[...]]`, with `#Heading` and `|alias`)
/// - standard Markdown links and image embeds (`[label](path)`, `![alt](path)`, `<path>`, `%20`, `#frag`, `"title"`)
/// - outbound relative Markdown links inside the moved note itself when its folder changes
/// Skips fenced code blocks, inline code spans, and external URLs.
pub fn rewrite_links_for_rename_in_note(
    text: &str,
    source_old_path: &str,
    source_new_path: &str,
    old_path: &str,
    new_path: &str,
    old_base_unique: bool,
    new_base_unique: bool,
) -> String {
    if old_path.eq_ignore_ascii_case(new_path) {
        return text.to_string();
    }
    let old_full = strip_md(old_path);
    let new_full = strip_md(new_path);
    let old_base = base(old_path);
    let new_base = base(new_path);
    let old_file = old_path.rsplit('/').next().unwrap_or(old_path);
    let new_file = new_path.rsplit('/').next().unwrap_or(new_path);
    let old_no_ext = strip_ext(old_path);
    let new_no_ext = strip_ext(new_path);
    let old_stem = strip_ext(old_file);
    let new_stem = strip_ext(new_file);
    let src_old_dir = dir(source_old_path);
    let src_new_dir = dir(source_new_path);
    let is_self = !source_old_path.is_empty() && source_old_path.eq_ignore_ascii_case(old_path);
    let same_dir_as_old = !source_old_path.is_empty() && src_old_dir.eq_ignore_ascii_case(dir(old_path));
    let can_rewrite_bare = old_base_unique || same_dir_as_old;
    let is_md = old_path.to_ascii_lowercase().ends_with(".md");

    rewrite_markdown_links_and_wikis(
        text,
        |target| {
            let t = target.trim();
            if t.is_empty() {
                return None;
            }
            // 1. Exact vault-relative path with extension (e.g. `Sub/Old.md`, `Canvases/A.canvas`).
            if t.eq_ignore_ascii_case(old_path) {
                return Some(new_path.to_string());
            }
            // 2. Exact vault-relative path without `.md` (or without `.canvas` / extension).
            if t.eq_ignore_ascii_case(old_full) {
                return Some(new_full.to_string());
            }
            if !is_md && t.eq_ignore_ascii_case(old_no_ext) {
                return Some(new_no_ext.to_string());
            }
            // 3. Relative wikilink (`./Old`, `../Sub/Old`, `../Sub/Old.md`).
            if (t.starts_with("./") || t.starts_with("../")) && !source_old_path.is_empty() {
                if let Some(res) = resolve(src_old_dir, t) {
                    let had_ext = res.eq_ignore_ascii_case(old_path);
                    let had_no_ext = res.eq_ignore_ascii_case(old_full) || (!is_md && res.eq_ignore_ascii_case(old_no_ext));
                    if had_ext || had_no_ext {
                        let dst = if had_ext { new_path } else if is_md { new_full } else { new_no_ext };
                        let mut rel = relative(src_new_dir, dst);
                        if t.starts_with("./") && !rel.starts_with("./") && !rel.starts_with("../") {
                            rel = format!("./{rel}");
                        }
                        return Some(rel);
                    }
                }
            }
            // 4. Bare filename or basename (`[[Old]]`, `[[Old.md]]`, `[[Board.canvas]]`).
            if !t.contains('/') && can_rewrite_bare {
                if t.eq_ignore_ascii_case(old_file) {
                    if !old_file.eq_ignore_ascii_case(new_file) || !new_base_unique {
                        return Some(if new_base_unique { new_file.to_string() } else { new_path.to_string() });
                    }
                } else if t.eq_ignore_ascii_case(old_base) {
                    if !old_base.eq_ignore_ascii_case(new_base) || !new_base_unique {
                        return Some(if new_base_unique { new_base.to_string() } else { new_full.to_string() });
                    }
                } else if !is_md && t.eq_ignore_ascii_case(old_stem) {
                    if !old_stem.eq_ignore_ascii_case(new_stem) || !new_base_unique {
                        return Some(if new_base_unique { new_stem.to_string() } else { new_no_ext.to_string() });
                    }
                }
            }
            None
        },
        |dest| {
            rewrite_md_dest_for_path_change(
                dest,
                src_old_dir,
                src_new_dir,
                old_path,
                new_path,
                old_full,
                new_full,
                is_self,
            )
        },
    )
}

/// Smart link rewriter when folder `old_folder` is renamed to `new_folder`. Rewrites both
/// wikilinks (`[[OldDir/Note]]`, `[[OldDir/Note.md]]`, `![[OldDir/img.png]]`) and Markdown links /
/// image embeds (`[a](OldDir/Note.md)`, `![](../OldDir/img.png)`) referencing anything inside
/// `old_folder/`, preserving `#Heading`, `|alias`, `"title"`, and relative path style.
pub fn rewrite_links_for_folder_rename(
    text: &str,
    source_old_path: &str,
    source_new_path: &str,
    old_folder: &str,
    new_folder: &str,
) -> String {
    if old_folder.is_empty() || old_folder.eq_ignore_ascii_case(new_folder) {
        return text.to_string();
    }
    let old_pre = format!("{old_folder}/");
    let new_pre = format!("{new_folder}/");
    let src_old_dir = dir(source_old_path);
    let src_new_dir = dir(source_new_path);

    rewrite_markdown_links_and_wikis(
        text,
        |target| {
            let t = target.trim();
            if t.is_empty() {
                return None;
            }
            if let Some(rest) = strip_prefix_ci(t, &old_pre) {
                return Some(format!("{new_pre}{rest}"));
            }
            if (t.starts_with("./") || t.starts_with("../"))
                && let Some(res) = resolve(src_old_dir, t)
                && let Some(rest) = strip_prefix_ci(&res, &old_pre)
            {
                let remapped = format!("{new_pre}{rest}");
                let mut rel = relative(src_new_dir, &remapped);
                if t.starts_with("./") && !rel.starts_with("./") && !rel.starts_with("../") {
                    rel = format!("./{rel}");
                }
                return Some(rel);
            }
            None
        },
        |dest| rewrite_md_dest_for_folder_rename(dest, src_old_dir, src_new_dir, &old_pre, &new_pre),
    )
}

fn strip_ext(p: &str) -> &str {
    let fname = p.rsplit('/').next().unwrap_or(p);
    match fname.rfind('.') {
        Some(dot) if dot > 0 => &p[..p.len() - (fname.len() - dot)],
        _ => p,
    }
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() < prefix.len() || !s.is_char_boundary(prefix.len()) {
        return None;
    }
    s[..prefix.len()].eq_ignore_ascii_case(prefix).then(|| &s[prefix.len()..])
}

fn is_external_dest(raw: &str) -> bool {
    if raw.is_empty() || raw.starts_with('#') {
        return true;
    }
    if let Some(colon) = raw.find(':') {
        let before = &raw[..colon];
        if !before.is_empty()
            && !before.contains('/')
            && before.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
        {
            return true;
        }
    }
    false
}

/// Splits a Markdown link destination `(...)` interior into `(lead_ws, angled, path, frag, tail)`.
fn split_md_dest(raw: &str) -> Option<(&str, bool, &str, &str, &str)> {
    let lead_len = raw.len() - raw.trim_start().len();
    let lead = &raw[..lead_len];
    let rest = &raw[lead_len..];
    if let Some(after_lt) = rest.strip_prefix('<') {
        let close = after_lt.find('>')?;
        let url = &after_lt[..close];
        let tail = &after_lt[close + 1..];
        let (path, frag) = match url.find('#') {
            Some(i) => (&url[..i], &url[i..]),
            None => (url, ""),
        };
        return Some((lead, true, path, frag, tail));
    }
    let url_end = rest.find(|c: char| c.is_ascii_whitespace()).unwrap_or(rest.len());
    let url = &rest[..url_end];
    let tail = &rest[url_end..];
    let (path, frag) = match url.find('#') {
        Some(i) => (&url[..i], &url[i..]),
        None => (url, ""),
    };
    Some((lead, false, path, frag, tail))
}

fn format_md_dest(lead: &str, angled: bool, new_path: &str, frag: &str, tail: &str, had_leading_slash: bool, had_dot_slash: bool) -> String {
    let mut path = new_path.to_string();
    if had_leading_slash && !path.starts_with('/') {
        path = format!("/{path}");
    } else if had_dot_slash && !path.starts_with("./") && !path.starts_with("../") {
        path = format!("./{path}");
    }
    if angled {
        format!("{lead}<{path}{frag}>{tail}")
    } else {
        format!("{lead}{}{frag}{tail}", link_path(&path))
    }
}

#[allow(clippy::too_many_arguments)]
fn rewrite_md_dest_for_path_change(
    dest: &str,
    src_old_dir: &str,
    src_new_dir: &str,
    old_path: &str,
    new_path: &str,
    old_full: &str,
    new_full: &str,
    is_self: bool,
) -> Option<String> {
    let (lead, angled, raw_path, frag, tail) = split_md_dest(dest)?;
    if is_external_dest(raw_path) {
        return None;
    }
    let had_leading_slash = raw_path.starts_with('/');
    let had_dot_slash = raw_path.starts_with("./");
    let decoded = if angled { raw_path.to_string() } else { percent_decode(raw_path) };

    // 1. Check relative resolution from the source note's directory.
    let resolved_rel = resolve(src_old_dir, &decoded);
    if let Some(ref res) = resolved_rel {
        if res.eq_ignore_ascii_case(old_path) {
            let next = if had_leading_slash { new_path.to_string() } else { relative(src_new_dir, new_path) };
            return Some(format_md_dest(lead, angled, &next, frag, tail, had_leading_slash, had_dot_slash));
        }
        if res.eq_ignore_ascii_case(old_full) {
            let next = if had_leading_slash { new_full.to_string() } else { relative(src_new_dir, new_full) };
            return Some(format_md_dest(lead, angled, &next, frag, tail, had_leading_slash, had_dot_slash));
        }
    }
    // 2. Fallback: vault-root-relative path written from inside a subfolder without `../`.
    if !had_leading_slash && !decoded.starts_with("./") && !decoded.starts_with("../") && !src_old_dir.is_empty() {
        if decoded.eq_ignore_ascii_case(old_path) {
            return Some(format_md_dest(lead, angled, new_path, frag, tail, false, false));
        }
        if decoded.eq_ignore_ascii_case(old_full) {
            return Some(format_md_dest(lead, angled, new_full, frag, tail, false, false));
        }
    }
    // 3. Outbound relative link inside a moved note whose directory changed: re-relativize target.
    if is_self
        && !had_leading_slash
        && !src_old_dir.eq_ignore_ascii_case(src_new_dir)
        && let Some(res) = resolved_rel
        && !res.is_empty()
    {
        let next = relative(src_new_dir, &res);
        if next != decoded {
            return Some(format_md_dest(lead, angled, &next, frag, tail, false, had_dot_slash));
        }
    }
    None
}

fn rewrite_md_dest_for_folder_rename(
    dest: &str,
    src_old_dir: &str,
    src_new_dir: &str,
    old_pre: &str,
    new_pre: &str,
) -> Option<String> {
    let (lead, angled, raw_path, frag, tail) = split_md_dest(dest)?;
    if is_external_dest(raw_path) {
        return None;
    }
    let had_leading_slash = raw_path.starts_with('/');
    let had_dot_slash = raw_path.starts_with("./");
    let decoded = if angled { raw_path.to_string() } else { percent_decode(raw_path) };

    if let Some(res) = resolve(src_old_dir, &decoded)
        && let Some(rest) = strip_prefix_ci(&res, old_pre)
    {
        let remapped = format!("{new_pre}{rest}");
        let next = if had_leading_slash { remapped } else { relative(src_new_dir, &remapped) };
        if next != decoded.trim_start_matches('/') {
            return Some(format_md_dest(lead, angled, &next, frag, tail, had_leading_slash, had_dot_slash));
        }
    }
    // Vault-root-relative path from inside a subfolder (e.g. `OldDir/Note.md` from `Other/Doc.md`).
    if !had_leading_slash
        && !decoded.starts_with("./")
        && !decoded.starts_with("../")
        && let Some(rest) = strip_prefix_ci(&decoded, old_pre)
    {
        let remapped = format!("{new_pre}{rest}");
        return Some(format_md_dest(lead, angled, &remapped, frag, tail, false, false));
    }
    None
}

/// Walks Markdown text while skipping fenced code blocks and inline code spans, invoking
/// `on_wiki` for every `[[target]]` (also inside `![[target]]`) and `on_md` for every
/// `[...](dest)` (also inside `![...](dest)`).
fn rewrite_markdown_links_and_wikis(
    text: &str,
    mut on_wiki: impl FnMut(&str) -> Option<String>,
    mut on_md: impl FnMut(&str) -> Option<String>,
) -> String {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0usize;
    let mut fence: Option<(u8, usize)> = None;
    let mut at_line_start = true;

    while i < len {
        // Track fenced code blocks (``` or ~~~) at line starts.
        if at_line_start {
            let mut j = i;
            let mut spaces = 0usize;
            while j < len && bytes[j] == b' ' && spaces < 3 {
                j += 1;
                spaces += 1;
            }
            if j < len && (bytes[j] == b'`' || bytes[j] == b'~') {
                let ch = bytes[j];
                let mut n = 0usize;
                while j + n < len && bytes[j + n] == ch {
                    n += 1;
                }
                if n >= 3 {
                    let line_end = text[i..].find('\n').map_or(len, |k| i + k + 1);
                    if let Some((fch, fn_)) = fence {
                        let rest = text[j + n..line_end].trim();
                        if ch == fch && n >= fn_ && rest.is_empty() {
                            fence = None;
                        }
                    } else if ch == b'~' || !text[j + n..line_end].contains('`') {
                        fence = Some((ch, n));
                    }
                    out.push_str(&text[i..line_end]);
                    i = line_end;
                    at_line_start = true;
                    continue;
                }
            }
            if fence.is_some() {
                let line_end = text[i..].find('\n').map_or(len, |k| i + k + 1);
                out.push_str(&text[i..line_end]);
                i = line_end;
                at_line_start = true;
                continue;
            }
        }

        let b = bytes[i];
        // Skip inline code spans (`...`).
        if b == b'`' {
            let mut ticks = 0usize;
            while i + ticks < len && bytes[i + ticks] == b'`' {
                ticks += 1;
            }
            let start = i;
            let mut j = i + ticks;
            let mut closed = None;
            while j < len {
                if bytes[j] == b'`' {
                    let mut m = 0usize;
                    while j + m < len && bytes[j + m] == b'`' {
                        m += 1;
                    }
                    if m == ticks {
                        closed = Some(j + m);
                        break;
                    }
                    j += m;
                } else {
                    j += 1;
                }
            }
            let end = closed.unwrap_or(i + ticks);
            out.push_str(&text[start..end]);
            at_line_start = text[start..end].ends_with('\n');
            i = end;
            continue;
        }

        // Wikilink `[[...]]` (also handles `![[...]]` since `!` was already emitted).
        if b == b'[' && i + 1 < len && bytes[i + 1] == b'[' {
            if let Some(rel_end) = text[i + 2..].find("]]") {
                let inner = &text[i + 2..i + 2 + rel_end];
                if !inner.contains('\n') {
                    let (target, suffix) = match inner.find(['#', '|']) {
                        Some(k) => (&inner[..k], &inner[k..]),
                        None => (inner, ""),
                    };
                    if let Some(next_target) = on_wiki(target) {
                        out.push_str("[[");
                        out.push_str(&next_target);
                        out.push_str(suffix);
                        out.push_str("]]");
                    } else {
                        out.push_str(&text[i..i + 2 + rel_end + 2]);
                    }
                    i += 2 + rel_end + 2;
                    at_line_start = false;
                    continue;
                }
            }
        }

        // Standard Markdown link / image destination `](...)`.
        if b == b']' && i + 1 < len && bytes[i + 1] == b'(' {
            if let Some(close) = find_md_link_close(bytes, i + 2) {
                let dest = &text[i + 2..close];
                if !dest.contains('\n') {
                    if let Some(next_dest) = on_md(dest) {
                        out.push_str("](");
                        out.push_str(&next_dest);
                        out.push(')');
                    } else {
                        out.push_str(&text[i..=close]);
                    }
                    i = close + 1;
                    at_line_start = false;
                    continue;
                }
            }
        }

        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        at_line_start = ch == '\n';
        i += ch.len_utf8();
    }
    out
}

/// Finds the closing `)` of a Markdown link destination starting at `start` (after `](`),
/// respecting `<...>` angle destinations, balanced parentheses, and quoted titles.
fn find_md_link_close(bytes: &[u8], start: usize) -> Option<usize> {
    let mut i = start;
    let len = bytes.len();
    while i < len && bytes[i] == b' ' {
        i += 1;
    }
    let mut depth = 0usize;
    let mut in_angle = false;
    let mut quote: Option<u8> = None;
    while i < len {
        let b = bytes[i];
        if b == b'\n' {
            return None;
        }
        if b == b'\\' && i + 1 < len {
            i += 2;
            continue;
        }
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if in_angle {
            if b == b'>' {
                in_angle = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'<' if i == start || bytes[i - 1] == b' ' => in_angle = true,
            b'"' | b'\'' => quote = Some(b),
            b'(' => depth += 1,
            b')' => {
                if depth == 0 {
                    return Some(i);
                }
                depth -= 1;
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The file types the preview shows as images, and that sync carries next to the notes.
pub const IMAGE_EXT: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif"];

/// Whether a path names an image file, by its extension.
pub fn is_image(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, e)| IMAGE_EXT.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// An image in a note: `![alt](src)`, or `![[name]]` as other Markdown apps write an embed.
#[derive(Clone, Debug, PartialEq)]
pub struct Img {
    pub alt: String,
    pub src: String,
    /// Written as `![[name]]`: `src` is a file name to find anywhere in the folder.
    pub embed: bool,
}

/// The path or URL of `![alt](…)`: without `<…>`, without a `"title"`, with `%20` and the
/// other escapes decoded for paths.
pub fn image_src(raw: &str) -> String {
    let t = raw.trim();
    if let Some(inner) = t.strip_prefix('<').and_then(|r| r.strip_suffix('>')) {
        return inner.to_string();
    }
    let t = match t.find(" \"") {
        Some(i) => &t[..i],
        None => t,
    };
    if t.contains("://") {
        return t.to_string();
    }
    percent_decode(t)
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit() {
            let hexval = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
            out.push(hexval(b[i + 1]) * 16 + hexval(b[i + 2]));
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// A path for a Markdown link: spaces and the characters that end a link become escapes.
pub fn link_path(p: &str) -> String {
    let mut out = String::with_capacity(p.len());
    for c in p.chars() {
        match c {
            ' ' => out.push_str("%20"),
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            _ => out.push(c),
        }
    }
    out
}

/// `to` written relative to the folder `from_dir`, both relative to the notes folder, with
/// `../` to go up.
pub fn relative(from_dir: &str, to: &str) -> String {
    let a: Vec<&str> = from_dir.split('/').filter(|s| !s.is_empty()).collect();
    let b: Vec<&str> = to.split('/').filter(|s| !s.is_empty()).collect();
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let mut parts: Vec<&str> = vec![".."; a.len() - same];
    parts.extend(&b[same..]);
    parts.join("/")
}

/// `rel` inside the folder `dir`, with `.` and `..` resolved. None when it leaves the notes
/// folder.
pub fn resolve(dir: &str, rel: &str) -> Option<String> {
    let mut parts: Vec<&str> = if rel.starts_with('/') { Vec::new() } else { dir.split('/').filter(|s| !s.is_empty()).collect() };
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    Some(parts.join("/"))
}
