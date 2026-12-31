//! Shortcut labels and the window's shortcuts.

use rune::{KeyEvent, Tx};

use crate::app::{App, Screen};
use crate::focus::Pane;
use crate::keymap::Ctx;
use crate::layer::{Kind, Layer};

pub fn mod_click() -> String {
    crate::keymap::label_of("Ctrl+click")
}

/// The window's shortcuts (`AppSpec::on_key`). Keys reach this when the focused control
/// does not take them. Each context on top of the window gets the key in turn (KEY-02), and
/// the first action with a handler runs.
pub fn on_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    s.key_moved = true;
    s.touch_activity();
    if !matches!(ev.key, rune::Key::Escape) && !crate::focus::chord(ev) && s.mode == crate::app::Mode::Preview {
        s.dismiss_selection_bar_quiet();
    }
    if esc_again(ev, tx) {
        return true;
    }
    let stop = tx.focused().and_then(crate::focus::stop);
    page_key(s, ev, tx, stop)
}

/// The pane keys (`app.next-pane`, `app.previous-pane`) before anything that has focus
/// (`App::on_key_capture`). Rune cycles its own landmarks on F6 ahead of `on_key` while
/// something has focus, and the board's canvas and a conflict banner are labelled regions,
/// so focus that lands inside one would stay there. A layer keeps every key its own.
pub fn on_key_capture(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let pane_key = s.keymap.lookup(Ctx::Global, ev).iter().any(|a| matches!(a.id, "app.next-pane" | "app.previous-pane"));
    pane_key && s.screen == Screen::Vault && s.layer().is_none() && on_key(s, ev, tx)
}

/// Releases hold-to-pan (`Space`) on canvas tabs (`S20`) regardless of focus.
pub fn on_key_up_capture(s: &mut App, ev: &KeyEvent, _tx: &mut Tx) -> bool {
    if matches!(&ev.key, rune::Key::Text(t) if t == " ") && s.canvas.space_held {
        s.canvas.space_held = false;
        s.canvas.space_opened_peek = false;
    }
    false
}

/// A key for the page, with the stop that holds the keyboard, if one does.
fn page_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx, stop: Option<Pane>) -> bool {
    let vault = s.screen == Screen::Vault;
    // The toast is not a layer: its Undo key acts whatever is open.
    if vault && s.keymap.lookup(Ctx::Global, ev).iter().any(|a| a.id == "app.undo-delete") {
        s.undo_delete(tx);
        return true;
    }
    if let Some(kind) = s.layer().map(Layer::kind) {
        return layer_key(s, kind, ev, tx);
    }
    // A focused stop owns the keyboard's plain keys: past its own, Esc and F6 act. A chord acts
    // as it would on the note (`focus`).
    if let Some(pane) = stop
        && let Some(done) = s.stop_key(pane, ev, tx)
    {
        return done;
    }
    let stack: &[Ctx] = if stop.is_some() && !crate::focus::chord(ev) { &[Ctx::Global] } else { page_stack(s) };
    let field = tx.focused().is_some_and(crate::focus::field);
    let writing = s.writing_note();
    if vault && (s.is_attachments_tab() || s.is_trash_tab()) {
        if (ev.mods.ctrl || ev.mods.cmd)
            && !ev.mods.shift
            && !ev.mods.alt
            && !ev.mods.logo
            && (matches!(&ev.key, rune::Key::Command('f'))
                || matches!(&ev.key, rune::Key::Text(t) if t.eq_ignore_ascii_case("f")))
        {
            s.open_find(tx);
            return true;
        }
        if stop.is_none() && !field {
            if s.is_attachments_tab() && s.attachments_key(ev, tx) {
                return true;
            }
            if s.is_trash_tab() && s.trash_key(ev, tx) {
                return true;
            }
        }
    }
    // Unified workspace chrome shortcuts across all non-writing views (Preview, Map, Board,
    // Canvas, Attachments, Trash, and any future `Layout::Folder` or non-editor view):
    // - `Ctrl+B` toggles the sidebar everywhere outside text inputs / stepped-in cards / Peek.
    // - For `Layout::Folder(_)` views, plain `b`/`B`, `o`/`O`, and `z`/`.` toggle sidebar,
    //   outline/inspector (when supported), and Zen mode (when supported) identically to Preview.
    if vault
        && !field
        && let Some(layout) = s.active_layout()
        && !matches!(layout, crate::layout::Layout::File(crate::app::Mode::Source | crate::app::Mode::Edit))
    {
        let on_canvas_surface = !s.is_canvas_tab()
            || (s.canvas.stepped_in.is_none() && s.canvas.peek.is_none());
        if on_canvas_surface
            && (ev.mods.ctrl || ev.mods.cmd)
            && !ev.mods.shift
            && !ev.mods.alt
            && !ev.mods.logo
            && (matches!(&ev.key, rune::Key::Command('b'))
                || matches!(&ev.key, rune::Key::Text(t) if t.eq_ignore_ascii_case("b")))
        {
            s.toggle_left(tx);
            return true;
        }
        if stop.is_none()
            && matches!(layout, crate::layout::Layout::Folder(_))
            && !ev.mods.ctrl
            && !ev.mods.cmd
            && !ev.mods.alt
            && !ev.mods.logo
            && let rune::Key::Text(t) = &ev.key
        {
            match t.as_str() {
                "b" | "B" => {
                    s.toggle_left(tx);
                    return true;
                }
                "o" | "O" => {
                    s.toggle_right(tx);
                    return true;
                }
                "z" | "Z" | "." => {
                    s.toggle_focus(tx);
                    return true;
                }
                _ => {}
            }
        }
    }
    if vault && s.is_canvas_tab() && stop.is_none() {
        let is_zoom_chord = s
            .keymap
            .lookup(Ctx::Global, ev)
            .iter()
            .any(|a| matches!(a.id, "app.zoom-in" | "app.zoom-out" | "app.zoom-reset"));
        // Modal Peek (`Space`) takes top priority over canvas shortcuts and routes keys to its
        // mounted real view (`ViewId::Peek`).
        if let Some(scope) = s.canvas_peek_scope() {
            if is_zoom_chord {
                let consumed = s.in_view(&scope, |s| on_key(s, ev, tx));
                s.flush_pending_view_nav(tx);
                if consumed {
                    return true;
                }
            }
            if !field
                && matches!(&ev.key, rune::Key::Text(t) if t == " ")
                && ev.mods == rune::Mods::default()
                && !matches!(
                    scope,
                    crate::note_view::ViewScope::Mounted {
                        mode: crate::app::Mode::Map | crate::app::Mode::Board,
                        ..
                    }
                )
            {
                s.canvas_close_peek(tx);
                return true;
            }
            if matches!(ev.key, rune::Key::Escape) && ev.mods == rune::Mods::default() {
                let consumed = s.in_view(&scope, |s| on_key(s, ev, tx));
                s.flush_pending_view_nav(tx);
                if consumed {
                    return true;
                }
                s.canvas_close_peek(tx);
                return true;
            }
            if !field
                && matches!(
                    scope,
                    crate::note_view::ViewScope::Mounted {
                        mode: crate::app::Mode::Board | crate::app::Mode::Map | crate::app::Mode::Preview,
                        ..
                    }
                )
            {
                let consumed = s.in_view(&scope, |s| on_key(s, ev, tx));
                s.flush_pending_view_nav(tx);
                if consumed {
                    return true;
                }
            }
            return true;
        }
        // When focus is inside the docked Open-beside pane (`beside:*`), route view keys there
        // and never let unhandled keys leak through to delete/modify canvas cards.
        if tx.focused().is_some_and(|k| k.starts_with("beside:"))
            && let Some(scope) = s.canvas_beside_scope()
        {
            if is_zoom_chord {
                let consumed = s.in_view(&scope, |s| on_key(s, ev, tx));
                s.flush_pending_view_nav(tx);
                if consumed {
                    return true;
                }
            }
            if matches!(ev.key, rune::Key::Escape) && ev.mods == rune::Mods::default() {
                let consumed = s.in_view(&scope, |s| on_key(s, ev, tx));
                s.flush_pending_view_nav(tx);
                if consumed {
                    return true;
                }
                s.canvas_close_beside(tx);
                return true;
            }
            if !field
                && matches!(
                    scope,
                    crate::note_view::ViewScope::Mounted {
                        mode: crate::app::Mode::Board | crate::app::Mode::Map | crate::app::Mode::Preview,
                        ..
                    }
                )
            {
                let consumed = s.in_view(&scope, |s| on_key(s, ev, tx));
                s.flush_pending_view_nav(tx);
                if consumed {
                    return true;
                }
            }
            // Don't leak destructive canvas keys (Delete/Backspace/etc.) while focused in Beside.
            if matches!(ev.key, rune::Key::Delete | rune::Key::Backspace) && !crate::focus::chord(ev) {
                return true;
            }
        }
        // When stepped into a live note card, route keys to that mounted view's real handlers
        // first (so Board/Map/Preview/Edit/Source behave identically to the main window).
        if let Some(nid) = s.canvas.stepped_in.clone()
            && let Some(scope) = s.canvas_node_view_scope(&nid)
        {
            if is_zoom_chord {
                let consumed = s.in_view(&scope, |s| on_key(s, ev, tx));
                s.flush_pending_view_nav(tx);
                if consumed {
                    return true;
                }
            }
            if matches!(ev.key, rune::Key::Escape) && ev.mods == rune::Mods::default() {
                let consumed = s.in_view(&scope, |s| on_key(s, ev, tx));
                s.flush_pending_view_nav(tx);
                if consumed {
                    return true;
                }
                s.canvas_esc(tx);
                return true;
            }
            if matches!(
                scope,
                crate::note_view::ViewScope::Mounted {
                    mode: crate::app::Mode::Board | crate::app::Mode::Map | crate::app::Mode::Preview,
                    ..
                }
            ) {
                if !field
                    && ev.mods == rune::Mods::default()
                    && matches!(&ev.key, rune::Key::Text(t) if t == "p")
                    && s.canvas_pull_active_from_card(&nid, tx)
                {
                    return true;
                }
                if !field {
                    let consumed = s.in_view(&scope, |s| on_key(s, ev, tx));
                    s.flush_pending_view_nav(tx);
                    if consumed {
                        return true;
                    }
                }
                if matches!(ev.key, rune::Key::Delete | rune::Key::Backspace) && !crate::focus::chord(ev) {
                    return true;
                }
            }
        }
        if matches!(ev.key, rune::Key::Escape) && ev.mods == rune::Mods::default() {
            s.canvas_esc(tx);
            return true;
        }
        // S4: Ctrl+F on a canvas (outside a stepped-in card) opens/focuses canvas-wide find even
        // when the canvas find input itself is already focused.
        if (ev.mods.ctrl || ev.mods.cmd)
            && !ev.mods.shift
            && !ev.mods.alt
            && !ev.mods.logo
            && s.canvas.stepped_in.is_none()
            && (matches!(&ev.key, rune::Key::Command('f'))
                || matches!(&ev.key, rune::Key::Text(t) if t.eq_ignore_ascii_case("f")))
        {
            s.canvas_open_find(tx);
            return true;
        }
        if !field && s.canvas_key(ev, tx) {
            return true;
        }
    }
    // The Menu key on the note in Preview opens the page's block menu (Shift+F10 routes through
    // `reader.block-menu` in `Ctx::Reader` so it is discoverable and rebindable).
    if vault && s.mode == crate::app::Mode::Preview && crate::focus::on_note(tx) && matches!(ev.key, rune::Key::ContextMenu) && !crate::focus::chord(ev) {
        s.block_menu_here(tx);
        return true;
    }
    if vault && s.mode == crate::app::Mode::Map && !s.active_locked() && crate::focus::on_note(tx) && menu_key(ev) {
        let target = {
            let t = s.map_tree();
            let cur = s.map_selected();
            if s.map_view().is_some_and(|v| !v.multi_sel.is_empty() && !v.multi_sel.contains(&t.nodes[cur].id)) {
                s.map_selected_group(&t).first().copied().unwrap_or(cur)
            } else {
                cur
            }
        };
        s.map_node_menu(target, None, tx);
        return true;
    }
    if vault && s.mode == crate::app::Mode::Board && !s.active_locked() && crate::focus::on_note(tx) && menu_key(ev) {
        if s.board.hold.active() {
            return true;
        }
        let (target, is_col) = {
            let (t, model) = s.board_model();
            let cur = s.board_selected();
            let id = if !s.board.multi_sel.is_empty() && !cur.is_some_and(|id| s.board.multi_sel.contains(&id)) {
                s.board_selected_cards(&t, &model)
                    .first()
                    .map(|&i| t.nodes[i].id)
                    .or(cur)
            } else {
                cur
            };
            let col = id.is_some_and(|cid| t.find(cid).is_some_and(|i| model.columns.iter().any(|c| c.heading == i)));
            (id, col)
        };
        if let Some(id) = target {
            if is_col {
                s.board_column_menu(id, None, tx);
            } else {
                s.board_card_menu(id, None, tx);
            }
        }
        return true;
    }
    for ctx in stack {
        if matches!(ctx, Ctx::Reader | Ctx::Map) {
            // The second key of `g g` (RD-23).
            let now = s.now.get();
            if let Some((first, at)) = s.reader.pending.take()
                && now - at < 0.9
                && let Some(run) = s.keymap.lookup_seq(*ctx, &first, ev).iter().find_map(|a| handler(a.id))
            {
                run(s, tx);
                return true;
            }
            if s.keymap.starts_seq(*ctx, ev) {
                s.reader.pending = Some((ev.clone(), now));
                return true;
            }
        }
        let actions = s.keymap.lookup(*ctx, ev);
        for a in actions {
            // Away from the notes, only Esc and Quit act; from a text field or when no editable
            // note is open (empty vault, no tab, locked note), nothing at the note's caret does
            // (so Tab/Shift+Tab/Enter reach Rune's focus traversal cleanly, `FOCUSMODEL`).
            if (!vault && !matches!(a.id, "app.escape" | "app.quit")) || ((field || !writing) && crate::focus::at_caret(a)) {
                continue;
            }
            if a.id == "reader.block-menu" && !crate::focus::on_note(tx) {
                continue;
            }
            if a.id == "app.escape" {
                return s.escape(tx);
            }
            if a.id == "reader.escape" {
                return s.reader_escape(tx);
            }
            if a.id == "writer.escape" {
                return s.writer_escape(tx);
            }
            if a.id == "map.escape" {
                return s.map_escape(tx);
            }
            if a.id == "board.escape" {
                return s.board_escape(tx);
            }
            // While a card or column is held on the board, Board keys do nothing except Esc (A1).
            if *ctx == Ctx::Board && s.board.hold.active() {
                return true;
            }
            // A locked note's map or board is hidden behind the lock panel: its item keys select nothing.
            if *ctx == Ctx::Map
                && s.active_locked()
                && !matches!(
                    a.id,
                    "map.toggle-sidebar"
                        | "map.toggle-outline"
                        | "map.focus-mode"
                        | "map.help"
                        | "map.read-from-disk"
                        | "map.mode-preview"
                        | "map.mode-map"
                        | "map.mode-board"
                        | "map.settings"
                )
            {
                continue;
            }
            if *ctx == Ctx::Board
                && s.active_locked()
                && !matches!(
                    a.id,
                    "board.toggle-sidebar"
                        | "board.toggle-outline"
                        | "board.focus-mode"
                        | "board.help"
                        | "board.read-from-disk"
                        | "board.mode-preview"
                        | "board.mode-map"
                        | "board.mode-board"
                        | "board.settings"
                )
            {
                continue;
            }
            // From Find or another text field, Reader/Map/Board single-key shortcuts stay quiet so typing
            // in the field never fires them (MAP-060, MAP-066, BRD-030).
            if matches!(ctx, Ctx::Reader | Ctx::Map | Ctx::Board)
                && field
                && !matches!(
                    a.id,
                    "reader.find"
                        | "reader.find-next"
                        | "reader.find-previous"
                        | "map.find"
                        | "map.find-next"
                        | "map.find-previous"
                        | "board.find"
                        | "board.find-next"
                        | "board.find-previous"
                )
            {
                continue;
            }
            // n and N step only while a query exists; F3, Shift+F3, Ctrl+G and Ctrl+Shift+G open Find.
            if matches!(
                a.id,
                "reader.find-next" | "reader.find-previous" | "map.find-next" | "map.find-previous" | "board.find-next" | "board.find-previous"
            ) && s.find_query().is_none()
                && matches!(ev.key, rune::Key::Text(_))
            {
                continue;
            }
            if let Some(run) = handler(a.id) {
                run(s, tx);
                return true;
            }
        }
    }
    false
}

/// Esc with Shift, Ctrl or Alt is Esc wherever Esc does something (MODESC2): no action gives
/// it a meaning of its own. It goes round again as plain Esc, which then reaches every
/// handler as Esc would, Rune's included: a modal's dismissal and a field's blur take plain
/// Esc only. The window's keys call this first, and so does a handler that hears keys before
/// them and acts on plain Esc alone. With the logo key, Esc stays the system's.
pub fn esc_again(ev: &KeyEvent, tx: &mut Tx) -> bool {
    let m = ev.mods;
    if !matches!(ev.key, rune::Key::Escape) || m.logo || m == rune::Mods::default() {
        return false;
    }
    tx.send_key(KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    true
}

/// The Menu key, or Shift+F10: a context menu from the keyboard.
fn menu_key(ev: &KeyEvent) -> bool {
    let m = ev.mods;
    let plain = !m.cmd && !m.ctrl && !m.alt && !m.logo;
    match ev.key {
        rune::Key::ContextMenu => plain,
        rune::Key::Function(10) => plain && m.shift,
        _ => false,
    }
}

/// A key while a layer is open, which holds the keyboard: the page behind never hears it.
///
/// A light layer (a menu, a drawer) takes Esc, and lets a shortcut with a modifier act as if
/// it had not been there: it closes, and the key goes to what is under it. The key that
/// toggles it closes it. A heavier layer acts on its own keys, then on the window's
/// shortcuts (none over help and the edit sheet), which close it first unless they toggle
/// it. Any other key goes on to Rune, which keeps it inside the layer, except over help and
/// the edit sheet, which swallow it.
fn layer_key(s: &mut App, kind: Kind, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if kind == Kind::Settings && s.set_sec == crate::app::Sec::Keys && s.key_edit.is_some() {
        return s.handle_key_edit(ev);
    }
    if kind == Kind::Help {
        return s.help_key(ev, tx);
    }
    if kind == Kind::Sheet
        && let Some(card) = s.sheet().and_then(|sh| sh.card)
        && !card.editing
    {
        if matches!(ev.key, rune::Key::Escape) {
            s.close_layer(tx);
            return true;
        }
        let sheet_scope = s.layer_scope(Kind::Sheet);
        let sheet_mode = match &sheet_scope {
            crate::note_view::ViewScope::Primary => s.mode,
            crate::note_view::ViewScope::Mounted { mode, .. } => *mode,
        };
        // The card's own keys on the board or the map open its pickers over the window (BRD-027).
        let ctx = if sheet_mode == crate::app::Mode::Map { Ctx::Map } else { Ctx::Board };
        for a in s.keymap.lookup(ctx, ev) {
            match a.id {
                "board.tags" => s.sheet_tag_picker(tx),
                "board.move-to-column" | "map.move-to-heading" => s.sheet_move_menu(tx),
                _ => continue,
            }
            return true;
        }
        let plain = ev.mods == rune::Mods::default();
        let shift_only = ev.mods == rune::Mods { shift: true, ..Default::default() };
        if plain {
            match &ev.key {
                rune::Key::Function(2) => {
                    s.sheet_enter_edit(tx);
                    return true;
                }
                rune::Key::Enter if tx.focused() == Some("card-sheet-focus") => {
                    s.sheet_enter_edit(tx);
                    return true;
                }
                rune::Key::Text(t) if t == "e" => {
                    s.sheet_enter_edit(tx);
                    return true;
                }
                rune::Key::Text(t) if t == "x" => {
                    s.in_view(&sheet_scope, |s| {
                        if sheet_mode == crate::app::Mode::Map {
                            s.map_toggle_task_id(card.node, tx);
                        } else {
                            s.board_toggle_task(card.node, tx);
                        }
                    });
                    return true;
                }
                rune::Key::Text(t) if t == " " => {
                    return s.scroll_sheet(rune::Key::PageDown, true, tx);
                }
                rune::Key::Up | rune::Key::Down | rune::Key::PageUp | rune::Key::PageDown | rune::Key::Home | rune::Key::End => {
                    return s.scroll_sheet(ev.key.clone(), true, tx);
                }
                _ => {}
            }
        } else if shift_only && matches!(&ev.key, rune::Key::Text(t) if t == " ") {
            return s.scroll_sheet(rune::Key::PageUp, true, tx);
        }
        return false;
    }
    if kind == Kind::Sheet && s.sheet_mode_key(ev, tx) {
        return true;
    }
    if kind == Kind::Lightbox && ev.mods == rune::Mods::default() {
        match ev.key {
            rune::Key::Left => {
                s.lightbox_step(-1);
                return true;
            }
            rune::Key::Right => {
                s.lightbox_step(1);
                return true;
            }
            _ => {}
        }
    }
    if kind == Kind::Table {
        let plain = ev.mods == rune::Mods::default();
        let shift_only = ev.mods == rune::Mods { shift: true, ..Default::default() };
        if plain && tx.focused() == Some("table-modal-focus") {
            match &ev.key {
                rune::Key::PageDown => {
                    tx.scroll_page("table-modal-scroll", 1);
                    return true;
                }
                rune::Key::PageUp => {
                    tx.scroll_page("table-modal-scroll", -1);
                    return true;
                }
                rune::Key::Text(t) if t == " " => {
                    tx.scroll_page("table-modal-scroll", 1);
                    return true;
                }
                rune::Key::Home => {
                    tx.scroll_to_y("table-modal-scroll", 0.0);
                    return true;
                }
                rune::Key::End => {
                    tx.scroll_to_bottom("table-modal-scroll");
                    return true;
                }
                _ => {}
            }
        } else if shift_only && tx.focused() == Some("table-modal-focus") && matches!(&ev.key, rune::Key::Text(t) if t == " ") {
            tx.scroll_page("table-modal-scroll", -1);
            return true;
        }
    }
    if kind == Kind::Mermaid {
        let plain = ev.mods == rune::Mods::default();
        let shift_only = ev.mods == rune::Mods { shift: true, ..Default::default() };
        if plain || shift_only {
            match &ev.key {
                rune::Key::Text(t) if t == "+" || t == "=" => {
                    s.mermaid_modal_zoom(0.25);
                    return true;
                }
                rune::Key::Text(t) if t == "-" || t == "_" => {
                    s.mermaid_modal_zoom(-0.25);
                    return true;
                }
                rune::Key::Text(t) if t == "0" => {
                    s.mermaid_modal_zoom_reset();
                    return true;
                }
                _ => {}
            }
        }
    }
    if kind.light() {
        if matches!(ev.key, rune::Key::Escape) {
            if !s.esc_takes_notice() {
                s.dismiss(tx);
            }
            return true;
        }
        if kind == Kind::Layouts {
            if s.is_canvas_tab() && s.canvas.picker_node.is_some() {
                if !crate::focus::chord(ev)
                    && matches!(&ev.key, rune::Key::Text(t) if t.eq_ignore_ascii_case("l"))
                {
                    s.close_layer(tx);
                    return true;
                }
            } else if let Some((ctx, id)) = match s.mode {
                crate::app::Mode::Preview => Some((Ctx::Reader, "reader.layout")),
                crate::app::Mode::Map => Some((Ctx::Map, "map.layout")),
                crate::app::Mode::Board => Some((Ctx::Board, "board.layout")),
                crate::app::Mode::Source | crate::app::Mode::Edit => None,
            } && s.keymap.lookup(ctx, ev).iter().any(|a| a.id == id)
            {
                s.close_layer(tx);
                return true;
            }
        }
        if !crate::focus::chord(ev) {
            return false;
        }
        // The keys of what is under the light layers: under a row's menu in the sidebar's
        // drawer, the page's, so Ctrl+F closes both and opens find.
        let under = s.open_layers().rev().skip(1).map(Layer::kind).find(|k| !k.light());
        if under.is_none() && s.edit_chord_to_note(ev, tx) {
            return true;
        }
        let (own, window) = under.map_or((page_stack(s), &[][..]), layer_stack);
        let field = tx.focused().is_some_and(crate::focus::field);
        let Some(a) = own.iter().chain(window).flat_map(|c| s.keymap.lookup(*c, ev)).find(|a| handler(a.id).is_some() && !(field && crate::focus::at_caret(a))) else { return false };
        if crate::layer::toggles(a.id) == Some(kind) {
            handler(a.id).expect("found above")(s, tx);
            return true;
        }
        // The stop inside the closed layer no longer holds the keyboard.
        s.close_layer(tx);
        return page_key(s, ev, tx, None);
    }
    let (own, window) = layer_stack(kind);
    for a in own.iter().flat_map(|c| s.keymap.lookup(*c, ev)) {
        if let Some(run) = handler(a.id) {
            run(s, tx);
            return true;
        }
    }
    for a in window.iter().flat_map(|c| s.keymap.lookup(*c, ev)) {
        if a.id == "app.escape" {
            s.dismiss(tx);
            return true;
        }
        // Inside the palette, scopes switch via Tab/Shift+Tab and the inline scope pill strip
        // rather than re-triggering quick-switcher from the footer shortcut.
        if kind == Kind::Palette && a.id == "app.quick-switcher" && !s.note_mode() {
            return true;
        }
        let Some(run) = handler(a.id) else { continue };
        if crate::layer::toggles(a.id) != Some(kind) {
            s.close_layers(tx);
        }
        run(s, tx);
        return true;
    }
    // The edit sheet swallows every other key (SHEET-014), except plain paging/jump keys which
    // glide `sheet-scroll` / `card-sheet-preview` smoothly.
    let page_key = matches!(ev.key, rune::Key::PageUp | rune::Key::PageDown | rune::Key::Home | rune::Key::End)
        && !ev.mods.ctrl
        && !ev.mods.cmd
        && !ev.mods.alt
        && !ev.mods.logo;
    if kind == Kind::Sheet && page_key {
        if s.scroll_sheet(ev.key.clone(), true, tx) {
            return true;
        }
        return false;
    }
    kind == Kind::Sheet
}

/// A heavy layer's own contexts, and the window's it takes: help and the edit sheet take
/// only their own keys (RD-80, SHEET-036).
fn layer_stack(kind: Kind) -> (&'static [Ctx], &'static [Ctx]) {
    match kind {
        Kind::Sheet => (&[Ctx::Sheet], &[]),
        _ => (&[], &[Ctx::Global]),
    }
}

/// The contexts a key goes through with no layer open, top first (KEY-02).
pub(crate) fn page_stack(s: &App) -> &'static [Ctx] {
    if s.screen != Screen::Vault || s.is_attachments_tab() || s.is_trash_tab() || s.is_canvas_tab() {
        &[Ctx::Global]
    } else if s.mode == crate::app::Mode::Preview {
        &[Ctx::Reader, Ctx::Global]
    } else if s.mode == crate::app::Mode::Map && s.map.inline.is_some() {
        &[Ctx::MapEdit, Ctx::Global]
    } else if s.mode == crate::app::Mode::Map {
        &[Ctx::Map, Ctx::Global]
    } else if s.mode == crate::app::Mode::Board {
        &[Ctx::Board, Ctx::Global]
    } else {
        &[Ctx::Writer, Ctx::Global]
    }
}

type Run = fn(&mut App, &mut Tx);

/// What an action does, or None while the feature it belongs to is not built yet, so its key
/// falls through. Mouse-only actions run from their pointer handlers instead.
pub fn handler(id: &str) -> Option<Run> {
    use crate::app::{Mode, PalMode};
    use crate::format::Fmt;
    use crate::map_geom::Arrow;
    // The closed note's editor goes away with it: the note shown now gets the keys.
    fn close_tab(s: &mut App, tx: &mut Tx) {
        if let Some(a) = s.active.clone() {
            crate::motion::land_if_keyed(tx);
            s.close_tab(&a);
            s.keys_to_note(tx);
        }
    }
    Some(match id {
        "app.command-palette" => |s, tx| s.open_palette(PalMode::All, tx),
        "app.quick-switcher" => |s, tx| s.quick_open(tx),
        "app.search-notes" => |s, tx| s.open_search(tx),
        "app.toggle-sidebar" | "reader.toggle-sidebar" | "map.toggle-sidebar" | "board.toggle-sidebar" => |s, tx| s.toggle_left(tx),
        "app.toggle-outline" | "reader.toggle-outline" | "map.toggle-outline" | "board.toggle-outline" => |s, tx| s.toggle_right(tx),
        "app.mode-source" => |s, tx| s.show_mode(Mode::Source, tx),
        "app.mode-edit" => |s, tx| s.show_mode(Mode::Edit, tx),
        "app.mode-preview" | "reader.mode-preview" | "map.mode-preview" | "board.mode-preview" => |s, tx| s.show_mode(Mode::Preview, tx),
        "app.mode-map" | "reader.mode-map" | "map.mode-map" | "board.mode-map" => |s, tx| s.show_mode(Mode::Map, tx),
        "reader.mode-board" | "map.mode-board" | "board.mode-board" => |s, tx| s.show_mode(Mode::Board, tx),
        "app.settings" | "reader.settings" | "map.settings" | "board.settings" => |s, tx| s.toggle_settings(tx),
        "app.focus-mode" | "reader.focus-mode" | "map.focus-mode" | "board.focus-mode" => |s, tx| s.toggle_focus(tx),
        "app.new-note" => |s, tx| s.new_note(None, tx),
        // macOS quits from its app menu.
        "app.quit" if !cfg!(target_os = "macos") => |s, tx| s.quit(tx),
        "app.insert-image" | "reader.insert-image" | "map.insert-image" | "board.insert-image" => |s, tx| s.pick_image(tx),
        "app.save" | "reader.save" | "map.save" | "board.save" => |s, tx| s.save_now(tx),
        "app.close-tab" => close_tab,
        "app.reopen-tab" => |s, tx| s.reopen_tab(tx),
        "app.read-from-disk" | "reader.read-from-disk" | "map.read-from-disk" | "board.read-from-disk" => |s, _| s.read_from_disk(),
        "app.zoom-in" => |s, tx| {
            if s.is_canvas_tab() && s.active_view == crate::note_view::ViewId::Primary {
                s.canvas_zoom_step(1.2, tx);
            } else if s.mode == Mode::Map {
                s.map_zoom_step(1.25, tx);
            } else {
                s.zoom(Some(true), tx);
            }
        },
        "app.zoom-out" => |s, tx| {
            if s.is_canvas_tab() && s.active_view == crate::note_view::ViewId::Primary {
                s.canvas_zoom_step(1.0 / 1.2, tx);
            } else if s.mode == Mode::Map {
                s.map_zoom_step(0.8, tx);
            } else {
                s.zoom(Some(false), tx);
            }
        },
        "app.zoom-reset" => |s, tx| {
            if s.is_canvas_tab() && s.active_view == crate::note_view::ViewId::Primary {
                s.canvas_zoom_reset(tx);
            } else if s.mode == Mode::Map {
                s.map_zoom_reset(tx);
            } else {
                s.zoom(None, tx);
            }
        },
        "app.help" | "reader.help" | "map.help" | "board.help" => |s, tx| s.toggle_help(tx),
        "app.undo-delete" => |s, tx| s.undo_delete(tx),
        "app.next-pane" => |s, tx| s.step_pane(false, tx),
        "app.previous-pane" => |s, tx| s.step_pane(true, tx),
        "app.tab-1" => |s, tx| s.switch_tab_index(0, tx),
        "app.tab-2" => |s, tx| s.switch_tab_index(1, tx),
        "app.tab-3" => |s, tx| s.switch_tab_index(2, tx),
        "app.tab-4" => |s, tx| s.switch_tab_index(3, tx),
        "app.tab-5" => |s, tx| s.switch_tab_index(4, tx),
        "app.tab-6" => |s, tx| s.switch_tab_index(5, tx),
        "app.tab-7" => |s, tx| s.switch_tab_index(6, tx),
        "app.tab-8" => |s, tx| s.switch_tab_index(7, tx),
        "app.tab-9" => |s, tx| s.switch_tab_index(8, tx),
        "app.next-tab" => |s, tx| s.step_tab(true, tx),
        "app.previous-tab" => |s, tx| s.step_tab(false, tx),
        "app.nav-back" => |s, tx| s.nav_back(tx),
        "app.nav-forward" => |s, tx| s.nav_forward(tx),
        "note.lock" => |s, tx| s.ask_lock(tx),
        "note.lock-all" => |s, tx| {
            if !s.unlocked.is_empty() || s.parked_has_unlocked() {
                s.lock_all_notes(tx);
                s.toast("Locked all notes", tx);
            }
        },
        "app.escape" => |s, tx| {
            s.escape(tx);
        },
        "reader.scroll-down" => |s, tx| s.scroll_lines(true, tx),
        "reader.scroll-up" => |s, tx| s.scroll_lines(false, tx),
        "reader.page-down" => |s, tx| s.scroll_page(true, tx),
        "reader.page-up" => |s, tx| s.scroll_page(false, tx),
        "reader.top" => |s, tx| s.scroll_top(tx),
        "reader.bottom" => |s, tx| s.scroll_bottom(tx),
        "reader.toggle-wide" => |s, _| s.toggle_wide(),
        "reader.find" => |s, tx| s.open_find(tx),
        "reader.find-next" => |s, tx| find_step_or_open(s, true, tx),
        "reader.find-previous" => |s, tx| find_step_or_open(s, false, tx),
        "find.next" => |s, tx| s.find_step(true, tx),
        "find.previous" => |s, tx| s.find_step(false, tx),
        "find.close" => |s, tx| s.close_find(tx),
        "find.select-all" => |s, tx| s.open_find(tx),
        "reader.select-all" => |s, tx| s.select_all_preview(tx),
        "reader.copy-selection" => |s, tx| s.copy_selection(tx),
        "reader.copy-block-under-pointer" => |s, tx| s.copy_block_here(tx),
        "reader.copy-all" | "map.copy-all" | "board.copy-all" => |s, tx| s.copy_all(tx),
        "reader.block-menu" => |s, tx| s.block_menu_here(tx),
        "reader.edit-block" => |s, tx| s.open_sheet(crate::sheet::Scope::Block, tx),
        "reader.edit-section" => |s, tx| s.open_sheet(crate::sheet::Scope::Section, tx),
        "reader.undo" => |s, tx| s.reader_undo(false, tx),
        "reader.redo" => |s, tx| s.reader_undo(true, tx),
        "reader.toggle-fold" => |s, _| s.toggle_current_page_fold(),
        "sheet.save" => |s, tx| s.sheet_save(tx),
        "sheet.cancel" => |s, tx| s.sheet_escape(tx),
        "help.close" => |s, tx| s.close_layer(tx),
        "writer.bold" => |s, tx| s.format(Fmt::Bold, tx),
        "writer.italic" => |s, tx| s.format(Fmt::Italic, tx),
        "writer.inline-code" => |s, tx| s.format(Fmt::Code, tx),
        "writer.strikethrough" => |s, tx| s.format(Fmt::Strike, tx),
        "writer.link" => |s, tx| s.format(Fmt::Link, tx),
        "writer.wiki-link" => |s, tx| s.format(Fmt::Wiki, tx),
        "writer.blockquote" => |s, tx| s.format(Fmt::Quote, tx),
        "writer.toggle-checkbox" => |s, tx| s.writer_toggle_checkbox(tx),
        "writer.move-up" => |s, tx| s.writer_move_lines(false, tx),
        "writer.move-down" => |s, tx| s.writer_move_lines(true, tx),
        "writer.heading-1" => |s, tx| s.writer_heading(1, tx),
        "writer.heading-2" => |s, tx| s.writer_heading(2, tx),
        "writer.heading-3" => |s, tx| s.writer_heading(3, tx),
        "writer.heading-4" => |s, tx| s.writer_heading(4, tx),
        "writer.heading-5" => |s, tx| s.writer_heading(5, tx),
        "writer.heading-6" => |s, tx| s.writer_heading(6, tx),
        "writer.plain-paragraph" => |s, tx| s.writer_heading(0, tx),
        "writer.numbered-list" => |s, tx| s.format(Fmt::Number, tx),
        "writer.bulleted-list" => |s, tx| s.format(Fmt::Bullet, tx),
        "writer.task-list" => |s, tx| s.format(Fmt::Task, tx),
        "writer.indent" => |s, tx| s.writer_tab(false, tx),
        "writer.outdent" => |s, tx| s.writer_tab(true, tx),
        "writer.continue-block" => |s, tx| s.writer_enter(tx),
        "writer.follow-link" => |s, tx| s.follow_link_at_caret(tx),
        "writer.find" => |s, tx| s.writer_find(tx),
        "writer.replace" => |s, tx| s.writer_replace(tx),
        "writer.find-next" => |s, tx| s.source_step(true, tx),
        "writer.find-previous" => |s, tx| s.source_step(false, tx),
        "writer.paragraph-focus" => |s, tx| s.toggle_paragraph_focus(tx),
        "writer.typewriter" => |s, tx| s.toggle_typewriter(tx),
        "writer.next-font" => |s, tx| s.next_font(tx),
        "writer.escape" => |s, tx| {
            s.writer_escape(tx);
        },
        "map.left" => |s, tx| s.map_arrow(Arrow::Left, tx),
        "map.right" => |s, tx| s.map_arrow(Arrow::Right, tx),
        "map.up" => |s, tx| s.map_arrow(Arrow::Up, tx),
        "map.down" => |s, tx| s.map_arrow(Arrow::Down, tx),
        "map.select-left" => |s, tx| s.map_select_arrow(Arrow::Left, tx),
        "map.select-right" => |s, tx| s.map_select_arrow(Arrow::Right, tx),
        "map.select-up" => |s, tx| s.map_select_arrow(Arrow::Up, tx),
        "map.select-down" => |s, tx| s.map_select_arrow(Arrow::Down, tx),
        "map.toggle-select" => |s, _| s.map_toggle_select_current(),
        "map.root" => |s, tx| s.map_root(tx),
        "map.page-down" => |s, tx| s.map_page(true, tx),
        "map.page-up" => |s, tx| s.map_page(false, tx),
        "map.toggle-fold" => |s, tx| s.map_toggle_selected(false, tx),
        "map.toggle-fold-recursive" => |s, tx| s.map_toggle_selected(true, tx),
        "map.branch-only" => |s, tx| s.map_toggle_branch_only(tx),
        "map.fold" => |s, tx| s.map_set_selected_fold(true, tx),
        "map.unfold" => |s, tx| s.map_set_selected_fold(false, tx),
        "map.preview" => |s, tx| s.map_preview(tx),
        "map.expand-all" => |s, tx| s.map_expand_all(tx),
        "map.collapse-to-level" => |s, tx| s.map_collapse_to_level(tx),
        "map.fit" => |s, tx| s.map_fit(tx),
        "map.layout" | "board.layout" | "reader.layout" => |s, tx| s.open_layouts(tx),
        "map.center" => |s, tx| s.map_center(tx),
        "map.zoom-in" => |s, tx| s.map_zoom_step(1.25, tx),
        "map.zoom-out" => |s, tx| s.map_zoom_step(0.8, tx),
        "map.delete" => |s, tx| s.map_delete(tx),
        "map.edit" => |s, tx| s.map_edit(tx),
        "map.follow-link" => |s, tx| s.map_follow_link(tx),
        "map.edit-subtree" => |s, tx| s.map_edit_branch(tx),
        "map.add-child" => |s, tx| s.map_add(crate::map_app::Place::Child, tx),
        "map.add-sibling" => |s, tx| s.map_add(crate::map_app::Place::After, tx),
        "map.add-sibling-before" => |s, tx| s.map_add(crate::map_app::Place::Before, tx),
        "map.toggle-task" => |s, tx| s.map_toggle_task(s.map_selected(), tx),
        "map.move-left" => |s, tx| s.map_move_arrow(Arrow::Left, tx),
        "map.move-right" => |s, tx| s.map_move_arrow(Arrow::Right, tx),
        "map.move-up" => |s, tx| s.map_move_arrow(Arrow::Up, tx),
        "map.move-down" => |s, tx| s.map_move_arrow(Arrow::Down, tx),
        "map.move-to-heading" => |s, tx| s.map_move_menu(tx),
        "map.outdent" => |s, tx| s.map_step(crate::map::Step::Out, tx),
        "map.heading-1" => |s, tx| s.map_level(1, tx),
        "map.heading-2" => |s, tx| s.map_level(2, tx),
        "map.heading-3" => |s, tx| s.map_level(3, tx),
        "map.heading-4" => |s, tx| s.map_level(4, tx),
        "map.heading-5" => |s, tx| s.map_level(5, tx),
        "map.heading-6" => |s, tx| s.map_level(6, tx),
        "map.paragraph" => |s, tx| s.map_convert(crate::map::NewKind::Paragraph, tx),
        "map.task" => |s, tx| s.map_convert(crate::map::NewKind::Task, tx),
        "map.bulleted" => |s, tx| s.map_convert(crate::map::NewKind::Bullet, tx),
        "map.numbered" => |s, tx| s.map_convert(crate::map::NewKind::Number, tx),
        "map.undo" => |s, tx| s.map_undo(false, tx),
        "map.redo" => |s, tx| s.map_undo(true, tx),
        "map.cut" => |s, tx| s.map_cut(tx),
        "map.copy-node" => |s, tx| s.map_copy(false, tx),
        "map.copy-subtree" => |s, tx| s.map_copy(true, tx),
        "map.paste" => |s, tx| s.map_paste_key(tx),
        "map.find" => |s, tx| s.open_find(tx),
        "map.find-next" => |s, tx| find_step_or_open(s, true, tx),
        "map.find-previous" => |s, tx| find_step_or_open(s, false, tx),
        "map.escape" => |s, tx| {
            s.map_escape(tx);
        },
        "board.left" => |s, tx| s.board_move_sel_h(-1, tx),
        "board.right" => |s, tx| s.board_move_sel_h(1, tx),
        "board.up" => |s, tx| s.board_move_sel_v(-1, tx),
        "board.down" => |s, tx| s.board_move_sel_v(1, tx),
        "board.select-left" => |s, tx| s.board_extend_sel_h(-1, tx),
        "board.select-right" => |s, tx| s.board_extend_sel_h(1, tx),
        "board.select-up" => |s, tx| s.board_extend_sel_v(-1, tx),
        "board.select-down" => |s, tx| s.board_extend_sel_v(1, tx),
        "board.toggle-select" => |s, _| s.board_toggle_select_current(),
        "board.select-column-down" => |s, tx| s.board_select_column_down(tx),
        "board.home" => |s, tx| s.board_home(tx),
        "board.end" => |s, tx| s.board_end(tx),
        "board.page-down" => |s, tx| s.board_page(true, tx),
        "board.page-up" => |s, tx| s.board_page(false, tx),
        "board.move-up" => |s, tx| s.board_move_card_v(-1, tx),
        "board.move-down" => |s, tx| s.board_move_card_v(1, tx),
        "board.move-left" => |s, tx| s.board_move_h(-1, tx),
        "board.move-right" => |s, tx| s.board_move_h(1, tx),
        "board.toggle-task" => |s, tx| s.board_toggle_selected_task(tx),
        "board.open" => |s, tx| s.board_open_selected(tx),
        "board.new-task" => |s, tx| s.board_new_card_in_active_column(tx),
        "board.move-to-column" => |s, tx| s.board_move_menu(tx),
        "board.tags" => |s, tx| s.board_open_tag_picker(tx),
        "board.toggle-fold" => |s, tx| s.board_toggle_selected_fold(tx),
        "board.fold" => |s, tx| s.board_set_selected_fold(true, tx),
        "board.unfold" => |s, tx| s.board_set_selected_fold(false, tx),
        "board.edit" => |s, tx| s.board_edit_selected(tx),
        "board.delete" => |s, tx| s.board_delete(tx),
        "board.copy" => |s, tx| s.board_copy(tx),
        "board.undo" => |s, tx| s.board_undo(false, tx),
        "board.redo" => |s, tx| s.board_undo(true, tx),
        "board.follow-link" => |s, tx| s.board_follow_link(tx),
        "board.find" => |s, tx| s.open_find(tx),
        "board.find-next" => |s, tx| find_step_or_open(s, true, tx),
        "board.find-previous" => |s, tx| find_step_or_open(s, false, tx),
        "board.escape" => |s, tx| {
            s.board_escape(tx);
        },
        // The editor follows a Ctrl-clicked link itself; this entry lists it in Settings.
        "writer.follow-link-click" => |_, _| {},
        _ => return None,
    })
}

/// F3, Shift+F3, Ctrl+G, Ctrl+Shift+G, n and N in Preview and Map: the next or previous match,
/// or Find opening when no query exists.
fn find_step_or_open(s: &mut App, forward: bool, tx: &mut Tx) {
    if s.find_query().is_some() {
        s.find_step(forward, tx);
    } else {
        s.open_find(tx);
    }
}
