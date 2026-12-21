#!/bin/sh
# Installs Tarn for the current user: the binary, its icon and its launcher entry.
set -e
cd "$(dirname "$0")"
cargo build --release
install -Dm755 target/release/tarn "$HOME/.local/bin/tarn"
install -Dm644 packaging/tarn.svg "$HOME/.local/share/icons/hicolor/scalable/apps/tarn.svg"
# Below 24 px the icon drops its back sheet, so small sizes get their own drawing.
install -Dm644 packaging/tarn-16.svg "$HOME/.local/share/icons/hicolor/16x16/apps/tarn.svg"
for size in 32 48 64 128 256 512; do
  magick -background none -density 600 packaging/tarn.svg -resize ${size}x${size} "$HOME/.local/share/icons/hicolor/${size}x${size}/apps/tarn.png" 2>/dev/null \
    || install -Dm644 packaging/tarn.svg "$HOME/.local/share/icons/hicolor/${size}x${size}/apps/tarn.svg"
done
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t "$HOME/.local/share/icons/hicolor" || true
install -Dm644 packaging/tarn.desktop "$HOME/.local/share/applications/tarn.desktop"
command -v update-desktop-database >/dev/null && update-desktop-database "$HOME/.local/share/applications" || true
command -v xdg-mime >/dev/null && xdg-mime default tarn.desktop x-scheme-handler/tarn || true
echo "Installed. Run tarn, or open Tarn from the app launcher."
