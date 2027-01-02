# Tarn design system

Tarn is a Markdown notes desktop app written in Rust and drawn with Rune. This describes
the desktop design system implemented in `desktop/src/ui/tokens.rs`,
`desktop/src/ui/styles.rs`, and `desktop/src/ui/components/`. `tarn-design-system.html` shows
it; `tokens.css` holds the values; `ISSUES.md` tracks settled and remaining findings.

## Character

Warm paper and ink, one violet accent, hairlines instead of boxes, very little shadow. The
chrome is quiet and small (10 to 14 pt) so the note is the loudest thing in the window. Every
action has a key, and the key is shown wherever the action is.

## Colour

A theme is eight colours: page, sidebar, ink, second ink, muted text, faint marks, accent,
error. Every built-in theme, including Paper and Ink, derives its remaining tones through
`theme::build()` and `theme::with_accent()`: the hairline is the page 11% toward ink, hover is
ink at 6%, active is ink at 9%, the soft fill is the page 12% toward the accent, the code fill
is the page 4.5% toward ink. Dark themes use 10%, 5%, 8% and 20%. There are 14 built-in themes,
a fifteenth that follows the Omarchy desktop theme, and ten accents. Settings lists the Omarchy
theme once, under the mode its `colors.toml` declares. Picked there under Match system, it is
followed in both modes, as one Omarchy theme can come in both, until a built-in theme is picked.
An Omarchy accent that reads as the text colour gives way to the theme's blue (PAGE-43).

Colour is used by role, never by hex. `tokens::Zone` (`Chrome`, `Panel`, `Page`) supplies
zone-matched hover fills, selected fills, and contrast-lifted icon inks (at least 3.2:1 on
every theme). The page and the side panels take roles derived from `roles.rs` and lifted until
they read: faint text at 4.5:1, rows 1.43 times that, current text 1.15 times that again. An
accent is moved toward white or black until it reaches 3:1.

The scrim behind a dialog is the page colour darkened 85%, at 40% over light and 60% over dark.

## Type

All desktop UI chrome, Kanban (Board mode), and Map mode use **Inter Variable** (`theme::SANS`)
and **Berkeley Mono** (falling back to bundled **JetBrains Mono**, `theme::UI_MONO_FALLBACK`)
with Linear's typography tokens in `ui/styles.rs`:

- **Primary UI, Board & Map typeface**: `Inter Variable`, with OpenType features
  `'cv01' 1, 'ss03' 1, 'zero' 1` (`styles::INTER_FEATURES`), plus `'tnum' 1`
  (`styles::INTER_FEATURES_TNUM`) for tabular figures (counts, badges).
- **UI monospace typeface (`styles::ui_mono_family`)**: `Berkeley Mono` when installed locally,
  falling back to bundled `JetBrains Mono` (then `IBM Plex Mono` / `ui-monospace`). Weight `400`
  (`styles::weight::REGULAR`), sizes `12` (`styles::scale::MONO_SM`) and `14`
  (`styles::scale::MONO_MD`), line height `1.40–1.71` (`styles::mono_line` = `1.45×`), tracking
  `-0.013em` (`styles::mono_tracking`), and OpenType features `'cv01' 1, 'ss03' 1`
  (`styles::MONO_FEATURES`, plus `'liga' 0, 'clig' 0, 'calt' 0` via `styles::MONO_CODE_FEATURES`
  for code blocks/diffs/inline code). Used for keycaps (`styles::keys`), literal metadata
  (`styles::literal`: paths, URLs, tokens, MCP/Sync configs), Map zoom HUD, and code in Kanban
  (Board) and Map mode.
- **Panel family (`panel_font`)**: `Inter Variable` by default (older `"quattro"` settings
  upgrade seamlessly), or fontconfig's system monospace when explicitly set to `"mono"`. Used for
  navigation (side panels, menus) and tooltips.
- **Weights (`styles::weight`)**: `300` (`LIGHT`), `400` (`REGULAR`), `510` (`MEDIUM`), `590`
  (`SEMIBOLD`).
- **Size scale (`styles::scale`)**: 14 Linear Inter steps plus 2 UI monospace steps — `10`
  (`CAPTION`, capitals with 1 px tracking; compact key caps at `14 pt` lh), `11` (`SMALL`,
  tooltips, sidebar outline entries, count pills), `12` (`CONTROL` / `MONO_SM`, buttons,
  segments, descriptions, menus, sidebar rows, full key caps at `17 pt` lh, literal metadata,
  Map zoom HUD), `13` (`BODY`, dialog body, single-line fields, toasts, find field), `14`
  (`ROW_TITLE` / `MONO_MD`, Settings row titles, palette rows, larger monospaced UI text), `15`
  (`PALETTE_INPUT`), `16` (`SUBHEADING`), `17` (`TITLE`), `20` (`HEADING_SM`), `24`
  (`HEADING_MD`), `32` (`HEADING_LG`), `48` (`DISPLAY_SM`, welcome wordmark), `64`
  (`DISPLAY_MD`), `72` (`DISPLAY_LG`).
- **Letter spacing (`styles::inter_tracking`, `styles::mono_tracking`)**: Inter uses `-0.022em`
  at `48–72px`, `-0.012em` at `20–32px`, `-0.011em` at `15px`, `-0.010em` at `13–17px` (other
  than `15px`), and `0` below `13px`; UI monospace uses `-0.013em` at all sizes.

The note (Preview and Source editor) is not chrome. Its fonts (`PROSE_FONTS`, `EDITOR_FONTS`,
`CODE_FONTS`) remain untouched as the user's choice, and every Preview size is a multiple of the
body size B: `size(step) = round(B × 1.25^step)`, H1 to H4 at steps 3, 2, 1 and 0.5, body line
1.6, headings 1.25 and 1.35, code 0.84 B, quotes 0.94 B.

## Shape, spacing and size

All tokens live in `desktop/src/ui/tokens.rs`, aligned with Linear's compact 4 pt grid, 5-step
radius vocabulary, and hairline border system (while preserving all 15 Tarn colourschemes):

- Spacing grid: 4 pt base unit (`4, 8, 12, 16, 20, 24, 28, 32`) plus `1` and `2` micro steps,
  `8 pt` element gap (`GAP_FIELD` / `GAP_CONTROL`), `12 pt` input/button padding (`16 pt` for
  primary Md buttons), symmetric 4-corner card padding (`PAD_CARD_COMPACT` = `8 pt` for popup
  menus, dropdowns, autocomplete, panel-card lists, and board columns; `PAD_CARD` = `12 pt` for
  board task cards, bloom previews, canvas peek header, and canvas formatting popout;
  `PAD_CARD_MODAL` = `16 pt` for `MiniCard` sheets, `PickerModal` Command Palette & Tag Picker,
  Settings, Layout Picker, confirmation popovers, and Welcome action cards, matching the
  sidebar's `16 × 16 pt` corner alignment), and `24 pt` form dialog padding (`PAD_DIALOG`).
- Linear radius vocabulary (`2 / 4 / 6 / 12 / 9999`): `SMALL` (2) for micro indicators, `INNER`
  (4) for badges, tags, key caps, checkboxes, and inner pills inside `6 pt` tracks, `CONTROL` /
  `FIELD` (6) for all buttons (primary, outline, ghost, icon), inputs (panel & dialog), list/menu
  rows, segmented/stepper tracks, floating bars, tooltips, and subtle cards, `COLUMN` / `DIALOG`
  (12) for modal dialogs, popup menus/cards, panel cards, board columns, and the framed main
  workspace corners, `PILL` (9999) for toasts, notices, pill buttons, count pills, and switches.
- Border thickness (`tokens::border`): `HAIRLINE` (0.5 pt) for structural frames, dialogs,
  popups, panels, floating bars, tooltips, dividers, subtle cards, and keycaps; `CONTROL` (1.0 pt)
  for interactive control outlines (outline/destructive buttons, text inputs, checkboxes, choice
  cards/pills); `ACTIVE` (1.5 pt) for a selection at rest; `FOCUS` (2 pt)
  for the keyboard focus ring. Rune rounds a line down to whole device pixels, so 2 pt is the
  thinnest ring that stays 2 px on a 1× or 1.25× display.
- Control heights (strict 4 pt steps): `CONTROL_BAR` (24) in bars and pills, `CONTROL_PANEL` (28)
  in panels, menu/palette/settings rows (`MENU_ROW` = 28), segments, switches (`48 × 28`), and
  row buttons, `CONTROL_DIALOG` (32) in dialog buttons, dialog inputs, and toasts. Title bar and
  panel footers share 40 pt (`TITLEBAR_H` / `FOOTER_H`); when any docked sidebar is visible
  outside Zen mode (`ui::ShellFrame`), the window uses one seamless `p.side` outer background
  behind both full-height sidebars and frames the main surface `MAIN_TOP` (8) from the top edge
  with `DIALOG` (12) rounded top corners beside each open sidebar and a `0.5 pt`
  `Roles::panel(p).hairline` border, returning to full-bleed `p.bg` when both sidebars close or
  Zen mode is active; side-panel rows share 28 with 16 inset and text at 24.
- Icon sizes couple to button size: 12 in 24 pt mini-bars and find bar, 14 in 24 pt title bar
  and 28 pt panel or dialog close buttons, 16 in the 28 pt formatting toolbar, 10 for fold
  chevrons.
- Disabled uses 38% opacity for icons and plain labels and 45% for bordered buttons, distinct
  from busy async buttons at 65% fill with a busy label.
- Pointer targets are at least 24 by 24.

## Elevation

`tokens::Elevation` and `tokens::border` (`border::surface`, `border::panel`, `Elevation::border_spec`,
`Elevation::shadows`, `Elevation::frame`) are the single source of truth for all surface hairline
borders and neutral drop shadows across every light and dark Tarn colourscheme (with no hard outer
black ring shadows): `Toolbar` (`0 2px 4px`, for mini-bars, formatting toolbar, zen pill, toasts,
tooltips, canvas HUDs), `Card` (`0.5 pt` `border::panel` hairline with zero outer drop shadow for
embedded panel cards such as the Note-mode Open tabs shelf), `Popup` (`0.5 pt` `border::surface` hairline + `0 4px 12px` drop shadow for menus, find bar,
layout picker, top-bar Open tabs dropdown, autocomplete, bloom cards, canvas toolbars, and framed
canvas cards), `Dialog` (`0.5 pt` `border::surface`
hairline + `0 4px 32px` shadow for Settings, Lock, Palette, Help, Edit sheet, Lightbox,
Peek), `Segment` (`0 1px 2px` for raised active segments and primary CTA buttons), `Knob` (switch
knob), and `SelectionGlass` (`0 2px 4px`). Docked side panels sit seamlessly on `p.side` with no
shadow or panel divider border (the framed main surface's `0.5 pt` `border::panel` supplies the
edge, while narrow-window overlay drawers keep compact `drawer_shadow` and a `0.5 pt` hairline).
Floating minibars apply `group_opacity` directly on the pill rather than on a clipped ancestor
wrapper so opacity fades never clip their shadow into a rectangle. Scrollable board columns and
swimlanes use native alpha fades (`El::scroll_fade`) rather than painted opaque gradient slabs,
while click-to-reveal overflowing Board cards and Map nodes/cards clip cleanly and signal overflow
with the shared triple-dots indicator (`overflow_dots_row` / `overflow_dots_badge`).

## Motion

The values follow Emil Kowalski's animation guidelines. Named constants in `tokens::motion`:

| What moves | In | Out | Shape |
|---|---|---|---|
| Hover colour | 0.1 s `ease` | same | colour only |
| Controls a hover reveals (`hover_reveal`) | 0.12 s `ease` | same | fade |
| Press (`pressable`) | 0.1 s | 0.16 s | scale to 97 %, icon buttons 95 %, cards 98.5 % |
| Tooltip | 0.125 s | 0.08 s | fade and scale from 97 %, no wait within 0.3 s of the last one |
| Menu, popover, find bar, selection bar (`popup`) | 0.15 s | 0.1 s | fade and scale from 97 %, from what opened it |
| Dialog and its scrim (`dialog`, `scrim`) | 0.2 s | 0.14 s | fade and scale from 97 % about the middle, scrim fades in step |
| Toast, notice (`toast`) | 0.16 s | 0.14 s | fade and an 8 pt rise |
| Row or card joining a list (`arrive`) | 0.16 s | at once | fade |
| Sidebar, outline, zen, drawers | 400 ms on `cubic(0.32, 0.72, 0, 1)` | same | slide from their edge, no fade; a docked panel from a key too |
| In-place mode swaps | spring 0.16 | same | fade from 40 % |
| Tabs, board and list layout | spring 0.18 | same | slide or glide |
| Chrome stepping aside while typing | spring 0.25 | same | fade |

Rules that go with them:

- **Everything that mounts says how.** An element with no transition of its own takes Rune's 0.3 s
  fade, slower than anything in the table. Give it a `Presence` with `.on(el)`, and
  `Presence::none()` (or `mount_whole()`) when it belongs to something already moving.
  `inv_motion_settles_and_keys_land_at_once` in `desktop/tests/invariants.py` catches a leftover.
- **Leaving is faster than arriving, along the same path.** Something that leaves a list goes at
  once, so its neighbours close over an empty place.
- **One thing moves at a time.** A container moves and its contents ride along whole. The page does
  not fade when a panel beside it opens.
- **A panel that slides stays opaque**, going out as well as coming in.
- **A reversal turns back from where it is.** The curves are springs or proportional tweens, so a
  second click mid-flight never restarts from the end.
- **What a key does lands at once**, not only overlays: folders, tabs, modes
  and find call `motion::land_if_keyed(tx)`. The selection outline still glides, since it shows
  where the selection went.
- **Side panels slide from a key too**, since the whole page moves over and the eye has to follow
  it. The toggle calls `motion::slide_panels(tx)`, which puts the page and title bar on the
  panel's own curve, and the panel is built with `tokens::motion::panel`. Any code that opens or
  closes one does the same, or a gap opens between the panel and the page.

Under reduced motion everything jumps. Rune shortens only long curves then, so every
`hover_motion` takes its curves from `motion::hover` (or `hover_fade` / `hover_reveal`), which
gives `Anim::INSTANT` under reduced motion; `hover_motion_respects_reduced_motion` enforces it. A toast stays 1.6 s, Undo stays 6 s (with an inline no-hole draining `UndoRow` hairline under `Undo` for 4 s, `motion::INLINE_UNDO_SECS`), and armed destructive
buttons lapse after 2 s in the edit sheet.

- **Keyboard-instant overlays (`P-MOT-01`)**: overlay motion helpers in `tokens::motion`
  (`popup`, `dialog`, `scrim`, `overlay_fade`, `overlay_slide_pair`) take an explicit
  `InputSource::{Pointer, Keyboard}` parameter rather than duplicating conditionals per screen.
  - Keyboard-triggered opens (`Ctrl+K`, `Ctrl+O`, `Shift+F10` / Menu key, quick-move `M`,
    `Ctrl+,`, `?`, `t`, `L`, narrow-window drawer shortcuts, palette `←`/`→` mode switches) and
    `Esc` / keyboard dismissals resolve to `Transition::none()` for immediate crispness. The whole
    layer shows on the frame of the key, card and contents included, not only its scrim:
    `App::open_layer` makes a keyboard open's change instant (`Tx::instant`). A parent that drops
    a child on `Esc` uses `motion::drop_at_once`, since the child's own exit curve wins otherwise.
  - Pointer-triggered popovers, menus, drawers, and modal dialogs keep `popup` / `dialog` /
    `slide_reversible` / `slide_pair` feedback (preserving all directional-continuity structural
    gates).

- **Directional continuity**: every sliding transition must animate in the direction of the
  underlying move — entering from where the item came from and exiting toward where it goes.
  - Edge-anchored drawers and disclosures travel away from their anchor on enter and return into
    it on exit (left sidebar enters moving `Right`, right outline enters moving `Left`, subtasks
    and header notes unfold moving `Down`).
  - Sequential views sweep along one continuous vector (`slide_pair`: next tab/palette mode moves
    `Left`, previous moves `Right`; next vertical Settings page moves `Up`, previous moves `Down`).
  - Items moving between two regions travel along the line connecting them (a card moved to
    another column glides across to it). A board column folding to its rail stays where it is and
    narrows, and unfolding widens it back: neither slides.
  - **Verification gate**: every sliding transition under `desktop/src/ui/` must be built through
    `tokens::motion::slide_reversible` or `tokens::motion::slide_pair` using `tokens::motion::Travel`
    (enforced by `directional_transitions_use_motion_helpers` and
    `directional_motion_vectors_match_travel_direction` in `ui/tokens.rs`, plus runtime frame-level
    direction checks when adding or changing animations).

## Components

**Two-size cap & reuse rule** (enforced by `components_lock_to_at_most_two_sizes`, `no_hand_rolled_components_outside_components_dir`, and `every_component_registered_in_design_system_docs_and_fsm` in `desktop/src/ui/tokens.rs`): every component in `desktop/src/ui/components/` is locked to **at most 2 sizes** (`Sm`/`Md` or `Panel`/`Dialog`), screens never hand-roll duplicate widgets, and every component module below is declared here, built into `tarn-design-system.html`, and state-machine verified in `desktop/tests/component_fsm.py`.

| Module | Exports & 2-size cap | Purpose & callers |
|---|---|---|
| `components/button.rs` | `Button`, `ButtonSize::{Sm(24), Md(32)}`, `ButtonVariant::{Primary, Outline, AccentOutline, Ghost, GhostAccent, Pill, PillError, Destructive, ArmedDestructive}` | All text buttons, inline ghost actions ("Show all", Undo/Dismiss, vault switcher), and status pills ("Single file", sync status). |
| `components/icon_button.rs` | `IconButton`, `IconButtonSize::{Sm(24), Md(28)}`, `ToggleKind::{Switch, PanelActive, AccentSwitch, Radio}` | All icon buttons, text micro-toggles (`Aa`/`W`/`−`/`+`/zoom), hover-only inline row buttons (`on_press_pointer`), and rotating disclosure chevrons (`IconButton::disclosure`). Every active toggle across sidebar, topbar, find bar, mini-bars, and panels shares the single unified active-control surface in `Highlight::apply_active_control` (`Highlight::active_fill` + `0.5 pt` `Highlight::active_border`). |
| `components/mini_bar.rs` | `mini_bar`, `mini_bar_at`, `mini_button`, `mini_button_at`, `toolbar_surface` | Floating pill action bars delegating buttons to `IconButton` (zoom-scalable on Map). |
| `components/mini_card.rs` | `MiniCard`, `MINI_CARD_PAD`, `MINI_CARD_HEADER_H`, `MINI_CARD_FOOTER_H` | Modal mini-cards with symmetric `16 × 16 pt` 4-corner alignment (`56 pt` header, `52 pt` footer, top-right `mini_bar` inset `14 × 14 pt` so `×` sits `16 × 16 pt` from the corner, `×` always rightmost): Edit sheet, Card mini-window, Help sheet, Lightbox, Expanded Table, Expanded Mermaid. |
| `components/input.rs` | `InputSize::{Panel(28), Dialog(32)}`, `input_frame`, `password_field`, `literal_field`, `secret_display`, `area_frame`, `mono_box`, `Hint` | All bordered inputs, password fields with reveal toggle, read-only monospace URL/endpoint boxes, and multiline areas. Every text field's placeholder is set with `Hint::hint`, which leads it with a four-per-em space so the focused caret never sits on its first letter (`field_placeholders_clear_the_caret`). |
| `components/search_field.rs` | `SearchField`, `SearchFieldVariant::{Framed(InputSize), Header}` | Unified search/filter input with leading icon/chips, inline clear `IconButton(Sm)`, and optional trailing `<kbd>` hint (Sidebar, Settings, Palette, Tag Picker, Help). |
| `components/choice.rs` | `CHECKBOX_STROKE_W` (1 pt), `CheckboxSize::{Sm(14), Md(16)}`, `checkbox_box`, `checkbox_box_sized`, `checkbox_control`, `choice_card`, `tonal_choice_card`, `choice_pill` | All square checkboxes (Board Tags menu, Tag Picker, MCP tools, Board subtasks, Preview prose tasks, Map task boxes; `checkbox_box` uses `Sm` 14 × 14, every size shares a fixed `1 pt` border stroke with no scale multiplier, and an open box's outline is `p.mark` lifted to `3.2:1` on `p.bg` and `p.side`, since the outline is the control), radio choice cards (Settings), borderless tonal choice cards (`Layer::Layouts` unified mode & layout popover), and selectable pills (Settings accent/sync/MCP). |
| `components/status_toggle.rs` | `status_toggle` | Dedicated task status toggle pill (`ProgressCircle(Sm)` + `"Open"`/`"Done"`/`"New task"`, distinct from square checkboxes) in Card Mini-Window. |
| `components/progress_circle.rs` | `ProgressCircleSize::{Sm(12), Md(14)}`, `progress_circle`, `progress_circle_labeled`, `progress_circle_toggle`, `column_progress_color`, `task_progress_color`, `progress_pct_label` | Unified circular progress indicator across all Board layouts (`Columns`, `Dense`, `Strips`, `Lens`, `Swimlanes`, dragged headers) and Card Mini-Window with **zero checkmarks**: `0%` hollow outer ring, `0 < frac < 1` outer ring + clockwise 12-o'clock inner sectoral wedge, `100%` outer ring + full inner filled circle (two concentric circles matching the sectoral gap). Columns use static stage fill (`board::column_stage_fraction`, updating when columns are swapped) + deterministic title-derived 6-hue color (`board::column_hue_index`, invariant on reorder); cards use `board::card_progress_fraction` (`0%` blue open, partial orange wedge `done/total`, `100%` green complete). |
| `components/action_card.rs` | `action_card` | Clickable bordered push-button action card (`role="button"`, `Highlight::chrome`) for Welcome entry actions. |
| `components/switch.rs` | `switch` | 50 × 28 pill toggle switch with 24 pt `Elevation::Knob` thumb in Settings. |
| `components/segmented.rs` | `SegmentedSize::{Sm(24), Md(28)}`, `segmented`, `segmented_sm`, `settings_seg`, `settings_seg_literal`, `Seg`, `seg` | Unified segmented controls with a raised `Elevation::Segment` pill on a `p.side` track (Help mode tabs at `Sm`; Settings at `Md`) and a clipped active-ink sweep gliding on `TAB_SLIDE_SPRING` for pointer clicks and snapping instantaneously on keyboard switches (`P-MOT-01`, `P-MOT-04`) and reduced motion. |
| `components/stepper.rs` | `stepper` | Numeric `− / value / +` stepper composed from `IconButton::text(Sm)` on a `p.side` track (Settings font size). |
| `components/kbd.rs` | `Keycap` (`KeycapVariant::{Ghost, Surface}`, `.ghost()`, `.surface()`, `.active(bool)`), `KeycapGroup`, `kbd`, `kbd_spacer`, `kbd_measure_w`, `key_hint`, `normalize_label` | All `<kbd>` keycaps (borderless, backgroundless ghost caps with `0 pt` intra-chord gap by default, plus optional `Surface` framed variant) and `key + caption` hints across Ctrl-K Palette, Tag Picker, Keyboard Help, Settings → Shortcuts, menus, sidebar, sheets, lightbox, layouts, toasts, and autocomplete. |
| `components/badge.rs` | `TAG_PILL_H` (20 pt), `TagBadge`, `TagBadge::tag`, `TagTone::{Accent, Neutral, Tinted, Tag}`, `TagBadge::slot`, `tag_badge`, `tag_pill`, `tag_pill_measure_w`, `tag_hue_color`, `stage_pips`, `RailTick`, `RailTicksSize::{Sm(12×2), Md(16×3)}`, `rail_ticks`, `card_hairline_border`, `count_pill`, `count_pill_on`, `status_dot`, `progress_dot`, `ProgressRailSize::{Sm(72), Md(96)}`, `segmented_progress_rail`, `segmented_progress_rail_full`, `COMPACT_PROGRESS_W` (114 pt), `compact_progress_bar`, `compact_progress_bar_with_key`, `progress_summary`, `subtask_progress`, `drag_stack_badge`, `note_status_icons`, `error_line` | Unified tag display across the entire application via `TagBadge::tag` / `tag_pill` (Board cards, Swimlane headers, Board solo/tags menus, Card Mini-Editor, Tag Picker, Sidebar tag search rows, Preview tag lines & frontmatter, #tags inside Preview, Edit, Map and Board text via `TagBadge::slot` — with Preview `Typeset` layout as the sole editorial Latin Modern small-caps exception): fixed `20 pt` (`TAG_PILL_H`) rounded pills (`radius::PILL`, uniform across static, clickable, and removable forms), `0.5 pt` (`border::HAIRLINE`) border, concentric `6 pt` deterministic 6-hue color dot (`[green, orange, magenta, cyan, yellow, blue]`, contrast-lifted `>= 3.2:1` via `tag_hue_color`), optically vertically centered `11 pt` Inter Variable (`pl 6 / pr 8`, `gap 4`, `pb 2` lowercase lift; removable uses concentric `16 × 16` `×` with `pr 1.5` and balanced `2 + 3 pt` inner spacing), zero `#` symbols, zero tag icons, and `tag_pill_measure_w` for `+N` overflow fitting; non-tag `TagBadge::new` (`TAG_PILL_H = 20 pt`, `radius::INNER`, `14%` dark / `12%` light wash, `4.8:1` ink, optically centered `12 pt` Inter Variable) for mode/capability/status chips; `stage_pips`, folded-column & distant-stage task tick stacks (`rail_ticks`: `Sm` `12 × 2 pt` in Dense `32 pt` rails, `Md` `16 × 3 pt` in Columns `40 pt` and Lens `52 pt` rails), `card_hairline_border`, tabular counts, `2 pt` segmented hairline progress rails (`segmented_progress_rail`, full-width `segmented_progress_rail_full`, and fixed-width `114 pt` `compact_progress_bar` = `34 pt` right-aligned tabular count + `8 pt` gap + `72 pt` `Sm` rail), drag stack pill, lock/conflict icons, and WCAG error lines. |
| `components/menu.rs` | `menu_list`, `menu_surface`, `menu_row_frame`, `menu_rows`, `menu_rows_width`, `menu_row`, `menu_item`, `menu_sep`, `picker_head`, `confirm_popover`, `submenu_pos`, `MenuCheck`, `MenuEntry`, `MenuItem`, `MenuSubmenu`, `MENU_PAD`, `MENU_ROW_PX`, `MENU_TRAILING_SLOT`, `MENU_CHEVRON_SLOT` | All popup menus (`menuitem`, `menuitemradio`, `menuitemcheckbox`, `MenuCheck::Active` raised-fill radio rows without redundant trailing checkmarks, submenu chevrons right-aligned to the same `12 pt` column as ghost keycaps unless a menu mixes keycaps and checkmarks on the same row, trigger-aligned submenus with `ArrowRight`/`ArrowLeft` and hover-intent triangle grace, and `vh - 32` `scroll_fade` vertical scroll), structured menus (`MenuOf::OpenTabs` via `menu_surface` + `menu_row_frame`), embedded mode rows (`Layer::Layouts`), quick-move pickers, Palette mode dropdown, and anchored confirmation popovers. |
| `components/picker_modal.rs` | `PickerModal`, `PICKER_TOP_FRAC`, `PICKER_FOOTER_H`, `PICKER_SCROLL_FADE` | Top-anchored (11% offset) modal picker frame with `56 pt` `SearchField::header`, `8 pt`-padded listbox with native scroll fade, and `52 pt` `key_hint` footer aligning all 4 corners to `16 × 16 pt` (Command Palette and Tag Picker). |
| `components/empty_state.rs` | `EmptyState`, `EmptyStateSize::{Sm, Md}` | Unified empty states (`Sm` compact caption for Help/Settings/Tag Picker; `Md` 32 × 32 icon tile + title + subtitle + CTA for Sidebar & Main empty vault and the board with no columns). |
| `components/diff_view.rs` | `DiffView`, `DiffRow`, `DiffLineKind`, `diff_line_colors` | Unified code/conflict diff block (Preview diff fences and Editor sync-conflict comparison). |
| `components/selection.rs` | `selection_bar`, `selection_overlay`, `drop_zone`, `fold_pill`, `task_hover_bar` | Shared spatial Board & Map chrome: floating multi-select bar (`BarAction`s: labelled ones as ghost `Button` with glyph, name and `kbd` keycap, then after a divider quiet ones such as Delete as icon `mini_button`s, then Clear), accent border-only selection overlay, dashed drop-zone slot, branch fold pill, and card/node hover action bar (on Board led by a `PX_24` fade into the card's own surface, so the first line dissolves under the buttons). |
| `components/toast.rs` | `toast_bar` | Bottom-pinned floating toast / undo / error-notice pill (`toolbar_surface`, `Button::ghost` / `ghost_accent`). |
| `components/undo_row.rs` | `UndoRow`, `UndoRowSize::{Sm(28), Md(36)}`, `DRAIN_H`, `drain_fraction`, `drain_remaining` | Inline no-hole draining-Undo row (`4 s` draining hairline under `Button::ghost_accent(Sm)`, static under reduced motion) for Sidebar note delete (`Sm`) and Board card delete (`Md`). |
| `components/canvas_overview.rs` | `CanvasOverview`, `CanvasOverviewSize::{Sm(148×96), Md(184×118)}`, `OverviewItem` | Bottom-left bird's-eye Canvas Mode overview minimap showing scaled card/group silhouettes and an interactive accent viewport frame (`popup_frame`). |
| `components/connection_dot.rs` | `ConnectionDot`, `ConnectionDotSize::{Sm(8), Md(12)}` | Circular drag-to-connect port handle mounted on the four sides of a selected canvas card or group (`1.5 pt` accent border, accent fill when connecting). |
| `components/panel_card.rs` | `panel_card`, `panel_scroll`, `section_header`, `active_bar`, `branch_bar`, `CARD_BORDER` | Elevated side-panel card (`shelf`), panel scroll with fade, uppercase section headers, 2 pt active edge bar, and 3 pt branch-colour bar. |
| `components/dialog.rs` | `dialog_frame`, `dialog_plane`, `popup_frame`, `popup_max_h`, `popup_scroll`, `bar_edge`, `faded`, `faded_h`, `SCROLL_FADE`, `POPUP_SCROLL_FADE`, `POPUP_VIEWPORT_MARGIN` | Modal dialog frame (`Elevation::Dialog`), popup frame (`Elevation::Popup`), `vh - 32` capped `El::scroll_fade` popup scroller, bar edge chrome, and scroll-fade overlays. |
| `components/divider.rs` | `Divider`, `DividerSize::{Sm(8/48), Md(16/96)}`, `DividerOrientation::{Horizontal, Vertical}`, `DividerFade::{None, Smooth, Linear, Ends}` | Canonical quiet hairline divider (`0.5 pt`, `border::divider(p)` matching the main-area topbar seam) ending cleanly at card padding (`PAD_CARD_COMPACT` 8 pt for `Sm` menus/popups/find, `PAD_CARD_MODAL` 16 pt for `Md` `Ctrl+K`/Help/Tag Picker/Settings) with slow parameterized edge fading (`DIVIDER_FADE_SM` 48 pt / `DIVIDER_FADE_MD` 96 pt) down to `state::DIVIDER_EDGE_ALPHA` (`0.28`, never 0), plus vertical toolbar/rail separators (`bar_sep`). |
| `components/highlight.rs` | `Selectable`, `Highlight`, `GLASS_R` | Single unified Fey/Linear-inspired accent selection codepath (`Selectable::selection`, `selection_outset`, `selection_menu`, `selection_when`, `selection_input`, `Highlight::spatial`) completely independent of pointer hover across all bars, buttons, lists, menus, modals, inputs, Map nodes, Board cards/columns, and Attachments tiles. |
| `components/tooltip.rs` | `tooltip_look` | Floating pill tooltip surface (opaque `p.bg`, `1 pt` `p.line`, `Elevation::Toolbar`). |
| `components/chrome.rs` | `Control`, `label`, `padded`, `bar_sep`, `dots`, `name_tip`, `MARK`, `MARK_ON_INK` | Shared button/choice keyboard activation (`Control`), text label helper, vertical bar separator, window dots, and brand mark. |

- **Tonal regions vs. hairlines**: read-only tonal containers (`c.panel` Preview/Map code and diff
  blocks and Map gallery blocks) separate from the page by surface tone
  without an outer box border or resting drop shadow; Preview YAML frontmatter sits directly on
  `p.bg` as either a `176 pt` right-aligned left margin rail (`0.5 pt` hairline right edge, `24 pt`
  gap when `margin_left >= 200 pt`) or inline `28 pt` property rows between heading and body
  (with bare-paper Latin Modern booktabs colophon in `Typeset` layout); interactive B3 Strips group/lane headers and B4
  Lens focal card containers (`board-lens-focus` / `board-lens-focal-backdrop`) pair `panel_surf`
  fill with a `0.5 pt` (`border::HAIRLINE`) outline; A1 Hairline Board columns and swimlane cells sit
  borderless directly on `p.bg` with `20 pt` column gutters while `1 pt` hairlines
  (`card_hairline_border`) frame interactive cards (`p.bg` with unified `TagBadge::tag` dot pills —
  zero `#` symbols — and unified `ProgressCircle` + `d/n`, freeing the violet accent for selection &
  links), inputs, tables, and floating popups/dialogs.
- **Board folded columns** (`BRD-033`): a folded column stays in the row, in its own place, as a
  `40 pt` (`page::BOARD_RAIL_W`) rail (`32 pt` in A4 Dense), so the workflow's order survives the
  fold. In A1 Hairline the rail sits directly on `p.bg` with `radius::CONTROL`, subtle hover wash,
  and no resting panel fill, outline, or shadow, holding top to bottom the `14 pt` Linear-style
  status circle glyph (`board-folded-bar:{id}`), the quieter tabular card count (`visible/total`
  when filtered) and the column name in semibold `round(B × 0.94)` set vertically (turned a quarter
  clockwise, cut with an ellipsis past `200 pt`). It is as tall as that content, not the column. A
  press opens it (`Ctrl`/`Shift` join the column selection instead), dragging it moves the column, a
  card held over its slice of the row lands at the end of the column (`drop_zone`), and it takes the
  one `Highlight::spatial` selection outline as a header does. Folding and unfolding are one frame
  gliding between the column's width and the rail's on `motion::layout_glide_spring()`, its
  neighbours gliding with it and the outline with them; the frame clips while it glides. Under
  Swimlanes the rail keeps the header row's height and hangs down over the lanes, whose cells leave
  its slice empty. There is no dock.
- **Board new-card composer** (`BRD-032`): adding a card is inline, as adding a column is. The
  composer is the column's last card, built in `ui/board/column.rs` from parts that already exist
  rather than as a component: the board card surface (`c.card`, `1 pt` hairline, `radius::FIELD`,
  card padding), the input focus ring (`input_focus_ring`) while its field has the keyboard, a
  bare `rune::text_input` in the card title style (as the map's inline field and the new-column
  field are), and a row of `key_hint`s for add, add and open, and done.
- **Top bar 3-section layout**: the 40 pt title bar (`titlebar.rs`) lives inside the main surface
  on `p.bg` (beside docked sidebars rather than spanning across the right outline) and organizes
  right-side controls into three hairline-separated sections: `[mode-specific tools] | [unified mode
  & layout pill (`mode-menu-btn`, `Button::pill(Sm)`, showing active mode icon + name, plus `| Layout`
  and rotating chevron in Preview/Map/Board, opening the two-card `Layer::Layouts` popover: a compact
  mode card above an independent 4:3 tonal layout grid card)] | [global all-mode actions
  (Find, Zen, Outline)]`. Both the mode pill and global actions keep identical vertical alignment
  across Source, Edit, Preview, Map, and Board, and fold cleanly into the corner-aligned hover-revealed
  `zen-actions` pill in Zen mode (mirrored on the top-left corner by `zen-left-bar` reusing the same
  breadcrumb + Open tabs dropdown switcher, both inset by `space::FLOAT_EDGE` = `12 pt` along with all
  floating HUDs, find bars, and toolbars). The `Show shortcuts` (`help`) `IconButton`
  sits in the bottom-right corner of the right sidebar footer (`outline_footer_bar`), mirroring
  `foot-settings` in the left sidebar footer.
- **Board top-bar controls, layouts, Tags dropdown & horizontal swimlanes**: Board's mode-specific
  top-bar toggles (`IconButtonSize::Sm`, `24 × 24`, `14 pt` glyphs) are `+ Column` (`icons::PLUS`),
  `Hide done` (`icons::CIRCLE_DASHED`, Linear-style open-tasks icon), `Swimlanes` (`icons::ROWS`,
  shown on `Columns`, `Dense`, `Strips`, and `Lens`), and `Tags` (`icons::TAG`), leaving the board
  header clean with only the H1 title and right-aligned task progress counter (led, while a tag is
  soloed, by that tag as a removable `TagBadge::tag` pill whose `×` shows every card). The unified
  mode & layout picker (`L` or `mode-menu-btn`) offers six `kanban-layout` options:
  - **Columns (`1`, A1 Hairline default)**: borderless columns directly on `p.bg` with `12 pt` column
    header horizontal padding aligned to card content, `8 pt` vertical gap between header and card
    stack, deterministic-color stage `ProgressCircle` headers (counts shown only on folded rails), unified `TagBadge::tag` pills, and `ProgressCircle`
    progress.
  - **Dither (`2`, radial)** and **Amoeba (`3`, radial)**: concentric workflow rings and tag sectors.
  - **Dense (`4`, A4)**: high-density `28 pt` single-line rows expanding in place on selection with a
    unified `10 pt` horizontal grid across header, WIP rail, and task rows; `6 pt` vertical clearance
    between column header and full-width `segmented_progress_rail_full` WIP rail; colored
    `ProgressCircle` stage & task circles (zero checkmarks, live subtask reflection); `32 pt` folded rails; and a hairline Swimlanes matrix
    with a `144 pt` sticky left tag gutter holding `compact_progress_bar`.
  - **Strips (`5`, B3)**: centered controlled-width vertically scrolling issue-tracker stack with no
    command-line footer; hairline-outlined (`0.5 pt` `border::HAIRLINE`) selectable group/lane
    headers on `panel_surf`; `30 pt` strips with line numbers, checkboxes, and strict vertical column
    grid aligning fixed-width `compact_progress_bar` (`COMPACT_PROGRESS_W = 114 pt`) last in both
    Columns (`text -> tags -> progress`) and Swimlanes (`text -> column status -> progress`, with
    `stage_pips`); and `24 pt` (`MAIN_EDGE_FADE`) top padding and scroll margin below the board
    header.
  - **Lens (`6`, B4)**: fisheye workflow with a single seamless rounded `panel_surf` focal card
    container (`board-lens-focus` / `board-lens-focal-backdrop`, `0.5 pt` hairline border,
    `radius::COLUMN`) spanning both header and body in Columns and Swimlanes, `12 pt` header padding
    aligned to rich cards (2-column card grid above `540 pt`), `204 pt` neighbor title lists, `52 pt`
    distant tick rails (whole under Swimlanes, as every folded rail is), and true 2D spatial keyboard navigation (`NavTopology::Spatial2D` +
    `step_2d`).

  Clicking `Tags` opens a 1-column `popup_frame` menu
  layer (`board-tags-menu`, `size::MENU_ROW` rows with the `Highlight::menu` selection, first row
  focused on open, drag-to-reorder by a row's grip with an animated sliding dashed `drop_zone`
  `board-tag-slot`, `Alt+Up`/`Alt+Down` on the focused row, no arrow buttons, and a `key_hint` footer
  `board-tags-foot` naming `Space` toggle and `Alt+Up` `Alt+Down` reorder) anchored below the top bar
  whose tag order locks on first show so card moves never reshuffle swimlanes; toggling tags controls
  visible cards and swimlanes. In A1 Hairline swimlane mode, borderless sticky column headers
  (`board-lane-headers`) sit directly on `p.bg` above a height-capped vertically scrollable stack
  (`board-lanes-scroll`, native `El::scroll_fade`) of cross-board tag swimlanes whose `36 pt` headers
  run a full-width `1 pt` horizontal hairline with a left-sticky collapsible disclosure label
  (`board-lane-label:*` holding a `24 × 24` rotating chevron `IconButton::disclosure`, a unified
  `TagBadge::tag` dot pill `board-lane-title:*` or muted `Untagged`, and tabular count
  `board-lane-count:*`, `sticky_left`) and a right-pinned fixed-width `compact_progress_bar`
  (`board-lane-progress:*`, `114 pt`), splitting every open column into borderless
  cells directly on `p.bg` with no panel slab. An empty cell draws nothing at rest: hovering it
  reveals an outline `Button` `New task` that opens the composer in that cell, and a held card over
  it shows the `drop_zone`. A card in a lane leaves the lane's own tag out of its footer. Clicking
  a swimlane's chevron or label (or pressing `Left`/`Right`/`Enter` on focused `board-lane-fold:*`)
  folds and unfolds that swimlane smoothly with `Travel::Down`; keyboard navigation skips folded
  swimlanes and Board Find automatically unfolds any folded lane holding a match.
- **Progress rails & subtask progress**: Board's header summary (`board-progress`) pairs tabular
  `done of total done` with a `96 × 2 pt` `segmented_progress_rail` (`ProgressRailSize::Md`, `2 pt` gaps,
  one discrete segment per item up to 24 collapsing smoothly to a continuous `2 pt` hairline above
  24; done = `p.ink`, pending = `c.faint`, no accent fill). Dense column WIP rails expand to column
  width via `segmented_progress_rail_full`. Swimlane headers, Strips groups/rows, and Lens/Dense
  subtasks share the fixed-width `compact_progress_bar` (`COMPACT_PROGRESS_W = 114 pt`: `34 pt`
  right-aligned tabular `done/total` + `8 pt` gap + `72 × 2 pt` `segmented_progress_rail(Sm)`) so
  rails align vertically down a column. `subtask_progress` shows up to 5 individual `progress_dot`
  circles and upgrades past 5 to tabular `done of total` + a compact `72 × 2 pt`
  `segmented_progress_rail` (`ProgressRailSize::Sm`) in the Card Mini-Editor footer
  (`card-sheet-subtask-progress`).
- **Quick-move pickers & branch bars**: lightweight `popup_frame` pickers (`Move to column`,
  `Move to heading`, `Move to folder`) reuse `components/menu.rs` with an uppercase caption header,
  `1`..`9` single-key digit shortcuts, and `3 × 12` `branch_bar`s matching Board column headers
  and Map/Board Outline headings.

## Mini-card

Modal mini-cards (Edit sheet, Kanban card preview/edit, Keyboard help, and Map lightbox) compose
through `ui/components/mini_card.rs` (`MiniCard`):

- Three borderless bands inside `dialog_frame`: **header** (hover area), **body** (not a hover area,
  so reading and typing keep chrome invisible), and **footer** (hover area).
- Header and footer share one `hover_group_shared` group; hovering anywhere in either band (or the
  bar itself) reveals a single top-right `mini_bar` on `motion::hover_reveal()`. The bar stays pinned
  visible when discard is armed or a refused save's notice is shown.
- The edit sheet's header holds one more `mini_bar`, at the left with the same `14 pt` inset: the
  formatting buttons (`IconButtonSize::Sm`), always visible. A card's mini window has it under its
  row of properties in Edit mode. Messages go to the toast and notice pills, never into the card.
- All actions in the mini-bar are icon-only `mini_button`s (`24 × 24`, `12 pt` icons, plain action
  tooltips) — never text `Button`s and never a permanently visible standalone close `×`.
- **`×` (Close / Cancel / Discard) is always the rightmost button** (`MiniCard::close` appends it
  last: `[✓ Save] [× Cancel/Discard]`, `[✎ Edit] [× Close]`, `[⚙ Customize] [× Close]`,
  `[←] [→] [↗] [✎] [×]`).
- Settings uses a fixed height (`min(vh - 48, 720)`) so switching sections never resizes the dialog.
- The Kanban card preview's header is a row of live properties, not chrome (`BRD-027`): the column
  as a `Button::pill` (branch bar, name, chevron) opening Move to, the `status_toggle`, `TagBadge`
  chips and a ghost `Tag` button opening the Tag Picker. It wraps under the mini-bar's reserve, and
  its controls are disabled in Edit mode.
- A table being edited (`WR-232`) has its row and column handles and its add buttons centred on the
  table's frame. Each is a one-button `mini_bar_at` with a `mini_button_at` at `0.75`. The cell with
  the caret has a 2 pt accent ring, and the column or row whose menu is open has the selection wash.

## Tooltips

Tooltips (`ui/components/tooltip.rs`, `tooltip_look`) share the floating pill surface with toasts,
notices, the zen pill, and floating mini-bars:

- **Surface**: opaque `p.bg`, so nothing under a bar or tooltip reads through it, `1 pt` `p.line`
  border, `Elevation::Toolbar` shadow.
- **Shape and padding**: `radius::CONTROL` (`6 pt`), `space::PX_8 × space::PX_4` (`8 × 4`) padding,
  max width `TIP_WRAP` (`360 pt`).
- **Typography**: `styles::tooltip()` (`11 pt` panel family) in `p.ink`.
- **Content**: plain action name or full truncated label text, with no keycaps. Keyboard shortcuts
  are shown in menus, Keyboard Help, Settings → Shortcuts, and the Command Palette.

## Keycaps

All keyboard shortcuts shown in UI chrome render through the single canonical `Keycap` component in
`ui/components/kbd.rs` (`Keycap`, `KeycapVariant`, `KeycapGroup`, `kbd`, `key_hint`, `kbd_spacer`,
`kbd_measure_w`), defaulting to borderless, backgroundless **ghost** keycaps with `0 pt` gap
between keys in a chord across every screen (Palette, Tag Picker, Keyboard Help, Settings →
Shortcuts, context menus, sidebar search/results, edit/preview sheets, lightbox, layout picker,
autocomplete popup, formatting toolbar, and undo toasts):

- **Ghost default (`KeycapVariant::Ghost`, `KBD_GHOST_SIDE = 12 pt`, `KBD_SIDE = 20 pt`, `KBD_GHOST_GAP = 0 pt`)**:
  no border and no background; multi-key chords (`⌃⇧K`, `↑↓`) pack adjacent keycaps with `0 pt`
  layout gap (`2 pt` optical ink margin per side inside `12 × 20 pt` -> `4 pt` optical spacing
  between glyphs). Multi-character keys (`F2`, `Right-click`) share `20 pt` height with `2 pt`
  horizontal padding. Inline chord separators (`/`, `–`, `or`, `,`) use `KeycapGroup` with `4 pt`
  (`KBD_SEP_PX`) horizontal padding, and `key_hint` separates the keycap from its caption by `6 pt`
  (`KBD_HINT_GAP`).
- **Optional framed surface (`KeycapVariant::Surface`)**: opt-in `20 × 20 pt` rounded squares
  (`radius::INNER` `4 pt`, `panel.raised` fill, `0.5 pt` `panel.hairline` border, `4 pt` split gap;
  solid `p.button` fill + `p.on_acc` ink when `.active(true)`).
- **Typography & exact optical ink centering**: characters render in `Inter Variable` Regular
  (`10 pt`, `styles::keys`, `INTER_FEATURES`), whose metrics satisfy `ascent - capHeight == descent`
  (`0.2412 em` each) and `capHeight = 0.7275 em` (`7.28 pt` ink, `~0.92 pt` stem stroke matching
  the `0.96 pt` stroke of the geometric symbols). Every symbolic key (`⌃ ⌘ ⌥ ⇧ ⏎ ⇥ ⎋ ␣ ⌫ ⌦ ↑ ↓ ← → ↖ ↘ ⇞ ⇟`) renders
  as a uniform-stroke centered geometric SVG (`200/256` ink span) at `10.24 pt` (`8.00 pt` exact
  ink span, `2.00 pt` horizontal ink clearance per side in ghost mode).
- **Automatic normalization & casing**: `components/kbd.rs` (`normalize_label`) and
  `keymap::label_of` enforce two display rules everywhere:
  - Every modifier and special key (`Tab`, `Space`, `Enter`, `Esc`, `Ctrl+K`, arrows, etc.) renders
    as its centered geometric SVG icon — never raw English words.
  - **All letter keycaps display as capitals, and any shifted shortcut displays the `⇧` icon
    explicitly** (never lowercase `b` or implicit uppercase `B` alone: plain `b` → `B`, shifted `B`
    → `⇧ B`, `g g` → `G G`, `M` → `⇧ M`, `Ctrl+B` → `⌃ B`, `Ctrl+Shift+B` → `⌃ ⇧ B`). Multi-word
    mouse actions such as `Right-click` keep sentence case.
- **Ink**: `panel.dim` (`>= 4.5:1`) at rest; contrast-lifted `p.acc` (`>= 4.5:1`) for active ghost
  keycaps (e.g. selected layout tile in `Layer::Layouts`).
- **Phosphor icons and spacing**: every modifier and special key inside `<kbd>` renders as its
  Phosphor Regular SVG icon (`ui/icons.rs`, `keycap_icon`) sized to match the `10 pt` badge font
  cap-height (`11 pt`), dropping `+` and keeping letters/digits/function keys in `styles::keys`:
  - Modifiers (in order `⌃ ⌥ ⇧`): `⌃` Ctrl (`control`, optically centered; `⌘` `command` on macOS),
    `⌥` Alt (`option`), `⇧` Shift (`arrow-fat-up`).
  - Special keys: `⏎` Enter (`arrow-elbow-down-left`), `⇥` Tab (`arrow-line-right`), `⎋` Esc,
    `␣` Space, `⌫` Backspace (`backspace`), `⌦` Delete (mirrored `backspace`), `↑ ↓ ← →` Arrows
    (`arrow-up/down/left/right`), `↖ ↘` Home / End (`arrow-up-left` / `arrow-down-right`), `⇞ ⇟`
    Page Up / Page Down (`caret-double-up` / `caret-double-down`).
  - Examples: `⌃ K`, `⌃ ⇧ K`, `⌥ ↑`, `⌃ ⏎`, `⇧ F10`, `⌃ +`, `⇥`, `␣`, `⏎`, `⎋`, `⌦`.
- **Search**: Keyboard Help and Settings → Shortcuts search match both the displayed symbol chord
  and canonical English key names (`ctrl`, `shift`, `enter`, `esc`, `delete`, `space`, `page`).

## Unified Selection (Chrome & Spatial)

Every selectable bar button, list row, menu item, modal row, text input, choice card, Map node,
Kanban Board card/column, and Attachments tile in Tarn routes through one customizable selection
codepath in `desktop/src/ui/components/highlight.rs` (`Selectable`, `Highlight`,
enforced by `ui_guardrails` in `desktop/tests/lint.py`). `desktop/tests/focus_tour.py` tabs through
every screen and measures the ring at each stop:

- **Fey / Linear-inspired accent visual language (completely independent of hover)**:
  - **Focus ring, where the keyboard is**: a solid `2 pt` (`border::FOCUS`) accent stroke, flush inside element bounds so it never clips in a tight toolbar or scrollport. `SelectionStyle::accent_for` keeps it `>= 3.1:1` (WCAG 2.4.13) against the page and against a current row's own fill, in every theme.
  - **Resting selection, what an action applies to**: `SelectionStyle::resting`, `1.5 pt` (`border::ACTIVE`) in a softer accent that still holds `3.1:1`. It marks the other cards of a multi-selection, and the selected card, node or tile while the keyboard is in a toolbar, the sidebar or a dialog. So only one full-strength ring shows at a time.
  - **One outline per element**: the card at the cursor of a multi-selection has only the sliding outline. A tag or other passive child of a focused element draws no ring (`no_focus_ring`).
  - **Distance from the edge**: flush (over the control's own border) where that border is neutral: buttons, inputs, rows, tags, cards on the board. `2 pt` off (`selection_outset`) where the edge is already accent, because a flush ring would vanish into it: solid fills, switches, and `choice_card` / `choice_pill`, whose selected border is accent. Accent swatches use `6 pt`, clear of the chosen swatch's halo.
  - **Rounded parents**: the end segments of a pill or a rounded box carry its corners themselves (`corners`), never a `clip_rounded` that would cut their ring.
  - **Covered controls**: where another element is drawn over the focused one (the sliding thumb of `segmented`), that element draws the ring (`Selectable::selection_for`).
  - **Scroll margins**: `scroll_margin` is at least the edge fade's height, so a focused element never lands under a fade.
  - **Links in the preview**: the same `2 pt` ring round the words of the focused link, line by line.
  - **No fill**: the border alone marks the selection; nothing inside the selected frame is tinted. Board and Map multi-selection overlays (`selection_overlay`) are border-only too.
  - **Optional outer accent edge glow (Outline blur)**: subtle Fey-style outer accent glow (`blur = 10 pt`, `22%` dark / `12%` light) on controlled list selections (`Ctrl+K` Command Palette, Tag Picker, Keyboard Help, Autocomplete) and spatial overlays (Map, Board, Attachments). Off by default (`Settings::outline_blur = false`) for crisp outlines; toggled in Settings → Appearance.
  - **Outset ring for solid-filled controls (`Selectable::selection_outset`)**: `Primary` buttons, `ArmedDestructive` buttons, and `Switch` tracks draw the same `2 pt` accent ring `2 pt` outside their fill with no wash, keeping razor-sharp contrast against accent or error fills.
  - **Text inputs (`Selectable::selection_input`)**: single-line and compound input bars (`SearchField`, `input_frame`, `find-bar`) draw the same `2 pt` flush accent border on `:focus-within` with no wash.
  - **Pointer hover stays strictly independent**: components apply their own subtle neutral `.hover(...)` fill (`Zone::hover(p)` / `c.hover` / `p.hover`); hovering another item never hijacks keyboard selection.
- **Spatial views (`Highlight::spatial`)**: Map, Kanban Board, and Attachments Gallery render
  the exact same crisp Fey/Linear accent selection (zero content zoom popping, zero white glass
  sheen, zero black `SelectionGlass` drop shadow).
- **Uniform bar icon buttons**: topbar actions, sidebar header `+` (`new-note`), and sidebar footer
  buttons (`foot-settings`, `new-canvas`) all use `IconButton` with `IconButtonSize::Sm`
  (`24 × 24`, `14 pt` icon, `radius::CONTROL`); `foot-settings` sits in the bottom-left corner,
  mirroring `help` in the bottom-right corner. Trash lives as a special folder always displayed
  last in the sidebar tree (`dir:.trash`) rather than a footer bar button.
- **Shared sizing, spacing, and typography**:
  - **Row geometry**: `radius::CONTROL` (`6 pt`) corner radius and `space::GAP_CONTROL` (`8 pt`)
    inner icon-to-label gap across every list and menu.
  - **Standard rows** (Context menus, Settings navigation tabs, Keyboard Help rows, Settings →
    Shortcuts rows): `12 pt` (`styles::scale::CONTROL`: `nav(12.0)` in menus, `styles::control()`
    in Settings and Keyboard Help), `space::PX_8` (`8 pt`) horizontal row
    padding, `size::MENU_ROW` (`30 pt`) height for context menus and Settings navigation tabs
    (`24 pt` min + `2 pt` vertical pad for dense multi-column Keyboard Help rows).
  - **Launcher rows** (Command Palette / Quick Switcher): `size::PALETTE_ROW` (`36 pt`) height,
    `space::PX_12` (`12 pt`) horizontal padding, `14 pt` (`styles::scale::ROW_TITLE`) primary text,
    `11 pt` secondary path, compact `<kbd>` badge for command shortcuts.
- **Context menu frame (`ui/menu.rs`)**: `popup_frame` (`Elevation::Popup`), `radius::DIALOG`
  (`12 pt`), `space::PAD_CARD_COMPACT` (`8 pt`) outer padding at all 4 corners so `6 pt` rounded
  rows cleanly clear the `12 pt` outer corner, `space::GAP_MICRO` (`1 pt`) row gap, clamped
  `space::PX_8` (`8 pt`) inside window edges. Width grows from its minimum (`196–228 pt`) to the
  measured width of its longest row (icon + label + keycap badge).
  - **Leading icon**: `14 pt` Phosphor Bold (`ui/icons.rs`), `Zone::Chrome.icon_rest(p)` at rest
    (`styles::error_ink(p)` for destructive items). Sidebar folders and special folders
    (`Canvases`, `Attachments`, `Journal`) are the sole exception, using Phosphor Fill icons with
    contrast-checked semantic theme hues (`folder_theme_ink`).
  - **Shortcuts**: right-aligned compact `<kbd>` badges (`components::kbd(p, k, true)`) with at
    least `space::GAP_SECTION` (`16 pt`) clearance from the label.
  - **Grouping**: related actions are grouped by `1 pt` `p.line` horizontal dividers (`4 pt`
    vertical padding, `6 pt` horizontal inset, `9 pt` total height): create, view/edit, convert,
    lock, clipboard, move, and destructive actions at the bottom. Leading, trailing, and duplicate
    dividers are suppressed automatically.
  - **States and keys**: disabled rows render at `state::DISABLED_CONTENT` (`38%` opacity) and skip
    focus; pointer hover and keyboard focus share one `p.hover` highlight via `focus_highlight`.
    `↑`/`↓` wrap across enabled items (skipping dividers), typing a letter jumps to that item, `⏎`
    or `␣` activates, and `⎋` closes and returns focus.

## Interaction

- Layers. Menus, drawers and the layout picker are light: Esc or a click outside closes them
  and focus goes back where it was. The palette, Settings, lock, trash, help, edit sheet and
  lightbox are heavy: they sit on the scrim and keep Tab inside.
- Focus & composite Tab-through. Every dialog names its initial focus target. Large composite
  regions and tabbable mini-bars (`mini_bar`, `zen-actions`, `map-zoom-hud`, `MiniCard` top-right
  action bars) are single Tab stops with arrow navigation inside: Sidebar header (`toggle-left` →
  `vault-switcher` → `new-note`), Vault tree (Open tabs list in Note mode), Search input (arrows navigate
  results), Sidebar footer toolbar, Topbar breadcrumb (`crumb`, including `tabs-menu-btn` for the open tabs dropdown), Topbar right-side controls
  (`right-zone` / `zen-actions`), Preview sections (`preview-sec:*`, arrows scroll), Kanban header
  (`board-title-fold`), Kanban columns and rails (`board-columns`), and Outline `Contents` / `Linked from` lists. Map and Source preserve their
  special `Tab`/`Enter` behaviors; `F6` moves between panes.
- Esc closes the nearest thing: a notice, then find, then an inline field, then the layer. In
  the palette and help search, Esc clears a non-empty query before closing the layer.
- Keys use the symbolic Phosphor-icon keycap format (`⌃ ⇧ K`, `⌥ ↑`, `⎋`; see `## Keycaps`) inside
  menus, Help, Settings, and Palette. Tooltips show plain action names with no keycaps.
- Destructive actions take two steps: the button arms (`ArmedDestructive`) and lapses after 2 s.
- Words: "note", never "document". Sentence case.
