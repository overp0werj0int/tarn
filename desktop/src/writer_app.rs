//! The writer on `App` (`docs/reader-writer/behavior/writer.md`): the source's formatting
//! spans, cached per line; the editing keys; paragraph focus, typewriter scrolling and the
//! font cycle; and find in the source.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::ops::Range;
use std::rc::Rc;

use rune::{Color, LineLayout, Span, TextEdit, TextStyle, Tx};

use crate::app::{App, Mode, TextKey};
use crate::layer::MenuOf;
use crate::format::Edit;
use crate::md;
use crate::writer::{self, Count, Ink, State, Styled};

/// A transparent highlight over the caret's character: typewriter scrolling centres it.
pub const CARET: &str = "caret-at";
/// A transparent highlight over a line placed at the top of the view (WR-102, WR-112).
pub const LINE_AT: &str = "line-at";
/// The source fonts Ctrl+Shift+M steps through (WR-125).
const FONT_CYCLE: [&str; 3] = ["quattro", "duospace", "ia-mono"];

/// Fast non-cryptographic hasher for internal per-line span cache lookups (`LIVEPACE`).
#[derive(Default)]
struct FxHasher(u64);

impl Hasher for FxHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        const K: u64 = 0x517c_c1b7_2722_0a95;
        let mut h = self.0;
        let (chunks, remainder) = bytes.as_chunks::<8>();
        for c in chunks {
            h = (h.rotate_left(5) ^ u64::from_le_bytes(*c)).wrapping_mul(K);
        }
        for &b in remainder {
            h = (h.rotate_left(5) ^ u64::from(b)).wrapping_mul(K);
        }
        self.0 = h;
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.write_u64(i as u64);
    }
}

type FxMap<K, V> = HashMap<K, V, BuildHasherDefault<FxHasher>>;
type Key = (u64, usize, State, bool, bool);

#[derive(Default)]
struct Cache {
    /// What the cached lines were styled with: the size and colours, and the note index.
    with: Option<(u32, [u32; 40], u64)>,
    lines: FxMap<Key, Rc<(Styled, State)>>,
}

/// Whole-note assembled spans, strikes, hangs, paragraph styles, and per-line indices reused
/// across unchanged frames and patched incrementally on single-line edits (`LIVEPACE`, `COLDPACE`).
struct Assembled {
    text_key: TextKey,
    e: f32,
    ink: Ink,
    with: (u32, [u32; 40], u64),
    focus: Option<(usize, usize)>,
    line_starts: Vec<usize>,
    span_starts: Vec<usize>,
    strike_starts: Vec<usize>,
    line_states: Vec<State>,
    has_comment: bool,
    spans: Vec<Span>,
    strikes: Vec<(usize, usize, Option<Color>)>,
    hangs: Vec<(usize, usize)>,
    para_gutter: u32,
    ed_style: TextStyle,
    line_layouts: Vec<LineLayout>,
}

struct CachedHeadings {
    text_key: TextKey,
    ver: u64,
    heads: Rc<Vec<md::Heading>>,
    h1: Rc<Vec<md::Heading>>,
}

struct CachedBacklinks {
    vault_id: u64,
    active: String,
    other_writes: u64,
    ver: u64,
    links: Rc<Vec<md::BacklinkInfo>>,
}

#[derive(Default)]
pub struct WriterState {
    /// The caret the last frame saw, so typewriter scrolling follows moves (WR-88).
    caret: Option<(String, usize)>,
    /// Keyboard or edit moved the caret since the last poll; mouse clicks and drag selections
    /// leave this false so typewriter scrolling does not pull text out from under the pointer.
    pub follow: bool,
    /// Centre the caret line on the next frame (a forced move).
    pub center: bool,
    /// A source line to hold at the top of the view, and since when.
    pub top_line: Option<(usize, f64)>,
    /// Leaving source mode: the editor's scroll offset, and the preview block placed at the top.
    back: Option<(f32, usize)>,
    /// Display mode active immediately before entering `Mode::Source` for each note, so pressing
    /// `Esc` returns to that prior view (and its layout) instead of unconditionally jumping to
    /// Preview.
    pub source_return_mode: HashMap<String, Mode>,
    cache: RefCell<Cache>,
    assembled: RefCell<Option<Assembled>>,
    count: RefCell<Option<(TextKey, Count)>>,
    lines_count: RefCell<Option<(TextKey, usize)>>,
    headings: RefCell<Option<CachedHeadings>>,
    backlinks: RefCell<Option<CachedBacklinks>>,
    /// The inline autocomplete popover (`[[` / `#` / URL), from the edit that opened it.
    ac: Option<AcSession>,
    /// What the last key in the editor makes of the edit it causes, for [`App::ac_after_edit`].
    ac_key: Option<AcEdit>,
}

impl WriterState {
    /// Swaps the autocomplete session with `other`'s.
    pub(crate) fn share_ac(&mut self, other: &mut WriterState) {
        std::mem::swap(&mut self.ac, &mut other.ac);
        std::mem::swap(&mut self.ac_key, &mut other.ac_key);
    }
}

/// One trigger the popover has shown for (WR-228). Text and caret alone cannot say whether to show
/// it: a caret that only passes an old link must keep its arrows, Enter and Tab.
#[derive(Clone, Debug, PartialEq, Eq)]
struct AcSession {
    target: writer::AcTarget,
    rel: String,
    /// Where the trigger starts in the editor's text.
    start: usize,
    list: AcList,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum AcList {
    /// Showing, for as long as the caret stays where typing left it, at `caret`.
    Open {
        caret: usize,
        idx: usize,
        /// The keyboard has moved in the list, so Enter means its row.
        moved: bool,
    },
    /// Closed with Esc, or by taking a suggestion, until an edit leaves this trigger.
    Shut,
}

/// How an edit bears on the popover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AcEdit {
    /// Typed text opens it.
    Type,
    /// Backspace and Delete keep an open one following the caret, and open none.
    Erase,
    /// Undo, cut, paste, a new line and commands close it.
    Other,
}

/// What the popover shows.
pub struct AcView {
    pub trig: writer::AcTrigger,
    pub items: Vec<AcItem>,
    pub idx: usize,
    pub total: usize,
    /// Enter takes the row at `idx`. Tab always does.
    pub enter: bool,
}

pub use crate::writer::AcItem;

#[inline]
fn hash_line(ln: &str) -> u64 {
    let mut h = FxHasher::default();
    h.write(ln.as_bytes());
    h.finish()
}

fn ink_bits(i: &Ink) -> [u32; 40] {
    let mut out = [0u32; 40];
    let cs = [i.text, i.strong, i.dim, i.faint, i.ghost, i.mark, i.link, i.code, i.code_bg, i.wash];
    for (k, c) in cs.iter().enumerate() {
        for (j, v) in [c.r, c.g, c.b, c.a].iter().enumerate() {
            out[k * 4 + j] = v.to_bits();
        }
    }
    out
}

/// Spans, strike lines and each line's hanging mark (`Styled::hang`) for a whole text.
pub type Spans = (Vec<Span>, Vec<(usize, usize, Option<Color>)>, Vec<(usize, usize)>);
/// Spans, strike lines and laid-out paragraph styles for a whole source note.
pub type SourceSpans = (Vec<Span>, Vec<(usize, usize, Option<Color>)>, Vec<LineLayout>);

/// Full indexed assembly: spans, strikes, hangs, plus per-line byte/span/strike starts and end
/// states for O(1)-line incremental patching on typing (`COLDPACE`).
struct IndexedSpans {
    spans: Vec<Span>,
    strikes: Vec<(usize, usize, Option<Color>)>,
    hangs: Vec<(usize, usize)>,
    line_starts: Vec<usize>,
    span_starts: Vec<usize>,
    strike_starts: Vec<usize>,
    line_states: Vec<State>,
    has_comment: bool,
}

fn spans_by_indexed(text: &str, cap: (usize, usize, usize), mut style: impl FnMut(usize, &str, State) -> Rc<(Styled, State)>) -> IndexedSpans {
    let mut spans = Vec::with_capacity(cap.0);
    let mut strikes = Vec::with_capacity(cap.1);
    let mut hangs = Vec::with_capacity(cap.2);
    let mut line_starts = Vec::with_capacity(cap.2);
    let mut span_starts = Vec::with_capacity(cap.2 + 1);
    let mut strike_starts = Vec::with_capacity(cap.2 + 1);
    let mut line_states = Vec::with_capacity(cap.2);
    let mut has_comment = false;
    let mut st = State::default();
    let mut at = 0;
    for (i, ln) in text.split('\n').enumerate() {
        line_starts.push(at);
        span_starts.push(spans.len());
        strike_starts.push(strikes.len());
        let styled = style(i, ln, st);
        st = styled.1;
        has_comment |= st.block == writer::Block::Comment;
        line_states.push(st);
        for s in &styled.0.spans {
            spans.push(Span { start: s.start + at as u32, end: s.end + at as u32, ..s.clone() });
        }
        strikes.extend(styled.0.strikes.iter().map(|&(a, b, c)| (a + at, b + at, Some(c))));
        hangs.push(styled.0.hang);
        at += ln.len() + 1;
    }
    span_starts.push(spans.len());
    strike_starts.push(strikes.len());
    IndexedSpans { spans, strikes, hangs, line_starts, span_starts, strike_starts, line_states, has_comment }
}

/// Byte length of the longest common prefix of `a` and `b`.
fn common_prefix_len(a: &[u8], b: &[u8]) -> usize {
    let n = a.len().min(b.len());
    let mut i = 0;
    while i + 8 <= n && a[i..i + 8] == b[i..i + 8] {
        i += 8;
    }
    while i < n && a[i] == b[i] {
        i += 1;
    }
    i
}

/// Byte length of the longest common suffix of `a[pref..]` and `b[pref..]`.
fn common_suffix_len(a: &[u8], b: &[u8], pref: usize) -> usize {
    let max = a.len().min(b.len()) - pref;
    let mut i = 0;
    while i + 8 <= max && a[a.len() - i - 8..a.len() - i] == b[b.len() - i - 8..b.len() - i] {
        i += 8;
    }
    while i < max && a[a.len() - i - 1] == b[b.len() - i - 1] {
        i += 1;
    }
    i
}

fn line_affects_headings(ln: &str) -> bool {
    let t = ln.trim_start();
    t.starts_with('#') || t.starts_with("```")
}

/// Styles `text` line by line, carrying the block state from each line to the next, and
/// places each line's spans at its offset.
fn spans_by(text: &str, cap: (usize, usize, usize), style: impl FnMut(usize, &str, State) -> Rc<(Styled, State)>) -> Spans {
    let idx = spans_by_indexed(text, cap, style);
    (idx.spans, idx.strikes, idx.hangs)
}

impl App {
    /// Whether the edit menu's field has text selected, for Cut and Copy.
    pub fn edit_menu_selected(&self) -> bool {
        let Some(menu) = self.menu() else { return false };
        let MenuOf::Edit(field) = &menu.of else { return false };
        let base = crate::focus::strip_view_prefix(field);
        let edit = if base == crate::sheet::EDITOR {
            self.sheet_field_ref()
        } else if base == crate::map_app::FIELD {
            match &menu.view_scope {
                crate::note_view::ViewScope::Primary => self.map.inline.as_ref().map(|e| &e.edit),
                crate::note_view::ViewScope::Mounted { id, .. } => self.view_slots.get(id).and_then(|sl| sl.map.inline.as_ref()).map(|e| &e.edit),
            }
        } else {
            match &menu.view_scope {
                crate::note_view::ViewScope::Primary => {
                    if self.mode == Mode::Edit {
                        self.wysiwym_active_edit()
                    } else {
                        self.active.as_ref().and_then(|a| self.edits.get(a))
                    }
                }
                crate::note_view::ViewScope::Mounted { id, note, mode, .. } => {
                    if *mode == Mode::Edit {
                        self.view_slots.get(id).and_then(|sl| sl.wysiwym.active.as_ref()).map(|a| &a.edit)
                    } else {
                        self.edits.get(note)
                    }
                }
            }
        };
        edit.is_some_and(|e| e.anchor != e.focus)
    }
}

impl App {
    /// Follows a `[[wiki]]` link, Markdown link, bare URL, or `#anchor` under the editor's caret.
    pub fn follow_link_at_caret(&mut self, tx: &mut Tx) {
        let (text, caret) = if self.mode == Mode::Edit {
            if let Some(e) = self.wysiwym_active_edit() {
                (e.text.clone(), e.focus.min(e.text.len()))
            } else {
                let text = self.active_text().to_string();
                let caret = self.cur_edit().focus.min(text.len());
                (text, caret)
            }
        } else {
            let text = self.active_text().to_string();
            let caret = self.cur_edit().focus.min(text.len());
            (text, caret)
        };
        match crate::writer::link_at_caret(&text, caret) {
            Some(crate::writer::CaretLink::Wiki(t)) => self.open_link(&t, tx),
            Some(crate::writer::CaretLink::Url(u)) => self.follow(&u, tx),
            Some(crate::writer::CaretLink::Anchor(a)) => self.go_anchor(&a, tx),
            None => {}
        }
    }

    /// Ensures `wstate_of(view).assembled` holds the spans, strikes, hangs, and line layouts for
    /// `view`'s note under `(e, ink, focus, gutter, style)`, reusing the previous assembly on unchanged frames.
    fn ensure_assembled_of(&self, view: Option<&crate::note_view::NoteViewSpec>, e: f32, ink: &Ink, focus: Option<(usize, usize)>, gutter: f32, style: TextStyle) {
        let text_key = self.text_key_of(view);
        let with = (e.to_bits(), ink_bits(ink), self.names_gen);
        let gutter_bits = gutter.to_bits();
        let wstate = self.wstate_of(view);
        let mut assembled = wstate.assembled.borrow_mut();
        let text = self.text_of(view);
        if let Some(a) = assembled.as_mut()
            && a.text_key.matches(text_key)
            && a.with == with
            && a.focus == focus
        {
            if a.para_gutter != gutter_bits || a.ed_style != style {
                a.line_layouts = crate::writer::line_layouts(text, &a.hangs, gutter, style, &a.spans);
                a.para_gutter = gutter_bits;
                a.ed_style = style;
            }
            return;
        }
        let cap = assembled.as_ref().map_or((0, 0, 0), |a| (a.spans.len(), a.strikes.len(), a.hangs.len()));
        let mut cache = wstate.cache.borrow_mut();
        if cache.with != Some(with) || cache.lines.len() > 50_000 {
            cache.lines.clear();
            cache.with = Some(with);
        }
        let names = &self.names;
        let resolves = |t: &str| names.resolve(t).is_some();
        let idx = spans_by_indexed(text, cap, |i, ln, st| {
            let faded = focus.is_some_and(|(a, b)| i < a || i > b);
            let key = (hash_line(ln), ln.len(), st, i == 0, faded);
            if let Some(hit) = cache.lines.get(&key) {
                return hit.clone();
            }
            let (s, next) = writer::line(ln, i == 0, st, e, ink, &resolves);
            let s = if faded { writer::fade(&s, ln.len(), ink.ghost) } else { s };
            let v = Rc::new((s, next));
            cache.lines.insert(key, v.clone());
            v
        });
        let line_layouts = crate::writer::line_layouts(text, &idx.hangs, gutter, style, &idx.spans);
        *assembled = Some(Assembled {
            text_key: text_key.to_owned(),
            e,
            ink: *ink,
            with,
            focus,
            line_starts: idx.line_starts,
            span_starts: idx.span_starts,
            strike_starts: idx.strike_starts,
            line_states: idx.line_states,
            has_comment: idx.has_comment,
            spans: idx.spans,
            strikes: idx.strikes,
            hangs: idx.hangs,
            para_gutter: gutter_bits,
            ed_style: style,
            line_layouts,
        });
    }

    /// Incrementally updates `lines_count`, `headings`, and `assembled` on single-line edits
    /// (typing/backspace/delete without newlines) instead of rescanning all lines (`COLDPACE`).
    /// Falls back automatically to full rebuild if newlines change or a block state flips.
    pub(crate) fn on_single_line_edit(&self, old_key: TextKey, new_key: TextKey, old_text: &str, new_text: &str) {
        let (ob, nb) = (old_text.as_bytes(), new_text.as_bytes());
        let pref = common_prefix_len(ob, nb);
        let suff = common_suffix_len(ob, nb, pref);
        let old_hi = ob.len() - suff;
        let new_hi = nb.len() - suff;
        if ob[pref..old_hi].contains(&b'\n') || nb[pref..new_hi].contains(&b'\n') {
            return;
        }
        // Single-line edit: line count is unchanged.
        if let Some((k, _)) = self.wstate.lines_count.borrow_mut().as_mut()
            && *k == old_key
        {
            *k = new_key.clone();
        }
        // Check whether the single edited line can affect ATX headings or fenced blocks.
        let line_start = ob[..pref].iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
        let old_line_end = ob[old_hi..].iter().position(|&b| b == b'\n').map_or(ob.len(), |i| old_hi + i);
        let new_line_end = nb[new_hi..].iter().position(|&b| b == b'\n').map_or(nb.len(), |i| new_hi + i);
        let old_ln = &old_text[line_start..old_line_end];
        let new_ln = &new_text[line_start..new_line_end];
        if !line_affects_headings(old_ln) && !line_affects_headings(new_ln)
            && let Some(c) = self.wstate.headings.borrow_mut().as_mut()
            && c.text_key == old_key
        {
            c.text_key = new_key.clone();
        }
        // Incrementally patch `wstate.assembled` for this one line if block state holds.
        let mut assembled = self.wstate.assembled.borrow_mut();
        let Some(a) = assembled.as_mut() else { return };
        if a.text_key != old_key || a.with.2 != self.names_gen {
            return;
        }
        let line_idx = a.line_starts.partition_point(|&s| s <= pref).saturating_sub(1);
        if line_idx >= a.line_starts.len() || a.line_starts[line_idx] != line_start {
            return;
        }
        let st_before = if line_idx == 0 { State::default() } else { a.line_states[line_idx - 1] };
        let resolves = |t: &str| self.names.resolve(t).is_some();
        let (mut styled, next_st) = writer::line(new_ln, line_idx == 0, st_before, a.e, &a.ink, &resolves);
        if next_st != a.line_states[line_idx] {
            // Fence, front-matter, comment or setext state flipped: let `ensure_assembled` rebuild.
            return;
        }
        // Incrementally patch `wstate.count` in O(line_len) when block state is unchanged and
        // outside front matter or multi-line HTML comments (so typing with Outline open never
        // rescans the full note).
        if !a.has_comment
            && let Some((k, count)) = self.wstate.count.borrow_mut().as_mut()
            && *k == old_key
        {
            let old_front = writer::strip_front_offset(old_text);
            let new_front = writer::strip_front_offset(new_text);
            if old_front == new_front && line_start >= old_front {
                let words_delta = match (st_before.block, next_st.block) {
                    (writer::Block::None, writer::Block::None) => {
                        Some(writer::count_words_line(new_ln) as isize - writer::count_words_line(old_ln) as isize)
                    }
                    (writer::Block::Fence(ca, la), writer::Block::Fence(cb, lb)) if (ca, la) == (cb, lb) => Some(0),
                    _ => None,
                };
                if let Some(dw) = words_delta {
                    let old_chars = old_ln.chars().filter(|c| !c.is_whitespace()).count() as isize;
                    let new_chars = new_ln.chars().filter(|c| !c.is_whitespace()).count() as isize;
                    count.words = (count.words as isize + dw).max(0) as usize;
                    count.chars = (count.chars as isize + (new_chars - old_chars)).max(0) as usize;
                    count.minutes = writer::count_minutes(count.words);
                    *k = new_key.clone();
                }
            }
        }
        if a.focus.is_some_and(|(fa, fb)| line_idx < fa || line_idx > fb) {
            styled = writer::fade(&styled, new_ln.len(), a.ink.ghost);
        }
        let new_ll = (a.hangs[line_idx] != styled.hang || styled.hang.1 > 0)
            .then(|| crate::writer::line_layout(new_ln, styled.hang, f32::from_bits(a.para_gutter), a.ed_style, &styled.spans));
        let delta_bytes = nb.len() as isize - ob.len() as isize;
        let sp_lo = a.span_starts[line_idx];
        let sp_hi = a.span_starts[line_idx + 1];
        let new_spans: Vec<Span> = styled.spans.into_iter().map(|s| Span { start: s.start + line_start as u32, end: s.end + line_start as u32, ..s }).collect();
        let delta_sp = new_spans.len() as isize - (sp_hi - sp_lo) as isize;
        let tail_sp_start = sp_lo + new_spans.len();
        a.spans.splice(sp_lo..sp_hi, new_spans);
        if delta_bytes != 0 {
            for s in &mut a.spans[tail_sp_start..] {
                s.start = (s.start as isize + delta_bytes) as u32;
                s.end = (s.end as isize + delta_bytes) as u32;
            }
        }
        let st_lo = a.strike_starts[line_idx];
        let st_hi = a.strike_starts[line_idx + 1];
        let new_strikes: Vec<(usize, usize, Option<Color>)> = styled.strikes.into_iter().map(|(x, y, c)| (x + line_start, y + line_start, Some(c))).collect();
        let delta_st = new_strikes.len() as isize - (st_hi - st_lo) as isize;
        let tail_st_start = st_lo + new_strikes.len();
        a.strikes.splice(st_lo..st_hi, new_strikes);
        if delta_bytes != 0 {
            for (x, y, _) in &mut a.strikes[tail_st_start..] {
                *x = (*x as isize + delta_bytes) as usize;
                *y = (*y as isize + delta_bytes) as usize;
            }
        }
        if let Some(ll) = new_ll {
            a.hangs[line_idx] = styled.hang;
            a.line_layouts[line_idx] = ll;
        }
        if delta_bytes != 0 {
            for off in &mut a.line_starts[line_idx + 1..] {
                *off = (*off as isize + delta_bytes) as usize;
            }
        }
        if delta_sp != 0 {
            for off in &mut a.span_starts[line_idx + 1..] {
                *off = (*off as isize + delta_sp) as usize;
            }
        }
        if delta_st != 0 {
            for off in &mut a.strike_starts[line_idx + 1..] {
                *off = (*off as isize + delta_st) as usize;
            }
        }
        a.text_key = new_key;
    }

    /// The source's spans, strike lines, and line layouts for `view` (`None` = `Primary`),
    /// cached while the note text and styling inputs are unchanged (`LIVEPACE`).
    pub fn source_spans_and_styles_of(&self, view: Option<&crate::note_view::NoteViewSpec>, e: f32, ink: &Ink, focus: Option<(usize, usize)>, gutter: f32, style: TextStyle) -> SourceSpans {
        self.ensure_assembled_of(view, e, ink, focus, gutter, style);
        let a = self.wstate_of(view).assembled.borrow();
        let a = a.as_ref().expect("just assembled");
        (a.spans.clone(), a.strikes.clone(), a.line_layouts.clone())
    }

    /// The same styling for the edit sheet's few lines, uncached (SHEET-027).
    pub fn sheet_spans(&self, text: &str, e: f32, ink: &Ink) -> Spans {
        let resolves = |t: &str| self.names.resolve(t).is_some();
        spans_by(text, (0, 0, 0), |i, ln, st| Rc::new(writer::line(ln, i == 0, st, e, ink, &resolves)))
    }

    /// The word count of the open note, kept until its text changes (WR-188).
    pub fn word_count(&self) -> Count {
        let key = self.active_text_key();
        if let Some((k, c)) = &*self.wstate.count.borrow()
            && k.matches(key)
        {
            return *c;
        }
        let c = writer::count(self.active_text());
        *self.wstate.count.borrow_mut() = Some((key.to_owned(), c));
        c
    }

    /// Line count of the active note, cached per `TextKey` (`LIVEPACE`).
    pub fn line_count(&self) -> usize {
        if self.active.is_none() {
            return 0;
        }
        let key = self.active_text_key();
        if let Some((k, n)) = &*self.wstate.lines_count.borrow()
            && k.matches(key)
        {
            return *n;
        }
        let n = self.active_text().as_bytes().iter().filter(|&&b| b == b'\n').count() + 1;
        *self.wstate.lines_count.borrow_mut() = Some((key.to_owned(), n));
        n
    }

    /// The active note's headings and H1 sections, plus a version number that only advances when
    /// the heading list actually changes (so typing prose leaves outline memos intact).
    pub fn headings_cached(&self) -> (Rc<Vec<md::Heading>>, Rc<Vec<md::Heading>>, u64) {
        let key = self.active_text_key();
        let mut slot = self.wstate.headings.borrow_mut();
        if let Some(c) = slot.as_ref()
            && c.text_key.matches(key)
        {
            return (c.heads.clone(), c.h1.clone(), c.ver);
        }
        let fresh = md::headings(self.active_text());
        if let Some(c) = slot.as_mut()
            && *c.heads == fresh
        {
            c.text_key = key.to_owned();
            return (c.heads.clone(), c.h1.clone(), c.ver);
        }
        let ver = slot.as_ref().map_or(1, |c| c.ver.wrapping_add(1).max(1));
        let h1: Vec<md::Heading> = fresh.iter().filter(|h| h.level == 1).cloned().collect();
        let heads = Rc::new(fresh);
        let h1 = Rc::new(h1);
        *slot = Some(CachedHeadings { text_key: key.to_owned(), ver, heads: heads.clone(), h1: h1.clone() });
        (heads, h1, ver)
    }

    /// Sorted backlinks to the active note (with link counts and 1-line context snippets),
    /// cached while no *other* note in the vault changes (`LIVEPACE`).
    pub fn backlinks_cached(&self) -> (Rc<Vec<md::BacklinkInfo>>, u64) {
        let Some(active) = self.active.as_deref() else {
            return (Rc::new(Vec::new()), 0);
        };
        let (vault_id, other_writes) = self.vault.as_ref().map_or((0, 0), |v| (v.id(), v.other_writes(active)));
        let mut slot = self.wstate.backlinks.borrow_mut();
        if let Some(c) = slot.as_ref()
            && c.vault_id == vault_id
            && c.other_writes == other_writes
            && c.active == active
        {
            return (c.links.clone(), c.ver);
        }
        let mut back = md::backlink_infos(self.files(), active);
        if let Some(vault) = &self.vault {
            back.sort_by_key(|b| (vault.born.get(&b.path).copied().unwrap_or(u128::MAX), b.path.clone()));
        }
        let ver = slot.as_ref().map_or(1, |c| c.ver.wrapping_add(1).max(1));
        let links = Rc::new(back);
        *slot = Some(CachedBacklinks { vault_id, active: active.to_owned(), other_writes, ver, links: links.clone() });
        (links, ver)
    }

    /// True when an edit sheet (or Board card/column mini window in Edit mode) is open for editing.
    pub(crate) fn sheet_editing(&self) -> bool {
        self.sheet().is_some_and(|sh| sh.card.is_none_or(|c| c.editing))
    }

    /// The writer's editing keys act: in the edit sheet, or on an open note in Source or Edit mode.
    pub(crate) fn writing(&self) -> bool {
        self.sheet_editing()
            || (matches!(self.mode, Mode::Source | Mode::Edit) && self.has_active_note() && !self.active_locked())
    }

    /// The editor the editing keys change: the edit sheet's while it is open (SHEET-035), the
    /// active WYSIWYM block in `Mode::Edit`, else the open note's Source editor.
    pub(crate) fn target_edit(&mut self) -> &mut TextEdit {
        if self.sheet_editing() {
            return self.sheet_field();
        }
        if self.mode == Mode::Edit {
            return self.wysiwym_cur_edit();
        }
        self.cur_edit()
    }

    /// The target editor's text changed: the note saves soon, and the sheet keeps its text
    /// until it saves.
    pub(crate) fn target_changed(&mut self, tx: &mut Tx) {
        if self.sheet_editing() {
            self.sheet_field_changed(tx);
            tx.focus(crate::sheet::EDITOR, false);
        } else if self.mode == Mode::Edit {
            self.wysiwym_sync_from_edit(tx);
            self.focus_editor(tx);
        } else {
            self.after_edit();
            self.focus_editor(tx);
        }
    }

    /// One edit as one undo step (WR-63). Pure selection/caret moves (no text change, such as
    /// skipping over an auto-paired closer or tabbing across an already-aligned GFM table) update
    /// selection directly without pushing an empty undo step or marking the note dirty.
    pub fn apply_edit(&mut self, ed: Edit, tx: &mut Tx) {
        let unchanged = {
            let e = self.target_edit();
            (ed.start == ed.end && ed.insert.is_empty())
                || e.text.get(ed.start..ed.end).is_some_and(|slice| slice == ed.insert)
        };
        if unchanged {
            self.target_edit().set_selection(ed.sel.0, ed.sel.1);
            if self.sheet_editing() {
                tx.focus(crate::sheet::EDITOR, false);
            } else {
                self.focus_editor(tx);
            }
            self.ac_after_edit(false);
            return;
        }
        let e = self.target_edit();
        e.undo_group(|e| {
            e.set_selection(ed.start, ed.end);
            e.insert(&ed.insert);
            e.set_selection(ed.sel.0, ed.sel.1);
        });
        self.target_changed(tx);
        self.ac_after_edit(false);
    }

    fn sel(&mut self) -> (String, usize, usize) {
        let e = self.target_edit();
        (e.text.clone(), e.anchor, e.focus)
    }

    /// True when the active editing surface's caret lies inside a GFM table.
    pub fn target_in_table(&self) -> bool {
        let edit = if self.sheet_editing() {
            self.sheet_field_ref()
        } else if self.mode == Mode::Edit && self.has_active_note() && !self.active_locked() {
            self.wysiwym_active_edit()
        } else if self.mode == Mode::Source && self.has_active_note() && !self.active_locked() {
            self.active.as_deref().and_then(|a| self.edits.get(a))
        } else {
            None
        };
        edit.is_some_and(|e| writer::in_table(&e.text, e.anchor.min(e.focus)))
    }

    /// Inserts a clean 3×2 GFM table template at the caret and places the caret in the first
    /// header cell (P-MD-07).
    pub fn insert_table(&mut self, tx: &mut Tx) {
        self.format(crate::format::Fmt::Table, tx);
    }

    /// Handles auto-pairing, closing-delimiter skip-over, wrap-selection, and pair-backspace in
    /// the Source editor and Edit Sheet (P-MD-07).
    pub fn writer_auto_pair_key(&mut self, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
        if !self.writing() {
            return false;
        }
        let m = ev.mods;
        if matches!(ev.key, rune::Key::Backspace) && m == rune::Mods::default() {
            let (text, a, b) = self.sel();
            if let Some(ed) = writer::pair_backspace(&text, a, b) {
                self.apply_edit(ed, tx);
                return true;
            }
            return false;
        }
        if let rune::Key::Text(t) = &ev.key
            && !m.cmd
            && !m.logo
            && m.ctrl == m.alt
            && t.chars().count() == 1
        {
            let ch = t.chars().next().unwrap();
            let (text, a, b) = self.sel();
            if let Some(ed) = writer::auto_pair(&text, a, b, ch) {
                self.apply_edit(ed, tx);
                return true;
            }
        }
        false
    }

    /// Enter (WR-39 to WR-44, P-MD-07): continue/exit a GFM table row, continue a list or quote,
    /// else a plain newline.
    pub fn writer_enter(&mut self, tx: &mut Tx) {
        if !self.writing() {
            return;
        }
        let (text, a, b) = self.sel();
        if let Some(ed) = writer::table_enter(&text, a.min(b), a.max(b)) {
            self.apply_edit(ed, tx);
            return;
        }
        let cont = self.settings().continue_lists;
        match writer::enter(&text, a.min(b), a.max(b)).filter(|_| cont) {
            Some(ed) => self.apply_edit(ed, tx),
            None => {
                self.target_edit().insert("\n");
                self.target_changed(tx);
            }
        }
    }

    /// Shift+Enter: insert a newline aligned under the current task/list item or indented body line.
    pub fn writer_shift_enter(&mut self, tx: &mut Tx) {
        if !self.writing() {
            return;
        }
        let (text, a, b) = self.sel();
        match writer::shift_enter(&text, a, b) {
            Some(ed) => self.apply_edit(ed, tx),
            None => {
                self.target_edit().insert("\n");
                self.target_changed(tx);
            }
        }
    }

    /// Tab and Shift+Tab (WR-47 to WR-50).
    pub fn writer_tab(&mut self, out: bool, tx: &mut Tx) {
        if !self.writing() {
            return;
        }
        let (text, a, b) = self.sel();
        let ed = if out { writer::shift_tab(&text, a, b) } else { writer::tab(&text, a, b) };
        if let Some(ed) = ed {
            self.apply_edit(ed, tx);
        }
    }

    /// Ctrl+Alt+1 to Ctrl+Alt+6, Ctrl+Alt+0 (WR-59, WR-60).
    pub fn writer_heading(&mut self, level: usize, tx: &mut Tx) {
        if !self.writing() {
            return;
        }
        let (text, _, focus) = self.sel();
        self.apply_edit(writer::heading(&text, focus, level), tx);
    }

    /// Ctrl+Shift+Enter: toggle task checkbox `[ ]` / `[x]` on the current line or selection.
    pub fn writer_toggle_checkbox(&mut self, tx: &mut Tx) {
        if !self.writing() {
            return;
        }
        let (text, a, b) = self.sel();
        if let Some(ed) = writer::toggle_checkbox(&text, a, b) {
            self.apply_edit(ed, tx);
        }
    }

    /// Alt+Up / Alt+Down: move the current line or selected lines up or down one line.
    pub fn writer_move_lines(&mut self, down: bool, tx: &mut Tx) {
        if !self.writing() {
            return;
        }
        let (text, a, b) = self.sel();
        if let Some(ed) = writer::move_lines(&text, a, b, down) {
            self.apply_edit(ed, tx);
        }
    }

    /// Ctrl+Shift+D (WR-79, WR-80).
    pub fn toggle_paragraph_focus(&mut self, tx: &mut Tx) {
        let on = !self.settings().paragraph_focus;
        self.settings_mut().paragraph_focus = on;
        if !self.quiet_typing_enabled() {
            self.wake_quiet_typing(false);
        }
        self.toast(if on { "Focus on" } else { "Focus off" }, tx);
    }

    /// F9 (WR-85).
    pub fn toggle_typewriter(&mut self, tx: &mut Tx) {
        let on = !self.settings().typewriter_scroll;
        self.settings_mut().typewriter_scroll = on;
        self.wstate.center = on;
        self.toast(if on { "Typewriter on" } else { "Typewriter off" }, tx);
    }

    /// Ctrl+Shift+M (WR-125): Quattro S, Duospace, Mono S, then Quattro S again.
    pub fn next_font(&mut self, tx: &mut Tx) {
        let cur = self.settings().font.clone();
        let next = FONT_CYCLE.iter().position(|f| *f == cur).map_or(FONT_CYCLE[0], |i| FONT_CYCLE[(i + 1) % FONT_CYCLE.len()]);
        self.settings_mut().font = next.to_string();
        let label = crate::theme::editor_font(next).label;
        self.toast(label, tx);
    }

    /// Ctrl+S (WR-64).
    pub fn save_now(&mut self, tx: &mut Tx) {
        if self.is_canvas_tab() && self.canvas.parse_error.is_some() {
            self.toast("Cannot save unreadable canvas", tx);
            return;
        }
        self.flush_notes();
        self.toast("Saved", tx);
    }

    /// Esc in the writer (WR-77): the notice, the find bar, then inline prompts (rename, new
    /// folder, create), then Preview (staying in zen mode if active), and only with no open note
    /// does it leave zen mode. Help and every other layer take Esc first (`keys::on_key`).
    pub fn writer_escape(&mut self, tx: &mut Tx) -> bool {
        let primary = self.active_view == crate::note_view::ViewId::Primary;
        if primary && self.dismiss_notice() {
            return true;
        }
        if self.reader.find.open {
            self.close_find(tx);
            return true;
        }
        if !primary {
            return false;
        }
        if self.escape_prompts(tx) {
            return true;
        }
        if self.dismiss_selection_bar(tx) {
            return true;
        }
        if self.wake_quiet_typing(true) {
            return true;
        }
        if self.active.is_some() {
            let ret = self
                .active
                .as_deref()
                .and_then(|rel| {
                    if self.mode == Mode::Edit {
                        self.wysiwym.return_mode.remove(rel)
                    } else {
                        self.wstate.source_return_mode.remove(rel)
                    }
                })
                .unwrap_or(Mode::Preview);
            let target = if ret == Mode::Board && !self.active_is_kanban() {
                Mode::Preview
            } else {
                ret
            };
            self.show_mode(target, tx);
            return true;
        }
        if self.focus {
            crate::motion::slide_panels(tx);
            self.focus = false;
            return true;
        }
        false
    }

    // ---------- Find in the source (WR-115 to WR-123) ----------

    pub fn source_matches(&self) -> Vec<Range<usize>> {
        match self.find_matcher() {
            Ok(Some(m)) => m.find_ranges(self.active_text()),
            _ => Vec::new(),
        }
    }

    /// Ctrl+F in the writer: the editor's selection becomes the query when opening Find from
    /// outside the Find bar (WR-115); pressing Ctrl+F while already inside Find selects the
    /// existing query for instant overwrite (`P-PAL-04`).
    pub fn writer_find(&mut self, tx: &mut Tx) {
        if self.active.is_none() || self.active_locked() {
            return;
        }
        let in_find = self.reader.find.open
            && tx.focused().is_some_and(|k| k == "find-input" || k == "replace-input" || k.starts_with("find-"));
        if !in_find {
            let sel = if self.mode == Mode::Edit {
                self.wysiwym_active_edit().map(|e| {
                    let (a, b) = (e.anchor.min(e.focus), e.anchor.max(e.focus));
                    e.text[a..b].to_string()
                })
            } else {
                self.cur_edit_opt().map(|e| {
                    let (a, b) = (e.anchor.min(e.focus), e.anchor.max(e.focus));
                    e.text[a..b].to_string()
                })
            };
            if let Some(sel) = sel
                && !sel.is_empty()
                && !sel.contains('\n')
            {
                self.reader.find.q = rune::TextEdit::new(sel);
            }
        }
        self.open_find(tx);
        self.reader.find.searched = self.reader.find.q.text.clone();
        if self.find_query().is_some() {
            self.source_found();
        }
    }

    /// The query changed: the first match at or after the editor's selection (WR-117).
    pub fn source_found(&mut self) {
        let m = self.source_matches();
        let from = if self.mode == Mode::Edit {
            self.wysiwym_caret_global().map_or(0, |(a, f)| a.min(f))
        } else {
            self.cur_edit_opt().map_or(0, |e| e.anchor.min(e.focus))
        };
        self.reader.find.cur = m.iter().position(|r| r.start >= from).unwrap_or(0);
        self.select_match(&m, false);
    }

    /// Ctrl+G, F3 and Shift+F3, or Enter in the bar (WR-119, WR-120).
    pub fn source_step(&mut self, forward: bool, tx: &mut Tx) {
        if self.reader.find.open && self.reader.find.q.text.is_empty() {
            return;
        }
        if self.find_query().is_none() {
            self.writer_find(tx);
            return;
        }
        let m = self.source_matches();
        if m.is_empty() {
            return;
        }
        let n = m.len();
        let cur = self.reader.find.cur.min(n - 1);
        self.reader.find.cur = if forward { (cur + 1) % n } else { (cur + n - 1) % n };
        self.select_match(&m, true);
    }

    /// Selects the current match in the editor and brings it into view (WR-118), above the
    /// toast's band while one shows (RD-104): a step glides, a search as you type jumps.
    fn select_match(&mut self, m: &[Range<usize>], glide: bool) {
        let Some(r) = m.get(self.reader.find.cur).cloned() else { return };
        if self.mode == Mode::Edit {
            self.wysiwym_commit_active();
            if let Some(rel) = self.active.clone() {
                let text = self.active_text().to_string();
                let line = md::line_col(&text, r.start).0;
                let doc = self.doc();
                let lines = doc
                    .blocks
                    .iter()
                    .find(|b| b.lines.start <= line && line < b.lines.end)
                    .or_else(|| doc.blocks.iter().rfind(|b| b.lines.start <= line))
                    .map_or(0..1, |b| b.lines.clone());
                let block_r = crate::sheet::line_bytes(&text, &lines);
                let slice = text.get(block_r.clone()).unwrap_or("").to_string();
                let mut edit = TextEdit::new(slice);
                let lo = r.start.saturating_sub(block_r.start).min(edit.text.len());
                let hi = r.end.saturating_sub(block_r.start).min(edit.text.len());
                edit.set_selection(lo, hi);
                self.wysiwym.remembered_line.insert(rel.clone(), lines.start);
                self.wysiwym.active = Some(crate::wysiwym::ActiveBlock {
                    rel,
                    lines,
                    edit,
                    synced_text: text.clone(),
                    base_text: text,
                    dirty_in_block: false,
                });
            }
        } else if let Some(e) = self.cur_edit_opt() {
            e.set_selection(r.start, r.end);
            e.break_history_group();
        }
        self.reveal_match(glide);
    }

    // ---------- Find & Replace in Source & Edit (`Ctrl+H`) ----------

    /// `Ctrl+H` in Source or Edit mode: opens the Find bar with the Replace row expanded, focusing
    /// `replace-input` directly when `find-input` already has a non-empty query (or was seeded from
    /// a single-line selection), and `find-input` otherwise.
    pub fn writer_replace(&mut self, tx: &mut Tx) {
        if !matches!(self.mode, Mode::Source | Mode::Edit) || self.active.is_none() || self.active_locked() {
            return;
        }
        let was_open = self.reader.find.open;
        let had_replace = self.reader.find.replace_open;
        let seeded = if self.mode == Mode::Edit {
            self.wysiwym_active_edit().is_some_and(|e| {
                let (a, b) = (e.anchor.min(e.focus), e.anchor.max(e.focus));
                a < b && !e.text[a..b].contains('\n')
            })
        } else {
            self.cur_edit_opt().is_some_and(|e| {
                let (a, b) = (e.anchor.min(e.focus), e.anchor.max(e.focus));
                a < b && !e.text[a..b].contains('\n')
            })
        };
        self.reader.find.replace_open = true;
        self.writer_find(tx);
        if was_open && !had_replace {
            self.adjust_find_slot(crate::page::FIND_REPLACE_H, tx);
        }
        if (was_open || seeded) && !self.reader.find.q.text.is_empty() {
            let n = self.reader.find.replace.text.len();
            self.reader.find.replace.set_selection(0, n);
            self.reader.find.replace.focused = true;
            self.reader.find.q.focused = false;
            tx.focus("replace-input", false);
        }
    }

    /// Toggles the Source/Edit-mode Replace row inside an open Find bar.
    pub fn toggle_replace(&mut self, tx: &mut Tx) {
        crate::motion::land_if_keyed(tx);
        if !matches!(self.mode, Mode::Source | Mode::Edit) || self.active.is_none() || self.active_locked() {
            return;
        }
        let next = !self.reader.find.replace_open;
        self.reader.find.replace_open = next;
        let delta = if next { crate::page::FIND_REPLACE_H } else { -crate::page::FIND_REPLACE_H };
        self.adjust_find_slot(delta, tx);
        if next && !self.reader.find.q.text.is_empty() {
            let n = self.reader.find.replace.text.len();
            self.reader.find.replace.set_selection(0, n);
            self.reader.find.replace.focused = true;
            tx.focus("replace-input", false);
        } else {
            self.reader.find.replace.focused = false;
            tx.focus("find-input", false);
        }
    }

    /// Replaces the current Find match in Source/Edit mode as one undo step and advances to the next.
    /// In Regex (`.*`) mode, expands `$0`/`$1`/`${name}`/`$$` capture templates.
    pub fn replace_one(&mut self, tx: &mut Tx) {
        if !matches!(self.mode, Mode::Source | Mode::Edit) || self.active.is_none() || self.active_locked() {
            return;
        }
        if self.mode == Mode::Edit {
            self.wysiwym_commit_active();
        }
        let Ok(Some(matcher)) = self.find_matcher() else {
            return;
        };
        let text = self.active_text();
        let m = matcher.find_ranges(text);
        if m.is_empty() {
            return;
        }
        let cur = self.reader.find.cur.min(m.len() - 1);
        let r = m[cur].clone();
        let tpl = self.reader.find.replace.text.clone();
        let Some(rep) = matcher.expand_match(text, r.clone(), &tpl) else {
            return;
        };
        if let Some(e) = self.cur_edit_opt() {
            e.undo_group(|e| {
                e.set_selection(r.start, r.end);
                e.insert(&rep);
                e.set_selection(r.start + rep.len(), r.start + rep.len());
            });
        }
        self.after_edit();
        if self.mode == Mode::Edit {
            self.wysiwym.active = None;
            self.wysiwym_ensure_active();
        }
        let after = if r.is_empty() && rep.is_empty() { r.start + 1 } else { r.start + rep.len() };
        let m2 = self.source_matches();
        if m2.is_empty() {
            self.reader.find.cur = 0;
        } else {
            self.reader.find.cur = m2.iter().position(|x| x.start >= after).unwrap_or(0);
            self.select_match(&m2, true);
        }
        let _ = tx;
    }

    /// Replaces every Find match in the active Source/Edit note in a single undo group.
    /// In Regex (`.*`) mode, expands `$0`/`$1`/`${name}`/`$$` capture templates per match.
    pub fn replace_all(&mut self, tx: &mut Tx) {
        if !matches!(self.mode, Mode::Source | Mode::Edit) || self.active.is_none() || self.active_locked() {
            return;
        }
        if self.mode == Mode::Edit {
            self.wysiwym_commit_active();
        }
        let Ok(Some(matcher)) = self.find_matcher() else {
            return;
        };
        let tpl = self.reader.find.replace.text.clone();
        let edits = matcher.replace_all_edits(self.active_text(), &tpl);
        if edits.is_empty() {
            return;
        }
        let count = edits.len();
        if let Some(e) = self.cur_edit_opt() {
            e.undo_group(|e| {
                for (r, rep) in edits.iter().rev() {
                    e.set_selection(r.start, r.end);
                    e.insert(rep);
                }
                if let Some((first_r, first_rep)) = edits.first() {
                    let at = first_r.start + first_rep.len();
                    e.set_selection(at, at);
                }
            });
        }
        self.after_edit();
        if self.mode == Mode::Edit {
            self.wysiwym.active = None;
            self.wysiwym_ensure_active();
        }
        self.reader.find.cur = 0;
        self.reader.find.replace.focused = false;
        self.reader.find.q.focused = false;
        self.focus_editor(tx);
        self.toast(&format!("Replaced {} {}", count, if count == 1 { "match" } else { "matches" }), tx);
    }

    // ---------- Inline Autocomplete (`[[wiki]]`, `#tag`, and URLs) ----------

    /// Returns which editor surface (`Source`, `Sheet`, or `MapInline`) currently hosts an
    /// active autocomplete popover, if any.
    pub fn ac_target(&self) -> Option<writer::AcTarget> {
        let target = self.active_ac_surface()?;
        self.ac_view(target).map(|_| target)
    }

    /// Which eligible editor surface is currently open and focused for inline autocomplete.
    fn active_ac_surface(&self) -> Option<writer::AcTarget> {
        if matches!(self.layer(), Some(crate::layer::Layer::Sheet(_))) && self.sheet_editing() {
            return Some(writer::AcTarget::Sheet);
        }
        if self.layer().is_some() || self.active_locked() || self.reader.find.open {
            return None;
        }
        if self.mode == Mode::Map && self.map.inline.as_ref().is_some_and(|e| Some(e.rel.as_str()) == self.active.as_deref()) {
            return Some(writer::AcTarget::MapInline);
        }
        if self.mode == Mode::Board && self.board_composer_col().is_some() {
            return Some(writer::AcTarget::BoardComposer);
        }
        if matches!(self.mode, Mode::Source | Mode::Edit) && self.active.is_some() {
            return Some(writer::AcTarget::Source);
        }
        None
    }

    /// The note and the text field autocomplete works on in `target`.
    fn ac_field(&self, target: writer::AcTarget) -> Option<(&str, &rune::TextEdit)> {
        match target {
            writer::AcTarget::Source => {
                let active = self.active.as_deref()?;
                if self.mode == Mode::Edit {
                    let ab = self.wysiwym.active.as_ref().filter(|ab| ab.rel == active)?;
                    Some((active, &ab.edit))
                } else {
                    Some((active, self.edits.get(active)?))
                }
            }
            writer::AcTarget::Sheet => self.sheet().map(|sh| sh.rel.as_str()).zip(self.sheet_field_ref()),
            writer::AcTarget::MapInline => self.map.inline.as_ref().map(|e| (e.rel.as_str(), &e.edit)),
            writer::AcTarget::BoardComposer => self.board.composer.as_ref().map(|cm| (cm.rel.as_str(), &cm.edit)),
        }
    }

    /// The note's text around `target`'s field, and the bytes of it the field stands for, so
    /// suggestions come from the rest of the note too.
    fn ac_around(&self, target: writer::AcTarget) -> Option<(&str, Option<Range<usize>>)> {
        match target {
            writer::AcTarget::Source if self.mode == Mode::Edit => {
                let ab = self.wysiwym.active.as_ref()?;
                let text = self.active_text();
                Some((text, Some(crate::sheet::line_bytes(text, &ab.lines))))
            }
            writer::AcTarget::Source => None,
            writer::AcTarget::Sheet => {
                let sh = self.sheet()?;
                Some((sh.base.as_str(), Some(crate::sheet::line_bytes(&sh.base, &sh.pick.lines))))
            }
            writer::AcTarget::MapInline => {
                let (_, _, base, own) = self.map_inline_edit_context()?;
                Some((base, own))
            }
            writer::AcTarget::BoardComposer => Some((self.active_text(), None)),
        }
    }

    /// The trigger the open popover is for, while the caret is still where typing left it.
    fn ac_open(&self) -> Option<(&AcSession, writer::AcTrigger)> {
        let ses = self.wstate.ac.as_ref()?;
        let AcList::Open { caret, .. } = ses.list else { return None };
        if self.active_ac_surface() != Some(ses.target) {
            return None;
        }
        let (rel, edit) = self.ac_field(ses.target)?;
        if rel != ses.rel || !edit.focused || edit.anchor != edit.focus || edit.focus != caret {
            return None;
        }
        let trig = writer::ac_trigger(&edit.text, caret.min(edit.text.len()))?;
        (trig.start == ses.start).then_some((ses, trig))
    }

    /// The autocomplete popover on `target`, when it shows there.
    pub fn ac_view(&self, target: writer::AcTarget) -> Option<AcView> {
        let (ses, trig) = self.ac_open().filter(|(ses, _)| ses.target == target)?;
        let AcList::Open { idx, moved, .. } = ses.list else { return None };
        let (rel, edit) = self.ac_field(target)?;
        let around = self.ac_around(target);
        let (items, total) = match trig.kind {
            writer::AcKind::Wiki => self.ac_wiki_items(&trig.query),
            writer::AcKind::Tag => self.ac_tag_items(&trig.query, rel, &edit.text, trig.start..trig.end, around),
            writer::AcKind::Url => self.ac_url_items(&trig.query, rel, &edit.text, trig.start..trig.end, around),
        };
        if items.is_empty() {
            return None;
        }
        let typed = &edit.text[trig.start..trig.end];
        let enter = moved
            || match trig.kind {
                writer::AcKind::Wiki => true,
                // A tag that is already one of the notes' tags is finished.
                writer::AcKind::Tag => !items.iter().any(|it| it.insert.eq_ignore_ascii_case(typed)),
                // Any bare address may be finished. One inside `](` still wants its `)`.
                writer::AcKind::Url => edit.text[..trig.start].ends_with("]("),
            };
        let idx = idx.min(items.len() - 1);
        Some(AcView { trig, items, idx, total, enter })
    }

    pub fn ac_active(&self) -> bool {
        self.active_ac_surface().is_some_and(|target| self.ac_view(target).is_some())
    }

    /// A key in a field with autocomplete, before the field's own keys (WR-228). True when the
    /// popover took it. Any other key that moves the caret closes the popover and goes on.
    pub fn ac_key(&mut self, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
        use rune::Key;
        let m = ev.mods;
        let plain = m == rune::Mods::default();
        let shift_only = m == rune::Mods { shift: true, ..Default::default() };
        self.wstate.ac_key = match ev.key {
            // With Alt it is still text: AltGr types `[` on many layouts, and may come as Ctrl+Alt.
            Key::Text(_) if !m.logo && (m.alt || !(m.ctrl || m.cmd)) => Some(AcEdit::Type),
            Key::Backspace | Key::Delete => Some(AcEdit::Erase),
            // These leave the text alone, so they say nothing about the next edit.
            Key::Up | Key::Down | Key::Left | Key::Right | Key::Home | Key::End | Key::PageUp | Key::PageDown => None,
            _ => Some(AcEdit::Other),
        };
        let enter = match self.active_ac_surface().and_then(|target| self.ac_view(target)) {
            Some(view) => view.enter,
            None => return false,
        };
        match ev.key {
            Key::Down if plain => self.ac_step(true),
            Key::Up if plain => self.ac_step(false),
            Key::Tab if shift_only => self.ac_step(false),
            Key::Tab if plain => self.ac_accept(None, tx),
            Key::Enter if plain && enter => self.ac_accept(None, tx),
            Key::Text(_) | Key::Backspace | Key::Delete => false,
            Key::Up | Key::Down | Key::Left | Key::Right | Key::Home | Key::End | Key::PageUp | Key::PageDown | Key::Enter | Key::Tab => {
                self.ac_reset();
                false
            }
            _ => false,
        }
    }

    fn ac_wiki_items(&self, q: &str) -> (Vec<AcItem>, usize) {
        if let Some((note_part, head_part)) = q.split_once('#') {
            let note_trim = note_part.trim();
            let head_q = head_part.trim();
            let target = if note_trim.is_empty() {
                self.active.as_deref()
            } else {
                self.names.resolve(note_trim)
            };
            let Some(path) = target else { return (Vec::new(), 0) };
            if self.note_locked(path) {
                return (Vec::new(), 0);
            }
            let Some(text) = self.note_text(path) else { return (Vec::new(), 0) };
            let headings = md::headings(text);
            let mut matched: Vec<(f32, usize, md::Heading)> = if head_q.is_empty() {
                headings.into_iter().enumerate().map(|(i, h)| (0.0, i, h)).collect()
            } else {
                headings
                    .into_iter()
                    .enumerate()
                    .filter_map(|(i, h)| md::fuzzy(head_q, &h.text).map(|(sc, _)| (sc, i, h)))
                    .collect()
            };
            if !head_q.is_empty() {
                matched.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.1.cmp(&b.1)));
            }
            let total = matched.len();
            let items = matched
                .into_iter()
                .take(8)
                .map(|(_, _, h)| {
                    let insert = if note_trim.is_empty() {
                        format!("[[#{}]]", h.text)
                    } else {
                        format!("[[{}#{}]]", note_trim, h.text)
                    };
                    AcItem { label: h.text, sub: format!("H{}", h.level), insert }
                })
                .collect();
            return (items, total);
        }
        let files = self.files();
        let all: Vec<String> = if q.is_empty() {
            let rec: Vec<&String> = self.recent.iter().filter(|x| files.contains_key(*x)).collect();
            let mut rest: Vec<&String> = files.keys().filter(|x| !rec.contains(x)).collect();
            rest.sort();
            rec.into_iter().chain(rest).cloned().collect()
        } else {
            let mut scored: Vec<(f32, String)> = files
                .keys()
                .filter_map(|x| {
                    if let Some((sc, _)) = md::fuzzy(q, md::base(x)) {
                        return Some((sc + 500.0, x.clone()));
                    }
                    md::fuzzy(q, md::strip_md(x)).map(|(sc, _)| (sc, x.clone()))
                })
                .collect();
            scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.1.cmp(&b.1)));
            scored.into_iter().map(|(_, x)| x).collect()
        };
        let total = all.len();
        let items = all
            .into_iter()
            .take(8)
            .map(|p| {
                let base = md::base(&p);
                let target = if md::dir(&p).is_empty() || self.names.resolve(base) == Some(p.as_str()) {
                    base.to_string()
                } else {
                    md::strip_md(&p).to_string()
                };
                AcItem {
                    label: base.to_string(),
                    sub: md::dir(&p).to_string(),
                    insert: format!("[[{target}]]"),
                }
            })
            .collect();
        (items, total)
    }

    fn ac_tag_items(
        &self,
        q: &str,
        active: &str,
        live_text: &str,
        active_span: Range<usize>,
        base_extra: Option<(&str, Option<Range<usize>>)>,
    ) -> (Vec<AcItem>, usize) {
        use std::collections::BTreeMap;
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        if let Some(v) = &self.vault {
            for (t, n) in self.search.borrow_mut().all_tags_excluding(v, active) {
                counts.insert(t, n);
            }
        }
        if let Some((base, exclude)) = base_extra {
            match exclude {
                Some(r) => {
                    let s = r.start.min(base.len());
                    let e = r.end.min(base.len()).max(s);
                    if base.is_char_boundary(s) && base.is_char_boundary(e) {
                        for t in md::all_tags(&base[..s]) {
                            *counts.entry(t).or_insert(0) += 1;
                        }
                        for t in md::all_tags(&base[e..]) {
                            *counts.entry(t).or_insert(0) += 1;
                        }
                    }
                }
                None => {
                    for t in md::all_tags(base) {
                        *counts.entry(t).or_insert(0) += 1;
                    }
                }
            }
        }
        let without_active = writer::omit_span(live_text, active_span, writer::AcKind::Tag);
        for t in md::all_tags(&without_active) {
            *counts.entry(t).or_insert(0) += 1;
        }
        let ql = q.to_lowercase();
        let mut scored: Vec<(i32, usize, String)> = counts
            .into_iter()
            .filter_map(|(t, n)| {
                if ql.is_empty() {
                    Some((0, n, t))
                } else if t.starts_with(&ql) {
                    Some((200, n, t))
                } else if t.contains(&ql) {
                    Some((100, n, t))
                } else {
                    md::fuzzy(&ql, &t).map(|(sc, _)| (sc as i32, n, t))
                }
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)).then_with(|| a.2.cmp(&b.2)));
        if !ql.is_empty() && scored.len() == 1 && scored[0].2 == ql {
            return (Vec::new(), 0);
        }
        let total = scored.len();
        let items = scored
            .into_iter()
            .take(8)
            .map(|(_, n, t)| AcItem {
                label: format!("#{t}"),
                sub: if n > 0 { n.to_string() } else { String::new() },
                insert: format!("#{t}"),
            })
            .collect();
        (items, total)
    }

    fn ac_url_items(
        &self,
        q: &str,
        active: &str,
        live_text: &str,
        active_span: Range<usize>,
        base_extra: Option<(&str, Option<Range<usize>>)>,
    ) -> (Vec<AcItem>, usize) {
        use std::collections::BTreeMap;
        let mut urls: BTreeMap<String, (usize, String)> = BTreeMap::new();
        let mut ingest = |text: &str| {
            for (u, lbl) in writer::extract_urls(text) {
                let entry = urls.entry(u).or_insert_with(|| (0, String::new()));
                entry.0 += 1;
                if entry.1.is_empty() && !lbl.is_empty() {
                    entry.1 = lbl;
                }
            }
        };
        for path in self.files().keys() {
            if path == active || self.note_locked(path) {
                continue;
            }
            if let Some(txt) = self.note_text(path) {
                ingest(txt);
            }
        }
        if let Some((base, exclude)) = base_extra {
            match exclude {
                Some(r) => {
                    let s = r.start.min(base.len());
                    let e = r.end.min(base.len()).max(s);
                    if base.is_char_boundary(s) && base.is_char_boundary(e) {
                        ingest(&base[..s]);
                        ingest(&base[e..]);
                    }
                }
                None => ingest(base),
            }
        }
        let without_active = writer::omit_span(live_text, active_span, writer::AcKind::Url);
        ingest(&without_active);

        let ql = q.to_lowercase();
        let mut scored: Vec<(i32, usize, String, String)> = urls
            .into_iter()
            .filter_map(|(u, (n, lbl))| {
                if ql.is_empty() {
                    return Some((0, n, u, lbl));
                }
                let ul = u.to_lowercase();
                let stripped = ul
                    .strip_prefix("https://")
                    .or_else(|| ul.strip_prefix("http://"))
                    .unwrap_or(&ul);
                let host_path = stripped.strip_prefix("www.").unwrap_or(stripped);
                let ll = lbl.to_lowercase();
                if ul.starts_with(&ql) || host_path.starts_with(&ql) {
                    Some((300, n, u, lbl))
                } else if ul.contains(&ql) {
                    Some((200, n, u, lbl))
                } else if !ll.is_empty() && ll.contains(&ql) {
                    Some((150, n, u, lbl))
                } else if let Some((sc, _)) = md::fuzzy(&ql, &ul) {
                    Some((sc as i32, n, u, lbl))
                } else if !ll.is_empty()
                    && let Some((sc, _)) = md::fuzzy(&ql, &ll)
                {
                    Some((sc as i32, n, u, lbl))
                } else {
                    None
                }
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)).then_with(|| a.2.cmp(&b.2)));
        if !ql.is_empty() && scored.len() == 1 && scored[0].2.eq_ignore_ascii_case(&ql) {
            return (Vec::new(), 0);
        }
        let total = scored.len();
        let items = scored
            .into_iter()
            .take(8)
            .map(|(_, n, u, lbl)| {
                let sub = if !lbl.is_empty() {
                    lbl
                } else if n > 1 {
                    n.to_string()
                } else {
                    String::new()
                };
                AcItem { label: u.clone(), sub, insert: u }
            })
            .collect();
        (items, total)
    }

    /// The next edit is a paste, whichever way it was asked for.
    pub fn ac_pasting(&mut self) {
        self.wstate.ac_key = Some(AcEdit::Other);
    }

    /// Forgets the popover: another block, field or note is being edited.
    pub fn ac_reset(&mut self) {
        self.wstate.ac = None;
    }

    /// Closes a popover the caret has left, by a click or a jump as well as by a key, so coming
    /// back to the same place does not open it again.
    pub(crate) fn poll_ac(&mut self) {
        if matches!(&self.wstate.ac, Some(AcSession { list: AcList::Open { .. }, .. })) && self.ac_open().is_none() {
            self.wstate.ac = None;
        }
    }

    /// After an edit in a field with autocomplete. `native` is an edit the field made itself, which
    /// comes with no key when an input method commits text; the app's own edits, such as a
    /// formatting button's, count as typing only when a typed key led to them.
    pub fn ac_after_edit(&mut self, native: bool) {
        let how = self.wstate.ac_key.take().unwrap_or(if native { AcEdit::Type } else { AcEdit::Other });
        let was = self.wstate.ac.take();
        let Some(target) = self.active_ac_surface() else { return };
        let Some((rel, edit)) = self.ac_field(target) else { return };
        let caret = edit.focus.min(edit.text.len());
        let Some(start) = writer::ac_trigger(&edit.text, caret).map(|trig| trig.start) else { return };
        let same = was.as_ref().filter(|ses| ses.target == target && ses.rel == rel && ses.start == start);
        let list = match (same.map(|ses| &ses.list), how) {
            (Some(AcList::Shut), _) => AcList::Shut,
            (_, AcEdit::Type) | (Some(AcList::Open { .. }), AcEdit::Erase) => AcList::Open { caret, idx: 0, moved: false },
            _ => return,
        };
        self.wstate.ac = Some(AcSession { target, rel: rel.to_string(), start, list });
    }

    /// Moves to the next or previous row, around the ends.
    fn ac_step(&mut self, down: bool) -> bool {
        let Some(view) = self.active_ac_surface().and_then(|target| self.ac_view(target)) else { return false };
        let n = view.items.len();
        self.ac_point(if down { (view.idx + 1) % n } else { (view.idx + n - 1) % n }, true);
        true
    }

    /// Puts the highlight on row `i`: from the keyboard, or under the pointer.
    pub fn ac_point(&mut self, i: usize, by_key: bool) {
        if let Some(AcSession { list: AcList::Open { idx, moved, .. }, .. }) = &mut self.wstate.ac {
            *idx = i;
            *moved |= by_key;
        }
    }

    /// Esc: closes the popover and keeps it closed for this trigger.
    pub fn ac_dismiss(&mut self) -> bool {
        let showing = self.ac_active();
        if let (true, Some(ses)) = (showing, &mut self.wstate.ac) {
            ses.list = AcList::Shut;
        }
        showing
    }

    pub fn ac_accept(&mut self, index: Option<usize>, tx: &mut Tx) -> bool {
        let Some(target) = self.active_ac_surface() else { return false };
        let Some(AcView { trig, items, idx, .. }) = self.ac_view(target) else { return false };
        let Some(text) = self.ac_field(target).map(|(_, edit)| edit.text.clone()) else { return false };
        let item = &items[index.unwrap_or(idx).min(items.len() - 1)];
        let mut end = trig.end;
        let mut insert = item.insert.clone();
        if trig.kind == writer::AcKind::Wiki && text.get(end..).is_some_and(|rest| rest.starts_with("]]")) {
            end += 2;
        } else if trig.kind == writer::AcKind::Url && text.get(..trig.start).is_some_and(|pre| pre.ends_with("](")) {
            if text.get(end..).is_some_and(|rest| rest.starts_with(')')) {
                end += 1;
            }
            insert.push(')');
        }
        let caret = trig.start + insert.len();
        let edit_opt = match target {
            writer::AcTarget::Source if self.mode == Mode::Edit => Some(self.wysiwym_cur_edit()),
            writer::AcTarget::Source => self.cur_edit_opt(),
            writer::AcTarget::Sheet => Some(self.sheet_field()),
            writer::AcTarget::MapInline => self.map.inline.as_mut().map(|e| &mut e.edit),
            writer::AcTarget::BoardComposer => self.board.composer.as_mut().map(|cm| &mut cm.edit),
        };
        if let Some(e) = edit_opt {
            e.undo_group(|e| {
                e.set_selection(trig.start, end);
                e.insert(&insert);
                e.set_selection(caret, caret);
            });
        }
        if let Some(ses) = &mut self.wstate.ac {
            ses.list = AcList::Shut;
        }
        // The key that took it was not typing.
        self.wstate.ac_key = None;
        match target {
            writer::AcTarget::Source if self.mode == Mode::Edit => {
                self.wysiwym_sync_from_edit(tx);
                self.focus_editor(tx);
            }
            writer::AcTarget::Source => {
                self.after_edit();
                self.focus_editor(tx);
            }
            writer::AcTarget::Sheet => {
                if let Some(sh) = self.sheet_mut() {
                    sh.armed = None;
                }
                self.sheet_field_changed(tx);
                tx.focus(crate::sheet::EDITOR, false);
            }
            writer::AcTarget::MapInline => {
                self.map_disarm_esc();
                tx.focus(crate::map_app::FIELD, false);
            }
            writer::AcTarget::BoardComposer => tx.focus(crate::board_app::COMPOSER_FIELD, false),
        }
        true
    }

    /// Tabs through link, tag, and URL completion slots inside the active mini-editor (`Sheet` or
    /// `MapInline`) when no autocomplete popup is open. Returns `false` when standard Tab
    /// behavior (list indent/outdent or Map commit) should run instead.
    pub fn ac_tab_slot(&mut self, target: writer::AcTarget, backwards: bool, tx: &mut Tx) -> bool {
        let mode = match target {
            writer::AcTarget::Sheet => writer::SlotTabMode::Sheet,
            writer::AcTarget::MapInline => writer::SlotTabMode::MapInline,
            writer::AcTarget::Source | writer::AcTarget::BoardComposer => return false,
        };
        let next = match target {
            writer::AcTarget::Sheet => {
                let Some(e) = self.sheet_field_ref() else { return false };
                writer::next_completion_slot(&e.text, e.anchor, e.focus, backwards, mode)
            }
            writer::AcTarget::MapInline => {
                let Some(e) = self.map.inline.as_ref() else { return false };
                writer::next_completion_slot(&e.edit.text, e.edit.anchor, e.edit.focus, backwards, mode)
            }
            writer::AcTarget::Source | writer::AcTarget::BoardComposer => None,
        };
        let Some((start, end)) = next else { return false };
        match target {
            writer::AcTarget::Sheet => {
                self.sheet_field().set_selection(start, end);
                tx.focus(crate::sheet::EDITOR, false);
            }
            writer::AcTarget::MapInline => {
                if let Some(e) = self.map.inline.as_mut() {
                    e.edit.set_selection(start, end);
                }
                tx.focus(crate::map_app::FIELD, false);
            }
            writer::AcTarget::Source | writer::AcTarget::BoardComposer => {}
        }
        self.ac_reset();
        true
    }

    // ---------- Scrolling ----------

    /// Holds source line `line` at `min(top padding, view height / 3)` below the view's top
    /// (WR-102). The line carries a keyed highlight for one moment so the scroll can find it.
    pub fn place_line(&mut self, line: usize, tx: &mut Tx) {
        let vh = self.view_h.get();
        self.wstate.top_line = Some((line, self.now.get()));
        tx.scroll_key_to(LINE_AT, (vh * 0.12).max(56.0).min(vh / 3.0));
    }

    /// Puts the caret at line `line`'s start and brings the line into view: at the top, or at
    /// the middle with typewriter scrolling on (WR-102).
    pub fn source_jump(&mut self, line: usize, tx: &mut Tx) {
        let pos = md::line_start(self.active_text(), line);
        if let Some(e) = self.cur_edit_opt() {
            e.set_selection(pos, pos);
            e.break_history_group();
        }
        if self.settings().typewriter_scroll {
            self.wstate.center = true;
        } else {
            self.place_line(line, tx);
        }
        self.focus_editor(tx);
    }

    /// Source to preview: the block holding the caret's line goes to the top (WR-108).
    /// Preview to source: back where the editor was, unless the preview was scrolled; then
    /// the line at the preview's top goes to the editor's top (WR-112).
    pub fn switch_mode(&mut self, tx: &mut Tx) {
        tx.clear_text_selection();
        if self.reader.find.open && self.find_pending() {
            self.reader.find.searched = self.reader.find.q.text.clone();
            self.reader.find.due = None;
        }
        if self.mode == Mode::Source {
            let line = self.current_source_line();
            let doc = self.doc();
            let block = doc.blocks.iter().rposition(|b| b.lines.start <= line).unwrap_or(0);
            self.wstate.back = Some((self.reader.scroll.get()[0], block));
            self.mode = Mode::Preview;
            self.land_preview_at_line(line, tx);
        } else {
            let top = self.top();
            let line = self.doc().blocks.get(top).map_or(0, |b| b.lines.start);
            self.mode = Mode::Source;
            // Not scrolled: the top block is the one placed there, or the page sits clamped at
            // its end above that block.
            let [offset, max, _, _] = self.reader.scroll.get();
            match self.wstate.back.take() {
                Some((y, block)) if block == top || (offset >= max - 1.0 && top <= block) => tx.scroll_to_instant(crate::reader::SCROLL, 0.0, y),
                _ => self.place_line(line, tx),
            }
            self.keys_to_note(tx);
        }
    }

    /// Before each frame: typewriter scrolling follows keyboard and edit caret moves, never
    /// mouse presses or drag selections.
    pub(crate) fn poll_writer(&mut self, t: f64, tx: &mut Tx) {
        let follow = std::mem::take(&mut self.wstate.follow);
        self.poll_ac();
        if self.writing() {
            let focus_pos = if self.mode == Mode::Edit {
                self.wysiwym_caret_global().map(|(_, f)| f)
            } else {
                self.cur_edit_opt().map(|e| e.focus)
            };
            let at = self.active.clone().zip(focus_pos);
            if self.wstate.center || (self.settings().typewriter_scroll && follow && at != self.wstate.caret) {
                tx.scroll_center(CARET);
            }
            self.wstate.caret = at;
        }
        self.wstate.center = false;
        if self.wstate.top_line.is_some_and(|(_, since)| t - since > 0.5) {
            self.wstate.top_line = None;
        }
    }
}
