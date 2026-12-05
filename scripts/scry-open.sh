#!/usr/bin/env bash
# scry-open.sh — Route scry-supported URLs to `scry`, and everything else to your normal browser.
#
# Usage:
#   scripts/scry-open.sh [--dry-run] <url> [url ...]
#
# Environment overrides:
#   SCRY_BIN              Path/name of scry binary (default: `scry` on PATH, else repo target/{release,debug}/scry)
#   SCRY_ARGS             Extra flags passed to scry (e.g. "--toolkit egui")
#   SCRY_FALLBACK_BROWSER Fallback browser command (e.g. "firefox-bin", "firefox", "chromium").
#                         Auto-detects your system browser safely (avoiding recursion if scry-open is default).

set -euo pipefail

DRY_RUN=0
URLS=()

while (($# > 0)); do
    case "$1" in
        -n|--dry-run)
            DRY_RUN=1
            shift
            ;;
        -h|--help)
            sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        --)
            shift
            URLS+=("$@")
            break
            ;;
        *)
            URLS+=("$1")
            shift
            ;;
    esac
done

if ((${#URLS[@]} == 0)); then
    echo "Usage: $(basename "$0") [--dry-run] <url> [url ...]" >&2
    exit 2
fi

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "$SCRIPT_DIR/.." && pwd)"

resolve_scry_bin() {
    if [[ -n "${SCRY_BIN:-}" ]]; then
        printf '%s\n' "$SCRY_BIN"
        return 0
    fi
    if command -v scry >/dev/null 2>&1; then
        command -v scry
        return 0
    fi
    if [[ -x "$REPO_ROOT/target/release/scry" ]]; then
        printf '%s\n' "$REPO_ROOT/target/release/scry"
        return 0
    fi
    if [[ -x "$REPO_ROOT/target/debug/scry" ]]; then
        printf '%s\n' "$REPO_ROOT/target/debug/scry"
        return 0
    fi
    echo "scry-open: could not find 'scry' binary (set SCRY_BIN or build scry first)" >&2
    return 1
}

resolve_fallback_browser() {
    if [[ -n "${SCRY_FALLBACK_BROWSER:-}" ]]; then
        printf '%s\n' "$SCRY_FALLBACK_BROWSER"
        return 0
    fi

    # Avoid infinite recursion if this script is registered as the XDG default browser.
    if command -v xdg-settings >/dev/null 2>&1; then
        local desktop
        desktop="$(xdg-settings get default-web-browser 2>/dev/null || true)"
        if [[ -n "$desktop" && "$desktop" != *scry* ]]; then
            local candidate="${desktop%.desktop}"
            if command -v "$candidate" >/dev/null 2>&1; then
                printf '%s\n' "$candidate"
                return 0
            fi
            if command -v gtk-launch >/dev/null 2>&1; then
                printf 'gtk-launch %s\n' "$desktop"
                return 0
            fi
            if command -v xdg-open >/dev/null 2>&1; then
                printf 'xdg-open\n'
                return 0
            fi
        fi
    fi

    for candidate in firefox-bin firefox librewolf chromium google-chrome brave-browser zen-browser; do
        if command -v "$candidate" >/dev/null 2>&1; then
            printf '%s\n' "$candidate"
            return 0
        fi
    done

    if command -v xdg-open >/dev/null 2>&1; then
        printf 'xdg-open\n'
        return 0
    fi

    echo "scry-open: no fallback browser found (set SCRY_FALLBACK_BROWSER)" >&2
    return 1
}

is_scry_supported_url() {
    local raw="$1"
    local lower="${raw,,}"

    # 1. Native scry / plugin schemes and shorthands
    case "$lower" in
        scry://* | chan://* | archive://* | x://* | reddit://* | note:* | notes:*)
            return 0
            ;;
        r/* | u/*)
            return 0
            ;;
    esac

    # 2. HTTP(S) URLs: extract hostname (strip scheme, auth, path/query/fragment, port)
    if [[ "$lower" =~ ^https?://([^/?#]+) ]]; then
        local authority="${BASH_REMATCH[1]}"
        local host="${authority##*@}"
        host="${host%%:*}"

        case "$host" in
            # 4chan + common FoolFuuka/Fuuka archives
            4chan.org | *.4chan.org | 4channel.org | *.4channel.org | \
            a.4cdn.org | i.4cdn.org | \
            archive.4plebs.org | desuarchive.org | archived.moe | \
            warosu.org | b4k.dev | arch.b4k.co | thebarchive.com)
                return 0
                ;;
            # 8chan.moe / LynxChan
            8chan.moe | *.8chan.moe | 8chan.se | *.8chan.se | 8chan.cc | *.8chan.cc)
                return 0
                ;;
            # X / Twitter + common embed mirrors
            x.com | *.x.com | twitter.com | *.twitter.com | \
            fxtwitter.com | vxtwitter.com | fixupx.com)
                return 0
                ;;
            # Reddit
            reddit.com | *.reddit.com | redd.it | www.redd.it)
                return 0
                ;;
        esac
    fi

    return 1
}

SCRY_URLS=()
BROWSER_URLS=()

for url in "${URLS[@]}"; do
    if is_scry_supported_url "$url"; then
        SCRY_URLS+=("$url")
    else
        BROWSER_URLS+=("$url")
    fi
done

if ((${#SCRY_URLS[@]} > 0)); then
    SCRY_CMD="$(resolve_scry_bin)"
    EXTRA_ARGS=()
    if [[ -n "${SCRY_ARGS:-}" ]]; then
        # shellcheck disable=SC2206
        EXTRA_ARGS=(${SCRY_ARGS})
    fi
    if ((DRY_RUN)); then
        printf '[scry] %s' "$SCRY_CMD"
        for a in "${EXTRA_ARGS[@]}"; do printf ' %q' "$a"; done
        for u in "${SCRY_URLS[@]}"; do printf ' %q' "$u"; done
        printf '\n'
    else
        nohup "$SCRY_CMD" "${EXTRA_ARGS[@]}" "${SCRY_URLS[@]}" >/dev/null 2>&1 &
    fi
fi

if ((${#BROWSER_URLS[@]} > 0)); then
    FALLBACK_CMD="$(resolve_fallback_browser)"
    if ((DRY_RUN)); then
        printf '[browser] %s' "$FALLBACK_CMD"
        for u in "${BROWSER_URLS[@]}"; do printf ' %q' "$u"; done
        printf '\n'
    else
        # shellcheck disable=SC2086
        nohup $FALLBACK_CMD "${BROWSER_URLS[@]}" >/dev/null 2>&1 &
    fi
fi
