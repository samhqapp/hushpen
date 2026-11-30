#!/usr/bin/env bash
set -euo pipefail

clang=${1:?Pass the Android x86-64 API 29 Clang driver.}
probe=${CARGO_TARGET_DIR:?Set CARGO_TARGET_DIR to an absolute path.}/android-x86-link-check
mkdir -p "$probe/src"
cd "$(dirname "$0")/../.."

cat >"$probe/Cargo.toml" <<'TOML'
[package]
name = "android-x86-link-check"
version = "0.0.0"
edition = "2024"
[lib]
crate-type = ["cdylib"]
[workspace]
TOML
cat >"$probe/src/lib.rs" <<'RUST'
unsafe extern "C" {
    fn supports_avx2() -> core::ffi::c_int;
}
#[unsafe(no_mangle)]
pub extern "C" fn check_cpu_features() -> core::ffi::c_int {
    unsafe { supports_avx2() }
}
RUST
printf '%s\n' 'int supports_avx2(void) { __builtin_cpu_init(); return __builtin_cpu_supports("avx2"); }' |
    "$clang" -x c -fPIC -c - -o "$probe/cpu.o"

export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER=$clang
if ! cargo rustc --offline --manifest-path "$probe/Cargo.toml" --target x86_64-linux-android --lib -- \
    -C "link-arg=$probe/cpu.o"; then
    echo "Android x86-64 CPU detection needs the NDK default linker libraries. Check .cargo/config.toml." >&2
    exit 1
fi
