#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

usage() {
    cat <<'EOF'
Usage: scripts/build.sh [scry|scry-chan|scry-x|all|--help|-h]

Build and package Linux and Windows release archives into ./release/:
  scry        Build and package `scry` (default) -> release/scry-linux.7z, release/scry-win.7z
  scry-chan   Build and package `scry-chan`      -> release/scry-chan-linux.7z, release/scry-chan-win.7z
  scry-x      Build and package `scry-x`         -> release/scry-x-linux.7z, release/scry-x-win.7z
  all         Build and package `scry`, `scry-chan`, and `scry-x`
  -h, --help  Print this help message and exit
EOF
}

build_and_package() {
    local pkg="$1"
    cargo build --release -p "$pkg"
    cargo xwin build --target x86_64-pc-windows-msvc --release -p "$pkg"

    mkdir -p "$REPO_ROOT/release"

    rm -f "$REPO_ROOT/release/${pkg}-linux.7z"
    (cd "$REPO_ROOT/target/release" && 7z a "$REPO_ROOT/release/${pkg}-linux.7z" "${pkg}")

    rm -f "$REPO_ROOT/release/${pkg}-win.7z"
    (cd "$REPO_ROOT/target/x86_64-pc-windows-msvc/release" && 7z a "$REPO_ROOT/release/${pkg}-win.7z" "${pkg}.exe")
}

if [[ $# -gt 1 ]]; then
    echo "Error: expected at most one target argument." >&2
    usage >&2
    exit 1
fi

TARGET="${1:-scry}"

case "$TARGET" in
    -h|--help)
        usage
        exit 0
        ;;
    scry|scry-chan|scry-x)
        build_and_package "$TARGET"
        ;;
    all)
        for pkg in scry scry-chan scry-x; do
            build_and_package "$pkg"
        done
        ;;
    *)
        echo "Error: unknown target '$TARGET'." >&2
        usage >&2
        exit 1
        ;;
esac
