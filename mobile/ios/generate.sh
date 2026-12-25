#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"
export HUSHPEN_MOBILE_CORE=${HUSHPEN_MOBILE_CORE:-${CARGO_TARGET_DIR:-/Volumes/External1TB/data/_custom/droid/hushpen/target/macos-arm64}/mobile}
[[ -f $HUSHPEN_MOBILE_CORE/bindings/swift/HushpenCore.swift ]] || {
  echo "Build the iOS core first: bash mobile/build-core.sh ios" >&2
  exit 1
}
for framework in HushpenCore NeuTTS; do
  [[ -d $HUSHPEN_MOBILE_CORE/ios/$framework.xcframework ]] || {
    echo "$framework.xcframework is missing. Build it first: bash mobile/build-core.sh ios" >&2
    exit 1
  }
done
# Empty hides the GIF search of the keyboard.
export HUSHPEN_KLIPY_KEY=${HUSHPEN_KLIPY_KEY:-}
xcodegen generate --spec project.yml
