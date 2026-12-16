#!/usr/bin/env bash
# vox: download the quantized decision model into the user data directory.
set -euo pipefail

DATA_DIR="${VOX_DATA_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/vox}"
MODELS_DIR="$DATA_DIR/models"
MODEL_NAME="LFM3-1.7B-vox-q4_k_m.gguf"
MODEL="$MODELS_DIR/$MODEL_NAME"
REPO="${VOX_MODEL_REPO:-TBnasa123/vox-model}"
MODEL_URL="${VOX_MODEL_URL:-https://huggingface.co/$REPO/resolve/main/$MODEL_NAME}"
MODEL_SHA="6d06855be673397c70bfccdd65248aaa482c709a04562637be4b5e4e07887e40"
FORCE=0

while [ $# -gt 0 ]; do
  case "$1" in
    --data-dir)
      [ $# -ge 2 ] || { echo "error: --data-dir needs a directory" >&2; exit 2; }
      DATA_DIR="$2"
      MODELS_DIR="$DATA_DIR/models"
      MODEL="$MODELS_DIR/$MODEL_NAME"
      shift 2
      ;;
    --force)
      FORCE=1
      shift
      ;;
    -h|--help)
      echo "usage: ./scripts/install-model.sh [--data-dir DIR] [--force]"
      echo "default data directory: \${VOX_DATA_DIR:-\${XDG_DATA_HOME:-\$HOME/.local/share}/vox}"
      exit 0
      ;;
    *)
      echo "error: unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

if [ -s "$MODEL" ] && [ "$FORCE" -eq 0 ]; then
  if printf '%s  %s\n' "$MODEL_SHA" "$MODEL" | sha256sum -c - >/dev/null 2>&1; then
    echo "Model already installed: $MODEL"
    exit 0
  fi
fi

if ! command -v curl >/dev/null 2>&1; then
  echo "error: curl is required" >&2
  exit 1
fi

mkdir -p "$MODELS_DIR"
PART="$MODEL.part"
echo "Downloading Vox Q4_K_M model (~1.1 GB)..."
curl -L --fail --retry 3 --retry-delay 3 -C - -o "$PART" "$MODEL_URL"
if ! printf '%s  %s\n' "$MODEL_SHA" "$PART" | sha256sum -c -; then
  echo "error: checksum mismatch; partial file kept at $PART" >&2
  exit 1
fi
mv "$PART" "$MODEL"

echo "Model: $MODEL"
echo "Ready. Use: vox ask \"set volume to 30\""
