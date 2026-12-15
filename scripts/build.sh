#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

usage() {
    cat <<'EOF'
Usage: scripts/build.sh [scry|scry-chan|scry-x|all|--help|-h] [iced|egui|all] [host|linux-x86_64|linux-aarch64|windows-x86_64|macos-aarch64|all]

Build and package release archives into ./release/ (plus SHA256SUMS.txt):

Targets:
  scry            Build and package `scry` (`chan,x,reddit,rss,hn,forum`, without `notes`; default)
  scry-chan       Build and package standalone `scry-chan`
  scry-x          Build and package standalone `scry-x`
  all             Build and package `scry`, `scry-chan`, and `scry-x`
  -h, --help      Print this help message and exit

Frontends:
  iced            Build with the Iced frontend (default)
  egui            Build with the egui (`wgpu`) frontend
  all             Build both `iced` and `egui` frontends

OS / Arch Targets:
  all             Build all OS targets supported on this host (default):
                    - Linux host:   linux-x86_64, linux-aarch64, windows-x86_64
                    - macOS host:   macos-aarch64
                    - Windows host: windows-x86_64
  host            Build only the current host's native OS/arch (zero cross-tools)
  linux-x86_64    Linux x86_64   -> release/<pkg>-<frontend>-linux-x86_64.tar.gz
  linux-aarch64   Linux aarch64  -> release/<pkg>-<frontend>-linux-aarch64.tar.gz
  windows-x86_64  Windows x86_64 -> release/<pkg>-<frontend>-windows-x86_64.zip
  macos-aarch64   macOS aarch64  -> release/<pkg>-<frontend>-macos-aarch64.tar.gz
                  (native macOS host or GitHub Actions `.github/workflows/release.yml`)
EOF
}

detect_host_os_target() {
    local uname_s uname_m
    uname_s="$(uname -s)"
    uname_m="$(uname -m)"
    case "$uname_s" in
        Linux)
            case "$uname_m" in
                x86_64|amd64) echo "linux-x86_64" ;;
                aarch64|arm64) echo "linux-aarch64" ;;
                *)
                    echo "Error: unsupported Linux architecture '$uname_m'." >&2
                    exit 1
                    ;;
            esac
            ;;
        Darwin)
            case "$uname_m" in
                arm64|aarch64) echo "macos-aarch64" ;;
                *)
                    echo "Error: unsupported macOS architecture '$uname_m' (expected arm64)." >&2
                    exit 1
                    ;;
            esac
            ;;
        MINGW*|MSYS*|CYGWIN*)
            echo "windows-x86_64"
            ;;
        *)
            echo "Error: unsupported host OS '$uname_s'." >&2
            exit 1
            ;;
    esac
}

rust_triple_for() {
    case "$1" in
        linux-x86_64)   echo "x86_64-unknown-linux-gnu" ;;
        linux-aarch64)  echo "aarch64-unknown-linux-gnu" ;;
        windows-x86_64) echo "x86_64-pc-windows-msvc" ;;
        macos-aarch64)  echo "aarch64-apple-darwin" ;;
        *)
            echo "Error: unknown OS target '$1'." >&2
            exit 1
            ;;
    esac
}

require_rustup_target() {
    local triple="$1"
    if command -v rustup >/dev/null 2>&1; then
        if ! rustup target list --installed | grep -qx "$triple"; then
            echo "Error: Rust target '$triple' is not installed." >&2
            echo "Install it with: rustup target add $triple" >&2
            exit 1
        fi
    fi
}

package_tar_gz() {
    local bin_dir="$1"
    local bin_name="$2"
    local archive_path="$3"
    local stage_dir
    stage_dir="$(mktemp -d)"
    cp "$bin_dir/$bin_name" "$REPO_ROOT/LICENSE" "$REPO_ROOT/README.md" "$stage_dir/"
    rm -f "$archive_path"
    tar -C "$stage_dir" -czf "$archive_path" "$bin_name" LICENSE README.md
    rm -rf "$stage_dir"
}

package_zip() {
    local bin_dir="$1"
    local bin_name="$2"
    local archive_path="$3"
    local stage_dir
    stage_dir="$(mktemp -d)"
    cp "$bin_dir/$bin_name" "$REPO_ROOT/LICENSE" "$REPO_ROOT/README.md" "$stage_dir/"
    rm -f "$archive_path"
    if command -v zip >/dev/null 2>&1; then
        (cd "$stage_dir" && zip -q "$archive_path" "$bin_name" LICENSE README.md)
    elif command -v python3 >/dev/null 2>&1; then
        python3 -c '
import os, sys, zipfile
stage_dir, bin_name, archive_path = sys.argv[1], sys.argv[2], sys.argv[3]
with zipfile.ZipFile(archive_path, "w", compression=zipfile.ZIP_DEFLATED) as zf:
    for name in (bin_name, "LICENSE", "README.md"):
        zf.write(os.path.join(stage_dir, name), arcname=name)
' "$stage_dir" "$bin_name" "$archive_path"
    elif command -v 7z >/dev/null 2>&1; then
        (cd "$stage_dir" && 7z a -tzip "$archive_path" "$bin_name" LICENSE README.md >/dev/null)
    else
        rm -rf "$stage_dir"
        echo "Error: need 'zip', 'python3', or '7z' to create Windows .zip archive." >&2
        exit 1
    fi
    rm -rf "$stage_dir"
}

write_checksums() {
    local release_dir="$REPO_ROOT/release"
    local sums_file="$release_dir/SHA256SUMS.txt"
    local archives=()
    shopt -s nullglob
    archives=("$release_dir"/*.tar.gz "$release_dir"/*.zip)
    shopt -u nullglob
    if [[ ${#archives[@]} -eq 0 ]]; then
        return
    fi
    if command -v sha256sum >/dev/null 2>&1; then
        (cd "$release_dir" && shopt -s nullglob && LC_ALL=C sha256sum ./*.tar.gz ./*.zip | sed 's| \./| |' | sort -k2 > "$sums_file")
    elif command -v shasum >/dev/null 2>&1; then
        (cd "$release_dir" && shopt -s nullglob && LC_ALL=C shasum -a 256 ./*.tar.gz ./*.zip | sed 's| \./| |' | sort -k2 > "$sums_file")
    fi
}

build_and_package_one() {
    local pkg="$1"
    local frontend="$2"
    local os_target="$3"
    local host_target="$4"
    local features="$frontend"
    if [[ "$pkg" == "scry" ]]; then
        features="${frontend},chan,x,reddit,rss,hn,forum"
    fi

    local triple
    triple="$(rust_triple_for "$os_target")"
    local bin_name="$pkg"
    if [[ "$os_target" == windows-* ]]; then
        bin_name="${pkg}.exe"
    fi

    mkdir -p "$REPO_ROOT/release"

    local bin_dir=""
    if [[ "$os_target" == "$host_target" ]]; then
        echo "==> Building ${pkg} (${features}) natively for ${os_target} (${triple})..."
        cargo build --locked --release -p "$pkg" --no-default-features --features "$features"
        bin_dir="$REPO_ROOT/target/release"
    else
        case "$os_target" in
            windows-x86_64)
                require_rustup_target "$triple"
                if ! command -v cargo-xwin >/dev/null 2>&1; then
                    echo "Error: 'cargo-xwin' is required to cross-build windows-x86_64 from ${host_target}." >&2
                    echo "Install it with: cargo install --locked cargo-xwin" >&2
                    exit 1
                fi
                echo "==> Cross-building ${pkg} (${features}) for ${os_target} (${triple}) via cargo-xwin..."
                cargo xwin build --locked --target "$triple" --release -p "$pkg" --no-default-features --features "$features"
                bin_dir="$REPO_ROOT/target/${triple}/release"
                ;;
            linux-aarch64|linux-x86_64)
                require_rustup_target "$triple"
                if ! command -v cargo-zigbuild >/dev/null 2>&1; then
                    echo "Error: 'cargo-zigbuild' is required to cross-build ${os_target} from ${host_target}." >&2
                    echo "Install it with: cargo install --locked cargo-zigbuild" >&2
                    exit 1
                fi
                echo "==> Cross-building ${pkg} (${features}) for ${os_target} (${triple}) via cargo-zigbuild..."
                cargo zigbuild --locked --target "$triple" --release -p "$pkg" --no-default-features --features "$features"
                bin_dir="$REPO_ROOT/target/${triple}/release"
                ;;
            macos-aarch64)
                echo "Error: macos-aarch64 builds require a native macOS host (or GitHub Actions '.github/workflows/release.yml')." >&2
                exit 1
                ;;
        esac
    fi

    if [[ "$os_target" == windows-* ]]; then
        local archive="$REPO_ROOT/release/${pkg}-${frontend}-${os_target}.zip"
        package_zip "$bin_dir" "$bin_name" "$archive"
        echo "    Packaged: ${archive}"
    else
        local archive="$REPO_ROOT/release/${pkg}-${frontend}-${os_target}.tar.gz"
        package_tar_gz "$bin_dir" "$bin_name" "$archive"
        echo "    Packaged: ${archive}"
    fi
}

for arg in "$@"; do
    if [[ "$arg" == "-h" || "$arg" == "--help" ]]; then
        usage
        exit 0
    fi
done

if [[ $# -gt 3 ]]; then
    echo "Error: expected at most three arguments (target, frontend, os)." >&2
    usage >&2
    exit 1
fi

TARGET="${1:-scry}"
FRONTEND="${2:-iced}"
OS_ARG="${3:-all}"

case "$TARGET" in
    scry|scry-chan|scry-x|all)
        ;;
    *)
        echo "Error: unknown target '$TARGET'." >&2
        usage >&2
        exit 1
        ;;
esac

case "$FRONTEND" in
    iced|egui|all)
        ;;
    *)
        echo "Error: unknown frontend '$FRONTEND'." >&2
        usage >&2
        exit 1
        ;;
esac

case "$OS_ARG" in
    host|linux-x86_64|linux-aarch64|windows-x86_64|macos-aarch64|all)
        ;;
    *)
        echo "Error: unknown OS target '$OS_ARG'." >&2
        usage >&2
        exit 1
        ;;
esac

HOST_TARGET="$(detect_host_os_target)"

declare -a PKGS=()
if [[ "$TARGET" == "all" ]]; then
    PKGS=(scry scry-chan scry-x)
else
    PKGS=("$TARGET")
fi

declare -a FRONTENDS=()
if [[ "$FRONTEND" == "all" ]]; then
    FRONTENDS=(iced egui)
else
    FRONTENDS=("$FRONTEND")
fi

declare -a OS_TARGETS=()
if [[ "$OS_ARG" == "host" ]]; then
    OS_TARGETS=("$HOST_TARGET")
elif [[ "$OS_ARG" == "all" ]]; then
    case "$HOST_TARGET" in
        linux-*)
            OS_TARGETS=(linux-x86_64 linux-aarch64 windows-x86_64)
            echo "Note: skipping macos-aarch64 on Linux host (built natively on macOS or via .github/workflows/release.yml)."
            ;;
        macos-*)
            OS_TARGETS=(macos-aarch64)
            ;;
        windows-*)
            OS_TARGETS=(windows-x86_64)
            ;;
    esac
else
    OS_TARGETS=("$OS_ARG")
fi

for pkg in "${PKGS[@]}"; do
    for fe in "${FRONTENDS[@]}"; do
        for os_target in "${OS_TARGETS[@]}"; do
            build_and_package_one "$pkg" "$fe" "$os_target" "$HOST_TARGET"
        done
    done
done

write_checksums
echo "==> Done. Release artifacts in: $REPO_ROOT/release"
