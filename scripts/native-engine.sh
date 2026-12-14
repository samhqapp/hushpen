#!/usr/bin/env bash
# The Unified regression recordings stay local. The cancellation test needs physical Metal.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -s) == Darwin && $(uname -m) == arm64 ]] || { echo 'Run on Apple silicon.' >&2; exit 1; }
commit=$(git rev-parse HEAD)
git diff --exit-code "$commit" --
target=${CARGO_TARGET_DIR:-target}/release
mkdir -p "$target/deps"
cp assets/ggml-silero-v5.1.2.bin "$target/"
cp assets/ggml-silero-v5.1.2.bin "$target/deps/"
HUSHPEN_TEST_GPU=1 cargo test --release -p hushpen-engine --features heavy --test it --locked -- --test-threads=1
git diff --exit-code "$commit" --
gh api --silent -X POST "repos/{owner}/{repo}/statuses/$commit" -f context=engine/native \
  -f state=success -f description='Native engine suite passed with Metal and Unified recordings'
