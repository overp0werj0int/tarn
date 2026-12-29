//! Pure YAML front-matter fence splitting and field parsing (`BLK-04`).
//!
//! Leaf module with zero dependencies on other crate modules, shared by `md`, `blocks`, `map`,
//! and `board`.

pub struct Split {
    pub raw: String,
    /// Lines the front matter takes, through its closing fence or blank line.
    pub end: usize,
    /// The source with those lines blanked.
    pub body: String,
}

pub struct RawField {
    pub key: String,
    pub value: String,
    pub items: Option<Vec<String>>,
}

/// Extracts only the raw front-matter text without allocating or scanning the note body.
pub fn raw(src: &str) -> Option<String> {
    let mut lines = src.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l));
    let first = lines.next()?;
    let first = first.strip_prefix('\u{feff}').unwrap_or(first);
    if first == "---" {
        let mut out = Vec::new();
        for l in lines {
            if l == "---" || l == "..." {
                return Some(out.join("\n"));
            }
            out.push(l);
        }
        return None;
    }
    if !bare_key(first) {
        return None;
    }
    let mut head = vec![first];
    for l in lines {
        if l.trim().is_empty() {
            break;
        }
        head.push(l);
    }
    let n = bare_len(&head)?;
    Some(head[..n].join("\n"))
}

pub fn split(src: &str) -> Option<Split> {
    let mut lines: Vec<&str> = src.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    if let Some(f) = lines.first_mut() {
        *f = f.strip_prefix('\u{feff}').unwrap_or(f);
    }
    fenced(&lines).or_else(|| bare(&lines))
}

fn cut(lines: &[&str], from: usize, to: usize, end: usize) -> Split {
    let body = std::iter::repeat_n("", end).chain(lines[end..].iter().copied()).collect::<Vec<_>>().join("\n");
    Split { raw: lines[from..to].join("\n"), end, body }
}

fn fenced(lines: &[&str]) -> Option<Split> {
    if lines.first() != Some(&"---") {
        return None;
    }
    let i = lines.iter().skip(1).position(|l| *l == "---" || *l == "...")? + 1;
    Some(cut(lines, 1, i, i + 1))
}

fn bare_key(l: &str) -> bool {
    let b = l.as_bytes();
    if b.is_empty() || !(b[0].is_ascii_alphabetic() || b[0] == b'_') {
        return false;
    }
    let n = b.iter().take_while(|c| c.is_ascii_alphanumeric() || **c == b'_' || **c == b'-').count();
    b.get(n) == Some(&b':') && matches!(b.get(n + 1), None | Some(b' '))
}

/// How many lines bare front matter takes at the top of `lines`, up to the blank line
/// that ends it.
pub fn bare_len(lines: &[&str]) -> Option<usize> {
    let mut keys = 0;
    let mut i = 0;
    while i < lines.len() && !lines[i].trim().is_empty() {
        if bare_key(lines[i]) {
            keys += 1;
        } else if !(keys > 0 && lines[i].starts_with(char::is_whitespace)) {
            return None;
        }
        i += 1;
    }
    (keys >= 2).then_some(i)
}

fn bare(lines: &[&str]) -> Option<Split> {
    let i = bare_len(lines)?;
    Some(cut(lines, 0, i, (i + 1).min(lines.len())))
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    let b = v.as_bytes();
    if b.len() >= 2 && ((b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'')) {
        return v[1..v.len() - 1].to_string();
    }
    // ` # comment` at the end goes.
    match v.char_indices().find(|&(k, c)| c == '#' && k > 0 && v[..k].ends_with(char::is_whitespace)) {
        Some((k, _)) => v[..k].trim_end().to_string(),
        None => v.to_string(),
    }
}

fn flow_list(v: &str) -> Vec<String> {
    let inner = &v.trim()[1..v.trim().len() - 1];
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for c in inner.chars() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
                cur.push(c);
            }
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                cur.push(c);
            }
            None if c == ',' => out.push(unquote(&std::mem::take(&mut cur))),
            None => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        out.push(unquote(&cur));
    }
    out.into_iter().filter(|s| !s.is_empty()).collect()
}

fn indent(l: &str) -> usize {
    l.len() - l.trim_start_matches(' ').len()
}

/// `key:` and the rest of a line: `^([A-Za-z0-9_][A-Za-z0-9_ .-]*?)\s*:(?:\s+(.*))?$`.
fn key_line(l: &str) -> Option<(String, String)> {
    let b = l.as_bytes();
    if b.is_empty() || !(b[0].is_ascii_alphanumeric() || b[0] == b'_') {
        return None;
    }
    for (k, c) in l.char_indices() {
        if c == ':' {
            let after = &l[k + 1..];
            if after.is_empty() || after.starts_with(char::is_whitespace) {
                return Some((l[..k].trim_end().to_string(), after.trim().to_string()));
            }
        }
        if !(c.is_ascii_alphanumeric() || matches!(c, '_' | ' ' | '.' | '-' | '\t')) {
            return None;
        }
    }
    None
}

pub fn parse(raw: &str) -> Vec<RawField> {
    let lines: Vec<&str> = raw.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let Some((key, rest)) = key_line(line).filter(|_| indent(line) == 0) else {
            i += 1;
            continue;
        };
        i += 1;
        let mut body: Vec<&str> = Vec::new();
        while i < lines.len() && (lines[i].trim().is_empty() || indent(lines[i]) > 0 || lines[i].starts_with("- ")) {
            if lines[i].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
                break;
            }
            body.push(lines[i]);
            i += 1;
        }
        while body.last().is_some_and(|l| l.trim().is_empty()) {
            body.pop();
        }
        let trimmed: Vec<&str> = body.iter().map(|l| l.trim()).collect();
        if matches!(rest.as_str(), ">" | "|" | ">+" | ">-" | "|+" | "|-") {
            let text = trimmed.join("\n");
            let value = if rest.starts_with('|') { text } else { fold(&text) };
            out.push(RawField { key, value, items: None });
        } else if rest.is_empty() && !body.is_empty() && body.iter().all(|l| l.trim().is_empty() || l.trim_start().starts_with("- ")) {
            let items = body.iter().filter(|l| !l.trim().is_empty()).map(|l| unquote(l.trim_start().strip_prefix("- ").unwrap_or(l))).collect();
            out.push(RawField { key, value: String::new(), items: Some(items) });
        } else if rest.is_empty() {
            out.push(RawField { key, value: trimmed.join(", "), items: None });
        } else if rest.starts_with('[') && rest.ends_with(']') {
            out.push(RawField { key, value: String::new(), items: Some(flow_list(&rest)) });
        } else {
            let mut v = unquote(&rest);
            if !body.is_empty() {
                v = format!("{v} {}", trimmed.join(" "));
            }
            out.push(RawField { key, value: v, items: None });
        }
    }
    out
}

/// A folded scalar: single newlines become spaces, blank lines one newline.
fn fold(t: &str) -> String {
    let mut out = String::new();
    for (k, para) in t.split("\n\n").enumerate() {
        if k > 0 {
            out.push('\n');
        }
        out.push_str(&para.split('\n').collect::<Vec<_>>().join(" "));
    }
    out
}

/// Preview reading layout declared via `preview-layout:` front matter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PreviewLayout {
    #[default]
    Default,
    /// Book-typeset reading layout inspired by Onyx (Newsreader book serif, old-style figures,
    /// smart typographic punctuation, small-caps subheadings, booktabs tables, and Tufte-style
    /// right-margin sidenotes).
    Typeset,
}

impl PreviewLayout {
    pub const ALL: [PreviewLayout; 2] = [PreviewLayout::Default, PreviewLayout::Typeset];

    /// Front matter value written under `preview-layout`.
    pub fn word(self) -> &'static str {
        match self {
            PreviewLayout::Default => "default",
            PreviewLayout::Typeset => "typeset",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            PreviewLayout::Default => "Default",
            PreviewLayout::Typeset => "Typeset",
        }
    }

    pub fn parse(s: &str) -> Option<PreviewLayout> {
        let trimmed = s.trim();
        PreviewLayout::ALL.into_iter().find(|l| l.word().eq_ignore_ascii_case(trimmed))
    }

    pub fn is_typeset(self) -> bool {
        matches!(self, PreviewLayout::Typeset)
    }
}

/// Reads `preview-layout` from `src`'s front matter, defaulting to [`PreviewLayout::Default`].
pub fn preview_layout_of(src: &str) -> PreviewLayout {
    let Some(raw_fm) = raw(src) else { return PreviewLayout::Default };
    parse(&raw_fm)
        .iter()
        .find(|f| f.key.eq_ignore_ascii_case("preview-layout"))
        .and_then(|f| PreviewLayout::parse(&f.value))
        .unwrap_or(PreviewLayout::Default)
}

fn fm_key_of(line: &str) -> Option<&str> {
    if line.starts_with([' ', '\t']) {
        return None;
    }
    let clean = line.trim_end_matches('\r');
    let (key, rest) = clean.split_once(':')?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    Some(key.trim())
}

fn fenced_end_of(lines: &[&str]) -> Option<usize> {
    if lines.first() != Some(&"---") {
        return None;
    }
    lines.iter().skip(1).position(|l| *l == "---" || *l == "...").map(|i| i + 1)
}

/// Returns the updated full text when switching `preview-layout` in `src`'s front matter, or
/// `None` when `src` already resolves to `layout`. Setting [`PreviewLayout::Default`] removes any
/// `preview-layout:` line (and drops an empty `---\n---` wrapper if it was the only field).
pub fn preview_layout_rewrite(src: &str, layout: PreviewLayout) -> Option<String> {
    const BOM: char = '\u{feff}';
    if preview_layout_of(src) == layout {
        return None;
    }
    let old: Vec<&str> = src.split('\n').collect();
    let eol = if old.first().is_some_and(|l| l.ends_with('\r')) { "\r" } else { "" };
    let mut new: Vec<String> = old.iter().map(|l| (*l).to_string()).collect();
    let bom = new.first().is_some_and(|l| l.starts_with(BOM));
    if bom {
        new[0].remove(0);
    }

    let (is_bare, inner_start, inner_end) = {
        let clean: Vec<&str> = new.iter().map(|l| l.trim_end_matches('\r')).collect();
        if let Some(close) = fenced_end_of(&clean) {
            (false, 1usize, close)
        } else if let Some(bare_n) = bare_len(&clean) {
            (true, 0usize, bare_n)
        } else {
            new.insert(0, format!("---{eol}"));
            new.insert(1, format!("---{eol}"));
            (false, 1usize, 1usize)
        }
    };

    let layout_lines: Vec<usize> = (inner_start..inner_end)
        .filter(|&i| fm_key_of(&new[i]).is_some_and(|k| k.eq_ignore_ascii_case("preview-layout")))
        .collect();
    let mut gone = layout_lines.clone();

    if layout == PreviewLayout::Default {
        let remaining_keys = (inner_start..inner_end)
            .filter(|i| !gone.contains(i) && fm_key_of(&new[*i]).is_some())
            .count();
        if !is_bare && remaining_keys == 0 {
            // Drop the entire empty `---\npreview-layout: ...\n---` fence cleanly.
            let drop_end = (inner_end + 1).min(new.len());
            new.drain(0..drop_end);
        } else {
            new = new.into_iter().enumerate().filter(|(i, _)| !gone.contains(i)).map(|(_, l)| l).collect();
            if is_bare && remaining_keys < 2 {
                let kept = inner_end - gone.len();
                new.insert(kept, format!("---{eol}"));
                new.insert(0, format!("---{eol}"));
            }
        }
    } else {
        let replacement = format!("preview-layout: {}{eol}", layout.word());
        if let Some(&first) = layout_lines.first() {
            new[first] = replacement;
            gone.remove(0);
            new = new.into_iter().enumerate().filter(|(i, _)| !gone.contains(i)).map(|(_, l)| l).collect();
        } else {
            new.insert(inner_end, replacement);
        }
    }

    if bom && let Some(first) = new.first_mut() {
        first.insert(0, BOM);
    }
    Some(new.join("\n"))
}

/// Smart typographic punctuation and TeX-style non-breaking ties for Onyx/LaTeX Typeset mode.
///
/// Converts straight quotes into curly quotes (`“...”`, `‘...’` / apostrophe `’`), `---` and
/// spaced `--` into em-dashes (`—`), `--` and spaced `-` into en-dashes (`–`), `...` and `. . .`
/// into ellipsis (`…`), and ties short hanging words (`a`, `I`, `Dr.`, `Fig.`, `§`, numbers with
/// units) with non-breaking spaces (`\u{00A0}`). Pass the previous visible character `prev` across
/// inline markup runs within a block so quotes adjacent to `*italic*` or `**bold**` curl properly.
/// Returns `(transformed, last_char)`.
pub fn typeset_prose_with_prev(s: &str, prev: char) -> (String, char) {
    if s.is_empty() {
        return (String::new(), prev);
    }
    let chars: Vec<char> = s.chars().collect();
    let n = chars.len();
    let mut smart = String::with_capacity(s.len() + 12);
    let mut last = prev;
    let is_opener = |p: char| {
        p.is_whitespace() || matches!(p, '(' | '[' | '{' | '\u{2014}' | '\u{2013}' | '/' | '\u{00A0}' | '\u{2018}' | '\u{201C}' | '-')
    };
    let mut i = 0;
    while i < n {
        let c = chars[i];
        // Em-dash (`---`) and en-dash (`--`, or spaced ` -- ` -> em-dash, or spaced ` - ` -> en-dash).
        if c == '-' {
            let next1 = chars.get(i + 1).copied();
            let next2 = chars.get(i + 2).copied();
            if next1 == Some('-') && next2 == Some('-') && chars.get(i + 3).copied() != Some('-') {
                smart.push('\u{2014}');
                last = '\u{2014}';
                i += 3;
                continue;
            }
            if next1 == Some('-') && next2 != Some('-') && next2 != Some('>') && !matches!(last, '!' | '<' | '-') {
                let spaced = last.is_whitespace() && next2.is_some_and(char::is_whitespace);
                let dash = if spaced { '\u{2014}' } else { '\u{2013}' };
                smart.push(dash);
                last = dash;
                i += 2;
                continue;
            }
            if last.is_whitespace()
                && i >= 2
                && chars[i - 2].is_alphanumeric()
                && next1.is_some_and(char::is_whitespace)
                && next2.is_some_and(char::is_alphanumeric)
            {
                smart.push('\u{2013}');
                last = '\u{2013}';
                i += 1;
                continue;
            }
        }
        // Ellipsis: `...` (not `....`) or `. . .`.
        if c == '.' {
            if i + 2 < n && chars[i + 1] == '.' && chars[i + 2] == '.' && chars.get(i + 3).copied() != Some('.') {
                smart.push('\u{2026}');
                last = '\u{2026}';
                i += 3;
                continue;
            }
            if i + 4 < n && chars[i + 1] == ' ' && chars[i + 2] == '.' && chars[i + 3] == ' ' && chars[i + 4] == '.' {
                smart.push('\u{2026}');
                last = '\u{2026}';
                i += 5;
                continue;
            }
        }
        if c == '"' {
            let q = if is_opener(last) { '\u{201C}' } else { '\u{201D}' };
            smart.push(q);
            last = q;
            i += 1;
            continue;
        }
        if c == '\'' {
            let rest: String = chars[i + 1..(i + 7).min(n)].iter().collect();
            let q = if last.is_alphanumeric() || is_leading_contraction(&rest) {
                '\u{2019}'
            } else if is_opener(last) && chars.get(i + 1).is_some_and(|nx| !nx.is_whitespace()) {
                '\u{2018}'
            } else {
                '\u{2019}'
            };
            smart.push(q);
            last = q;
            i += 1;
            continue;
        }
        smart.push(c);
        last = c;
        i += 1;
    }
    let tied = tie_short_words(&smart);
    let end_char = tied.chars().last().unwrap_or(prev);
    (tied, end_char)
}

/// Convenience wrapper for standalone prose strings (equivalent to `prev = ' '`).
pub fn typeset_prose(s: &str) -> String {
    typeset_prose_with_prev(s, ' ').0
}

fn is_leading_contraction(rest: &str) -> bool {
    let b = rest.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_digit() && b[1].is_ascii_digit() {
        // `'90s` or `'99` (followed by `s` or non-alphanumeric / end).
        let third = b.get(2).copied();
        return third.is_none() || third == Some(b's') || third == Some(b'S') || !third.unwrap().is_ascii_alphanumeric();
    }
    let lower = rest.to_ascii_lowercase();
    for kw in ["tis", "twas", "em", "n", "cause"] {
        if let Some(after) = lower.strip_prefix(kw)
            && after.chars().next().is_none_or(|c| !c.is_alphanumeric())
        {
            return true;
        }
    }
    false
}

/// Inserts TeX-style non-breaking ties (`\u{00A0}`) after single-letter words, honorifics,
/// references, and between numbers and units so lines never strand an orphan token at line end.
fn tie_short_words(s: &str) -> String {
    if !s.contains(' ') {
        return s.to_string();
    }
    const TIE_WORDS: &[&str] = &[
        "a", "A", "an", "An", "I", "&", "§", "¶", "Mr.", "Mrs.", "Ms.", "Dr.", "St.", "Mt.",
        "No.", "no.", "vol.", "ch.", "p.", "pp.", "fig.", "Fig.", "cf.", "vs.",
    ];
    const TIE_UNITS: &[&str] = &[
        "%", "percent", "am", "pm", "AM", "PM", "BC", "AD", "BCE", "CE",
        "km", "kg", "mm", "cm", "ms", "MB", "GB", "TB", "KB",
    ];
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + 8);
    let mut i = 0;
    while i < s.len() {
        let ch = s[i..].chars().next().unwrap();
        let clen = ch.len_utf8();
        if ch == ' ' && i + 1 < s.len() && !s[i + 1..].chars().next().unwrap().is_whitespace() {
            // Word immediately before this space.
            let prev_start = s[..i]
                .rfind(|c: char| c.is_whitespace() || matches!(c, '(' | '\u{2014}' | '\u{201C}' | '\u{00A0}'))
                .map_or(0, |k| k + s[k..].chars().next().unwrap().len_utf8());
            let prev_word = &s[prev_start..i];
            // Word immediately after this space.
            let next_end = s[i + 1..]
                .find(|c: char| !c.is_alphanumeric() && c != '%')
                .map_or(s.len(), |k| i + 1 + k);
            let next_word = &s[i + 1..next_end];
            let tie_word = TIE_WORDS.contains(&prev_word);
            let tie_unit = prev_word.bytes().last().is_some_and(|b| b.is_ascii_digit()) && TIE_UNITS.contains(&next_word);
            if tie_word || tie_unit {
                out.push('\u{00A0}');
                i += clen;
                continue;
            }
        }
        let _ = bytes;
        out.push(ch);
        i += clen;
    }
    out
}

/// Finds byte ranges of all-caps acronyms (`HTTP`, `API`, `APIs`, `AT&T`, `MP3`) suitable for
/// rendering in true small caps (`Latin Modern Roman Caps`), skipping Roman numerals (`II`, `IV`,
/// `XII`) and shouting passages (3+ consecutive all-caps words).
pub fn small_caps_ranges(s: &str) -> Vec<std::ops::Range<usize>> {
    if !s.bytes().any(|b| b.is_ascii_uppercase()) {
        return Vec::new();
    }
    let mut candidates: Vec<(std::ops::Range<usize>, usize)> = Vec::new();
    let mut word_idx = 0usize;
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ch = s[i..].chars().next().unwrap();
        if !ch.is_alphanumeric() && ch != '&' {
            i += ch.len_utf8();
            continue;
        }
        let start = i;
        while i < bytes.len() {
            let c = s[i..].chars().next().unwrap();
            if c.is_alphanumeric() || c == '&' {
                i += c.len_utf8();
            } else {
                break;
            }
        }
        let mut end = i;
        // Allow plural `APIs`, `PDFs`, `URLs`: leave the trailing lowercase `s` outside small caps.
        if end - start >= 3 && bytes[end - 1] == b's' && bytes[end - 2].is_ascii_uppercase() {
            end -= 1;
        }
        let tok = &s[start..end];
        let all_allowed = tok.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'&');
        let starts_upper = tok.as_bytes().first().is_some_and(u8::is_ascii_uppercase);
        let ends_alnum = tok.as_bytes().last().is_some_and(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
        let upper_count = tok.bytes().filter(u8::is_ascii_uppercase).count();
        if all_allowed && starts_upper && ends_alnum && upper_count >= 2 && !is_roman_numeral(tok) {
            candidates.push((start..end, word_idx));
        }
        word_idx += 1;
    }
    // Skip shouting: if three consecutive words are all-caps acronyms, suppress small-caps on the string.
    for w in candidates.windows(3) {
        if w[1].1 == w[0].1 + 1 && w[2].1 == w[1].1 + 1 {
            return Vec::new();
        }
    }
    candidates.into_iter().map(|(r, _)| r).collect()
}

fn is_roman_numeral(s: &str) -> bool {
    if s.is_empty() || !s.bytes().all(|b| matches!(b, b'I' | b'V' | b'X')) {
        return false;
    }
    // Standard 1..39 Roman numerals (`I`..`XXXIX`), matching Onyx's `ROMAN` check.
    let rest = s.strip_prefix("XXX").or_else(|| s.strip_prefix("XX")).or_else(|| s.strip_prefix("X")).unwrap_or(s);
    matches!(rest, "" | "I" | "II" | "III" | "IV" | "V" | "VI" | "VII" | "VIII" | "IX")
}

/// Returns the byte end of the opening small-caps lead-in (2 to 4 words, stopping early at clause
/// punctuation) for a Typeset opening paragraph (Tufte's `\newthought`), matching Onyx.
pub fn lead_in_byte_end(s: &str) -> Option<usize> {
    let trimmed = s.trim_start();
    if trimmed.is_empty() || !trimmed.chars().next()?.is_alphanumeric() {
        return None;
    }
    let mut end = 0usize;
    let mut words = 0usize;
    let mut i = 0usize;
    while i < s.len() && words < 4 {
        while i < s.len() {
            let c = s[i..].chars().next().unwrap();
            if c.is_whitespace() {
                i += c.len_utf8();
            } else {
                break;
            }
        }
        if i >= s.len() {
            break;
        }
        let wstart = i;
        while i < s.len() {
            let c = s[i..].chars().next().unwrap();
            if c.is_whitespace() {
                break;
            }
            i += c.len_utf8();
        }
        let word = &s[wstart..i];
        end = i;
        words += 1;
        if word.chars().last().is_some_and(|c| matches!(c, ',' | ';' | ':' | '.' | '!' | '?' | '\u{2014}' | '\u{2026}')) {
            break;
        }
    }
    (words >= 1 && end > 0).then_some(end)
}

/// True when an image alt string looks like an auto-generated filename rather than a caption.
pub fn is_filename_alt(alt: &str) -> bool {
    let t = alt.trim();
    if t.is_empty() {
        return true;
    }
    let lower = t.to_ascii_lowercase();
    for ext in [".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".avif", ".heic", ".bmp", ".tif", ".tiff"] {
        if lower.ends_with(ext) {
            return true;
        }
    }
    for prefix in ["image", "img", "screenshot", "pasted image"] {
        if let Some(rest) = lower.strip_prefix(prefix)
            && rest.chars().next().is_none_or(|c| !c.is_alphabetic())
        {
            return true;
        }
    }
    false
}

/// Splits a trailing attribution line (`— Author`, `– Author`, or `-- Author`) from a quote
/// paragraph's text, returning `(body_before, author_without_dash)`.
pub fn split_attribution(text: &str) -> Option<(&str, &str)> {
    let trimmed = text.trim_end();
    let (before, last_line) = match trimmed.rfind('\n') {
        Some(pos) => (trimmed[..pos].trim_end(), trimmed[pos + 1..].trim_start()),
        None => ("", trimmed.trim_start()),
    };
    let rest = last_line
        .strip_prefix('\u{2014}')
        .or_else(|| last_line.strip_prefix('\u{2015}'))
        .or_else(|| last_line.strip_prefix('\u{2013}'))
        .or_else(|| last_line.strip_prefix("--"))
        .or_else(|| last_line.strip_prefix("- "))?;
    let author = rest.trim();
    if author.is_empty() || author.len() >= 160 {
        return None;
    }
    Some((before, author))
}

/// Raw YAML value preserved for unrecognised front-matter properties.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PropRawValue {
    Text(String),
    List(Vec<String>),
    Empty,
}

/// Semantic classification of a front-matter property for note-view display.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PropKind {
    Tags(Vec<String>),
    Date { iso: String, raw: String },
    Author(String),
    Handle(String),
    Link { url: String, domain: String, display: String },
    Aliases(Vec<String>),
    CssClasses(Vec<String>),
    Description(String),
    Cover(String),
    Checkbox(bool),
    Number(String),
    Unrecognised(PropRawValue),
}

/// One classified non-`title` front-matter property in file order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontProp {
    pub key: String,
    pub label: String,
    pub kind: PropKind,
    pub recognised: bool,
    pub shown_collapsed: bool,
}

/// Pure display model of a note's YAML frontmatter shared by Margin Rail and Property Rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrontMatterModel {
    /// Lifted `title`; becomes the note heading, never listed and never counted.
    pub title: String,
    /// All non-`title` properties in file order.
    pub props: Vec<FrontProp>,
    /// Deduplicated clean tag names (leading `#` and quotes stripped) in file order.
    pub collapsed_tags: Vec<String>,
    /// ISO `YYYY-MM-DD` of the first date-typed property in file order.
    pub collapsed_date: Option<String>,
    /// Number of properties omitted from the collapsed summary (`!p.shown_collapsed`).
    pub hidden_count: usize,
    /// Total number of non-`title` properties (`props.len()`).
    pub total_count: usize,
}

/// Sentence-case display label for a recognised front-matter key.
pub fn prop_label(key: &str) -> String {
    if key.eq_ignore_ascii_case("cssclasses") || key.eq_ignore_ascii_case("cssclass") {
        return "CSS classes".to_string();
    }
    let mut out = String::with_capacity(key.len());
    let mut first = true;
    for ch in key.chars() {
        if ch == '_' || ch == '-' {
            out.push(' ');
            continue;
        }
        if first {
            for up in ch.to_uppercase() {
                out.push(up);
            }
            first = false;
        } else {
            for lo in ch.to_lowercase() {
                out.push(lo);
            }
        }
    }
    out
}

/// Extracts `(domain, display)` from a URL, stripping `https://`, `http://`, `www.`, and any
/// trailing `/`.
pub fn url_display(url: &str) -> (String, String) {
    let trimmed = url.trim();
    if let Some(rest) = strip_prefix_ignore_ascii_case(trimmed, "mailto:") {
        let s = rest.trim().to_string();
        return (s.clone(), s);
    }
    let no_scheme = strip_prefix_ignore_ascii_case(trimmed, "https://")
        .or_else(|| strip_prefix_ignore_ascii_case(trimmed, "http://"))
        .unwrap_or(trimmed);
    let no_www = strip_prefix_ignore_ascii_case(no_scheme, "www.").unwrap_or(no_scheme);
    let display = no_www.trim_end_matches('/').to_string();
    let domain = display
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(&display)
        .to_string();
    if display.is_empty() {
        (trimmed.to_string(), trimmed.to_string())
    } else {
        (domain, display)
    }
}

fn strip_prefix_ignore_ascii_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn is_leap_year(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if is_leap_year(y) { 29 } else { 28 },
        _ => 0,
    }
}

/// Converts a validated proleptic Gregorian date `(year, month, day)` to days since 1970-01-01
/// using Howard Hinnant's civil-date algorithm.
pub fn civil_days(year: i64, month: i64, day: i64) -> Option<i64> {
    if !(1..=12).contains(&month) {
        return None;
    }
    let max_d = days_in_month(year, month);
    if !(1..=max_d).contains(&day) {
        return None;
    }
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m_adj = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * m_adj + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// Today's UTC day count since 1970-01-01.
pub fn today_civil_days() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| (d.as_secs() / 86_400) as i64)
}

fn parse_iso_date_days(iso: &str) -> Option<i64> {
    let s = iso.trim();
    let b = s.as_bytes();
    if b.len() < 10 {
        return None;
    }
    if !(b[4] == b'-'
        && b[7] == b'-'
        && b[0..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[8..10].iter().all(u8::is_ascii_digit))
    {
        return None;
    }
    if b.len() > 10 && !matches!(b[10], b' ' | b'T') {
        return None;
    }
    let y: i64 = s[0..4].parse().ok()?;
    let m: i64 = s[5..7].parse().ok()?;
    let d: i64 = s[8..10].parse().ok()?;
    civil_days(y, m, d)
}

/// Formats an ISO `YYYY-MM-DD` date relative to `today_days` (days since Unix epoch).
pub fn relative_date(iso: &str, today_days: i64) -> Option<String> {
    let date_days = parse_iso_date_days(iso)?;
    let diff = today_days - date_days;
    let label = match diff {
        0 => "today".to_string(),
        1 => "yesterday".to_string(),
        2..=29 => format!("{diff} days ago"),
        30..=59 => "1 month ago".to_string(),
        60..=364 => format!("{} months ago", (diff / 30).min(11)),
        365..=729 => "1 year ago".to_string(),
        d if d >= 730 => format!("{} years ago", d / 365),
        -1 => "tomorrow".to_string(),
        -29..=-2 => format!("in {} days", -diff),
        -59..=-30 => "in 1 month".to_string(),
        -364..=-60 => format!("in {} months", (-diff / 30).min(11)),
        -729..=-365 => "in 1 year".to_string(),
        d => format!("in {} years", -d / 365),
    };
    Some(label)
}

fn is_plugin_key(key_lower: &str) -> bool {
    matches!(
        key_lower,
        "kanban-plugin" | "kanban-layout" | "kanban-done" | "markmap" | "preview-layout"
    )
}

fn is_link_like(v: &str) -> bool {
    let t = v.trim();
    if t.is_empty() || t.contains(char::is_whitespace) {
        return false;
    }
    if strip_prefix_ignore_ascii_case(t, "http://").is_some()
        || strip_prefix_ignore_ascii_case(t, "https://").is_some()
        || strip_prefix_ignore_ascii_case(t, "mailto:").is_some()
    {
        return t.find(':').is_some_and(|i| t.len() > i + 1);
    }
    if let Some((host, _)) = t.split_once('/') {
        host.contains('.') && !host.starts_with('.') && !host.ends_with('.')
    } else {
        t.contains('.') && !t.starts_with('.') && !t.ends_with('.')
    }
}

fn parse_bool_strict(v: &str) -> Option<bool> {
    let t = v.trim();
    if t.eq_ignore_ascii_case("true") {
        Some(true)
    } else if t.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

fn parse_bool_loose(v: &str) -> Option<bool> {
    let t = v.trim();
    if t.eq_ignore_ascii_case("true") || t.eq_ignore_ascii_case("yes") {
        Some(true)
    } else if t.eq_ignore_ascii_case("false") || t.eq_ignore_ascii_case("no") {
        Some(false)
    } else {
        None
    }
}

fn is_finite_number(v: &str) -> bool {
    let t = v.trim();
    if t.is_empty() {
        return false;
    }
    let s = t.strip_prefix('-').unwrap_or(t);
    if s.is_empty() {
        return false;
    }
    match s.split_once('.') {
        Some((int_part, frac_part)) => {
            !int_part.is_empty()
                && !frac_part.is_empty()
                && int_part.bytes().all(|b| b.is_ascii_digit())
                && frac_part.bytes().all(|b| b.is_ascii_digit())
        }
        None => s.bytes().all(|b| b.is_ascii_digit()),
    }
}

fn clean_chip_item(raw: &str, strip_hash: bool) -> String {
    let mut s = raw.trim().trim_matches('"').trim_matches('\'').trim();
    if strip_hash {
        s = s.trim_start_matches('#').trim();
    }
    s.to_string()
}

fn extract_list_items(f: &RawField, strip_hash: bool) -> Vec<String> {
    match &f.items {
        Some(items) => items
            .iter()
            .map(|it| clean_chip_item(it, strip_hash))
            .filter(|s| !s.is_empty())
            .collect(),
        None => f
            .value
            .split(',')
            .map(|it| clean_chip_item(it, strip_hash))
            .filter(|s| !s.is_empty())
            .collect(),
    }
}

fn raw_value_of(f: &RawField) -> PropRawValue {
    match &f.items {
        Some(items) if !items.is_empty() => PropRawValue::List(items.clone()),
        Some(_) => PropRawValue::Empty,
        None => {
            let t = f.value.trim();
            if t.is_empty() {
                PropRawValue::Empty
            } else {
                PropRawValue::Text(t.to_string())
            }
        }
    }
}

/// Classifies parsed front-matter fields into the display model for Margin Rail and Property Rows.
pub fn classify(title: &str, fields: &[RawField]) -> FrontMatterModel {
    let mut lifted_title = title.trim().to_string();
    let mut props = Vec::new();
    let mut collapsed_tags = Vec::new();
    let mut collapsed_date: Option<String> = None;

    for f in fields {
        let kl = f.key.to_ascii_lowercase();
        if kl == "title" {
            if lifted_title.is_empty() && f.items.is_none() {
                lifted_title = f.value.trim().to_string();
            }
            continue;
        }

        let (kind, recognised, shown_collapsed) = if is_plugin_key(&kl) {
            (PropKind::Unrecognised(raw_value_of(f)), false, false)
        } else if matches!(kl.as_str(), "tags" | "tag") {
            let tags = extract_list_items(f, true);
            if tags.is_empty() {
                (PropKind::Tags(Vec::new()), true, false)
            } else {
                for t in &tags {
                    if !collapsed_tags.contains(t) {
                        collapsed_tags.push(t.clone());
                    }
                }
                (PropKind::Tags(tags), true, true)
            }
        } else if f.items.is_none() && parse_iso_date_days(&f.value).is_some() {
            let raw = f.value.trim().to_string();
            let iso = raw[..10].to_string();
            let is_first = collapsed_date.is_none();
            if is_first {
                collapsed_date = Some(iso.clone());
            }
            (PropKind::Date { iso, raw }, true, is_first)
        } else if kl == "author" && f.items.is_none() && !f.value.trim().is_empty() {
            (PropKind::Author(f.value.trim().to_string()), true, false)
        } else if kl == "handle" && f.items.is_none() && !f.value.trim().is_empty() {
            (PropKind::Handle(f.value.trim().to_string()), true, false)
        } else if matches!(kl.as_str(), "source" | "url" | "permalink")
            && f.items.is_none()
            && is_link_like(&f.value)
        {
            let v = f.value.trim();
            let url = if strip_prefix_ignore_ascii_case(v, "http://").is_some()
                || strip_prefix_ignore_ascii_case(v, "https://").is_some()
                || strip_prefix_ignore_ascii_case(v, "mailto:").is_some()
            {
                v.to_string()
            } else {
                format!("https://{v}")
            };
            let (domain, display) = url_display(&url);
            (PropKind::Link { url, domain, display }, true, false)
        } else if matches!(kl.as_str(), "aliases" | "alias") {
            let items = extract_list_items(f, false);
            if items.is_empty() {
                (PropKind::Unrecognised(PropRawValue::Empty), false, false)
            } else {
                (PropKind::Aliases(items), true, false)
            }
        } else if matches!(kl.as_str(), "cssclasses" | "cssclass") {
            let items = extract_list_items(f, false);
            if items.is_empty() {
                (PropKind::Unrecognised(PropRawValue::Empty), false, false)
            } else {
                (PropKind::CssClasses(items), true, false)
            }
        } else if kl == "description" && f.items.is_none() && !f.value.trim().is_empty() {
            (PropKind::Description(f.value.trim().to_string()), true, false)
        } else if matches!(kl.as_str(), "cover" | "image")
            && f.items.is_none()
            && !f.value.trim().is_empty()
        {
            (PropKind::Cover(f.value.trim().to_string()), true, false)
        } else if f.items.is_none() && kl == "publish" && parse_bool_loose(&f.value).is_some() {
            (PropKind::Checkbox(parse_bool_loose(&f.value).unwrap()), true, false)
        } else if f.items.is_none() && parse_bool_strict(&f.value).is_some() {
            (PropKind::Checkbox(parse_bool_strict(&f.value).unwrap()), true, false)
        } else if f.items.is_none() && is_finite_number(&f.value) {
            (PropKind::Number(f.value.trim().to_string()), true, false)
        } else {
            (PropKind::Unrecognised(raw_value_of(f)), false, false)
        };

        let label = if recognised { prop_label(&f.key) } else { f.key.clone() };
        props.push(FrontProp {
            key: f.key.clone(),
            label,
            kind,
            recognised,
            shown_collapsed,
        });
    }

    let total_count = props.len();
    let hidden_count = props.iter().filter(|p| !p.shown_collapsed).count();
    FrontMatterModel {
        title: lifted_title,
        props,
        collapsed_tags,
        collapsed_date,
        hidden_count,
        total_count,
    }
}
