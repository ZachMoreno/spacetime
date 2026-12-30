#!/usr/bin/env bash
# Try the packages in target/ the way someone who downloaded them would, with
# the FFmpeg they were built with out of reach. Leaves pictures in tried/.
set -euo pipefail
cd "$(dirname "$0")/.."
out=$PWD/tried
rm -rf "$out"
mkdir -p "$out"
# By its real name: macOS keeps these behind a symlink, and an app opened through
# one can't find what it was packaged with.
work=$(cd "$(mktemp -d)" && pwd -P)

mv third_party/ffmpeg third_party/ffmpeg-away
trap 'mv third_party/ffmpeg-away third_party/ffmpeg' EXIT

# Whole sessions, recorded with a packaged helper.
sessions() {
  echo "== sessions with $1"
  "$1" list
  # Optimised, as the app is, one session at a time, and with fewer pictures.
  # Three people's video, both ways, is too much for the smallest of these machines.
  SPACETIME_ENCODER=$1 SPACETIME_ENCODER_PATTERN=1280x720@10 cargo test --release -p spacetime-session --test studio -- --test-threads=1
}

helper_runs() {
  if [ "${OS:-}" = Windows_NT ]; then
    tasklist | grep -i spacetime-encoder
  else
    pgrep -fl spacetime-encoder
  fi
}

# Whether an app is still running after a while, has found its video helper, and
# what it shows. There are no cameras here, so it's given a made-up one.
opens() {
  local name=$1 picture=$2
  shift 2
  echo "== opening $name"
  SPACETIME_DIR=$work/recordings SPACETIME_SYNTHETIC=1 "$@" >"$out/$name.log" 2>&1 &
  local app=$!
  sleep 15
  $picture "$out/$name.png" || echo "no picture"
  local video=yes
  helper_runs || video=no
  if ! kill "$app" 2>/dev/null; then
    cat "$out/$name.log"
    echo "$name closed by itself" >&2
    return 1
  fi
  wait "$app" 2>/dev/null || true
  if [ $video = no ]; then
    cat "$out/$name.log"
    echo "$name has no video" >&2
    return 1
  fi
}

if [ "$(uname)" = Darwin ]; then
  hdiutil attach -nobrowse -mountpoint "$work/disk" target/*/release/bundle/dmg/*.dmg <<<Y >/dev/null
  cp -R "$work/disk/Spacetime.app" "$work/"
  hdiutil detach "$work/disk" >/dev/null
  app=$work/Spacetime.app
  codesign --verify --deep --strict --verbose=2 "$app"
  plutil -p "$app/Contents/Info.plist" | grep UsageDescription
  # Everything has to run on the oldest macOS the app claims to.
  oldest=$(plutil -extract LSMinimumSystemVersion raw "$app/Contents/Info.plist")
  for file in "$app"/Contents/MacOS/* "$app"/Contents/Resources/{*.dylib,spacetime-encoder}; do
    needs=$(vtool -show-build "$file" | awk '/minos|^ *version/ { print $2; exit }')
    echo "$(basename "$file") needs macOS $needs"
    if [ "$(printf '%s\n' "$needs" "$oldest" | sort -V | tail -1)" != "$oldest" ]; then
      echo "but the app says $oldest is enough" >&2
      exit 1
    fi
  done
  sessions "$app/Contents/Resources/spacetime-encoder"
  opens app "screencapture -x" "$app/Contents/MacOS/spacetime-app"
elif [ "${OS:-}" = Windows_NT ]; then
  # Git's own `link` comes first here; Rust needs the one beside the compiler.
  PATH=$(dirname "$(command -v cl)"):$PATH
  MSYS_NO_PATHCONV=1 "$(ls target/release/bundle/nsis/*-setup.exe)" /S
  app=$(cygpath "$LOCALAPPDATA")/Spacetime
  ls "$app"
  sessions "$(cygpath -m "$app")/spacetime-encoder.exe"
  picture() {
    powershell -Command "
      Add-Type -AssemblyName System.Windows.Forms, System.Drawing
      \$size = [Windows.Forms.Screen]::PrimaryScreen.Bounds
      \$shot = New-Object Drawing.Bitmap \$size.Width, \$size.Height
      [Drawing.Graphics]::FromImage(\$shot).CopyFromScreen(0, 0, 0, 0, \$shot.Size)
      \$shot.Save('$(cygpath -w "$1")')"
  }
  # Whatever is open already would be in the way.
  powershell -Command "(New-Object -ComObject Shell.Application).MinimizeAll()"
  opens app picture "$app/spacetime-app.exe"
else
  dpkg-deb -x target/release/bundle/deb/*.deb "$work/deb"
  image=$(ls "$PWD"/target/release/bundle/appimage/*.AppImage)
  (cd "$work" && "$image" --appimage-extract >/dev/null)
  sessions "$(find "$work/deb" -name spacetime-encoder)"
  "$(find "$work/squashfs-root" -name spacetime-encoder)" list
  export DISPLAY=:99
  Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
  screen=$!
  sleep 2
  opens deb "import -window root" "$(find "$work/deb/usr/bin" -type f)"
  opens appimage "import -window root" "$work/squashfs-root/AppRun"
  kill $screen
fi
