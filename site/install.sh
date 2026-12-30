#!/bin/sh
# Installs Spacetime for you alone, or updates it:
#   curl -fsSL https://zachmoreno.github.io/spacetime/install.sh | sh
# Takes it off again, keeping your recordings:
#   curl -fsSL https://zachmoreno.github.io/spacetime/install.sh | sh -s -- --uninstall
set -eu

bin="$HOME/.local/bin"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
app="$bin/spacetime.AppImage"
entry="$data/applications/spacetime-app.desktop"
icon="$data/icons/hicolor/512x512/apps/spacetime-app.png"

say() { printf '%s\n' "$*"; }
fail() { say "$*" >&2; exit 1; }
refresh() { update-desktop-database "$data/applications" 2>/dev/null || true; }

main() {
  if [ "${1:-}" = --uninstall ]; then
    rm -f "$app" "$entry" "$icon"
    refresh
    say "Spacetime is gone. Your recordings are still in $HOME/Spacetime."
    return
  fi

  [ "$(uname -s)" = Linux ] || fail "This is for Linux. For the rest: https://zachmoreno.github.io/spacetime/#get"
  case "$(uname -m)" in
    x86_64 | amd64) arch=x86_64 ;;
    aarch64 | arm64) arch=arm64 ;;
    *) fail "There's no Spacetime for $(uname -m) yet." ;;
  esac
  command -v fusermount3 >/dev/null || command -v fusermount >/dev/null ||
    fail "Spacetime needs FUSE. Install the fuse3 package, then try again."

  # The newest desktop build, and the checksum GitHub took of it.
  releases=$(curl -fsSL "https://api.github.com/repos/ZachMoreno/spacetime/releases?per_page=100") ||
    fail "Couldn't reach GitHub. Try again in a while."
  found=$(printf '%s\n' "$releases" | tr ',' '\n' | awk -F'"' -v file="Spacetime-linux-$arch.AppImage" '
    $2 == "digest" { sum = $4 }
    $2 == "browser_download_url" {
      if ($4 ~ "/desktop-[a-z]*-?[0-9.]+/" file "$") { print $4, sum; exit }
      sum = ""
    }')
  url=${found%% *}
  sum=${found##* }
  [ -n "$url" ] || fail "Couldn't find a download for this computer."
  case "$sum" in sha256:*) ;; *) fail "The download has no checksum, so it can't be checked." ;; esac

  mkdir -p "$bin" "${entry%/*}" "${icon%/*}"
  temp=$(mktemp -d "$bin/.spacetime.XXXXXX")
  trap 'rm -rf "$temp"' EXIT
  trap 'exit 1' INT TERM
  say "Downloading $url"
  curl -fL --progress-bar -o "$temp/app" "$url"
  printf '%s  %s\n' "${sum#sha256:}" "$temp/app" | sha256sum -c - >/dev/null 2>&1 ||
    fail "The download is damaged. Try again."
  chmod +x "$temp/app"
  inside="usr/share/icons/hicolor/256x256@2/apps/spacetime-app.png"
  (cd "$temp" && ./app --appimage-extract "$inside" >/dev/null)
  cp "$temp/squashfs-root/$inside" "$icon"
  # In one go, and without disturbing one that's running.
  mv -f "$temp/app" "$app"

  cat >"$entry" <<END
[Desktop Entry]
Type=Application
Name=Spacetime
Comment=Local-first podcast and interview recorder
Exec="$app"
Icon=$icon
Terminal=false
Categories=AudioVideo;Recorder;
StartupWMClass=spacetime-app
END
  refresh
  say "Spacetime is installed. Find it in your app launcher."
}

# Last, so that half a download does nothing.
main "$@"
