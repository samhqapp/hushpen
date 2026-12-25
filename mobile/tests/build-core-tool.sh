#!/usr/bin/env bash
set -euo pipefail
printf '%s %s\n' "$(basename "$0")" "$*" >> "$BUILD_CORE_TEST_LOG"
case "$(basename "$0")" in
  uname) echo Darwin ;;
  xcrun) echo "/sdk/$2" ;;
  cargo)
    case "$1" in
      ndk)
        if [[ ${2:-} = --version ]]; then echo "${BUILD_CORE_TEST_NDK_VERSION:-cargo-ndk 4.1.2}"; exit; fi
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
          *'--target aarch64-apple-ios-sim') [[ $SDKROOT = /sdk/iphonesimulator ]] ;;
          *'--target aarch64-apple-ios') [[ $SDKROOT = /sdk/iphoneos ]] ;;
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
  git) # The source of transcribe.cpp.
    [[ $1 != init ]] || mkdir -p "${!#}"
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
    [[ ${SDKROOT:-} != /sdk/iphoneos && ${SDKROOT:-} != /sdk/iphonesimulator ]]
    ;;
esac
