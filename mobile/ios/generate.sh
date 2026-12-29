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
# The App Store takes numbers only, so 2.8.0-rc.1 becomes 2.8.0.
HUSHPEN_VERSION=$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\([0-9.]*\).*"$/\1/p' ../../Cargo.toml)
[[ $HUSHPEN_VERSION =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || {
  echo "Cargo.toml has no version of the form 1.2.3 under [workspace.package]" >&2
  exit 1
}
export HUSHPEN_VERSION
xcodegen generate --spec project.yml
