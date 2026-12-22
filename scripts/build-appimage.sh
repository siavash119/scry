#!/usr/bin/env bash
set -euo pipefail

# Builds a portable Linux AppImage from a compiled `scry` binary using appimagetool.
# Usage: ./scripts/build-appimage.sh <binary_path> <output_appimage_path> [arch] [dark|light]
# Example: ./scripts/build-appimage.sh target/release/scry dist/scry-iced-linux-x86_64.AppImage x86_64 dark

if [[ $# -lt 2 || $# -gt 4 ]]; then
    echo "Usage: $0 <binary_path> <output_appimage_path> [arch] [dark|light]" >&2
    exit 1
fi

BIN_PATH="$1"
OUT_PATH="$2"
ARCH_NAME="${3:-$(uname -m)}"
VARIANT="${4:-dark}"

if [[ ! -f "${BIN_PATH}" ]]; then
    echo "error: binary not found: ${BIN_PATH}" >&2
    exit 1
fi

if [[ "${VARIANT}" != "dark" && "${VARIANT}" != "light" ]]; then
    echo "error: icon variant must be 'dark' or 'light' (got '${VARIANT}')" >&2
    exit 1
fi

case "${ARCH_NAME}" in
    x86_64|aarch64) ;;
    arm64) ARCH_NAME="aarch64" ;;
    amd64) ARCH_NAME="x86_64" ;;
    *)
        echo "error: unsupported AppImage arch '${ARCH_NAME}' (expected x86_64 or aarch64)" >&2
        exit 1
        ;;
esac

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "${WORK_DIR}"' EXIT

APPDIR="${WORK_DIR}/scry.AppDir"
mkdir -p \
    "${APPDIR}/usr/bin" \
    "${APPDIR}/usr/share/applications" \
    "${APPDIR}/usr/share/metainfo" \
    "${APPDIR}/usr/share/icons/hicolor/scalable/apps" \
    "${APPDIR}/usr/share/icons/hicolor/symbolic/apps"

install -m 0755 "${BIN_PATH}" "${APPDIR}/usr/bin/scry"
install -m 0644 "${REPO_ROOT}/packaging/linux/scry.desktop" "${APPDIR}/usr/share/applications/io.github.siavash119.scry.desktop"
install -m 0644 "${REPO_ROOT}/packaging/linux/scry.desktop" "${APPDIR}/io.github.siavash119.scry.desktop"
install -m 0644 "${REPO_ROOT}/packaging/linux/io.github.siavash119.scry.appdata.xml" "${APPDIR}/usr/share/metainfo/io.github.siavash119.scry.appdata.xml"

for size in 16 24 32 48 64 128 256 512; do
    mkdir -p "${APPDIR}/usr/share/icons/hicolor/${size}x${size}/apps"
    install -m 0644 "${REPO_ROOT}/assets/icons/${VARIANT}/scry-${size}.png" \
        "${APPDIR}/usr/share/icons/hicolor/${size}x${size}/apps/scry.png"
done

install -m 0644 "${REPO_ROOT}/assets/icons/scry-${VARIANT}.svg" \
    "${APPDIR}/usr/share/icons/hicolor/scalable/apps/scry.svg"
install -m 0644 "${REPO_ROOT}/assets/icons/scry-symbolic.svg" \
    "${APPDIR}/usr/share/icons/hicolor/symbolic/apps/scry-symbolic.svg"
install -m 0644 "${REPO_ROOT}/assets/icons/${VARIANT}/scry-256.png" "${APPDIR}/scry.png"
install -m 0644 "${REPO_ROOT}/assets/icons/${VARIANT}/scry-256.png" "${APPDIR}/.DirIcon"

cat > "${APPDIR}/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "${HERE}/usr/bin/scry" "$@"
EOF
chmod 0755 "${APPDIR}/AppRun"

APPIMAGETOOL="${APPIMAGETOOL:-}"
if [[ -z "${APPIMAGETOOL}" ]]; then
    if command -v appimagetool >/dev/null 2>&1; then
        APPIMAGETOOL="$(command -v appimagetool)"
    else
        APPIMAGETOOL="${WORK_DIR}/appimagetool-${ARCH_NAME}.AppImage"
        URL="https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-${ARCH_NAME}.AppImage"
        echo "Downloading ${URL}..."
        curl -fsSL -o "${APPIMAGETOOL}" "${URL}"
        chmod 0755 "${APPIMAGETOOL}"
    fi
fi

mkdir -p "$(dirname "${OUT_PATH}")"
if [[ "${APPIMAGETOOL}" == *.AppImage ]]; then
    ARCH="${ARCH_NAME}" "${APPIMAGETOOL}" --appimage-extract-and-run "${APPDIR}" "${OUT_PATH}"
else
    ARCH="${ARCH_NAME}" "${APPIMAGETOOL}" "${APPDIR}" "${OUT_PATH}"
fi
chmod 0755 "${OUT_PATH}"
ls -lh "${OUT_PATH}"
