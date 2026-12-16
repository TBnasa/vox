#!/usr/bin/env bash
# vox: install a local whisper.cpp engine and model in the user data directory.
set -euo pipefail

DATA_DIR="${VOX_DATA_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/vox}"
WHISPER_DIR="$DATA_DIR/whisper"
VENDOR="$WHISPER_DIR/whisper.cpp"
BIN="$VENDOR/build/bin/whisper-cli"
MODEL="$WHISPER_DIR/whisper-large-v3-turbo-q8_0.bin"
MODEL_URL="${VOX_WHISPER_URL:-https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q8_0.bin}"
MODEL_SHA="317eb69c11673c9de1e1f0d459b253999804ec71ac4c23c17ecf5fbe24e259a1"
CUDA="${VOX_WHISPER_CUDA:-1}"

if [ ! -x "$BIN" ]; then
  if [ ! -d "$VENDOR/.git" ]; then
    echo "Cloning whisper.cpp..."
    git clone --depth 1 https://github.com/ggml-org/whisper.cpp "$VENDOR"
  fi
  echo "Building whisper.cpp (CUDA=$CUDA)..."
  FLAGS="-DGGML_CUDA=$CUDA -DCMAKE_BUILD_TYPE=Release"
  cmake -S "$VENDOR" -B "$VENDOR/build" $FLAGS || {
    echo "CUDA build failed, retrying with CPU..."
    cmake -S "$VENDOR" -B "$VENDOR/build" -DGGML_CUDA=0 -DCMAKE_BUILD_TYPE=Release
  }
  cmake --build "$VENDOR/build" --target whisper-cli -j "$(nproc)"
fi

if [ ! -s "$MODEL" ]; then
  echo "Downloading whisper model (~800 MB)..."
  mkdir -p "$WHISPER_DIR"
  curl -L --fail --retry 3 -o "$MODEL.tmp" "$MODEL_URL"
  echo "$MODEL_SHA  $MODEL.tmp" | sha256sum -c -
  mv "$MODEL.tmp" "$MODEL"
fi

echo "Whisper engine: $BIN"
echo "Whisper model:  $MODEL"
echo "Ready. Use: vox listen start, vox listen stop."
