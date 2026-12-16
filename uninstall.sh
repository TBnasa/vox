#!/usr/bin/env bash
# vox: remove installed application files; keep user configuration and data.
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
      echo "usage: ./uninstall.sh [--prefix DIR] [--system]"
      exit 0
      ;;
    *)
      echo "error: unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

APP_DIR="$PREFIX/share/vox"
BIN_DIR="$PREFIX/bin"

rm -f "$BIN_DIR/vox" "$APP_DIR/vox" "$APP_DIR/vox-dock" "$APP_DIR/README.md"
rm -rf "$APP_DIR/actions" "$APP_DIR/scripts"
rmdir "$APP_DIR" 2>/dev/null || true

echo "Removed Vox application files from $APP_DIR."
echo "User configuration and model data were kept."
