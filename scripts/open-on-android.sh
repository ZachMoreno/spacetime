#!/usr/bin/env bash
# Whether an APK opens on the connected phone or emulator, twice, and stays open.
# Leaves what it looked like and logged in opened/.
set -euo pipefail
apk=$1
app=com.spacetime.app
mkdir -p opened
adb install -r "$apk"
for permission in CAMERA RECORD_AUDIO POST_NOTIFICATIONS; do
  adb shell pm grant $app android.permission.$permission
done
for time in 1 2; do
  adb shell am force-stop $app
  adb logcat -c
  adb shell am start -W -n $app/.MainActivity
  sleep 5
  first=$(adb shell pidof $app || true)
  sleep 25
  last=$(adb shell pidof $app || true)
  adb exec-out screencap -p > opened/$time.png
  adb logcat -d > opened/$time.log
  if [ -z "$first" ] || [ "$first" != "$last" ] || grep -qE "Fatal signal|FATAL EXCEPTION.*" opened/$time.log; then
    grep -E "Fatal signal|FATAL|panicked|Abort message|spacetime|RustStd|DEBUG" opened/$time.log | tail -60
    echo "It closed by itself (process '$first', then '$last')." >&2
    exit 1
  fi
done
echo "It opened both times."
