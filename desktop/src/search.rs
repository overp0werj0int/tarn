//! Search of every note in the folder, as the sidebar shows it (SB-57 to SB-77): the notes
//! whose name holds the query, the notes whose text holds it and the tags that hold it, or for
//! a query that starts with "#" the tags alone and the notes of a whole tag.
//!
//! Results are worked out when the query or the notes change, not when a frame is drawn.
//! `Index` keeps each note's name and text in lower case and its tags, and lowers a note again
//! only when the vault says it was written. `Cache` keeps the last results: the same query on
//! the same notes gives them back with no scan, and a query that adds letters to the last one
//! searches only the last one's notes. `md::search` stays for the MCP server.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::md;
use crate::vault::Vault;

/// Delay before showing the sidebar search busy indicator (`200 ms`, `P-PAL-04`).
/// Fast searches finish well below this threshold and never flash a spinner.
pub const SPINNER_DELAY_SECS: f64 = 0.20;
/// Note-count threshold above which a cold unindexed sidebar search runs off the UI thread
/// so the UI stays responsive and the `200 ms` delayed spinner can appear if needed.
pub const LARGE_VAULT_NOTES: usize = 2000;
/// Total-byte threshold above which a cold unindexed sidebar search runs off the UI thread.
pub const LARGE_VAULT_BYTES: usize = 16 * 1024 * 1024;

/// Pure, unit-testable state machine for the `200 ms` delayed sidebar search spinner (`P-PAL-04`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchSpinner {
    pending_since: Option<f64>,
    visible: bool,
    elapsed: f64,
}

impl SearchSpinner {
    const EPS: f64 = 1e-6;
    const WAKE_PAD: f64 = 0.005;
    const FRAME_STEP: f64 = 1.0 / 30.0;

    /// Marks a search as in-flight starting at `now`. The spinner stays hidden until
    /// `SPINNER_DELAY_SECS` (`200 ms`) elapse without completion.
    pub fn start(&mut self, now: f64) -> f64 {
        if self.pending_since.is_none() {
            self.pending_since = Some(now);
            self.visible = false;
            self.elapsed = 0.0;
        }
        SPINNER_DELAY_SECS + Self::WAKE_PAD
    }

    /// Completes or cancels the pending search. Returns `true` if the spinner was visible.
    pub fn finish(&mut self) -> bool {
        let was_visible = self.visible;
        self.pending_since = None;
        self.visible = false;
        self.elapsed = 0.0;
        was_visible
    }

    /// Advances the spinner clock to `now`. Returns `(needs_redraw, wake_in_secs)`.
    pub fn poll(&mut self, now: f64, reduced_motion: bool) -> (bool, Option<f64>) {
        let Some(since) = self.pending_since else {
            let changed = std::mem::take(&mut self.visible);
            self.elapsed = 0.0;
            return (changed, None);
        };
        let dt = (now - since).max(0.0);
        self.elapsed = dt;
        if dt + Self::EPS >= SPINNER_DELAY_SECS {
            let was_visible = self.visible;
            self.visible = true;
            if reduced_motion {
                (!was_visible, None)
            } else {
                (true, Some(Self::FRAME_STEP))
            }
        } else {
            self.visible = false;
            (false, Some((SPINNER_DELAY_SECS - dt).max(0.005) + Self::WAKE_PAD))
        }
    }

    pub fn pending(&self) -> bool {
        self.pending_since.is_some()
    }

    pub fn visible(&self) -> bool {
        self.visible
    }

    /// Current spinner rotation angle in radians (`0.0` when reduced motion is active).
    pub fn angle(&self, reduced_motion: bool) -> f32 {
        if !self.visible || reduced_motion {
            return 0.0;
        }
        let spin_t = (self.elapsed - SPINNER_DELAY_SECS).max(0.0);
        ((spin_t * 1.25).fract() * std::f64::consts::TAU) as f32
    }
}

/// Off-thread cold-index and search job for large vaults (`P-PAL-04`).
pub struct SearchJob {
    pub seq: u64,
    pub key: (u64, u64),
    pub query: String,
    rx: std::sync::mpsc::Receiver<(Index, Results)>,
}

impl SearchJob {
    pub fn spawn(seq: u64, vault: &Vault, query: String, waker: Option<rune::Waker>) -> Self {
        let key = (vault.id(), vault.writes());
        let snapshot: Vec<(String, String, u64)> = vault
            .files()
            .iter()
            .map(|(p, t)| (p.clone(), t.clone(), vault.ver(p)))
            .collect();
        let q = query.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new().name("tarn-search".into()).spawn(move || {
            let mut idx = Index::from_entries(key, snapshot);
            let res = idx.search(&q, From::All);
            let _ = tx.send((idx, res));
            if let Some(w) = waker {
                w();
            }
        });
        Self { seq, key, query, rx }
    }

    pub fn try_recv(&self) -> Option<(Index, Results)> {
        self.rx.try_recv().ok()
    }
}

/// A note's text in lower case, for matching.
enum Lowered {
    /// Lowering kept every character's length, so byte offsets are the note's own.
    Same(String),
    /// Some character changed length: each line lowered alone, with where it starts in the
    /// note, its length there and whether its offsets are its own. A line that changed length
    /// gives one hit at its start, as `md::search` does.
    Lines(Vec<(usize, usize, String)>),
    /// A locked note: its text is sealed, so there is nothing to find in it (SB-59).
    Sealed,
}

struct Entry {
    /// The vault's `ver` of the note when it was lowered.
    ver: u64,
    /// The note's name without ".md", in lower case.
    name: String,
    text: Lowered,
    tags: Vec<String>,
    headings: Vec<md::Heading>,
    tasks: Vec<md::Task>,
}

impl Entry {
    fn new(path: &str, text: &str, ver: u64) -> Entry {
        let sealed = crate::lock::is_locked(text);
        Entry {
            ver,
            name: md::base(path).to_lowercase(),
            text: if sealed { Lowered::Sealed } else { lower(text) },
            tags: if sealed { Vec::new() } else { md::all_tags(text) },
            headings: if sealed { Vec::new() } else { md::headings(text) },
            tasks: if sealed { Vec::new() } else { md::tasks(text) },
        }
    }

    /// How many times the lowered query `q` is in the text, and where the first one is.
    fn hits(&self, q: &str) -> Option<(usize, md::Hit)> {
        match &self.text {
            Lowered::Same(t) => {
                let mut found = t.match_indices(q);
                let (pos, _) = found.next()?;
                let line = t[..pos].bytes().filter(|&b| b == b'\n').count();
                let col = pos - t[..pos].rfind('\n').map_or(0, |i| i + 1);
                Some((1 + found.count(), md::Hit { line, col, pos }))
            }
            Lowered::Lines(lines) => {
                let mut count = 0;
                let mut first = None;
                for (i, (start, len, low)) in lines.iter().enumerate() {
                    let n = if low.len() == *len { low.matches(q).count() } else { usize::from(low.contains(q)) };
                    if n > 0 && first.is_none() {
                        let col = if low.len() == *len { low.find(q).unwrap_or(0) } else { 0 };
                        first = Some(md::Hit { line: i, col, pos: start + col });
                    }
                    count += n;
                }
                first.map(|f| (count, f))
            }
            Lowered::Sealed => None,
        }
    }
}

/// `text` in lower case. ASCII lowers in place; other text keeps its offsets only when no
/// character changes length.
fn lower(text: &str) -> Lowered {
    if text.is_ascii() {
        return Lowered::Same(text.to_ascii_lowercase());
    }
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let at = out.len();
        out.extend(c.to_lowercase());
        if out.len() - at != c.len_utf8() {
            let mut start = 0;
            let lines = text
                .split('\n')
                .map(|ln| {
                    let l = (start, ln.len(), ln.to_lowercase());
                    start += ln.len() + 1;
                    l
                })
                .collect();
            return Lowered::Lines(lines);
        }
    }
    Lowered::Same(out)
}

/// Every note of one vault, lowered, and its tags with their note counts.
#[derive(Default)]
pub struct Index {
    /// The vault it was read from (`Vault::id`) and that vault's `writes` then.
    read: (u64, u64),
    notes: BTreeMap<String, Entry>,
    /// Every tag with how many notes carry it, most first, then by name.
    tags: Vec<(String, usize)>,
    /// How many notes it has lowered, for the tests.
    lowered: usize,
    /// How many notes it has searched the text of, for the tests.
    scanned: usize,
}

/// What a search may take from the last results (`Index::search`).
enum From<'a> {
    All,
    /// The last results, for a query that only added letters to theirs.
    Within(&'a Results),
    /// The last results for the same query, and the vault's `writes` when they were found.
    Since(&'a Results, u64),
}

impl Index {
    fn from_entries(read: (u64, u64), entries: Vec<(String, String, u64)>) -> Self {
        let mut idx = Index { read, ..Index::default() };
        for (p, t, ver) in entries {
            idx.notes.insert(p.clone(), Entry::new(&p, &t, ver));
            idx.lowered += 1;
        }
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for e in idx.notes.values() {
            for t in &e.tags {
                *counts.entry(t).or_default() += 1;
            }
        }
        let mut tags: Vec<(String, usize)> = counts.into_iter().map(|(t, n)| (t.to_string(), n)).collect();
        tags.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        idx.tags = tags;
        idx
    }

    /// Catches up with `vault`: a note gone is dropped, and a note new or written since is
    /// lowered again. Whether anything changed.
    fn sync(&mut self, vault: &Vault) -> bool {
        let now = (vault.id(), vault.writes());
        if self.read == now {
            return false;
        }
        if self.read.0 != vault.id() {
            self.notes.clear();
        }
        self.read = now;
        let files = vault.files();
        self.notes.retain(|p, _| files.contains_key(p));
        for (p, t) in files {
            let ver = vault.ver(p);
            if self.notes.get(p).is_none_or(|e| e.ver != ver) {
                self.notes.insert(p.clone(), Entry::new(p, t, ver));
                self.lowered += 1;
            }
        }
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for e in self.notes.values() {
            for t in &e.tags {
                *counts.entry(t).or_default() += 1;
            }
        }
        let mut tags: Vec<(String, usize)> = counts.into_iter().map(|(t, n)| (t.to_string(), n)).collect();
        tags.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        self.tags = tags;
        true
    }

    /// The results for the trimmed query `q`. `from` says what the last results can spare:
    /// for a query that only added letters to theirs, only their notes are looked at; for the
    /// same query after the notes changed, a note unwritten since keeps its last result and
    /// only the rest are searched.
    fn search(&mut self, q: &str, from: From) -> Results {
        let mut out = Results { query: q.to_string(), ..Results::default() };
        if let Some(rest) = q.strip_prefix('#') {
            let mut tag_terms: Vec<String> = Vec::new();
            let mut text_terms: Vec<String> = Vec::new();
            for w in q.split_whitespace() {
                if let Some(t) = w.strip_prefix('#') {
                    let t = t.trim().to_lowercase();
                    if !t.is_empty() {
                        tag_terms.push(t);
                    }
                } else {
                    let w = w.trim().to_lowercase();
                    if !w.is_empty() {
                        text_terms.push(w);
                    }
                }
            }
            if tag_terms.len() > 1 || !text_terms.is_empty() {
                // Multi-tag AND (`#design #roadmap`) and mixed `#tag text` queries: require ALL
                // listed tags AND all plain text terms (in title or body) to match strictly.
                out.tagged = self
                    .notes
                    .iter()
                    .filter(|(_, e)| {
                        tag_terms.iter().all(|want| e.tags.iter().any(|t| t == want))
                            && text_terms.iter().all(|w| e.name.contains(w.as_str()) || e.hits(w.as_str()).is_some())
                    })
                    .map(|(p, _)| p.clone())
                    .collect();
                out.tagged.sort_by(|a, b| tree_cmp(a, b));
                return out;
            }
            // Tags only (SB-76): those that hold the rest, and the notes of a whole tag.
            let rest = rest.trim().to_lowercase();
            out.tags = self.tags.iter().filter(|(t, _)| t.contains(&rest)).cloned().collect();
            if !rest.is_empty() && self.tags.iter().any(|(t, _)| *t == rest) {
                out.tagged = self.notes.iter().filter(|(_, e)| e.tags.contains(&rest)).map(|(p, _)| p.clone()).collect();
                out.tagged.sort_by(|a, b| tree_cmp(a, b));
            }
            return out;
        }
        let ql = q.to_lowercase();
        let terms: Vec<&str> = ql.split_whitespace().collect();
        let multi = terms.len() > 1;
        // A note's name holding all query terms makes it a title (also recording body hit counts);
        // else its text (combined with title for multi-word AND) is searched.
        let mut scanned = 0;
        let mut check = |p: &String, e: &Entry, out: &mut Results| {
            let title_match = if multi { terms.iter().all(|t| e.name.contains(t)) } else { e.name.contains(&ql) };
            if title_match {
                out.titles.push(p.clone());
                let body_count: usize = if multi {
                    terms.iter().filter_map(|t| e.hits(t).map(|(c, _)| c)).sum()
                } else {
                    e.hits(&ql).map_or(0, |(c, _)| c)
                };
                if body_count > 0 {
                    out.title_counts.insert(p.clone(), body_count);
                }
                return;
            }
            scanned += 1;
            if !multi {
                if let Some((count, first)) = e.hits(&ql) {
                    out.text.push(TextHit { path: p.clone(), count, first, len: ql.len() });
                }
                return;
            }
            // Multi-word AND semantics: every term must match in either the note's title or body.
            let mut total_count = 0usize;
            let mut earliest: Option<(md::Hit, usize)> = None;
            for &t in &terms {
                let in_name = e.name.contains(t);
                let in_body = e.hits(t);
                if !in_name && in_body.is_none() {
                    return;
                }
                if let Some((c, hit)) = in_body {
                    total_count += c;
                    if earliest.as_ref().is_none_or(|(best, _)| hit.pos < best.pos) {
                        earliest = Some((hit, t.len()));
                    }
                }
            }
            if let Some((count, first)) = e.hits(&ql) {
                out.text.push(TextHit { path: p.clone(), count, first, len: ql.len() });
            } else if let Some((first, len)) = earliest {
                out.text.push(TextHit { path: p.clone(), count: total_count.max(1), first, len });
            }
        };
        match from {
            From::Within(last) => {
                for p in last.titles.iter().chain(last.text.iter().map(|h| &h.path)) {
                    if let Some(e) = self.notes.get(p) {
                        check(p, e, &mut out);
                    }
                }
            }
            From::Since(last, then) => {
                let titles: std::collections::HashSet<&str> = last.titles.iter().map(String::as_str).collect();
                let text: std::collections::HashMap<&str, &TextHit> = last.text.iter().map(|h| (h.path.as_str(), h)).collect();
                for (p, e) in &self.notes {
                    if e.ver > then {
                        check(p, e, &mut out);
                    } else if titles.contains(p.as_str()) {
                        out.titles.push(p.clone());
                        if let Some(&c) = last.title_counts.get(p) {
                            out.title_counts.insert(p.clone(), c);
                        }
                    } else if let Some(h) = text.get(p.as_str()) {
                        out.text.push((*h).clone());
                    }
                }
            }
            From::All => {
                for (p, e) in &self.notes {
                    check(p, e, &mut out);
                }
            }
        }
        self.scanned += scanned;
        out.titles.sort_by(|a, b| tree_cmp(a, b));
        out.text.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.path.cmp(&b.path)));
        out.tags = self.tags.iter().filter(|(t, _)| terms.iter().all(|w| t.contains(w))).cloned().collect();
        out
    }
}

/// A note whose text holds the query: how many times, the first hit, and the matched term length.
#[derive(Clone, Debug, PartialEq)]
pub struct TextHit {
    pub path: String,
    pub count: usize,
    pub first: md::Hit,
    pub len: usize,
}

/// What a query finds, in the order the list shows it (SB-58 to SB-62, SB-76).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Results {
    /// The query, trimmed.
    pub query: String,
    /// The notes whose name holds the query, in the tree's order.
    pub titles: Vec<String>,
    /// Body match counts for notes matched under `titles` (when > 0).
    pub title_counts: BTreeMap<String, usize>,
    /// The notes whose text holds it, most matches first, then by path. A note in `titles`
    /// is not here (SB-60).
    pub text: Vec<TextHit>,
    /// The tags that hold it, with their note counts, most first.
    pub tags: Vec<(String, usize)>,
    /// For "#" and a whole tag (or multi-tag AND), the notes that carry the tag(s), in tree order.
    pub tagged: Vec<String>,
}

/// A row of the results.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Row<'a> {
    Title(&'a str),
    Text(&'a TextHit),
    Tag(&'a str, usize),
    Tagged(&'a str),
}

impl Row<'_> {
    /// The row's element key, with `|` for `/` as the tree's rows have it.
    pub fn key(&self) -> String {
        let row_key = crate::folders::row_key;
        match self {
            Row::Title(p) => row_key("res-title", p),
            Row::Text(h) => row_key("res-text", &h.path),
            Row::Tag(t, _) => row_key("res-tag", t),
            Row::Tagged(p) => row_key("res-tagged", p),
        }
    }

    /// The note the row shows, if it shows one.
    pub fn note(&self) -> Option<&str> {
        match self {
            Row::Title(p) | Row::Tagged(p) => Some(p),
            Row::Text(h) => Some(&h.path),
            Row::Tag(..) => None,
        }
    }
}

impl Results {
    /// Every row, in the list's order.
    pub fn rows(&self) -> impl Iterator<Item = Row<'_>> {
        let titles = self.titles.iter().map(|p| Row::Title(p));
        let text = self.text.iter().map(Row::Text);
        let tags = self.tags.iter().map(|(t, n)| Row::Tag(t, *n));
        let tagged = self.tagged.iter().map(|p| Row::Tagged(p));
        titles.chain(text).chain(tags).chain(tagged)
    }

    /// The first row: the one Enter in the field opens (SB-65).
    pub fn first(&self) -> Option<Row<'_>> {
        self.rows().next()
    }
}

/// The tree's order (SB-54): in each folder its subfolders first, then its notes, each by name
/// ignoring case.
pub fn tree_cmp(a: &str, b: &str) -> Ordering {
    let natural = |a: &str, b: &str| a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b));
    let (mut pa, mut pb) = (a.split('/').peekable(), b.split('/').peekable());
    loop {
        match (pa.next(), pb.next()) {
            (Some(x), Some(y)) => {
                let (note_a, note_b) = (pa.peek().is_none(), pb.peek().is_none());
                if note_a != note_b {
                    return if note_a { Ordering::Greater } else { Ordering::Less };
                }
                let by = if note_a { natural(md::strip_md(x), md::strip_md(y)) } else { natural(x, y) };
                if by != Ordering::Equal {
                    return by;
                }
            }
            (x, y) => return x.is_some().cmp(&y.is_some()),
        }
    }
}

/// Search's results, kept for the query and the notes they were found in. Read through a
/// `RefCell` in the view, which sees the app only by reference.
#[derive(Default)]
pub struct Cache {
    index: Index,
    /// The last results, with the vault and its `writes` they were found in.
    last: Option<((u64, u64), Rc<Results>)>,
}

/// Indexed results for palette Tag / search scopes (reuses `Index` so typing or stepping in the
/// palette never re-scans or re-lowercases the vault on every frame).
pub struct PaletteSearch {
    pub tags: Vec<(String, usize)>,
    pub tagged_notes: Vec<(String, String)>,
}

/// One matched heading across the vault for the palette `Headings` / `All` scopes.
pub struct HeadingHit {
    pub score: f32,
    pub path: String,
    pub text: String,
    pub line: usize,
    pub segs: Vec<usize>,
}

/// One matched task across the vault for the palette `Tasks` / `All` scopes.
pub struct TaskHit {
    pub score: f32,
    pub path: String,
    pub text: String,
    pub done: bool,
    pub line: usize,
    pub segs: Vec<usize>,
}

impl Cache {
    /// Palette Headings query over the incremental vault index (including in-memory unlocked notes).
    pub fn palette_headings(
        &mut self,
        vault: &Vault,
        unlocked: &std::collections::HashMap<String, crate::app::Unlocked>,
        q: &str,
        active: Option<&str>,
        limit: usize,
    ) -> (Vec<HeadingHit>, usize) {
        self.index.sync(vault);
        let mut hits: Vec<(f32, bool, String, usize, String, Vec<usize>)> = Vec::new();
        let mut visit = |path: &str, headings: &[md::Heading]| {
            let is_active = active == Some(path);
            let base = md::base(path);
            for h in headings {
                if q.is_empty() {
                    hits.push((0.0, is_active, path.to_string(), h.line, h.text.clone(), Vec::new()));
                } else if let Some((sc, idx)) = md::fuzzy(q, &h.text) {
                    let exact = if h.text.eq_ignore_ascii_case(q) { 100.0 } else { 0.0 };
                    hits.push((sc + 500.0 + exact + if is_active { 10.0 } else { 0.0 }, is_active, path.to_string(), h.line, h.text.clone(), idx));
                } else {
                    let combined = format!("{base} {}", h.text);
                    if let Some((sc, _)) = md::fuzzy(q, &combined) {
                        hits.push((sc + if is_active { 10.0 } else { 0.0 }, is_active, path.to_string(), h.line, h.text.clone(), Vec::new()));
                    }
                }
            }
        };
        for (path, entry) in &self.index.notes {
            if let Some(u) = unlocked.get(path) {
                let hs = md::headings(&u.text);
                visit(path, &hs);
            } else if !matches!(entry.text, Lowered::Sealed) {
                visit(path, &entry.headings);
            }
        }
        if q.is_empty() {
            hits.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.2.cmp(&b.2)).then_with(|| a.3.cmp(&b.3)));
        } else {
            hits.sort_by(|a, b| {
                b.0.partial_cmp(&a.0)
                    .unwrap_or(Ordering::Equal)
                    .then_with(|| b.1.cmp(&a.1))
                    .then_with(|| a.2.cmp(&b.2))
                    .then_with(|| a.3.cmp(&b.3))
            });
        }
        let total = hits.len();
        let items = hits
            .into_iter()
            .take(limit)
            .map(|(score, _, path, line, text, segs)| HeadingHit { score, path, text, line, segs })
            .collect();
        (items, total)
    }

    /// Palette Tasks query over the incremental vault index (including in-memory unlocked notes).
    pub fn palette_tasks(
        &mut self,
        vault: &Vault,
        unlocked: &std::collections::HashMap<String, crate::app::Unlocked>,
        q: &str,
        active: Option<&str>,
        limit: usize,
    ) -> (Vec<TaskHit>, usize) {
        self.index.sync(vault);
        let mut hits: Vec<(f32, bool, bool, String, usize, String, Vec<usize>)> = Vec::new();
        let mut visit = |path: &str, tasks: &[md::Task]| {
            let is_active = active == Some(path);
            let base = md::base(path);
            for t in tasks {
                let open_bonus = if t.done { 0.0 } else { 50.0 };
                let act_bonus = if is_active { 10.0 } else { 0.0 };
                if q.is_empty() {
                    hits.push((open_bonus + act_bonus, !t.done, is_active, path.to_string(), t.line, t.text.clone(), Vec::new()));
                } else if let Some((sc, idx)) = md::fuzzy(q, &t.text) {
                    let exact = if t.text.eq_ignore_ascii_case(q) { 100.0 } else { 0.0 };
                    hits.push((sc + 500.0 + exact + open_bonus + act_bonus, !t.done, is_active, path.to_string(), t.line, t.text.clone(), idx));
                } else {
                    let combined = format!("{base} {}", t.text);
                    if let Some((sc, _)) = md::fuzzy(q, &combined) {
                        hits.push((sc + open_bonus + act_bonus, !t.done, is_active, path.to_string(), t.line, t.text.clone(), Vec::new()));
                    }
                }
            }
        };
        for (path, entry) in &self.index.notes {
            if let Some(u) = unlocked.get(path) {
                let ts = md::tasks(&u.text);
                visit(path, &ts);
            } else if !matches!(entry.text, Lowered::Sealed) {
                visit(path, &entry.tasks);
            }
        }
        if q.is_empty() {
            hits.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.2.cmp(&a.2)).then_with(|| a.3.cmp(&b.3)).then_with(|| a.4.cmp(&b.4)));
        } else {
            hits.sort_by(|a, b| {
                b.0.partial_cmp(&a.0)
                    .unwrap_or(Ordering::Equal)
                    .then_with(|| b.1.cmp(&a.1))
                    .then_with(|| b.2.cmp(&a.2))
                    .then_with(|| a.3.cmp(&b.3))
                    .then_with(|| a.4.cmp(&b.4))
            });
        }
        let total = hits.len();
        let items = hits
            .into_iter()
            .take(limit)
            .map(|(score, is_open, _, path, line, text, segs)| TaskHit { score, path, text, done: !is_open, line, segs })
            .collect();
        (items, total)
    }

    /// Palette Search / Tags query over the incremental vault index.
    pub fn palette_search(&mut self, vault: &Vault, q: &str) -> PaletteSearch {
        self.index.sync(vault);
        let ql = q.to_lowercase();
        let tag_only = ql.strip_prefix('#').map(|t| t.trim().to_string());

        let tags: Vec<(String, usize)> = self
            .index
            .tags
            .iter()
            .filter(|(t, _)| match &tag_only {
                Some(want) => want.is_empty() || t.contains(want.as_str()),
                None => ql.is_empty() || t.contains(&ql),
            })
            .cloned()
            .collect();

        let mut tagged_notes = Vec::new();
        if let Some(ref want) = tag_only
            && !want.is_empty()
        {
            for (path, entry) in &self.index.notes {
                if matches!(entry.text, Lowered::Sealed) {
                    continue;
                }
                if entry.tags.iter().any(|t| t == want || t.contains(want.as_str())) {
                    tagged_notes.push((path.clone(), md::dir(path).to_string()));
                }
            }
        }
        tagged_notes.sort_by(|a, b| a.0.cmp(&b.0));
        PaletteSearch { tags, tagged_notes }
    }

    /// Every `#tag` in `vault` with its note count, omitting tags from `exclude`.
    pub fn all_tags_excluding(&mut self, vault: &Vault, exclude: &str) -> Vec<(String, usize)> {
        self.index.sync(vault);
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for (p, e) in &self.index.notes {
            if p == exclude {
                continue;
            }
            for t in &e.tags {
                *counts.entry(t.as_str()).or_default() += 1;
            }
        }
        let mut tags: Vec<(String, usize)> = counts.into_iter().map(|(t, n)| (t.to_string(), n)).collect();
        tags.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        tags
    }

    /// Whether the exact trimmed query `q` on `vault`'s current write counter is already cached.
    pub fn is_cached(&self, vault: &Vault, q: &str) -> bool {
        let q = q.trim();
        let now = (vault.id(), vault.writes());
        self.last.as_ref().is_some_and(|(at, r)| *at == now && r.query == q)
    }

    /// Whether `vault` is cold (unindexed) and large enough to warrant an off-thread search job.
    pub fn is_large_cold(&self, vault: &Vault) -> bool {
        let now = (vault.id(), vault.writes());
        if self.index.read == now {
            return false;
        }
        let files = vault.files();
        files.len() >= LARGE_VAULT_NOTES || files.values().map(String::len).sum::<usize>() >= LARGE_VAULT_BYTES
    }

    /// Returns the most recent cached results for `vault` (if any) without triggering a scan.
    pub fn last_for(&self, vault: &Vault) -> Option<Rc<Results>> {
        let id = vault.id();
        self.last.as_ref().filter(|(at, _)| at.0 == id).map(|(_, r)| r.clone())
    }

    /// Adopts an off-thread `SearchJob`'s warmed index and results into the cache.
    pub fn adopt(&mut self, key: (u64, u64), index: Index, results: Results) {
        self.index = index;
        self.last = Some((key, Rc::new(results)));
    }

    /// The results for `q` in `vault`. The same query on unchanged notes gives the last
    /// results back with no scan.
    pub fn results(&mut self, vault: &Vault, q: &str) -> Rc<Results> {
        let q = q.trim();
        let now = (vault.id(), vault.writes());
        if let Some((at, r)) = &self.last
            && *at == now
            && r.query == q
        {
            return r.clone();
        }
        self.index.sync(vault);
        // Letters added to the last query, on the same notes, can only find fewer of them; the
        // same query on notes written since needs only those notes searched again.
        let last = self.last.as_ref().filter(|(at, r)| at.0 == now.0 && !r.query.starts_with('#'));
        let ql = q.to_lowercase();
        let from = match last {
            Some((at, r)) if *at == now && ql.starts_with(&r.query.to_lowercase()) => From::Within(r),
            Some((at, r)) if ql == r.query.to_lowercase() => From::Since(r, at.1),
            _ => From::All,
        };
        let r = Rc::new(self.index.search(q, from));
        self.last = Some((now, r.clone()));
        r
    }
}
