//! The writer's rules (`docs/reader-writer/behavior/writer.md`), as pure functions: the live
//! formatting of the Markdown source line by line (section 1), the editing keys (section 2)
//! and the word count (WR-188). The source text is never changed by formatting: every line
//! keeps its characters, and only spans and strike lines are drawn over them.

use crate::format::Edit;
use crate::md;

/// UI-free RGBA color value (0.0..=1.0 per channel), converted to `rune::Color` at the desktop UI boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const BLACK: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };

    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Color {
        Color { r, g, b, a }
    }

    pub const fn alpha(self, a: f32) -> Color {
        Color { a, ..self }
    }
}

/// UI-free formatting span over byte range `[start, end)` within a source line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    pub weight: Option<f32>,
    pub mono: bool,
    pub size: Option<f32>,
    pub color: Option<Color>,
    pub bg: Option<Color>,
    pub bg_pad: f32,
    pub underline: Option<Color>,
    pub italic: bool,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Span {
        Span { start: start as u32, end: end as u32, ..Default::default() }
    }
}

/// The colours the source uses (WR-197 to WR-209).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    pub text: Color,
    pub strong: Color,
    pub dim: Color,
    pub faint: Color,
    /// The paragraph focus fade (WR-201).
    pub ghost: Color,
    pub mark: Color,
    pub link: Color,
    pub code: Color,
    pub code_bg: Color,
    /// `==highlight==` (WR-208).
    pub wash: Color,
}

/// What one line carries into the next (WR-04): an open fence, front matter or HTML comment,
/// and whether the line had text, for setext underlines (WR-18).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct State {
    pub block: Block,
    pub after_text: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Block {
    #[default]
    None,
    /// A fence of `len` backticks or tildes (`ch`).
    Fence(u8, usize),
    Front,
    Comment,
}

/// A line's formatting, in byte offsets within the line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Styled {
    pub spans: Vec<Span>,
    pub strikes: Vec<(usize, usize, Color)>,
    /// The line's hanging mark (WR-16, WR-19, WR-22, WR-25): its bytes `.0..hang.1` hang in the
    /// gutter, and its first `.0` bytes, a list item's leading whitespace, indent every line of
    /// it instead. `(0, 0)` hangs nothing.
    pub hang: (usize, usize),
}

/// Sizes at the editor size `e` (WR-09, WR-14, WR-30).
pub fn code_size(e: f32) -> f32 {
    (e * 0.88).round()
}

/// The gutter marks hang in: `round(E × 3.2)`, 45 at 14 (WR-26, SHEET-028).
pub fn hang_gutter(e: f32) -> f32 {
    (e * 3.2).round()
}

fn small_size(e: f32) -> f32 {
    (e * 0.86).round()
}

pub fn heading_size(e: f32, level: usize) -> f32 {
    let scale = match level {
        1 => 1.5,
        2 => 1.28,
        3 => 1.12,
        _ => 1.0,
    };
    (e * scale).round()
}

const BOLD: f32 = 700.0;
const REGULAR: f32 = 400.0;

fn sp(a: usize, b: usize) -> Span {
    Span::new(a, b)
}

fn colored(a: usize, b: usize, c: Color) -> Span {
    Span { color: Some(c), ..sp(a, b) }
}

/// Up to three spaces of indent.
fn indent3(b: &[u8]) -> Option<usize> {
    let n = b.iter().take_while(|&&c| c == b' ').count();
    (n <= 3).then_some(n)
}

/// A fence opener (WR-09): the character and the run's length.
fn fence_open(ln: &str) -> Option<(u8, usize)> {
    let b = ln.as_bytes();
    let i = indent3(b)?;
    let ch = *b.get(i)?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let n = b[i..].iter().take_while(|&&c| c == ch).count();
    if n < 3 || (ch == b'`' && ln[i + n..].contains('`')) {
        return None;
    }
    Some((ch, n))
}

fn fence_close(ln: &str, ch: u8, len: usize) -> bool {
    let b = ln.as_bytes();
    let Some(i) = indent3(b) else { return false };
    let n = b[i..].iter().take_while(|&&c| c == ch).count();
    n >= len && ln[i + n..].trim().is_empty()
}

/// An ATX heading (WR-14): its level, the end of its mark, and where a closing run of `#`
/// starts (the line's end when it has none).
pub fn atx(ln: &str) -> Option<(usize, usize, usize)> {
    let b = ln.as_bytes();
    let i = indent3(b)?;
    let n = b[i..].iter().take_while(|&&c| c == b'#').count();
    if !(1..=6).contains(&n) || !matches!(b.get(i + n), None | Some(b' ' | b'\t')) {
        return None;
    }
    let mark = i + n + b[i + n..].iter().take_while(|&&c| c == b' ' || c == b'\t').count();
    // A closing run: whitespace, then `#`s at the line end.
    let body = ln.trim_end();
    let hashes = body.len() - body.trim_end_matches('#').len();
    let mut close = ln.len();
    if hashes > 0 && body.len() - hashes >= mark {
        let before = &body[..body.len() - hashes];
        if before.len() == mark || before.ends_with([' ', '\t']) {
            close = before.trim_end().len().max(mark);
        }
    }
    Some((n, mark, close))
}

/// `---`, `***` or `___`, three or more, spaces allowed (WR-17).
fn thematic(ln: &str) -> bool {
    let t: Vec<u8> = ln.bytes().filter(|&c| c != b' ' && c != b'\t').collect();
    t.len() >= 3 && matches!(t[0], b'-' | b'*' | b'_') && t.iter().all(|&c| c == t[0]) && indent3(ln.as_bytes()).is_some()
}

/// A run of `=` or `-` (WR-18).
fn setext(ln: &str) -> bool {
    let t = ln.trim();
    !t.is_empty() && (t.bytes().all(|c| c == b'=') || t.bytes().all(|c| c == b'-')) && indent3(ln.as_bytes()).is_some()
}

/// The end of a block quote's marks (WR-19): one or more `>`, each after up to three spaces
/// and with one optional space after it.
pub fn quote(ln: &str) -> Option<usize> {
    let b = ln.as_bytes();
    let mut i = 0;
    let mut any = false;
    loop {
        let sp = b[i..].iter().take_while(|&&c| c == b' ').count();
        if sp > 3 || b.get(i + sp) != Some(&b'>') {
            break;
        }
        i += sp + 1;
        if b.get(i) == Some(&b' ') {
            i += 1;
        }
        any = true;
    }
    any.then_some(i)
}

/// `|---|:--:|` and the like (WR-23).
fn table_rule(ln: &str) -> bool {
    let t = ln.trim();
    t.contains('|') && t.contains('-') && t.bytes().all(|c| matches!(c, b'|' | b'-' | b':' | b' ' | b'\t')) && t.split('|').map(str::trim).filter(|c| !c.is_empty()).all(|c| c.trim_matches(':').bytes().all(|x| x == b'-') && c.contains('-'))
}

/// `[id]: url`, not a footnote (WR-24).
fn ref_def(ln: &str) -> bool {
    let t = ln.trim_start();
    t.starts_with('[') && !t.starts_with("[^") && t.find("]:").is_some_and(|j| j > 1 && !t[1..j].contains(']'))
}

/// `[^x]:`, its label and colon's end (WR-25).
fn footnote_def(ln: &str) -> Option<usize> {
    let t = ln.trim_start();
    let lead = ln.len() - t.len();
    if !t.starts_with("[^") {
        return None;
    }
    let j = t.find("]:")?;
    (j > 2 && !t[2..j].contains(']')).then_some(lead + j + 2)
}

/// Formats one source line, given what the line before it carried (section 1). `first` says
/// it is the note's first line, where front matter may open. `resolves` says whether a
/// `[[link]]` target names a note. Emits strictly sorted, non-overlapping spans so Rune's
/// per-paragraph layout and paint take their O(log N) binary-search path (`LIVEPACE`).
pub fn line(ln: &str, first: bool, st: State, e: f32, ink: &Ink, resolves: &dyn Fn(&str) -> bool) -> (Styled, State) {
    let (mut out, next) = line_raw(ln, first, st, e, ink, resolves);
    out.spans = flatten_spans(out.spans);
    (out, next)
}

fn same_span_style(a: &Span, b: &Span) -> bool {
    a.weight == b.weight
        && a.mono == b.mono
        && a.size == b.size
        && a.color == b.color
        && a.bg == b.bg
        && a.bg_pad == b.bg_pad
        && a.underline == b.underline
        && a.italic == b.italic
}

/// Flattens overlapping or unsorted spans within a single line into non-empty, sorted,
/// non-overlapping intervals with identical later-span-wins semantics to Rune's `flatten_spans`.
fn flatten_spans(mut spans: Vec<Span>) -> Vec<Span> {
    spans.retain(|s| s.start < s.end);
    if spans.len() <= 1 || spans.windows(2).all(|w| w[0].end <= w[1].start) {
        return spans;
    }
    let mut bounds = Vec::with_capacity(spans.len() * 2);
    let mut order: Vec<usize> = (0..spans.len()).collect();
    for s in &spans {
        bounds.push(s.start);
        bounds.push(s.end);
    }
    bounds.sort_unstable();
    bounds.dedup();
    order.sort_by_key(|&i| spans[i].start);
    let mut active: Vec<usize> = Vec::new();
    let mut next = 0;
    let mut out: Vec<Span> = Vec::with_capacity(bounds.len());
    for w in bounds.windows(2) {
        let (a, b) = (w[0], w[1]);
        active.retain(|&i| spans[i].end > a);
        while next < order.len() && spans[order[next]].start <= a {
            let i = order[next];
            let at = active.partition_point(|&j| j < i);
            active.insert(at, i);
            next += 1;
        }
        if active.is_empty() {
            continue;
        }
        let mut m = Span::new(a as usize, b as usize);
        for &i in &active {
            let s = &spans[i];
            if s.weight.is_some() {
                m.weight = s.weight;
            }
            m.mono |= s.mono;
            if s.size.is_some() {
                m.size = s.size;
            }
            if s.color.is_some() {
                m.color = s.color;
            }
            if s.bg.is_some() {
                m.bg = s.bg;
                m.bg_pad = s.bg_pad;
            }
            if s.underline.is_some() {
                m.underline = s.underline;
            }
            m.italic |= s.italic;
        }
        if let Some(last) = out.last_mut()
            && last.end == m.start
            && same_span_style(last, &m)
        {
            last.end = m.end;
        } else {
            out.push(m);
        }
    }
    out
}

fn line_raw(ln: &str, first: bool, st: State, e: f32, ink: &Ink, resolves: &dyn Fn(&str) -> bool) -> (Styled, State) {
    let mut out = Styled::default();
    let n = ln.len();
    let has_text = !ln.trim().is_empty();
    let next = |block| State { block, after_text: has_text };
    let code = |a, b, c| Span { mono: true, size: Some(code_size(e)), color: Some(c), ..sp(a, b) };
    match st.block {
        Block::Fence(ch, len) => {
            if fence_close(ln, ch, len) {
                out.spans.push(code(0, n, ink.faint));
                return (out, next(Block::None));
            }
            out.spans.push(code(0, n, ink.code));
            return (out, next(st.block));
        }
        Block::Front => {
            if ln == "---" || ln == "..." {
                out.spans.push(Span { mono: true, ..colored(0, n, ink.faint) });
                return (out, next(Block::None));
            }
            out.spans.push(Span { mono: true, ..colored(0, n, ink.dim) });
            if let Some(c) = ln.find(':') {
                out.spans.push(colored(0, c + 1, ink.mark));
            }
            return (out, next(Block::Front));
        }
        Block::Comment => {
            out.spans.push(colored(0, n, ink.faint));
            return (out, next(if ln.contains("-->") { Block::None } else { Block::Comment }));
        }
        Block::None => {}
    }
    if first && ln == "---" {
        out.spans.push(Span { mono: true, ..colored(0, n, ink.faint) });
        return (out, next(Block::Front));
    }
    if let Some((ch, len)) = fence_open(ln) {
        out.spans.push(code(0, n, ink.faint));
        return (out, next(Block::Fence(ch, len)));
    }
    let t = ln.trim_start();
    if let Some(rest) = t.strip_prefix("<!--") {
        out.spans.push(colored(0, n, ink.faint));
        let open = !rest.contains("-->");
        return (out, next(if open { Block::Comment } else { Block::None }));
    }
    if let Some((level, mark, close)) = atx(ln) {
        let size = heading_size(e, level);
        let faint = |a, b| Span { weight: Some(REGULAR), color: Some(ink.faint), size: Some(size), ..sp(a, b) };
        out.spans.push(Span { weight: Some(BOLD), color: Some(ink.strong), size: Some(size), ..sp(0, n) });
        out.spans.push(faint(0, mark));
        out.hang = (0, mark);
        if close < n {
            out.spans.push(faint(close, n));
        }
        inline(ln, mark, close, e, ink, resolves, &mut out);
        return (out, next(Block::None));
    }
    if thematic(ln) || (st.after_text && setext(ln)) {
        out.spans.push(colored(0, n, ink.faint));
        return (out, State { block: Block::None, after_text: false });
    }
    if let Some(q) = quote(ln) {
        out.spans.push(Span { color: Some(ink.dim), italic: true, ..sp(q, n) });
        out.spans.push(colored(0, q, ink.mark));
        out.hang = (0, q);
        inline(ln, q, n, e, ink, resolves, &mut out);
        return (out, next(Block::None));
    }
    if let Some(l) = md::list_line(ln) {
        out.spans.push(colored(l.marker.start, l.after, ink.mark));
        // The task box is the item's text and stays in the column (WR-22).
        out.hang = (l.marker.start, l.after);
        let from = match &l.task {
            Some(t) => {
                out.spans.push(Span { mono: true, ..colored(t.start, t.start + 3, ink.mark) });
                if l.done && t.end < n {
                    out.spans.push(colored(t.end, n, ink.faint));
                    out.strikes.push((t.end, n, ink.faint));
                }
                t.end
            }
            None => l.after,
        };
        inline(ln, from, n, e, ink, resolves, &mut out);
        return (out, next(Block::None));
    }
    if table_rule(ln) || ref_def(ln) {
        out.spans.push(colored(0, n, ink.faint));
        return (out, next(Block::None));
    }
    if let Some(f) = footnote_def(ln) {
        out.spans.push(colored(0, f, ink.mark));
        // The label, its colon and one space after hang (WR-25).
        out.hang = (0, f + usize::from(ln[f..].starts_with(' ')));
        inline(ln, f, n, e, ink, resolves, &mut out);
        return (out, next(Block::None));
    }
    inline(ln, 0, n, e, ink, resolves, &mut out);
    (out, next(Block::None))
}

const ESCAPABLE: &[u8] = b"\\`*_{}[]()#+-.!|~>=";

/// The inline rules (WR-27 to WR-38, WR-220, WR-221) over `ln[from..to]`. A character an
/// earlier rule takes as literal cannot start a later rule's span.
fn inline(ln: &str, from: usize, to: usize, e: f32, ink: &Ink, resolves: &dyn Fn(&str) -> bool, out: &mut Styled) {
    let b = ln.as_bytes();
    let mut taken = vec![false; ln.len()];
    let free = |taken: &[bool], a: usize, z: usize| a <= z && z <= to && !taken[a..z].iter().any(|&t| t);
    let take = |taken: &mut [bool], a: usize, z: usize| taken[a..z].iter_mut().for_each(|t| *t = true);
    let faint = |a, z| colored(a, z, ink.faint);
    let small = |a, z| Span { size: Some(small_size(e)), ..faint(a, z) };

    // Escapes (WR-27).
    let mut i = from;
    while i + 1 < to {
        if b[i] == b'\\' && ESCAPABLE.contains(&b[i + 1]) {
            out.spans.push(faint(i, i + 1));
            take(&mut taken, i, i + 2);
            i += 2;
        } else {
            i += 1;
        }
    }

    // Code spans (WR-28).
    let mut i = from;
    while i < to {
        if b[i] != b'`' || taken[i] {
            i += 1;
            continue;
        }
        let run = |at: usize| b[at..to].iter().take_while(|&&c| c == b'`').count();
        let n = run(i);
        let mut j = i + n;
        let mut close = None;
        while j < to {
            if b[j] == b'`' {
                let m = run(j);
                if m == n {
                    close = Some(j);
                    break;
                }
                j += m;
            } else {
                j += 1;
            }
        }
        match close {
            Some(j) => {
                let chip = |a, z, c| Span { mono: true, size: Some(code_size(e)), color: Some(c), bg: Some(ink.code_bg), ..sp(a, z) };
                out.spans.push(chip(i, j + n, ink.code));
                out.spans.push(chip(i, i + n, ink.faint));
                out.spans.push(chip(j, j + n, ink.faint));
                take(&mut taken, i, j + n);
                i = j + n;
            }
            None => i += n,
        }
    }

    // Inline HTML tags (WR-29).
    for i in from..to {
        if b[i] != b'<' || taken[i] {
            continue;
        }
        if let Some(z) = html_tag(&ln[i..to]).map(|n| i + n)
            && free(&taken, i, z)
        {
            out.spans.push(faint(i, z));
            take(&mut taken, i, z);
        }
    }

    // Note links and image embeds (WR-220).
    let mut i = from;
    while i + 1 < to {
        if &b[i..i + 2] != b"[[" || taken[i] {
            i += 1;
            continue;
        }
        let Some(k) = ln[i + 2..to].find("]]").map(|k| i + 2 + k) else { break };
        let inner = &ln[i + 2..k];
        if inner.is_empty() || inner.contains('[') || !free(&taken, i, k + 2) {
            i += 2;
            continue;
        }
        let embed = i > from && b[i - 1] == b'!' && !taken[i - 1];
        let a = if embed { i - 1 } else { i };
        if embed {
            out.spans.push(Span { color: Some(ink.dim), italic: true, ..sp(i + 2, k) });
        } else {
            let (name, frag) = md::wiki_parts(inner);
            let ok = (name.is_empty() && frag.is_some()) || (!name.is_empty() && resolves(&name));
            out.spans.push(colored(i + 2, k, if ok { ink.link } else { ink.dim }));
        }
        out.spans.push(faint(a, i + 2));
        out.spans.push(faint(k, k + 2));
        take(&mut taken, a, k + 2);
        i = k + 2;
    }

    // Inline links and images (WR-30, WR-31), then reference links (WR-32).
    let mut i = from;
    while i < to {
        if b[i] != b'[' || taken[i] || b.get(i + 1) == Some(&b'^') {
            i += 1;
            continue;
        }
        let Some(c) = ln[i + 1..to].find(']').map(|c| i + 1 + c) else { break };
        let image = i > from && b[i - 1] == b'!' && !taken[i - 1];
        let a = if image { i - 1 } else { i };
        if b.get(c + 1) == Some(&b'(')
            && let Some(p) = ln[c + 2..to].find(')').map(|p| c + 2 + p)
            && free(&taken, c, p + 1)
            && !taken[a]
        {
            if image {
                out.spans.push(Span { color: Some(ink.dim), italic: true, ..sp(i + 1, c) });
            } else {
                out.spans.push(colored(i + 1, c, ink.link));
            }
            out.spans.push(faint(a, i + 1));
            out.spans.push(small(c, p + 1));
            take(&mut taken, a, i + 1);
            take(&mut taken, c, p + 1);
            i = p + 1;
            continue;
        }
        if !image
            && b.get(c + 1) == Some(&b'[')
            && let Some(d) = ln[c + 2..to].find(']').map(|d| c + 2 + d)
            && free(&taken, c, d + 1)
        {
            out.spans.push(colored(i + 1, c, ink.link));
            out.spans.push(faint(i, i + 1));
            out.spans.push(faint(c, d + 1));
            take(&mut taken, i, i + 1);
            take(&mut taken, c, d + 1);
            i = d + 1;
            continue;
        }
        i += 1;
    }

    // Autolinks (WR-33).
    for i in from..to {
        if b[i] != b'<' || taken[i] {
            continue;
        }
        let rest = &ln[i + 1..to];
        if (rest.starts_with("https://") || rest.starts_with("http://") || rest.starts_with("mailto:"))
            && let Some(k) = rest.find('>').map(|k| i + 1 + k)
            && !ln[i + 1..k].contains(char::is_whitespace)
            && free(&taken, i, k + 1)
        {
            out.spans.push(colored(i + 1, k, ink.link));
            out.spans.push(faint(i, i + 1));
            out.spans.push(faint(k, k + 1));
            take(&mut taken, i, k + 1);
        }
    }

    // Bare URLs (WR-34).
    let mut i = from;
    while i < to {
        let rest = &ln[i..to];
        let starts = rest.starts_with("http://") || rest.starts_with("https://") || rest.starts_with("www.");
        let before_ok = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || matches!(b[i - 1], b'(' | b'<' | b'/' | b'_'));
        if !starts || taken[i] || !before_ok {
            i += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let mut z = i + rest.find(|c: char| c.is_whitespace() || c == '<').unwrap_or(rest.len());
        while z > i && matches!(b[z - 1], b'.' | b',' | b';' | b':' | b'!' | b'?' | b'\'' | b'"' | b')' | b']' | b'}' | b'>' | b'(' | b'[' | b'{') {
            z -= 1;
        }
        if free(&taken, i, z) {
            out.spans.push(colored(i, z, ink.link));
            take(&mut taken, i, z);
        }
        i = z.max(i + 1);
    }

    // Footnote references (WR-35).
    let mut i = from;
    while i + 2 < to {
        if &b[i..i + 2] == b"[^"
            && let Some(k) = ln[i + 2..to].find(']').map(|k| i + 2 + k)
            && k > i + 2
            && free(&taken, i, k + 1)
        {
            out.spans.push(colored(i, k + 1, ink.mark));
            take(&mut taken, i, k + 1);
            i = k + 1;
        } else {
            i += 1;
        }
    }

    // Tags (WR-221), as Tarn's index reads them.
    for (t, r) in md::inline_tokens(&ln[from..to]) {
        let (a, z) = (from + r.start, from + r.end);
        if t == md::Tok::Tag && free(&taken, a, z) {
            out.spans.push(colored(a, z, ink.mark));
            take(&mut taken, a, z);
        }
    }

    // Emphasis, longest mark first (WR-36, WR-37).
    emphasis(ln, from, to, "**", &mut taken, out, ink);
    emphasis(ln, from, to, "__", &mut taken, out, ink);
    emphasis(ln, from, to, "*", &mut taken, out, ink);
    emphasis(ln, from, to, "_", &mut taken, out, ink);
    emphasis(ln, from, to, "~~", &mut taken, out, ink);
    emphasis(ln, from, to, "==", &mut taken, out, ink);

    // Table pipes (WR-38).
    if ln.trim_start().starts_with('|') {
        for i in from..to {
            if b[i] == b'|' && !taken[i] && (i == 0 || b[i - 1] != b'\\') {
                out.spans.push(faint(i, i + 1));
            }
        }
    }
}

/// The length of an HTML tag at the start of `s`: `<tag ...>`, `</tag>` or `<tag/>`.
fn html_tag(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = 1;
    if b.get(i) == Some(&b'/') {
        i += 1;
    }
    if !b.get(i)?.is_ascii_alphabetic() {
        return None;
    }
    i += b[i..].iter().take_while(|c| c.is_ascii_alphanumeric() || **c == b'-').count();
    match b.get(i)? {
        b'>' => Some(i + 1),
        b'/' if b.get(i + 1) == Some(&b'>') => Some(i + 2),
        c if c.is_ascii_whitespace() => {
            let k = s[i..].find(['<', '>'])?;
            (b[i + k] == b'>').then_some(i + k + 1)
        }
        _ => None,
    }
}

/// One emphasis kind: both marks faint and taken, the text between styled.
fn emphasis(ln: &str, from: usize, to: usize, m: &str, taken: &mut [bool], out: &mut Styled, ink: &Ink) {
    let b = ln.as_bytes();
    let n = m.len();
    let star = m == "*";
    let under = m == "_";
    // Bytes, not `&str`: the scan steps a byte at a time, and a slice of the line would panic
    // inside a character such as `…`. The marks are ASCII, so a byte match is a char match.
    let is_mark = |taken: &[bool], i: usize| i + n <= to && &b[i..i + n] == m.as_bytes() && !taken[i..i + n].iter().any(|&t| t);
    // A single `*` touching another `*`, or after a backslash, is no mark.
    let lone = |i: usize| !star || ((i == 0 || b[i - 1] != b'*') && b.get(i + 1) != Some(&b'*') && (i == 0 || b[i - 1] != b'\\'));
    let word = |i: Option<usize>| i.and_then(|i| ln[i..].chars().next()).is_some_and(|c| c.is_alphanumeric());
    let prev = |i: usize| ln[..i].char_indices().next_back().map(|(k, _)| k);
    let mut i = from;
    while i < to {
        let opens = is_mark(taken, i) && lone(i) && b.get(i + n).is_some_and(|c| !c.is_ascii_whitespace()) && (!under || i == 0 || !word(prev(i)));
        if !opens {
            i += 1;
            continue;
        }
        let mut j = i + n + 1;
        let mut close = None;
        while j + n <= to {
            if is_mark(taken, j) && lone(j) && !b[j - 1].is_ascii_whitespace() && (!under || !word(Some(j + n).filter(|&k| k < ln.len()))) {
                close = Some(j);
                break;
            }
            j += 1;
        }
        let Some(j) = close else {
            i += n;
            continue;
        };
        let inner = sp(i + n, j);
        out.spans.push(match m {
            "**" | "__" => Span { weight: Some(BOLD), color: Some(ink.strong), ..inner },
            "*" | "_" => Span { italic: true, ..inner },
            "~~" => {
                out.strikes.push((i + n, j, ink.dim));
                Span { color: Some(ink.dim), ..inner }
            }
            _ => Span { bg: Some(ink.wash), ..inner },
        });
        out.spans.push(colored(i, i + n, ink.faint));
        out.spans.push(colored(j, j + n, ink.faint));
        taken[i..i + n].iter_mut().for_each(|t| *t = true);
        taken[j..j + n].iter_mut().for_each(|t| *t = true);
        i = j + n;
    }
}

/// A line outside the current paragraph (WR-82): every colour becomes the fade colour, and
/// backgrounds go. Sizes, faces and strike lines stay. Preserves strictly sorted, non-overlapping
/// spans (`LIVEPACE`).
pub fn fade(s: &Styled, len: usize, ghost: Color) -> Styled {
    let mut spans: Vec<Span> = Vec::with_capacity(s.spans.len() + 1);
    let push_merged = |out: &mut Vec<Span>, m: Span| {
        if m.start >= m.end {
            return;
        }
        if let Some(last) = out.last_mut()
            && last.end == m.start
            && same_span_style(last, &m)
        {
            last.end = m.end;
        } else {
            out.push(m);
        }
    };
    let mut at = 0usize;
    for x in &s.spans {
        let (a, b) = ((x.start as usize).min(len), (x.end as usize).min(len));
        if a >= b {
            continue;
        }
        if a > at {
            push_merged(&mut spans, colored(at, a, ghost));
        }
        push_merged(&mut spans, Span { start: a as u32, end: b as u32, color: Some(ghost), bg: None, bg_pad: 0.0, ..x.clone() });
        at = b;
    }
    if at < len {
        push_merged(&mut spans, colored(at, len, ghost));
    }
    Styled { spans, strikes: s.strikes.iter().map(|&(a, b, _)| (a, b, ghost)).collect(), hang: s.hang }
}

/// Which formatting toolbar toggles apply at the caret in Source mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ActiveFormats {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub heading: bool,
    pub bullet: bool,
    pub number: bool,
    pub task: bool,
    pub quote: bool,
}

/// A clickable link under the caret in Source mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaretLink {
    /// A `[[note]]`, `[[note#Heading]]`, `[[#Heading]]`, or `[[note|alias]]` wikilink (excluding image embeds).
    Wiki(String),
    /// A Markdown inline link `[text](url)`, reference link `[text][id]`, autolink `<https://...>`, or bare URL.
    Url(String),
    /// A same-note heading, section ref, or footnote anchor (`[text](#anchor)` or bare `#anchor`).
    Anchor(String),
}

/// Returns `(line_start, line_end, block_state_entering_line)` for `caret`.
fn caret_line_state(text: &str, caret: usize) -> (usize, usize, State, bool) {
    let mut at = caret.min(text.len());
    while at > 0 && !text.is_char_boundary(at) {
        at -= 1;
    }
    let mut st = State::default();
    let mut ls = 0usize;
    let mut first = true;
    for ln in text.split('\n') {
        let le = ls + ln.len();
        if at <= le {
            return (ls, le, st, first);
        }
        let has_text = !ln.trim().is_empty();
        st = match st.block {
            Block::Fence(ch, len) => {
                if fence_close(ln, ch, len) { State { block: Block::None, after_text: has_text } } else { State { block: st.block, after_text: has_text } }
            }
            Block::Front => {
                if ln == "---" || ln == "..." { State { block: Block::None, after_text: has_text } } else { State { block: Block::Front, after_text: has_text } }
            }
            Block::Comment => {
                State { block: if ln.contains("-->") { Block::None } else { Block::Comment }, after_text: has_text }
            }
            Block::None => {
                let block = if first && ln == "---" {
                    Block::Front
                } else if let Some((ch, len)) = fence_open(ln) {
                    Block::Fence(ch, len)
                } else {
                    let t = ln.trim_start();
                    if t.starts_with("<!--") && !t[4..].contains("-->") { Block::Comment } else { Block::None }
                };
                State { block, after_text: has_text }
            }
        };
        ls = le + 1;
        first = false;
    }
    (text.len(), text.len(), st, first)
}

/// Detects block and inline Markdown formats enclosing `caret` so the Source toolbar can reflect
/// active formatting states.
pub fn active_formats(text: &str, caret: usize) -> ActiveFormats {
    let mut out = ActiveFormats::default();
    let (ls, le, st, first) = caret_line_state(text, caret);
    if st.block != Block::None {
        return out;
    }
    let ln = &text[ls..le];
    if (first && ln == "---") || fence_open(ln).is_some() || ln.trim_start().starts_with("<!--") {
        return out;
    }
    let col = caret.min(le).saturating_sub(ls);
    let (from, to) = if let Some((_, mark, close)) = atx(ln) {
        out.heading = true;
        (mark, close)
    } else if let Some(q) = quote(ln) {
        out.quote = true;
        (q, ln.len())
    } else if let Some(l) = md::list_line(ln) {
        if let Some(t) = &l.task {
            out.task = true;
            (t.end, ln.len())
        } else if l.number.is_some() {
            out.number = true;
            (l.after, ln.len())
        } else {
            out.bullet = true;
            (l.after, ln.len())
        }
    } else {
        (0, ln.len())
    };
    if col < from || col > to {
        return out;
    }

    let b = ln.as_bytes();
    let mut taken = vec![false; ln.len()];
    let free = |taken: &[bool], a: usize, z: usize| a <= z && z <= to && !taken[a..z].iter().any(|&t| t);

    // Escapes.
    let mut i = from;
    while i + 1 < to {
        if b[i] == b'\\' && ESCAPABLE.contains(&b[i + 1]) {
            taken[i..i + 2].fill(true);
            i += 2;
        } else {
            i += 1;
        }
    }

    // Inline code spans, plus empty `` `|` `` pair inserted by Ctrl+E / toolbar.
    let mut i = from;
    while i < to {
        if b[i] != b'`' || taken[i] {
            i += 1;
            continue;
        }
        let run = |at: usize| b[at..to].iter().take_while(|&&c| c == b'`').count();
        let n = run(i);
        if n == 2 && col == i + 1 {
            out.code = true;
            return out;
        }
        let mut j = i + n;
        let mut close = None;
        while j < to {
            if b[j] == b'`' {
                let m = run(j);
                if m == n {
                    close = Some(j);
                    break;
                }
                j += m;
            } else {
                j += 1;
            }
        }
        match close {
            Some(j) => {
                if col >= i + n && col <= j {
                    out.code = true;
                    return out;
                }
                taken[i..j + n].fill(true);
                i = j + n;
            }
            None => i += n,
        }
    }

    // Mark link destination parens `(url)` taken so `_` inside URLs does not trigger italic.
    let mut i = from;
    while i < to {
        if b[i] == b']'
            && !taken[i]
            && b.get(i + 1) == Some(&b'(')
            && let Some(p) = ln[i + 2..to].find(')').map(|k| i + 2 + k)
            && free(&taken, i, p + 1)
        {
            taken[i..p + 1].fill(true);
            i = p + 1;
            continue;
        }
        i += 1;
    }

    let check_empty_pair = |taken: &[bool], m: &[u8]| -> bool {
        let n = m.len();
        col >= from + n
            && col + n <= to
            && &b[col - n..col] == m
            && &b[col..col + n] == m
            && !taken[col - n..col + n].iter().any(|&t| t)
            && (m != b"*" || ((col - n == 0 || b[col - n - 1] != b'*') && b.get(col + n) != Some(&b'*')))
    };

    let scan_delim = |taken: &mut [bool], m: &str| -> bool {
        let n = m.len();
        let mb = m.as_bytes();
        let star = m == "*";
        let under = m == "_";
        let is_mark = |taken: &[bool], at: usize| at + n <= to && &b[at..at + n] == mb && !taken[at..at + n].iter().any(|&t| t);
        let lone = |at: usize| !star || ((at == 0 || b[at - 1] != b'*') && b.get(at + 1) != Some(&b'*') && (at == 0 || b[at - 1] != b'\\'));
        let word = |at: Option<usize>| at.and_then(|k| ln[k..].chars().next()).is_some_and(|c| c.is_alphanumeric());
        let prev = |at: usize| ln[..at].char_indices().next_back().map(|(k, _)| k);
        let mut hit = false;
        let mut i = from;
        while i < to {
            let opens = is_mark(taken, i) && lone(i) && b.get(i + n).is_some_and(|c| !c.is_ascii_whitespace()) && (!under || i == 0 || !word(prev(i)));
            if !opens {
                i += 1;
                continue;
            }
            let mut j = i + n + 1;
            let mut close = None;
            while j + n <= to {
                if is_mark(taken, j) && lone(j) && !b[j - 1].is_ascii_whitespace() && (!under || !word(Some(j + n).filter(|&k| k < ln.len()))) {
                    close = Some(j);
                    break;
                }
                j += 1;
            }
            let Some(j) = close else {
                i += n;
                continue;
            };
            if col >= i + n && col <= j {
                hit = true;
            }
            taken[i..i + n].fill(true);
            taken[j..j + n].fill(true);
            i = j + n;
        }
        hit
    };

    if scan_delim(&mut taken, "***") {
        out.bold = true;
        out.italic = true;
    }
    if scan_delim(&mut taken, "**") || scan_delim(&mut taken, "__") || check_empty_pair(&taken, b"**") {
        out.bold = true;
    }
    if scan_delim(&mut taken, "*") || scan_delim(&mut taken, "_") || check_empty_pair(&taken, b"*") {
        out.italic = true;
    }
    if scan_delim(&mut taken, "~~") || check_empty_pair(&taken, b"~~") {
        out.strike = true;
    }
    out
}

/// Finds the closing `)` for a Markdown link destination starting at `open_paren` (`(`),
/// handling `<angle-bracketed>` destinations and balanced parentheses inside URLs.
fn find_link_paren_end(ln: &str, open_paren: usize, to: usize) -> Option<usize> {
    let b = ln.as_bytes();
    let mut i = open_paren + 1;
    while i < to && b[i].is_ascii_whitespace() {
        i += 1;
    }
    if b.get(i) == Some(&b'<') {
        i += 1;
        while i < to {
            if b[i] == b'\\' && i + 1 < to {
                i += 2;
                continue;
            }
            if b[i] == b'>' {
                i += 1;
                break;
            }
            i += 1;
        }
        return ln[i..to].find(')').map(|k| i + k);
    }
    let mut depth = 0usize;
    while i < to {
        if b[i] == b'\\' && i + 1 < to {
            i += 2;
            continue;
        }
        match b[i] {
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

/// Resolves a Markdown reference link definition `[id]: dest` anywhere in `text` (outside fences,
/// front matter, and HTML comments), matching `id` case-insensitively.
fn resolve_ref_def(text: &str, id: &str) -> Option<String> {
    let want = id.trim().to_lowercase();
    if want.is_empty() {
        return None;
    }
    let mut st = State::default();
    let mut first = true;
    for ln in text.split('\n') {
        let active = st.block == Block::None && !(first && ln == "---") && fence_open(ln).is_none() && !ln.trim_start().starts_with("<!--");
        if active {
            let t = ln.trim_start();
            if t.starts_with('[')
                && !t.starts_with("[^")
                && let Some(j) = t.find("]:")
                && j > 1
                && t[1..j].trim().to_lowercase() == want
            {
                let raw = t[j + 2..].trim();
                let dest = if let Some(rest) = raw.strip_prefix('<') {
                    rest.split('>').next().unwrap_or("").trim()
                } else {
                    raw.split_whitespace().next().unwrap_or("")
                };
                if !dest.is_empty() {
                    return Some(dest.to_string());
                }
            }
        }
        let has_text = !ln.trim().is_empty();
        st = match st.block {
            Block::Fence(ch, len) => {
                if fence_close(ln, ch, len) { State { block: Block::None, after_text: has_text } } else { State { block: st.block, after_text: has_text } }
            }
            Block::Front => {
                if ln == "---" || ln == "..." { State { block: Block::None, after_text: has_text } } else { State { block: Block::Front, after_text: has_text } }
            }
            Block::Comment => State { block: if ln.contains("-->") { Block::None } else { Block::Comment }, after_text: has_text },
            Block::None => {
                let block = if first && ln == "---" {
                    Block::Front
                } else if let Some((ch, len)) = fence_open(ln) {
                    Block::Fence(ch, len)
                } else {
                    let t = ln.trim_start();
                    if t.starts_with("<!--") && !t[4..].contains("-->") { Block::Comment } else { Block::None }
                };
                State { block, after_text: has_text }
            }
        };
        first = false;
    }
    None
}

/// True when `anchor` (without leading `#`) matches a heading slug, section ref, or footnote
/// anchor in `text` (so bare `#tag`s are not mistaken for clickable anchors).
fn anchor_resolves_in_doc(text: &str, anchor: &str) -> bool {
    if anchor.is_empty() {
        return false;
    }
    let raw = md::percent_decode(anchor);
    let slug = crate::blocks::slugify(&raw);
    let raw_low = raw.to_lowercase();
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for h in md::headings(text) {
        let base = crate::blocks::slugify(&h.text);
        let n = seen.entry(base.clone()).or_insert(0);
        let full = if *n > 0 { format!("{base}-{n}") } else { base };
        *n += 1;
        if full == raw_low || (!slug.is_empty() && full == slug) {
            return true;
        }
    }
    if md::resolve_section(text, &raw).is_ok() {
        return true;
    }
    if let Some(lbl) = raw_low.strip_prefix("fn-")
        && !lbl.is_empty()
    {
        let pat = format!("[^{lbl}]:");
        if text.split('\n').any(|ln| ln.trim_start().to_lowercase().starts_with(&pat)) {
            return true;
        }
    }
    false
}

fn dest_to_caret_link(dest: &str) -> Option<CaretLink> {
    if dest.is_empty() {
        return None;
    }
    if let Some(frag) = dest.strip_prefix('#') {
        return (!frag.is_empty()).then(|| CaretLink::Anchor(frag.to_string()));
    }
    Some(CaretLink::Url(dest.to_string()))
}

/// The `[[note]]`, Markdown `[text](url)`, reference `[text][id]`, autolink `<url>`, bare URL,
/// or `#anchor` under `caret`, if any.
pub fn link_at_caret(text: &str, caret: usize) -> Option<CaretLink> {
    let (ls, le, st, first) = caret_line_state(text, caret);
    if st.block != Block::None {
        return None;
    }
    let ln = &text[ls..le];
    if (first && ln == "---") || fence_open(ln).is_some() || ln.trim_start().starts_with("<!--") {
        return None;
    }
    let col = caret.min(le).saturating_sub(ls);
    let b = ln.as_bytes();
    let to = ln.len();
    let mut taken = vec![false; to];
    let free = |taken: &[bool], a: usize, z: usize| a <= z && z <= to && !taken[a..z].iter().any(|&t| t);

    // Escapes.
    let mut i = 0;
    while i + 1 < to {
        if b[i] == b'\\' && ESCAPABLE.contains(&b[i + 1]) {
            taken[i..i + 2].fill(true);
            i += 2;
        } else {
            i += 1;
        }
    }

    // Inline code spans are literal text, not links.
    let mut i = 0;
    while i < to {
        if b[i] != b'`' || taken[i] {
            i += 1;
            continue;
        }
        let run = |at: usize| b[at..to].iter().take_while(|&&c| c == b'`').count();
        let n = run(i);
        let mut j = i + n;
        let mut close = None;
        while j < to {
            if b[j] == b'`' {
                let m = run(j);
                if m == n {
                    close = Some(j);
                    break;
                }
                j += m;
            } else {
                j += 1;
            }
        }
        match close {
            Some(j) => {
                taken[i..j + n].fill(true);
                i = j + n;
            }
            None => i += n,
        }
    }

    // 1. Wiki links `[[target]]` / `[[target|alias]]` (skip `![[embed]]` and images).
    let mut i = 0;
    while i + 1 < to {
        if &b[i..i + 2] != b"[[" || taken[i] {
            i += 1;
            continue;
        }
        let Some(k) = ln[i + 2..to].find("]]").map(|k| i + 2 + k) else { break };
        let inner = &ln[i + 2..k];
        if inner.is_empty() || inner.contains('[') || !free(&taken, i, k + 2) {
            i += 2;
            continue;
        }
        let embed = i > 0 && b[i - 1] == b'!' && !taken[i - 1];
        let a = if embed { i - 1 } else { i };
        if !embed && col >= i && col <= k + 2 {
            let target = md::link_target(inner);
            if !target.is_empty() && !md::is_image(&target) {
                return Some(CaretLink::Wiki(target.to_string()));
            }
        }
        taken[a..k + 2].fill(true);
        i = k + 2;
    }

    // 2. Markdown inline links `[text](url "title")` and reference links `[text][id]` (skip `![alt](img)`).
    let mut i = 0;
    while i < to {
        if b[i] != b'[' || taken[i] || b.get(i + 1) == Some(&b'^') {
            i += 1;
            continue;
        }
        let Some(c) = ln[i + 1..to].find(']').map(|c| i + 1 + c) else { break };
        let image = i > 0 && b[i - 1] == b'!' && !taken[i - 1];
        let a = if image { i - 1 } else { i };
        if b.get(c + 1) == Some(&b'(')
            && let Some(p) = find_link_paren_end(ln, c + 1, to)
            && free(&taken, c, p + 1)
            && !taken[a]
        {
            if !image && col >= i && col <= p + 1 {
                let raw = ln[c + 2..p].trim();
                let dest = if let Some(rest) = raw.strip_prefix('<') {
                    rest.split('>').next().unwrap_or("").trim()
                } else {
                    raw.split_whitespace().next().unwrap_or("")
                };
                if let Some(link) = dest_to_caret_link(dest) {
                    return Some(link);
                }
            }
            taken[a..p + 1].fill(true);
            i = p + 1;
            continue;
        }
        if !image
            && b.get(c + 1) == Some(&b'[')
            && let Some(d) = ln[c + 2..to].find(']').map(|d| c + 2 + d)
            && free(&taken, c, d + 1)
            && !taken[a]
        {
            if col >= i && col <= d + 1 {
                let id = if d > c + 2 { &ln[c + 2..d] } else { &ln[i + 1..c] };
                if let Some(dest) = resolve_ref_def(text, id)
                    && let Some(link) = dest_to_caret_link(&dest)
                {
                    return Some(link);
                }
            }
            taken[a..d + 1].fill(true);
            i = d + 1;
            continue;
        }
        i += 1;
    }

    // 3. Autolinks `<https://...>`, `<http://...>`, `<mailto:...>`.
    for i in 0..to {
        if b[i] != b'<' || taken[i] {
            continue;
        }
        let rest = &ln[i + 1..to];
        if (rest.starts_with("https://") || rest.starts_with("http://") || rest.starts_with("mailto:"))
            && let Some(k) = rest.find('>').map(|k| i + 1 + k)
            && !ln[i + 1..k].contains(char::is_whitespace)
            && free(&taken, i, k + 1)
        {
            if col >= i && col <= k + 1 {
                return Some(CaretLink::Url(ln[i + 1..k].to_string()));
            }
            taken[i..k + 1].fill(true);
        }
    }

    // 4. Bare URLs `https://...`, `http://...`, `www....` (WR-34).
    let mut i = 0;
    while i < to {
        let rest = &ln[i..to];
        let starts = rest.starts_with("http://") || rest.starts_with("https://") || rest.starts_with("www.");
        let before_ok = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || matches!(b[i - 1], b'(' | b'<' | b'/' | b'_'));
        if !starts || taken[i] || !before_ok {
            i += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let mut z = i + rest.find(|c: char| c.is_whitespace() || c == '<').unwrap_or(rest.len());
        while z > i {
            let last = b[z - 1];
            if last == b')' {
                let opens = ln[i..z].bytes().filter(|&c| c == b'(').count();
                let closes = ln[i..z].bytes().filter(|&c| c == b')').count();
                if closes <= opens {
                    break;
                }
            }
            if matches!(last, b'.' | b',' | b';' | b':' | b'!' | b'?' | b'\'' | b'"' | b')' | b']' | b'}' | b'>' | b'(' | b'[' | b'{') {
                z -= 1;
            } else {
                break;
            }
        }
        if free(&taken, i, z) {
            if col >= i && col <= z {
                let raw = &ln[i..z];
                let url = if raw.starts_with("www.") { format!("https://{raw}") } else { raw.to_string() };
                return Some(CaretLink::Url(url));
            }
            taken[i..z].fill(true);
        }
        i = z.max(i + 1);
    }

    // 5. Bare `#anchor` tokens resolving to a heading, section ref, or footnote in this note.
    let mut i = 0;
    while i < to {
        if b[i] != b'#' || taken[i] {
            i += 1;
            continue;
        }
        let ok_before = i == 0 || ln[..i].chars().next_back().is_some_and(|c| c.is_whitespace() || matches!(c, '(' | '[' | ','));
        if ok_before && b.get(i + 1).is_some_and(|c| c.is_ascii_alphanumeric()) {
            let mut z = i + 1;
            while z < to && (b[z].is_ascii_alphanumeric() || matches!(b[z], b'_' | b'-' | b'.' | b'~')) {
                z += 1;
            }
            while z > i + 1 && b[z - 1] == b'.' {
                z -= 1;
            }
            if z > i + 1 && free(&taken, i, z) {
                if col >= i && col <= z {
                    let anchor = &ln[i + 1..z];
                    if anchor_resolves_in_doc(text, anchor) {
                        return Some(CaretLink::Anchor(anchor.to_string()));
                    }
                }
                taken[i..z].fill(true);
                i = z;
                continue;
            }
        }
        i += 1;
    }

    None
}

/// Kind of inline autocomplete popover (`[[wikilink]]`, `#tag`, or URL).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcKind {
    Wiki,
    Tag,
    Url,
}

/// Which editor surface currently hosts the inline autocomplete popover.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AcTarget {
    Source,
    Sheet,
    MapInline,
    /// The board's new-card composer (`BRD-032`).
    BoardComposer,
}

/// One suggestion in the inline `[[wiki]]` / `#tag` / URL autocomplete popover.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcItem {
    pub label: String,
    pub sub: String,
    pub insert: String,
}

/// Active `[[query`, `#tag`, or URL prefix directly preceding the caret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcTrigger {
    pub kind: AcKind,
    /// Byte offset where the trigger (`[[`, `#`, or URL start) begins in the text.
    pub start: usize,
    /// Byte offset of the caret at the end of the typed prefix.
    pub end: usize,
    /// Query text after `[[` or `#`, or the URL prefix.
    pub query: String,
}

/// Computes an inline code mask (`in_code[i]` is true while byte `i` lies inside a closed
/// backtick code span on `ln`).
fn inline_code_mask(ln: &str) -> Vec<bool> {
    let b = ln.as_bytes();
    let mut in_code = vec![false; ln.len() + 1];
    let mut i = 0;
    while i < ln.len() {
        if b[i] == b'\\' && i + 1 < ln.len() {
            i += 2;
            continue;
        }
        if b[i] != b'`' {
            i += 1;
            continue;
        }
        let run = |at: usize| b[at..].iter().take_while(|&&c| c == b'`').count();
        let n = run(i);
        let mut j = i + n;
        let mut close = None;
        while j < ln.len() {
            if b[j] == b'`' {
                let m = run(j);
                if m == n {
                    close = Some(j);
                    break;
                }
                j += m;
            } else {
                j += 1;
            }
        }
        match close {
            Some(j) => {
                in_code[i + n..=j].fill(true);
                i = j + n;
            }
            None => i += n,
        }
    }
    in_code
}

/// Detects an unclosed `[[wiki`, `[label](url`, bare `https://...`, or `#tag` autocomplete
/// trigger ending at `caret`.
pub fn ac_trigger(text: &str, caret: usize) -> Option<AcTrigger> {
    let (ls, le, st, first) = caret_line_state(text, caret);
    if st.block != Block::None {
        return None;
    }
    let ln = &text[ls..le];
    if (first && ln == "---") || fence_open(ln).is_some() || ln.trim_start().starts_with("<!--") {
        return None;
    }
    let col = caret.min(le).saturating_sub(ls);
    let b = ln.as_bytes();
    let in_code = inline_code_mask(ln);
    if in_code[col] {
        return None;
    }

    // 1. Unclosed `[[query` (including `[[Note#heading` and `[[#heading`, excluding `![[` and `|`).
    if let Some(open) = ln[..col].rfind("[[") {
        let embed = open > 0 && b[open - 1] == b'!';
        let escaped = open > 0 && b[open - 1] == b'\\';
        let query = &ln[open + 2..col];
        if !embed && !escaped && !in_code[open] && !query.contains([']', '[', '|']) {
            return Some(AcTrigger {
                kind: AcKind::Wiki,
                start: ls + open,
                end: ls + col,
                query: query.to_string(),
            });
        }
    }

    // 2. Unclosed Markdown link destination `[label](query` (excluding images `![alt](`).
    if let Some(open) = ln[..col].rfind("](") {
        let query = &ln[open + 2..col];
        if !in_code[open] && !query.contains(')') && !query.chars().any(char::is_whitespace) {
            let mut lb = None;
            let mut j = open;
            while j > 0 {
                j -= 1;
                if b[j] == b']' {
                    break;
                }
                if b[j] == b'[' {
                    let escaped = j > 0 && b[j - 1] == b'\\';
                    if !escaped {
                        lb = Some(j);
                        break;
                    }
                }
            }
            if let Some(lb) = lb {
                let image = lb > 0 && b[lb - 1] == b'!';
                let wiki = lb > 0 && b[lb - 1] == b'[';
                if !image && !wiki && !in_code[lb] {
                    return Some(AcTrigger {
                        kind: AcKind::Url,
                        start: ls + open + 2,
                        end: ls + col,
                        query: query.to_string(),
                    });
                }
            }
        }
    }

    // 3. Bare URL prefix `https://...` or `http://...`.
    let mut ustart = col;
    while ustart > 0 {
        let ch = b[ustart - 1];
        if ch.is_ascii_whitespace() || matches!(ch, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'"' | b'\'') {
            break;
        }
        ustart -= 1;
    }
    let utok = &ln[ustart..col];
    if (utok.starts_with("https://") || utok.starts_with("http://")) && !in_code[ustart] {
        let after_link_open = ustart >= 2 && &b[ustart - 2..ustart] == b"](";
        let ok_before = !after_link_open && (ustart == 0 || !(b[ustart - 1].is_ascii_alphanumeric() || matches!(b[ustart - 1], b'/' | b'_')));
        if ok_before {
            return Some(AcTrigger {
                kind: AcKind::Url,
                start: ls + ustart,
                end: ls + col,
                query: utok.to_string(),
            });
        }
    }

    // 4. `#tag` prefix (at least one ASCII letter after `#` so `# Heading` never triggers).
    let mut tstart = col;
    while tstart > 0 {
        let ch = b[tstart - 1];
        if ch.is_ascii_alphanumeric() || matches!(ch, b'_' | b'-' | b'/') {
            tstart -= 1;
        } else {
            break;
        }
    }
    if tstart > 0 && b[tstart - 1] == b'#' {
        let hash = tstart - 1;
        let ok_before = hash == 0 || ln[..hash].chars().next_back().is_some_and(|c| c.is_whitespace() || c == '(');
        let query = &ln[tstart..col];
        if ok_before && !in_code[hash] && !query.is_empty() && query.as_bytes()[0].is_ascii_alphabetic() {
            return Some(AcTrigger {
                kind: AcKind::Tag,
                start: ls + hash,
                end: ls + col,
                query: query.to_string(),
            });
        }
    }

    None
}

/// Replaces `span` in `text` with a single space so an active half-typed `#tag` or URL token at
/// the caret is excluded when collecting existing completion candidates.
pub fn omit_span(text: &str, span: std::ops::Range<usize>, kind: AcKind) -> String {
    let start = span.start.min(text.len());
    let mut end = span.end.min(text.len()).max(start);
    let b = text.as_bytes();
    match kind {
        AcKind::Tag => {
            while end < b.len() && (b[end].is_ascii_alphanumeric() || matches!(b[end], b'_' | b'-' | b'/')) {
                end += 1;
            }
        }
        AcKind::Url => {
            while end < b.len() && !b[end].is_ascii_whitespace() && !matches!(b[end], b')' | b'>' | b']' | b'"' | b'\'') {
                end += 1;
            }
        }
        AcKind::Wiki => {}
    }
    if !text.is_char_boundary(start) || !text.is_char_boundary(end) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len().saturating_sub(end - start) + 1);
    out.push_str(&text[..start]);
    out.push(' ');
    out.push_str(&text[end..]);
    out
}

/// Extracts `(url, label)` pairs from Markdown links `[label](url)`, autolinks `<url>`, and bare
/// `https://` / `http://` URLs in `text`, skipping fenced code blocks and inline code spans.
pub fn extract_urls(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    for ln in text.split('\n') {
        match fence {
            Some((ch, len)) => {
                if fence_close(ln, ch, len) {
                    fence = None;
                }
                continue;
            }
            None => {
                if let Some(f) = fence_open(ln) {
                    fence = Some(f);
                    continue;
                }
            }
        }
        let b = ln.as_bytes();
        let to = ln.len();
        let mut taken = vec![false; to];
        let free = |taken: &[bool], a: usize, z: usize| a <= z && z <= to && !taken[a..z].iter().any(|&t| t);

        // Escapes and inline code spans.
        let mut i = 0;
        while i + 1 < to {
            if b[i] == b'\\' && ESCAPABLE.contains(&b[i + 1]) {
                taken[i..i + 2].fill(true);
                i += 2;
            } else {
                i += 1;
            }
        }
        let mut i = 0;
        while i < to {
            if b[i] != b'`' || taken[i] {
                i += 1;
                continue;
            }
            let run = |at: usize| b[at..to].iter().take_while(|&&c| c == b'`').count();
            let n = run(i);
            let mut j = i + n;
            let mut close = None;
            while j < to {
                if b[j] == b'`' {
                    let m = run(j);
                    if m == n {
                        close = Some(j);
                        break;
                    }
                    j += m;
                } else {
                    j += 1;
                }
            }
            match close {
                Some(j) => {
                    taken[i..j + n].fill(true);
                    i = j + n;
                }
                None => i += n,
            }
        }

        // 1. Markdown inline links `[label](url "title")` (skip images `![alt](...)`).
        let mut i = 0;
        while i < to {
            if b[i] != b'[' || taken[i] || b.get(i + 1) == Some(&b'^') {
                i += 1;
                continue;
            }
            let Some(c) = ln[i + 1..to].find(']').map(|c| i + 1 + c) else { break };
            let image = i > 0 && b[i - 1] == b'!' && !taken[i - 1];
            let a = if image { i - 1 } else { i };
            if b.get(c + 1) == Some(&b'(')
                && let Some(p) = ln[c + 2..to].find(')').map(|p| c + 2 + p)
                && free(&taken, c, p + 1)
                && !taken[a]
            {
                if !image {
                    let raw = ln[c + 2..p].trim();
                    let dest = if let Some(rest) = raw.strip_prefix('<') {
                        rest.split('>').next().unwrap_or("").trim()
                    } else {
                        raw.split_whitespace().next().unwrap_or("")
                    };
                    if dest.starts_with("https://") || dest.starts_with("http://") || dest.starts_with("mailto:") {
                        out.push((dest.to_string(), ln[i + 1..c].trim().to_string()));
                    }
                }
                taken[a..p + 1].fill(true);
                i = p + 1;
                continue;
            }
            i += 1;
        }

        // 2. Autolinks `<https://...>`, `<http://...>`, `<mailto:...>`.
        for i in 0..to {
            if b[i] != b'<' || taken[i] {
                continue;
            }
            let rest = &ln[i + 1..to];
            if (rest.starts_with("https://") || rest.starts_with("http://") || rest.starts_with("mailto:"))
                && let Some(k) = rest.find('>').map(|k| i + 1 + k)
                && !ln[i + 1..k].contains(char::is_whitespace)
                && free(&taken, i, k + 1)
            {
                out.push((ln[i + 1..k].to_string(), String::new()));
                taken[i..k + 1].fill(true);
            }
        }

        // 3. Bare URLs `https://...`, `http://...`.
        let mut i = 0;
        while i < to {
            let rest = &ln[i..to];
            let starts = rest.starts_with("https://") || rest.starts_with("http://");
            let before_ok = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || matches!(b[i - 1], b'(' | b'<' | b'/' | b'_'));
            if !starts || taken[i] || !before_ok {
                i += rest.chars().next().map_or(1, char::len_utf8);
                continue;
            }
            let mut z = i + rest.find(|c: char| c.is_whitespace() || c == '<').unwrap_or(rest.len());
            while z > i && matches!(b[z - 1], b'.' | b',' | b';' | b':' | b'!' | b'?' | b'\'' | b'"' | b')' | b']' | b'}' | b'>' | b'(' | b'[' | b'{') {
                z -= 1;
            }
            if z > i + 8 && free(&taken, i, z) {
                out.push((ln[i..z].to_string(), String::new()));
                taken[i..z].fill(true);
            }
            i = z.max(i + 1);
        }
    }
    out
}

/// One editable completion slot (`[[wikilink]]`, `[label](url)`, bare URL, or `#tag`) in text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionSlot {
    /// Editable inner byte range selected when tabbing into this slot.
    pub inner: std::ops::Range<usize>,
    /// Enclosing token byte range (including `[[...]]`, `[...](...)`, `<...>`, or `#`).
    pub outer: std::ops::Range<usize>,
}

/// How Tab slot cycling interacts with a mini-editor's default Tab key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotTabMode {
    /// Edit Sheet / Card Mini-Editor: cycles across slots when touching/selecting a slot or on a
    /// non-list line with slots, preserving list indentation on plain list lines.
    Sheet,
    /// Map inline field: cycles forward/backward while strictly inside a link/tag/URL slot or
    /// selecting one, leaving `Tab` at the end of text free to commit-and-add-child.
    MapInline,
}

/// Collects all link, tag, and URL completion slots in `text` in document order, skipping front
/// matter, fenced code blocks, and inline code spans.
pub fn completion_slots(text: &str) -> Vec<CompletionSlot> {
    let mut slots = Vec::new();
    let mut st = State::default();
    let mut ls = 0usize;
    let mut first = true;
    for ln in text.split('\n') {
        let le = ls + ln.len();
        let has_text = !ln.trim().is_empty();
        let active = st.block == Block::None && !(first && ln == "---") && fence_open(ln).is_none() && !ln.trim_start().starts_with("<!--");
        if active {
            let b = ln.as_bytes();
            let to = ln.len();
            let mut taken = vec![false; to];
            let free = |taken: &[bool], a: usize, z: usize| a <= z && z <= to && !taken[a..z].iter().any(|&t| t);

            // Escapes and inline code spans.
            let mut i = 0;
            while i + 1 < to {
                if b[i] == b'\\' && ESCAPABLE.contains(&b[i + 1]) {
                    taken[i..i + 2].fill(true);
                    i += 2;
                } else {
                    i += 1;
                }
            }
            let mut i = 0;
            while i < to {
                if b[i] != b'`' || taken[i] {
                    i += 1;
                    continue;
                }
                let run = |at: usize| b[at..to].iter().take_while(|&&c| c == b'`').count();
                let n = run(i);
                let mut j = i + n;
                let mut close = None;
                while j < to {
                    if b[j] == b'`' {
                        let m = run(j);
                        if m == n {
                            close = Some(j);
                            break;
                        }
                        j += m;
                    } else {
                        j += 1;
                    }
                }
                match close {
                    Some(j) => {
                        taken[i..j + n].fill(true);
                        i = j + n;
                    }
                    None => i += n,
                }
            }

            // 1. Wikilinks `[[target]]` or `[[target|alias]]` (skip `![[embed]]`).
            let mut i = 0;
            while i + 1 < to {
                if &b[i..i + 2] != b"[[" || taken[i] {
                    i += 1;
                    continue;
                }
                let Some(k) = ln[i + 2..to].find("]]").map(|k| i + 2 + k) else { break };
                let inner = &ln[i + 2..k];
                if inner.contains('[') || !free(&taken, i, k + 2) {
                    i += 2;
                    continue;
                }
                let embed = i > 0 && b[i - 1] == b'!' && !taken[i - 1];
                let a = if embed { i - 1 } else { i };
                if !embed {
                    let outer = (ls + i)..(ls + k + 2);
                    if let Some(pipe) = inner.find('|') {
                        slots.push(CompletionSlot { inner: (ls + i + 2)..(ls + i + 2 + pipe), outer: outer.clone() });
                        slots.push(CompletionSlot { inner: (ls + i + 2 + pipe + 1)..(ls + k), outer });
                    } else {
                        slots.push(CompletionSlot { inner: (ls + i + 2)..(ls + k), outer });
                    }
                }
                taken[a..k + 2].fill(true);
                i = k + 2;
            }

            // 2. Markdown inline links `[label](dest)` (skip images `![alt](...)`).
            let mut i = 0;
            while i < to {
                if b[i] != b'[' || taken[i] || b.get(i + 1) == Some(&b'^') {
                    i += 1;
                    continue;
                }
                let Some(c) = ln[i + 1..to].find(']').map(|c| i + 1 + c) else { break };
                let image = i > 0 && b[i - 1] == b'!' && !taken[i - 1];
                let a = if image { i - 1 } else { i };
                if b.get(c + 1) == Some(&b'(')
                    && let Some(p) = ln[c + 2..to].find(')').map(|p| c + 2 + p)
                    && free(&taken, c, p + 1)
                    && !taken[a]
                {
                    if !image {
                        let outer = (ls + i)..(ls + p + 1);
                        slots.push(CompletionSlot { inner: (ls + i + 1)..(ls + c), outer: outer.clone() });
                        slots.push(CompletionSlot { inner: (ls + c + 2)..(ls + p), outer });
                    }
                    taken[a..p + 1].fill(true);
                    i = p + 1;
                    continue;
                }
                i += 1;
            }

            // 3. Autolinks `<https://...>`, `<http://...>`, `<mailto:...>`.
            for i in 0..to {
                if b[i] != b'<' || taken[i] {
                    continue;
                }
                let rest = &ln[i + 1..to];
                if (rest.starts_with("https://") || rest.starts_with("http://") || rest.starts_with("mailto:"))
                    && let Some(k) = rest.find('>').map(|k| i + 1 + k)
                    && !ln[i + 1..k].contains(char::is_whitespace)
                    && free(&taken, i, k + 1)
                {
                    slots.push(CompletionSlot { inner: (ls + i + 1)..(ls + k), outer: (ls + i)..(ls + k + 1) });
                    taken[i..k + 1].fill(true);
                }
            }

            // 4. Bare URLs `https://...`, `http://...`, `www....`.
            let mut i = 0;
            while i < to {
                let rest = &ln[i..to];
                let starts = rest.starts_with("http://") || rest.starts_with("https://") || rest.starts_with("www.");
                let before_ok = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || matches!(b[i - 1], b'(' | b'<' | b'/' | b'_'));
                if !starts || taken[i] || !before_ok {
                    i += rest.chars().next().map_or(1, char::len_utf8);
                    continue;
                }
                let mut z = i + rest.find(|c: char| c.is_whitespace() || c == '<').unwrap_or(rest.len());
                while z > i && matches!(b[z - 1], b'.' | b',' | b';' | b':' | b'!' | b'?' | b'\'' | b'"' | b')' | b']' | b'}' | b'>' | b'(' | b'[' | b'{') {
                    z -= 1;
                }
                if z > i && free(&taken, i, z) {
                    slots.push(CompletionSlot { inner: (ls + i)..(ls + z), outer: (ls + i)..(ls + z) });
                    taken[i..z].fill(true);
                }
                i = z.max(i + 1);
            }

            // 5. Inline `#tag` tokens.
            let mut i = 0;
            while i < to {
                if b[i] != b'#' || taken[i] {
                    i += 1;
                    continue;
                }
                let ok_before = i == 0 || ln[..i].chars().next_back().is_some_and(|c| c.is_whitespace() || c == '(');
                if ok_before && b.get(i + 1).is_some_and(u8::is_ascii_alphabetic) {
                    let mut z = i + 2;
                    while z < to && (b[z].is_ascii_alphanumeric() || matches!(b[z], b'_' | b'-' | b'/')) {
                        z += 1;
                    }
                    if free(&taken, i, z) {
                        slots.push(CompletionSlot { inner: (ls + i + 1)..(ls + z), outer: (ls + i)..(ls + z) });
                        taken[i..z].fill(true);
                        i = z;
                        continue;
                    }
                }
                i += 1;
            }
        }
        st = match st.block {
            Block::Fence(ch, len) => {
                if fence_close(ln, ch, len) { State { block: Block::None, after_text: has_text } } else { State { block: st.block, after_text: has_text } }
            }
            Block::Front => {
                if ln == "---" || ln == "..." { State { block: Block::None, after_text: has_text } } else { State { block: Block::Front, after_text: has_text } }
            }
            Block::Comment => State { block: if ln.contains("-->") { Block::None } else { Block::Comment }, after_text: has_text },
            Block::None => {
                let block = if first && ln == "---" {
                    Block::Front
                } else if let Some((ch, len)) = fence_open(ln) {
                    Block::Fence(ch, len)
                } else {
                    let t = ln.trim_start();
                    if t.starts_with("<!--") && !t[4..].contains("-->") { Block::Comment } else { Block::None }
                };
                State { block, after_text: has_text }
            }
        };
        ls = le + 1;
        first = false;
    }
    slots.sort_by_key(|s| (s.inner.start, s.inner.end));
    slots
}

/// Computes the next (or previous, when `backwards`) link/tag/URL completion slot selection on
/// `Tab` / `Shift+Tab`, returning `None` when standard Tab behavior (indent or Map commit) should
/// run instead.
pub fn next_completion_slot(text: &str, a: usize, b: usize, backwards: bool, mode: SlotTabMode) -> Option<(usize, usize)> {
    let slots = completion_slots(text);
    if slots.is_empty() {
        return None;
    }
    let (lo, hi) = (a.min(b).min(text.len()), a.max(b).min(text.len()));

    // 1. Current selection exactly matches a slot (including an empty slot like `[Docs](|)`).
    if let Some(idx) = slots.iter().position(|s| s.inner.start == lo && s.inner.end == hi) {
        if slots.len() > 1 {
            return match mode {
                SlotTabMode::Sheet => {
                    let next = if backwards { (idx + slots.len() - 1) % slots.len() } else { (idx + 1) % slots.len() };
                    Some((slots[next].inner.start, slots[next].inner.end))
                }
                SlotTabMode::MapInline => {
                    if !backwards {
                        if idx + 1 < slots.len() {
                            Some((slots[idx + 1].inner.start, slots[idx + 1].inner.end))
                        } else if hi < slots[idx].outer.end {
                            Some((slots[idx].outer.end, slots[idx].outer.end))
                        } else {
                            None
                        }
                    } else if idx > 0 {
                        Some((slots[idx - 1].inner.start, slots[idx - 1].inner.end))
                    } else {
                        None
                    }
                }
            };
        }
        if !backwards && hi < slots[0].outer.end {
            return Some((slots[0].outer.end, slots[0].outer.end));
        }
        if backwards && lo < hi {
            return Some((slots[0].outer.start, slots[0].outer.start));
        }
        return None;
    }

    // 2. Non-empty arbitrary selection: preserve normal indent/outdent or commit.
    if lo < hi {
        return None;
    }
    let pos = lo;

    // 3. Collapsed caret strictly inside a delimitered token (e.g. `[[Alp|ha]]`, `[Do|cs](url)`).
    if let Some(idx) = slots.iter().position(|s| pos > s.outer.start && pos < s.outer.end && pos >= s.inner.start && pos <= s.inner.end) {
        return match mode {
            SlotTabMode::Sheet => {
                if slots.len() > 1 {
                    let next = if backwards { (idx + slots.len() - 1) % slots.len() } else { (idx + 1) % slots.len() };
                    Some((slots[next].inner.start, slots[next].inner.end))
                } else if !backwards {
                    Some((slots[idx].outer.end, slots[idx].outer.end))
                } else {
                    Some((slots[idx].inner.start, slots[idx].inner.end))
                }
            }
            SlotTabMode::MapInline => {
                if !backwards {
                    if idx + 1 < slots.len() {
                        Some((slots[idx + 1].inner.start, slots[idx + 1].inner.end))
                    } else {
                        Some((slots[idx].outer.end, slots[idx].outer.end))
                    }
                } else if idx > 0 {
                    Some((slots[idx - 1].inner.start, slots[idx - 1].inner.end))
                } else {
                    Some((slots[idx].inner.start, slots[idx].inner.end))
                }
            }
        };
    }

    // 4. Caret touching any slot's outer span (e.g. right after `[[Alpha]]|` or `#design|`).
    if slots.iter().any(|s| pos >= s.outer.start && pos <= s.outer.end) {
        return match mode {
            SlotTabMode::Sheet => {
                let target = if !backwards {
                    slots.iter().find(|s| s.inner.start > pos).unwrap_or(&slots[0])
                } else {
                    slots.iter().rev().find(|s| s.inner.end < pos).unwrap_or(&slots[slots.len() - 1])
                };
                Some((target.inner.start, target.inner.end))
            }
            SlotTabMode::MapInline => {
                if !backwards {
                    slots.iter().find(|s| s.inner.start > pos).map(|s| (s.inner.start, s.inner.end))
                } else {
                    slots.iter().rev().find(|s| s.inner.end < pos).map(|s| (s.inner.start, s.inner.end))
                }
            }
        };
    }

    // 5. Caret outside all slots: in Sheet, cycle on non-list lines (preserving list indent and
    //    leading-space outdent); in MapInline, fall through to commit-add-child / commit-outdent.
    if mode != SlotTabMode::Sheet {
        return None;
    }
    let (ls, le) = line_at(text, pos);
    let ln = &text[ls..le];
    if md::list_line(ln).is_some() {
        return None;
    }
    if backwards && (ln.starts_with(' ') || ln.starts_with('\t')) {
        return None;
    }
    let target = if !backwards {
        slots.iter().find(|s| s.inner.start >= pos).unwrap_or(&slots[0])
    } else {
        slots.iter().rev().find(|s| s.inner.end <= pos).unwrap_or(&slots[slots.len() - 1])
    };
    Some((target.inner.start, target.inner.end))
}

// ---------- Word count (WR-188) ----------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    pub words: usize,
    pub chars: usize,
    pub minutes: usize,
}

/// Words, characters and reading time, as omarky counts them.
pub fn count(text: &str) -> Count {
    let body = strip_front(text);
    let chars = body.chars().filter(|c| !c.is_whitespace()).count();
    let words = count_words(body);
    let minutes = count_minutes(words);
    Count { words, chars, minutes }
}

pub fn count_minutes(words: usize) -> usize {
    if words == 0 { 0 } else { ((words as f32 / 230.0).round() as usize).max(1) }
}

pub fn strip_front_offset(text: &str) -> usize {
    if !(text.starts_with("---\n") || text == "---") {
        return 0;
    }
    let mut at = 4.min(text.len());
    for ln in text[at..].split_inclusive('\n') {
        at += ln.len();
        let t = ln.trim_end_matches(['\n', '\r']);
        if t == "---" || t == "..." {
            return at;
        }
    }
    0
}

fn strip_front(text: &str) -> &str {
    &text[strip_front_offset(text)..]
}

/// Words in the text: fenced code, link targets, HTML tags, bare URLs and Markdown marks
/// left out, then runs of letters or digits, joined by `'`, `’` or `.`. Streams directly over
/// lines without allocating intermediate stripped strings (`LIVEPACE`).
pub fn count_words(text: &str) -> usize {
    let mut n = 0usize;
    let mut fence: Option<(u8, usize)> = None;
    for ln in text.split('\n') {
        match fence {
            Some((ch, len)) => {
                if fence_close(ln, ch, len) {
                    fence = None;
                }
                continue;
            }
            None => {
                if let Some(f) = fence_open(ln) {
                    fence = Some(f);
                    continue;
                }
            }
        }
        n += count_words_line(ln);
    }
    n
}

/// Words within the byte selection `a..b` of `doc`, applying the same front-matter and fenced-code
/// exclusion as [`count`] so `Ctrl+A` always equals the note's total word count and selections
/// inside front matter or code fences yield 0 (`WORDSEL`, WR-188).
pub fn count_words_range(doc: &str, a: usize, b: usize) -> usize {
    let mut lo = a.min(b).min(doc.len());
    let mut hi = a.max(b).min(doc.len());
    while lo > 0 && !doc.is_char_boundary(lo) {
        lo -= 1;
    }
    while hi < doc.len() && !doc.is_char_boundary(hi) {
        hi += 1;
    }
    if lo >= hi {
        return 0;
    }
    let front = strip_front_offset(doc);
    lo = lo.max(front);
    if lo >= hi {
        return 0;
    }
    let mut n = 0usize;
    let mut fence: Option<(u8, usize)> = None;
    let mut at = front;
    for ln in doc[front..].split('\n') {
        let line_end = at + ln.len();
        if at >= hi {
            break;
        }
        match fence {
            Some((ch, len)) => {
                if fence_close(ln, ch, len) {
                    fence = None;
                }
                at = line_end + 1;
                continue;
            }
            None => {
                if let Some(f) = fence_open(ln) {
                    fence = Some(f);
                    at = line_end + 1;
                    continue;
                }
            }
        }
        let seg_a = lo.max(at);
        let seg_b = hi.min(line_end);
        if seg_a < seg_b {
            n += count_words_line(&doc[seg_a..seg_b]);
        }
        at = line_end + 1;
    }
    n
}

/// Zero-allocation word count for one non-fenced line, stripping link targets, HTML tags,
/// bare URLs and Markdown marks on the fly.
pub fn count_words_line(ln: &str) -> usize {
    let b = ln.as_bytes();
    let mut n = 0usize;
    let mut in_word = false;
    let mut pending_joiner = false;
    let feed_sep = |in_word: &mut bool, pending_joiner: &mut bool| {
        *in_word = false;
        *pending_joiner = false;
    };
    let mut i = 0;
    while i < ln.len() {
        let ch = b[i];
        if ch == b']'
            && b.get(i + 1) == Some(&b'(')
            && let Some(k) = ln[i..].find(')')
        {
            feed_sep(&mut in_word, &mut pending_joiner);
            i += k + 1;
            continue;
        }
        if ch == b'<' {
            let rest = &ln[i..];
            if let Some(k) = html_tag(rest).or_else(|| rest.find('>').filter(|&k| rest[1..k].starts_with("http") || rest[1..k].starts_with("mailto:")).map(|k| k + 1)) {
                feed_sep(&mut in_word, &mut pending_joiner);
                i += k;
                continue;
            }
        }
        if (ch == b'h' || ch == b'w') && (i == 0 || !b[i - 1].is_ascii_alphanumeric()) {
            let rest = &ln[i..];
            if rest.starts_with("http://") || rest.starts_with("https://") || rest.starts_with("www.") {
                let k = rest.find(char::is_whitespace).unwrap_or(rest.len());
                feed_sep(&mut in_word, &mut pending_joiner);
                i += k;
                continue;
            }
        }
        if ch < 0x80 {
            if ch.is_ascii_alphanumeric() {
                if !in_word {
                    n += 1;
                    in_word = true;
                }
                pending_joiner = false;
            } else if in_word && !pending_joiner && matches!(ch, b'\'' | b'.') {
                pending_joiner = true;
            } else {
                feed_sep(&mut in_word, &mut pending_joiner);
            }
            i += 1;
        } else {
            let c = ln[i..].chars().next().unwrap_or(' ');
            if c.is_alphanumeric() {
                if !in_word {
                    n += 1;
                    in_word = true;
                }
                pending_joiner = false;
            } else if in_word && !pending_joiner && c == '\u{2019}' {
                pending_joiner = true;
            } else {
                feed_sep(&mut in_word, &mut pending_joiner);
            }
            i += c.len_utf8();
        }
    }
    n
}

// ---------- Editing keys (section 2) ----------

fn line_at(text: &str, at: usize) -> (usize, usize) {
    let ls = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let le = text[at..].find('\n').map_or(text.len(), |i| at + i);
    (ls, le)
}

fn caret(at: usize) -> (usize, usize) {
    (at, at)
}

/// Enter on a GFM table row, list item, or quote (WR-39 to WR-44). None is a plain newline.
pub fn enter(text: &str, a: usize, b: usize) -> Option<Edit> {
    if a != b {
        return None;
    }
    if let Some(ed) = table_enter(text, a, b) {
        return Some(ed);
    }
    let (ls, le) = line_at(text, a);
    let ln = &text[ls..le];
    let col = a - ls;
    if let Some(l) = md::list_line(ln) {
        let p = l.task.as_ref().map_or(l.after, |t| t.end);
        if col < p {
            return None;
        }
        if ln[p..].trim().is_empty() {
            return Some(Edit { start: ls, end: le, insert: String::new(), sel: caret(ls) });
        }
        let mk = match l.number {
            Some((n, d)) => format!("{}{d}", n + 1),
            None => ln[l.marker.clone()].to_string(),
        };
        let task = if l.task.is_some() { "[ ] " } else { "" };
        let insert = format!("\n{}{mk}{}{task}", &ln[..l.indent], &ln[l.marker.end..l.after]);
        return Some(Edit { start: a, end: a, sel: caret(a + insert.len()), insert });
    }
    if let Some(q) = quote(ln) {
        if col < q {
            return None;
        }
        if ln[q..].trim().is_empty() {
            return Some(Edit { start: ls, end: le, insert: String::new(), sel: caret(ls) });
        }
        let insert = format!("\n{}", &ln[..q]);
        return Some(Edit { start: a, end: a, sel: caret(a + insert.len()), insert });
    }
    None
}

/// A list item's indent step (WR-47): 2 for a bullet, the marker and its spaces for a number.
fn step(l: &md::ListLine) -> usize {
    if l.number.is_some() { l.after - l.marker.start } else { 2 }
}

/// The lines `a..b` touches, as `(start, end)` byte ranges.
fn lines_of(text: &str, a: usize, b: usize) -> Vec<(usize, usize)> {
    let (ls, _) = line_at(text, a);
    // A selection that ends at a line's start leaves that line alone.
    let b2 = if b > a && text[..b].ends_with('\n') { b - 1 } else { b };
    let (_, le) = line_at(text, b2);
    let mut out = Vec::new();
    let mut at = ls;
    for ln in text[ls..le].split('\n') {
        out.push((at, at + ln.len()));
        at += ln.len() + 1;
    }
    out
}

/// Moves `pos` across insertions and removals at line starts: `(at, delta)` pairs in order.
fn shift(pos: usize, edits: &[(usize, isize)]) -> usize {
    let mut p = pos as isize;
    for &(at, d) in edits {
        if d > 0 && pos >= at {
            p += d;
        } else if d < 0 && pos > at {
            p -= (pos - at).min((-d) as usize) as isize;
        }
    }
    p.max(0) as usize
}

/// Rebuilds the lines `a..b` touches with `f`, giving back one replacement (WR-63).
fn per_line(text: &str, a: usize, b: usize, f: impl Fn(&str) -> Option<(String, isize)>) -> Option<Edit> {
    let lines = lines_of(text, a.min(b), a.max(b));
    let (start, end) = (lines[0].0, lines[lines.len() - 1].1);
    let mut out = String::new();
    let mut moves = Vec::new();
    let mut any = false;
    for (k, &(ls, le)) in lines.iter().enumerate() {
        if k > 0 {
            out.push('\n');
        }
        match f(&text[ls..le]) {
            Some((new, d)) => {
                any = true;
                moves.push((ls, d));
                out.push_str(&new);
            }
            None => out.push_str(&text[ls..le]),
        }
    }
    any.then(|| Edit { start, end, insert: out, sel: (shift(a, &moves), shift(b, &moves)) })
}

/// Tab (WR-47, WR-48, P-MD-07): inside a GFM table moves to the next cell (skipping the separator
/// row, aligning pipes, and adding a new row from the last cell); on a list item indents by its
/// step; other lines get four spaces at the caret.
pub fn tab(text: &str, a: usize, b: usize) -> Option<Edit> {
    if let Some(ed) = table_tab(text, a, b, false) {
        return Some(ed);
    }
    let indent = |ln: &str| md::list_line(ln).map(|l| (format!("{}{ln}", " ".repeat(step(&l))), step(&l) as isize));
    if a == b {
        let (ls, le) = line_at(text, a);
        if md::list_line(&text[ls..le]).is_none() {
            return Some(Edit { start: a, end: a, insert: "    ".into(), sel: caret(a + 4) });
        }
    }
    per_line(text, a, b, indent)
}

/// Shift+Tab (WR-50, P-MD-07): inside a GFM table moves to the previous cell (skipping the
/// separator row and aligning pipes); on a list item loses up to its step of indent; indented
/// prose or code loses one leading tab or up to four leading spaces.
pub fn shift_tab(text: &str, a: usize, b: usize) -> Option<Edit> {
    if let Some(ed) = table_tab(text, a, b, true) {
        return Some(ed);
    }
    per_line(text, a, b, |ln| {
        if let Some(l) = md::list_line(ln) {
            let n = if ln.starts_with('\t') { 1 } else { step(&l).min(l.indent) };
            return (n > 0).then(|| (ln[n..].to_string(), -(n as isize)));
        }
        let n = if ln.starts_with('\t') { 1 } else { ln.bytes().take_while(|&c| c == b' ').count().min(4) };
        (n > 0).then(|| (ln[n..].to_string(), -(n as isize)))
    })
}

// ---------- GFM Table Editing Helpers (P-MD-07) ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColAlign {
    None,
    Left,
    Center,
    Right,
}

impl ColAlign {
    fn min_width(self) -> usize {
        match self {
            ColAlign::None => 3,
            ColAlign::Left | ColAlign::Right => 4,
            ColAlign::Center => 5,
        }
    }

    fn format_sep(self, w: usize) -> String {
        let w = w.max(self.min_width());
        match self {
            ColAlign::None => "-".repeat(w),
            ColAlign::Left => format!(":{}", "-".repeat(w - 1)),
            ColAlign::Right => format!("{}:", "-".repeat(w - 1)),
            ColAlign::Center => format!(":{}:", "-".repeat(w - 2)),
        }
    }
}

/// Byte offsets of unescaped `|` characters outside inline code spans on `ln`.
fn table_pipes(ln: &str) -> Vec<usize> {
    let b = ln.as_bytes();
    let in_code = inline_code_mask(ln);
    let mut pipes = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() {
            i += 2;
            continue;
        }
        if b[i] == b'|' && !in_code[i] {
            pipes.push(i);
        }
        i += 1;
    }
    pipes
}

/// Splits a GFM table row into `(leading_indent_bytes, trimmed_cells, cell_ranges)` where each
/// range is the raw byte span of that cell inside `ln`.
fn parse_table_row(ln: &str) -> (usize, Vec<String>, Vec<(usize, usize)>) {
    let lead = ln.bytes().take_while(|&c| c == b' ' || c == b'\t').count();
    let trim_end = ln.trim_end().len();
    let pipes = table_pipes(ln);
    if pipes.is_empty() {
        return (lead, Vec::new(), Vec::new());
    }
    let has_lead_pipe = pipes.first() == Some(&lead);
    let has_trail_pipe = pipes.last().is_some_and(|&p| p + 1 == trim_end) && !(has_lead_pipe && pipes.len() == 1);
    let mut bounds: Vec<(usize, usize)> = Vec::new();
    let mut start = if has_lead_pipe { pipes[0] + 1 } else { lead };
    let inner_pipes = if has_lead_pipe { &pipes[1..] } else { &pipes[..] };
    let inner_pipes = if has_trail_pipe && !inner_pipes.is_empty() {
        &inner_pipes[..inner_pipes.len() - 1]
    } else {
        inner_pipes
    };
    for &p in inner_pipes {
        bounds.push((start, p));
        start = p + 1;
    }
    let tail_end = if has_trail_pipe { *pipes.last().unwrap() } else { trim_end };
    if !has_trail_pipe || bounds.is_empty() || start <= tail_end {
        bounds.push((start, tail_end.max(start)));
    }
    let cells = bounds.iter().map(|&(a, z)| ln[a..z].trim().to_string()).collect();
    (lead, cells, bounds)
}

fn parse_separator_aligns(ln: &str) -> Vec<ColAlign> {
    let (_, cells, _) = parse_table_row(ln);
    cells
        .into_iter()
        .map(|c| {
            let l = c.starts_with(':');
            let r = c.ends_with(':');
            match (l, r) {
                (true, true) => ColAlign::Center,
                (true, false) => ColAlign::Left,
                (false, true) => ColAlign::Right,
                (false, false) => ColAlign::None,
            }
        })
        .collect()
}

struct TableBlock {
    start: usize,
    end: usize,
    indent: String,
    rows: Vec<Vec<String>>,
    aligns: Vec<ColAlign>,
    caret_row: usize,
    caret_col: usize,
}

fn looks_like_table_line(ln: &str) -> bool {
    !ln.trim().is_empty() && fence_open(ln).is_none() && !ln.trim_start().starts_with("<!--") && !table_pipes(ln).is_empty()
}

/// Finds the GFM table block (header + separator + body rows) enclosing byte offset `pos`.
fn find_table_at(text: &str, pos: usize) -> Option<TableBlock> {
    let pos = pos.min(text.len());
    let (ls, le, st, first) = caret_line_state(text, pos);
    if st.block != Block::None {
        return None;
    }
    let cur_ln = &text[ls..le];
    if (first && cur_ln == "---") || !looks_like_table_line(cur_ln) {
        return None;
    }

    // Collect contiguous table-like lines surrounding `ls..le`.
    let mut lines: Vec<(usize, usize)> = Vec::new();
    let mut at = 0usize;
    let mut cur_idx = None;
    for ln in text.split('\n') {
        let end = at + ln.len();
        if at == ls {
            cur_idx = Some(lines.len());
        }
        lines.push((at, end));
        at = end + 1;
    }
    let cur_idx = cur_idx?;

    let mut top = cur_idx;
    while top > 0 {
        let (a, z) = lines[top - 1];
        let ln = &text[a..z];
        if (top - 1 == 0 && ln == "---") || !looks_like_table_line(ln) {
            break;
        }
        top -= 1;
    }
    let mut bot = cur_idx;
    while bot + 1 < lines.len() {
        let (a, z) = lines[bot + 1];
        if !looks_like_table_line(&text[a..z]) {
            break;
        }
        bot += 1;
    }

    let block = &lines[top..=bot];
    if block.len() < 2 {
        return None;
    }
    let sep_ln = &text[block[1].0..block[1].1];
    if !table_rule(sep_ln) {
        return None;
    }

    let aligns_raw = parse_separator_aligns(sep_ln);
    if aligns_raw.is_empty() {
        return None;
    }
    let (head_lead, _, _) = parse_table_row(&text[block[0].0..block[0].1]);
    let indent = text[block[0].0..block[0].0 + head_lead].to_string();

    let mut rows: Vec<Vec<String>> = Vec::with_capacity(block.len());
    let mut cur_bounds: Vec<(usize, usize)> = Vec::new();
    let mut ncols = aligns_raw.len();
    for (idx, &(a, z)) in block.iter().enumerate() {
        if idx == 1 {
            rows.push(Vec::new());
            continue;
        }
        let (_, cells, bounds) = parse_table_row(&text[a..z]);
        ncols = ncols.max(cells.len());
        if top + idx == cur_idx {
            cur_bounds = bounds;
        }
        rows.push(cells);
    }
    for (idx, r) in rows.iter_mut().enumerate() {
        if idx != 1 {
            r.resize(ncols, String::new());
        }
    }
    let mut aligns = aligns_raw;
    aligns.resize(ncols, ColAlign::None);

    let caret_row = cur_idx - top;
    let col_in_line = pos.saturating_sub(ls);
    let caret_col = if cur_bounds.is_empty() {
        0
    } else {
        let mut found = cur_bounds.len().saturating_sub(1);
        for (ci, &(ca, cz)) in cur_bounds.iter().enumerate() {
            if col_in_line <= cz || (ci == 0 && col_in_line < ca) {
                found = ci;
                break;
            }
        }
        found.min(ncols - 1)
    };

    Some(TableBlock {
        start: block[0].0,
        end: block[block.len() - 1].1,
        indent,
        rows,
        aligns,
        caret_row,
        caret_col,
    })
}

/// Formats `rows` (with row 1 as separator) into aligned GFM pipes and returns `(formatted, sel)`
/// with byte selection offsets relative to the formatted string for `target = Some((row, col))`.
fn format_table_block(
    indent: &str,
    rows: &[Vec<String>],
    aligns: &[ColAlign],
    target: Option<(usize, usize)>,
) -> (String, (usize, usize)) {
    let ncols = aligns.len();
    let mut widths: Vec<usize> = aligns.iter().map(|a| a.min_width()).collect();
    for (r_idx, row) in rows.iter().enumerate() {
        if r_idx == 1 {
            continue;
        }
        for (c, cell) in row.iter().enumerate().take(ncols) {
            widths[c] = widths[c].max(cell.chars().count());
        }
    }

    let mut out = String::new();
    let mut sel = (0usize, 0usize);
    for (r_idx, row) in rows.iter().enumerate() {
        if r_idx > 0 {
            out.push('\n');
        }
        out.push_str(indent);
        out.push('|');
        for c in 0..ncols {
            out.push(' ');
            if r_idx == 1 {
                out.push_str(&aligns[c].format_sep(widths[c]));
            } else {
                let cell = row.get(c).map_or("", String::as_str);
                let cell_start = out.len();
                out.push_str(cell);
                let cell_end = out.len();
                let pad = widths[c].saturating_sub(cell.chars().count());
                for _ in 0..pad {
                    out.push(' ');
                }
                if target == Some((r_idx, c)) {
                    sel = if cell.is_empty() { (cell_start, cell_start) } else { (cell_start, cell_end) };
                }
            }
            out.push_str(" |");
        }
    }
    (out, sel)
}

/// True when `caret` lies inside a valid GFM table (header + separator + optional body rows).
pub fn in_table(text: &str, caret: usize) -> bool {
    find_table_at(text, caret).is_some()
}

/// `Tab` / `Shift+Tab` inside a GFM table: moves between cells, skips the separator row, aligns
/// pipes on cell leave, and appends a new empty body row when tabbing past the last cell.
pub fn table_tab(text: &str, a: usize, b: usize, backwards: bool) -> Option<Edit> {
    let (lo, hi) = (a.min(b).min(text.len()), a.max(b).min(text.len()));
    if lo < hi && text[lo..hi].contains('\n') {
        return None;
    }
    let mut tbl = find_table_at(text, lo)?;
    let ncols = tbl.aligns.len();
    let (r, c) = (tbl.caret_row, tbl.caret_col);

    let target = if !backwards {
        if r == 0 {
            if c + 1 < ncols {
                (0, c + 1)
            } else {
                if tbl.rows.len() <= 2 {
                    tbl.rows.push(vec![String::new(); ncols]);
                }
                (2, 0)
            }
        } else if r == 1 {
            if tbl.rows.len() <= 2 {
                tbl.rows.push(vec![String::new(); ncols]);
            }
            (2, 0)
        } else if c + 1 < ncols {
            (r, c + 1)
        } else if r + 1 < tbl.rows.len() {
            (r + 1, 0)
        } else {
            tbl.rows.push(vec![String::new(); ncols]);
            (tbl.rows.len() - 1, 0)
        }
    } else if r == 0 {
        if c > 0 { (0, c - 1) } else { (0, 0) }
    } else if r == 1 {
        (0, ncols - 1)
    } else if c > 0 {
        (r, c - 1)
    } else if r == 2 {
        (0, ncols - 1)
    } else {
        (r - 1, ncols - 1)
    };

    let (formatted, (s0, s1)) = format_table_block(&tbl.indent, &tbl.rows, &tbl.aligns, Some(target));
    Some(Edit {
        start: tbl.start,
        end: tbl.end,
        insert: formatted,
        sel: (tbl.start + s0, tbl.start + s1),
    })
}

/// `Enter` inside a GFM table: inserts a properly aligned empty row below the current row, or
/// exits the table cleanly when pressing `Enter` on an already-empty last body row.
pub fn table_enter(text: &str, a: usize, b: usize) -> Option<Edit> {
    if a != b {
        return None;
    }
    let mut tbl = find_table_at(text, a)?;
    let ncols = tbl.aligns.len();
    let r = tbl.caret_row;

    if r >= 2 && r == tbl.rows.len() - 1 && tbl.rows[r].iter().all(|cell| cell.trim().is_empty()) {
        tbl.rows.pop();
        let (mut formatted, _) = format_table_block(&tbl.indent, &tbl.rows, &tbl.aligns, None);
        formatted.push('\n');
        let at = tbl.start + formatted.len();
        return Some(Edit { start: tbl.start, end: tbl.end, insert: formatted, sel: caret(at) });
    }

    let insert_at = if r <= 1 { 2 } else { r + 1 };
    tbl.rows.insert(insert_at, vec![String::new(); ncols]);
    let (formatted, (s0, s1)) = format_table_block(&tbl.indent, &tbl.rows, &tbl.aligns, Some((insert_at, 0)));
    Some(Edit {
        start: tbl.start,
        end: tbl.end,
        insert: formatted,
        sel: (tbl.start + s0, tbl.start + s1),
    })
}

// ---------- Auto-pair, Wrap-selection & Pair-backspace (P-MD-07) ----------

fn is_escaped_at(ln: &str, col: usize) -> bool {
    let b = ln.as_bytes();
    let mut count = 0usize;
    let mut i = col.min(b.len());
    while i > 0 && b[i - 1] == b'\\' {
        count += 1;
        i -= 1;
    }
    count % 2 == 1
}

/// True when unescaped occurrences of `open`/`close` outside inline code on `ln` are balanced
/// (or over-closed), so typing `close` right before an existing `close` should skip over it.
fn bracket_balanced_for_skip(ln: &str, open: u8, close: u8, in_code: &[bool]) -> bool {
    let b = ln.as_bytes();
    let (mut opens, mut closes) = (0usize, 0usize);
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() {
            i += 2;
            continue;
        }
        if !in_code[i] {
            if b[i] == open {
                opens += 1;
            } else if b[i] == close {
                closes += 1;
            }
        }
        i += 1;
    }
    opens > 0 && opens <= closes
}

fn quote_count_even(ln: &str, quote: u8, in_code: &[bool]) -> bool {
    let b = ln.as_bytes();
    let mut n = 0usize;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() {
            i += 2;
            continue;
        }
        if b[i] == quote && (quote == b'`' || !in_code[i]) {
            n += 1;
        }
        i += 1;
    }
    n % 2 == 0
}

/// Auto-pairs `(`, `[`, `"`, `` ` `` on a collapsed caret (outside fences/comments/inline code and
/// never immediately before an alphanumeric character), skips over balanced closing delimiters
/// `)`, `]`, `"`, `` ` ``, and wraps a non-empty selection when typing `*`, `_`, `` ` ``, `[`, `"`,
/// or `(` (keeping the inner text selected so typing `*` twice produces `**word**`).
pub fn auto_pair(text: &str, a: usize, b: usize, ch: char) -> Option<Edit> {
    let (lo, hi) = (a.min(b).min(text.len()), a.max(b).min(text.len()));
    if lo < hi {
        let (open, close) = match ch {
            '*' => ('*', '*'),
            '_' => ('_', '_'),
            '`' => ('`', '`'),
            '[' => ('[', ']'),
            '"' => ('"', '"'),
            '(' => ('(', ')'),
            _ => return None,
        };
        let inner = &text[lo..hi];
        let insert = format!("{open}{inner}{close}");
        let olen = open.len_utf8();
        return Some(Edit { start: lo, end: hi, insert, sel: (lo + olen, hi + olen) });
    }

    let pos = lo;
    let (ls, le, st, first) = caret_line_state(text, pos);
    if st.block != Block::None {
        return None;
    }
    let ln = &text[ls..le];
    if (first && ln == "---") || fence_open(ln).is_some() || ln.trim_start().starts_with("<!--") {
        return None;
    }
    let col = pos.saturating_sub(ls);
    if is_escaped_at(ln, col) {
        return None;
    }
    let in_code = inline_code_mask(ln);
    let prev_ch = ln[..col].chars().next_back();
    let next_ch = ln[col..].chars().next();

    // 1. Closing-delimiter skip-over.
    match ch {
        ')' => {
            if next_ch == Some(')') && !in_code[col] && bracket_balanced_for_skip(ln, b'(', b')', &in_code) {
                return Some(Edit { start: pos, end: pos, insert: String::new(), sel: caret(pos + 1) });
            }
            return None;
        }
        ']' => {
            if next_ch == Some(']') && !in_code[col] && bracket_balanced_for_skip(ln, b'[', b']', &in_code) {
                return Some(Edit { start: pos, end: pos, insert: String::new(), sel: caret(pos + 1) });
            }
            return None;
        }
        '"' => {
            if next_ch == Some('"') && !in_code[col] && quote_count_even(ln, b'"', &in_code) {
                return Some(Edit { start: pos, end: pos, insert: String::new(), sel: caret(pos + 1) });
            }
        }
        '`' => {
            if next_ch == Some('`') && quote_count_even(ln, b'`', &in_code) {
                return Some(Edit { start: pos, end: pos, insert: String::new(), sel: caret(pos + 1) });
            }
        }
        _ => {}
    }

    // 2. Collapsed-caret auto-pair insertion (outside inline code).
    if in_code[col] {
        return None;
    }
    let next_word = next_ch.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let prev_word = prev_ch.is_some_and(|c| c.is_alphanumeric() || c == '_');
    match ch {
        '(' if !next_word => Some(Edit { start: pos, end: pos, insert: "()".into(), sel: caret(pos + 1) }),
        '[' if !next_word => Some(Edit { start: pos, end: pos, insert: "[]".into(), sel: caret(pos + 1) }),
        '"' if !prev_word && prev_ch != Some('"') && !next_word && quote_count_even(ln, b'"', &in_code) => {
            Some(Edit { start: pos, end: pos, insert: "\"\"".into(), sel: caret(pos + 1) })
        }
        '`' if !prev_word && prev_ch != Some('`') && !next_word && quote_count_even(ln, b'`', &in_code) => {
            Some(Edit { start: pos, end: pos, insert: "``".into(), sel: caret(pos + 1) })
        }
        _ => None,
    }
}

/// `Backspace` between an empty auto-paired delimiter (`(|)`, `[|]`, `"|"`, `` `|` ``) deletes
/// both delimiters in one step.
pub fn pair_backspace(text: &str, a: usize, b: usize) -> Option<Edit> {
    if a != b || a == 0 || a >= text.len() {
        return None;
    }
    let pos = a;
    let (ls, le, st, first) = caret_line_state(text, pos);
    if st.block != Block::None {
        return None;
    }
    let ln = &text[ls..le];
    if (first && ln == "---") || fence_open(ln).is_some() || ln.trim_start().starts_with("<!--") {
        return None;
    }
    let col = pos.saturating_sub(ls);
    if col == 0 || col >= ln.len() {
        return None;
    }
    let prev_ch = ln[..col].chars().next_back()?;
    let next_ch = ln[col..].chars().next()?;
    let prev_len = prev_ch.len_utf8();
    let next_len = next_ch.len_utf8();
    if is_escaped_at(ln, col - prev_len) {
        return None;
    }
    let is_pair = match (prev_ch, next_ch) {
        ('(', ')') | ('[', ']') => true,
        ('"', '"') | ('`', '`') => {
            let prev_before = ln[..col - prev_len].chars().next_back();
            let next_after = ln[col + next_len..].chars().next();
            prev_before != Some(prev_ch) && next_after != Some(next_ch)
        }
        _ => false,
    };
    is_pair.then(|| Edit {
        start: pos - prev_len,
        end: pos + next_len,
        insert: String::new(),
        sel: caret(pos - prev_len),
    })
}

/// A heading prefix as the heading keys count it (WR-61): up to three spaces, one to six `#`,
/// then spaces, tabs or the line end. Its level and length.
fn heading_prefix(ln: &str) -> Option<(usize, usize)> {
    let b = ln.as_bytes();
    let i = indent3(b)?;
    let n = b[i..].iter().take_while(|&&c| c == b'#').count();
    if !(1..=6).contains(&n) || !matches!(b.get(i + n), None | Some(b' ' | b'\t')) {
        return None;
    }
    Some((n, i + n + b[i + n..].iter().take_while(|&&c| c == b' ' || c == b'\t').count()))
}

/// Ctrl+Alt+1 to Ctrl+Alt+6 and Ctrl+Alt+0 (WR-59, WR-60): sets the caret line's heading level, clears it
/// when the level is the line's own or 0. The caret keeps its place in the heading text.
pub fn heading(text: &str, focus: usize, level: usize) -> Edit {
    let (ls, le) = line_at(text, focus);
    let ln = &text[ls..le];
    let (cur, plen) = heading_prefix(ln).unwrap_or((0, 0));
    let prefix = if level == 0 || level == cur { String::new() } else { format!("{} ", "#".repeat(level)) };
    let col = (focus - ls).saturating_sub(plen);
    let at = ls + prefix.len() + col;
    Edit { start: ls, end: ls + plen, insert: prefix, sel: caret(at) }
}

/// Ctrl+Shift+Enter: toggles `[ ]` / `[x]` on every task line in the selection (if all tasks are
/// checked, unchecks them; otherwise checks all unchecked tasks). If no line in the selection is
/// a task yet, converts via `Fmt::Task`.
pub fn toggle_checkbox(text: &str, a: usize, b: usize) -> Option<Edit> {
    let lines = lines_of(text, a.min(b), a.max(b));
    let mut has_task = false;
    let mut all_checked = true;
    for &(ls, le) in &lines {
        let ln = &text[ls..le];
        if let Some(l) = md::list_line(ln)
            && let Some(t) = l.task
        {
            has_task = true;
            if &ln[t.start + 1..t.start + 2] == " " {
                all_checked = false;
            }
        }
    }
    if !has_task {
        return Some(crate::format::apply(text, a, b, crate::format::Fmt::Task));
    }
    let mark = if all_checked { " " } else { "x" };
    per_line(text, a, b, |ln| {
        let l = md::list_line(ln)?;
        let t = l.task?;
        let mut s = ln.to_string();
        s.replace_range(t.start + 1..t.start + 2, mark);
        (s != ln).then_some((s, 0))
    })
}

/// Alt+Up / Alt+Down: moves the line or selected lines up or down one line as a single edit,
/// keeping the caret or selection at the same offset within the moved lines.
pub fn move_lines(text: &str, a: usize, b: usize, down: bool) -> Option<Edit> {
    let lines = lines_of(text, a.min(b), a.max(b));
    let (start, end) = (lines[0].0, lines[lines.len() - 1].1);
    let block = &text[start..end];
    if !down {
        if start == 0 {
            return None;
        }
        let prev_end = start - 1;
        let prev_start = text[..prev_end].rfind('\n').map_or(0, |i| i + 1);
        let prev = &text[prev_start..prev_end];
        let delta = prev.len() + 1;
        let insert = format!("{block}\n{prev}");
        Some(Edit { start: prev_start, end, insert, sel: (a - delta, b - delta) })
    } else {
        if end >= text.len() {
            return None;
        }
        let next_start = end + 1;
        let next_end = text[next_start..].find('\n').map_or(text.len(), |i| next_start + i);
        let next = &text[next_start..next_end];
        let delta = next.len() + 1;
        let insert = format!("{next}\n{block}");
        Some(Edit {
            start,
            end: next_end,
            insert,
            sel: ((a + delta).min(text.len()), (b + delta).min(text.len())),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ink() -> Ink {
        let c = |r: u8| Color::BLACK.alpha(r as f32 / 16.0);
        Ink { text: c(1), strong: c(2), dim: c(3), faint: c(4), ghost: c(5), mark: c(6), link: c(7), code: c(8), code_bg: c(9), wash: c(10) }
    }

    fn style(ln: &str, st: State) -> (Styled, State) {
        line(ln, false, st, 14.0, &ink(), &|t| t == "Ideas")
    }

    /// The colour the last span over `[a, b)` gives it, as Rune's flattening does.
    fn color_at(s: &Styled, at: usize) -> Option<Color> {
        s.spans.iter().filter(|x| x.start as usize <= at && at < x.end as usize).filter_map(|x| x.color).last()
    }

    fn span_at(s: &Styled, at: usize) -> Span {
        let mut m = Span::new(at, at + 1);
        for x in s.spans.iter().filter(|x| x.start as usize <= at && at < x.end as usize) {
            if x.weight.is_some() {
                m.weight = x.weight;
            }
            if x.color.is_some() {
                m.color = x.color;
            }
            if x.size.is_some() {
                m.size = x.size;
            }
            if x.bg.is_some() {
                m.bg = x.bg;
            }
            m.mono |= x.mono;
            m.italic |= x.italic;
        }
        m
    }

    #[test]
    fn marks_next_to_wide_characters_style_without_panicking() {
        // Every emphasis mark at every spot around characters of two, three and four bytes:
        // the scanner steps byte by byte and must not cut one of them in half.
        for ln in ["a…*b*", "…_x_…", "→**b**…", "é*", "*…", "~~é~~", "==😀==", "“_”", "*a…*", "x…_"] {
            style(ln, State::default());
        }
        let (s, _) = style("so… *this* stays", State::default());
        assert!(span_at(&s, "so… *".len()).italic, "the mark after the ellipsis still works");
    }

    #[test]
    fn wr_04_state_carries_and_lines_repeat() {
        let (_, s1) = style("```rust", State::default());
        assert_eq!(s1.block, Block::Fence(b'`', 3));
        let (a, s2) = style("let x = **1**;", s1);
        assert_eq!(color_at(&a, 9), Some(ink().code), "no inline parsing in a fence (WR-10)");
        assert_eq!(s2, s1);
        assert_eq!(style("let x = **1**;", s1), (a, s2), "same text and state, same spans");
        let (c, s3) = style("```", s2);
        assert_eq!((color_at(&c, 0), s3.block), (Some(ink().faint), Block::None));
        assert_eq!(style("````", State { block: Block::Fence(b'`', 4), ..s3 }).1.block, Block::None);
        assert_eq!(style("```", State { block: Block::Fence(b'`', 4), ..s3 }).1.block, Block::Fence(b'`', 4), "a shorter run does not close");
    }

    #[test]
    fn wr_09_fences() {
        assert_eq!(fence_open("   ~~~ python"), Some((b'~', 3)));
        assert_eq!(fence_open("    ```"), None);
        assert_eq!(fence_open("``` a`b"), None);
        let (s, _) = style("```js", State::default());
        assert_eq!(span_at(&s, 0).size, Some(12.0));
        assert!(span_at(&s, 0).mono);
    }

    #[test]
    fn wr_12_13_front_matter_and_comments() {
        let (_, s) = line("---", true, State::default(), 14.0, &ink(), &|_| false);
        assert_eq!(s.block, Block::Front);
        assert_eq!(line("---", false, State::default(), 14.0, &ink(), &|_| false).1.block, Block::None, "only on line 1");
        let (k, s) = style("title: Notes", s);
        assert_eq!((color_at(&k, 2), color_at(&k, 8)), (Some(ink().mark), Some(ink().dim)));
        assert_eq!(style("...", s).1.block, Block::None);
        let (_, c) = style("<!-- a", State::default());
        assert_eq!(c.block, Block::Comment);
        let (x, c) = style("**b** -->", c);
        assert_eq!((color_at(&x, 2), c.block), (Some(ink().faint), Block::None));
        assert_eq!(style("<!-- one line -->", State::default()).1.block, Block::None);
    }

    #[test]
    fn wr_14_15_headings() {
        let (s, _) = style("## Plain *files* ##", State::default());
        let h = span_at(&s, 4);
        assert_eq!((h.weight, h.color, h.size), (Some(700.0), Some(ink().strong), Some(18.0)));
        let m = span_at(&s, 0);
        assert_eq!((m.weight, m.color, m.size), (Some(400.0), Some(ink().faint), Some(18.0)));
        assert_eq!(color_at(&s, 17), Some(ink().faint), "the closing run");
        assert!(span_at(&s, 10).italic, "inline rules run in the heading");
        assert_eq!(atx("#tag"), None);
        assert_eq!(atx("#"), Some((1, 1, 1)));
        assert_eq!(heading_size(14.0, 1), 21.0);
        assert_eq!(heading_size(14.0, 3), 16.0);
        assert_eq!(heading_size(14.0, 5), 14.0);
    }

    #[test]
    fn wr_17_18_breaks_and_setext() {
        assert_eq!(color_at(&style("* * *", State::default()).0, 0), Some(ink().faint));
        let after = State { block: Block::None, after_text: true };
        assert_eq!(color_at(&style("===", after).0, 0), Some(ink().faint));
        assert_eq!(color_at(&style("===", State::default()).0, 0), None);
    }

    #[test]
    fn wr_19_20_21_quotes_lists_tasks() {
        let (q, _) = style("> > - item", State::default());
        assert_eq!(color_at(&q, 2), Some(ink().mark));
        let s = span_at(&q, 6);
        assert!(s.italic && s.color == Some(ink().dim), "a list in a quote is a quote (WR-08)");
        let (l, _) = style("  12) [x] done **b**", State::default());
        assert_eq!(color_at(&l, 2), Some(ink().mark));
        assert!(span_at(&l, 6).mono);
        assert_eq!(color_at(&l, 11), Some(ink().faint));
        assert_eq!(l.strikes, vec![(10, 20, ink().faint)]);
        assert_eq!(color_at(&style("-x", State::default()).0, 0), None);
    }

    #[test]
    fn wr_23_24_25_tables_refs_footnotes() {
        assert_eq!(color_at(&style("|---|:--:|", State::default()).0, 1), Some(ink().faint));
        assert_eq!(color_at(&style("[id]: https://x.org", State::default()).0, 1), Some(ink().faint));
        let (f, _) = style("[^1]: note *a*", State::default());
        assert_eq!((color_at(&f, 2), color_at(&f, 6)), (Some(ink().mark), None));
        let (t, _) = style("| a | b\\| |", State::default());
        assert_eq!((color_at(&t, 0), color_at(&t, 4), color_at(&t, 8), color_at(&t, 10)), (Some(ink().faint), Some(ink().faint), None, Some(ink().faint)));
        assert_eq!(color_at(&t, 7), Some(ink().faint), "the escape's backslash");
    }

    #[test]
    fn wr_27_28_escapes_and_code() {
        let (s, _) = style(r"\*not* and `a **b**` x", State::default());
        assert_eq!(color_at(&s, 0), Some(ink().faint));
        assert!(!span_at(&s, 3).italic, "an escaped mark opens nothing");
        let chip = span_at(&s, 14);
        assert_eq!((chip.mono, chip.bg, chip.color, chip.weight), (true, Some(ink().code_bg), Some(ink().code), None));
        assert_eq!(color_at(&s, 11), Some(ink().faint), "the backticks are faint on the chip");
        let (d, _) = style("``a ` b``", State::default());
        assert_eq!(span_at(&d, 4).bg, Some(ink().code_bg));
    }

    #[test]
    fn wr_29_to_35_html_links_urls_footnotes() {
        let (s, _) = style("<b>x</b> [text](u \"t\") ![alt](i.png) [r][id]", State::default());
        assert_eq!((color_at(&s, 0), color_at(&s, 5)), (Some(ink().faint), Some(ink().faint)));
        assert_eq!((color_at(&s, 9), color_at(&s, 10)), (Some(ink().faint), Some(ink().link)));
        assert_eq!(span_at(&s, 15).size, Some(12.0));
        let alt = span_at(&s, 26);
        assert!(alt.italic && alt.color == Some(ink().dim));
        assert_eq!((color_at(&s, 38), color_at(&s, 40)), (Some(ink().link), Some(ink().faint)));
        let (u, _) = style("see https://a.org/x). and <mailto:me@x.org> [^n]", State::default());
        assert_eq!((color_at(&u, 4), color_at(&u, 18), color_at(&u, 19)), (Some(ink().link), Some(ink().link), None));
        assert_eq!((color_at(&u, 26), color_at(&u, 27)), (Some(ink().faint), Some(ink().link)));
        assert_eq!(color_at(&u, 45), Some(ink().mark));
        assert_eq!(color_at(&style("x(https://a.org)", State::default()).0, 3), None);
    }

    #[test]
    fn wr_36_37_emphasis() {
        let (s, _) = style("**b** *i* _u_ ~~s~~ ==h== snake_case 2*3*4", State::default());
        assert_eq!(span_at(&s, 2).weight, Some(700.0));
        assert_eq!(color_at(&s, 0), Some(ink().faint));
        assert!(span_at(&s, 7).italic && span_at(&s, 11).italic);
        assert_eq!(s.strikes, vec![(16, 17, ink().dim)]);
        assert_eq!(span_at(&s, 22).bg, Some(ink().wash));
        assert!(!span_at(&s, 32).italic, "no italic inside a word");
        let (n, _) = style("** not bold**", State::default());
        assert_eq!(span_at(&n, 4).weight, None);
        let (bi, _) = style("***both***", State::default());
        assert_eq!(span_at(&bi, 4).weight, Some(700.0));
    }

    #[test]
    fn wr_220_221_note_links_and_tags() {
        let (s, _) = style("[[Ideas]] [[Gone]] ![[a.png]] #tag x#no", State::default());
        assert_eq!((color_at(&s, 0), color_at(&s, 3), color_at(&s, 12)), (Some(ink().faint), Some(ink().link), Some(ink().dim)));
        assert!(span_at(&s, 22).italic);
        assert_eq!(color_at(&s, 31), Some(ink().mark));
        assert_eq!(color_at(&s, 37), None);
    }

    #[test]
    fn wr_82_fade_swaps_colours() {
        let (s, _) = style("a `c` **b**", State::default());
        let f = fade(&s, 11, ink().ghost);
        assert!(f.spans.iter().all(|x| x.color == Some(ink().ghost) && x.bg.is_none()));
        assert_eq!(span_at(&f, 8).weight, Some(700.0));
    }

    #[test]
    fn wr_188_count() {
        let t = "---\ntitle: x\n---\n# Two words\n\n```\nnot counted\n```\nIt's [a link](https://x.org) e.g. well-known <b>tag</b> https://y.org";
        let c = count(t);
        // Two, words, It's, a, link, e.g, well, known, tag.
        assert_eq!(c.words, 9);
        assert_eq!(c.minutes, 1);
        assert_eq!(count("").minutes, 0);
        assert_eq!(count("a b").chars, 2);
        // a'b, a, b, a, b, e.g, foo, bar -> 8 words.
        assert_eq!(count_words("a'b a''b a.'b e.g. foo' bar."), 8);
        assert_eq!(count_words("don\u{2019}t stop\u{2019}\u{2019}now"), 3);

        // WORDSEL: range count excludes front matter and open code fences identically to `count`.
        let doc = "---\ntitle: Front Matter Words\ntags: [alpha, beta]\n---\n\nOne two three four.\n\n```rust\nlet hidden = five_six;\n```\n\nSeven eight.\n";
        assert_eq!(count(doc).words, 6);
        assert_eq!(count_words_range(doc, 0, doc.len()), count(doc).words, "Ctrl+A matches total");
        let front_end = strip_front_offset(doc);
        assert_eq!(count_words_range(doc, 0, front_end), 0, "selection inside front matter is 0");
        assert_eq!(count_words_range(doc, 4, 25), 0, "partial front-matter selection is 0");
        let two_end = doc.find("three").unwrap();
        assert_eq!(count_words_range(doc, 10, two_end), 2, "selection crossing delimiter counts body only");
        let code_a = doc.find("let hidden").unwrap();
        let code_b = doc.find(";\n").unwrap() + 1;
        assert_eq!(count_words_range(doc, code_a, code_b), 0, "selection starting mid-fence is 0");
        let seven_a = doc.find("Seven").unwrap();
        assert_eq!(count_words_range(doc, code_a, doc.len()), 2, "mid-fence to end counts trailing prose only");
        assert_eq!(count_words_range(doc, doc.len(), seven_a), 2, "reversed selection range normalizes");
    }

    #[test]
    fn livepace_line_and_fade_spans_are_sorted_and_disjoint() {
        let i = ink();
        let long = concat!(
            "---\ntitle: Sample\ntags: [one, two]\n---\n\n",
            "# Heading *italic* and **bold** ##\n\n",
            "> > Nested quote with `code` and ==highlight== and ~~strike~~\n\n",
            "- [x] Done task with [[Ideas]] and [[Missing]] #tag\n",
            "  12) Ordered item with [link](https://example.com \"title\") and [^1]\n\n",
            "| Col A | Col B |\n|---|---:|\n| `a` | **b** |\n\n",
            "```rust\nlet x = **not_bold**;\n```\n\n",
            "<!-- comment\nmulti line -->\n\n",
            "[^1]: Footnote body with https://example.org/path.\n",
        );
        let mut st = State::default();
        for (idx, ln) in long.split('\n').enumerate() {
            let (raw, next_raw) = line_raw(ln, idx == 0, st, 14.0, &i, &|t| t == "Ideas");
            let (flat, next_flat) = line(ln, idx == 0, st, 14.0, &i, &|t| t == "Ideas");
            assert_eq!(next_raw, next_flat);
            assert!(
                flat.spans.iter().all(|s| s.start < s.end) && flat.spans.windows(2).all(|w| w[0].end <= w[1].start),
                "line {idx} spans must be strictly non-empty, sorted, and disjoint: {:?}",
                flat.spans
            );
            // Every byte resolves to the exact same merged attributes as unflattened spans.
            for b in 0..ln.len() {
                assert_eq!(span_at(&raw, b), span_at(&flat, b), "line {idx} byte {b}");
            }
            let faded = fade(&flat, ln.len(), i.ghost);
            assert!(
                faded.spans.iter().all(|s| s.start < s.end) && faded.spans.windows(2).all(|w| w[0].end <= w[1].start),
                "line {idx} faded spans must be strictly non-empty, sorted, and disjoint: {:?}",
                faded.spans
            );
            st = next_flat;
        }
    }

    fn run(text: &str, at: usize, f: impl Fn(&str, usize, usize) -> Option<Edit>) -> Option<(String, usize)> {
        f(text, at, at).map(|e| (format!("{}{}{}", &text[..e.start], e.insert, &text[e.end..]), e.sel.0))
    }

    #[test]
    fn wr_39_to_44_enter() {
        assert_eq!(run("1. a", 4, enter), Some(("1. a\n2. ".into(), 8)));
        assert_eq!(run("9) a", 4, enter), Some(("9) a\n10) ".into(), 9)));
        assert_eq!(run("  - [x] a", 9, enter), Some(("  - [x] a\n  - [ ] ".into(), 18)));
        assert_eq!(run("- one\n- ", 8, enter), Some(("- one\n".into(), 6)));
        assert_eq!(run("> > q", 5, enter), Some(("> > q\n> > ".into(), 10)));
        assert_eq!(run("> ", 2, enter), Some(("".into(), 0)));
        assert_eq!(run("- item", 1, enter), None, "inside the prefix");
        assert_eq!(run("plain", 5, enter), None);
        assert_eq!(enter("- a", 0, 3), None, "a selection");
    }

    #[test]
    fn wr_47_48_50_tab() {
        assert_eq!(run("2. x", 4, tab), Some(("   2. x".into(), 7)));
        assert_eq!(run("10. x", 5, tab), Some(("    10. x".into(), 9)));
        assert_eq!(run("- x", 3, tab), Some(("  - x".into(), 5)));
        assert_eq!(run("abc", 1, tab), Some(("a    bc".into(), 5)));
        assert_eq!(run("   2. x", 7, shift_tab), Some(("2. x".into(), 4)));
        assert_eq!(run(" - x", 1, shift_tab), Some(("- x".into(), 0)));
        assert_eq!(run("- x", 3, shift_tab), None);
        assert_eq!(run("text", 2, shift_tab), None);
        assert_eq!(run("    code()", 6, shift_tab), Some(("code()".into(), 2)));
        assert_eq!(run("  prose", 4, shift_tab), Some(("prose".into(), 2)));
        assert_eq!(run("\tindented", 3, shift_tab), Some(("indented".into(), 2)));
        assert_eq!(run("      six", 8, shift_tab), Some(("  six".into(), 4)));
        // A selection indents the list lines it touches (open question, WR-49).
        let e = tab("- a\nb\n- c", 0, 9).unwrap();
        assert_eq!(e.insert, "  - a\nb\n  - c");
        assert_eq!(e.sel, (2, 13));
    }

    #[test]
    fn wr_59_60_61_headings() {
        let h = |t: &str, at: usize, l: usize| {
            let e = heading(t, at, l);
            (format!("{}{}{}", &t[..e.start], e.insert, &t[e.end..]), e.sel.0)
        };
        assert_eq!(h("word", 4, 2), ("## word".into(), 7));
        assert_eq!(h("## word", 7, 2), ("word".into(), 4));
        assert_eq!(h("### word", 5, 0), ("word".into(), 1));
        assert_eq!(h("#idea", 0, 2), ("## #idea".into(), 3));
        assert_eq!(h("- item", 6, 1), ("# - item".into(), 8));
        assert_eq!(h("# a\nb", 5, 3), ("# a\n### b".into(), 9));
    }

    #[test]
    fn toggle_checkbox_and_move_lines() {
        let ed = toggle_checkbox("- [ ] milk\n- [x] bread", 2, 2).unwrap();
        let mut s = "- [ ] milk\n- [x] bread".to_string();
        s.replace_range(ed.start..ed.end, &ed.insert);
        assert_eq!(s, "- [x] milk\n- [x] bread");
        assert_eq!(ed.sel, (2, 2));

        let ed = toggle_checkbox(&s, 0, s.len()).unwrap();
        s.replace_range(ed.start..ed.end, &ed.insert);
        assert_eq!(s, "- [ ] milk\n- [ ] bread");

        let ed = toggle_checkbox("plain line", 3, 3).unwrap();
        let mut p = "plain line".to_string();
        p.replace_range(ed.start..ed.end, &ed.insert);
        assert_eq!(p, "- [ ] plain line");

        let text = "one\ntwo\nthree";
        let up = move_lines(text, 5, 5, false).unwrap();
        let mut t = text.to_string();
        t.replace_range(up.start..up.end, &up.insert);
        assert_eq!(t, "two\none\nthree");
        assert_eq!(up.sel, (1, 1));
        assert!(move_lines(&t, 1, 1, false).is_none());

        let dn = move_lines(text, 1, 1, true).unwrap();
        let mut t = text.to_string();
        t.replace_range(dn.start..dn.end, &dn.insert);
        assert_eq!(t, "two\none\nthree");
        assert_eq!(dn.sel, (5, 5));
        assert!(move_lines(text, 10, 10, true).is_none());
    }

    #[test]
    fn active_formats_detects_block_and_inline_marks() {
        let doc = "---\ntitle: A\n---\n# Heading **bold** and *italic*\n\n- [ ] task with ~~strike~~ and `code`\n- bullet\n1. number\n> quote ***both***\n```\n**not bold**\n```\n";
        assert_eq!(active_formats(doc, doc.find("title").unwrap()), ActiveFormats::default());
        let h_bold = active_formats(doc, doc.find("bold").unwrap() + 2);
        assert!(h_bold.heading && h_bold.bold && !h_bold.italic);
        // Caret right at the closing mark (as after Find selects inner text).
        let h_bold_end = active_formats(doc, doc.find("bold").unwrap() + 4);
        assert!(h_bold_end.heading && h_bold_end.bold);
        let h_it = active_formats(doc, doc.find("italic").unwrap() + 2);
        assert!(h_it.heading && h_it.italic && !h_it.bold);
        let task_st = active_formats(doc, doc.find("strike").unwrap() + 2);
        assert!(task_st.task && task_st.strike && !task_st.bullet);
        let task_cd = active_formats(doc, doc.find("code").unwrap() + 2);
        assert!(task_cd.task && task_cd.code);
        assert!(active_formats(doc, doc.find("bullet").unwrap()).bullet);
        assert!(active_formats(doc, doc.find("number").unwrap()).number);
        let qb = active_formats(doc, doc.find("both").unwrap() + 2);
        assert!(qb.quote && qb.bold && qb.italic);
        assert_eq!(active_formats(doc, doc.find("not bold").unwrap() + 2), ActiveFormats::default());
        // Empty pair right after Ctrl+B / Ctrl+I / Ctrl+E.
        assert!(active_formats("a **** b", 4).bold);
        assert!(active_formats("a `` b", 3).code);
        assert!(active_formats("a ~~ ~~", 3).strike == false);
        assert!(active_formats("a ~~~~ b", 4).strike);
    }

    #[test]
    fn link_at_caret_detects_wiki_markdown_autolink_and_bare_urls() {
        let line = "See [[Beta#Details|B]], [Tarn](https://example.com \"home\"), <mailto:a@b.c>, www.rust-lang.org. and `https://skip.me`";
        assert_eq!(link_at_caret(line, line.find("Beta").unwrap()), Some(CaretLink::Wiki("Beta#Details".into())));
        assert_eq!(link_at_caret(line, line.find("Tarn").unwrap() + 5), Some(CaretLink::Url("https://example.com".into())));
        assert_eq!(link_at_caret(line, line.find("a@b.c").unwrap()), Some(CaretLink::Url("mailto:a@b.c".into())));
        assert_eq!(link_at_caret(line, line.find("rust-lang").unwrap()), Some(CaretLink::Url("https://www.rust-lang.org".into())));
        assert_eq!(link_at_caret(line, line.find("skip.me").unwrap()), None);
        assert_eq!(link_at_caret("![pic](attachments/a.png)", 4), None);
        assert_eq!(link_at_caret("![[pic.png]]", 5), None);
    }

    #[test]
    fn ac_trigger_detects_wiki_and_tag_prefixes() {
        assert_eq!(
            ac_trigger("See [[Be", 8),
            Some(AcTrigger { kind: AcKind::Wiki, start: 4, end: 8, query: "Be".into() })
        );
        assert_eq!(
            ac_trigger("See [[", 6),
            Some(AcTrigger { kind: AcKind::Wiki, start: 4, end: 6, query: "".into() })
        );
        assert_eq!(ac_trigger("See [[Beta]] x", 14), None);
        assert_eq!(ac_trigger("![[pic", 6), None);
        assert_eq!(
            ac_trigger("Hello #des", 10),
            Some(AcTrigger { kind: AcKind::Tag, start: 6, end: 10, query: "des".into() })
        );
        assert_eq!(ac_trigger("# Heading", 2), None);
        assert_eq!(ac_trigger("## Sub", 3), None);
        assert_eq!(ac_trigger("`[[Be`", 5), None);
        assert_eq!(ac_trigger("```\n[[Be\n```", 8), None);
        assert_eq!(
            ac_trigger("See [Docs](https://ex", 21),
            Some(AcTrigger { kind: AcKind::Url, start: 11, end: 21, query: "https://ex".into() })
        );
        assert_eq!(
            ac_trigger("See [Docs]()", 11),
            Some(AcTrigger { kind: AcKind::Url, start: 11, end: 11, query: "".into() })
        );
        assert_eq!(ac_trigger("See [Docs](https://ex) ok", 25), None);
        assert_eq!(ac_trigger("![pic](https://ex", 17), None);
        assert_eq!(
            ac_trigger("Visit https://ex", 16),
            Some(AcTrigger { kind: AcKind::Url, start: 6, end: 16, query: "https://ex".into() })
        );
        assert_eq!(ac_trigger("`https://ex`", 11), None);
    }

    #[test]
    fn extract_urls_collects_markdown_autolink_and_bare_urls() {
        let doc = "See [Rust Docs](https://doc.rust-lang.org) and <https://example.com/a> and https://tarn.app.\n![img](https://skip.img/a.png)\n`https://skip.code`\n```\nhttps://skip.fence\n```\n";
        let got = extract_urls(doc);
        assert_eq!(
            got,
            vec![
                ("https://doc.rust-lang.org".into(), "Rust Docs".into()),
                ("https://example.com/a".into(), "".into()),
                ("https://tarn.app".into(), "".into()),
            ]
        );
    }

    #[test]
    fn next_completion_slot_cycles_links_tags_and_urls_without_breaking_list_indent() {
        let line = "- [ ] Review [[Alpha]] and [Docs](https://example.com) #design";
        let slots = completion_slots(line);
        let texts: Vec<&str> = slots.iter().map(|s| &line[s.inner.clone()]).collect();
        assert_eq!(texts, vec!["Alpha", "Docs", "https://example.com", "design"]);

        // Caret at end of card (touching `#design`): Tab cycles Alpha -> Docs -> URL -> design.
        let s0 = next_completion_slot(line, line.len(), line.len(), false, SlotTabMode::Sheet).unwrap();
        assert_eq!(&line[s0.0..s0.1], "Alpha");
        let s1 = next_completion_slot(line, s0.0, s0.1, false, SlotTabMode::Sheet).unwrap();
        assert_eq!(&line[s1.0..s1.1], "Docs");
        let s2 = next_completion_slot(line, s1.0, s1.1, false, SlotTabMode::Sheet).unwrap();
        assert_eq!(&line[s2.0..s2.1], "https://example.com");
        let s3 = next_completion_slot(line, s2.0, s2.1, false, SlotTabMode::Sheet).unwrap();
        assert_eq!(&line[s3.0..s3.1], "design");
        let back = next_completion_slot(line, s3.0, s3.1, true, SlotTabMode::Sheet).unwrap();
        assert_eq!(&line[back.0..back.1], "https://example.com");

        // Plain subtask line in a multi-line card preserves list indent (returns None).
        let multi = "- [ ] Parent [[Alpha]]\n- [ ] Plain subtask";
        assert_eq!(next_completion_slot(multi, multi.len(), multi.len(), false, SlotTabMode::Sheet), None);

        // In MapInline: Tab inside `[Docs|](https://example.com)` jumps to URL, then exits past `)`,
        // then returns None at the end so Tab can commit and add a child.
        let map_ln = "[Docs](https://example.com)";
        let u = next_completion_slot(map_ln, 5, 5, false, SlotTabMode::MapInline).unwrap();
        assert_eq!(&map_ln[u.0..u.1], "https://example.com");
        let out = next_completion_slot(map_ln, u.0, u.1, false, SlotTabMode::MapInline).unwrap();
        assert_eq!(out, (map_ln.len(), map_ln.len()));
        assert_eq!(next_completion_slot(map_ln, out.0, out.1, false, SlotTabMode::MapInline), None);
    }

    #[test]
    fn heading_wikilinks_resolve_by_note_or_fragment() {
        let ink = ink();
        let ln = "See [[Beta#Details]] and [[#Local]] and [[Missing#Sec]].";
        let (styled, _) = super::line(ln, false, State::default(), 14.0, &ink, &|name| name == "Beta");
        assert_eq!(color_at(&styled, ln.find("Beta#Details").unwrap()), Some(ink.link));
        assert_eq!(color_at(&styled, ln.find("#Local").unwrap()), Some(ink.link));
        assert_eq!(color_at(&styled, ln.find("Missing#Sec").unwrap()), Some(ink.dim));
    }

    fn apply_ed(text: &str, ed: Edit) -> (String, usize, usize) {
        let out = format!("{}{}{}", &text[..ed.start], ed.insert, &text[ed.end..]);
        (out, ed.sel.0, ed.sel.1)
    }

    #[test]
    fn p_md_07_table_tab_shift_tab_enter_and_pipe_alignment() {
        let raw = "| A | Long Header | C |\n| --- | :---: | ---: |\n| 1 | two | 3 |";
        assert!(in_table(raw, 2));
        assert!(!in_table("plain | pipe", 2));
        assert!(!in_table("```\n| A | B |\n| --- | --- |\n```", 8));

        // Tab from header col 0 -> aligns pipes and selects col 1 ("Long Header").
        let (t1, a1, b1) = apply_ed(raw, tab(raw, 2, 2).unwrap());
        assert_eq!(
            t1,
            "| A   | Long Header | C    |\n| --- | :---------: | ---: |\n| 1   | two         | 3    |"
        );
        assert_eq!(&t1[a1..b1], "Long Header");

        // Tab from selected cell -> col 2 ("C").
        let (t2, a2, b2) = apply_ed(&t1, tab(&t1, a1, b1).unwrap());
        assert_eq!(&t2[a2..b2], "C");

        // Tab from last header cell -> skips separator row and selects body row col 0 ("1").
        let (t3, a3, b3) = apply_ed(&t2, tab(&t2, a2, b2).unwrap());
        assert_eq!(&t3[a3..b3], "1");

        // Shift+Tab from body row col 0 -> skips separator row back to header last cell ("C").
        let (t4, a4, b4) = apply_ed(&t3, shift_tab(&t3, a3, b3).unwrap());
        assert_eq!(&t4[a4..b4], "C");

        // Tab from last cell of last row -> appends a new aligned empty row and places caret in col 0.
        let last_cell = t3.rfind('3').unwrap();
        let (t5, a5, b5) = apply_ed(&t3, tab(&t3, last_cell, last_cell + 1).unwrap());
        assert_eq!(a5, b5, "empty new cell gets collapsed caret");
        assert_eq!(
            t5,
            "| A   | Long Header | C    |\n| --- | :---------: | ---: |\n| 1   | two         | 3    |\n|     |             |      |"
        );
        assert_eq!(&t5[a5 - 2..a5], "| ");

        // Enter on that already-empty last body row exits the table cleanly onto a blank line below.
        let (t6, a6, b6) = apply_ed(&t5, enter(&t5, a5, b5).unwrap());
        assert_eq!(a6, b6);
        assert_eq!(
            t6,
            "| A   | Long Header | C    |\n| --- | :---------: | ---: |\n| 1   | two         | 3    |\n"
        );
        assert_eq!(a6, t6.len());

        // Enter on a non-empty body row inserts an aligned empty row below it.
        let on_two = t3.find("two").unwrap();
        let (t7, a7, b7) = apply_ed(&t3, enter(&t3, on_two, on_two).unwrap());
        assert_eq!(a7, b7);
        assert_eq!(
            t7,
            "| A   | Long Header | C    |\n| --- | :---------: | ---: |\n| 1   | two         | 3    |\n|     |             |      |"
        );

        // Escaped pipes and inline-code pipes stay inside their cells.
        let esc = "| `a | b` | x \\| y |\n| --- | --- |\n| 1 | 2 |";
        let (te, ae, be) = apply_ed(esc, tab(esc, 2, 2).unwrap());
        assert_eq!(&te[ae..be], r"x \| y");
        assert!(te.starts_with("| `a | b` | x \\| y |"));
    }

    #[test]
    fn p_md_07_wrap_selection_and_auto_pair_and_backspace() {
        // Wrap selection keeps inner text selected so typing `*` twice produces `**hello**`.
        let (s1, a1, b1) = apply_ed("say hello!", auto_pair("say hello!", 4, 9, '*').unwrap());
        assert_eq!(s1, "say *hello*!");
        assert_eq!(&s1[a1..b1], "hello");
        let (s2, a2, b2) = apply_ed(&s1, auto_pair(&s1, a1, b1, '*').unwrap());
        assert_eq!(s2, "say **hello**!");
        assert_eq!(&s2[a2..b2], "hello");

        for (ch, want) in [('_', "_hi_"), ('`', "`hi`"), ('[', "[hi]"), ('"', "\"hi\""), ('(', "(hi)")] {
            let (out, a, b) = apply_ed("hi", auto_pair("hi", 0, 2, ch).unwrap());
            assert_eq!(out, want);
            assert_eq!(&out[a..b], "hi");
        }
        // Reversed selection (anchor > focus) wraps identically.
        let (rev, ra, rb) = apply_ed("hi", auto_pair("hi", 2, 0, '[').unwrap());
        assert_eq!((rev.as_str(), &rev[ra..rb]), ("[hi]", "hi"));

        // Collapsed caret auto-pairs `(`, `[`, `"`, `` ` ``.
        assert_eq!(apply_ed("", auto_pair("", 0, 0, '(').unwrap()), ("()".into(), 1, 1));
        assert_eq!(apply_ed("", auto_pair("", 0, 0, '[').unwrap()), ("[]".into(), 1, 1));
        assert_eq!(apply_ed("", auto_pair("", 0, 0, '"').unwrap()), ("\"\"".into(), 1, 1));
        assert_eq!(apply_ed("", auto_pair("", 0, 0, '`').unwrap()), ("``".into(), 1, 1));

        // Never auto-pairs single quote (so `don't` is untouched) or `*`/`_` on collapsed caret.
        assert_eq!(auto_pair("don", 3, 3, '\''), None);
        assert_eq!(auto_pair("", 0, 0, '*'), None);
        assert_eq!(auto_pair("", 0, 0, '_'), None);

        // Never auto-pairs right before a word character.
        assert_eq!(auto_pair("word", 0, 0, '('), None);
        assert_eq!(auto_pair("word", 0, 0, '['), None);
        assert_eq!(auto_pair("word", 0, 0, '"'), None);
        assert_eq!(auto_pair("word", 0, 0, '`'), None);

        // Never auto-pairs inside fenced code or inline code spans, or when escaped.
        assert_eq!(auto_pair("```\n", 4, 4, '('), None);
        assert_eq!(auto_pair("`code `", 6, 6, '('), None);
        assert_eq!(auto_pair("\\", 1, 1, '['), None);

        // Closing delimiter skip-over on balanced pairs.
        assert_eq!(apply_ed("(hi)", auto_pair("(hi)", 3, 3, ')').unwrap()), ("(hi)".into(), 4, 4));
        assert_eq!(apply_ed("[hi]", auto_pair("[hi]", 3, 3, ']').unwrap()), ("[hi]".into(), 4, 4));
        assert_eq!(apply_ed("\"hi\"", auto_pair("\"hi\"", 3, 3, '"').unwrap()), ("\"hi\"".into(), 4, 4));
        assert_eq!(apply_ed("`hi`", auto_pair("`hi`", 3, 3, '`').unwrap()), ("`hi`".into(), 4, 4));

        // Typing triple backticks ``` for a code fence works cleanly!
        let (b1, p1, _) = apply_ed("", auto_pair("", 0, 0, '`').unwrap());
        assert_eq!((b1.as_str(), p1), ("``", 1));
        let (b2, p2, _) = apply_ed(&b1, auto_pair(&b1, p1, p1, '`').unwrap());
        assert_eq!((b2.as_str(), p2), ("``", 2));
        assert_eq!(auto_pair(&b2, p2, p2, '`'), None, "3rd backtick inserts literal ` -> ```");

        // Double `[` gives `[[|]]` and `ac_trigger` still triggers!
        let (w1, wp1, _) = apply_ed("See ", auto_pair("See ", 4, 4, '[').unwrap());
        assert_eq!((w1.as_str(), wp1), ("See []", 5));
        let (w2, wp2, _) = apply_ed(&w1, auto_pair(&w1, wp1, wp1, '[').unwrap());
        assert_eq!((w2.as_str(), wp2), ("See [[]]", 6));
        assert_eq!(
            ac_trigger(&w2, wp2),
            Some(AcTrigger { kind: AcKind::Wiki, start: 4, end: 6, query: "".into() })
        );

        // Backspace between empty pairs deletes both delimiters.
        assert_eq!(apply_ed("()", pair_backspace("()", 1, 1).unwrap()), ("".into(), 0, 0));
        assert_eq!(apply_ed("[]", pair_backspace("[]", 1, 1).unwrap()), ("".into(), 0, 0));
        assert_eq!(apply_ed("\"\"", pair_backspace("\"\"", 1, 1).unwrap()), ("".into(), 0, 0));
        assert_eq!(apply_ed("``", pair_backspace("``", 1, 1).unwrap()), ("".into(), 0, 0));
        assert_eq!(apply_ed("[[]]", pair_backspace("[[]]", 2, 2).unwrap()), ("[]".into(), 1, 1));
        // Escaped opener or triple backtick does NOT delete pair.
        assert_eq!(pair_backspace("\\[]", 2, 2), None);
        assert_eq!(pair_backspace("```", 2, 2), None);
    }

    #[test]
    fn p_md_07_link_at_caret_handles_anchors_refs_relative_notes_and_balanced_parens() {
        let doc = "# Title\n\n## Deep Dive\n\nSee [Jump](#deep-dive), [Rel](sub/Note.md#sec), [Wiki](https://en.wikipedia.org/wiki/Rust_(lang)), [Ref][r1], #deep-dive, #not-a-heading, and https://en.wikipedia.org/wiki/Foo_(bar).\n\n[r1]: https://tarn.app\n";
        assert_eq!(link_at_caret(doc, doc.find("Jump").unwrap()), Some(CaretLink::Anchor("deep-dive".into())));
        assert_eq!(link_at_caret(doc, doc.find("Rel").unwrap()), Some(CaretLink::Url("sub/Note.md#sec".into())));
        assert_eq!(
            link_at_caret(doc, doc.find("Wiki").unwrap()),
            Some(CaretLink::Url("https://en.wikipedia.org/wiki/Rust_(lang)".into()))
        );
        assert_eq!(link_at_caret(doc, doc.find("Ref").unwrap()), Some(CaretLink::Url("https://tarn.app".into())));
        assert_eq!(link_at_caret(doc, doc.find("#deep-dive,").unwrap() + 2), Some(CaretLink::Anchor("deep-dive".into())));
        assert_eq!(link_at_caret(doc, doc.find("#not-a-heading").unwrap() + 2), None, "plain #tag is not treated as an anchor link");
        assert_eq!(
            link_at_caret(doc, doc.find("Foo_(bar)").unwrap()),
            Some(CaretLink::Url("https://en.wikipedia.org/wiki/Foo_(bar)".into()))
        );
    }
}
