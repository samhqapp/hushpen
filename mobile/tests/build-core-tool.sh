#!/usr/bin/env bash
set -euo pipefail
printf '%s %s\n' "$(basename "$0")" "$*" >> "$BUILD_CORE_TEST_LOG"
case "$(basename "$0")" in
  uname) echo "${BUILD_CORE_TEST_SYSTEM:-Darwin}" ;;
  xcrun) echo "/sdk/$2" ;;
  cargo)
    case "$1" in
      ndk)
        if [[ ${2:-} = --version ]]; then echo "${BUILD_CORE_TEST_NDK_VERSION:-cargo-ndk 4.1.2}"; exit; fi
        [[ $ANDROID_NDK = "$ANDROID_NDK_HOME" ]] || exit 1 # llama.cpp reads the first.
        abis=()
        while (($#)); do
          case "$1" in
            -t) abis+=("$2"); shift ;;
            -o) directory=$2; shift ;;
          esac
          shift
        done
        for abi in "${abis[@]}"; do
          mkdir -p "$directory/$abi"
          echo "for ${GGML_CPU_ARM_ARCH:-any chip}" > "$directory/$abi/libhushpen_mobile.so"
        done
        ;;
      build)
        case "$*" in
          *'--target aarch64-apple-ios-sim') [[ $SDKROOT = /sdk/iphonesimulator ]] || exit 1 ;;
          *'--target aarch64-apple-ios') [[ $SDKROOT = /sdk/iphoneos ]] || exit 1 ;;
        esac
        mkdir -p "$CARGO_TARGET_DIR/debug"
        touch "$CARGO_TARGET_DIR/debug/libhushpen_mobile.dylib"
        ;;
      run)
        while (($#)); do
          case "$1" in
            --language) language=$2; shift ;;
            --out-dir) directory=$2; shift ;;
          esac
          shift
        done
        mkdir -p "$directory"
        if [[ $language = swift ]]; then
          touch "$directory/hushpen_mobileFFI.h" "$directory/hushpen_mobileFFI.modulemap" "$directory/HushpenCore.swift"
        else
          mkdir -p "$directory/com/mandalsuraj/hushpen/core"
          touch "$directory/com/mandalsuraj/hushpen/core/hushpen_mobile.kt"
        fi
        ;;
    esac
    ;;
  git) # The source of transcribe.cpp, and of NeuTTS with its build scripts.
    [[ $1 != init ]] || mkdir -p "${!#}"
    if [[ $1 = init && ${!#} = */neutts ]]; then
      mkdir -p "${!#}/runtime/scripts"
      for script in build_android.sh build_apple.sh; do
        ln -s "$(readlink "$0")" "${!#}/runtime/scripts/$script"
      done
    fi
    ;;
  build_android.sh|build_apple.sh)
    # No use report may be in the library.
    [[ $NEUTTS_TELEMETRY_DEFAULT = -1 && -z ${NEUTTS_TELEMETRY_URL-set} ]] || exit 1
    case "$(basename "$0")" in
      build_android.sh) [[ $ANDROID_NDK = "$ANDROID_NDK_HOME" ]] || exit 1 ;;
      build_apple.sh) [[ -z ${IPHONEOS_DEPLOYMENT_TARGET-} ]] || exit 1 ;; # It also builds tools for the Mac.
    esac
    out=${!#}
    mkdir -p "$out/libs/arm64-v8a" "$out/libs/x86_64" "$out/NeuTTS.xcframework"
    touch "$out/libs/arm64-v8a/libneutts.so" "$out/libs/x86_64/libneutts.so"
    ;;
  cmake)
    [[ $1 != -S ]] || mkdir -p "$4"
    ;;
  clang++)
    while (($#)); do
      [[ $1 != -o ]] || touch "$2"
      shift
    done
    ;;
  xcodebuild)
    [[ ${SDKROOT:-} != /sdk/iphoneos && ${SDKROOT:-} != /sdk/iphonesimulator ]] || exit 1
    ;;
esac
