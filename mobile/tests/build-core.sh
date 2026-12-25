#!/usr/bin/env bash
set -euo pipefail
# The bash of macOS (3.2) does not stop at a failed [[ ]], so each check says it.
fail() { echo "The check in line $1 failed." >&2; exit 1; }
repo=$(cd "$(dirname "$0")/../.." && pwd)
scratch=$(mktemp -d "${TMPDIR:?Set TMPDIR to the shared scratch folder.}/hushpen-mobile-build.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
compiler="$scratch/Android SDK/ndk/28.2.13676358/toolchains/llvm/prebuilt/host/bin"
mkdir -p "$scratch/tools" "$scratch/Android SDK/ndk/28.2.13676358/build/cmake" "$compiler"
ln -s "$repo/mobile/tests/build-core-tool.sh" "$compiler/clang++"
touch "$scratch/Android SDK/ndk/28.2.13676358/build/cmake/android.toolchain.cmake"
for tool in cargo cargo-ndk xcrun xcodebuild uname rustup git cmake plutil; do
  ln -s "$repo/mobile/tests/build-core-tool.sh" "$scratch/tools/$tool"
done
export BUILD_CORE_TEST_LOG=$scratch/commands
export CARGO_TARGET_DIR=$scratch/cargo\ target
export ANDROID_HOME=$scratch/Android\ SDK
export ANDROID_NDK=$scratch/older-ndk # as on GitHub's runners
export PATH=$scratch/tools:$PATH
"$repo/mobile/build-core.sh" all
commands=$(cat "$BUILD_CORE_TEST_LOG")
[[ $commands = *'cargo ndk -t arm64-v8a -t x86_64 -P 29 --link-libcxx-shared'* ]] || fail $LINENO
[[ $commands = *'cargo ndk -t arm64-v8a -P 29 --link-libcxx-shared'*'--profile arm82'* ]] || fail $LINENO
[[ $(cat "$CARGO_TARGET_DIR/mobile/android/jniLibs/arm64-v8a/libhushpen_mobile.so") = 'for any chip' ]] || fail $LINENO
[[ $(cat "$CARGO_TARGET_DIR/mobile/android/jniLibs/arm64-v8a/libhushpen_mobile_arm82.so") = 'for armv8.2-a+dotprod+fp16' ]] || fail $LINENO
for library in x86_64/libtranscribe arm64-v8a/libtranscribe arm64-v8a/libtranscribe_arm82 x86_64/libneutts arm64-v8a/libneutts; do
  [[ -f $CARGO_TARGET_DIR/mobile/android/jniLibs/$library.so ]] || fail $LINENO
done
[[ -d $CARGO_TARGET_DIR/mobile/ios/NeuTTS.xcframework ]] || fail $LINENO
[[ $commands = *'plutil -replace NSPrivacyCollectedDataTypes'* ]] || fail $LINENO
[[ $commands = *'libtranscribe_arm82-arm64-v8a'*'-DGGML_CPU_ARM_ARCH=armv8.2-a+dotprod+fp16'* ]] || fail $LINENO
[[ $commands = *'--target aarch64-apple-ios'* ]] || fail $LINENO
[[ $commands = *'--target aarch64-apple-ios-sim'* ]] || fail $LINENO
[[ $commands = *'xcodebuild -create-xcframework'* ]] || fail $LINENO
[[ -f $CARGO_TARGET_DIR/mobile/ios/headers/hushpen_mobileFFI.h ]] || fail $LINENO
[[ -f $CARGO_TARGET_DIR/mobile/ios/headers/module.modulemap ]] || fail $LINENO
[[ -f $CARGO_TARGET_DIR/mobile/bindings/kotlin/com/mandalsuraj/hushpen/core/hushpen_mobile.kt ]] || fail $LINENO
[[ -f $CARGO_TARGET_DIR/mobile/bindings/swift/HushpenCore.swift ]] || fail $LINENO
if "$repo/mobile/build-core.sh" unsupported 2>/dev/null; then
  echo "An unsupported build mode must fail." >&2; exit 1
fi
if BUILD_CORE_TEST_NDK_VERSION='cargo-ndk 4.0.0' "$repo/mobile/build-core.sh" android 2>/dev/null; then
  echo "A different cargo-ndk version must fail." >&2; exit 1
fi
if problem=$(BUILD_CORE_TEST_SYSTEM=MINGW64_NT CARGO_TARGET_DIR=$scratch/windows "$repo/mobile/build-core.sh" android 2>&1); then
  echo "Git Bash without a built NeuTTS must fail." >&2; exit 1
fi
[[ $problem = *'NeuTTS does not build in Git Bash'* ]] || fail $LINENO
CARGO_TARGET_DIR='' HUSHPEN_ROOT="$scratch/canonical" AGENT_DATA_DIR="$scratch/other" "$repo/mobile/build-core.sh" bindings
[[ -f $scratch/canonical/target/macos-arm64/mobile/bindings/swift/HushpenCore.swift ]] || fail $LINENO
[[ ! -e $scratch/other ]] || fail $LINENO
echo "Mobile build command checks passed."
