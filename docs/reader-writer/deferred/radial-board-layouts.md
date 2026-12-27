# Deferred Spec: Radial Board Layouts (`Dither` & `Amoeba`)

**Status:** Potentially implement (deferred — removed from active codebase while non-standard board layouts are redesigned from first principles).

## Purpose

Two concentric radial Kanban board layouts (`kanban-layout: dither` and `kanban-layout: amoeba`) that render the same Markdown board file (`kanban-plugin: board`) in polar coordinates:

- **Rings** = board columns (headings, outermost = first column, innermost = final column surrounding a core).
- **Angular sectors** = primary `#tag` swimlanes (plus `Untagged` fallback).
- **Cards** = compact chips placed inside `(ring, sector)` cells, supporting full Kanban selection, task toggling, drag-and-throw across rings/sectors, Card Mini-Window editing, and keyboard navigation.

## 1. Visual Variants

### `Dither` (`kanban-layout: dither`)
- **Aesthetic**: 1-bit retro halftone concentric target with crisp `0 pt` corner radius chips, `2 pt` ink border, and offset hard drop shadow (`3 pt` resting / `5 pt` hovered).
- **Backdrop**: Pre-baked `Pixels` texture (`ImageFilter::Nearest`) with 4 progressive Bayer-like dither densities (`0` sparsest on outer ring -> `3` densest on inner ring, solid core) separated by radial dashed spokes (`2 pt` dash / `8 pt` period) and an animated radar scan sweep line.
- **Rings (900 × 900 reference frame, center `(450, 450)`)**:
  - 4 columns: `[400, 285, 200, 125, 55]`.
  - General `N` columns: `r_core + (r_outer - r_core) * ((N - i) / N)^1.28` (`r_outer = 400`, `r_core = 55`).
- **Sectors**: Uniform angular wedges starting at `-90°` (`-90° + 360° * i / S`).

### `Amoeba` (`kanban-layout: amoeba`)
- **Aesthetic**: Organic contour map with dotted ring boundaries (`160`-segment closed polygons), softly breathing/rotating accent core, and pill-shaped (`16 pt` radius) dashed-border chips (`1.5 pt` stroke, `1.5/3.0` dash when resting).
- **Wobble deformation**:
  ```text
  wobble(a) = 1.0
            + 0.09 * sin(3a + 0.6)
            + 0.05 * sin(5a - 1.2)
            + 0.03 * sin(2a + 2.0)
  ```
- **Rings (900 × 900 reference frame, center `(450, 455)`)**:
  - 4 columns: `[335, 245, 170, 102, 42]`.
  - General `N` columns: `r_core + (r_outer - r_core) * ((N - i) / N)^1.28` (`r_outer = 335`, `r_core = 42`).
- **Sectors**: Asymmetric weighted angular spans starting at `-100°` (default 5-sector weights `[80, 95, 55, 85, 45]`).

### Typography
- Optional display/mono pairing (`Space Grotesk` for display headings / chip titles, `IBM Plex Mono` for ring indices, counts, and metadata).

## 2. Geometry & Hit-Testing

- **Reference-to-viewport transform**:
  - `default_transform(view_w, view_h, safe_left, safe_right)` fits `outer_r * (1.12 for Amoeba else 1.0) + 44` inside the safe viewport while enforcing a minimum readable ring band (`>= 46 pt`) and minimum inner-sector arc (`>= 104 pt`), clamped to `scale <= 1.30`.
- **Inverse lookup (`cell_at(x, y)`)**:
  - Computes polar angle `a = atan2(y - cy, x - cx)` and de-wobbled radius `r = hypot(x - cx, y - cy) / wobble(a)` to map any point to `(ring, sector)`.
- **Velocity-projected throw (`throw_target`)**:
  - Tracks exponentially smoothed pointer velocity (`0.6 * prev + 0.4 * delta / dt_ms`). On drop with `idle_ms <= 80 ms`, projects target forward by `v * 170 ms` (clamped to `260` ref units) before calling `cell_at`.
  - Dropping into a different `(ring, sector)` moves the task to the target column heading AND updates its primary `#tag` in one atomic undo step.

## 3. Interaction Model

- **Camera**: 2D pan (middle-drag / trackpad scroll) + zoom (`Ctrl/Cmd + = / - / 0`, pinch-to-zoom, corner zoom HUD) on a `±4096 pt` world plane, persisted per note in `RadialCamera { pan, zoom }`.
- **Selection & Navigation**: `NavTopology::Radial2D` using 2D spatial stepping (`board::step_2d`) across rendered chip rects; `Alt+Arrows` moves a card between rings/sectors.
- **Quick Create**: Double-clicking an empty point inside any `(ring, sector)` opens the inline task composer pre-bound to that column and `#tag`; corner `+ New task` button (`board-radial-add`) also opens the composer.
- **Corner Chrome**:
  - Top-left: collapsible board title & summary header (`board-radial-header`).
  - Top-right: `Columns` quick-return pill.
  - Bottom-left: expandable legend / card list HUD (`board-radial-legend-toggle`, dismissed on `Esc`) and `+ New task`.
  - Bottom-right: zoom HUD (`-`, `%` reset, `+`).
- **Canvas Embedding**: When a radial board note is embedded in a Canvas card, preserve per-card `RadialCamera` zoom/pan and disable column-folding chrome.

## 4. Known Design Pitfalls to Solve Before Re-Implementing

1. **Horizontal-spoke card collision (`9 o'clock` / `3 o'clock` sectors)**:
   - Placing every single-card cell at the sector's midpoint angle `(e0 + e1) / 2` aligns cards across adjacent rings along a horizontal line at `0°` and `180°`. Because horizontal chip width (`~100–180 pt`) exceeds ring band thickness (`~75–90 pt`), adjacent-ring cards overlap severely.
   - **Required mitigation**: Either run a deterministic tangential pairwise overlap resolver (minimum-penetration separation with `>= 6 pt` clearance) on measured chip rects before mounting, or compute angular stagger per ring proportional to `|cos(angle)| * chip_w / ring_thickness`.
2. **Column / ring count scaling**:
   - Boards with `>= 5` columns and verbose titles quickly crowd inner rings; inner-ring chip width must adapt to both tangential arc and radial thickness or switch to radial cluster badges at low zoom.
3. **Overlay & label clearance**:
   - Ring headers (`02 NEXT UP ...`) and sector badges can collide with outer-ring chips unless excluded from the card solver or placed in dedicated ring/margin tracks.
