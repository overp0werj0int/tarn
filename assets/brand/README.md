# Tarn brand (`W3` Clear Alpine Tarn)

Approved Tarn brand identity: an origami folded paper skiff partly submerged in a clear origami alpine tarn. The sail's fold is a mountain peak, the coral hull sits at the waterline, and the submerged lower keel continues along its `45°` bow and stern bevels underwater in refracted deep teal.

- **Mark (`100 × 100` box):** Sail `(33, 47)–(50, 18)–(67, 47)` split along `x = 50` (`#F4A261` / `#E07A3F`). Above-water hull `(11, 47)–(89, 47)–(76.5, 61.5)–(23.5, 61.5)` split along `x = 50` (`#E8553D` / `#C63F2E`). Origami lake wings `(6, 67)–(23.5, 61.5)–(50, 74.5)–(76.5, 61.5)–(94, 67)–(76, 83.5)–(50, 86.5)–(24, 83.5)` in `#2AA3A3`, `#1F8A8C`, and `#176B74`, framing the submerged refracted keel `(23.5, 61.5)–(76.5, 61.5)–(65.5, 74.5)–(34.5, 74.5)` in `#176B74` and `#11535B`.
- **On dark (`mark-on-ink.svg`):** Sail `#FFB877` / `#F08C4E`, hull `#F56A50` / `#D84F3B`, lake facets `#43BEBE`, `#2BA3A3`, `#1C7F86`, `#145F66`, wordmark `#E9E3D8`.
- **Wordmark:** Lowercase `tarn` in `iA Writer Quattro S Bold`, tracking `-0.020 em` (`-2%`), x-height `50` units (`0.50 ×` mark box).
- **Lockup (`lockup-light.svg`, `lockup-dark.svg`):** Mark and outlined wordmark in a row with a `24`-unit gap from the mark's ink bounds. Below `20 px` tall, drop the wordmark and use `mark-small.svg` (`16 × 16` pixel-aligned cut).
- **App icon:** `icon-paper.svg` (`#FFFFFF` tile, `#E4DDD0` `1`-unit edge, `rx = 22.5`) for light docks; `icon-ink.svg` (`#1F1D1A` tile, `#3A352E` edge) for dark docks. At `32 px` and below use `icon-paper-16.svg` and `icon-ink-16.svg`.
- **Monochrome & accent:** `mark-one-colour.svg` (`#2A2723` with engraved separation seams) for print and stencils; `mark-on-accent.svg` (layered white opacity) on solid accent fills.

## Drop-in `chrome.rs` constants

```rust
svg!(MARK, 100.0, r##"<path fill="#F4A261" d="M33 47 L50 18 L50 47Z"/><path fill="#E07A3F" d="M50 18 L67 47 L50 47Z"/><path fill="#E8553D" d="M11 47 L50 47 L50 61.5 L23.5 61.5Z"/><path fill="#C63F2E" d="M50 47 L89 47 L76.5 61.5 L50 61.5Z"/><path fill="#2AA3A3" d="M6 67 L23.5 61.5 L34.5 74.5 L24 83.5Z"/><path fill="#1F8A8C" d="M24 83.5 L34.5 74.5 L50 74.5 L50 86.5Z"/><path fill="#1F8A8C" d="M76.5 61.5 L94 67 L76 83.5 L65.5 74.5Z"/><path fill="#176B74" d="M50 74.5 L65.5 74.5 L76 83.5 L50 86.5Z"/><path fill="#1F8A8C" d="M6 67 L23.5 61.5 L17 75Z"/><path fill="#176B74" d="M76.5 61.5 L94 67 L83 75Z"/><path fill="#176B74" d="M23.5 61.5 L50 61.5 L50 74.5 L34.5 74.5Z"/><path fill="#11535B" d="M50 61.5 L76.5 61.5 L65.5 74.5 L50 74.5Z"/>"##);
svg!(MARK_ON_INK, 100.0, r##"<path fill="#FFB877" d="M33 47 L50 18 L50 47Z"/><path fill="#F08C4E" d="M50 18 L67 47 L50 47Z"/><path fill="#F56A50" d="M11 47 L50 47 L50 61.5 L23.5 61.5Z"/><path fill="#D84F3B" d="M50 47 L89 47 L76.5 61.5 L50 61.5Z"/><path fill="#43BEBE" d="M6 67 L23.5 61.5 L34.5 74.5 L24 83.5Z"/><path fill="#2BA3A3" d="M24 83.5 L34.5 74.5 L50 74.5 L50 86.5Z"/><path fill="#2BA3A3" d="M76.5 61.5 L94 67 L76 83.5 L65.5 74.5Z"/><path fill="#1C7F86" d="M50 74.5 L65.5 74.5 L76 83.5 L50 86.5Z"/><path fill="#2BA3A3" d="M6 67 L23.5 61.5 L17 75Z"/><path fill="#1C7F86" d="M76.5 61.5 L94 67 L83 75Z"/><path fill="#1C7F86" d="M23.5 61.5 L50 61.5 L50 74.5 L34.5 74.5Z"/><path fill="#145F66" d="M50 61.5 L76.5 61.5 L65.5 74.5 L50 74.5Z"/>"##);
```
