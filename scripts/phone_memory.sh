#!/bin/sh
# From a checkout with prepared device tests, run inside the device reservation.
# sh scripts/phone_memory.sh android SERIAL
# sh scripts/phone_memory.sh ios UDID /path/to/device.xctestrun
set -eu
case "$1" in
    android)
        package=com.mandalsuraj.hushpen
        start=$(adb -s "$2" shell "date '+%m-%d %T.000'" | tr -d '\r')
        result=$(timeout 1140 adb -s "$2" shell am instrument -w -e timeout_msec 1080000 \
            -e speechMemory true -e class "$package.PhoneModelsTest#speechMemory" \
            "$package.test/androidx.test.runner.AndroidJUnitRunner")
        printf '%s\n' "$result"
        adb -s "$2" logcat -d -T "$start" -s SpeechMemory:I
        printf '%s\n' "$result" | grep -q 'OK (1 test)'
        ;;
    ios)
        TEST_RUNNER_HUSHPEN_SPEECH_MEMORY=1 timeout 1140 xcodebuild test-without-building \
            -xctestrun "$3" -destination "platform=iOS,id=$2" \
            -only-testing:HushpenTests/PhoneMeasurements/testSpeechMemory \
            -test-timeouts-enabled YES -maximum-test-execution-time-allowance 1080
        ;;
    *) echo "Expected android SERIAL or ios UDID XCTESTRUN" >&2; exit 2 ;;
esac
