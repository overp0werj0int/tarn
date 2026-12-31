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

/// One formatted inline Markdown token whose syntax delimiters can be concealed when the
/// caret is outside `full` (`Mode::Edit` Typora-level inline granularity).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InlineToken {
    /// Full byte range of the construct within the line (inclusive of syntax marks).
    pub full: (usize, usize),
    /// Opening syntax byte range within the line (e.g. `**`, `` ` ``, `[`, `[[`).
    pub open: (usize, usize),
    /// Closing syntax byte range within the line (e.g. `**`, `` ` ``, `](url)`, `]]`).
    pub close: (usize, usize),
    /// True for inline code spans (`` `...` ``) so code-pill corners hug the visible text when concealed.
    pub is_code: bool,
}

/// A line's formatting, in byte offsets within the line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Styled {
    pub spans: Vec<Span>,
    pub strikes: Vec<(usize, usize, Color)>,
    /// Inline code spans `` `...` `` (inclusive of backticks) on this line, in byte offsets.
    pub code_spans: Vec<(usize, usize)>,
    /// `#tag`s on this line (WR-221), `#` included, in byte offsets.
    pub tags: Vec<(usize, usize)>,
    /// Inline formatted tokens with concealable syntax marks (`Mode::Edit`).
    pub inline_tokens: Vec<InlineToken>,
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

/// Formats a table cell's text: the inline rules alone, since no block starts in a cell.
pub fn cell(text: &str, e: f32, ink: &Ink, resolves: &dyn Fn(&str) -> bool) -> Styled {
    let mut out = Styled::default();
    inline(text, 0, text.len(), e, ink, resolves, &mut out);
    out.spans = flatten_spans(out.spans);
    out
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
fn find_backtick_close(b: &[u8], i: usize, to: usize) -> (usize, Option<usize>) {
    let run = |at: usize| b[at..to].iter().take_while(|&&c| c == b'`').count();
    let n = run(i);
    let mut j = i + n;
    while j < to {
        if b[j] == b'`' {
            let m = run(j);
            if m == n {
                return (n, Some(j));
            }
            j += m;
        } else {
            j += 1;
        }
    }
    (n, None)
}

fn mask_escapes_and_code(b: &[u8], to: usize) -> Vec<bool> {
    let mut taken = vec![false; to];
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
        let (n, close) = find_backtick_close(b, i, to);
        match close {
            Some(j) => {
                taken[i..j + n].fill(true);
                i = j + n;
            }
            None => i += n,
        }
    }
    taken
}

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
            out.inline_tokens.push(InlineToken {
                full: (i, i + 2),
                open: (i, i + 1),
                close: (i + 2, i + 2),
                is_code: false,
            });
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
        let (n, close) = find_backtick_close(b, i, to);
        match close {
            Some(j) => {
                let chip = |a, z, c| Span { mono: true, size: Some(code_size(e)), color: Some(c), bg: Some(ink.code_bg), ..sp(a, z) };
                out.spans.push(chip(i, j + n, ink.code));
                out.spans.push(chip(i, i + n, ink.faint));
                out.spans.push(chip(j, j + n, ink.faint));
                out.code_spans.push((i, j + n));
                out.inline_tokens.push(InlineToken {
                    full: (i, j + n),
                    open: (i, i + n),
                    close: (j, j + n),
                    is_code: true,
                });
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
            let open_end = inner.find('|').map_or(i + 2, |pipe| i + 2 + pipe + 1);
            out.inline_tokens.push(InlineToken {
                full: (a, k + 2),
                open: (a, open_end),
                close: (k, k + 2),
                is_code: false,
            });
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
                out.inline_tokens.push(InlineToken {
                    full: (a, p + 1),
                    open: (a, i + 1),
                    close: (c, p + 1),
                    is_code: false,
                });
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
            out.inline_tokens.push(InlineToken {
                full: (i, d + 1),
                open: (i, i + 1),
                close: (c, d + 1),
                is_code: false,
            });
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
            out.inline_tokens.push(InlineToken {
                full: (i, k + 1),
                open: (i, i + 1),
                close: (k, k + 1),
                is_code: false,
            });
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
            out.tags.push((a, z));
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
        out.inline_tokens.push(InlineToken {
            full: (i, j + n),
            open: (i, i + n),
            close: (j, j + n),
            is_code: false,
        });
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
    Styled {
        spans,
        strikes: s.strikes.iter().map(|&(a, b, _)| (a, b, ghost)).collect(),
        code_spans: s.code_spans.clone(),
        tags: s.tags.clone(),
        inline_tokens: s.inline_tokens.clone(),
        hang: s.hang,
    }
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
        let (n, close) = find_backtick_close(b, i, to);
        if n == 2 && col == i + 1 {
            out.code = true;
            return out;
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
    let mut taken = mask_escapes_and_code(b, to);
    let free = |taken: &[bool], a: usize, z: usize| a <= z && z <= to && !taken[a..z].iter().any(|&t| t);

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
        let mut taken = mask_escapes_and_code(b, to);
        let free = |taken: &[bool], a: usize, z: usize| a <= z && z <= to && !taken[a..z].iter().any(|&t| t);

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
            let mut taken = mask_escapes_and_code(b, to);
            let free = |taken: &[bool], a: usize, z: usize| a <= z && z <= to && !taken[a..z].iter().any(|&t| t);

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

/// Returns the Markdown continuation-line indentation under a task or list item line
/// (`"- [ ] Foo"` -> `"  "`, `"  - [ ] Sub"` -> `"    "`, `"1. Foo"` -> `"   "`).
pub fn task_body_indent(line: &str) -> Option<String> {
    let l = md::list_line(line)?;
    Some(" ".repeat(l.indent + step(&l)))
}

/// Shift+Enter under a task/list item or its indented body line: inserts a newline aligned to the
/// task's body indent column instead of dropping to column 0 or inserting a new `- [ ] ` marker.
pub fn shift_enter(text: &str, a: usize, b: usize) -> Option<Edit> {
    let (start, end) = (a.min(b), a.max(b));
    let (ls, le) = line_at(text, start);
    let ln = &text[ls..le];
    let col = start - ls;
    if let Some(l) = md::list_line(ln) {
        let p = l.task.as_ref().map_or(l.after, |t| t.end);
        if col < p {
            return None;
        }
        let indent = " ".repeat(l.indent + step(&l));
        let insert = format!("\n{indent}");
        return Some(Edit { start, end, sel: caret(start + insert.len()), insert });
    }
    let ws_len = ln.bytes().take_while(|&c| c == b' ' || c == b'\t').count();
    if ws_len > 0 && col >= ws_len {
        let insert = format!("\n{}", &ln[..ws_len]);
        return Some(Edit { start, end, sel: caret(start + insert.len()), insert });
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

use crate::blocks::Align as ColAlign;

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

/// Enter after `text`, a line with nothing but a table's header row: the table, with an empty row
/// that has the caret.
pub fn table_start(text: &str) -> Option<Edit> {
    let ln = text.trim();
    let pipes = table_pipes(ln);
    let framed = pipes.first() == Some(&0) && pipes.last() == Some(&(ln.len() - 1));
    if ln.contains('\n') || !framed || pipes.len() < 3 || ln.bytes().all(|b| b" \t|:-".contains(&b)) {
        return None;
    }
    let mut table = TableText::parse(&format!("{ln}\n|{}", "---|".repeat(pipes.len() - 1)))?;
    table.insert_row(1);
    let (insert, at) = table.write((1, 0));
    Some(Edit { start: 0, end: text.len(), insert, sel: (at.start, at.start) })
}

/// Byte offsets of the `|` characters of `ln` that part its cells. GFM parts cells before it reads
/// code spans, so only a backslash keeps a pipe in its cell.
fn table_pipes(ln: &str) -> Vec<usize> {
    let b = ln.as_bytes();
    let mut pipes = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            b'|' => pipes.push(i),
            _ => {}
        }
        i += 1;
    }
    pipes
}

/// `text` as it is written in a table's cell: a pipe escaped, a line break as `<br>`.
pub fn escape_cell(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                out.push(ch);
                match chars.next() {
                    Some('\n') => out.push_str("<br>"),
                    Some(next) => out.push(next),
                    None => {}
                }
            }
            '|' => out.push_str("\\|"),
            '\r' => {}
            '\n' => out.push_str("<br>"),
            _ => out.push(ch),
        }
    }
    out
}

/// Splits a GFM table row into `(leading_indent_bytes, trimmed_cells, cell_ranges)` where each
/// range is the raw byte span of that cell inside `ln`.
fn parse_table_row(ln: &str) -> (usize, Vec<String>, Vec<(usize, usize)>) {
    let lead = ln.bytes().take_while(|&c| c == b' ' || c == b'\t').count();
    let trim_end = ln.trim_end().len();
    let pipes = table_pipes(ln);
    if pipes.is_empty() {
        return (lead, vec![ln.trim().to_string()], vec![(lead, trim_end.max(lead))]);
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

/// The cells of a pasted `text` of several: tab-separated rows, as a spreadsheet copies them, or a
/// Markdown table's. None for the text of one cell.
pub fn table_grid(text: &str) -> Option<Vec<Vec<String>>> {
    let text = text.trim_end_matches(['\n', '\r']);
    if !text.contains(['\t', '\n']) {
        return None;
    }
    let row = |ln: &str| match ln.trim_start().starts_with('|') {
        true => parse_table_row(ln).1,
        false => ln.split('\t').map(|c| escape_cell(c.trim())).collect(),
    };
    Some(text.lines().filter(|ln| !table_rule(ln)).map(row).collect())
}

/// A GFM table's cells as text. Row 0 is the header and the body's rows count from 1; the rule
/// between them is written from `aligns`.
#[derive(Clone, Debug, PartialEq)]
pub struct TableText {
    indent: String,
    rows: Vec<Vec<String>>,
    aligns: Vec<ColAlign>,
}

impl TableText {
    /// Reads `text`, a table's lines from its header to its last row.
    pub fn parse(text: &str) -> Option<TableText> {
        let text = text.strip_suffix('\n').unwrap_or(text);
        let mut lines = text.split('\n');
        let head = lines.next()?;
        let rule = lines.next().filter(|ln| table_rule(ln))?;
        let (lead, header, _) = parse_table_row(head);
        let mut aligns = parse_separator_aligns(rule);
        if aligns.is_empty() {
            return None;
        }
        let mut rows = vec![header];
        rows.extend(lines.map(|ln| parse_table_row(ln).1));
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0).max(aligns.len());
        aligns.resize(cols, ColAlign::None);
        for row in &mut rows {
            row.resize(cols, String::new());
        }
        Some(TableText { indent: head[..lead].to_string(), rows, aligns })
    }

    pub fn rows(&self) -> usize {
        self.rows.len()
    }

    pub fn cols(&self) -> usize {
        self.aligns.len()
    }

    pub fn cell(&self, row: usize, col: usize) -> &str {
        self.rows.get(row).and_then(|r| r.get(col)).map_or("", String::as_str)
    }

    /// Sets a cell to `text`, which `escape_cell` has been over.
    pub fn set(&mut self, row: usize, col: usize, text: &str) {
        if let Some(c) = self.rows.get_mut(row).and_then(|r| r.get_mut(col)) {
            *c = text.to_string();
        }
    }

    pub fn row_is_empty(&self, row: usize) -> bool {
        self.rows.get(row).is_some_and(|r| r.iter().all(|c| c.trim().is_empty()))
    }

    pub fn align(&self, col: usize) -> ColAlign {
        self.aligns.get(col).copied().unwrap_or(ColAlign::None)
    }

    pub fn set_align(&mut self, col: usize, to: ColAlign) {
        if let Some(a) = self.aligns.get_mut(col) {
            *a = to;
        }
    }

    /// A new empty row that becomes row `at`. The header stays the first.
    pub fn insert_row(&mut self, at: usize) {
        let at = at.clamp(1, self.rows.len());
        self.rows.insert(at, vec![String::new(); self.cols()]);
    }

    pub fn remove_row(&mut self, row: usize) {
        if (1..self.rows.len()).contains(&row) {
            self.rows.remove(row);
        }
    }

    /// Swaps two rows of the body. Whether it did.
    pub fn swap_rows(&mut self, a: usize, b: usize) -> bool {
        let body = 1..self.rows.len();
        let both = body.contains(&a) && body.contains(&b);
        if both {
            self.rows.swap(a, b);
        }
        both
    }

    pub fn insert_col(&mut self, at: usize) {
        let at = at.min(self.cols());
        self.aligns.insert(at, ColAlign::None);
        for row in &mut self.rows {
            row.insert(at, String::new());
        }
    }

    pub fn remove_col(&mut self, col: usize) {
        if col < self.cols() {
            self.aligns.remove(col);
            for row in &mut self.rows {
                row.remove(col);
            }
        }
    }

    /// Swaps two columns, their alignment with them. Whether it did.
    pub fn swap_cols(&mut self, a: usize, b: usize) -> bool {
        let both = a.max(b) < self.cols();
        if both {
            self.aligns.swap(a, b);
            for row in &mut self.rows {
                row.swap(a, b);
            }
        }
        both
    }

    /// The cell Tab goes to from `(row, col)`, or Shift+Tab when `back`. Past the last one a new row
    /// starts, and the first stays where it is.
    pub fn next_cell(&mut self, (row, col): (usize, usize), back: bool) -> (usize, usize) {
        let last = self.cols() - 1;
        match (back, row, col) {
            (true, 0, 0) => (0, 0),
            (true, _, 0) => (row - 1, last),
            (true, ..) => (row, col - 1),
            (false, ..) if col < last => (row, col + 1),
            (false, ..) => {
                if row + 1 == self.rows() {
                    self.insert_row(row + 1);
                }
                (row + 1, 0)
            }
        }
    }

    /// The table's lines with the pipes lined up, and where the text of `cell` is in them.
    pub fn write(&self, cell: (usize, usize)) -> (String, std::ops::Range<usize>) {
        let mut widths: Vec<usize> = self.aligns.iter().map(|a| a.min_width()).collect();
        for row in &self.rows {
            for (w, cell) in widths.iter_mut().zip(row) {
                *w = (*w).max(cell.chars().count());
            }
        }
        let mut out = String::new();
        let mut at = 0..0;
        for (r, row) in self.rows.iter().enumerate() {
            if r > 0 {
                out.push('\n');
            }
            out.push_str(&self.indent);
            out.push('|');
            for (c, (text, &w)) in row.iter().zip(&widths).enumerate() {
                out.push(' ');
                if (r, c) == cell {
                    at = out.len()..out.len() + text.len();
                }
                out.push_str(text);
                out.extend(std::iter::repeat_n(' ', w - text.chars().count()));
                out.push_str(" |");
            }
            if r == 0 {
                out.push('\n');
                out.push_str(&self.indent);
                out.push('|');
                for (a, &w) in self.aligns.iter().zip(&widths) {
                    out.push(' ');
                    out.push_str(&a.format_sep(w));
                    out.push_str(" |");
                }
            }
        }
        (out, at)
    }
}

/// The cell of a table's lines `text` at byte `pos`, and where its text is in them. The rule
/// counts as the header's last cell, so what comes next is the body.
pub fn table_cell_at(text: &str, pos: usize) -> ((usize, usize), std::ops::Range<usize>) {
    let pos = pos.min(text.len());
    let line = text[..pos].matches('\n').count();
    let row = line.saturating_sub(1);
    let pos = if line == 1 { usize::MAX } else { pos - text[..pos].rfind('\n').map_or(0, |i| i + 1) };
    let ln = table_row_line(text, row);
    let (_, _, bounds) = parse_table_row(ln);
    let col = bounds.iter().position(|b| pos <= b.1).unwrap_or(bounds.len().saturating_sub(1));
    ((row, col), table_cell_range(text, (row, col)).unwrap_or(0..0))
}

/// Where the text of a cell is in a table's lines `text`; None where its row is too short for it.
pub fn table_cell_range(text: &str, (row, col): (usize, usize)) -> Option<std::ops::Range<usize>> {
    let ln = table_row_line(text, row);
    let start = ln.as_ptr() as usize - text.as_ptr() as usize;
    let &(a, z) = parse_table_row(ln).2.get(col)?;
    let cell = &ln[a..z];
    let lead = if cell.trim().is_empty() { cell.len().min(1) } else { cell.len() - cell.trim_start().len() };
    Some(start + a + lead..start + a + lead + cell.trim().len())
}

fn table_row_line(text: &str, row: usize) -> &str {
    text.split('\n').nth(if row == 0 { 0 } else { row + 1 }).unwrap_or("")
}

/// A table in a note's text and the cell the caret is in.
struct TableBlock {
    start: usize,
    end: usize,
    table: TableText,
    row: usize,
    col: usize,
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

    let (start, end) = (block[0].0, block[block.len() - 1].1);
    let table = TableText::parse(&text[start..end])?;
    let ((row, col), _) = table_cell_at(&text[start..end], pos - start);
    Some(TableBlock { start, end, table, row, col })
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
    let cell = tbl.table.next_cell((tbl.row, tbl.col), backwards);
    Some(tbl.edit(cell))
}

/// `Enter` inside a GFM table: inserts a properly aligned empty row below the current row, or
/// exits the table cleanly when pressing `Enter` on an already-empty last body row.
pub fn table_enter(text: &str, a: usize, b: usize) -> Option<Edit> {
    if a != b {
        return None;
    }
    let mut tbl = find_table_at(text, a)?;
    if tbl.row > 0 && tbl.row + 1 == tbl.table.rows() && tbl.table.row_is_empty(tbl.row) {
        tbl.table.remove_row(tbl.row);
        let (mut formatted, _) = tbl.table.write((0, 0));
        formatted.push('\n');
        let at = tbl.start + formatted.len();
        return Some(Edit { start: tbl.start, end: tbl.end, insert: formatted, sel: caret(at) });
    }
    tbl.table.insert_row(tbl.row + 1);
    Some(tbl.edit((tbl.row + 1, 0)))
}

impl TableBlock {
    /// Writes the table back with the text of `cell` selected.
    fn edit(&self, cell: (usize, usize)) -> Edit {
        let (insert, at) = self.table.write(cell);
        Edit { start: self.start, end: self.end, insert, sel: (self.start + at.start, self.start + at.end) }
    }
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
        '`' if next_ch == Some('`') && quote_count_even(ln, b'`', &in_code) => {
            return Some(Edit { start: pos, end: pos, insert: String::new(), sel: caret(pos + 1) });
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
