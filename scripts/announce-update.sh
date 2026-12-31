#!/usr/bin/env bash
# Write site/updates/, where installed copies look for newer versions.
#
#   scripts/announce-update.sh <release tag> <folder>
#
# <folder> has the release's files, named as they are there, and the .sig made
# with each. Only what's in it is announced: computers, Android, or both.
# Publish the release first: merging what this writes is what tells everyone.
set -euo pipefail
tag=$1
from=$(cd "$2" && pwd)
cd "$(dirname "$0")/.."
version=$(jq -er .version crates/spacetime-app/tauri.conf.json)
base=https://github.com/ZachMoreno/spacetime/releases/download/$tag
mkdir -p site/updates
announced=0

published() {
  curl -sfIL -o /dev/null "$base/$1" || { echo "$base/$1 isn't there" >&2; exit 1; }
}

list='{}'
while read -r system file; do
  [ -e "$from/$file" ] || continue
  published "$file"
  list=$(jq --arg system "$system" --arg url "$base/$file" --arg signature "$(cat "$from/$file.sig")" \
    '.[$system] = {url: $url, signature: $signature}' <<<"$list")
done <<'FILES'
darwin-aarch64 Spacetime-mac-apple-silicon.app.tar.gz
darwin-x86_64 Spacetime-mac-intel.app.tar.gz
linux-x86_64 Spacetime-linux-x86_64.AppImage
linux-aarch64 Spacetime-linux-arm64.AppImage
windows-x86_64 Spacetime-windows-x86_64.exe
FILES
if [ "$list" != '{}' ]; then
  # A system left out would only see errors.
  [ "$(jq length <<<"$list")" = 5 ] || { echo "not every computer's file is in $from" >&2; exit 1; }
  jq -n --arg version "$version" --argjson platforms "$list" \
    '{version: $version, platforms: $platforms}' >site/updates/desktop.json
  announced=1
fi

apk=spacetime-android-arm64.apk
if [ -e "$from/$apk" ]; then
  published "$apk"
  sha=$(sha256sum "$from/$apk" | cut -d' ' -f1)
  jq -n --arg version "$version" --arg url "$base/$apk" --arg sha256 "$sha" \
    '{version: $version, url: $url, sha256: $sha256}' >site/updates/android.json
  announced=1
fi
[ $announced = 1 ] || { echo "nothing to announce in $from" >&2; exit 1; }
