#!/usr/bin/env bash
set -euo pipefail

# Installs scry hicolor PNG icons, scalable/symbolic SVGs, and desktop entry
# into the user's XDG data directory (~/.local/share by default).
# Usage: ./scripts/install-icons.sh [--dark | --light]

VARIANT="dark"
if [[ $# -gt 1 ]]; then
    echo "Usage: $0 [--dark | --light]" >&2
    exit 1
elif [[ "${1:-}" == "--light" ]]; then
    VARIANT="light"
elif [[ "${1:-}" == "--dark" || -z "${1:-}" ]]; then
    VARIANT="dark"
else
    echo "Usage: $0 [--dark | --light]" >&2
    exit 1
fi

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
ICON_BASE="${DATA_HOME}/icons/hicolor"
APP_DIR="${DATA_HOME}/applications"

for size in 16 24 32 48 64 128 256 512; do
    mkdir -p "${ICON_BASE}/${size}x${size}/apps"
    install -m 0644 "${REPO_ROOT}/assets/icons/${VARIANT}/scry-${size}.png" \
        "${ICON_BASE}/${size}x${size}/apps/scry.png"
done

mkdir -p "${ICON_BASE}/scalable/apps" "${ICON_BASE}/symbolic/apps" "${APP_DIR}" "${DATA_HOME}/metainfo"
install -m 0644 "${REPO_ROOT}/assets/icons/scry-${VARIANT}.svg" \
    "${ICON_BASE}/scalable/apps/scry.svg"
install -m 0644 "${REPO_ROOT}/assets/icons/scry-symbolic.svg" \
    "${ICON_BASE}/symbolic/apps/scry-symbolic.svg"
install -m 0644 "${REPO_ROOT}/packaging/linux/scry.desktop" \
    "${APP_DIR}/scry.desktop"
if [[ -f "${REPO_ROOT}/packaging/linux/io.github.siavash119.scry.appdata.xml" ]]; then
    install -m 0644 "${REPO_ROOT}/packaging/linux/io.github.siavash119.scry.appdata.xml" \
        "${DATA_HOME}/metainfo/io.github.siavash119.scry.appdata.xml"
fi

if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "${ICON_BASE}" >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "${APP_DIR}" >/dev/null 2>&1 || true
fi

echo "Installed scry (${VARIANT}) icons and desktop entry to ${DATA_HOME}."
