#!/bin/sh
# Linux, from the repository root. The model and checksum match assets/models.json.
set -eu
work=/tmp/hushpen_decoder_memory
mkdir "$work"
trap 'rm -rf -- /tmp/hushpen_decoder_memory' EXIT
curl -fsSL --max-time 30 https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models/en-km.tzf.gz -o "$work/model.gz"
echo "3c967ecf85208ef859f8610084df306b844f01a82f072aeda1413f960774d590  $work/model.gz" | sha256sum -c -
gzip -dc "$work/model.gz" > "$work/model.tzf"
gzip -dc assets/tinyasr/silero_vad.onnx.gz > "$work/vad.onnx"
cp crates/hushpen-engine/tests/fixtures/speech-short.wav "$work/"
rustc --edition 2024 --crate-name tinyasr --crate-type lib --cfg 'feature="std"' -O vendor/tinyasr/src/lib.rs -o "$work/libtinyasr.rlib"
rustc --edition 2024 -O --extern tinyasr="$work/libtinyasr.rlib" scripts/memory_check.rs -o "$work/check"
cd "$work"
./check
