//! Domain model and hover/preview state machine for the redesigned top tab bar:
//! one active pill tab in the bar (`^1`), a folder-coloured rail pill for all other (hidden)
//! open tabs, a folder-grouped hidden-tabs dropdown (`^2`..`^9`), and a hovered-row preview card.
//!
//! Pure UI-free state and projection so the bar, rail lines, dropdown rows, and `Ctrl+1..9`
//! shortcuts always agree on one canonical ordering.

use crate::app::Shelved;
use crate::md;

/// Number of pill tabs displayed directly in the bar (single active tab).
pub const MAX_BAR_TABS: usize = 1;

/// Hover delay before the dropdown preview card appears on initial row hover.
pub const PREVIEW_SHOW_DELAY_SECS: f64 = 0.15;

/// Grace delay before the active tab pill or hidden-tabs rail pill folds back after pointer exit,
/// preventing small vertical drift in the title bar from pulling `×` buttons away from the cursor.
pub const TAB_COLLAPSE_DELAY_SECS: f64 = 0.42;

/// Deterministic folder key for non-note views (`Canvas`, `Attachments`).
pub const VIEWS_GROUP_KEY: &str = "__views__";

/// Folder metadata and display title for one [`Shelved`] tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabMeta {
    /// Stable folder key for grouping and deterministic colour hashing.
    pub folder_key: String,
    /// Folder path shown inside a pill tab (empty for root-level notes, Attachments, Note mode).
    pub tab_folder: String,
    /// Group heading shown in the hidden-tabs dropdown (e.g. `"Tarn / proposals"`, `"Views"`).
    pub group_label: String,
    /// Note or view title.
    pub name: String,
    /// Raw vault-relative folder path for `reveal_folder_in_sidebar` (`None` for views/Note mode).
    pub reveal_dir: Option<String>,
    /// True for non-note views (Canvas, Attachments), which use neutral muted colour.
    pub is_views: bool,
}

/// Computes folder/display metadata for any [`Shelved`] tab.
pub fn tab_meta(t: &Shelved, vault_name: &str) -> TabMeta {
    match t {
        Shelved::Tab(rel) => {
            let dir = md::dir(rel);
            let name = md::base(rel).to_string();
            if dir.is_empty() {
                let root_label = if vault_name.is_empty() { "Notes" } else { vault_name };
                TabMeta {
                    folder_key: String::new(),
                    tab_folder: String::new(),
                    group_label: root_label.to_string(),
                    name,
                    reveal_dir: None,
                    is_views: false,
                }
            } else {
                let display = dir.replace('/', " / ");
                TabMeta {
                    folder_key: dir.to_string(),
                    tab_folder: display.clone(),
                    group_label: display,
                    name,
                    reveal_dir: Some(dir.to_string()),
                    is_views: false,
                }
            }
        }
        Shelved::File(path) => {
            let fname = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let name = md::base(&fname).to_string();
            let dir = path.parent().map_or_else(String::new, crate::store::tilde);
            let group_label = if dir.is_empty() { "Notes".to_string() } else { dir.clone() };
            TabMeta {
                folder_key: dir,
                tab_folder: String::new(),
                group_label,
                name,
                reveal_dir: None,
                is_views: false,
            }
        }
        Shelved::Canvas(rel) => TabMeta {
            folder_key: VIEWS_GROUP_KEY.to_string(),
            tab_folder: "Canvases".to_string(),
            group_label: "Views".to_string(),
            name: crate::canvas::canvas_name(rel).to_string(),
            reveal_dir: None,
            is_views: true,
        },
        Shelved::Attachments => TabMeta {
            folder_key: VIEWS_GROUP_KEY.to_string(),
            tab_folder: String::new(),
            group_label: "Views".to_string(),
            name: "Attachments".to_string(),
            reveal_dir: None,
            is_views: true,
        },
        Shelved::Trash => TabMeta {
            folder_key: VIEWS_GROUP_KEY.to_string(),
            tab_folder: String::new(),
            group_label: "Views".to_string(),
            name: "Trash".to_string(),
            reveal_dir: None,
            is_views: true,
        },
    }
}

/// One hidden tab row inside a folder group in the rail dropdown.
#[derive(Clone, Debug, PartialEq)]
pub struct HiddenTab {
    pub tab: Shelved,
    pub name: String,
    /// 1-based Ctrl+digit shortcut (`2..=9`), or `None` past the 9th total tab.
    pub shortcut: Option<u8>,
}

/// One folder group of hidden tabs in the rail pill and dropdown.
#[derive(Clone, Debug, PartialEq)]
pub struct TabGroup {
    pub key: String,
    pub label: String,
    pub is_views: bool,
    pub tabs: Vec<HiddenTab>,
}

/// Canonical projection of the open tabs into the single active bar tab + folder-grouped hidden tabs.
#[derive(Clone, Debug, PartialEq)]
pub struct TabBarModel {
    pub bar: Vec<Shelved>,
    pub groups: Vec<TabGroup>,
}

impl TabBarModel {
    /// Projects `shelf` into `bar` (len `0..=1`: the active tab) and `groups` (all remaining tabs
    /// grouped by folder in first-seen order, with `"Views"` placed last).
    pub fn build(shelf: &[Shelved], active: Option<&Shelved>, vault_name: &str) -> Self {
        let mut bar = Vec::with_capacity(MAX_BAR_TABS);
        if let Some(act) = active
            && shelf.contains(act)
        {
            bar.push(act.clone());
        } else if let Some(first) = shelf.first() {
            bar.push(first.clone());
        }

        let mut note_groups: Vec<TabGroup> = Vec::new();
        let mut views_group: Option<TabGroup> = None;

        for t in shelf {
            if bar.contains(t) {
                continue;
            }
            let meta = tab_meta(t, vault_name);
            let item = HiddenTab { tab: t.clone(), name: meta.name, shortcut: None };
            if meta.is_views {
                let g = views_group.get_or_insert_with(|| TabGroup {
                    key: meta.folder_key,
                    label: meta.group_label,
                    is_views: true,
                    tabs: Vec::new(),
                });
                g.tabs.push(item);
            } else if let Some(g) = note_groups.iter_mut().find(|g| g.key == meta.folder_key) {
                g.tabs.push(item);
            } else {
                note_groups.push(TabGroup {
                    key: meta.folder_key,
                    label: meta.group_label,
                    is_views: false,
                    tabs: vec![item],
                });
            }
        }

        if let Some(vg) = views_group {
            note_groups.push(vg);
        }

        // Assign `^2`..`^9` sequentially in exact dropdown order (continuing after the active tab).
        let mut num = bar.len() + 1;
        for g in &mut note_groups {
            for ht in &mut g.tabs {
                if num <= 9 {
                    ht.shortcut = Some(num as u8);
                }
                num += 1;
            }
        }

        Self { bar, groups: note_groups }
    }

    pub fn hidden_count(&self) -> usize {
        self.groups.iter().map(|g| g.tabs.len()).sum()
    }

    /// Returns the tab targeted by `Ctrl+(index + 1)`: active tab is `0` (`^1`), hidden tabs
    /// follow in exact dropdown group/row order (`^2`..`^9`).
    pub fn shortcut_target(&self, index: usize) -> Option<Shelved> {
        if index < self.bar.len() {
            return self.bar.get(index).cloned();
        }
        let mut rem = index - self.bar.len();
        for g in &self.groups {
            if rem < g.tabs.len() {
                return Some(g.tabs[rem].tab.clone());
            }
            rem -= g.tabs.len();
        }
        None
    }

    /// Flattened hidden tabs in exact dropdown order.
    pub fn hidden_tabs(&self) -> Vec<Shelved> {
        self.groups.iter().flat_map(|g| g.tabs.iter().map(|h| h.tab.clone())).collect()
    }
}

/// Hover/focus state machine for the rail dropdown row highlight and floating preview card.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum DropdownPreviewState {
    #[default]
    Idle,
    /// Pointer hovered a row; its rail line raises immediately, preview card appears after 150 ms.
    Pending {
        tab: Shelved,
        row_rect: [f32; 4],
        since: f64,
    },
    /// Preview card is open; moving to another row swaps immediately without re-delaying.
    Showing {
        tab: Shelved,
        row_rect: [f32; 4],
    },
}

/// Persistent in-memory UI state owned by [`crate::app::App`] for the redesigned tab bar.
#[derive(Clone, Debug, Default)]
pub struct TabBarState {
    /// True while the active pill tab is expanded by pointer hover (zero hover-in delay;
    /// waits [`TAB_COLLAPSE_DELAY_SECS`] after pointer exit before folding back).
    pub tab_hovered: bool,
    /// True while the pointer is inside the whole `tab-bar` strip (pill, gap, and rail).
    pub strip_hovered: bool,
    /// Pending timestamp (`App::now`) when `tab_hovered` should fold back if pointer stays away.
    pub tab_collapse_at: Option<f64>,
    pub dropdown_hover: DropdownPreviewState,
    pub dropdown_rect: [f32; 4],
    /// True while the hidden-tabs rail pill shows its `×` close-all button (zero hover-in delay;
    /// waits [`TAB_COLLAPSE_DELAY_SECS`] after pointer exit before folding back).
    pub rail_hovered: bool,
    /// True while the pointer is on the rail pill itself.
    pub rail_inside: bool,
    /// Pending timestamp (`App::now`) when `rail_hovered` should fold back if pointer stays away.
    pub rail_collapse_at: Option<f64>,
}

impl TabBarState {
    /// Reconciles hover flags against the current `shelf` and `active`.
    pub fn reconcile(&mut self, shelf: &[Shelved], active: Option<&Shelved>) {
        if active.is_none() || shelf.is_empty() {
            self.tab_hovered = false;
            self.strip_hovered = false;
            self.tab_collapse_at = None;
        }
        if shelf.len() <= MAX_BAR_TABS {
            self.rail_hovered = false;
            self.rail_inside = false;
            self.rail_collapse_at = None;
        }
    }

    /// Immediately expands the active pill tab when entering it (no delay); schedules a delayed
    /// fold-back once the pointer has also left the enclosing `tab-bar` strip.
    pub fn on_tab_hover(&mut self, inside: bool, menu_open: bool, now: f64) -> Option<f64> {
        if inside {
            self.tab_hovered = true;
            self.tab_collapse_at = None;
            None
        } else if !self.strip_hovered && !menu_open && self.tab_hovered {
            self.tab_collapse_at = Some(now + TAB_COLLAPSE_DELAY_SECS);
            Some(TAB_COLLAPSE_DELAY_SECS)
        } else {
            None
        }
    }

    /// Tracks pointer presence across the whole `tab-bar` strip. Entering the strip directly
    /// (e.g. onto the rail) never expands the pill, but re-entering while expanded cancels any
    /// pending fold-back; leaving the strip schedules a delayed collapse unless the dropdown is open.
    pub fn on_strip_hover(&mut self, inside: bool, menu_open: bool, now: f64) -> Option<f64> {
        self.strip_hovered = inside;
        if inside {
            if self.tab_hovered {
                self.tab_collapse_at = None;
            }
            None
        } else if !menu_open && self.tab_hovered {
            self.tab_collapse_at = Some(now + TAB_COLLAPSE_DELAY_SECS);
            Some(TAB_COLLAPSE_DELAY_SECS)
        } else {
            None
        }
    }

    /// Immediately expands the hidden-tabs rail pill on hover-in; schedules a delayed fold-back
    /// on hover-out unless the hidden-tabs dropdown is open.
    pub fn on_rail_hover(&mut self, inside: bool, menu_open: bool, now: f64) -> Option<f64> {
        self.rail_inside = inside;
        if inside {
            self.rail_hovered = true;
            self.rail_collapse_at = None;
            None
        } else if !menu_open && self.rail_hovered {
            self.rail_collapse_at = Some(now + TAB_COLLAPSE_DELAY_SECS);
            Some(TAB_COLLAPSE_DELAY_SECS)
        } else {
            None
        }
    }

    /// Updates dropdown row hover state. Raises the rail line immediately and schedules (or
    /// immediately swaps) the preview card.
    pub fn on_dropdown_row_hover(
        &mut self,
        tab: Shelved,
        row_rect: [f32; 4],
        inside: bool,
        now: f64,
    ) -> Option<f64> {
        if inside {
            match &self.dropdown_hover {
                DropdownPreviewState::Showing { .. } => {
                    self.dropdown_hover = DropdownPreviewState::Showing { tab, row_rect };
                    None
                }
                DropdownPreviewState::Pending { tab: cur, since, .. } if *cur == tab => {
                    let s = *since;
                    self.dropdown_hover = DropdownPreviewState::Pending { tab, row_rect, since: s };
                    Some((s + PREVIEW_SHOW_DELAY_SECS - now).max(0.01))
                }
                _ => {
                    self.dropdown_hover = DropdownPreviewState::Pending { tab, row_rect, since: now };
                    Some(PREVIEW_SHOW_DELAY_SECS)
                }
            }
        } else {
            let matches = match &self.dropdown_hover {
                DropdownPreviewState::Idle => false,
                DropdownPreviewState::Pending { tab: cur, .. }
                | DropdownPreviewState::Showing { tab: cur, .. } => *cur == tab,
            };
            if matches {
                self.dropdown_hover = DropdownPreviewState::Idle;
            }
            None
        }
    }

    /// Immediately highlights the rail line and opens the preview card on keyboard focus.
    pub fn on_dropdown_row_focus(&mut self, tab: Shelved, row_rect: [f32; 4]) {
        self.dropdown_hover = DropdownPreviewState::Showing { tab, row_rect };
    }

    /// Hidden tab whose rail line should stand tall and lighten right now.
    pub fn hovered_hidden_tab(&self) -> Option<&Shelved> {
        match &self.dropdown_hover {
            DropdownPreviewState::Idle => None,
            DropdownPreviewState::Pending { tab, .. } | DropdownPreviewState::Showing { tab, .. } => {
                Some(tab)
            }
        }
    }

    /// Hidden tab and row rect for the floating preview card (only once past the 150 ms delay).
    pub fn preview_card_target(&self) -> Option<(&Shelved, [f32; 4])> {
        match &self.dropdown_hover {
            DropdownPreviewState::Showing { tab, row_rect } => Some((tab, *row_rect)),
            _ => None,
        }
    }

    /// Clears dropdown hover/preview state when the dropdown closes.
    pub fn clear_dropdown(&mut self) {
        self.dropdown_hover = DropdownPreviewState::Idle;
        self.dropdown_rect = [0.0; 4];
    }

    /// Resets all tab-bar state (e.g. switching vaults).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Advances dropdown preview timers and drops stale hover state. Returns `(changed, wake_secs)`.
    pub fn poll(
        &mut self,
        now: f64,
        menu_open: bool,
        shelf: &[Shelved],
        active: Option<&Shelved>,
    ) -> (bool, Option<f64>) {
        let mut changed = false;
        let mut wake: Option<f64> = None;

        self.reconcile(shelf, active);

        if !menu_open {
            let rail_active = self.rail_inside;
            if let Some(due) = self.tab_collapse_at {
                if self.strip_hovered || rail_active {
                    self.tab_collapse_at = None;
                } else if now >= due {
                    self.tab_hovered = false;
                    self.tab_collapse_at = None;
                    changed = true;
                } else {
                    let rem = (due - now).max(0.01);
                    wake = Some(wake.map_or(rem, |w| w.min(rem)));
                }
            } else if !self.strip_hovered && !rail_active && self.tab_hovered {
                self.tab_hovered = false;
                changed = true;
            }
            if let Some(due) = self.rail_collapse_at {
                if now >= due {
                    self.rail_hovered = false;
                    self.rail_collapse_at = None;
                    changed = true;
                } else {
                    let rem = (due - now).max(0.01);
                    wake = Some(wake.map_or(rem, |w| w.min(rem)));
                }
            } else if self.rail_hovered && !self.rail_inside {
                // The pointer left while the dropdown was open, which schedules no fold-back.
                self.rail_hovered = false;
                changed = true;
            }
            if self.dropdown_hover != DropdownPreviewState::Idle || self.dropdown_rect != [0.0; 4] {
                self.clear_dropdown();
                changed = true;
            }
        } else {
            self.tab_collapse_at = None;
            self.rail_collapse_at = None;
            let stale = match &self.dropdown_hover {
                DropdownPreviewState::Idle => false,
                DropdownPreviewState::Pending { tab, .. }
                | DropdownPreviewState::Showing { tab, .. } => {
                    !shelf.contains(tab) || active == Some(tab)
                }
            };
            if stale {
                self.dropdown_hover = DropdownPreviewState::Idle;
                changed = true;
            } else if let DropdownPreviewState::Pending { tab, row_rect, since } = &self.dropdown_hover {
                let due = since + PREVIEW_SHOW_DELAY_SECS;
                if now >= due {
                    self.dropdown_hover = DropdownPreviewState::Showing {
                        tab: tab.clone(),
                        row_rect: *row_rect,
                    };
                    changed = true;
                } else {
                    let rem = (due - now).max(0.01);
                    wake = Some(wake.map_or(rem, |w| w.min(rem)));
                }
            }
        }

        (changed, wake)
    }
}
