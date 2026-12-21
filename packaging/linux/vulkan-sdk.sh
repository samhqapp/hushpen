#!/usr/bin/env bash
# Ubuntu 22.04 lacks glslc. Only the x64 workers build Vulkan shaders.
set -euo pipefail
[[ $(uname -m) == x86_64 ]] || exit 0
version=1.4.321.1
archive="vulkansdk-linux-x86_64-$version.tar.xz"
cd "$RUNNER_TEMP"
curl --fail --location --retry 3 -o "$archive" "https://sdk.lunarg.com/sdk/download/$version/linux/$archive"
echo "f22a3625bd4d7a32e7a0d926ace16d5278c149e938dac63cecc00537626cbf73  $archive" | sha256sum -c -
tar -xf "$archive" "$version/x86_64"
sdk="$RUNNER_TEMP/$version/x86_64"
"$sdk/bin/glslc" --version
echo "VULKAN_SDK=$sdk" >> "$GITHUB_ENV"
echo "$sdk/bin" >> "$GITHUB_PATH"
