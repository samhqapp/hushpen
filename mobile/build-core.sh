#!/usr/bin/env bash
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
mode=${1:-all}
case "$mode" in
  all|android|ios|bindings|check) ;;
  *) echo "Usage: mobile/build-core.sh [all|android|ios|bindings|check]" >&2; exit 2 ;;
esac

cd "$repo"
if [[ -z ${CARGO_TARGET_DIR:-} ]]; then
  case "$(uname -s)" in
    Darwin) export CARGO_TARGET_DIR="${HUSHPEN_ROOT:-/Volumes/External1TB/data/_custom/droid/hushpen}/target/macos-arm64" ;;
    *) echo "Set CARGO_TARGET_DIR to the shared Hushpen target folder on the data drive." >&2; exit 1 ;;
  esac
fi
[[ $CARGO_TARGET_DIR = /* ]] || { echo "CARGO_TARGET_DIR must be absolute." >&2; exit 1; }
out=$CARGO_TARGET_DIR/mobile
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-2}

windows() { [[ $(uname -s) = MINGW* || $(uname -s) = MSYS* ]]; } # Git Bash

android_setup() {
  export ANDROID_HOME=${ANDROID_HOME:-/Volumes/External1TB/Data/Library/Android/sdk}
  export ANDROID_NDK_HOME=$ANDROID_HOME/ndk/28.2.13676358
  # llama.cpp and NeuTTS read this name first, and GitHub's runners set it to an older NDK.
  export ANDROID_NDK=$ANDROID_NDK_HOME
  [[ -f $ANDROID_NDK_HOME/build/cmake/android.toolchain.cmake ]] || {
    echo "Install Android NDK 28.2.13676358 with sdkmanager." >&2; exit 1;
  }
  case "$(uname -s)" in
    MINGW*|MSYS*) # Git Bash on Windows, where CMake would choose Visual Studio and bindgen misses the headers of clang.
      command -v ninja >/dev/null || { echo "Install Ninja." >&2; exit 1; }
      export CMAKE_GENERATOR=Ninja
      C_INCLUDE_PATH=$(cygpath -m "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/windows-x86_64/lib/clang/*/include)
      export C_INCLUDE_PATH ;;
  esac
  command -v cargo-ndk >/dev/null || cargo install cargo-ndk --version 4.1.2 --locked --target-dir "$CARGO_TARGET_DIR"
  local ndk_version
  ndk_version=$(cargo ndk --version)
  [[ $ndk_version = 'cargo-ndk 4.1.2' ]] || {
    echo "Use cargo-ndk 4.1.2. Found: $ndk_version" >&2; exit 1;
  }
  rustup target add aarch64-linux-android x86_64-linux-android
}

ios_setup() {
  [[ $(uname -s) = Darwin ]] || { echo "Build iOS on the Mac with Xcode." >&2; exit 1; }
  xcrun --sdk iphoneos --show-sdk-path >/dev/null
  xcrun --sdk iphonesimulator --show-sdk-path >/dev/null
  rustup target add aarch64-apple-ios aarch64-apple-ios-sim
}

bindings() {
  # android_setup sets them for the NDK. The build for this computer fails with another CMake generator than before.
  if windows; then unset CMAKE_GENERATOR C_INCLUDE_PATH; fi
  cargo build --locked -p hushpen-mobile --lib --features bindgen
  local library=$CARGO_TARGET_DIR/debug/libhushpen_mobile.so
  case "$(uname -s)" in
    Darwin) library=$CARGO_TARGET_DIR/debug/libhushpen_mobile.dylib ;;
    MINGW*|MSYS*) library=$CARGO_TARGET_DIR/debug/hushpen_mobile.dll ;; # Git Bash on Windows
  esac
  rm -rf "$out/bindings"
  mkdir -p "$out/bindings/swift" "$out/bindings/kotlin"
  for language in swift kotlin; do
    cargo run --locked -p hushpen-mobile --features bindgen --bin uniffi-bindgen -- \
      generate --library "$library" --language "$language" --config "$repo/mobile/uniffi.toml" \
      --out-dir "$out/bindings/$language" --no-format
  done
  [[ -f $out/bindings/swift/HushpenCore.swift ]]
  [[ -f $out/bindings/kotlin/com/mandalsuraj/hushpen/core/hushpen_mobile.kt ]]
  cp "$out/bindings/swift/hushpen_mobileFFI.modulemap" "$out/bindings/swift/module.modulemap"
}

voice_runtime() {
  local version=2.0.0
  local pin=578650d0221255566bd7c88bd3a0deeb974b8562a332a6a875b35bd00b7e0f5d
  local archive=$out/cache/sherpa-onnx-v$version-android.tar.bz2
  mkdir -p "$out/cache"
  [[ -f $archive ]] || curl --fail --location --silent --show-error -o "$archive.part" \
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/v$version/sherpa-onnx-v$version-android.tar.bz2"
  [[ -f $archive ]] || mv "$archive.part" "$archive"
  local sum
  if command -v sha256sum >/dev/null; then sum=$(sha256sum "$archive"); else sum=$(shasum -a 256 "$archive"); fi
  [[ ${sum%% *} = "$pin" ]] || { rm -f "$archive"; echo "The sherpa-onnx archive does not match its checksum." >&2; exit 1; }
  local abi
  for abi in arm64-v8a x86_64; do
    tar -xjf "$archive" -C "$out/android" "./jniLibs/$abi/libsherpa-onnx-c-api.so" "./jniLibs/$abi/libonnxruntime.so"
  done
}

# One library that tells the speakers of a meeting apart: transcribe.cpp with its own ggml inside. Only its own functions
# are visible, because the core holds another ggml with the same names.
speakers_library() {
  local abi=$1 triple=$2 name=$3
  shift 3
  local build=$out/speakers/$name-$abi
  cmake -S "$out/cache/transcribe.cpp" -B "$build" -DCMAKE_TOOLCHAIN_FILE="$ANDROID_NDK_HOME/build/cmake/android.toolchain.cmake" \
    -DANDROID_ABI="$abi" -DANDROID_PLATFORM=android-29 -DANDROID_STL=c++_shared -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_POSITION_INDEPENDENT_CODE=ON -DTRANSCRIBE_BUILD_TESTS=OFF -DTRANSCRIBE_BUILD_EXAMPLES=OFF -DGGML_NATIVE=OFF "$@"
  cmake --build "$build" --target transcribe --parallel "$CARGO_BUILD_JOBS"
  local compiler
  compiler=$(echo "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin)/clang++
  cd "$build"
  echo '{ global: transcribe_*; local: *; };' > visible.map
  "$compiler" --target="${triple}29" -shared -s -Wl,--gc-sections -Wl,-z,max-page-size=16384 -Wl,-soname,"$name.so" \
    -Wl,--version-script=visible.map -o "$out/android/jniLibs/$abi/$name.so" \
    -Wl,--whole-archive src/libtranscribe.a -Wl,--no-whole-archive \
    -Wl,--start-group ggml/src/libggml*.a -Wl,--end-group -llog -ldl -lm
  cd "$repo"
}

speakers_runtime() {
  local commit=fcdf11ce393741db1bf7a84c9d3b6d74c6684866 # v0.6.0, the version crates/hushpen-tts/src/diarize.rs asks for
  local source=$out/cache/transcribe.cpp
  # Git checks the content against the commit.
  if [[ $(git -C "$source" rev-parse --verify --quiet HEAD 2>/dev/null) != "$commit" || ! -f $source/CMakeLists.txt ]]; then
    rm -rf "$source"
    git init --quiet "$source"
    git -C "$source" fetch --quiet --depth 1 https://github.com/handy-computer/transcribe.cpp "$commit"
    git -C "$source" checkout --quiet FETCH_HEAD
  fi
  speakers_library x86_64 x86_64-linux-android libtranscribe -DTRANSCRIBE_X86_CONSERVATIVE=ON
  speakers_library arm64-v8a aarch64-linux-android libtranscribe
  speakers_library arm64-v8a aarch64-linux-android libtranscribe_arm82 -DGGML_CPU_ARM_ARCH=armv8.2-a+dotprod+fp16
}

# The source of NeuTTS, which has no built library for phones. Its use reports are compiled out: no address to send
# them to, and off for every caller.
neutts_source() {
  local commit=508ae30ef672c0c523365d1671fbbd29851ada4d # 2.0.1, the version crates/hushpen-tts/src/neutts.rs asks for
  neutts=$out/cache/neutts
  if [[ $(git -C "$neutts" rev-parse --verify --quiet HEAD 2>/dev/null) != "$commit" || ! -f $neutts/runtime/VERSION ]]; then
    rm -rf "$neutts"
    git init --quiet "$neutts"
    git -C "$neutts" fetch --quiet --depth 1 https://github.com/neuphonic/neutts "$commit"
    git -C "$neutts" checkout --quiet FETCH_HEAD
  fi
  git -C "$neutts" submodule --quiet update --init --depth 1 runtime/third_party/ggml
  export NEUTTS_TELEMETRY_DEFAULT=-1 NEUTTS_TELEMETRY_URL=
}

# Its own script needs a JDK, make, curl, unzip, zip, and Python 3, and clang on Linux.
neutts_runtime() {
  if ! windows; then
    neutts_source
    "$neutts/runtime/scripts/build_android.sh" --abi arm64-v8a,x86_64 --out "$out/neutts/android"
  fi
  local abi
  for abi in arm64-v8a x86_64; do
    cp "$out/neutts/android/libs/$abi/libneutts.so" "$out/android/jniLibs/$abi/"
  done
}

# A dynamic framework, because its ggml has the same names as the one in the core.
neutts_framework() {
  neutts_source
  # The framework says what the reports collect. Without them it collects nothing.
  plutil -replace NSPrivacyCollectedDataTypes -json '[]' "$neutts/runtime/apple/PrivacyInfo.xcprivacy"
  rm -rf "$out/ios/NeuTTS.xcframework"
  # Its script also builds tools for the Mac, which clang would build for iOS with the target of ios() set.
  env -u IPHONEOS_DEPLOYMENT_TARGET "$neutts/runtime/scripts/build_apple.sh" --slices "ios ios-sim" --out "$out/neutts/apple"
  cp -R "$out/neutts/apple/NeuTTS.xcframework" "$out/ios/"
}

android() {
  if windows; then # The script of NeuTTS builds only on Linux and the Mac. Say so before the long part.
    local abi
    for abi in arm64-v8a x86_64; do
      [[ -f $out/neutts/android/libs/$abi/libneutts.so ]] || {
        echo "NeuTTS does not build in Git Bash. Run 'bash mobile/build-core.sh android' in WSL, or copy" \
          "mobile/neutts/android from its CARGO_TARGET_DIR to $out/neutts/android and run this again." >&2
        exit 1
      }
    done
  fi
  android_setup
  cargo ndk -t arm64-v8a -t x86_64 -P 29 --link-libcxx-shared -o "$out/android/jniLibs" \
    build --locked --release -p hushpen-mobile --lib
  # The same library again for chips since about 2019. Their instructions transcribe faster (5 s of speech in 1.6 s
  # instead of 2.2 s on a Galaxy Tab S9 FE), but an older chip would crash on them. The app chooses one when it starts
  # (`coreFor` in PhoneApplication.kt).
  # GGML_LLAMAFILE stays off: it saves another 18% on equal cores, but it gives every thread the same share of the
  # work, so the slow cores of a phone would hold up the fast ones.
  # shortcut: chips since about 2022 also have i8mm; add a third library when one of them shows that it is worth 39 MB.
  GGML_CPU_ARM_ARCH=armv8.2-a+dotprod+fp16 cargo ndk -t arm64-v8a -P 29 --link-libcxx-shared -o "$out/android/arm82" \
    build --locked --profile arm82 --config 'profile.arm82.inherits="release"' -p hushpen-mobile --lib
  mv "$out/android/arm82/arm64-v8a/libhushpen_mobile.so" "$out/android/jniLibs/arm64-v8a/libhushpen_mobile_arm82.so"
  voice_runtime
  speakers_runtime
  neutts_runtime
}

ios() {
  ios_setup
  export IPHONEOS_DEPLOYMENT_TARGET=26.0
  for target in aarch64-apple-ios aarch64-apple-ios-sim; do
    local sdk=iphoneos
    [[ $target != *-sim ]] || sdk=iphonesimulator
    SDKROOT=$(xcrun --sdk "$sdk" --show-sdk-path) \
      cargo build --locked --release -p hushpen-mobile --lib --target "$target"
  done
  local headers=$out/ios/headers
  mkdir -p "$headers"
  cp "$out/bindings/swift/hushpen_mobileFFI.h" "$headers/"
  cp "$out/bindings/swift/module.modulemap" "$headers/"
  rm -rf "$out/ios/HushpenCore.xcframework"
  xcodebuild -create-xcframework \
    -library "$CARGO_TARGET_DIR/aarch64-apple-ios/release/libhushpen_mobile.a" -headers "$headers" \
    -library "$CARGO_TARGET_DIR/aarch64-apple-ios-sim/release/libhushpen_mobile.a" -headers "$headers" \
    -output "$out/ios/HushpenCore.xcframework"
  neutts_framework
}

case "$mode" in
  check) android_setup; ios_setup ;;
  bindings) bindings ;;
  android) android; bindings ;;
  ios) bindings; ios ;;
  all) android; bindings; ios ;;
esac
echo "Mobile core output: $out"
