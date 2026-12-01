#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

usage() {
    cat <<'EOF'
Usage: scripts/build.sh [scry|scry-chan|scry-x|all|--help|-h] [iced|egui|all]

Build and package Linux and Windows release archives into ./release/:

Targets:
  scry        Build and package `scry` (`chan,x`, without `notes`; default)
                -> release/scry-<frontend>-linux.7z, release/scry-<frontend>-win.7z
  scry-chan   Build and package `scry-chan`
                -> release/scry-chan-<frontend>-linux.7z, release/scry-chan-<frontend>-win.7z
  scry-x      Build and package `scry-x`
                -> release/scry-x-<frontend>-linux.7z, release/scry-x-<frontend>-win.7z
  all         Build and package `scry`, `scry-chan`, and `scry-x`
  -h, --help  Print this help message and exit

Frontends:
  iced        Build with the Iced frontend (default)
  egui        Build with the egui (`wgpu`) frontend
  all         Build both `iced` and `egui` frontends
EOF
}

build_and_package() {
    local pkg="$1"
    local frontend="$2"
    local features="$frontend"
    if [[ "$pkg" == "scry" ]]; then
        features="${frontend},chan,x"
    fi

    local linux_filename="$REPO_ROOT/release/${pkg}-${frontend}-linux.7z"
    local windows_filename="$REPO_ROOT/release/${pkg}-${frontend}-win.7z"

    mkdir -p "$REPO_ROOT/release"

    cargo build --release -p "$pkg" --no-default-features --features "${features}"
    cargo xwin build --target x86_64-pc-windows-msvc --release -p "$pkg" --no-default-features --features "${features}"

    rm -f "${linux_filename}"
    (cd "$REPO_ROOT/target/release" && 7z a "${linux_filename}" "${pkg}")

    rm -f "${windows_filename}"
    (cd "$REPO_ROOT/target/x86_64-pc-windows-msvc/release" && 7z a "${windows_filename}" "${pkg}.exe")
}

build_for_frontends() {
    local pkg="$1"
    local frontend="$2"
    case "$frontend" in
        iced|egui)
            build_and_package "$pkg" "$frontend"
            ;;
        all)
            build_and_package "$pkg" "iced"
            build_and_package "$pkg" "egui"
            ;;
    esac
}

for arg in "$@"; do
    if [[ "$arg" == "-h" || "$arg" == "--help" ]]; then
        usage
        exit 0
    fi
done

if [[ $# -gt 2 ]]; then
    echo "Error: expected at most two arguments (target and frontend)." >&2
    usage >&2
    exit 1
fi

TARGET="${1:-scry}"
FRONTEND="${2:-iced}"

case "$FRONTEND" in
    iced|egui|all)
        ;;
    *)
        echo "Error: unknown frontend '$FRONTEND'." >&2
        usage >&2
        exit 1
        ;;
esac

case "$TARGET" in
    scry|scry-chan|scry-x)
        build_for_frontends "$TARGET" "$FRONTEND"
        ;;
    all)
        for pkg in scry scry-chan scry-x; do
            build_for_frontends "$pkg" "$FRONTEND"
        done
        ;;
    *)
        echo "Error: unknown target '$TARGET'." >&2
        usage >&2
        exit 1
        ;;
esac
