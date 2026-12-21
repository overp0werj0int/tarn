#!/bin/sh
# Installs Tarn for the current user from this folder: the binary, its icon and its
# launcher entry. Run it from the folder you unpacked.
set -e
cd "$(dirname "$0")"
install -Dm755 tarn "$HOME/.local/bin/tarn"
install -Dm644 icons/tarn.svg "$HOME/.local/share/icons/hicolor/scalable/apps/tarn.svg"
install -Dm644 icons/tarn-16.svg "$HOME/.local/share/icons/hicolor/16x16/apps/tarn.svg"
install -Dm644 tarn.desktop "$HOME/.local/share/applications/tarn.desktop"
command -v update-desktop-database >/dev/null && update-desktop-database "$HOME/.local/share/applications" || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t "$HOME/.local/share/icons/hicolor" || true
echo "Installed. Run tarn, or open Tarn from the app launcher."
echo "If tarn is not found, add ~/.local/bin to your PATH."
