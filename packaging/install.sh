#!/usr/bin/env bash
# pt-p700-print installer (Linux).
#
# Installs the udev rule that grants the local user access to the PT-P700,
# reloads udev, and optionally builds and installs the CLI binary via cargo.
#
# Usage:
#   ./packaging/install.sh                # udev rule only (needs sudo)
#   ./packaging/install.sh --with-binary  # also `cargo install --path .`
#   ./packaging/install.sh --uninstall    # remove the udev rule
#
# Windows users: see README.md for the Zadig / WinUSB step instead.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$REPO_ROOT"

RULE_SRC="packaging/udev/99-ptp700.rules"
RULE_DST="/etc/udev/rules.d/99-ptp700.rules"

WITH_BINARY=0
UNINSTALL=0
for arg in "$@"; do
    case "$arg" in
        --with-binary) WITH_BINARY=1 ;;
        --uninstall) UNINSTALL=1 ;;
        -h|--help)
            sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "unknown argument: $arg (try --help)" >&2
            exit 1
            ;;
    esac
done

if [[ "$(uname -s)" != "Linux" ]]; then
    echo "error: this installer is for Linux only (see README for Windows)" >&2
    exit 1
fi

# Acquire root only if we don't already have it.
SUDO=""
if [[ $EUID -ne 0 ]]; then
    if command -v sudo >/dev/null 2>&1; then
        SUDO="sudo"
    else
        echo "error: not running as root and sudo is not available" >&2
        exit 1
    fi
fi

reload_udev() {
    echo "==> Reloading udev rules"
    $SUDO udevadm control --reload-rules
    $SUDO udevadm trigger
}

if [[ "$UNINSTALL" == "1" ]]; then
    if [[ -e "$RULE_DST" ]]; then
        echo "==> Removing $RULE_DST"
        $SUDO rm -f "$RULE_DST"
        reload_udev
    else
        echo "udev rule not present at $RULE_DST — nothing to do"
    fi
    echo "Done. (cargo-installed binary, if any, can be removed with: cargo uninstall pt-p700-print)"
    exit 0
fi

if [[ ! -f "$RULE_SRC" ]]; then
    echo "error: $RULE_SRC not found — run this from a checkout of the repo" >&2
    exit 1
fi

echo "==> Installing udev rule -> $RULE_DST"
$SUDO install -m 0644 "$RULE_SRC" "$RULE_DST"
reload_udev

if [[ "$WITH_BINARY" == "1" ]]; then
    if ! command -v cargo >/dev/null 2>&1; then
        echo "error: cargo not found in PATH (install Rust via rustup first)" >&2
        exit 1
    fi
    echo "==> Building and installing the CLI to \$HOME/.cargo/bin"
    cargo install --path . --force
fi

cat <<'EOF'

Done.

If the printer was already plugged in, unplug and reconnect it (or run
`sudo udevadm trigger`) so the new permissions take effect.

Verify with:
  pt-p700-print --list
EOF
