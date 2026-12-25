#!/usr/bin/env bash
# Runs the device tests on the running emulator, one class after the other. It installs the debug app new, adds the
# speech model and the spoken clip, and removes the old app with all its data. So it refuses a real phone.
# Build first: ./gradlew assembleDebug assembleDebugAndroidTest
# Usage: device_tests.sh <ggml-base-q5_1.bin> [<full class name>[#<test>]]...
set -euo pipefail
cd "$(dirname "$0")"

model=${1:?Give the path of ggml-base-q5_1.bin. Its address and checksum are in assets/models.json.}
shift
[[ $(adb get-serialno) == emulator-* ]] || { echo "These tests delete the app's data. Run them on an emulator." >&2; exit 1; }
apk=${HUSHPEN_ANDROID_BUILD_DIR:?Set it to the folder of the Gradle output.}/app/outputs/apk
report=$HUSHPEN_ANDROID_BUILD_DIR/device-tests/android-$(adb shell getprop ro.build.version.release | tr -d '\r')
app=com.mandalsuraj.hushpen

put() { # <file here> <path in the app's folder>
  adb push "$1" /data/local/tmp/fixture >/dev/null
  adb shell "run-as $app mkdir -p $(dirname "$2"); cat /data/local/tmp/fixture | run-as $app sh -c 'cat > $2'"
}

adb uninstall "$app" >/dev/null 2>&1 || true
adb install -g "$apk/debug/app-debug.apk"
adb install -r -g "$apk/androidTest/debug/app-debug-androidTest.apk"
put "$model" files/hushpen/models/whisper/ggml-base-q5_1.bin
put ../../crates/hushpen-engine/tests/fixtures/speech-short.wav files/ime-test.wav
adb shell "settings put secure show_ime_with_hard_keyboard 1; settings put system screen_off_timeout 1800000
  settings put secure immersive_mode_confirmations confirmed; settings put global hide_error_dialogs 1; wm dismiss-keyguard"

mkdir -p "$report"
[[ $# -gt 0 ]] || set -- $(find app/src/androidTest -name '*Test.kt' | sed 's|.*/java/||; s|\.kt$||; s|/|.|g' | sort)
failed=0
for class; do
  adb logcat -c || true
  adb shell am instrument -w -e class "$class" "$app.test/androidx.test.runner.AndroidJUnitRunner" | tee "$report/$class.txt"
  if ! grep -q '^OK (' "$report/$class.txt"; then
    failed=1
    adb logcat -d > "$report/$class.log"
    adb exec-out screencap -p > "$report/$class.png" || true
  fi
done
grep -H -E '^(OK \(|Tests run:)|crashed' "$report"/*.txt | sed 's|.*/||'
exit $failed
