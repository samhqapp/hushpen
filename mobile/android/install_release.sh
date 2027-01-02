#!/usr/bin/env bash
# Install a signed release with the ART profile Gradle built for this device.
# Usage: bash install_release.sh <device serial> <path to signed release APK>
set -euo pipefail
serial=${1:?Give the device serial from adb devices.}
apk=${2:?Give the signed APK in the release output directory.}
dir=$(dirname "$apk")
metadata="$dir/output-metadata.json"
if [[ ! -f "$apk" || ! -f "$metadata" ]]; then
    echo "Keep the signed APK beside Gradle's output-metadata.json and baselineProfiles directory." >&2
    exit 1
fi
sdk=$(adb -s "$serial" shell getprop ro.build.version.sdk | tr -d '\r')
profile=$(jq -er --argjson sdk "$sdk" '
    select(.applicationId == "com.mandalsuraj.hushpen" and .variantName == "release")
    | [.baselineProfiles[] | select(.minApi <= $sdk and .maxApi >= $sdk) | .baselineProfiles[]]
    | if length == 1 then .[0] else error("Expected one release profile for this Android version") end
' "$metadata")
if [[ ! -f "$dir/$profile" ]]; then
    echo "Missing $profile. Rebuild the release and keep its matching profile." >&2
    exit 1
fi

# Android pairs the two files by basename.
if [[ $(basename "$apk" .apk) != "$(basename "$profile" .dm)" ]]; then
    echo "Keep Gradle's original APK name so Android can match it to $profile." >&2
    exit 1
fi
adb -s "$serial" install-multiple --no-incremental -r "$apk" "$dir/$profile"
