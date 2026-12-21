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
            let q = if last.is_alphanumeric() {
                '\u{2019}'
            } else if is_leading_contraction(&rest) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_layout_of_and_rewrite_round_trip() {
        let bare_note = "# Title\n\nBody.\n";
        assert_eq!(preview_layout_of(bare_note), PreviewLayout::Default);
        assert_eq!(preview_layout_rewrite(bare_note, PreviewLayout::Default), None);

        let typeset = preview_layout_rewrite(bare_note, PreviewLayout::Typeset).unwrap();
        assert_eq!(typeset, "---\npreview-layout: typeset\n---\n# Title\n\nBody.\n");
        assert_eq!(preview_layout_of(&typeset), PreviewLayout::Typeset);
        assert_eq!(preview_layout_rewrite(&typeset, PreviewLayout::Typeset), None);

        let back = preview_layout_rewrite(&typeset, PreviewLayout::Default).unwrap();
        assert_eq!(back, bare_note);

        let with_tags = "---\ntags: [essay]\n---\n\n# Essay\n";
        let with_ts = preview_layout_rewrite(with_tags, PreviewLayout::Typeset).unwrap();
        assert_eq!(with_ts, "---\ntags: [essay]\npreview-layout: typeset\n---\n\n# Essay\n");
        let restored = preview_layout_rewrite(&with_ts, PreviewLayout::Default).unwrap();
        assert_eq!(restored, with_tags);
    }

    #[test]
    fn typeset_prose_applies_smart_quotes_dashes_ellipsis_and_ties() {
        assert_eq!(
            typeset_prose("He said \"hello -- it's 'fine'---really...\" in '90s for a 12 ms test."),
            "He said \u{201C}hello \u{2014} it\u{2019}s \u{2018}fine\u{2019}\u{2014}really\u{2026}\u{201D} in \u{2019}90s for a\u{00A0}12\u{00A0}ms test."
        );
        assert_eq!(typeset_prose("1914--1918 and Dr. Knuth"), "1914\u{2013}1918 and Dr.\u{00A0}Knuth");
        // Cross-run prev character keeps closing quote after italicized text.
        let (q, _) = typeset_prose_with_prev("\"", 'd');
        assert_eq!(q, "\u{201D}");
    }

    #[test]
    fn small_caps_and_lead_in_and_attribution_match_onyx_rules() {
        let s = "Modern HTTP and APIs in World War II use JSON and AT&T.";
        let got: Vec<&str> = small_caps_ranges(s).into_iter().map(|r| &s[r]).collect();
        assert_eq!(got, vec!["HTTP", "API", "JSON", "AT&T"]);
        assert!(small_caps_ranges("STOP SHOUTING NOW PLEASE").is_empty());

        let opening = "In the beginning, typography shaped the printed page for centuries.";
        let end = lead_in_byte_end(opening).unwrap();
        assert_eq!(&opening[..end], "In the beginning,");

        assert!(is_filename_alt("Pasted image 20260101.png"));
        assert!(!is_filename_alt("Optical margins in Donald Knuth's TeX"));

        assert_eq!(split_attribution("Simplicity is prerequisite.\n-- Edsger Dijkstra"), Some(("Simplicity is prerequisite.", "Edsger Dijkstra")));
    }
}
