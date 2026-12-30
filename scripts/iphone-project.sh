#!/bin/bash
# Generates the Xcode project, in crates/spacetime-app/gen/apple, with our icon.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root/crates/spacetime-app"
cargo tauri ios init --ci "$@"

# Ours, but square: iOS rounds the corners itself and allows no transparency.
work=$(mktemp -d)
sed 's/ rx="[^"]*"//' "$root/docs/assets/spacetime-icon.svg" > "$work/icon.svg"
cargo tauri icon "$work/icon.svg" --output "$work/icons" --ios-color '#11181d'
icons=gen/apple/Assets.xcassets/AppIcon.appiconset
for icon in "$icons"/*.png; do
  cp "$work/icons/ios/$(basename "$icon")" "$icon"
done
