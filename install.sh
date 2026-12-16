#!/usr/bin/env bash
# vox: install the Rust CLI and dock into a standard prefix.
set -euo pipefail

PREFIX="${PREFIX:-$HOME/.local}"
while [ $# -gt 0 ]; do
  case "$1" in
    --prefix)
      [ $# -ge 2 ] || { echo "error: --prefix needs a directory" >&2; exit 2; }
      PREFIX="$2"
      shift 2
      ;;
    --system)
      PREFIX="${SYSTEM_PREFIX:-/usr/local}"
      shift
      ;;
    -h|--help)
      echo "usage: ./install.sh [--prefix DIR] [--system]"
      echo "default prefix: \$HOME/.local"
      exit 0
      ;;
    *)
      echo "error: unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

ROOT="$(cd "$(dirname "$0")" && pwd)"
APP_DIR="$PREFIX/share/vox"
BIN_DIR="$PREFIX/bin"

if ! command -v cargo >/dev/null 2>&1; then
  echo "error: cargo is required to build vox and vox-dock" >&2
  exit 1
fi

echo "Building vox CLI..."
cargo build --release --manifest-path "$ROOT/vox-cli/Cargo.toml"

echo "Building vox-dock..."
cargo build --release --manifest-path "$ROOT/dock-rust/Cargo.toml"

install -d "$APP_DIR/actions" "$APP_DIR/scripts" "$BIN_DIR"
install -m 0755 "$ROOT/vox-cli/target/release/vox" "$APP_DIR/vox"
install -m 0755 "$ROOT/dock-rust/target/release/vox-dock" "$APP_DIR/vox-dock"
install -m 0644 "$ROOT/actions/"*.json "$APP_DIR/actions/"
install -m 0755 "$ROOT/scripts/install-whisper.sh" "$APP_DIR/scripts/install-whisper.sh"
install -m 0755 "$ROOT/scripts/install-model.sh" "$APP_DIR/scripts/install-model.sh"
install -m 0644 "$ROOT/README.md" "$APP_DIR/README.md"
ln -sfn "$APP_DIR/vox" "$BIN_DIR/vox"

echo "Installed vox to $APP_DIR"
echo "Command: $BIN_DIR/vox"
if ! printf '%s' ":$PATH:" | grep -q ":$BIN_DIR:"; then
  echo "Note: add $BIN_DIR to PATH."
fi
echo "Decision model setup: $APP_DIR/scripts/install-model.sh"
echo "Optional speech setup: $APP_DIR/scripts/install-whisper.sh"
