//! The reader's behaviour (`docs/reader-writer/behavior/reader.md`, phase 6): key scrolling
//! and its glide, the wide measure, find, copy, links, the help sheet, toasts and the reading
//! progress. The page itself is `ui/preview.rs`; its chrome is `ui/reader.rs`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use rune::{Color, KeyEvent, Live, Spring, TextEdit, Tx};

use crate::app::{App, Mode};
use crate::blocks::{self, Doc, Match};
use crate::page::r;

/// The note's scroll viewport, shared by source and preview.
pub const SCROLL: &str = "doc-scroll";
/// The help sheet's scroll viewport.
pub const HELP_SCROLL: &str = "help-scroll";
pub const HELP_SEARCH: &str = "help-search";
/// The current find match's highlight, which scrolling centres.
pub const FIND_CUR: &str = "find-cur";
/// The key of the current match's second highlight while it waits to be placed above a band.
pub fn place_key(n: u32) -> String {
    format!("find-place-{n}")
}
/// How long a key glide lasts; a key inside it continues from where it is heading (RD-22).
const KEY_GLIDE: f64 = 0.11;
/// The second key of a two-key chord comes within this (RD-23).
const SEQ: f64 = 0.9;
/// A toast shows this long (RD-98).
pub const TOAST: f64 = 1.6;
/// How long a code block's chip says Copied (BLK-51).
pub const COPIED: f64 = 1.4;
/// The "reloaded" mark: fade in, hold, fade out (RD-33).
pub const RELOADED: f64 = 0.12 + 1.1 + 0.5;
/// Hover dwell before a footnote or wikilink bloom card opens (`120 ms`, `P-PRV-05`).
pub const BLOOM_DWELL_SECS: f64 = 0.12;
/// Exit grace after leaving both marker and bloom card so crossing prose never flickers (`160 ms`, `P-PRV-05`).
pub const BLOOM_LEAVE_GRACE_SECS: f64 = 0.16;
/// Minimum trimmed character count required to reveal the selection mini-bar (`P-ZEN-03`).
pub const MIN_SELECTION_CHARS: usize = 3;
/// Fenced code blocks taller than this many lines collapse by default in Preview (`P-PRV-07`).
pub const CODE_COLLAPSE_LINES: usize = 24;
/// Maximum excerpt length shown inside a bloom card.
const BLOOM_EXCERPT_CHARS: usize = 240;

/// Active surface for the selection-anchored floating mini-bar (`P-ZEN-03`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelBarMode {
    Preview,
    ZenSource,
    CanvasCard(String),
}

/// State for the selection-anchored floating mini-bar in Preview and Zen Source (`P-ZEN-03`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectionBar {
    /// True when Preview holds a completed (non-dragging) selection of `>= 3` trimmed chars.
    pub preview_ready: bool,
    /// Preview mini-bar was dismissed for the current selection (until selection changes).
    pub preview_dismissed: bool,
    /// Source Zen selection `(active_path, lo, hi, text_hash)` dismissed via `Esc` until it changes.
    pub dismissed_source: Option<(String, usize, usize, u64)>,
    /// True while any pointer button is held down (`tx.pressing()`), keeping Source Zen hidden during drags.
    pub pressing: bool,
    /// True while any text input holds focus (`tx.focused().is_some_and(focus::is_text_input)`).
    pub input_focused: bool,
    /// True while `"editor"` itself holds keyboard focus (`tx.focused() == Some("editor")`).
    pub editor_focused: bool,
    /// Forces a view rebuild on the next poll even if the triggering key handler called `tx.live_only()`.
    pub dirty: bool,
}

impl SelectionBar {
    pub fn clear_preview(&mut self) {
        self.preview_ready = false;
        self.preview_dismissed = false;
    }
}

/// Target of an in-place Preview hover/Space bloom card (`P-PRV-05`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BloomTarget {
    /// A footnote citation `[^1]` in the active note, identified by its anchor (e.g. `"fn-1"`).
    Footnote(String),
    /// A `[[wikilink]]` (with optional `#Heading`), storing the trimmed target string.
    Wiki(String),
}

impl BloomTarget {
    /// Parses a Preview rich-text link id into a bloomable target (`anchor:fn-...` or `wiki:...`).
    pub fn from_link_id(id: &str) -> Option<Self> {
        if let Some(an) = id.strip_prefix("anchor:") {
            an.starts_with("fn-").then(|| Self::Footnote(an.to_string()))
        } else if let Some(target) = id.strip_prefix("wiki:") {
            let trimmed = target.trim();
            (!trimmed.is_empty()).then(|| Self::Wiki(trimmed.to_string()))
        } else {
            None
        }
    }

    pub fn link_id(&self) -> String {
        match self {
            Self::Footnote(an) => format!("anchor:{an}"),
            Self::Wiki(t) => format!("wiki:{t}"),
        }
    }
}

/// Resolved content rendered inside an open bloom card (`P-PRV-05`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BloomContent {
    Footnote {
        number: usize,
        label: String,
        excerpt: String,
        anchor: String,
    },
    Wiki {
        title: String,
        heading: Option<String>,
        excerpt: String,
        target: String,
    },
    Locked {
        title: String,
        target: String,
    },
    Missing {
        title: String,
        target: String,
    },
}

/// Active open bloom card anchor and opening modality.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenBloom {
    pub target: BloomTarget,
    /// Marker's drawn window rect `[x, y, w, h]`.
    pub rect: [f32; 4],
    pub source: crate::motion::InputSource,
}

/// Pure, unit-testable state machine governing Preview hover and `Space` bloom cards (`P-PRV-05`):
/// - `120 ms` hover dwell before opening
/// - `160 ms` exit grace after leaving both the marker and the open card
/// - Instant keyboard open/toggle via `Space` and instant `Esc` dismissal (`P-MOT-01`)
/// - Immediate close on scroll, mode/note/layer switch, text edit, or focus leaving a Space bloom
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bloom {
    pub open: Option<OpenBloom>,
    pub hovered_link: Option<(BloomTarget, [f32; 4])>,
    pub over_card: bool,
    pub dwell: Option<(BloomTarget, [f32; 4], f64)>,
    pub leave_since: Option<f64>,
    pub suppressed: Option<BloomTarget>,
    pub scroll_y: Option<f32>,
    pub context_note: Option<(String, Option<u64>)>,
    /// Set by `rich.on_key` on unmodified `Space` over a bloomable link and consumed synchronously
    /// by `on_link` in the same event so `Tx::link_rect()` anchors the keyboard bloom.
    pub(crate) pending_space: bool,
}

impl Bloom {
    const EPS: f64 = 1e-6;
    const WAKE_PAD: f64 = 0.005;

    /// Closes any open bloom and clears pending timers immediately. Returns `true` if one closed.
    pub fn close_immediate(&mut self) -> bool {
        self.dwell = None;
        self.leave_since = None;
        self.over_card = false;
        self.scroll_y = None;
        self.context_note = None;
        self.pending_space = false;
        self.open.take().is_some()
    }

    /// Resets all bloom state (leaving Preview or opening a blocking layer).
    pub fn reset(&mut self) -> bool {
        let was_open = self.open.is_some();
        *self = Self::default();
        was_open
    }

    /// Handles pointer enter/switch/leave on a Preview bloomable link. Returns a wake delay in
    /// seconds when a dwell or leave-grace timer was armed.
    pub fn on_link_hover(
        &mut self,
        next: Option<(BloomTarget, [f32; 4])>,
        pressing: bool,
        now: f64,
        blocked: bool,
    ) -> Option<f64> {
        match next {
            Some((target, rect)) => {
                if pressing || blocked {
                    self.hovered_link = None;
                    self.dwell = None;
                    return None;
                }
                self.hovered_link = Some((target.clone(), rect));
                if self.suppressed.as_ref() == Some(&target) {
                    return None;
                }
                self.suppressed = None;
                if let Some(open) = &mut self.open {
                    if open.target == target {
                        open.rect = rect;
                        self.leave_since = None;
                        self.dwell = None;
                        return None;
                    }
                    self.dwell = Some((target, rect, now));
                    self.leave_since = None;
                    return Some(BLOOM_DWELL_SECS + Self::WAKE_PAD);
                }
                self.dwell = Some((target, rect, now));
                Some(BLOOM_DWELL_SECS + Self::WAKE_PAD)
            }
            None => {
                self.hovered_link = None;
                self.suppressed = None;
                self.dwell = None;
                if let Some(open) = &self.open
                    && open.source == crate::motion::InputSource::Pointer
                    && !self.over_card
                    && self.leave_since.is_none()
                {
                    self.leave_since = Some(now);
                    return Some(BLOOM_LEAVE_GRACE_SECS + Self::WAKE_PAD);
                }
                None
            }
        }
    }

    /// Handles pointer enter/leave on the open bloom card itself.
    pub fn on_card_hover(&mut self, inside: bool, now: f64) -> Option<f64> {
        self.over_card = inside;
        if inside {
            self.leave_since = None;
            return None;
        }
        if let Some(open) = &self.open
            && open.source == crate::motion::InputSource::Pointer
            && !self.hovered_link.as_ref().is_some_and(|(t, _)| *t == open.target)
            && self.leave_since.is_none()
        {
            self.leave_since = Some(now);
            return Some(BLOOM_LEAVE_GRACE_SECS + Self::WAKE_PAD);
        }
        None
    }

    /// Toggles a keyboard-triggered (`Space`) bloom on `target` at `rect`. Returns `(changed, closed)`.
    pub fn toggle_keyboard(
        &mut self,
        target: BloomTarget,
        rect: [f32; 4],
        scroll_y: f32,
        ctx_note: Option<(String, Option<u64>)>,
    ) -> (bool, bool) {
        self.dwell = None;
        self.leave_since = None;
        self.suppressed = None;
        self.pending_space = false;
        if self.open.as_ref().is_some_and(|o| o.target == target) {
            self.open = None;
            self.over_card = false;
            self.scroll_y = None;
            self.context_note = None;
            return (true, true);
        }
        self.open = Some(OpenBloom { target, rect, source: crate::motion::InputSource::Keyboard });
        self.over_card = false;
        self.scroll_y = Some(scroll_y);
        self.context_note = ctx_note;
        (true, false)
    }

    /// Dismisses an open bloom via `Esc`, suppressing immediate hover re-open on the same marker
    /// until the pointer leaves it. Returns `true` if a bloom was open.
    pub fn dismiss_escape(&mut self) -> bool {
        self.dwell = None;
        self.leave_since = None;
        self.over_card = false;
        self.scroll_y = None;
        self.context_note = None;
        self.pending_space = false;
        if let Some(open) = self.open.take() {
            if self.hovered_link.as_ref().is_some_and(|(t, _)| *t == open.target) {
                self.suppressed = Some(open.target);
            }
            return true;
        }
        false
    }

    /// Advances dwell/leave timers and closes stale blooms on scroll, mode/note/layer change, or
    /// focus leaving a keyboard-opened bloom. Returns `(changed, instant_exit, wake_in_secs)`.
    pub fn poll(
        &mut self,
        now: f64,
        active_reading: bool,
        blocked: bool,
        scroll_y: f32,
        ctx_note: Option<(String, Option<u64>)>,
        focused: Option<&str>,
    ) -> (bool, bool, Option<f64>) {
        self.pending_space = false;
        if !active_reading || blocked {
            let changed = self.reset();
            return (changed, changed, None);
        }
        if self.open.is_some() {
            let scrolled = self.scroll_y.is_some_and(|sy| (sy - scroll_y).abs() > 0.5);
            let note_changed = self.context_note != ctx_note;
            if scrolled || note_changed {
                let changed = self.close_immediate();
                return (changed, changed, None);
            }
        }
        if let Some(open) = &self.open
            && open.source == crate::motion::InputSource::Keyboard
        {
            let link_id = open.target.link_id();
            let kept = focused.is_some_and(|f| f == link_id || f.starts_with("bloom-"));
            if !kept {
                let changed = self.close_immediate();
                return (changed, changed, None);
            }
        }
        if let Some((target, rect, since)) = self.dwell.clone() {
            let elapsed = now - since;
            if elapsed + Self::EPS >= BLOOM_DWELL_SECS {
                self.open = Some(OpenBloom { target, rect, source: crate::motion::InputSource::Pointer });
                self.dwell = None;
                self.leave_since = None;
                self.scroll_y = Some(scroll_y);
                self.context_note = ctx_note;
                return (true, false, None);
            }
            return (false, false, Some((BLOOM_DWELL_SECS - elapsed).max(0.0) + Self::WAKE_PAD));
        }
        if let Some(since) = self.leave_since {
            if self.open.as_ref().is_none_or(|o| o.source != crate::motion::InputSource::Pointer) || self.over_card {
                self.leave_since = None;
                return (false, false, None);
            }
            let elapsed = now - since;
            if elapsed + Self::EPS >= BLOOM_LEAVE_GRACE_SECS {
                self.open = None;
                self.leave_since = None;
                self.scroll_y = None;
                self.context_note = None;
                return (true, false, None);
            }
            return (false, false, Some((BLOOM_LEAVE_GRACE_SECS - elapsed).max(0.0) + Self::WAKE_PAD));
        }
        (false, false, None)
    }
}

#[derive(Clone, PartialEq, Eq)]
struct BloomCacheKey {
    target: BloomTarget,
    active: Option<String>,
    doc_ver: Option<u64>,
    names_gen: u64,
    resolved_path: Option<String>,
    resolved_ver: u64,
    resolved_locked: bool,
}

pub struct Reader {
    /// The W toggle, for this session only; None follows the width setting (RD-51).
    pub wide: Option<bool>,
    /// Per-mounted-view text zoom multiplier (canvas cards, Peek, Beside; `None` = 1.0).
    pub text_zoom: Option<f32>,
    /// The find bar. Kept while closed, because its field's edit hook needs somewhere to write.
    pub find: Find,
    pub toast: Option<(String, f64)>,
    /// The code block whose chip says Copied, by its first source line, and since when.
    pub copied: Option<(usize, f64)>,
    /// When an outside change last reached the open note (RD-14).
    pub reloaded: Option<f64>,
    /// The first source line of the top-level block under the pointer (RD-100).
    pub hover: Option<usize>,
    /// In-place hover / `Space` bloom card state for footnotes and wikilinks (`P-PRV-05`).
    pub bloom: Bloom,
    /// Selection-anchored floating mini-bar state for Preview and Zen Source (`P-ZEN-03`).
    pub sel_bar: SelectionBar,
    /// Cached resolved excerpt for the active bloom target so frames avoid re-parsing target notes.
    bloom_cache: RefCell<Option<(BloomCacheKey, Option<BloomContent>)>>,
    /// The block menu a right-click opened (RD-68): where, and its block's first line.
    /// Where the page's blocks sit, from the last view. Shared with the scroll handler, which
    /// draws the reading progress from it without running the view (VER-32).
    pub map: Rc<RefCell<PageMap>>,
    /// The viewport's offset, scroll range, height and width, from its scroll handler.
    pub scroll: Live<[f32; 4]>,
    /// The help sheet's scroll viewport state, synchronized between wheel/touchpad scrolling
    /// (`on_scroll_offset`) and keyboard scrolling (`App::scroll_help`).
    pub help_scroll: Rc<std::cell::Cell<HelpScroll>>,
    /// Unified document reveal controller: toast/notice band lifts, hand-control tracking,
    /// deferred caret reveals, end-room release, and find-match placement (`crate::reveal`).
    pub reveal: crate::reveal::Reveal,
    /// The progress line, [x, y, w, h], set with the scroll in the frame it draws (RD-38, WR-178).
    pub bar: Live<[f32; 4]>,
    /// The writer's scroll thumb, [x, y, w, h], and its opacity, pulsed by each scroll (WR-93).
    pub thumb: Live<[f32; 4]>,
    pub thumb_shown: Live<f32>,
    /// The first key of a two-key chord and when it came.
    pub(crate) pending: Option<(KeyEvent, f64)>,
    /// Where the last key glide is heading and when it started.
    glide: Option<(f32, f64)>,
    /// Each tab's reading position (RD-103).
    positions: HashMap<String, f32>,
    /// Tabs whose top front-matter block is unfolded to the full tonal property grid (`P-PRV-01`).
    pub(crate) fm_expanded: HashSet<String>,
    /// Per-note `<details>` open/closed overrides keyed by `(note_path, block_start_line)` (`P-MD-06`).
    pub(crate) details_open: HashMap<(String, usize), bool>,
    /// Per-note Mermaid code blocks toggled to raw source view keyed by `(note_path, block_start_line)` (`P-MD-06`).
    pub(crate) mermaid_source: HashSet<(String, usize)>,
    /// Per-note fenced code blocks (>24 lines) expanded past the default collapse cap, keyed by
    /// `(note_path, block_start_line)` (`P-PRV-07`).
    pub(crate) code_expanded: HashSet<(String, usize)>,
    /// Per-note fenced code blocks toggled to soft line-wrap instead of horizontal scroll, keyed by
    /// `(note_path, block_start_line)` (`P-PRV-07`).
    pub(crate) code_wrapped: HashSet<(String, usize)>,
    /// The active note's blocks, kept until its `TextKey` changes, with a monotonic version id.
    doc: RefCell<Option<(crate::app::TextKey, u64, Rc<Doc>)>>,
    doc_ver: std::cell::Cell<u64>,
    /// Stable per-block-index row keys for the active document version (`doc_ver`), reconciled
    /// across in-place Preview edits (Mini-Edit card saves, task toggles, undo/redo) so unchanged
    /// sibling blocks keep their exact keys even when duplicate-block ordinals shift, and edited
    /// blocks keep their existing key to animate height changes in place (`P-PRV-02`).
    row_keys: Option<(u64, Vec<String>)>,
    /// Monotonic counter for freshly allocated unique keys when an edit inserts a new block whose
    /// natural content key is already held or retiring in the same document.
    row_key_gen: u64,
}

impl Reader {
    pub(crate) fn remap_position(&mut self, from: &str, to: &str) {
        if let Some(y) = self.positions.remove(from) {
            self.positions.insert(to.to_string(), y);
        }
        if self.fm_expanded.remove(from) {
            self.fm_expanded.insert(to.to_string());
        }
        let moved_details: Vec<(usize, bool)> = self
            .details_open
            .iter()
            .filter(|((p, _), _)| p == from)
            .map(|((_, l), &v)| (*l, v))
            .collect();
        self.details_open.retain(|(p, _), _| p != from);
        for (l, v) in moved_details {
            self.details_open.insert((to.to_string(), l), v);
        }
        let moved_mermaid: Vec<usize> = self
            .mermaid_source
            .iter()
            .filter(|(p, _)| p == from)
            .map(|(_, l)| *l)
            .collect();
        self.mermaid_source.retain(|(p, _)| p != from);
        for l in moved_mermaid {
            self.mermaid_source.insert((to.to_string(), l));
        }
        let moved_code_exp: Vec<usize> = self
            .code_expanded
            .iter()
            .filter(|(p, _)| p == from)
            .map(|(_, l)| *l)
            .collect();
        self.code_expanded.retain(|(p, _)| p != from);
        for l in moved_code_exp {
            self.code_expanded.insert((to.to_string(), l));
        }
        let moved_code_wrap: Vec<usize> = self
            .code_wrapped
            .iter()
            .filter(|(p, _)| p == from)
            .map(|(_, l)| *l)
            .collect();
        self.code_wrapped.retain(|(p, _)| p != from);
        for l in moved_code_wrap {
            self.code_wrapped.insert((to.to_string(), l));
        }
    }
}

impl Default for Reader {
    fn default() -> Self {
        Reader {
            wide: None,
            text_zoom: None,
            find: Find {
                open: false,
                q: TextEdit::new(""),
                searched: String::new(),
                due: None,
                cur: 0,
                case_sensitive: false,
                whole_word: false,
                regex: false,
                replace_open: false,
                replace: TextEdit::new(""),
                cache: RefCell::new(None),
            },
            toast: None,
            copied: None,
            reloaded: None,
            hover: None,
            bloom: Bloom::default(),
            sel_bar: SelectionBar::default(),
            bloom_cache: RefCell::new(None),
            map: Rc::default(),
            scroll: Live::new([0.0; 4]),
            help_scroll: Rc::new(std::cell::Cell::new(HelpScroll::default())),
            reveal: crate::reveal::Reveal::default(),
            bar: Live::new([0.0; 4]),
            thumb: Live::new([0.0; 4]),
            thumb_shown: Live::new(0.0),
            pending: None,
            glide: None,
            positions: HashMap::new(),
            fm_expanded: HashSet::new(),
            details_open: HashMap::new(),
            mermaid_source: HashSet::new(),
            code_expanded: HashSet::new(),
            code_wrapped: HashSet::new(),
            doc: RefCell::new(None),
            doc_ver: std::cell::Cell::new(0),
            row_keys: None,
            row_key_gen: 0,
        }
    }
}

/// Live scroll state of the help sheet's viewport (`HELP_SCROLL`), shared between its
/// `on_scroll_offset` callback and `App::scroll_help` so wheel/touchpad scrolling and keyboard
/// navigation stay in sync.
#[derive(Clone, Copy, Default)]
pub struct HelpScroll {
    /// `[offset, max, viewport_h, viewport_w]` as last reported by `help-scroll`.
    pub pos: [f32; 4],
    /// Active keyboard glide target and clock time; cleared whenever a hand scrolls the sheet.
    pub glide: Option<(f32, f64)>,
    /// Clock time and velocity (pt/s) of the most recent hand-driven scroll frame.
    pub hand_at: f64,
    pub hand_vel: f32,
}

impl HelpScroll {
    pub fn on_offset(&mut self, next: [f32; 4], by_hand: bool, t: f64) {
        let dy = next[0] - self.pos[0];
        self.pos = next;
        if by_hand && dy.abs() > 0.01 {
            self.glide = None;
            let dt = (t - self.hand_at) as f32;
            self.hand_vel = if dt > 0.001 && dt < 0.12 { dy / dt } else { dy * 60.0 };
            self.hand_at = t;
        }
    }

    /// Starting offset for a relative keyboard step `delta` at clock time `now`.
    pub fn step_from(&self, delta: f32, now: f64) -> f32 {
        let offset = self.pos[0];
        let from = glide_from(offset, self.glide, now);
        if self.glide.is_some() && from != offset {
            return from;
        }
        // Preserve in-flight wheel momentum when stepping in the same direction so a rapid
        // wheel + key sequence never truncates the wheel ease and settles deeper.
        if now - self.hand_at < 0.08 && self.hand_vel * delta > 0.0 {
            return offset + (self.hand_vel * 0.06).clamp(-120.0, 120.0);
        }
        offset
    }
}

/// Where each top-level block of the page sits in the scroll viewport's content, so the block at
/// the top of the view follows from the scroll offset alone. Quire keeps this itself, so it can
/// mark the block you are in. The page is a virtual list: each row laid out reports its height
/// and where it is (`El::on_layout`), and a row not yet laid out counts the list's estimate.
/// The rows add up to where each block would be, and the last row laid out says how far that is
/// from where it is, so blocks near the view are exact and blocks far from it are estimates
/// that a trip to them corrects as it arrives.
#[derive(Default)]
pub struct PageMap {
    /// The reader page is on screen.
    pub reading: bool,
    /// The writer source editor is on screen (unlocked).
    pub writing: bool,
    /// The note the rows are for, by its text's hash.
    note: Option<u64>,
    /// Last seen `(doc_hash, caret_byte)` in source mode so caret moves update the outline
    /// while hand scrolling owns the outline until the caret moves again.
    pub source_caret: Option<(Option<u64>, usize)>,
    /// True after a source-mode caret move until a hand scroll takes over.
    pub source_from_caret: bool,
    /// Each block's row key and its index, and each laid-out row's height by key.
    keys: Vec<String>,
    index: HashMap<String, usize>,
    heights: HashMap<String, f32>,
    /// The height the list gives a row not yet laid out.
    estimate: f32,
    /// The gap above each block, from the view, and the body size bits those gaps came from.
    gaps: Rc<Vec<f32>>,
    gaps_size: u32,
    /// Which `note` version `starts` currently reflects.
    starts_note: Option<u64>,
    /// Each block's top with the rows added up from 0, and how far the rows really are from that.
    base: Vec<f32>,
    shift: f32,
    /// The scroll content's top in the window, as last laid out.
    content_y: f32,
    /// The rows' left edge in the window, as last laid out.
    left: f32,
    /// Each top-level block's first source line, and the note's line count.
    pub starts: Vec<usize>,
    pub lines: usize,
    /// The writer's text field in the window as last laid out: its top and its height.
    field: [f32; 2],
    /// The outline panel's rows, and the entries of the shelf's outline under the active tab
    /// (SB-29), when they show.
    pub outline: Marks,
    pub shelf: Marks,
    /// Bumped whenever `outline` is cleared outside its memoized builder so the memo rebuilds
    /// fresh `Live` colour handles (`LIVEPACE`).
    pub outline_gen: u64,
    /// A trip waiting for its row to be laid out, to land by where the row is.
    pending: Option<Pending>,
    /// A trip into a note whose page isn't mapped yet (a `[[note#Heading]]` link): the block's
    /// key, whether it travels, and when it was asked, on the clock.
    later: Option<(String, bool, f64)>,
}

/// A trip to a row that was not laid out when it started (RD-24, RD-25, RD-60).
struct Pending {
    key: String,
    how: Arrive,
    /// When it started, on the clock: it gives up after `PENDING` seconds.
    since: f64,
}

enum Arrive {
    /// Put the row `at` points under the view's top, at once.
    Jump { at: f32 },
    /// A long trip's cut, placed by the map's estimate: once the row is laid out, anchor the cut
    /// to 0.8 of a view short of the row and glide the rest.
    Cut { gap: f32 },
    /// Glide the block's top to 20 points under the view's top; `to` is the offset asked for
    /// last.
    Glide { to: f32 },
}

/// What a row laid out asks of the scroll viewport.
pub enum Arrival {
    Key(f32),
    /// Anchor the row `at` points under the view's top, then glide to `to`.
    CutKey(f32, f32),
    Glide(f32),
}

/// How long a trip waits for its row, in seconds.
const PENDING: f64 = 0.6;

/// An outline's rows: each heading's block and its row, the row current above the first, each
/// row's colours, and the row marked now.
#[derive(Default)]
pub struct Marks {
    pub heads: Vec<(usize, Option<usize>)>,
    pub first_row: Option<usize>,
    pub marks: Vec<Mark>,
    pub marked: Option<usize>,
}

impl Marks {
    pub fn clear(&mut self) {
        self.heads.clear();
        self.marks.clear();
        self.marked = None;
    }

    /// Marks `row`, and no other, through the rows' live colours.
    fn mark(&mut self, row: Option<usize>) {
        if row == self.marked {
            return;
        }
        for (n, m) in self.marks.iter().enumerate() {
            let [fill, ink] = if Some(n) == row { m.on } else { m.off };
            m.fill.set(fill);
            m.ink.set(ink);
        }
        self.marked = row;
    }
}

/// An outline row's live colours, [fill, text], and their values when current and not.
pub struct Mark {
    pub fill: Live<Color>,
    pub ink: Live<Color>,
    /// Fill and ink when the row is current, and when it is not.
    pub on: [Color; 2],
    pub off: [Color; 2],
}

impl PageMap {
    /// The note's blocks: their row keys (built only when the note changes), the gap above
    /// each (built only when the note or body size changes), and the list's estimate for a row
    /// not yet laid out. A key that leaves the page forgets its height, as the list does.
    pub fn set_rows(&mut self, note: Option<u64>, body_size: f32, keys: impl FnOnce() -> Vec<String>, gaps: impl FnOnce() -> Vec<f32>, estimate: f32) {
        let mut changed = false;
        let note_changed = note != self.note || self.note.is_none();
        if note_changed {
            self.note = note;
            self.keys = keys();
            self.index = self.keys.iter().enumerate().map(|(i, k)| (k.clone(), i)).collect();
            let index = &self.index;
            self.heights.retain(|k, _| index.contains_key(k));
            changed = true;
        }
        let size_bits = body_size.to_bits();
        if note_changed || size_bits != self.gaps_size || estimate != self.estimate {
            self.gaps = Rc::new(gaps());
            self.gaps_size = size_bits;
            self.estimate = estimate;
            changed = true;
        }
        if changed {
            self.join();
        }
    }

    /// Cached per-block top gaps computed for the current note and body size (`COLDPACE`).
    pub fn gaps(&self) -> Rc<Vec<f32>> {
        self.gaps.clone()
    }

    /// Updates `starts` only when `note` changed (`LIVEPACE`).
    pub fn set_starts(&mut self, note: Option<u64>, blocks: &[crate::blocks::Block]) {
        if note != self.starts_note || self.starts_note.is_none() {
            self.starts_note = note;
            self.starts.clear();
            self.starts.extend(blocks.iter().map(|b| b.lines.start));
        }
    }

    /// Clears `starts` when leaving preview mode.
    pub fn clear_starts(&mut self) {
        self.starts_note = None;
        self.starts.clear();
    }

    /// Clears the outline's live marks and bumps `outline_gen` so the memoized outline rebuilds
    /// fresh live handles on next mount.
    pub fn clear_outline(&mut self) {
        if !self.outline.marks.is_empty() || !self.outline.heads.is_empty() {
            self.outline.clear();
            self.outline_gen = self.outline_gen.wrapping_add(1);
        }
    }

    /// The scroll content laid out with its top at window `y`.
    pub fn content_laid_out(&mut self, y: f32) {
        self.content_y = y;
    }

    /// The writer's text field laid out at window `y`, `h` points tall. Whether it moved.
    pub fn field_laid_out(&mut self, y: f32, h: f32) -> bool {
        let moved = self.field != [y, h];
        self.field = [y, h];
        moved
    }

    /// Row `key` laid out at window `x`, `y`, `h` points tall. Whether that moved any block.
    pub fn row_laid_out(&mut self, key: &str, x: f32, y: f32, h: f32) -> bool {
        let Some(&i) = self.index.get(key) else { return false };
        self.left = x;
        let mut moved = false;
        if self.heights.get(key) != Some(&h) {
            self.heights.insert(key.to_owned(), h);
            self.join();
            moved = true;
        }
        let row = self.base[i] - self.gaps.get(i).copied().unwrap_or(0.0);
        let shift = y - self.content_y - row;
        if (shift - self.shift).abs() > 0.25 {
            self.shift = shift;
            moved = true;
        }
        moved
    }

    fn join(&mut self) {
        let mut y = 0.0;
        self.base.clear();
        for (i, k) in self.keys.iter().enumerate() {
            self.base.push(y + self.gaps.get(i).copied().unwrap_or(0.0));
            y += self.heights.get(k).copied().unwrap_or(self.estimate);
        }
    }

    /// Block `i`'s top in the scroll content.
    pub fn block_top(&self, i: usize) -> Option<f32> {
        self.base.get(i).map(|t| t + self.shift)
    }

    /// Where the keyboard opens block `i`'s menu, in the window, with the page scrolled to
    /// `offset`: at the text's left edge, below the block's first line still in view.
    pub fn menu_at(&self, i: usize, offset: f32, line: f32) -> Option<(f32, f32)> {
        let top = self.block_top(i)?.max(offset);
        Some((self.left, self.content_y + top + line))
    }

    /// The map covers `blocks` blocks: right after a switch it may still hold the last note's
    /// page (RD-04).
    pub fn covers(&self, blocks: usize) -> bool {
        self.base.len() == blocks
    }

    /// Block `i`'s height, its gap above left out.
    fn height(&self, i: usize) -> f32 {
        let row = self.keys.get(i).and_then(|k| self.heights.get(k)).copied().unwrap_or(self.estimate);
        row - self.gaps.get(i).copied().unwrap_or(0.0)
    }

    /// Waits for row `key` to be laid out, then arrives `how`.
    fn wait(&mut self, key: String, how: Arrive, now: f64) {
        self.pending = Some(Pending { key, how, since: now });
    }

    /// Row `key` laid out with the view at `[offset, max, ..]`: what a trip waiting for it asks.
    pub fn arrive(&mut self, key: &str, [offset, max, vh, _]: [f32; 4], now: f64) -> Option<Arrival> {
        let p = self.pending.as_ref()?;
        if now - p.since > PENDING {
            self.pending = None;
            return None;
        }
        if p.key != key {
            return None;
        }
        let top = self.index.get(key).and_then(|&i| self.block_top(i))?;
        let p = self.pending.as_mut()?;
        match &mut p.how {
            Arrive::Jump { at } => {
                let at = *at;
                self.pending = None;
                Some(Arrival::Key(at))
            }
            Arrive::Cut { gap } => {
                let gap = *gap;
                let want = (top - 20.0).clamp(0.0, max.max(0.0));
                p.how = Arrive::Glide { to: want };
                if (want - offset).abs() > 0.8 * vh {
                    let at = 20.0 - gap + (want - offset).signum() * 0.8 * vh;
                    Some(Arrival::CutKey(at, want))
                } else {
                    Some(Arrival::Glide(want))
                }
            }
            Arrive::Glide { to } => {
                let want = (top - 20.0).clamp(0.0, max.max(0.0));
                if (want - *to).abs() < 0.5 {
                    self.pending = None;
                    return None;
                }
                *to = want;
                Some(Arrival::Glide(want))
            }
        }
    }

    /// The last block whose top is at or above 21 points under the viewport's top, at
    /// `offset`.
    pub fn top(&self, offset: f32) -> usize {
        let y = offset + 21.0;
        self.base.partition_point(|&t| t + self.shift <= y).saturating_sub(1)
    }

    /// The scan line in scroll-content coordinates for outline selection at `[offset, max, vh]`:
    /// 100 pt below the viewport top while more than one screen remains, sweeping smoothly to
    /// the viewport bottom over the final screen so headings near the end of the note are reached.
    fn scan_y(offset: f32, max: f32, vh: f32) -> f32 {
        if max <= 0.5 || offset <= 0.5 {
            return offset + 100.0;
        }
        if max - offset <= 1.0 {
            return offset + vh;
        }
        let last = vh.min(max);
        let left = max - offset;
        if last > 0.0 && left < last {
            let t = (1.0 - left / last).clamp(0.0, 1.0);
            offset + 100.0 + (vh - 100.0).max(0.0) * t
        } else {
            offset + 100.0
        }
    }

    /// Heading `key`'s top in scroll-content coordinates: block index in preview, source line
    /// index in source mode.
    fn heading_y(&self, key: usize) -> Option<f32> {
        if self.reading {
            self.block_top(key)
        } else if self.writing {
            let [fy, fh] = self.field;
            if fh <= 0.0 || self.lines == 0 {
                return None;
            }
            let top = fy - self.content_y;
            Some(top + (key as f32 / self.lines as f32) * fh)
        } else {
            None
        }
    }

    /// The row of outline `m` current at scroll `now` (`[offset, max, vh, _]`): the last heading
    /// whose top is at or above `scan_y`.
    pub fn head_row(&self, m: &Marks, [offset, max, vh, _]: [f32; 4]) -> Option<usize> {
        let y = if self.reading {
            Self::scan_y(offset, max, vh)
        } else if self.writing {
            let [fy, fh] = self.field;
            if fh <= 0.0 || self.lines == 0 {
                return m.first_row;
            }
            let top = fy - self.content_y;
            let end = (top + fh - vh).clamp(0.0, max.max(0.0));
            if end > 0.5 && offset >= end - 1.0 {
                top + fh
            } else {
                let eff_max = if end > 0.5 { end } else { max };
                Self::scan_y(offset.min(eff_max), eff_max, vh)
            }
        } else {
            return m.first_row;
        };
        m.heads.iter().rev().find(|(k, _)| self.heading_y(*k).is_some_and(|t| t <= y)).map_or(m.first_row, |(_, row)| *row)
    }

    /// The row of outline `m` current at source `line` (when `m.heads` stores `(h.line, row)`).
    pub fn head_row_line(m: &Marks, line: usize) -> Option<usize> {
        m.heads.iter().rev().find(|(l, _)| *l <= line).map_or(m.first_row, |(_, row)| *row)
    }

    /// The outline highlight and the reading progress line (RD-38) at the scroll `now`
    /// ([offset, max, height, width]), without a view run (VER-32).
    pub fn follow(&mut self, now: [f32; 4], by_hand: bool, bar: &Live<[f32; 4]>) {
        let k = if self.reading {
            self.mark(now);
            self.progress(now)
        } else {
            if self.writing && (by_hand || !self.source_from_caret) {
                if by_hand {
                    self.source_from_caret = false;
                }
                self.mark(now);
            }
            self.source_progress(now)
        };
        bar.set([0.0, 0.0, now[3] * k.clamp(0.0, 1.0), 2.0]);
    }

    /// Moves both outlines' highlights to the rows current at scroll `now`, without a view run.
    pub fn mark(&mut self, now: [f32; 4]) {
        let rows = [self.head_row(&self.outline, now), self.head_row(&self.shelf, now)];
        self.outline.mark(rows[0]);
        self.shelf.mark(rows[1]);
    }

    /// Moves both outlines' highlights to the rows at source `line`, without a view run.
    pub fn mark_line(&mut self, line: usize) {
        let rows = [Self::head_row_line(&self.outline, line), Self::head_row_line(&self.shelf, line)];
        self.outline.mark(rows[0]);
        self.shelf.mark(rows[1]);
    }

    /// The reading progress (RD-38) at the scroll `[offset, max, height, _]`.
    pub fn progress(&self, [offset, max, vh, _]: [f32; 4]) -> f32 {
        let line = self.starts.get(self.top(offset)).copied().unwrap_or(0);
        progress(line, self.lines, offset, max, vh)
    }

    /// The writer's progress, in the reader's measure (WR-178, RD-38): the line at the view's
    /// top over the line count, full once the text's end is in view. The field reports no
    /// line positions, so the line is its share of the field's height.
    pub fn source_progress(&self, [offset, max, vh, _]: [f32; 4]) -> f32 {
        let [y, h] = self.field;
        let top = y - self.content_y;
        let end = (top + h - vh).clamp(0.0, max.max(0.0));
        let line = if h > 0.0 { (self.lines as f32 * ((offset + 21.0 - top) / h).clamp(0.0, 1.0)) as usize } else { 0 };
        progress(line, self.lines, offset, end, vh)
    }
}

type FindCache = (String, crate::md::FindOpts, Result<Rc<crate::md::FindMatcher>, String>);

pub struct Find {
    pub open: bool,
    pub q: TextEdit,
    /// The query the matches are for: the bar's text once the search has run (RD-56).
    pub searched: String,
    /// When the search runs, on the clock, while one waits.
    pub due: Option<f64>,
    /// The current match, an index into `blocks::find_all`.
    pub cur: usize,
    /// Case-sensitive (`Aa`), whole-word (`W`), and regular-expression (`.*`) toggles.
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
    /// Whether the Source-mode Replace row is expanded inside the find bar (`Ctrl+H`).
    pub replace_open: bool,
    pub replace: TextEdit,
    /// Cached compiled matcher for `(searched, opts)` so regexes compile once per change.
    cache: RefCell<Option<FindCache>>,
}

/// Find bar result state, separating empty, debounced-pending, invalid-regex, settled zero-match,
/// and matched queries so fast Tab never skips valid Preview matches during debounce (`FINDSTATE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindState {
    Empty,
    Pending,
    Invalid,
    NoMatches,
    Matches(usize),
}

// ---------- The numbers ----------

/// Three body lines (RD-20): round(B × 1.6 × 3), 67 px at 14 px.
pub fn line_step(b: f32) -> f32 {
    r(b * 1.6 * 3.0)
}

/// A view less 80 px of context, at least a line step (RD-21).
pub fn page_step(b: f32, vh: f32) -> f32 {
    line_step(b).max(vh - 80.0)
}

/// Where a key scroll starts: where the running glide is heading, else where the view is
/// (RD-22).
pub fn glide_from(offset: f32, glide: Option<(f32, f64)>, now: f64) -> f32 {
    match glide {
        Some((to, at)) if now - at < KEY_GLIDE => to,
        _ => offset,
    }
}

/// Reading progress (RD-38): the top block's source line over the line count, eased the rest
/// of the way to 1 over the last screen, or over the whole scroll of a page shorter than two
/// screens. 0 at the very top.
pub fn progress(top_line: usize, lines: usize, offset: f32, max: f32, vh: f32) -> f32 {
    if offset <= 0.5 || lines == 0 {
        return 0.0;
    }
    if max - offset <= 0.5 {
        return 1.0;
    }
    let base = (top_line as f32 / lines as f32).clamp(0.0, 1.0);
    // A page shorter than two views eases over all of its scroll, so its top still reads 0.
    let last = vh.min(max);
    let left = max - offset;
    if last > 0.0 && left < last { base + (1.0 - base) * (1.0 - left / last) } else { base }
}

/// The first match at or below the top block, else the first (RD-57).
pub fn first_match(matches: &[Match], top: usize) -> usize {
    matches.iter().position(|m| m.block >= top).unwrap_or(0)
}

/// The next or previous of `n`, wrapping at both ends (RD-58).
pub fn step(cur: usize, n: usize, forward: bool) -> usize {
    if n == 0 {
        0
    } else if forward {
        (cur + 1) % n
    } else {
        (cur + n - 1) % n
    }
}

/// Where a link in the page goes (RD-62 to RD-66).
#[derive(Debug, PartialEq)]
pub enum Target {
    /// A heading or footnote in this note.
    Anchor(String),
    /// A web page or mail address, for the system.
    Web(String),
    /// A Markdown file: a note path relative to the notes folder when it is in it, with the
    /// fragment.
    Note(String, Option<String>),
    /// Any other local file, by absolute path, for the system's default app.
    File(std::path::PathBuf),
    /// A scheme the reader does not hand on.
    None,
}

const MD_EXT: [&str; 5] = ["md", "markdown", "mdown", "mkd", "mdx"];

/// `url`, from a note at `note` (relative to `root`).
pub fn target(url: &str, root: &std::path::Path, note: &str) -> Target {
    let url = url.trim();
    if let Some(f) = url.strip_prefix('#') {
        return Target::Anchor(f.to_string());
    }
    if let Some((scheme, _)) = url.split_once(':')
        && scheme.len() > 1
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    {
        let s = scheme.to_ascii_lowercase();
        return if matches!(s.as_str(), "http" | "https" | "mailto" | "ftp") { Target::Web(url.to_string()) } else { Target::None };
    }
    let (path, frag) = match url.split_once('#') {
        Some((p, f)) => (p, Some(f.to_string()).filter(|f| !f.is_empty())),
        None => (url, None),
    };
    let path = crate::md::percent_decode(path);
    if path.is_empty() {
        return frag.map_or(Target::None, Target::Anchor);
    }
    let abs = if let Some(rest) = path.strip_prefix("~/") {
        std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default().join(rest)
    } else if path.starts_with('/') {
        std::path::PathBuf::from(&path)
    } else {
        root.join(crate::md::dir(note)).join(&path)
    };
    let abs = normalize(&abs);
    let is_md = abs.extension().and_then(|e| e.to_str()).is_some_and(|e| MD_EXT.iter().any(|m| m.eq_ignore_ascii_case(e)));
    match abs.strip_prefix(normalize(root)) {
        Ok(rel) if is_md => {
            let rel = rel.to_string_lossy().replace('\\', "/");
            if rel == note { frag.map_or(Target::None, Target::Anchor) } else { Target::Note(rel, frag) }
        }
        _ => Target::File(abs),
    }
}

/// `a/b/../c` as `a/c`, without touching the disk.
fn normalize(p: &std::path::Path) -> std::path::PathBuf {
    let mut out = std::path::PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// The source lines `lines` of `text`, as written.
pub fn source_lines(text: &str, lines: std::ops::Range<usize>) -> String {
    text.split('\n').skip(lines.start).take(lines.len()).collect::<Vec<_>>().join("\n")
}

impl App {
    /// The active note's blocks, parsed once per `TextKey` (`LIVEPACE`).
    pub fn doc(&self) -> Rc<Doc> {
        let key = self.active_text_key();
        let mut cache = self.reader.doc.borrow_mut();
        if let Some((k, _, d)) = &*cache
            && k.matches(key)
        {
            return d.clone();
        }
        let d = Rc::new(blocks::build(self.active_text()));
        let ver = self.reader.doc_ver.get().wrapping_add(1).max(1);
        self.reader.doc_ver.set(ver);
        *cache = Some((key.to_owned(), ver, d.clone()));
        d
    }

    /// The version of the text `doc_of(view)` was parsed from.
    pub fn doc_hash_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> Option<u64> {
        match view {
            None | Some(crate::note_view::NoteViewSpec { id: crate::note_view::ViewId::Primary, .. }) => self.doc_hash(),
            Some(_) => Some(crate::note_view::text_hash(self.text_of(view))),
        }
    }

    /// The version of the text `doc` was parsed from: it names the blocks' version.
    pub fn doc_hash(&self) -> Option<u64> {
        self.reader.doc.borrow().as_ref().map(|(_, v, _)| *v)
    }

    /// The index of the top-level block at the top of the view.
    pub fn top(&self) -> usize {
        self.reader.map.borrow().top(self.reader.scroll.get()[0])
    }

    pub fn wide(&self) -> bool {
        self.reader.wide.unwrap_or(self.settings().width != "readable")
    }

    pub fn toggle_wide(&mut self) {
        self.reader.wide = Some(!self.wide());
    }

    /// Active Preview reading layout (`Default` or `Typeset`) for `view` (`None` = `Primary`).
    pub fn preview_layout_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> crate::front_matter::PreviewLayout {
        if let Some(sp) = view {
            return sp.preview_layout(self.text_of(view));
        }
        if let Some(crate::note_view::ViewLayout::Preview(l)) = self.active_layout_override {
            return l;
        }
        self.preview_layout()
    }

    /// Active Preview reading layout (`Default` or `Typeset`), read from `preview-layout` front matter.
    pub fn preview_layout(&self) -> crate::front_matter::PreviewLayout {
        if !self.has_active_note() || self.active_locked() {
            return crate::front_matter::PreviewLayout::Default;
        }
        crate::front_matter::preview_layout_of(self.active_text())
    }

    /// Updates `preview-layout` in the active note's front matter as one shared undo step and
    /// closes the layout picker.
    pub fn preview_set_layout(&mut self, layout: crate::front_matter::PreviewLayout, tx: &mut Tx) {
        if !self.has_active_note() || self.active_locked() {
            return;
        }
        if let Some(rel) = self.active.clone() {
            let old = self.active_text().to_string();
            if let Some(updated) = crate::front_matter::preview_layout_rewrite(&old, layout) {
                self.splice_note(&rel, 0..old.len(), &updated);
            }
        }
        if self.layer_is(crate::layer::Kind::Layouts) {
            self.close_layer(tx);
        }
    }

    pub(crate) fn b(&self) -> f32 {
        self.settings().size as f32
    }

    /// Stable element key for Preview block `i` of `doc`, reading reconciled row keys for the
    /// current document version so unchanged siblings never shift keys and edited blocks resize in
    /// place (`P-PRV-02`).
    pub fn row_key_of(&self, view: Option<&crate::note_view::NoteViewSpec>, doc: &Doc, i: usize) -> String {
        if let Some((ver, keys)) = &self.reader_of(view).row_keys
            && Some(*ver) == self.doc_hash_of(view)
            && let Some(k) = keys.get(i)
        {
            return k.clone();
        }
        doc.blocks.get(i).map_or_else(String::new, block_key)
    }

    pub fn row_key(&self, doc: &Doc, i: usize) -> String {
        self.row_key_of(None, doc, i)
    }

    /// Snapshot of every current Preview row key for `doc`.
    pub(crate) fn snapshot_row_keys(&self, doc: &Doc) -> Vec<String> {
        (0..doc.blocks.len()).map(|i| self.row_key(doc, i)).collect()
    }

    /// Reconciles Preview row keys from `(old_doc, old_keys)` to the current `self.doc()`,
    /// storing the resulting unique key vector on `self.reader.row_keys` and anchoring the edited
    /// block's top edge via `tx.keep_on_screen` (`P-PRV-02`).
    pub(crate) fn reconcile_preview_keys(
        &mut self,
        old_doc: &Doc,
        old_keys: &[String],
        edited_lines: Option<(std::ops::Range<usize>, std::ops::Range<usize>)>,
        tx: &mut Tx,
    ) {
        let new_doc = self.doc();
        let Some(ver) = self.doc_hash() else { return };
        let top_block = self.top();
        let rec = reconcile_block_keys(
            &old_doc.blocks,
            old_keys,
            &new_doc.blocks,
            edited_lines,
            top_block,
            &mut self.reader.row_key_gen,
        );
        self.reader.row_keys = Some((ver, rec.keys));
        if let Some(anchor) = rec.anchor_key {
            tx.keep_on_screen(anchor);
        }
    }

    /// Carries the active Preview row-key table forward across a same-structure edit (such as a
    /// task checkbox toggle) so previously reconciled keys stay stable.
    pub(crate) fn carry_preview_row_keys(&mut self, old_len: usize) {
        let Some((_, keys)) = self.reader.row_keys.take() else { return };
        let new_doc = self.doc();
        if new_doc.blocks.len() == old_len
            && keys.len() == old_len
            && let Some(ver) = self.doc_hash()
        {
            self.reader.row_keys = Some((ver, keys));
        }
    }

    /// A key scroll by `dy`, gliding from where the last one is heading (RD-20 to RD-22).
    pub fn scroll_by(&mut self, dy: f32, tx: &mut Tx) {
        self.close_bloom_instant();
        let [offset, max, ..] = self.reader.scroll.get();
        let now = self.now.get();
        let to = (glide_from(offset, self.reader.glide, now) + dy).clamp(0.0, max.max(0.0));
        self.reader.glide = Some((to, now));
        let sk = self.vk(SCROLL);
        if crate::motion::reduced() {
            tx.scroll_to_instant(sk, 0.0, to);
        } else {
            tx.scroll_to_with(sk, 0.0, to, Spring::new(0.16, 0.0));
        }
        tx.live_only();
    }

    pub fn scroll_lines(&mut self, down: bool, tx: &mut Tx) {
        let d = line_step(self.b());
        self.scroll_by(if down { d } else { -d }, tx);
    }

    pub fn scroll_page(&mut self, down: bool, tx: &mut Tx) {
        let d = page_step(self.b(), self.reader.scroll.get()[2]);
        self.scroll_by(if down { d } else { -d }, tx);
    }

    /// A long trip (RD-24): past 1.5 views it cuts to 0.8 of a view short, then glides.
    pub fn travel(&mut self, to: f32, tx: &mut Tx) {
        self.travel_inner(to, true, tx);
    }

    pub(crate) fn travel_commit(&mut self, to: f32, tx: &mut Tx) {
        self.travel_inner(to, false, tx);
    }

    fn travel_inner(&mut self, to: f32, live_only: bool, tx: &mut Tx) {
        self.close_bloom_instant();
        let [offset, max, vh, _] = self.reader.scroll.get();
        let to = to.clamp(0.0, max.max(0.0));
        self.reader.glide = None;
        let sk = self.vk(SCROLL);
        if crate::motion::reduced() {
            tx.scroll_to_instant(sk, 0.0, to);
        } else {
            if (to - offset).abs() > 1.5 * vh {
                tx.scroll_to_instant(sk.clone(), 0.0, if to > offset { to - 0.8 * vh } else { to + 0.8 * vh });
            }
            tx.scroll_to_with(sk, 0.0, to, Spring::new(0.24, 0.0));
        }
        if live_only {
            tx.live_only();
        }
    }

    pub fn scroll_top(&mut self, tx: &mut Tx) {
        self.travel(0.0, tx);
    }

    pub fn scroll_bottom(&mut self, tx: &mut Tx) {
        let max = self.reader.scroll.get()[1];
        self.travel(max, tx);
    }

    /// Travels to the block whose first line is `line` (RD-24, RD-25, RD-49).
    pub fn jump_block(&mut self, line: usize, tx: &mut Tx) {
        let doc = self.doc();
        self.expand_code_for_line(&doc, line);
        if let Some(i) = self.block_at_line(line) {
            self.land(i, true, tx);
        }
    }

    /// Defers landing on `line` until the preview page's rows lay out (used when switching from
    /// a non-note tab such as the Attachments Gallery Tab where `doc-scroll` mounts on the next frame).
    pub(crate) fn jump_block_deferred(&mut self, line: usize) {
        let doc = self.doc();
        self.expand_code_for_line(&doc, line);
        if let Some(i) = self.block_at_line(line) {
            self.unfold_to_block(i);
            let key = self.row_key(&doc, i);
            let now = self.now.get();
            self.reader.map.borrow_mut().later = Some((key, true, now));
        }
    }

    /// Visible top-level section start lines in Preview mode (non-hidden headings, or `[0]` when
    /// the document has no headings), in document order, for Preview section Tab-through.
    pub fn preview_section_lines(&self) -> Vec<usize> {
        let doc = self.doc();
        let folds = self.page_folds();
        let secs: Vec<usize> = doc
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(i, bl)| {
                if folds.hidden.get(i) == Some(&true) {
                    return None;
                }
                matches!(bl.kind, crate::blocks::Kind::Heading { .. }).then_some(bl.lines.start)
            })
            .collect();
        if !secs.is_empty() {
            return secs;
        }
        doc.blocks.first().map(|bl| vec![bl.lines.start]).unwrap_or_default()
    }

    /// Steps Tab / Shift+Tab from Preview section at `cur_line` to the next or previous section
    /// (scrolling offscreen virtualized headings into view as needed). Returns `false` past the
    /// ends so Rune's Tab exits Preview cleanly to Outline or back to the top bar.
    pub fn preview_tab_section(&mut self, cur_line: usize, back: bool, tx: &mut Tx) -> bool {
        let secs = self.preview_section_lines();
        let Some(pos) = secs.iter().position(|&l| l == cur_line) else { return false };
        let target = if back {
            pos.checked_sub(1).and_then(|i| secs.get(i).copied())
        } else {
            secs.get(pos + 1).copied()
        };
        let Some(next_line) = target else { return false };
        // If a visible table or bloomable link (footnote citation or wikilink) sits between the
        // current section and the target section (or inside the current heading when stepping
        // forward), let Rune's native Tab walk into it instead of skipping past it.
        let (lo, hi) = if back { (next_line, cur_line) } else { (cur_line, next_line) };
        let doc = self.doc();
        let folds = self.page_folds();
        let has_stop_between = doc.blocks.iter().enumerate().any(|(i, bl)| {
            if folds.hidden.get(i) == Some(&true) {
                return false;
            }
            if bl.lines.start > lo && bl.lines.start < hi {
                matches!(bl.kind, blocks::Kind::Table(_) | blocks::Kind::Details { .. } | blocks::Kind::Code { .. })
                    || block_has_bloom_link(bl)
            } else if !back && bl.lines.start == cur_line {
                block_has_bloom_link(bl)
            } else {
                false
            }
        });
        if has_stop_between {
            return false;
        }
        let key = self.vk(&format!("preview-sec:{next_line}"));
        if let Some(i) = self.block_at_line(next_line) {
            self.land(i, false, tx);
        }
        tx.focus(key.clone(), true);
        tx.scroll_into_view_in(self.vk(SCROLL), key);
        true
    }

    /// The last block starting at or before `line`.
    pub(crate) fn block_at_line(&self, line: usize) -> Option<usize> {
        self.doc().blocks.iter().rposition(|b| b.lines.start <= line)
    }

    /// Puts block `i` 20 px under the top (RD-25), at once or, when `travel`, as a long jump
    /// travels (RD-24): past 1.5 views it cuts to 0.8 of a view short, then glides 240 ms. A row
    /// near the view is laid out, so its top in the page map is where it is. A row far from it
    /// may not be, so the trip starts from the map's estimate and lands again once the row lays
    /// out (`App::row_laid_out`): a long trip's cut is placed again a frame later, by the row.
    pub(crate) fn land(&mut self, i: usize, travel: bool, tx: &mut Tx) {
        self.close_bloom_instant();
        self.unfold_to_block(i);
        let doc = self.doc();
        let Some(b) = doc.blocks.get(i) else { return };
        let gap = crate::page::gap(self.b(), i.checked_sub(1).map(|p| crate::page::rk(&doc.blocks[p].kind)), crate::page::rk(&b.kind));
        let key = self.row_key(&doc, i);
        self.reader.glide = None;
        let [offset, max, vh, _] = self.reader.scroll.get();
        let now = self.now.get();
        let mut map = self.reader.map.borrow_mut();
        // Right after a switch the map may still hold the last note's page (RD-04): the trip
        // starts once the new page's first rows are laid out.
        let Some(top) = map.block_top(i).filter(|_| map.covers(doc.blocks.len()) && map.index.contains_key(&key)) else {
            map.later = Some((key, travel, now));
            return;
        };
        let to = (top - 20.0).clamp(0.0, max.max(0.0));
        let near = top > offset - vh && top < offset + 2.0 * vh;
        let sk = self.vk(SCROLL);
        if !travel {
            if near {
                return tx.scroll_key_to(self.vk(&key), 20.0 - gap);
            }
            tx.scroll_to_instant(sk, 0.0, to);
            return map.wait(key, Arrive::Jump { at: 20.0 - gap }, now);
        }
        let far = (to - offset).abs() > 1.5 * vh;
        if far {
            tx.scroll_to_instant(sk.clone(), 0.0, if to > offset { to - 0.8 * vh } else { to + 0.8 * vh });
        }
        tx.scroll_to_with(sk, 0.0, to, Spring::new(0.24, 0.0));
        if !near {
            map.wait(key, if far { Arrive::Cut { gap } } else { Arrive::Glide { to } }, now);
        }
    }

    /// Brings the current find match into view (RD-60, adapted): a match whose block shows
    /// between 20% and 75% of the view's height, and above a toast's band while one shows,
    /// stays put, and any other goes where `App::place_match` puts it. A step (`glide`) glides; a
    /// search as you type jumps. A block far from the view may not be laid out, and the rows
    /// between may not have measured: the page jumps there in one move, held until they have.
    pub(crate) fn center_match(&mut self, glide: bool, tx: &mut Tx) {
        let m = self.find_matches();
        let doc = self.doc();
        let Some(hit) = m.get(self.reader.find.cur).copied() else { return };
        let i = hit.block;
        self.unfold_to_block(i);
        let just_expanded = self.expand_code_for_match(&doc, hit);
        let Some(b) = doc.blocks.get(i) else { return };
        let [offset, _, vh, _] = self.reader.scroll.get();
        let band = if self.foot_shows() { self.reader.reveal.band } else { 0.0 };
        let map = self.reader.map.borrow();
        let Some(top) = map.block_top(i).filter(|_| map.covers(doc.blocks.len())) else {
            drop(map);
            return self.reveal_match(glide);
        };
        let (y0, y1) = (top - offset, top - offset + map.height(i));
        if !just_expanded && y0 >= 0.2 * vh && y1 <= 0.75 * vh && y1 <= vh - band {
            // Its line is not reported, so the next match is not held by it.
            self.reader.reveal.find_line = None;
            return;
        }
        if top > offset - vh && top < offset + 2.0 * vh {
            drop(map);
            return self.reveal_match(glide);
        }
        // Rune's anchor goes where the list's estimates put the row, which mounts it, and places
        // the match's highlight again from its layout before the frame draws, centred by the
        // matched sub-block's rendered line height (including headings inside quotes). Preview's
        // `doc-scroll` starts strictly below `find_backing` whenever Find is open, so the match
        // roof inside `doc-scroll` is 0 (`FINDSTATE`, RD-104).
        drop(map);
        let roof = 0.0;
        let line_h = crate::page::match_line_with_lead(self.b(), b, hit.pid, self.settings().line_height.preview_lead());
        let to = crate::reveal::match_to(vh, line_h, roof, band);
        let n = self.reader.reveal.begin_match(self.now.get(), false, true, line_h);
        tx.scroll_key_to(format!("{}/{}", self.row_key(&doc, i), place_key(n)), to);
    }

    /// Brings the current match into view once it has laid out (`App::place_match`). Nothing
    /// scrolls before then, so the page makes one move, to one place.
    pub(crate) fn reveal_match(&mut self, glide: bool) {
        self.reader.reveal.begin_match(self.now.get(), glide, false, 0.0);
    }

    /// Places the current match once its highlight lays out (`crate::reveal::Reveal`).
    pub(crate) fn place_match(&mut self, n: u32, rect: [f32; 4], view: [f32; 4], roof: f32, band: f32, tx: &mut Tx) {
        let scroll_offset = self.reader.scroll.get()[0];
        let now = self.now.get();
        match self.reader.reveal.on_match_layout(n, rect, view, roof, band, scroll_offset, now) {
            crate::reveal::MatchAction::None => {}
            crate::reveal::MatchAction::Glide(to) => {
                // The step asked for a glide, though the layout's report comes in a commit of its own.
                tx.animated();
                tx.scroll_to(SCROLL, 0.0, to);
            }
            crate::reveal::MatchAction::Jump(to) => tx.scroll_to_instant(SCROLL, 0.0, to),
        }
    }

    /// The toast band laid out at window rect `[x, y, w, h]` (RD-104), routed into the unified
    /// reveal controller (`crate::reveal::Reveal`).
    pub(crate) fn band_laid_out(&mut self, rect: [f32; 4], caret: Option<[f32; 4]>, find_at: Option<[f32; 4]>, roof: f32, tx: &mut Tx) {
        let scroll = self.reader.scroll.get();
        let now = self.now.get();
        let typewriter = self.settings().typewriter_scroll;
        let has_find = self.find_query().is_some();
        tx.live_only();
        if self.reader.reveal.on_band_layout(rect, scroll, caret, find_at, roof, now, typewriter, has_find) {
            tx.wake_after(std::time::Duration::ZERO);
        }
    }

    /// Records an editor typing/caret key in the unified reveal controller so `follow_caret()` is
    /// not mistaken for a hand swipe and any deferred caret reveal glides smoothly above the band.
    pub(crate) fn note_editor_key(&mut self, tx: &mut Tx) {
        let writing_with_foot = self.writing() && self.foot_shows();
        let typewriter = self.settings().typewriter_scroll;
        if self.reader.reveal.on_editor_key(writing_with_foot, typewriter) {
            tx.wake_after(std::time::Duration::ZERO);
        }
    }

    /// Reveals the writer's caret smoothly above a visible foot band once layout reports its rect.
    pub(crate) fn reveal_caret(&mut self, seq: u32, caret: [f32; 4], view: [f32; 4], band: f32, tx: &mut Tx) {
        let scroll = self.reader.scroll.get();
        let now = self.now.get();
        let typewriter = self.settings().typewriter_scroll;
        let reduced = crate::motion::reduced();
        tx.live_only();
        match self.reader.reveal.on_caret_layout(seq, caret, view, band, scroll, now, typewriter, reduced) {
            crate::reveal::RevealAction::None | crate::reveal::RevealAction::Wake => {}
            crate::reveal::RevealAction::Glide(to) => {
                tx.animated();
                tx.scroll_to_with(SCROLL, 0.0, to, crate::reveal::REVEAL_SPRING);
            }
            crate::reveal::RevealAction::Instant(to) => tx.scroll_to_instant(SCROLL, 0.0, to),
        }
    }

    /// Runs once per frame before view commits: advances the unified reveal controller (pending
    /// band lifts, deferred caret-measure wakes, active glide settles, and gradual end-room release).
    pub(crate) fn poll_reveal(&mut self, tx: &mut Tx) -> bool {
        let foot = self.foot_shows();
        let now = self.now.get();
        let base = crate::page::end_room(matches!(self.mode, Mode::Source | Mode::Edit), self.view_h.get(), 0.0);
        let scroll_offset = self.reader.scroll.get()[0];
        let reduced = crate::motion::reduced();
        let (action, rebuild, wake) = self.reader.reveal.poll(foot, now, base, scroll_offset, reduced);
        match action {
            crate::reveal::RevealAction::None | crate::reveal::RevealAction::Wake => {}
            crate::reveal::RevealAction::Glide(to) => {
                tx.animated();
                tx.scroll_to_with(SCROLL, 0.0, to, crate::reveal::REVEAL_SPRING);
            }
            crate::reveal::RevealAction::Instant(to) => tx.scroll_to_instant(SCROLL, 0.0, to),
        }
        if wake {
            tx.wake_after(std::time::Duration::ZERO);
        }
        rebuild
    }

    /// The writer's text field laid out at window rect `[x, y, w, h]`: the progress line takes
    /// its place (WR-178).
    pub(crate) fn field_laid_out(&mut self, [_, y, _, h]: [f32; 4], tx: &mut Tx) {
        let now = self.reader.scroll.get();
        let mut map = self.reader.map.borrow_mut();
        if map.field_laid_out(y, h) {
            map.follow(now, false, &self.reader.bar);
        }
        tx.live_only();
    }

    /// Row `key` of the page laid out at window rect `[x, y, w, h]` (`ui/preview.rs`): the page
    /// map takes its height and place, and a trip waiting for the row lands by it.
    pub(crate) fn row_laid_out(&mut self, key: &str, [x, y, _, h]: [f32; 4], tx: &mut Tx) {
        let now = self.reader.scroll.get();
        let mut map = self.reader.map.borrow_mut();
        if map.row_laid_out(key, x, y, h) {
            map.follow(now, false, &self.reader.bar);
        }
        if let Some((k, travel, since)) = map.later.take() {
            match map.index.get(&k).copied() {
                Some(i) => {
                    drop(map);
                    return self.land(i, travel, tx);
                }
                None if self.now.get() - since < 2.0 => map.later = Some((k, travel, since)),
                None => {}
            }
        }
        let arrival = map.arrive(key, now, self.now.get());
        drop(map);
        let sk = self.vk(SCROLL);
        match arrival {
            Some(Arrival::Key(at)) => tx.scroll_key_to(self.vk(key), at),
            Some(Arrival::CutKey(at, to)) => {
                tx.scroll_key_to(self.vk(key), at);
                tx.scroll_to_with(sk, 0.0, to, Spring::new(0.24, 0.0));
            }
            Some(Arrival::Glide(to)) => tx.scroll_to_with(sk, 0.0, to, Spring::new(0.24, 0.0)),
            None => tx.live_only(),
        }
    }

    /// The inclusive span of top-level blocks touched by the active text selection.
    /// Works identically in `Primary` (`pb-...`) and mounted views (`cv:<id>:pb-...`,
    /// `peek:pb-...`, `beside:pb-...`, `S2`).
    pub(crate) fn selected_block_span(&self, doc: &Doc, tx: &Tx) -> Option<(usize, usize)> {
        self.selected_block_span_in(doc, None, tx)
    }

    /// Same as [`Self::selected_block_span`], optionally restricted to elements inside `view`.
    pub(crate) fn selected_block_span_in(
        &self,
        doc: &Doc,
        view: Option<&crate::note_view::ViewId>,
        tx: &Tx,
    ) -> Option<(usize, usize)> {
        let sel = tx.text_selection()?;
        let prefix = view.and_then(|v| match v {
            crate::note_view::ViewId::Primary => None,
            crate::note_view::ViewId::Card(cid) => Some(format!("cv:{cid}:")),
            crate::note_view::ViewId::Peek => Some("peek:".to_string()),
            crate::note_view::ViewId::Beside => Some("beside:".to_string()),
        });
        let mut first: Option<usize> = None;
        let mut last: Option<usize> = None;
        for t in sel.texts().iter().filter(|t| t.is_selected()) {
            let Some(k) = t.path().split('/').find_map(|seg| {
                if let Some(pre) = &prefix {
                    let rest = seg.strip_prefix(pre.as_str())?;
                    rest.starts_with("pb-").then_some(rest)
                } else {
                    let raw = seg.rsplit(':').next().unwrap_or(seg);
                    raw.starts_with("pb-").then_some(raw)
                }
            }) else {
                continue;
            };
            let Some(i) = (0..doc.blocks.len())
                .position(|i| self.row_key(doc, i) == k || doc.blocks.get(i).is_some_and(|b| block_key(b) == k))
            else {
                continue;
            };
            first = Some(first.map_or(i, |f| f.min(i)));
            last = Some(last.map_or(i, |l| l.max(i)));
        }
        first.zip(last)
    }

    /// The source lines of the selected block(s), else the block under the pointer, else the top
    /// block (RD-69, RD-100).
    fn block_here(&self, tx: &Tx) -> Option<std::ops::Range<usize>> {
        let doc = self.doc();
        if let Some((first, last)) = self.selected_block_span(&doc, tx) {
            return Some(doc.blocks[first].lines.start..doc.blocks[last].lines.end);
        }
        let b = match self.reader.hover {
            Some(l) => doc.blocks.iter().find(|b| b.lines.start == l),
            None => doc.blocks.get(self.top()),
        }?;
        Some(b.lines.clone())
    }

    pub fn copy_block(&mut self, line: usize, tx: &mut Tx) {
        let doc = self.doc();
        if let Some(b) = doc.blocks.iter().find(|b| b.lines.start == line) {
            tx.copy(source_lines(self.active_text(), b.lines.clone()));
            self.toast("Copied the block's Markdown", tx);
        }
    }

    /// The text a reader sees in the block at `line`, without its Markdown (RD-68).
    pub fn copy_block_text(&mut self, line: usize, tx: &mut Tx) {
        let doc = self.doc();
        if let Some(i) = doc.blocks.iter().position(|b| b.lines.start == line) {
            let text: Vec<&str> = doc.pieces.iter().filter(|p| p.block == i).map(|p| p.text.as_str()).collect();
            tx.copy(text.join("\n"));
            self.toast("Copied the block's text", tx);
        }
    }

    /// The edit sheet on the block at `line`, or on its section (RD-68, SHEET-001).
    pub fn edit_block_at(&mut self, line: usize, scope: crate::sheet::Scope, tx: &mut Tx) {
        self.open_sheet_at(Some(line), scope, tx);
    }

    /// The Menu key or Shift+F10 in the reader: the menu of the selected or hovered block, else
    /// of the block at the top of the view (RD-68), as a right-click on it opens it.
    pub fn block_menu_here(&mut self, tx: &mut Tx) {
        let Some(lines) = self.block_here(tx) else { return };
        let Some(i) = self.doc().blocks.iter().position(|b| b.lines.start == lines.start) else { return };
        let at = self.reader.map.borrow().menu_at(i, self.reader.scroll.get()[0], self.b() * self.settings().line_height.preview_lead());
        if let Some(at) = at {
            self.open_menu(crate::layer::MenuOf::Block(lines.start), at, tx);
        }
    }

    pub fn copy_block_here(&mut self, tx: &mut Tx) {
        if let Some(l) = self.block_here(tx) {
            tx.copy(source_lines(self.active_text(), l));
            self.toast("Copied the block's Markdown", tx);
        }
    }

    /// The heading `#`: the note's path in the folder and the slug (RD-71, BLK-16).
    pub fn copy_heading_link(&mut self, slug: &str, tx: &mut Tx) {
        let t = format!("{}#{slug}", self.active.clone().unwrap_or_default());
        tx.copy(t.clone());
        self.toast(&format!("Copied {t}"), tx);
    }

    /// A code block's Copy chip (BLK-51).
    pub fn copy_code(&mut self, code: &str, line: usize, tx: &mut Tx) {
        tx.copy(code.to_string());
        self.reader.copied = Some((line, self.now.get()));
        tx.wake_after(std::time::Duration::from_secs_f64(COPIED + 0.05));
        self.toast("Copied", tx);
    }

    /// Opens (or toggles closed) the `Copy ⌄` format menu (`Markdown`, `CSV`, `TSV`) for the table
    /// starting at source `line`, anchored at `at` (`P-PRV-04`).
    pub fn open_table_copy_menu(&mut self, line: usize, at: (f32, f32), tx: &mut Tx) {
        if self.menu().is_some_and(|m| matches!(m.of, crate::layer::MenuOf::TableCopy(l) if l == line)) {
            self.close_layer(tx);
            return;
        }
        self.open_menu(crate::layer::MenuOf::TableCopy(line), at, tx);
    }

    /// Copies the table starting at source `line` in `fmt` (`Markdown`, `CSV`, or `TSV`), updates
    /// the table's temporary Copied state, and shows a toast (`P-PRV-04`).
    pub fn copy_table(&mut self, line: usize, fmt: blocks::TableFormat, tx: &mut Tx) {
        let doc = self.doc();
        let Some((bl, tbl, is_top)) = blocks::find_table_at(&doc.blocks, line) else { return };
        let raw = (fmt == blocks::TableFormat::Markdown)
            .then(|| blocks::raw_table_markdown(self.active_text(), bl.lines.clone(), is_top))
            .flatten();
        let payload = tbl.serialize(fmt, raw.as_deref());
        tx.copy(payload);
        self.reader.copied = Some((line, self.now.get()));
        tx.wake_after(std::time::Duration::from_secs_f64(COPIED + 0.05));
        let msg = match fmt {
            blocks::TableFormat::Markdown => "Copied table as Markdown",
            blocks::TableFormat::Csv => "Copied table as CSV",
            blocks::TableFormat::Tsv => "Copied table as TSV",
        };
        self.toast(msg, tx);
    }

    /// Opens the expanded full-width scrollable table modal (`MiniCard`, `Layer::Table`) for the
    /// table starting at source `line` (`P-PRV-04`).
    pub fn open_table_modal(&mut self, line: usize, tx: &mut Tx) {
        let doc = self.doc();
        if blocks::find_table_at(&doc.blocks, line).is_none() {
            return;
        }
        self.open_layer(crate::layer::Layer::Table(crate::layer::ExpandedTable { line }), tx);
        tx.focus("table-modal-focus", false);
    }

    /// Opens the expanded zoomable Mermaid diagram modal (`MiniCard`, `Layer::Mermaid`) for the
    /// mermaid fence starting at source `line` (`P-MD-06`).
    pub fn open_mermaid_modal(&mut self, line: usize, tx: &mut Tx) {
        let doc = self.doc();
        if blocks::find_code_at(&doc.blocks, line)
            .is_none_or(|(_, lang, _)| !lang.trim().eq_ignore_ascii_case("mermaid"))
        {
            return;
        }
        self.open_layer(crate::layer::Layer::Mermaid(crate::layer::ExpandedMermaid { line, zoom: 1.0 }), tx);
        tx.focus("mermaid-modal-focus", false);
    }

    /// Adjusts the open Mermaid `MiniCard` modal's zoom by `delta`, clamped to `0.5..=3.0`.
    pub fn mermaid_modal_zoom(&mut self, delta: f32) {
        if let Some(crate::layer::Layer::Mermaid(em)) = self.layers.last_mut().map(|o| &mut o.layer) {
            em.zoom = ((em.zoom + delta) * 100.0).round() / 100.0;
            em.zoom = em.zoom.clamp(0.5, 3.0);
        }
    }

    /// Resets the open Mermaid `MiniCard` modal's zoom to `1.0`.
    pub fn mermaid_modal_zoom_reset(&mut self) {
        if let Some(crate::layer::Layer::Mermaid(em)) = self.layers.last_mut().map(|o| &mut o.layer) {
            em.zoom = 1.0;
        }
    }

    pub fn copy_all(&mut self, tx: &mut Tx) {
        if self.active.is_none() || self.active_locked() {
            return;
        }
        tx.copy(self.active_text().to_string());
        self.toast("Copied the whole note", tx);
    }

    /// Copies the note at `path` as plain Markdown (`Export › Markdown`, `P-MOT-02`).
    pub fn export_note_markdown(&mut self, path: &str, tx: &mut Tx) {
        let Some(md) = self.note_text(path).map(str::to_string) else {
            self.toast("Unlock note to export", tx);
            return;
        };
        tx.copy(md);
        self.toast("Exported Markdown", tx);
    }

    /// Renders the note at `path` as a standalone, self-contained HTML5 document themed with the
    /// active Quire palette and opens a Save dialog (`Export › HTML` and Command Palette
    /// `"Export as HTML…"`, `P-MD-05`).
    pub fn export_note_html(&mut self, path: &str, tx: &mut Tx) {
        let Some(html) = self.render_note_html_document(path, true) else {
            self.toast("Unlock note to export", tx);
            return;
        };
        let default_dir = self
            .vault
            .as_ref()
            .map(|v| {
                let d = crate::md::dir(path);
                if d.is_empty() { v.path.clone() } else { v.path.join(d) }
            })
            .unwrap_or_else(crate::store::documents_dir);
        let file_name = format!("{}.html", crate::md::base(path));
        let options = rune::FileDialogOptions {
            title: "Export as HTML".into(),
            directory: Some(default_dir),
            file_name: Some(file_name),
            ..Default::default()
        }
        .filter("HTML", &["html", "htm"]);
        tx.save_file(options, move |s: &mut App, result, tx| match result {
            Ok(Some(dest)) => {
                if let Err(e) = crate::vault::write_atomic(&dest, html.as_bytes()) {
                    s.notice = Some(format!("Could not export HTML: {e}"));
                } else {
                    s.toast("Exported HTML", tx);
                }
            }
            Ok(None) => {}
            Err(e) => s.notice = Some(format!("Could not show the save dialog: {e}")),
        });
    }

    /// Renders `path` to a standalone themed HTML document using `crate::export_html`.
    pub fn render_note_html_document(&self, path: &str, embed_images: bool) -> Option<String> {
        let md = self.note_text(path)?;
        let doc = if self.active.as_deref() == Some(path) {
            self.doc()
        } else {
            Rc::new(blocks::build(md))
        };
        let pal = self.palette(self.sys_dark.get());
        let set = self.settings();
        let prose_font = crate::theme::resolve_prose_font(&set.preview_font).name;
        let code_font = crate::theme::pick(&crate::theme::CODE_FONTS, &set.code_font).name;
        let vault_root = self.vault.as_ref().map(|v| v.path.as_path());
        let note_dir = crate::md::dir(path);
        let title = doc
            .blocks
            .iter()
            .find_map(|b| match &b.kind {
                blocks::Kind::FrontMatter { title, .. } if !title.is_empty() => Some(title.as_str()),
                blocks::Kind::Heading { level: 1, text, .. } if !text.is_empty() => Some(text.as_str()),
                _ => None,
            })
            .unwrap_or_else(|| crate::md::base(path));
        let opts = crate::export_html::ExportOpts {
            title,
            pal,
            prose_font,
            code_font,
            font_size: set.size,
            vault_root,
            note_dir,
            embed_images,
        };
        Some(crate::export_html::render_document(&doc, &opts))
    }

    /// Copies the current Source/Sheet selection (when non-empty) or else the whole active note as
    /// rich HTML + plain text fallback (`"Copy as rich text / HTML"`, `P-MD-05`).
    pub fn copy_selection_or_note_rich_html(&mut self, tx: &mut Tx) {
        let Some(path) = self.active.clone() else {
            return;
        };
        if self.active_locked() {
            self.toast("Unlock note to copy", tx);
            return;
        }
        let selected_md = if self.writing() {
            let e = self.target_edit();
            let (lo, hi) = (e.anchor.min(e.focus).min(e.text.len()), e.anchor.max(e.focus).min(e.text.len()));
            (lo < hi && e.text.is_char_boundary(lo) && e.text.is_char_boundary(hi))
                .then(|| e.text[lo..hi].to_string())
                .filter(|s| !s.trim().is_empty())
        } else {
            None
        };
        let doc = match &selected_md {
            Some(sel) => Rc::new(blocks::build(sel)),
            None => self.doc(),
        };
        let pal = self.palette(self.sys_dark.get());
        let set = self.settings();
        let prose_font = crate::theme::resolve_prose_font(&set.preview_font).name;
        let code_font = crate::theme::pick(&crate::theme::CODE_FONTS, &set.code_font).name;
        let vault_root = self.vault.as_ref().map(|v| v.path.as_path());
        let note_dir = crate::md::dir(&path);
        let opts = crate::export_html::ExportOpts {
            title: crate::md::base(&path),
            pal,
            prose_font,
            code_font,
            font_size: set.size,
            vault_root,
            note_dir,
            embed_images: false,
        };
        let html = crate::export_html::render_fragment(&doc, &opts);
        let plain = crate::export_html::plain_text(&doc);
        tx.copy_rich(rune::ClipboardContent::new(plain).with_html(html));
        self.toast("Copied as rich text / HTML", tx);
    }

    /// Copies the preview block starting at `line` as rich HTML + plain text fallback (`P-MD-05`).
    pub fn copy_block_html(&mut self, line: usize, tx: &mut Tx) {
        let Some(path) = self.active.clone() else {
            return;
        };
        if self.active_locked() {
            return;
        }
        let doc = self.doc();
        let Some(b) = doc.blocks.iter().find(|b| b.lines.start == line) else {
            return;
        };
        let pal = self.palette(self.sys_dark.get());
        let set = self.settings();
        let prose_font = crate::theme::resolve_prose_font(&set.preview_font).name;
        let code_font = crate::theme::pick(&crate::theme::CODE_FONTS, &set.code_font).name;
        let vault_root = self.vault.as_ref().map(|v| v.path.as_path());
        let note_dir = crate::md::dir(&path);
        let opts = crate::export_html::ExportOpts {
            title: crate::md::base(&path),
            pal,
            prose_font,
            code_font,
            font_size: set.size,
            vault_root,
            note_dir,
            embed_images: false,
        };
        let slice = std::slice::from_ref(b);
        let html = crate::export_html::render_blocks_fragment(slice, &opts);
        let plain = crate::export_html::plain_text_blocks(slice);
        tx.copy_rich(rune::ClipboardContent::new(plain).with_html(html));
        self.toast("Copied the block as HTML", tx);
    }

    pub fn select_all_preview(&mut self, tx: &mut Tx) {
        if self.mode != Mode::Preview || self.active.is_none() || self.active_locked() {
            return;
        }
        tx.select_all_text("preview");
    }

    pub fn copy_selection(&mut self, tx: &mut Tx) {
        if let Some(t) = tx.text_selection().map(|s| s.text().to_string()).filter(|t| !t.is_empty()) {
            tx.copy(t);
            self.toast("Copied", tx);
        }
    }

    pub fn toast(&mut self, msg: &str, tx: &mut Tx) {
        self.reader.toast = Some((msg.to_string(), self.now.get()));
        tx.wake_after(std::time::Duration::from_secs_f64(TOAST + 0.05));
    }

    /// A toast shows: a message, or a delete's Undo.
    pub(crate) fn toast_shows(&self) -> bool {
        self.deleted.is_some() || self.reader.toast.is_some()
    }

    /// A pill shows at the note area's foot: a toast or the notice (RD-104).
    pub(crate) fn foot_shows(&self) -> bool {
        self.toast_shows() || self.notice.is_some()
    }

    /// Clears a toast or mark whose time is up. True when something went.
    pub(crate) fn expire_reader(&mut self, t: f64) -> bool {
        let mut changed = false;
        if self.reader.toast.as_ref().is_some_and(|(_, at)| t - at >= TOAST) {
            self.reader.toast = None;
            changed = true;
        }
        if self.reader.copied.is_some_and(|(_, at)| t - at >= COPIED) {
            self.reader.copied = None;
            changed = true;
        }
        if self.reader.reloaded.is_some_and(|at| t - at >= RELOADED) {
            self.reader.reloaded = None;
            changed = true;
        }
        if self.reader.pending.as_ref().is_some_and(|(_, at)| t - at >= SEQ) {
            self.reader.pending = None;
        }
        changed
    }

    /// An outside change reached note `rel` (RD-14).
    pub(crate) fn note_reloaded(&mut self, rel: &str) {
        if self.active.as_deref() == Some(rel) {
            self.reader.reloaded = Some(self.now.get());
        }
    }

    /// Ctrl+R: read the note from disk off the main thread, through the watcher's inbox (RD-18).
    /// When on a canvas tab, reads the canvas and every clean note placed on it (or open in
    /// Peek / Open beside) so external changes refresh immediately on `Ctrl+R` too (`F1`).
    pub fn read_from_disk(&mut self) {
        if self.is_attachments_tab() {
            self.invalidate_attachments();
            return;
        }
        let (Some(a), Some(v), Some(w)) = (self.active.clone(), &self.vault, &self.watcher) else { return };
        let mut rels = Vec::new();
        if crate::canvas::is_canvas(&a) {
            rels.push(a.clone());
            let mut seen = std::collections::HashSet::new();
            let mut push_note = |rel: &str| {
                if crate::canvas_app::is_note_path(rel)
                    && !self.disk_sync.is_dirty(rel)
                    && seen.insert(rel.to_string())
                {
                    rels.push(rel.to_string());
                }
            };
            if let Some(p) = self.canvas.peek.as_ref() {
                push_note(&p.file);
            }
            if let Some(b) = self.canvas.beside.as_ref() {
                push_note(&b.file);
            }
            if let Some(doc) = self.canvas.doc.as_ref() {
                for n in &doc.nodes {
                    if let Some(rel) = n.file.as_deref() {
                        push_note(rel);
                    }
                }
            }
        } else {
            if self.disk_sync.is_dirty(&a) {
                return;
            }
            rels.push(a);
        }
        let root = v.path.clone();
        let inbox = w.inbox.clone();
        let waker = self.waker.clone();
        let _ = std::thread::Builder::new().name("quire-read".into()).spawn(move || {
            let mut loaded = Vec::new();
            for rel in rels {
                if let Ok(text) = std::fs::read_to_string(root.join(&rel)) {
                    loaded.push((rel, text));
                }
            }
            if !loaded.is_empty()
                && let Ok(mut box_) = inbox.lock()
            {
                box_.changed.extend(loaded);
                if let Some(wake) = waker {
                    wake();
                }
            }
        });
    }

    // ---------- Find ----------

    /// Whether opening Find inserts an in-flow `find_backing` header slot above the viewport
    /// (`SurfaceKind::Page` layouts with `supports_find`: Preview, Attachments, toolbar-hidden Source / zen).
    fn has_find_slot(&self) -> bool {
        let Some(layout) = self.active_layout() else {
            return false;
        };
        let sp = layout.spec();
        if sp.surface != crate::layout::SurfaceKind::Page || !sp.supports_find {
            return false;
        }
        if layout.is_file() && self.active_locked() {
            return false;
        }
        let shows_toolbar = !self.focus && matches!(layout, crate::layout::Layout::File(Mode::Source | Mode::Edit)) && self.settings().toolbar;
        !shows_toolbar
    }

    /// Total height of the top Find header slot for `self`'s current note-area width, used by
    /// scroll-anchor compensation when toggling Find open or closed (`FINDSTATE`).
    pub(crate) fn find_slot_h(&self) -> f32 {
        let width = self.reader.scroll.get()[3];
        let doc_w = if width > 0.0 {
            width
        } else {
            let (left, right) = self.docked();
            self.view_w.get()
                - if left { crate::page::SIDEBAR_DOCKED_W } else { 0.0 }
                - if right { crate::page::OUTLINE_W } else { 0.0 }
        };
        crate::page::find_slot_h_for_width(doc_w, crate::app::SIDEBAR_DOCK_W)
            + if self.show_replace_row() { crate::page::FIND_REPLACE_H } else { 0.0 }
            + if self.find_error().is_some() { crate::page::FIND_ERR_H } else { 0.0 }
    }

    /// Compensates `doc-scroll` by `delta` when the in-flow `find_backing` slot grows or shrinks
    /// while scrolled (`FINDSTATE`). Leaves unscrolled `offset == 0` untouched.
    pub(crate) fn adjust_find_slot(&mut self, delta: f32, tx: &mut Tx) {
        if !self.has_find_slot() || delta.abs() < 0.01 {
            return;
        }
        let offset = self.reader.scroll.get()[0];
        if offset <= 0.5 {
            return;
        }
        let to = (offset + delta).max(0.0);
        self.reader.glide = None;
        let target = if self.is_attachments_tab() { "attachments-scroll" } else { SCROLL };
        tx.scroll_to_instant(target, 0.0, to);
    }

    fn sync_find_err_slot(&mut self, had_err: bool, tx: &mut Tx) {
        let has_err = self.find_error().is_some();
        if has_err != had_err {
            let delta = if has_err { crate::page::FIND_ERR_H } else { -crate::page::FIND_ERR_H };
            self.adjust_find_slot(delta, tx);
        }
    }

    /// Compensates `doc-scroll` by the in-flow `find_backing` height when Find opens or closes
    /// while scrolled, keeping the visible reading line stationary (`FINDSTATE`). Leaves
    /// unscrolled `offset == 0` untouched so the top heading stays cleanly below Find.
    fn compensate_find_slot(&mut self, opening: bool, h: f32, tx: &mut Tx) {
        self.adjust_find_slot(if opening { h } else { -h }, tx);
    }

    /// Ctrl+F or `/` (RD-52): open the bar, or select its text when it is open.
    pub fn open_find(&mut self, tx: &mut Tx) {
        if self.active.is_none() || self.active_locked() {
            return;
        }
        // Find and a drawer never share the page.
        self.close_layers(tx);
        self.close_bloom_instant();
        let was_open = self.reader.find.open;
        let f = &mut self.reader.find;
        f.open = true;
        let n = f.q.text.len();
        f.q.set_selection(0, n);
        f.q.focused = true;
        f.replace.focused = false;
        let needs_search = !f.q.text.is_empty() && f.q.text != f.searched;
        tx.focus("find-input", false);
        if !was_open {
            let h = self.find_slot_h();
            self.compensate_find_slot(true, h, tx);
        }
        if needs_search {
            self.find_changed(tx);
        }
    }

    /// The title bar's Find button (RD-34): omarky's header chip toggles the bar.
    pub fn toggle_find(&mut self, tx: &mut Tx) {
        if self.reader.find.open {
            self.close_find(tx);
        } else if let Some(layout) = self.active_layout()
            && layout.spec().supports_find
            && !(layout.is_file() && self.active_locked())
        {
            if matches!(layout, crate::layout::Layout::File(Mode::Source | Mode::Edit)) {
                self.writer_find(tx);
            } else {
                self.open_find(tx);
            }
        }
    }

    /// Closes find and clears its query. Its field goes away, so the note gets the keys.
    pub fn close_find(&mut self, tx: &mut Tx) {
        if self.reader.find.open {
            let h = self.find_slot_h();
            self.drop_find();
            self.compensate_find_slot(false, h, tx);
            self.keys_to_note(tx);
        }
    }

    /// A layer opens over find: the bar closes and keeps its query for Ctrl+F. In the writer a
    /// selected match gives way to a caret at its start, so typing after the layer closes does
    /// not replace it. Whether find was open.
    pub(crate) fn hide_find(&mut self, tx: &mut Tx) -> bool {
        if !self.reader.find.open {
            return false;
        }
        let h = self.find_slot_h();
        if matches!(self.active_layout(), Some(crate::layout::Layout::File(Mode::Source | Mode::Edit))) {
            let cur = self.source_matches().get(self.reader.find.cur).cloned();
            if self.mode == Mode::Edit {
                if let Some(ab) = self.wysiwym.active.as_mut()
                    && ab.edit.anchor != ab.edit.focus
                {
                    let lo = ab.edit.anchor.min(ab.edit.focus);
                    ab.edit.set_selection(lo, lo);
                }
            } else if let (Some(r), Some(e)) = (cur, self.cur_edit_opt())
                && (e.anchor.min(e.focus), e.anchor.max(e.focus)) == (r.start, r.end)
            {
                e.set_selection(r.start, r.start);
            }
        }
        let f = &mut self.reader.find;
        f.open = false;
        f.q.focused = false;
        f.replace_open = false;
        f.replace.focused = false;
        f.due = None;
        self.compensate_find_slot(false, h, tx);
        true
    }

    /// Closes the find bar and forgets its query.
    pub(crate) fn drop_find(&mut self) {
        let f = &mut self.reader.find;
        f.open = false;
        f.q = TextEdit::new("");
        f.searched.clear();
        f.due = None;
        f.cur = 0;
        f.replace_open = false;
        f.replace = TextEdit::new("");
        *f.cache.borrow_mut() = None;
        self.reader.reveal.clear_find();
    }

    /// Whether the Find bar is currently showing its Source-mode Replace row.
    pub fn show_replace_row(&self) -> bool {
        self.reader.find.open
            && self.reader.find.replace_open
            && matches!(self.active_layout(), Some(crate::layout::Layout::File(Mode::Source | Mode::Edit)))
            && !self.active_locked()
    }

    pub fn find_opts(&self) -> crate::md::FindOpts {
        let f = &self.reader.find;
        crate::md::FindOpts { case_sensitive: f.case_sensitive, whole_word: f.whole_word, regex: f.regex }
    }

    pub fn find_query(&self) -> Option<&str> {
        let f = &self.reader.find;
        Some(f.searched.as_str()).filter(|q| f.open && !q.is_empty())
    }

    /// Compiled matcher for the active Find query and options, cached per `(query, opts)`.
    pub fn find_matcher(&self) -> Result<Option<Rc<crate::md::FindMatcher>>, String> {
        let Some(q) = self.find_query() else {
            return Ok(None);
        };
        let opts = self.find_opts();
        if let Some((cq, copts, res)) = self.reader.find.cache.borrow().as_ref()
            && cq == q
            && *copts == opts
        {
            return res.clone().map(Some);
        }
        let res = crate::md::FindMatcher::compile(q, opts).map(Rc::new);
        *self.reader.find.cache.borrow_mut() = Some((q.to_string(), opts, res.clone()));
        res.map(Some)
    }

    /// Inline regex compile error for the active Find query, if any.
    pub fn find_error(&self) -> Option<String> {
        self.find_matcher().err()
    }

    /// Whether a non-empty Find query is awaiting Preview debounce settlement (`FINDSTATE`).
    pub fn find_pending(&self) -> bool {
        let f = &self.reader.find;
        !f.q.text.is_empty() && (f.due.is_some() || f.q.text != f.searched)
    }

    /// Current Find bar result state (`FINDSTATE`).
    pub fn find_state(&self) -> FindState {
        let f = &self.reader.find;
        if f.q.text.is_empty() {
            FindState::Empty
        } else if self.find_pending() {
            FindState::Pending
        } else if self.find_error().is_some() {
            FindState::Invalid
        } else {
            match self.find_count() {
                0 => FindState::NoMatches,
                n => FindState::Matches(n),
            }
        }
    }

    /// How many matches the find bar counts, in any layout.
    pub fn find_count(&self) -> usize {
        match self.active_layout() {
            Some(crate::layout::Layout::Folder(crate::layout::FolderLayout::Attachments)) => self.attachments_hits().len(),
            Some(crate::layout::Layout::File(Mode::Source | Mode::Edit)) => self.source_matches().len(),
            Some(crate::layout::Layout::File(Mode::Map)) => self.map_hits().len(),
            Some(crate::layout::Layout::File(Mode::Board)) => self.board_hits().len(),
            Some(crate::layout::Layout::File(Mode::Preview)) => self.find_matches().len(),
            Some(crate::layout::Layout::Canvas) => 0,
            None => 0,
        }
    }

    /// How many matches there are and the one a search starts from: the first at or below the
    /// top block (RD-57), or on the map/board/attachments at or after the selected item.
    fn find_start(&self) -> (usize, usize) {
        match self.active_layout() {
            Some(crate::layout::Layout::Folder(crate::layout::FolderLayout::Attachments)) => {
                let h = self.attachments_hits();
                (h.len(), self.attachments_first_hit(&h))
            }
            Some(crate::layout::Layout::File(Mode::Map)) => {
                let h = self.map_hits();
                (h.len(), self.map_first_hit(&h))
            }
            Some(crate::layout::Layout::File(Mode::Board)) => {
                let h = self.board_hits();
                (h.len(), self.board_first_hit(&h))
            }
            _ => {
                let m = self.find_matches();
                (m.len(), first_match(&m, self.top()))
            }
        }
    }

    /// Brings the current match into view: on the page, on the map, on the board, or in Attachments.
    pub(crate) fn show_match(&mut self, glide: bool, tx: &mut Tx) {
        match self.active_layout() {
            Some(crate::layout::Layout::Folder(crate::layout::FolderLayout::Attachments)) => self.attachments_show_hit(tx),
            Some(crate::layout::Layout::File(Mode::Map)) => self.map_show_hit(tx),
            Some(crate::layout::Layout::File(Mode::Board)) => self.board_show_hit(tx),
            _ => self.center_match(glide, tx),
        }
    }

    /// The matches of the find query in the open note.
    pub fn find_matches(&self) -> Vec<Match> {
        match self.find_matcher() {
            Ok(Some(m)) => blocks::find_all_with(&self.doc(), &m),
            _ => Vec::new(),
        }
    }

    fn refresh_find_after_toggle(&mut self, had_err: bool, tx: &mut Tx) {
        if !self.reader.find.open {
            return;
        }
        self.reader.find.searched = self.reader.find.q.text.clone();
        self.reader.find.due = None;
        self.sync_find_err_slot(had_err, tx);
        if self.find_query().is_none() {
            return;
        }
        if matches!(self.active_layout(), Some(crate::layout::Layout::File(Mode::Source | Mode::Edit))) {
            self.source_found();
        } else {
            self.reader.find.cur = self.find_start().1;
            self.show_match(false, tx);
        }
    }

    pub fn toggle_find_case(&mut self, tx: &mut Tx) {
        let had_err = self.find_error().is_some();
        self.reader.find.case_sensitive = !self.reader.find.case_sensitive;
        self.refresh_find_after_toggle(had_err, tx);
    }

    pub fn toggle_find_word(&mut self, tx: &mut Tx) {
        let had_err = self.find_error().is_some();
        self.reader.find.whole_word = !self.reader.find.whole_word;
        self.refresh_find_after_toggle(had_err, tx);
    }

    pub fn toggle_find_regex(&mut self, tx: &mut Tx) {
        let had_err = self.find_error().is_some();
        self.reader.find.regex = !self.reader.find.regex;
        self.refresh_find_after_toggle(had_err, tx);
    }

    /// The query changed. The writer searches at once; the reader 40 ms after the last
    /// keystroke, or 120 ms in a note of over 400 blocks (RD-56).
    pub fn find_changed(&mut self, tx: &mut Tx) {
        let had_err = self.find_error().is_some();
        let layout = self.active_layout();
        if matches!(layout, Some(crate::layout::Layout::File(Mode::Source | Mode::Edit))) {
            self.reader.find.searched = self.reader.find.q.text.clone();
            self.reader.find.due = None;
            self.sync_find_err_slot(had_err, tx);
            return self.source_found();
        }
        if self.reader.find.q.text.is_empty() {
            self.reader.find.searched.clear();
            self.reader.find.due = None;
            self.reader.find.cur = 0;
            self.reader.reveal.clear_find();
            self.sync_find_err_slot(had_err, tx);
            return;
        }
        if layout == Some(crate::layout::Layout::Folder(crate::layout::FolderLayout::Attachments)) {
            self.reader.find.searched = self.reader.find.q.text.clone();
            self.reader.find.due = None;
            self.sync_find_err_slot(had_err, tx);
            self.reader.find.cur = self.find_start().1;
            self.show_match(false, tx);
            return;
        }
        let wait = if self.doc().blocks.len() > 400 { 0.12 } else { 0.04 };
        let due = tx.clock() + wait;
        self.reader.find.due = Some(due);
        tx.wake_at(due);
    }

    /// Runs a reader search whose wait is over: picks the first match from the top of the view
    /// (RD-57). Whether one ran.
    pub(crate) fn search_due(&mut self, t: f64, tx: &mut Tx) -> bool {
        let had_err = self.find_error().is_some();
        let f = &mut self.reader.find;
        match f.due {
            Some(due) if t >= due => f.due = None,
            Some(due) => {
                tx.wake_at(due);
                return false;
            }
            None => return false,
        }
        f.searched = f.q.text.clone();
        self.sync_find_err_slot(had_err, tx);
        self.reader.find.cur = self.find_start().1;
        self.show_match(false, tx);
        true
    }

    /// Enter / n and Shift+Enter / N (RD-58). Flushes any pending Preview debounce immediately
    /// before stepping (`FINDSTATE`).
    pub fn find_step(&mut self, forward: bool, tx: &mut Tx) {
        if matches!(self.active_layout(), Some(crate::layout::Layout::File(Mode::Source | Mode::Edit))) {
            return self.source_step(forward, tx);
        }
        if self.reader.find.q.text.is_empty() {
            return;
        }
        if self.find_pending() {
            let had_err = self.find_error().is_some();
            let f = &mut self.reader.find;
            f.searched = f.q.text.clone();
            f.due = None;
            self.sync_find_err_slot(had_err, tx);
            let (n, first) = self.find_start();
            self.reader.find.cur = if forward { first } else { step(first, n, false) };
            self.show_match(true, tx);
            return;
        }
        let n = self.find_count();
        let f = &mut self.reader.find;
        f.cur = step(f.cur, n, forward);
        self.show_match(true, tx);
    }

    /// `?` or F1 in the reader and F1 in the writer: the keyboard help, or closes it. As it
    /// closes, the caret goes back to the note (WR-158).
    pub fn toggle_help(&mut self, tx: &mut Tx) {
        if self.layer_is(crate::layer::Kind::Help) {
            self.close_layer(tx);
        } else {
            self.reader.help_scroll.set(HelpScroll::default());
            let layout = self.active_layout().unwrap_or(crate::layout::Layout::File(self.mode));
            self.open_layer(crate::layer::Layer::Help(crate::help::Search::for_layout(layout)), tx);
            tx.focus(HELP_SEARCH, false);
        }
    }

    /// Scrolls the help sheet with navigation keys while `Layer::Help` is open.
    pub fn scroll_help(&mut self, key: rune::Key, tx: &mut Tx) -> bool {
        use rune::Key;
        let mut st = self.reader.help_scroll.get();
        let [_, max, vh, _] = st.pos;
        let now = tx.clock();
        let page = if vh > 0.0 { (vh - 48.0).max(80.0) } else { 240.0 };
        let line = 48.0;
        let raw = match key {
            Key::Down => st.step_from(line, now) + line,
            Key::Up => (st.step_from(-line, now) - line).max(0.0),
            Key::PageDown => st.step_from(page, now) + page,
            Key::PageUp => (st.step_from(-page, now) - page).max(0.0),
            Key::Home => 0.0,
            Key::End => if max > 0.0 { max } else { 10_000.0 },
            _ => return false,
        };
        let to = if max > 0.0 { raw.clamp(0.0, max) } else { raw.max(0.0) };
        st.glide = Some((to, now));
        self.reader.help_scroll.set(st);
        if crate::motion::reduced() {
            tx.scroll_to_instant(HELP_SCROLL, 0.0, to);
        } else {
            let spring = if matches!(key, Key::Home | Key::End) { Spring::new(0.24, 0.0) } else { Spring::new(0.16, 0.0) };
            tx.scroll_to_with(HELP_SCROLL, 0.0, to, spring);
        }
        tx.live_only();
        true
    }

    /// Esc in the reader (RD-85): dismiss the notice, else close an open bloom card (keeping focus
    /// on its link), else close find, else dismiss any open Zen edge panel, else clear the
    /// selection (and dismiss any selection mini-bar), else Quire's Esc.
    pub fn reader_escape(&mut self, tx: &mut Tx) -> bool {
        let primary = self.active_view == crate::note_view::ViewId::Primary;
        if primary && self.dismiss_notice() {
            return true;
        }
        if self.dismiss_bloom(tx) {
            return true;
        }
        if self.reader.find.open {
            self.close_find(tx);
            return true;
        }
        if primary && self.dismiss_zen_edge(tx) {
            return true;
        }
        if tx.text_selection().is_some() {
            let had_bar = self.selection_bar_mode() == Some(SelBarMode::Preview);
            tx.clear_text_selection();
            self.reader.sel_bar.clear_preview();
            if had_bar {
                self.layer_swap = true;
                self.layer_swap_shown.set(false);
            }
            return true;
        }
        self.escape(tx)
    }

    // ---------- Selection-anchored floating mini-bar (P-ZEN-03) ----------

    /// Signature of the active Source Zen selection when eligible (`>= 3` trimmed chars inside
    /// focused `"editor"` with no IME preedit).
    fn source_selection_sig(&self) -> Option<(String, usize, usize, u64)> {
        if self.screen != crate::app::Screen::Vault
            || !matches!(self.mode, Mode::Source | Mode::Edit)
            || !self.focus
            || !self.has_active_note()
            || self.active_locked()
        {
            return None;
        }
        let active = self.active.as_ref()?;
        let edit = if self.mode == Mode::Edit {
            self.wysiwym_active_edit()?
        } else {
            self.edits.get(active)?
        };
        if !self.reader.sel_bar.editor_focused || !edit.focused || edit.preedit().is_some() {
            return None;
        }
        if edit.selected().trim().chars().count() < MIN_SELECTION_CHARS {
            return None;
        }
        let (lo, hi) = edit.range();
        Some((active.clone(), lo, hi, self.active_text_key().hash_val()))
    }

    /// Which selection mini-bar (Preview or Zen Source) should currently be visible, enforcing
    /// minimum length (`>= 3` chars), note-body scoping, and automatic hiding while any Zen edge
    /// panel, modal/menu layer, bloom card, autocomplete popover, or pointer drag is active.
    pub fn selection_bar_mode(&self) -> Option<SelBarMode> {
        if self.screen != crate::app::Screen::Vault {
            return None;
        }
        if !self.layers.is_empty() || self.zen_hover.is_open() || self.zen_edge_open().is_some() {
            return None;
        }
        if self.reader.bloom.open.is_some() || self.ac_active() || self.reader.sel_bar.pressing {
            return None;
        }
        if self.is_canvas_tab()
            && let Some(cid) = self.canvas.stepped_in.as_deref()
            && self.canvas_has_card_selection(cid)
        {
            return Some(SelBarMode::CanvasCard(cid.to_string()));
        }
        if !self.has_active_note() || self.active_locked() {
            return None;
        }
        match self.mode {
            Mode::Preview => {
                if self.reader.sel_bar.preview_ready
                    && !self.reader.sel_bar.preview_dismissed
                    && !self.reader.sel_bar.input_focused
                {
                    Some(SelBarMode::Preview)
                } else {
                    None
                }
            }
            Mode::Source | Mode::Edit if self.focus => {
                let sig = self.source_selection_sig()?;
                if self.reader.sel_bar.dismissed_source.as_ref() == Some(&sig) {
                    None
                } else {
                    Some(SelBarMode::ZenSource)
                }
            }
            _ => None,
        }
    }

    /// Observes selectable text selection changes inside Preview's note body (`col().key("preview")`).
    pub fn on_preview_selection_change(&mut self, ch: &rune::SelectionChange, tx: &mut Tx) {
        if ch.dragging() {
            let was = self.reader.sel_bar.preview_ready;
            self.reader.sel_bar.preview_ready = false;
            self.reader.sel_bar.preview_dismissed = false;
            if !was {
                tx.live_only();
            }
            return;
        }
        let ready = ch
            .selection()
            .is_some_and(|sel| sel.text().trim().chars().count() >= MIN_SELECTION_CHARS);
        let changed = self.reader.sel_bar.preview_ready != ready || (ready && self.reader.sel_bar.preview_dismissed);
        self.reader.sel_bar.preview_ready = ready;
        self.reader.sel_bar.preview_dismissed = false;
        if !changed {
            tx.live_only();
        }
    }

    /// Synchronizes pointer-press and input-focus guards for the selection mini-bar before each frame.
    pub(crate) fn poll_selection_bar(&mut self, tx: &mut Tx) -> bool {
        let mut changed = std::mem::take(&mut self.reader.sel_bar.dirty);
        let pressing = tx.pressing();
        if self.reader.sel_bar.pressing != pressing {
            self.reader.sel_bar.pressing = pressing;
            if self.reader.sel_bar.preview_ready || self.source_selection_sig().is_some() {
                changed = true;
            }
        }
        let input_focused = tx.focused().is_some_and(crate::focus::is_text_input);
        if self.reader.sel_bar.input_focused != input_focused {
            self.reader.sel_bar.input_focused = input_focused;
            if self.reader.sel_bar.preview_ready {
                changed = true;
            }
        }
        let editor_focused = tx.focused() == Some("editor");
        if self.reader.sel_bar.editor_focused != editor_focused {
            self.reader.sel_bar.editor_focused = editor_focused;
            if matches!(self.mode, Mode::Source | Mode::Edit) && self.focus {
                changed = true;
            }
        }
        if self.mode != Mode::Preview && (self.reader.sel_bar.preview_ready || self.reader.sel_bar.preview_dismissed) {
            self.reader.sel_bar.clear_preview();
            changed = true;
        } else if self.mode == Mode::Preview && self.reader.sel_bar.preview_ready && tx.text_selection().is_none() {
            self.reader.sel_bar.clear_preview();
            changed = true;
        }
        if self.is_canvas_tab() {
            let stepped = self.canvas.stepped_in.clone();
            let has_text_sel = tx.text_selection().is_some();
            for (vid, slot) in &mut self.view_slots {
                if let crate::note_view::ViewId::Card(cid) = vid {
                    let is_stepped = stepped.as_deref() == Some(cid.as_str());
                    if (!is_stepped || !has_text_sel)
                        && (slot.reader.sel_bar.preview_ready || slot.reader.sel_bar.preview_dismissed)
                    {
                        slot.reader.sel_bar.clear_preview();
                        changed = true;
                    }
                }
            }
        }
        if let Some(d) = &self.reader.sel_bar.dismissed_source
            && self.source_selection_sig().as_ref() != Some(d)
        {
            self.reader.sel_bar.dismissed_source = None;
        }
        changed
    }

    /// Dismisses a visible selection mini-bar instantaneously (`Esc` or stop escape, `P-MOT-01`).
    pub fn dismiss_selection_bar(&mut self, tx: &mut Tx) -> bool {
        match self.selection_bar_mode() {
            Some(SelBarMode::Preview) => {
                tx.clear_text_selection();
                self.reader.sel_bar.clear_preview();
                self.layer_swap = true;
                self.layer_swap_shown.set(false);
                true
            }
            Some(SelBarMode::ZenSource) => {
                self.reader.sel_bar.dismissed_source = self.source_selection_sig();
                self.layer_swap = true;
                self.layer_swap_shown.set(false);
                true
            }
            Some(SelBarMode::CanvasCard(cid)) => {
                tx.clear_text_selection();
                if let Some(slot) = self.view_slots.get_mut(&crate::note_view::ViewId::Card(cid)) {
                    slot.reader.sel_bar.clear_preview();
                }
                self.layer_swap = true;
                self.layer_swap_shown.set(false);
                true
            }
            None => false,
        }
    }

    /// Dismisses the Preview selection mini-bar when a typing key or background click arrives.
    pub fn dismiss_selection_bar_quiet(&mut self) {
        if self.reader.sel_bar.preview_ready && !self.reader.sel_bar.preview_dismissed {
            self.reader.sel_bar.preview_dismissed = true;
            self.reader.sel_bar.dirty = true;
            self.layer_swap = true;
            self.layer_swap_shown.set(false);
        }
    }

    /// Preview mini-bar action: copy the Markdown source corresponding to the current selection.
    pub fn sel_copy_markdown(&mut self, tx: &mut Tx) {
        let Some(sel) = tx.text_selection() else { return };
        let selected = sel.text().to_string();
        if selected.trim().chars().count() < MIN_SELECTION_CHARS {
            return;
        }
        let doc = self.doc();
        let span = self.selected_block_span(&doc, tx);
        let hint = sel.texts().first().map_or(0, |t| t.range().start);
        let (md, _) = selection_markdown(self.active_text(), &doc, span, &selected, hint);
        tx.copy(md);
        tx.clear_text_selection();
        self.reader.sel_bar.clear_preview();
        self.toast("Copied Markdown", tx);
    }

    /// Preview mini-bar action: copy the current selection prefixed with `> ` on each line.
    pub fn sel_copy_quote(&mut self, tx: &mut Tx) {
        let Some(sel) = tx.text_selection() else { return };
        let selected = sel.text().to_string();
        if selected.trim().chars().count() < MIN_SELECTION_CHARS {
            return;
        }
        let doc = self.doc();
        let span = self.selected_block_span(&doc, tx);
        let hint = sel.texts().first().map_or(0, |t| t.range().start);
        let (md, _) = selection_markdown(self.active_text(), &doc, span, &selected, hint);
        tx.copy(quote_markdown(&md));
        tx.clear_text_selection();
        self.reader.sel_bar.clear_preview();
        self.toast("Copied quote", tx);
    }

    /// Preview mini-bar action: wrap (or unwrap) the matched text in `==...==` as one undo step.
    /// Guarded when the active note is locked.
    pub fn sel_highlight(&mut self, tx: &mut Tx) {
        if !self.has_active_note() || self.active_locked() {
            return;
        }
        let Some(active) = self.active.clone() else { return };
        let Some(sel) = tx.text_selection() else { return };
        let selected = sel.text().to_string();
        if selected.trim().chars().count() < MIN_SELECTION_CHARS {
            return;
        }
        let doc = self.doc();
        let span = self.selected_block_span(&doc, tx);
        if let Some((first, last)) = span {
            if first != last {
                self.toast("Select text within one block to highlight", tx);
                return;
            }
            if let Some(b) = doc.blocks.get(first)
                && matches!(
                    b.kind,
                    blocks::Kind::Code { .. }
                        | blocks::Kind::Diff { .. }
                        | blocks::Kind::Html { .. }
                        | blocks::Kind::FrontMatter { .. }
                        | blocks::Kind::Rule
                        | blocks::Kind::Image { .. }
                        | blocks::Kind::Gallery { .. }
                )
            {
                self.toast("Can't highlight inside this block", tx);
                return;
            }
        }
        let hint = sel.texts().first().map_or(0, |t| t.range().start);
        let (_, range) = selection_markdown(self.active_text(), &doc, span, &selected, hint);
        let Some((splice_r, replacement, added)) = range.and_then(|r| highlight_splice(self.active_text(), r)) else {
            self.toast("Couldn't highlight selection", tx);
            return;
        };
        self.splice_note(&active, splice_r, &replacement);
        tx.clear_text_selection();
        self.reader.sel_bar.clear_preview();
        self.toast(if added { "Highlighted" } else { "Removed highlight" }, tx);
    }

    /// Preview mini-bar action: append `- [ ] <selected text>` cleanly as one undo step.
    /// Guarded when the active note is locked.
    pub fn sel_new_task(&mut self, tx: &mut Tx) {
        if !self.has_active_note() || self.active_locked() {
            return;
        }
        let Some(active) = self.active.clone() else { return };
        let Some(sel) = tx.text_selection() else { return };
        let selected = sel.text().to_string();
        if selected.trim().chars().count() < MIN_SELECTION_CHARS {
            return;
        }
        let Some((splice_r, replacement)) = append_task_splice(self.active_text(), &selected) else {
            return;
        };
        self.splice_note(&active, splice_r, &replacement);
        tx.clear_text_selection();
        self.reader.sel_bar.clear_preview();
        self.toast("Added task", tx);
    }

    // ---------- Footnote & wikilink bloom cards (P-PRV-05) ----------

    fn bloom_context_note(&self) -> Option<(String, Option<u64>)> {
        self.active.clone().map(|a| (a, self.doc_hash()))
    }

    /// Pointer enter/switch/leave on a Preview link (`ui::preview`).
    pub fn bloom_link_hover(&mut self, id: Option<&str>, rect: Option<[f32; 4]>, tx: &mut Tx) {
        let active_reading = self.screen == crate::app::Screen::Vault
            && self.mode == Mode::Preview
            && self.has_active_note()
            && !self.active_locked();
        let blocked = !active_reading || self.layer().is_some();
        let next = id.and_then(BloomTarget::from_link_id).zip(rect);
        if let Some(secs) = self.reader.bloom.on_link_hover(next, tx.pressing(), self.now.get(), blocked) {
            tx.wake_after(std::time::Duration::from_secs_f64(secs));
        }
        tx.live_only();
    }

    /// Pointer enter/leave on the open bloom card (`ui::preview`).
    pub fn bloom_card_hover(&mut self, inside: bool, tx: &mut Tx) {
        if let Some(secs) = self.reader.bloom.on_card_hover(inside, self.now.get()) {
            tx.wake_after(std::time::Duration::from_secs_f64(secs));
        }
        tx.live_only();
    }

    /// Toggles a keyboard (`Space`) bloom card on a focused `[^1]` superscript or `[[wikilink]]`.
    pub fn bloom_toggle_keyboard(&mut self, target: BloomTarget, rect: [f32; 4]) {
        if self.bloom_content(&target).is_none() {
            return;
        }
        let scroll_y = self.reader.scroll.get()[0];
        let ctx = self.bloom_context_note();
        let (_, closed) = self.reader.bloom.toggle_keyboard(target, rect, scroll_y, ctx);
        if closed {
            self.layer_swap = true;
            self.layer_swap_shown.set(false);
        }
    }

    /// Dismisses any open bloom card via `Esc` instantaneously without losing focus on the link.
    pub fn dismiss_bloom(&mut self, tx: &mut Tx) -> bool {
        if !self.reader.bloom.dismiss_escape() {
            return false;
        }
        self.layer_swap = true;
        self.layer_swap_shown.set(false);
        if tx.focused().is_some_and(|f| f.starts_with("bloom-")) {
            self.keys_to_note(tx);
        }
        true
    }

    /// Closes any open bloom card instantaneously (used on scroll, mode/note/layer switch, click
    /// outside, and navigation).
    pub fn close_bloom_instant(&mut self) -> bool {
        if !self.reader.bloom.close_immediate() {
            return false;
        }
        self.layer_swap = true;
        self.layer_swap_shown.set(false);
        true
    }

    /// Activates the open bloom card's header title / external arrow: jumps to the footnote
    /// definition or opens the linked note.
    pub fn bloom_activate(&mut self, tx: &mut Tx) {
        let Some(open) = self.reader.bloom.open.clone() else { return };
        self.close_bloom_instant();
        match open.target {
            BloomTarget::Footnote(anchor) => self.go_anchor(&anchor, tx),
            BloomTarget::Wiki(target) => self.open_link(&target, tx),
        }
    }

    /// Advances the bloom hover/focus timer state machine from `App::poll`.
    pub(crate) fn poll_bloom(&mut self, t: f64, tx: &mut Tx) -> bool {
        let active_reading = self.screen == crate::app::Screen::Vault
            && self.mode == Mode::Preview
            && self.has_active_note()
            && !self.active_locked();
        let blocked = self.layer().is_some();
        let scroll_y = self.reader.scroll.get()[0];
        let ctx = self.bloom_context_note();
        let focused = tx.focused();
        let (changed, instant_exit, wake) = self.reader.bloom.poll(t, active_reading, blocked, scroll_y, ctx, focused);
        if instant_exit {
            self.layer_swap = true;
            self.layer_swap_shown.set(false);
        }
        if let Some(secs) = wake {
            tx.wake_after(std::time::Duration::from_secs_f64(secs));
        }
        // If dwell just opened a target whose content cannot resolve (e.g. deleted footnote), close it.
        if changed
            && let Some(open) = self.reader.bloom.open.as_ref()
            && self.bloom_content(&open.target).is_none()
        {
            self.reader.bloom.close_immediate();
            return false;
        }
        changed
    }

    /// Resolves and caches the display content for `target`. Never reads or exposes plaintext of a
    /// sealed locked target note.
    pub fn bloom_content(&self, target: &BloomTarget) -> Option<BloomContent> {
        let (resolved_path, resolved_ver, resolved_locked) = match target {
            BloomTarget::Footnote(_) => (None, 0, false),
            BloomTarget::Wiki(raw) => {
                let (name, _) = crate::md::wiki_parts(raw);
                let rel = if name.is_empty() {
                    self.active.clone()
                } else {
                    self.names.resolve(&name).map(str::to_string)
                };
                match rel {
                    Some(p) => {
                        let locked = self.note_locked(&p);
                        let ver = self
                            .unlocked
                            .get(&p)
                            .map(|u| u.ver)
                            .or_else(|| self.vault.as_ref().map(|v| v.ver(&p)))
                            .unwrap_or(0);
                        (Some(p), ver, locked)
                    }
                    None => (None, 0, false),
                }
            }
        };
        let key = BloomCacheKey {
            target: target.clone(),
            active: self.active.clone(),
            doc_ver: self.doc_hash(),
            names_gen: self.names_gen,
            resolved_path: resolved_path.clone(),
            resolved_ver,
            resolved_locked,
        };
        if let Some((cached_key, cached_val)) = self.reader.bloom_cache.borrow().as_ref()
            && *cached_key == key
        {
            return cached_val.clone();
        }
        let val = self.resolve_bloom_content_uncached(target, resolved_path.as_deref(), resolved_locked);
        *self.reader.bloom_cache.borrow_mut() = Some((key, val.clone()));
        val
    }

    fn resolve_bloom_content_uncached(
        &self,
        target: &BloomTarget,
        resolved_path: Option<&str>,
        resolved_locked: bool,
    ) -> Option<BloomContent> {
        match target {
            BloomTarget::Footnote(anchor) => {
                let doc = self.doc();
                let fn_item = doc.blocks.iter().find_map(|b| match &b.kind {
                    blocks::Kind::Footnotes { items } => items.iter().find(|f| f.anchor == *anchor),
                    _ => None,
                })?;
                let excerpt = extract_blocks_excerpt(&fn_item.blocks, BLOOM_EXCERPT_CHARS);
                Some(BloomContent::Footnote {
                    number: fn_item.number,
                    label: fn_item.label.clone(),
                    excerpt,
                    anchor: fn_item.anchor.clone(),
                })
            }
            BloomTarget::Wiki(raw) => {
                let (name, frag) = crate::md::wiki_parts(raw);
                let Some(rel) = resolved_path else {
                    let title = if name.is_empty() { raw.clone() } else { name };
                    return Some(BloomContent::Missing { title, target: raw.clone() });
                };
                let title = crate::md::base(rel).to_string();
                if resolved_locked {
                    return Some(BloomContent::Locked { title, target: raw.clone() });
                }
                let Some(text) = self.note_text(rel) else {
                    return Some(BloomContent::Locked { title, target: raw.clone() });
                };
                let (heading, excerpt) = if self.active.as_deref() == Some(rel) {
                    let doc = self.doc();
                    extract_doc_excerpt(&doc, frag.as_deref(), BLOOM_EXCERPT_CHARS)
                } else {
                    let doc = blocks::build(text);
                    extract_doc_excerpt(&doc, frag.as_deref(), BLOOM_EXCERPT_CHARS)
                };
                Some(BloomContent::Wiki { title, heading, excerpt, target: raw.clone() })
            }
        }
    }

    // ---------- Tabs and links ----------

    /// Keeps the reading position of the note being left and gives the one being shown its
    /// own (RD-103). Find closes.
    pub(crate) fn switch_reading(&mut self, from: Option<&str>, to: &str, tx: &mut Tx) {
        if let Some(f) = from {
            self.reader.positions.insert(f.to_string(), self.reader.scroll.get()[0]);
        }
        self.close_find(tx);
        self.close_bloom_instant();
        self.reader.hover = None;
        self.reader.glide = None;
        self.reader.row_keys = None;
        let y = if self.mode == Mode::Preview { self.reader.positions.get(to).copied().unwrap_or(0.0) } else { 0.0 };
        tx.scroll_to_instant(SCROLL, 0.0, y);
    }

    /// Whether the active note's top front-matter block is unfolded to the full tonal property
    /// grid (`P-PRV-01`). Defaults to `false` (collapsed single-line metadata bar).
    pub fn front_matter_expanded_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> bool {
        self.note_of(view).is_some_and(|a| self.reader_of(view).fm_expanded.contains(a))
    }

    pub fn front_matter_expanded(&self) -> bool {
        self.front_matter_expanded_of(None)
    }

    /// Toggles the active note's top front-matter between its borderless 24 pt metadata line and
    /// the unfolded tonal property grid (`P-PRV-01`).
    pub fn toggle_front_matter(&mut self) {
        let Some(active) = self.active.clone() else { return };
        if !self.reader.fm_expanded.remove(&active) {
            self.reader.fm_expanded.insert(active);
        }
    }

    /// Whether the `<details>` block starting at `line` in `view` is currently open (`P-MD-06`).
    pub fn details_is_open_of(&self, view: Option<&crate::note_view::NoteViewSpec>, line: usize, default_open: bool) -> bool {
        let Some(active) = self.note_of(view) else { return default_open };
        self.reader_of(view)
            .details_open
            .iter()
            .find(|((p, l), _)| p == active && *l == line)
            .map_or(default_open, |(_, &v)| v)
    }

    /// Whether the `<details>` block starting at `line` in the active note is currently open (`P-MD-06`).
    pub fn details_is_open(&self, line: usize, default_open: bool) -> bool {
        self.details_is_open_of(None, line, default_open)
    }

    /// Toggles the `<details>` block starting at `line` in the active note (`P-MD-06`).
    pub fn toggle_details(&mut self, line: usize, default_open: bool) {
        let Some(active) = self.active.clone() else { return };
        let next = !self.details_is_open(line, default_open);
        if next == default_open {
            self.reader.details_open.remove(&(active, line));
        } else {
            self.reader.details_open.insert((active, line), next);
        }
    }

    /// Whether the ```` ```mermaid ```` block starting at `line` in `view` is toggled to raw source view (`P-MD-06`).
    pub fn mermaid_shows_source_of(&self, view: Option<&crate::note_view::NoteViewSpec>, line: usize) -> bool {
        let Some(active) = self.note_of(view) else { return false };
        self.reader_of(view).mermaid_source.iter().any(|(p, l)| p == active && *l == line)
    }

    /// Whether the ```` ```mermaid ```` block starting at `line` is toggled to raw source view (`P-MD-06`).
    pub fn mermaid_shows_source(&self, line: usize) -> bool {
        self.mermaid_shows_source_of(None, line)
    }

    /// Toggles the ```` ```mermaid ```` block starting at `line` between diagram and raw source (`P-MD-06`).
    pub fn toggle_mermaid_source(&mut self, line: usize) {
        let Some(active) = self.active.clone() else { return };
        let key = (active, line);
        if !self.reader.mermaid_source.remove(&key) {
            self.reader.mermaid_source.insert(key);
        }
    }

    /// Whether the long fenced code block (>24 lines) starting at `line` in `view` is expanded (`P-PRV-07`).
    pub fn code_is_expanded_of(&self, view: Option<&crate::note_view::NoteViewSpec>, line: usize) -> bool {
        let Some(active) = self.note_of(view) else { return false };
        self.reader_of(view).code_expanded.iter().any(|(p, l)| p == active && *l == line)
    }

    /// Whether the long fenced code block (>24 lines) starting at `line` is expanded (`P-PRV-07`).
    pub fn code_is_expanded(&self, line: usize) -> bool {
        self.code_is_expanded_of(None, line)
    }

    /// Toggles expansion of the long fenced code block starting at `line` (`P-PRV-07`).
    pub fn toggle_code_expand(&mut self, line: usize) {
        let Some(active) = self.active.clone() else { return };
        let key = (active, line);
        if !self.reader.code_expanded.remove(&key) {
            self.reader.code_expanded.insert(key);
        }
    }

    /// Ensures the fenced code block starting at `line` is expanded. Returns `true` if it was
    /// collapsed and just became expanded.
    pub fn expand_code_block(&mut self, line: usize) -> bool {
        let Some(active) = self.active.clone() else { return false };
        self.reader.code_expanded.insert((active, line))
    }

    /// Whether the fenced code block starting at `line` in `view` has line-wrap enabled (`P-PRV-07`).
    pub fn code_is_wrapped_of(&self, view: Option<&crate::note_view::NoteViewSpec>, line: usize) -> bool {
        let Some(active) = self.note_of(view) else { return false };
        self.reader_of(view).code_wrapped.iter().any(|(p, l)| p == active && *l == line)
    }

    /// Whether the fenced code block starting at `line` has line-wrap enabled (`P-PRV-07`).
    pub fn code_is_wrapped(&self, line: usize) -> bool {
        self.code_is_wrapped_of(None, line)
    }

    /// Toggles soft line-wrap on the fenced code block starting at `line` (`P-PRV-07`).
    pub fn toggle_code_wrap(&mut self, line: usize) {
        let Some(active) = self.active.clone() else { return };
        let key = (active, line);
        if !self.reader.code_wrapped.remove(&key) {
            self.reader.code_wrapped.insert(key);
        }
    }

    /// Auto-expands a collapsed fenced code block when Find matches a line in its faded or hidden
    /// tail (`P-PRV-07`). Returns `true` if the block was just expanded.
    fn expand_code_for_match(&mut self, doc: &Doc, hit: Match) -> bool {
        let Some((code_line, _lang, src)) = blocks::find_code_for_pid(&doc.blocks, hit.pid) else {
            return false;
        };
        if src.split('\n').count() <= CODE_COLLAPSE_LINES || self.code_is_expanded(code_line) {
            return false;
        }
        let Ok(Some(matcher)) = self.find_matcher() else {
            return false;
        };
        let Some(range) = matcher.find_ranges(src).into_iter().nth(hit.k) else {
            return false;
        };
        let check_end = if range.end > range.start { range.end - 1 } else { range.start };
        let match_line = src[..check_end.min(src.len())].bytes().filter(|&b| b == b'\n').count();
        if match_line >= CODE_COLLAPSE_LINES.saturating_sub(2) {
            return self.expand_code_block(code_line);
        }
        false
    }

    /// Auto-expands a collapsed fenced code block when jumping directly to a source `line` past its
    /// collapsed preview cap (`P-PRV-07`).
    fn expand_code_for_line(&mut self, doc: &Doc, line: usize) -> bool {
        let Some((code_line, _lang, src)) = blocks::find_code_covering_line(&doc.blocks, line) else {
            return false;
        };
        if src.split('\n').count() <= CODE_COLLAPSE_LINES || self.code_is_expanded(code_line) {
            return false;
        }
        if line >= code_line + CODE_COLLAPSE_LINES {
            return self.expand_code_block(code_line);
        }
        false
    }

    /// A link in the page (RD-62 to RD-66).
    pub fn follow(&mut self, url: &str, tx: &mut Tx) {
        let (Some(note), Some(root)) = (self.active.clone(), self.vault.as_ref().map(|v| v.path.clone())) else { return };
        match target(url, &root, &note) {
            Target::Anchor(a) => self.go_anchor(&a, tx),
            Target::Web(u) => {
                if let Err(e) = tx.open_url(&u) {
                    self.notice = Some(format!("Could not open {u}: {e}"));
                }
            }
            Target::Note(rel, frag) if self.files().contains_key(&rel) => {
                self.open_file(&rel, None, tx);
                if let Some(f) = frag {
                    self.go_anchor(&f, tx);
                }
                // The link that had the keyboard is gone with its note: the next note takes it.
                self.keys_to_note(tx);
            }
            // Note mode has no folder of notes: a link to a note file opens it as one more note.
            Target::Note(rel, frag) if self.note_mode() && root.join(&rel).is_file() => {
                if self.open_note(&root.join(&rel)) {
                    if let Some(f) = frag {
                        self.go_anchor(&f, tx);
                    }
                    self.keys_to_note(tx);
                }
            }
            Target::Note(rel, _) => self.notice = Some(format!("No note at {rel}")),
            Target::File(p) => {
                if let Err(e) = tx.open_url(&format!("file://{}", p.display())) {
                    self.notice = Some(format!("Could not open {}: {e}", p.display()));
                }
            }
            Target::None => {}
        }
    }

    /// A heading slug, section ref (`#3.1`), or footnote anchor in the open note (RD-04, RD-62),
    /// or its node on the map (MAP-054).
    pub fn go_anchor(&mut self, anchor: &str, tx: &mut Tx) {
        let doc = self.doc();
        let raw = crate::md::percent_decode(anchor);
        let a = if doc.anchors.contains_key(raw.as_str()) {
            raw.clone()
        } else {
            blocks::slugify(&raw)
        };
        let resolved_idx = doc.anchors.get(a.as_str()).copied().or_else(|| {
            let sec = crate::md::resolve_section(self.active_text(), &raw).ok()?;
            let sec_line = sec.line_start.saturating_sub(1);
            doc.blocks
                .iter()
                .position(|b| matches!(b.kind, blocks::Kind::Heading { .. }) && b.lines.start == sec_line)
        });
        let Some(i) = resolved_idx else { return };
        let line = match &doc.blocks[i].kind {
            blocks::Kind::Footnotes { items } => items.iter().find(|f| f.anchor == a).map(|f| f.lines.start),
            _ => None,
        };
        match self.mode {
            Mode::Source => self.source_jump(line.unwrap_or(doc.blocks[i].lines.start), tx),
            Mode::Edit => self.wysiwym_jump(line.unwrap_or(doc.blocks[i].lines.start), tx),
            Mode::Preview => self.land(i, true, tx),
            Mode::Map => self.map_go_line(line.unwrap_or(doc.blocks[i].lines.start), tx),
            Mode::Board => self.board_jump(line.unwrap_or(doc.blocks[i].lines.start), tx),
        }
    }

    /// `Ctrl+Z` and `Ctrl+Shift+Z` / `Ctrl+Y` in Preview: undoes or redoes on the note's shared
    /// `TextEdit` history so task toggles and Edit Sheet saves can be undone without leaving Preview.
    pub fn reader_undo(&mut self, redo: bool, tx: &mut Tx) {
        if self.mode != Mode::Preview || self.active.is_none() || self.active_locked() {
            return;
        }
        let old_doc = self.doc();
        let old_keys = self.snapshot_row_keys(&old_doc);
        if self.undo_note(redo).is_none() {
            return;
        }
        self.reconcile_preview_keys(&old_doc, &old_keys, None, tx);
        self.flush_notes();
        self.toast(if redo { "Redid" } else { "Undid" }, tx);
    }
}

/// The page's folds: the map's folded headings for this tab, or the folds the note opens with
/// (`<!-- markmap: fold -->`, MAP-042), so a section folded in one view is folded in the other.
#[derive(Default)]
pub struct PageFolds {
    /// Per top-level block: inside a folded heading's section, so drawn as nothing.
    pub hidden: Vec<bool>,
    /// Per heading block with a section: its map node, whether it is folded, and how many
    /// nodes the fold hides, as the map's `+N` says.
    pub heads: HashMap<usize, (usize, bool, usize)>,
    /// Changes whenever any heading folds or unfolds.
    pub sig: u64,
}

impl App {
    pub fn page_folds_of(&self, view: Option<&crate::note_view::NoteViewSpec>) -> PageFolds {
        use std::hash::{Hash, Hasher};
        let doc = self.doc_of(view);
        let t = self.map_tree_of(view);
        let opening;
        let folds = match self.map_view_of(view) {
            Some(v) => &v.folds,
            None => {
                opening = t.initial_folds().into_iter().collect();
                &opening
            }
        };
        let mut out = PageFolds { hidden: vec![false; doc.blocks.len()], ..PageFolds::default() };
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let mut under: Option<usize> = None;
        for (i, bl) in doc.blocks.iter().enumerate() {
            if let blocks::Kind::Heading { level, .. } = bl.kind {
                if under.is_some_and(|u| level <= u) {
                    under = None;
                }
                let n = t.at_line(bl.lines.start);
                let node = &t.nodes[n];
                if under.is_none() && matches!(node.kind, crate::map::NodeKind::Heading { .. }) && !node.children.is_empty() {
                    let f = folds.whole(node.id);
                    out.heads.insert(i, (n, f, node.end - n - 1));
                    (i, f).hash(&mut h);
                    if f {
                        under = Some(level);
                    }
                    continue;
                }
            }
            out.hidden[i] = under.is_some() && !matches!(bl.kind, blocks::Kind::Footnotes { .. });
        }
        out.sig = h.finish();
        out
    }

    pub fn page_folds(&self) -> PageFolds {
        self.page_folds_of(None)
    }

    /// Folds or unfolds the heading whose map node is `n`, on the page and on the map.
    pub fn toggle_page_fold(&mut self, n: usize) {
        let t = self.map_tree();
        if let Some(v) = self.map_view_mut() {
            let fold = !v.folds.whole(t.nodes[n].id);
            v.folds.set(&t, &crate::map_fold::sides(&t), n, None, fold);
            v.fold_ver += 1;
        }
    }

    /// Keyboard heading fold toggle in Preview: toggles the hovered heading, else the nearest
    /// foldable heading at or above the top visible block (or the first foldable heading).
    pub fn toggle_current_page_fold(&mut self) {
        if self.mode != Mode::Preview || self.active_locked() {
            return;
        }
        let doc = self.doc();
        let pf = self.page_folds();
        if pf.heads.is_empty() {
            return;
        }
        let hovered_idx = self
            .reader
            .hover
            .and_then(|line| doc.blocks.iter().position(|b| b.lines.start == line));
        let pick_bi = hovered_idx
            .filter(|i| pf.heads.contains_key(i))
            .or_else(|| {
                let top = hovered_idx.unwrap_or_else(|| self.top());
                pf.heads.keys().copied().filter(|&i| i <= top).max()
            })
            .or_else(|| pf.heads.keys().copied().min());
        if let Some(bi) = pick_bi
            && let Some(&(n, _, _)) = pf.heads.get(&bi)
        {
            self.toggle_page_fold(n);
        }
    }

    /// Opens the folds that hide top-level block `i` on the page, and selects its node on the map.
    fn unfold_to_block(&mut self, i: usize) {
        if self.page_folds().hidden.get(i) == Some(&true) {
            let line = self.doc().blocks[i].lines.start;
            let n = self.map_tree().at_line(line);
            self.map_open_to(n);
        }
    }
}

/// A top-level block's element key: its content key, so the page holds its place when lines
/// above it change (RD-11).
pub fn block_key(b: &blocks::Block) -> String {
    format!("pb-{:x}-{}", b.key.0, b.key.1)
}

/// Result of reconciling Preview row keys across an in-place edit (`P-PRV-02`).
pub(crate) struct ReconciledKeys {
    pub keys: Vec<String>,
    pub anchor_key: Option<String>,
}

/// Reconciles Preview row keys from `(old_blocks, old_keys)` to `new_blocks` across a single-block
/// or section edit (or Preview undo/redo when `edited_lines` is `None`):
///
/// 1. Untouched prefix and suffix blocks strictly outside the edited range keep their exact
///    previous keys even if duplicate-block ordinals shifted elsewhere in the note.
/// 2. Inside the edited slice, unchanged blocks match via content-hash LCS and keep their exact
///    previous keys.
/// 3. Remaining modified blocks pair in order within each gap between LCS anchors so an edited
///    block keeps its own row key and animates its height delta in place.
/// 4. Brand-new inserted blocks receive fresh keys that never collide with existing or retiring
///    keys.
pub(crate) fn reconcile_block_keys(
    old_blocks: &[blocks::Block],
    old_keys: &[String],
    new_blocks: &[blocks::Block],
    edited_lines: Option<(std::ops::Range<usize>, std::ops::Range<usize>)>,
    top_block: usize,
    next_gen: &mut u64,
) -> ReconciledKeys {
    let old_len = old_blocks.len().min(old_keys.len());
    let new_len = new_blocks.len();
    let mut out: Vec<Option<String>> = vec![None; new_len];

    // 1. Untouched prefix.
    let max_prefix = old_len.min(new_len);
    let mut prefix = 0;
    while prefix < max_prefix {
        let within_prefix = match &edited_lines {
            Some((ol, nl)) => old_blocks[prefix].lines.end <= ol.start && new_blocks[prefix].lines.end <= nl.start,
            None => true,
        };
        if within_prefix && old_blocks[prefix].key.0 == new_blocks[prefix].key.0 {
            out[prefix] = Some(old_keys[prefix].clone());
            prefix += 1;
        } else {
            break;
        }
    }

    // 2. Untouched suffix (including trailing Footnotes blocks whose source lines can sit earlier).
    let max_suffix = (old_len - prefix).min(new_len - prefix);
    let mut suffix = 0;
    while suffix < max_suffix {
        let oi = old_len - 1 - suffix;
        let ni = new_len - 1 - suffix;
        let within_suffix = match &edited_lines {
            Some((ol, nl)) => {
                (old_blocks[oi].lines.start >= ol.end && new_blocks[ni].lines.start >= nl.end)
                    || (matches!(old_blocks[oi].kind, blocks::Kind::Footnotes { .. })
                        && matches!(new_blocks[ni].kind, blocks::Kind::Footnotes { .. }))
            }
            None => true,
        };
        if within_suffix && old_blocks[oi].key.0 == new_blocks[ni].key.0 {
            out[ni] = Some(old_keys[oi].clone());
            suffix += 1;
        } else {
            break;
        }
    }

    // 3. Edited middle slice: exact unchanged blocks via content-hash LCS, then gap-local pairing.
    let old_mid_end = old_len - suffix;
    let new_mid_end = new_len - suffix;
    let om = old_mid_end - prefix;
    let nm = new_mid_end - prefix;
    let anchors = lcs_block_hashes(&old_blocks[prefix..old_mid_end], &new_blocks[prefix..new_mid_end]);
    for &(oi_rel, ni_rel) in &anchors {
        out[prefix + ni_rel] = Some(old_keys[prefix + oi_rel].clone());
    }

    let mut prev_o = 0;
    let mut prev_n = 0;
    for &(oi_rel, ni_rel) in anchors.iter().chain(std::iter::once(&(om, nm))) {
        let gap_o = oi_rel - prev_o;
        let gap_n = ni_rel - prev_n;
        for k in 0..gap_o.min(gap_n) {
            out[prefix + prev_n + k] = Some(old_keys[prefix + prev_o + k].clone());
        }
        prev_o = oi_rel + 1;
        prev_n = ni_rel + 1;
    }

    // 4. Fresh collision-free keys for brand-new inserted blocks (never hijacking any active or
    // retiring key from `old_keys`).
    let mut reserved: HashSet<String> = old_keys.iter().take(old_len).cloned().collect();
    for k in out.iter().flatten() {
        reserved.insert(k.clone());
    }
    let keys: Vec<String> = out
        .into_iter()
        .enumerate()
        .map(|(ni, assigned)| {
            if let Some(k) = assigned {
                return k;
            }
            let natural = block_key(&new_blocks[ni]);
            if reserved.insert(natural.clone()) {
                return natural;
            }
            loop {
                *next_gen = next_gen.wrapping_add(1);
                let fresh = format!("pb-e-{:x}-{}", new_blocks[ni].key.0, *next_gen);
                if reserved.insert(fresh.clone()) {
                    return fresh;
                }
            }
        })
        .collect();

    // 5. Choose scroll anchor: edited block/section's top edge (when mounted near or below top),
    // else the first surviving block in the edited span at/below `top_block`, else the nearest
    // surviving neighbour outside the edited span.
    let old_key_set: HashSet<&str> = old_keys.iter().take(old_len).map(String::as_str).collect();
    let kept = |ni: usize| keys.get(ni).is_some_and(|k| old_key_set.contains(k.as_str()));
    let anchor_idx = if prefix < new_mid_end {
        let visible_mid = (prefix..new_mid_end).find(|&ni| ni >= top_block && kept(ni));
        let first_mid = (prefix..new_mid_end).find(|&ni| kept(ni));
        if prefix + 2 >= top_block {
            first_mid.or(visible_mid)
        } else {
            visible_mid.or(first_mid)
        }
    } else {
        None
    }
    .or_else(|| {
        let before = prefix.checked_sub(1).filter(|&ni| kept(ni));
        let after = (new_mid_end < new_len).then_some(new_mid_end).filter(|&ni| kept(ni));
        match before {
            Some(b) if b + 2 >= top_block => Some(b),
            _ => after.or(before),
        }
    });

    let anchor_key = anchor_idx.map(|i| keys[i].clone());
    ReconciledKeys { keys, anchor_key }
}

/// Content-hash LCS returning matched `(old_rel, new_rel)` index pairs in strictly increasing order.
fn lcs_block_hashes(old: &[blocks::Block], new: &[blocks::Block]) -> Vec<(usize, usize)> {
    let m = old.len();
    let n = new.len();
    if m == 0 || n == 0 {
        return Vec::new();
    }
    // Trim exact common prefix and suffix inside the edited span first so common section edits
    // (where the heading and trailing blocks are untouched) stay O(m + n).
    let mut lead = 0;
    while lead < m && lead < n && old[lead].key.0 == new[lead].key.0 {
        lead += 1;
    }
    let mut tail = 0;
    while tail < (m - lead) && tail < (n - lead) && old[m - 1 - tail].key.0 == new[n - 1 - tail].key.0 {
        tail += 1;
    }

    let mut pairs = Vec::with_capacity(lead + tail);
    for i in 0..lead {
        pairs.push((i, i));
    }

    let om = m - lead - tail;
    let nm = n - lead - tail;
    if om > 0 && nm > 0 {
        let a = &old[lead..m - tail];
        let b = &new[lead..n - tail];
        if om * nm <= 16_384 {
            let cols = nm + 1;
            let mut dp = vec![0u32; (om + 1) * cols];
            for i in (0..om).rev() {
                for j in (0..nm).rev() {
                    dp[i * cols + j] = if a[i].key.0 == b[j].key.0 {
                        dp[(i + 1) * cols + (j + 1)] + 1
                    } else {
                        dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
                    };
                }
            }
            let (mut i, mut j) = (0, 0);
            while i < om && j < nm {
                if a[i].key.0 == b[j].key.0 {
                    pairs.push((lead + i, lead + j));
                    i += 1;
                    j += 1;
                } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
                    i += 1;
                } else {
                    j += 1;
                }
            }
        } else {
            // Greedy fallback for unusually giant sections.
            let mut next_new = 0;
            for (i, ob) in a.iter().enumerate() {
                if let Some(rel) = b[next_new..].iter().position(|nb| nb.key.0 == ob.key.0) {
                    let j = next_new + rel;
                    pairs.push((lead + i, lead + j));
                    next_new = j + 1;
                }
            }
        }
    }

    for k in (0..tail).rev() {
        pairs.push((m - 1 - k, n - 1 - k));
    }
    pairs
}

/// Whether `bl` (or any nested block inside it) contains a footnote citation or wikilink that can
/// receive keyboard focus and bloom on `Space` (`P-PRV-05`).
fn block_has_bloom_link(bl: &blocks::Block) -> bool {
    let runs_have = |runs: &[blocks::Run]| {
        runs.iter().any(|r| {
            matches!(r.link, Some(blocks::Link::Wiki(_)))
                || (r.note && matches!(r.link, Some(blocks::Link::Anchor(_))))
        })
    };
    match &bl.kind {
        blocks::Kind::Heading { runs, .. } | blocks::Kind::Paragraph { runs } => runs_have(runs),
        blocks::Kind::List(l) => l.items.iter().any(|it| it.blocks.iter().any(block_has_bloom_link)),
        blocks::Kind::Quote { blocks: bs } | blocks::Kind::Alert { blocks: bs, .. } => bs.iter().any(block_has_bloom_link),
        blocks::Kind::Details { summary, blocks: bs, .. } => runs_have(summary) || bs.iter().any(block_has_bloom_link),
        blocks::Kind::Table(t) => t.header.iter().any(|c| runs_have(c)) || t.rows.iter().any(|rw| rw.iter().any(|c| runs_have(c))),
        _ => false,
    }
}

/// Extracts clean, word-trimmed plain prose from `blocks` up to `max_chars` characters (`P-PRV-05`).
pub(crate) fn extract_blocks_excerpt(blocks: &[blocks::Block], max_chars: usize) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut total = 0usize;
    collect_excerpt_parts(blocks, max_chars + 32, &mut parts, &mut total);
    let joined = parts.join("\n");
    truncate_words(&joined, max_chars)
}

/// Extracts clean prose from a whole parsed document or a specific `#Heading` section (`P-PRV-05`).
/// Returns `(matched_heading_title, excerpt)`.
pub(crate) fn extract_doc_excerpt(doc: &Doc, heading: Option<&str>, max_chars: usize) -> (Option<String>, String) {
    if let Some(raw_frag) = heading {
        let decoded = crate::md::percent_decode(raw_frag);
        let want_slug = blocks::slugify(&decoded);
        let found = doc.blocks.iter().enumerate().find_map(|(idx, bl)| match &bl.kind {
            blocks::Kind::Heading { level, text, slug, .. }
                if *slug == decoded
                    || *slug == want_slug
                    || text.eq_ignore_ascii_case(decoded.trim()) =>
            {
                Some((idx, *level, text.clone()))
            }
            _ => None,
        });
        if let Some((idx, level, heading_text)) = found {
            let mut end = doc.blocks.len();
            for (j, bl) in doc.blocks.iter().enumerate().skip(idx + 1) {
                match &bl.kind {
                    blocks::Kind::Heading { level: l, .. } if *l <= level => {
                        end = j;
                        break;
                    }
                    blocks::Kind::Footnotes { .. } => {
                        end = j;
                        break;
                    }
                    _ => {}
                }
            }
            let excerpt = extract_blocks_excerpt(&doc.blocks[idx + 1..end], max_chars);
            return (Some(heading_text), excerpt);
        }
        // Fallback: heading not found, show top of note while preserving requested fragment label.
        let (_, excerpt) = extract_doc_excerpt(doc, None, max_chars);
        return (Some(decoded), excerpt);
    }

    // Whole note: skip leading front matter, and skip a leading H1 title when body blocks follow so
    // the card header title is not duplicated in the excerpt.
    let mut start = 0usize;
    while start < doc.blocks.len() && matches!(doc.blocks[start].kind, blocks::Kind::FrontMatter { .. }) {
        start += 1;
    }
    let body_start = if doc.blocks.get(start).is_some_and(|b| matches!(b.kind, blocks::Kind::Heading { level: 1, .. }))
        && doc.blocks[start + 1..]
            .iter()
            .any(|b| !matches!(b.kind, blocks::Kind::Footnotes { .. } | blocks::Kind::Rule))
    {
        start + 1
    } else {
        start
    };
    let slice: Vec<&blocks::Block> = doc.blocks[body_start..]
        .iter()
        .take_while(|b| !matches!(b.kind, blocks::Kind::Footnotes { .. }))
        .collect();
    let owned: Vec<blocks::Block> = slice.into_iter().cloned().collect();
    let excerpt = extract_blocks_excerpt(&owned, max_chars);
    (None, excerpt)
}

fn collect_excerpt_parts(blocks: &[blocks::Block], budget: usize, out: &mut Vec<String>, total: &mut usize) {
    for bl in blocks {
        if *total >= budget {
            break;
        }
        match &bl.kind {
            blocks::Kind::Paragraph { runs } => push_excerpt_line(&blocks::plain(runs), out, total),
            blocks::Kind::Heading { text, .. } => push_excerpt_line(text, out, total),
            blocks::Kind::List(l) => {
                for it in &l.items {
                    if *total >= budget {
                        break;
                    }
                    let mut sub = Vec::new();
                    let mut sub_len = 0;
                    collect_excerpt_parts(&it.blocks, budget.saturating_sub(*total), &mut sub, &mut sub_len);
                    let line = sub.join(" ");
                    if !line.is_empty() {
                        push_excerpt_line(&format!("• {line}"), out, total);
                    }
                }
            }
            blocks::Kind::Quote { blocks: bs } | blocks::Kind::Alert { blocks: bs, .. } => {
                collect_excerpt_parts(bs, budget, out, total);
            }
            blocks::Kind::Details { summary, blocks: bs, .. } => {
                push_excerpt_line(&blocks::plain(summary), out, total);
                collect_excerpt_parts(bs, budget, out, total);
            }
            blocks::Kind::Code { text, .. } | blocks::Kind::Diff { text, .. } => {
                if let Some(first) = text.lines().find(|l| !l.trim().is_empty()) {
                    push_excerpt_line(first, out, total);
                }
            }
            blocks::Kind::Table(t) => {
                let cols: Vec<String> = t.header.iter().map(|c| blocks::plain(c).trim().to_string()).filter(|s| !s.is_empty()).collect();
                if !cols.is_empty() {
                    push_excerpt_line(&cols.join(" · "), out, total);
                }
            }
            blocks::Kind::Image { img, .. } if !img.alt.trim().is_empty() => {
                push_excerpt_line(&img.alt, out, total);
            }
            _ => {}
        }
    }
}

fn push_excerpt_line(raw: &str, out: &mut Vec<String>, total: &mut usize) {
    let clean: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.is_empty() {
        return;
    }
    *total += clean.chars().count() + 1;
    out.push(clean);
}

fn truncate_words(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let mut end_byte = 0;
    let mut last_space = None;
    for (n, (idx, ch)) in trimmed.char_indices().enumerate() {
        if n >= max_chars {
            break;
        }
        if ch.is_whitespace() {
            last_space = Some(idx);
        }
        end_byte = idx + ch.len_utf8();
    }
    let cut = last_space.filter(|&i| i > end_byte / 2).unwrap_or(end_byte);
    format!("{}…", trimmed[..cut].trim_end())
}

// ---------- Preview selection-bar text/source helpers (P-ZEN-03) ----------

/// Prefixes each line of `text` with `> ` (using bare `>` on empty lines) for `Copy quote`.
pub fn quote_markdown(text: &str) -> String {
    text.lines()
        .map(|line| if line.is_empty() { ">".to_string() } else { format!("> {line}") })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Computes a single-step splice that wraps (or unwraps) `src[range]` in `==...==`.
/// Trims outer whitespace inward so both `==` marks always touch non-whitespace (`blocks.rs`),
/// and refuses empty or multi-block (`\n\n`) ranges. Returns `(splice_range, replacement, added)`.
pub fn highlight_splice(src: &str, range: std::ops::Range<usize>) -> Option<(std::ops::Range<usize>, String, bool)> {
    let mut start = range.start.min(src.len());
    let mut end = range.end.min(src.len());
    if start >= end || !src.is_char_boundary(start) || !src.is_char_boundary(end) {
        return None;
    }
    let slice = &src[start..end];
    let lead = slice.len() - slice.trim_start().len();
    let trail = slice.len() - slice.trim_end().len();
    start += lead;
    end = end.saturating_sub(trail);
    if start >= end {
        return None;
    }
    let inner = &src[start..end];
    if inner.contains("\n\n") || inner.contains("\r\n\r\n") {
        return None;
    }
    if start >= 2 && src[..start].ends_with("==") && src[end..].starts_with("==") {
        return Some((start - 2..end + 2, inner.to_string(), false));
    }
    if inner.len() > 4 && inner.starts_with("==") && inner.ends_with("==") && !inner[2..inner.len() - 2].contains("==") {
        return Some((start..end, inner[2..inner.len() - 2].to_string(), false));
    }
    Some((start..end, format!("=={inner}=="), true))
}

/// Computes a single-step splice appending `- [ ] <selected text>` cleanly to the end of `src`.
pub fn append_task_splice(src: &str, selected: &str) -> Option<(std::ops::Range<usize>, String)> {
    let body = selected.split_whitespace().collect::<Vec<_>>().join(" ");
    if body.is_empty() {
        return None;
    }
    if src.trim().is_empty() {
        return Some((0..src.len(), format!("- [ ] {body}\n")));
    }
    let had_nl = src.ends_with('\n');
    let trim_end = src.trim_end_matches(['\n', '\r']).len();
    let last_line = src[..trim_end].rsplit('\n').next().unwrap_or("").trim_start();
    let after_task = ["- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "* [x] ", "* [X] "]
        .iter()
        .any(|p| last_line.starts_with(p));
    let sep = if after_task { "\n" } else { "\n\n" };
    let tail = if had_nl { "\n" } else { "" };
    Some((trim_end..src.len(), format!("{sep}- [ ] {body}{tail}")))
}

fn block_byte_range(src: &str, lines: std::ops::Range<usize>) -> std::ops::Range<usize> {
    let start = crate::md::line_start(src, lines.start).min(src.len());
    let mut end = if lines.end == 0 {
        0
    } else {
        crate::md::line_start(src, lines.end).min(src.len())
    };
    while end > start && matches!(src.as_bytes()[end - 1], b'\n' | b'\r') {
        end -= 1;
    }
    start..end
}

fn normalize_plain_chars(s: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    let bytes = s.as_bytes();
    while i < s.len() {
        if s[i..].starts_with("---") {
            out.push('—');
            i += 3;
        } else if s[i..].starts_with("--") {
            out.push('–');
            i += 2;
        } else if s[i..].starts_with("...") {
            out.push('…');
            i += 3;
        } else {
            let ch = s[i..].chars().next().unwrap();
            let norm = match ch {
                '\u{2018}' | '\u{2019}' => '\'',
                '\u{201C}' | '\u{201D}' => '"',
                '\u{00A0}' => ' ',
                _ => ch,
            };
            if bytes[i] != b'\r' {
                out.push(norm);
            }
            i += ch.len_utf8();
        }
    }
    out
}

fn skip_line_prefix(line: &str) -> usize {
    let mut i = 0;
    while i < line.len() && matches!(line.as_bytes()[i], b' ' | b'\t') {
        i += 1;
    }
    let rest = &line[i..];
    if rest.starts_with('#') {
        let hashes = rest.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) && rest.as_bytes().get(hashes) == Some(&b' ') {
            return i + hashes + 1;
        }
    }
    for p in ["> ", "- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "* [x] ", "* [X] ", "- ", "* ", "+ "] {
        if rest.starts_with(p) {
            return i + p.len();
        }
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 && (rest[digits..].starts_with(". ") || rest[digits..].starts_with(") ")) {
        return i + digits + 2;
    }
    0
}

fn build_aligned_plain(src: &str, scope: std::ops::Range<usize>) -> Vec<(char, usize, usize)> {
    let mut out = Vec::with_capacity(scope.len());
    let slice = &src[scope.clone()];
    let base = scope.start;
    let mut i = 0;
    let mut at_line_start = true;
    let mut in_code = false;
    while i < slice.len() {
        if at_line_start && !in_code {
            let line_end = slice[i..].find('\n').map_or(slice.len(), |k| i + k);
            let skip = skip_line_prefix(&slice[i..line_end]);
            i += skip;
            at_line_start = false;
            if i >= slice.len() {
                break;
            }
        }
        let b = slice.as_bytes()[i];
        if b == b'\r' {
            i += 1;
            continue;
        }
        if b == b'\n' {
            out.push(('\n', base + i, base + i + 1));
            i += 1;
            at_line_start = true;
            continue;
        }
        if b == b'`' {
            in_code = !in_code;
            i += 1;
            continue;
        }
        if !in_code {
            if b == b'\\' && i + 1 < slice.len() {
                let next = slice[i + 1..].chars().next().unwrap();
                if next.is_ascii_punctuation() {
                    let end = i + 1 + next.len_utf8();
                    out.push((next, base + i, base + end));
                    i = end;
                    continue;
                }
            }
            if slice[i..].starts_with("[[")
                && let Some(rel_close) = slice[i + 2..].find("]]")
                && !slice[i + 2..i + 2 + rel_close].contains('\n')
            {
                let inner_start = i + 2;
                let inner_end = inner_start + rel_close;
                let inner = &slice[inner_start..inner_end];
                let (vis_off, vis) = match inner.find('|') {
                    Some(bar) => (inner_start + bar + 1, &inner[bar + 1..]),
                    None => (inner_start, inner),
                };
                let mut k = 0;
                while k < vis.len() {
                    let ch = vis[k..].chars().next().unwrap();
                    let next_k = k + ch.len_utf8();
                    let norm = match ch {
                        '\u{2018}' | '\u{2019}' => '\'',
                        '\u{201C}' | '\u{201D}' => '"',
                        '\u{00A0}' => ' ',
                        _ => ch,
                    };
                    out.push((norm, base + vis_off + k, base + vis_off + next_k));
                    k = next_k;
                }
                i = inner_end + 2;
                continue;
            }
            if b == b'['
                && let Some(rel_mid) = slice[i + 1..].find("](")
                && !slice[i + 1..i + 1 + rel_mid].contains('\n')
                && !slice[i + 1..i + 1 + rel_mid].contains('[')
            {
                let after_mid = i + 1 + rel_mid + 2;
                if let Some(rel_end) = slice[after_mid..].find(')')
                    && !slice[after_mid..after_mid + rel_end].contains('\n')
                {
                    let label_start = i + 1;
                    let label_end = i + 1 + rel_mid;
                    let sub = build_aligned_plain(src, base + label_start..base + label_end);
                    out.extend(sub);
                    i = after_mid + rel_end + 1;
                    continue;
                }
            }
            if slice[i..].starts_with("**")
                || slice[i..].starts_with("__")
                || slice[i..].starts_with("~~")
                || slice[i..].starts_with("==")
            {
                i += 2;
                continue;
            }
            if b == b'*' {
                let prev_ws = i == 0 || slice[..i].chars().next_back().is_some_and(char::is_whitespace);
                let next_ws = i + 1 >= slice.len() || slice[i + 1..].chars().next().is_some_and(char::is_whitespace);
                if !(prev_ws && next_ws) {
                    i += 1;
                    continue;
                }
            }
            if b == b'_' {
                let prev_alnum = i > 0 && slice[..i].chars().next_back().is_some_and(char::is_alphanumeric);
                let next_alnum = i + 1 < slice.len() && slice[i + 1..].chars().next().is_some_and(char::is_alphanumeric);
                if !(prev_alnum && next_alnum) {
                    i += 1;
                    continue;
                }
            }
            if slice[i..].starts_with("---") {
                out.push(('—', base + i, base + i + 3));
                i += 3;
                continue;
            }
            if slice[i..].starts_with("--") {
                out.push(('–', base + i, base + i + 2));
                i += 2;
                continue;
            }
            if slice[i..].starts_with("...") {
                out.push(('…', base + i, base + i + 3));
                i += 3;
                continue;
            }
        }
        let ch = slice[i..].chars().next().unwrap();
        let next_i = i + ch.len_utf8();
        let norm = match ch {
            '\u{2018}' | '\u{2019}' => '\'',
            '\u{201C}' | '\u{201D}' => '"',
            '\u{00A0}' => ' ',
            _ => ch,
        };
        out.push((norm, base + i, base + next_i));
        i = next_i;
    }
    out
}

fn expand_inline_wrappers(src: &str, mut range: std::ops::Range<usize>, scope: &std::ops::Range<usize>) -> std::ops::Range<usize> {
    let mut progressed = true;
    while progressed {
        progressed = false;
        let s = range.start;
        let e = range.end;
        // Balanced pairs directly wrapping the selection.
        for mark in ["**", "__", "~~", "==", "`", "*", "_"] {
            let n = mark.len();
            if s >= scope.start + n && e + n <= scope.end && &src[s - n..s] == mark && &src[e..e + n] == mark {
                if mark == "*"
                    && ((s >= scope.start + 2 && &src[s - 2..s] == "**") || (e + 2 <= scope.end && &src[e..e + 2] == "**"))
                {
                    continue;
                }
                if mark == "_"
                    && ((s >= scope.start + 2 && &src[s - 2..s] == "__") || (e + 2 <= scope.end && &src[e..e + 2] == "__"))
                {
                    continue;
                }
                range = s - n..e + n;
                progressed = true;
                break;
            }
        }
        if progressed {
            continue;
        }
        if s >= scope.start + 2 && e + 2 <= scope.end && &src[s - 2..s] == "[[" && &src[e..e + 2] == "]]" {
            range = s - 2..e + 2;
            progressed = true;
            continue;
        }
        if s >= scope.start + 1 && &src[s - 1..s] == "[" && src[e..scope.end].starts_with("](")
            && let Some(rel_close) = src[e + 2..scope.end].find(')')
            && !src[e + 2..e + 2 + rel_close].contains('\n')
        {
            range = s - 1..e + 2 + rel_close + 1;
            progressed = true;
            continue;
        }
        // Unbalanced link/wiki delimiters at selection boundaries (e.g. selecting `it's great` across `it's [great](url)`).
        let inner = &src[s..e];
        if src[e..scope.end].starts_with("](")
            && inner.matches('[').count() > inner.matches(']').count()
            && let Some(rel_close) = src[e + 2..scope.end].find(')')
            && !src[e + 2..e + 2 + rel_close].contains('\n')
        {
            range = s..e + 2 + rel_close + 1;
            progressed = true;
            continue;
        }
        if src[e..scope.end].starts_with("]]") && inner.matches("[[").count() > inner.matches("]]").count() {
            range = s..e + 2;
            progressed = true;
            continue;
        }
        // Unbalanced boundary markers (e.g. selecting `quick brown` across `**quick** brown`).
        for mark in ["**", "__", "~~", "==", "`"] {
            let n = mark.len();
            if inner.matches(mark).count() % 2 == 1 {
                if s >= scope.start + n && &src[s - n..s] == mark {
                    range = s - n..e;
                    progressed = true;
                    break;
                }
                if e + n <= scope.end && &src[e..e + n] == mark {
                    range = s..e + n;
                    progressed = true;
                    break;
                }
            }
        }
    }
    range
}

fn find_in_scope(src: &str, scope: std::ops::Range<usize>, needle: &str, hint: usize) -> Option<std::ops::Range<usize>> {
    if needle.is_empty() || scope.start >= scope.end || scope.end > src.len() {
        return None;
    }
    let slice = &src[scope.clone()];
    // Fast path: exact literal match inside scope, disambiguated by hint offset.
    let mut best: Option<(usize, usize)> = None;
    let mut at = 0;
    while let Some(rel) = slice[at..].find(needle) {
        let pos = at + rel;
        let dist = pos.abs_diff(hint);
        if best.is_none_or(|(_, d)| dist < d) {
            best = Some((pos, dist));
        }
        let step = slice[pos..].chars().next().map_or(1, char::len_utf8);
        at = pos + step;
    }
    if let Some((pos, _)) = best {
        let raw = scope.start + pos..scope.start + pos + needle.len();
        return Some(expand_inline_wrappers(src, raw, &scope));
    }
    // Aligned plain-text fallback across inline Markdown syntax & smart punctuation.
    let want = normalize_plain_chars(needle);
    if want.is_empty() {
        return None;
    }
    let mapped = build_aligned_plain(src, scope.clone());
    if mapped.len() < want.len() {
        return None;
    }
    let mut best_m: Option<(usize, usize)> = None;
    for i in 0..=mapped.len() - want.len() {
        if mapped[i..i + want.len()].iter().zip(&want).all(|((c, _, _), w)| c == w) {
            let dist = i.abs_diff(hint);
            if best_m.is_none_or(|(_, d)| dist < d) {
                best_m = Some((i, dist));
            }
        }
    }
    let (idx, _) = best_m?;
    let raw = mapped[idx].1..mapped[idx + want.len() - 1].2;
    Some(expand_inline_wrappers(src, raw, &scope))
}

/// Maps a Preview text selection back to its Markdown source slice (for `Copy Markdown` /
/// `Copy quote`) and optional exact byte range in `src` (for `Highlight ==`). Falls back to the
/// plain selected text when no exact source mapping exists.
pub fn selection_markdown(
    src: &str,
    doc: &Doc,
    block_span: Option<(usize, usize)>,
    selected: &str,
    hint_offset: usize,
) -> (String, Option<std::ops::Range<usize>>) {
    if let Some((first, last)) = block_span
        && let (Some(b0), Some(b1)) = (doc.blocks.get(first), doc.blocks.get(last))
    {
        if first == last {
            let scope = block_byte_range(src, b0.lines.clone());
            if let Some(r) = find_in_scope(src, scope, selected, hint_offset) {
                return (src[r.clone()].to_string(), Some(r));
            }
        } else {
            let lines: Vec<&str> = selected.lines().filter(|l| !l.trim().is_empty()).collect();
            if let (Some(&first_line), Some(&last_line)) = (lines.first(), lines.last()) {
                let s0 = block_byte_range(src, b0.lines.clone());
                let s1 = block_byte_range(src, b1.lines.clone());
                if let (Some(r0), Some(r1)) = (find_in_scope(src, s0, first_line, hint_offset), find_in_scope(src, s1, last_line, 0))
                    && r0.start < r1.end
                {
                    return (src[r0.start..r1.end].to_string(), None);
                }
            }
        }
    }
    if let Some(r) = find_in_scope(src, 0..src.len(), selected, hint_offset) {
        return (src[r.clone()].to_string(), Some(r));
    }
    (selected.to_string(), None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn rd_20_21_steps() {
        assert_eq!(line_step(14.0), 67.0);
        assert_eq!(page_step(14.0, 700.0), 620.0);
        assert_eq!(page_step(14.0, 100.0), 67.0);
    }

    #[test]
    fn rd_22_a_key_inside_a_glide_continues_from_its_target() {
        assert_eq!(glide_from(10.0, Some((77.0, 1.0)), 1.05), 77.0);
        assert_eq!(glide_from(10.0, Some((77.0, 1.0)), 1.2), 10.0);
        assert_eq!(glide_from(10.0, None, 1.0), 10.0);
    }

    #[test]
    fn rd_38_progress() {
        assert_eq!(progress(40, 100, 0.0, 1000.0, 500.0), 0.0);
        assert_eq!(progress(40, 100, 1000.0, 1000.0, 500.0), 1.0);
        assert_eq!(progress(40, 100, 200.0, 1000.0, 500.0), 0.4);
        // Over the last screen it eases toward 1: half a view left is half way.
        assert!((progress(40, 100, 750.0, 1000.0, 500.0) - 0.7).abs() < 1e-5);
        assert!(progress(0, 100, 2.0, 300.0, 500.0) < 0.01, "a short page reads 0 at its top");
        assert!((progress(0, 100, 150.0, 300.0, 500.0) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn rd_57_58_find_order() {
        let m = |block| Match { pid: 0, block, k: 0 };
        let ms = [m(1), m(3), m(3), m(7)];
        assert_eq!(first_match(&ms, 2), 1);
        assert_eq!(first_match(&ms, 9), 0);
        assert_eq!((step(3, 4, true), step(0, 4, false), step(0, 0, true)), (0, 3, 0));
    }

    /// VER-32, SB-29: one scroll offset moves the outline panel's highlight and the shelf's
    /// current entry through their live colours, with no view run. The panel marks its first row
    /// above the first heading; the shelf marks nothing there.
    #[test]
    fn both_outlines_follow_the_scroll() {
        let mut map = PageMap::default();
        map.reading = true;
        map.set_rows(Some(1), 14.0, || (0..10).map(|i| format!("b{i}")).collect(), || vec![0.0; 10], 100.0);
        let rows = |n: usize| (0..n).map(|_| Mark { fill: Live::new(Color::TRANSPARENT), ink: Live::new(Color::BLACK), on: [Color::WHITE, Color::WHITE], off: [Color::TRANSPARENT, Color::BLACK] }).collect::<Vec<_>>();
        map.outline = Marks { heads: vec![(2, Some(0)), (4, Some(1)), (7, Some(2))], first_row: Some(0), marks: rows(3), marked: None };
        map.shelf = Marks { heads: vec![(4, Some(0)), (7, Some(1))], first_row: None, marks: rows(2), marked: None };
        let inks = |m: &Marks| m.marks.iter().map(|r| r.ink.get() == Color::WHITE).collect::<Vec<_>>();
        map.mark([0.0, 900.0, 400.0, 800.0]);
        assert_eq!((map.outline.marked, map.shelf.marked), (Some(0), None), "above the first H1 the shelf marks nothing");
        assert_eq!((inks(&map.outline), inks(&map.shelf)), (vec![true, false, false], vec![false, false]));
        map.mark([350.0, 900.0, 400.0, 800.0]);
        assert_eq!((inks(&map.outline), inks(&map.shelf)), (vec![false, true, false], vec![true, false]), "block 4 is at the view's top");
        map.mark([900.0, 900.0, 400.0, 800.0]);
        assert_eq!((inks(&map.outline), inks(&map.shelf)), (vec![false, false, true], vec![false, true]));
    }

    #[test]
    fn outline_reaches_last_heading_at_bottom_in_preview_and_source() {
        let rows = |n: usize| (0..n).map(|_| Mark { fill: Live::new(Color::TRANSPARENT), ink: Live::new(Color::BLACK), on: [Color::WHITE, Color::WHITE], off: [Color::TRANSPARENT, Color::BLACK] }).collect::<Vec<_>>();

        // Preview: last heading sits in the lower half of the final viewport (y=1200 with max=900, vh=600).
        let mut map = PageMap::default();
        map.reading = true;
        map.set_rows(Some(1), 14.0, || (0..15).map(|i| format!("b{i}")).collect(), || vec![0.0; 15], 100.0);
        map.outline = Marks { heads: vec![(0, Some(0)), (6, Some(1)), (12, Some(2))], first_row: Some(0), marks: rows(3), marked: None };
        map.mark([0.0, 900.0, 600.0, 800.0]);
        assert_eq!(map.outline.marked, Some(0));
        map.mark([900.0, 900.0, 600.0, 800.0]);
        assert_eq!(map.outline.marked, Some(2), "scrolling to bottom selects the last heading even below offset+100");

        // Source mode: live outline updates smoothly on hand scroll all the way to the last heading.
        let mut smap = PageMap::default();
        smap.writing = true;
        smap.lines = 100;
        smap.content_laid_out(40.0);
        smap.field_laid_out(100.0, 2000.0); // top=60, h=2000 -> text ends at 2060
        smap.outline = Marks { heads: vec![(0, Some(0)), (50, Some(1)), (92, Some(2))], first_row: Some(0), marks: rows(3), marked: None };
        let bar = Live::new([0.0; 4]);
        smap.follow([0.0, 1760.0, 600.0, 800.0], true, &bar);
        assert_eq!(smap.outline.marked, Some(0));
        smap.follow([1000.0, 1760.0, 600.0, 800.0], true, &bar);
        assert_eq!(smap.outline.marked, Some(1));
        smap.follow([1460.0, 1760.0, 600.0, 800.0], true, &bar);
        assert_eq!(smap.outline.marked, Some(2), "scrolling to end of source text selects the last heading");
    }

    #[test]
    fn rd_62_to_66_link_targets() {
        let root = Path::new("/notes");
        assert_eq!(target("#intro", root, "a/b.md"), Target::Anchor("intro".into()));
        assert_eq!(target("https://x.org", root, "b.md"), Target::Web("https://x.org".into()));
        assert_eq!(target("MAILTO:me@x.org", root, "b.md"), Target::Web("MAILTO:me@x.org".into()));
        assert_eq!(target("javascript:alert(1)", root, "b.md"), Target::None);
        assert_eq!(target("../c.MD#Two", root, "a/b.md"), Target::Note("c.MD".into(), Some("Two".into())));
        assert_eq!(target("d%20e.markdown", root, "a/b.md"), Target::Note("a/d e.markdown".into(), None));
        assert_eq!(target("c.md#x", root, "a/b.md"), Target::Note("a/c.md".into(), Some("x".into())), "relative to the note's folder");
        assert_eq!(target("b.md#x", root, "a/b.md"), Target::Anchor("x".into()), "the same note by name");
        assert_eq!(target("./b.md#x", root, "b.md"), Target::Anchor("x".into()), "the same note");
        assert_eq!(target("../../out.md", root, "b.md"), Target::File("/out.md".into()), "outside the folder");
        assert_eq!(target("pic.png", root, "a/b.md"), Target::File("/notes/a/pic.png".into()));
    }

    #[test]
    fn rd_68_source_lines() {
        assert_eq!(source_lines("a\nb\nc\nd", 1..3), "b\nc");
    }

    #[test]
    fn help_scroll_hand_clears_stale_glide_and_preserves_momentum() {
        let mut hs = HelpScroll::default();
        hs.on_offset([0.0, 300.0, 300.0, 472.0], false, 0.1);
        hs.glide = Some((300.0, 0.40));
        // Wheel up arrives within KEY_GLIDE: clears stale End glide target immediately.
        hs.on_offset([270.0, 300.0, 300.0, 472.0], true, 0.44);
        assert!(hs.glide.is_none(), "hand scroll clears stale key glide");
        hs.on_offset([230.0, 300.0, 300.0, 472.0], true, 0.46);
        let from_up = hs.step_from(-48.0, 0.48);
        assert!(from_up < 230.0, "same-direction key preserves wheel momentum: {from_up}");
        let from_down = hs.step_from(48.0, 0.48);
        assert_eq!(from_down, 230.0, "opposite-direction key starts from current offset");
    }

    #[test]
    fn preview_undo_redo_reverts_and_reapplies_task_toggle() {
        let dir = std::env::temp_dir().join(format!("quire-preview-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Tasks.md"), "# Tasks\n\n- [ ] First task\n").unwrap();

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(dir.clone(), tx);
            s.open_file("Tasks.md", None, tx);
            s.mode = crate::app::Mode::Preview;
            s.toggle_task(2, true);
        });
        assert!(rt.state.active_text().contains("- [x] First task"));
        rt.update(|s, tx| s.reader_undo(false, tx));
        assert!(rt.state.active_text().contains("- [ ] First task"), "Ctrl+Z in Preview must undo task toggle");
        rt.update(|s, tx| s.reader_undo(true, tx));
        assert!(rt.state.active_text().contains("- [x] First task"), "Ctrl+Shift+Z in Preview must redo task toggle");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reconcile_keeps_duplicate_sibling_keys_stable_across_single_block_edit() {
        let src = "# Doc\n\n---\n\n- A\n- B\n\n---\n\n- A\n- B\n\n---\n\n- A\n- B\n";
        let old_doc = blocks::build(src);
        let old_keys: Vec<String> = old_doc.blocks.iter().map(block_key).collect();
        // Edit the first bullet list (lines 4..6) to a shorter list.
        let edited = "# Doc\n\n---\n\n- Changed\n\n---\n\n- A\n- B\n\n---\n\n- A\n- B\n";
        let new_doc = blocks::build(edited);
        let mut seq = 0;
        let rec = reconcile_block_keys(&old_doc.blocks, &old_keys, &new_doc.blocks, Some((4..6, 4..5)), 0, &mut seq);

        assert_eq!(rec.keys.len(), new_doc.blocks.len());
        // Edited block (index 2) keeps its exact previous key and is chosen as anchor.
        assert_eq!(rec.keys[2], old_keys[2], "edited block keeps its row key to resize in place");
        assert_eq!(rec.anchor_key.as_deref(), Some(old_keys[2].as_str()), "scroll anchor stays at edited block top");
        // Every untouched sibling before and after — including later identical lists and rules — keeps its exact key.
        for i in 0..old_keys.len() {
            assert_eq!(rec.keys[i], old_keys[i], "block {i} key must remain stable across duplicate ordinal shift");
        }
        let unique: HashSet<&str> = rec.keys.iter().map(String::as_str).collect();
        assert_eq!(unique.len(), rec.keys.len(), "all reconciled row keys must be unique");
    }

    #[test]
    fn reconcile_section_insert_and_delete_preserves_unchanged_blocks() {
        let src = "## S1\n\nPara A\n\n- Bullet 1\n- Bullet 2\n\nPara B\n\n## S2\n\n- Bullet 1\n- Bullet 2\n";
        let old_doc = blocks::build(src);
        let old_keys: Vec<String> = old_doc.blocks.iter().map(block_key).collect();
        let mut seq = 0;

        // 1. Insert a new paragraph inside Section 1 after the heading (`E` section edit).
        let inserted = "## S1\n\nInserted\n\nPara A\n\n- Bullet 1\n- Bullet 2\n\nPara B\n\n## S2\n\n- Bullet 1\n- Bullet 2\n";
        let ins_doc = blocks::build(inserted);
        let rec_ins = reconcile_block_keys(&old_doc.blocks, &old_keys, &ins_doc.blocks, Some((0..9, 0..11)), 0, &mut seq);
        assert_eq!(rec_ins.keys[0], old_keys[0], "section heading keeps key");
        assert_ne!(rec_ins.keys[1], old_keys[1], "inserted paragraph gets fresh key");
        assert_eq!(rec_ins.keys[2], old_keys[1], "Para A keeps its own key via LCS");
        assert_eq!(rec_ins.keys[3], old_keys[2], "List keeps its own key via LCS");
        assert_eq!(rec_ins.keys[4], old_keys[3], "Para B keeps its own key via LCS");
        assert_eq!(rec_ins.keys[5], old_keys[4], "## S2 keeps its key");
        assert_eq!(rec_ins.keys[6], old_keys[5], "S2 duplicate list keeps its key");
        assert_eq!(rec_ins.anchor_key.as_deref(), Some(old_keys[0].as_str()));
        assert_eq!(rec_ins.keys.iter().collect::<HashSet<_>>().len(), rec_ins.keys.len());

        // 2. Delete middle paragraph Para A from Section 1 (`E` section edit).
        let deleted = "## S1\n\n- Bullet 1\n- Bullet 2\n\nPara B\n\n## S2\n\n- Bullet 1\n- Bullet 2\n";
        let del_doc = blocks::build(deleted);
        let rec_del = reconcile_block_keys(&old_doc.blocks, &old_keys, &del_doc.blocks, Some((0..9, 0..7)), 0, &mut seq);
        assert_eq!(rec_del.keys[0], old_keys[0], "section heading keeps key");
        assert_eq!(rec_del.keys[1], old_keys[2], "List keeps its exact key without stealing Para A's");
        assert_eq!(rec_del.keys[2], old_keys[3], "Para B keeps its exact key without stealing List's");
        assert_eq!(rec_del.keys[3], old_keys[4], "## S2 keeps its key");
        assert_eq!(rec_del.keys[4], old_keys[5], "S2 duplicate list keeps its key");
        assert_eq!(rec_del.keys.iter().collect::<HashSet<_>>().len(), rec_del.keys.len());
    }

    #[test]
    fn reconcile_repeated_edits_never_collide_on_reused_text() {
        let doc1 = blocks::build("Alpha\n\nGamma\n");
        let keys1: Vec<String> = doc1.blocks.iter().map(block_key).collect();
        let mut seq = 0;

        // Edit block 0: "Alpha" -> "Beta" (keeps Alpha's old key).
        let doc2 = blocks::build("Beta\n\nGamma\n");
        let rec2 = reconcile_block_keys(&doc1.blocks, &keys1, &doc2.blocks, Some((0..1, 0..1)), 0, &mut seq);
        assert_eq!(rec2.keys[0], keys1[0]);
        assert_eq!(rec2.keys[1], keys1[1]);

        // Edit block 1: "Gamma" -> "Alpha" (plus split into a second "Alpha" block).
        let doc3 = blocks::build("Beta\n\nAlpha\n\nAlpha\n");
        let rec3 = reconcile_block_keys(&doc2.blocks, &rec2.keys, &doc3.blocks, Some((2..3, 2..5)), 0, &mut seq);
        assert_eq!(rec3.keys[0], keys1[0], "block 0 still keeps its key");
        assert_eq!(rec3.keys[1], keys1[1], "block 1 keeps its own key");
        assert!(rec3.keys[2].starts_with("pb-"), "inserted block key keeps pb- prefix for selection");
        assert_eq!(rec3.keys.iter().collect::<HashSet<_>>().len(), 3, "zero duplicate keys after text reuse");
    }

    #[test]
    fn bloom_state_machine_dwell_grace_escape_space_and_invalidation() {
        use crate::motion::InputSource;

        let mut b = Bloom::default();
        let fn1 = BloomTarget::Footnote("fn-1".into());
        let wiki = BloomTarget::Wiki("Design".into());
        let r1 = [200.0, 120.0, 10.0, 14.0];
        let r2 = [320.0, 160.0, 56.0, 18.0];
        let ctx = Some(("Note.md".to_string(), Some(1)));

        // 1. Crossing prose (< 120 ms) never opens or flickers.
        assert!(b.on_link_hover(Some((fn1.clone(), r1)), false, 1.0, false).is_some());
        let (changed, _, wake) = b.poll(1.08, true, false, 0.0, ctx.clone(), None);
        assert!(!changed && b.open.is_none() && wake.is_some());
        b.on_link_hover(None, false, 1.09, false);
        let (changed, _, _) = b.poll(1.30, true, false, 0.0, ctx.clone(), None);
        assert!(!changed && b.open.is_none(), "leaving before 120 ms cancels dwell cleanly");

        // 2. Holding mouse button while dragging text blocks hover bloom.
        assert!(b.on_link_hover(Some((fn1.clone(), r1)), true, 2.0, false).is_none());
        let (changed, _, _) = b.poll(2.20, true, false, 0.0, ctx.clone(), None);
        assert!(!changed && b.open.is_none());

        // 3. Hovering >= 120 ms opens the pointer bloom card.
        b.on_link_hover(Some((fn1.clone(), r1)), false, 3.0, false);
        let (changed, _, _) = b.poll(3.11, true, false, 0.0, ctx.clone(), None);
        assert!(!changed && b.open.is_none());
        let (changed, instant, _) = b.poll(3.125, true, false, 0.0, ctx.clone(), None);
        assert!(changed && !instant);
        assert_eq!(b.open, Some(OpenBloom { target: fn1.clone(), rect: r1, source: InputSource::Pointer }));

        // 4. Leaving marker starts 160 ms exit grace; entering card cancels it.
        assert!(b.on_link_hover(None, false, 3.20, false).is_some());
        let (changed, _, _) = b.poll(3.30, true, false, 0.0, ctx.clone(), None);
        assert!(!changed && b.open.is_some(), "still inside 160 ms grace");
        assert!(b.on_card_hover(true, 3.31).is_none());
        let (changed, _, _) = b.poll(3.80, true, false, 0.0, ctx.clone(), None);
        assert!(!changed && b.open.is_some(), "hovering card keeps bloom open indefinitely");

        // 5. Leaving card closes after 160 ms exit grace.
        assert!(b.on_card_hover(false, 4.00).is_some());
        let (changed, _, _) = b.poll(4.15, true, false, 0.0, ctx.clone(), None);
        assert!(!changed && b.open.is_some());
        let (changed, instant, _) = b.poll(4.165, true, false, 0.0, ctx.clone(), None);
        assert!(changed && !instant && b.open.is_none());

        // 6. Esc dismisses and suppresses re-open until pointer leaves marker.
        b.on_link_hover(Some((fn1.clone(), r1)), false, 5.0, false);
        b.poll(5.13, true, false, 0.0, ctx.clone(), None);
        assert!(b.open.is_some());
        assert!(b.dismiss_escape());
        assert!(b.open.is_none());
        assert!(b.on_link_hover(Some((fn1.clone(), r1)), false, 5.20, false).is_none());
        b.poll(5.50, true, false, 0.0, ctx.clone(), None);
        assert!(b.open.is_none(), "Esc suppresses re-open while pointer stays on same marker");
        b.on_link_hover(None, false, 5.60, false);
        assert!(b.on_link_hover(Some((fn1.clone(), r1)), false, 5.70, false).is_some(), "leaving clears suppression");

        // 7. Space opens immediately with Keyboard source and toggles closed on second Space.
        let (changed, closed) = b.toggle_keyboard(wiki.clone(), r2, 40.0, ctx.clone());
        assert!(changed && !closed);
        assert_eq!(b.open, Some(OpenBloom { target: wiki.clone(), rect: r2, source: InputSource::Keyboard }));
        // Focus staying on the wikilink keeps it open; moving focus away closes immediately.
        let (changed, _, _) = b.poll(6.0, true, false, 40.0, ctx.clone(), Some("wiki:Design"));
        assert!(!changed && b.open.is_some());
        // Scrolling closes immediately.
        let (changed, instant, _) = b.poll(6.05, true, false, 64.0, ctx.clone(), Some("wiki:Design"));
        assert!(changed && instant && b.open.is_none(), "scrolling closes open bloom immediately");

        // 8. Opening a layer or leaving Preview closes immediately.
        b.toggle_keyboard(wiki.clone(), r2, 40.0, ctx.clone());
        let (changed, instant, _) = b.poll(6.2, true, true, 40.0, ctx.clone(), Some("wiki:Design"));
        assert!(changed && instant && b.open.is_none(), "opening a layer closes bloom immediately");
        b.toggle_keyboard(wiki.clone(), r2, 40.0, ctx.clone());
        let (changed, instant, _) = b.poll(6.3, false, false, 40.0, ctx.clone(), Some("wiki:Design"));
        assert!(changed && instant && b.open.is_none(), "leaving Preview closes bloom immediately");
        b.toggle_keyboard(wiki.clone(), r2, 40.0, ctx.clone());
        let (changed, closed) = b.toggle_keyboard(wiki, r2, 40.0, ctx);
        assert!(changed && closed && b.open.is_none(), "second Space toggles closed");
    }

    #[test]
    fn bloom_excerpts_handle_footnotes_headings_missing_and_never_leak_locked_notes() {
        let dir = std::env::temp_dir().join(format!("quire-bloom-excerpts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Main.md"),
            "# Main\n\nClaim with footnote[^1] and links [[Guide]], [[Guide#Typography]], [[Secret]], [[Missing]].\n\n[^1]: First footnote **details** for readers.\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("Guide.md"),
            "---\ntags: [ref]\n---\n\n# Guide\n\nLead overview paragraph for the guide.\n\n## Typography\n\nMeasure stays around 68 characters for comfortable scanning.\n\n## Next\n\nOther section.\n",
        )
        .unwrap();
        let sealed = "%QUIRE-LOCKED-NOTE v1 pbkdf2-sha256 600000 AAAAAAAAAAAAAAAAAAAAAA==\n\nThis note is locked with a password. Open it in Quire to read it.\n\nVE9QIFNFQ1JFVCBQTEFJTlRFWFQ=\n";
        std::fs::write(dir.join("Secret.md"), sealed).unwrap();

        let app = crate::app::init();
        let mut rt = rune::Runtime::new(app, crate::ui::view, (1280.0, 800.0), rune::Env { system_dark: false, scale: 1.0 });
        rt.update(|s, tx| {
            s.open_vault(dir.clone(), tx);
            s.open_file("Main.md", None, tx);
            s.mode = crate::app::Mode::Preview;
        });

        let fn_c = rt.state.bloom_content(&BloomTarget::Footnote("fn-1".into())).expect("footnote bloom");
        assert_eq!(
            fn_c,
            BloomContent::Footnote {
                number: 1,
                label: "1".into(),
                excerpt: "First footnote details for readers.".into(),
                anchor: "fn-1".into(),
            }
        );

        let wiki_c = rt.state.bloom_content(&BloomTarget::Wiki("Guide".into())).expect("wiki bloom");
        assert_eq!(
            wiki_c,
            BloomContent::Wiki {
                title: "Guide".into(),
                heading: None,
                excerpt: "Lead overview paragraph for the guide.\nTypography\nMeasure stays around 68 characters for comfortable scanning.\nNext\nOther section.".into(),
                target: "Guide".into(),
            }
        );

        let heading_c = rt.state.bloom_content(&BloomTarget::Wiki("Guide#Typography".into())).expect("heading bloom");
        assert_eq!(
            heading_c,
            BloomContent::Wiki {
                title: "Guide".into(),
                heading: Some("Typography".into()),
                excerpt: "Measure stays around 68 characters for comfortable scanning.".into(),
                target: "Guide#Typography".into(),
            }
        );

        let locked_c = rt.state.bloom_content(&BloomTarget::Wiki("Secret".into())).expect("locked bloom");
        assert_eq!(
            locked_c,
            BloomContent::Locked { title: "Secret".into(), target: "Secret".into() },
            "sealed locked note must never expose plaintext or ciphertext in bloom card"
        );

        let missing_c = rt.state.bloom_content(&BloomTarget::Wiki("Missing".into())).expect("missing bloom");
        assert_eq!(
            missing_c,
            BloomContent::Missing { title: "Missing".into(), target: "Missing".into() }
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn selection_bar_markdown_quote_highlight_and_task_helpers() {
        let src = "# Title\n\nRead the **quick brown** fox and `code` -- it's [great](https://example.com)!\n";
        let doc = blocks::build(src);
        let (md, range) = selection_markdown(src, &doc, Some((1, 1)), "quick brown", 9);
        assert_eq!(md, "**quick brown**");
        assert_eq!(&src[range.clone().unwrap()], "**quick brown**");

        let (md_mixed, range_mixed) = selection_markdown(src, &doc, Some((1, 1)), "the quick brown fox", 5);
        assert_eq!(md_mixed, "the **quick brown** fox");
        assert_eq!(&src[range_mixed.unwrap()], "the **quick brown** fox");

        let (md_smart, _) = selection_markdown(src, &doc, Some((1, 1)), "– it’s great", 30);
        assert_eq!(md_smart, "-- it's [great](https://example.com)");

        assert_eq!(quote_markdown("Line one\n\nLine two"), "> Line one\n>\n> Line two");

        let (hr, hrep, added) = highlight_splice("Hello world today", 5..12).unwrap();
        assert!(added);
        assert_eq!(hr, 6..11);
        assert_eq!(hrep, "==world==");

        let (ur, urep, uadded) = highlight_splice("Hello ==world== today", 8..13).unwrap();
        assert!(!uadded);
        assert_eq!(ur, 6..15);
        assert_eq!(urep, "world");

        assert!(highlight_splice("One\n\nTwo", 0..8).is_none());

        let (tr1, trep1) = append_task_splice("# Note\n\nBody.\n", "Follow\n  up   soon").unwrap();
        let after1 = format!("{}{trep1}{}", &"# Note\n\nBody.\n"[..tr1.start], &"# Note\n\nBody.\n"[tr1.end..]);
        assert_eq!(after1, "# Note\n\nBody.\n\n- [ ] Follow up soon\n");

        let (tr2, trep2) = append_task_splice(&after1, "Second item").unwrap();
        let after2 = format!("{}{trep2}{}", &after1[..tr2.start], &after1[tr2.end..]);
        assert_eq!(after2, "# Note\n\nBody.\n\n- [ ] Follow up soon\n- [ ] Second item\n");
    }

    #[test]
    fn preview_typeset_layout_picker_sidenotes_booktabs_and_undo() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("quire-preview-typeset-{}", std::process::id()));
        let md = concat!(
            "# Book Essay\n\n",
            "He said \"hello -- it's typeset...\"[^1]\n\n",
            "---\n\n",
            "| Item | Year |\n| --- | ---: |\n| Onyx | 2026 |\n\n",
            "[^1]: A Tufte-style margin sidenote.\n",
        );
        let mut rt = crate::scroll_tests::vault(&dir, &[("Essay.md", md)], crate::watch::EVERY);
        rt.on_key = Some(crate::keys::on_key);
        rt.set_viewport((1280.0, 800.0), 1.0);
        rt.update(|s, tx| {
            s.persist.left_open = false;
            s.persist.right_open = false;
            s.open_file("Essay.md", None, tx);
            s.show_mode(Mode::Preview, tx);
            s.keys_to_note(tx);
        });
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }

        // 1. Default layout mounts preview-layout button and has no typeset ornaments or sidenotes.
        assert_eq!(rt.state.preview_layout(), crate::front_matter::PreviewLayout::Default);
        assert!(rt.find("preview-layout").is_some(), "titlebar mounts preview-layout button in Preview");
        assert!(rt.find("typeset-title-rule").is_none());
        assert!(rt.find("sidenote:1").is_none());

        // 2. Pressing `L` opens the unified layout picker with Default & Typeset tiles; pressing `2` selects Typeset.
        rt.key(rune::KeyEvent { key: rune::Key::Text("L".into()), mods: rune::Mods { shift: true, ..Default::default() } });
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.find("layouts").is_some(), "L opens unified layout picker in Preview");
        assert!(rt.find("layout-default").is_some() && rt.find("layout-typeset").is_some(), "picker shows Default and Typeset tiles");

        rt.key(rune::KeyEvent { key: rune::Key::Text("2".into()), mods: rune::Mods::default() });
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.find("layouts").is_none(), "picking Typeset closes layout picker");
        assert_eq!(rt.state.preview_layout(), crate::front_matter::PreviewLayout::Typeset);
        assert!(rt.state.active_text().contains("preview-layout: typeset"), "writes preview-layout front matter");

        // 3. Typeset renders centered H1 rule, typographic asterism, smart punctuation, and Tufte right-margin sidenote.
        assert!(rt.find("typeset-title-rule").is_some(), "Typeset renders centered ornamental title rule");
        assert!(rt.find("typeset-asterism").is_some(), "Typeset renders typographic asterism for HR");
        let els = rt.elements();
        let sn = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("sidenote:1")).expect("Typeset renders right-margin sidenote:1");
        assert!(sn.rect[0] > 600.0, "sidenote sits in the right margin: {:?}", sn.rect);
        let has_smart = els.iter().any(|e| {
            !e.exiting && e.text.as_deref().is_some_and(|t| t.contains('\u{201C}') && t.contains('\u{2013}') && t.contains('\u{2026}'))
        });
        assert!(has_smart, "Typeset applies smart curly quotes, en-dash, and ellipsis to prose");

        // 4. Narrowing viewport gracefully falls back to bottom footnotes instead of overlapping sidenotes.
        rt.set_viewport((680.0, 800.0), 1.0);
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.find("sidenote:1").is_none(), "narrow viewport hides margin sidenotes");
        assert!(rt.find("fn-1").is_some(), "narrow viewport renders classic bottom footnotes");

        // 5. Switching back to Default removes front matter and Ctrl+Z restores Typeset.
        rt.update(|s, tx| s.preview_set_layout(crate::front_matter::PreviewLayout::Default, tx));
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.preview_layout(), crate::front_matter::PreviewLayout::Default);
        assert!(!rt.state.active_text().contains("preview-layout"), "Default clears preview-layout front matter");
        rt.update(|s, tx| s.reader_undo(false, tx));
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.preview_layout(), crate::front_matter::PreviewLayout::Typeset, "Ctrl+Z restores Typeset layout");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn preview_typeset_centering_latex_elements_and_collision_free_sidenotes() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("quire-preview-typeset-center-{}", std::process::id()));

        // A. Note WITHOUT footnotes: reading column MUST be dead-centered in the reading area,
        // both with sidebars closed and with the left sidebar docked open.
        let no_notes_md = concat!(
            "---\npreview-layout: typeset\n---\n\n",
            "# On the Art of Typesetting\n\n",
            "December 2026\n\n",
            "> Simplicity is prerequisite for reliability.\n> -- Edsger Dijkstra\n\n",
            "In the beginning, book typography established generous margins, crisp serif proportions, and calm vertical rhythm across every printed page using HTTP and APIs.\n\n",
            "> [!NOTE]\n> Theorem boxes use clean hairlines instead of tinted web cards.\n\n",
            "| Metric | Value |\n| --- | ---: |\n| Measure | 66 |\n",
        );
        let mut rt = crate::scroll_tests::vault(&dir, &[("Clean.md", no_notes_md)], crate::watch::EVERY);
        rt.set_viewport((1280.0, 800.0), 1.0);
        rt.update(|s, tx| {
            s.persist.left_open = false;
            s.persist.right_open = false;
            s.open_file("Clean.md", None, tx);
            s.show_mode(Mode::Preview, tx);
        });
        for _ in 0..40 {
            rt.frame(1.0 / 60.0);
        }

        let els = rt.elements();
        let opening = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some("typeset-opening")).expect("opening lead-in paragraph mounts");
        let left_margin = opening.rect[0];
        let right_margin = 1280.0 - (opening.rect[0] + opening.rect[2]);
        assert!(
            (left_margin - right_margin).abs() <= 1.5,
            "note without footnotes is dead-centered at 1280px: left={left_margin} right={right_margin} rect={:?}",
            opening.rect
        );
        assert!(rt.find("typeset-byline").is_some(), "short line under H1 mounts as centered typeset-byline");
        assert!(rt.find("typeset-epigraph").is_some(), "opening quote mounts as typeset-epigraph");
        assert!(rt.find("typeset-attribution").is_some(), "epigraph attribution mounts right-aligned");

        // Verify booktabs table is centered inside the reading column.
        let tbl = els.iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("table-wrap:"))).expect("booktabs table mounts");
        let col_mid = opening.rect[0] + opening.rect[2] * 0.5;
        let tbl_mid = tbl.rect[0] + tbl.rect[2] * 0.5;
        assert!(
            (col_mid - tbl_mid).abs() <= 2.0,
            "booktabs table is centered inside prose column: col_mid={col_mid} tbl_mid={tbl_mid}"
        );

        // With docked left sidebar open (249 pt), prose remains dead-centered inside the remaining reading area!
        rt.update(|s, _| {
            s.persist.left_open = true;
            s.persist.right_open = false;
        });
        for _ in 0..40 {
            rt.frame(1.0 / 60.0);
        }
        let els_sb = rt.elements();
        let doc_scroll = els_sb.iter().find(|e| !e.exiting && e.key.as_deref() == Some("doc-scroll")).expect("doc-scroll");
        let opening_sb = els_sb.iter().find(|e| !e.exiting && e.key.as_deref() == Some("typeset-opening")).expect("opening with sidebar");
        let sb_left = opening_sb.rect[0] - doc_scroll.rect[0];
        let sb_right = (doc_scroll.rect[0] + doc_scroll.rect[2]) - (opening_sb.rect[0] + opening_sb.rect[2]);
        assert!(
            (sb_left - sb_right).abs() <= 1.5,
            "note without footnotes stays dead-centered with docked sidebar: left={sb_left} right={sb_right}"
        );

        // B. Note WITH consecutive multi-line sidenotes: spread is balanced at 1280px, prose stays
        // dead-centered on ultrawide 1600px, and consecutive sidenotes NEVER overlap vertically.
        let notes_md = concat!(
            "---\npreview-layout: typeset\n---\n\n",
            "# Marginalia\n\n",
            "Short first line.[^1]\n\n",
            "Short second line.[^2]\n\n",
            "[^1]: First multi-line Tufte sidenote that wraps across several lines in the right margin to test vertical clearance.\n",
            "[^2]: {-} An unnumbered margin note right after the first sidenote that must never collide with sidenote one.\n",
        );
        let dir2 = std::env::temp_dir().join(format!("quire-preview-typeset-sn-{}", std::process::id()));
        let mut rt2 = crate::scroll_tests::vault(&dir2, &[("Notes.md", notes_md)], crate::watch::EVERY);
        rt2.set_viewport((1280.0, 800.0), 1.0);
        rt2.update(|s, tx| {
            s.persist.left_open = false;
            s.persist.right_open = false;
            s.open_file("Notes.md", None, tx);
            s.show_mode(Mode::Preview, tx);
        });
        for _ in 0..40 {
            rt2.frame(1.0 / 60.0);
        }
        let els2 = rt2.elements();
        let sn1 = els2.iter().find(|e| !e.exiting && e.key.as_deref() == Some("sidenote:1")).expect("sidenote:1");
        let sn2 = els2.iter().find(|e| !e.exiting && e.key.as_deref() == Some("sidenote:2")).expect("sidenote:2");
        assert!(
            sn2.rect[1] >= sn1.rect[1] + sn1.rect[3] - 0.5,
            "consecutive sidenotes never overlap vertically: sn1={:?} sn2={:?}",
            sn1.rect,
            sn2.rect
        );
        // At 1280px (no sidebars), right margin of a centered column already exceeds sidenote reach,
        // so the main prose column stays dead-centered while sidenotes hang gracefully in the margin.
        let p1 = els2
            .iter()
            .find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with("Short first")))
            .expect("first paragraph");
        let prose_left = p1.rect[0];
        let prose_right = 1280.0 - (p1.rect[0] + p1.rect[2]);
        assert!(
            (prose_left - prose_right).abs() <= 1.5,
            "prose stays dead-centered at 1280px when right margin fits sidenotes: left={prose_left} right={prose_right}"
        );

        // At 1000px (medium viewport), centered right margin is narrower than sidenote reach, so
        // the combined [prose + gap + sidenote] spread centers symmetrically across the viewport.
        rt2.set_viewport((1000.0, 800.0), 1.0);
        for _ in 0..8 {
            rt2.frame(1.0 / 60.0);
        }
        let els_med = rt2.elements();
        let p1_med = els_med
            .iter()
            .find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with("Short first")))
            .expect("first paragraph medium");
        let sn1_med = els_med.iter().find(|e| !e.exiting && e.key.as_deref() == Some("sidenote:1")).expect("sidenote:1 medium");
        let spread_left = p1_med.rect[0];
        let spread_right = 1000.0 - (sn1_med.rect[0] + sn1_med.rect[2]);
        assert!(
            (spread_left - spread_right).abs() <= 4.0,
            "spread [prose + gap + sidenote] centers symmetrically at 1000px: left={spread_left} right={spread_right}"
        );

        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }
}
