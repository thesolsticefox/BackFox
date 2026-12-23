#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PREFIX="${HOME}/.local"

mkdir -p \
  "${PREFIX}/bin" \
  "${PREFIX}/share/applications" \
  "${PREFIX}/share/icons/hicolor/scalable/apps" \
  "${PREFIX}/share/icons/hicolor/512x512/apps"

install -m 755 "${SCRIPT_DIR}/bin/backfox" "${PREFIX}/bin/backfox"
install -m 644 "${SCRIPT_DIR}/share/applications/backfox.desktop" "${PREFIX}/share/applications/backfox.desktop"
install -m 644 "${SCRIPT_DIR}/share/icons/hicolor/scalable/apps/backfox.svg" "${PREFIX}/share/icons/hicolor/scalable/apps/backfox.svg"
install -m 644 "${SCRIPT_DIR}/share/icons/hicolor/512x512/apps/backfox.png" "${PREFIX}/share/icons/hicolor/512x512/apps/backfox.png"

command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "${PREFIX}/share/applications" || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -f -t "${PREFIX}/share/icons/hicolor" || true

echo "Installed BackFox to ${PREFIX}/bin/backfox"
echo "Ensure ${PREFIX}/bin is on your PATH, or launch BackFox from your application menu."
