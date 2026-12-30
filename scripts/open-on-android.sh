#!/usr/bin/env bash
# Whether an APK opens on the connected phone or emulator, twice, stays open, and
# records a session.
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

# Record a session with nobody else in it.
tap() {
  local at
  for _ in 1 2 3 4 5 6; do
    adb shell uiautomator dump /sdcard/ui.xml >/dev/null 2>&1 || true
    adb exec-out cat /sdcard/ui.xml > opened/ui.xml || true
    at=$(python3 - "$1" <<'PY'
import re, sys
import xml.etree.ElementTree as ET
try:
    nodes = list(ET.parse("opened/ui.xml").iter("node"))
except Exception:
    sys.exit()
for node in nodes:
    says = node.get("text") or node.get("content-desc") or ""
    if (sys.argv[1] == "<field>" and node.get("class") == "android.widget.EditText") or says == sys.argv[1]:
        l, t, r, b = map(int, re.findall(r"\d+", node.get("bounds")))
        if r > l and b > t:
            print((l + r) // 2, (t + b) // 2)
            break
PY
)
    if [ -n "$at" ]; then
      echo "tapping $1 at $at"
      adb shell input tap $at
      return
    fi
    sleep 2
  done
  echo "can't find $1; there is:" >&2
  grep -oE '(text|content-desc)="[^"]+"' opened/ui.xml >&2 || true
  adb exec-out screencap -p > opened/lost.png
  exit 1
}
shows() { adb exec-out screencap -p > "opened/$1.png"; }
tap "<field>"
sleep 1
adb shell input text Ana
sleep 1
adb shell input keyevent 111
sleep 1
tap "Start a session"
sleep 6
shows session
tap "Record everyone"
sleep 12
shows recording
tap "Stop recording"
sleep 6
shows recorded
adb logcat -d > opened/session.log
adb shell find /sdcard/Android/data/$app/files -type f -size +0 -exec ls -l {} + | tee opened/files.txt
[ "$(adb shell pidof $app)" = "$last" ] || { echo "It closed during the session." >&2; exit 1; }
grep -q "\.wav" opened/files.txt && grep -q "\.mp4" opened/files.txt
echo "It recorded."
