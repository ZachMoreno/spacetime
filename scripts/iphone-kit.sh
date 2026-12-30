#!/bin/bash
# After `cargo tauri ios build --no-sign`, packs the Xcode project with the
# compiled app inside, for installing on an iPhone from a Mac that has nothing
# but Xcode. Leaves spacetime-iphone.zip in the root.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
kit="$work/Spacetime for iPhone"

cp -R "$root/crates/spacetime-app/gen/apple" "$kit"
cd "$kit"
test -f Externals/arm64/release/libapp.a
rm -rf build ./*.xcodeproj Externals/arm64/debug Externals/x86_64
# Pressing Run builds the debug configuration. Give it the same library.
ln -s release Externals/arm64/debug
# The library is already built, so don't try to build it again. The source isn't
# here to list. And Info.plist is complete already: made afresh from the spec, it
# would lack what Info.ios.plist adds.
ruby -ryaml -e '
  spec = YAML.load_file("project.yml")
  spec["targets"].each_value do |target|
    target.delete("preBuildScripts")
    # Listed as a source, the library would be copied into the app as well as linked.
    target["sources"].reject! { |source| source["path"] == "Externals" }
    base = target["settings"]["base"]
    base["INFOPLIST_FILE"] = target.delete("info")["path"]
    base["CODE_SIGN_ENTITLEMENTS"] = target.delete("entitlements")["path"]
  end
  spec.delete("fileGroups")
  File.write("project.yml", spec.to_yaml)'
xcodegen generate --spec project.yml
cat > "READ ME.txt" <<'END'
Spacetime for iPhone, preview

You need a Mac with Xcode, an iPhone and a cable.

1. On the iPhone, connect the cable and tap Trust. If Settings > Privacy &
   Security has a Developer Mode switch, turn it on and restart. If it isn't
   there, it appears once Xcode has seen the phone.
2. Open the .xcodeproj file in this folder.
3. In Xcode, click the project at the top of the left column, then the target,
   then Signing & Capabilities. Tick "Automatically manage signing" and choose
   your team. If Xcode says the bundle identifier isn't available, change it to
   anything of your own.
4. Choose your iPhone at the top of the window, and press Run.
5. Allow the microphone, camera and local network when the app asks.

Recordings are in the Files app, under On My iPhone > Spacetime.
END

# Prove that the copy works alone, away from the source.
project=$(ls -d ./*.xcodeproj)
scheme=$(xcodebuild -list -json -project "$project" | ruby -rjson -e 'puts JSON.parse(STDIN.read)["project"]["schemes"][0]')
xcodebuild -quiet -project "$project" -scheme "$scheme" -configuration debug \
  -destination generic/platform=iOS -derivedDataPath "$work/derived" \
  CODE_SIGNING_ALLOWED=NO build
app=$(find "$work/derived" -name '*.app' -type d | head -1)
# iOS kills an app that asks for these without saying why.
for key in NSCameraUsageDescription NSMicrophoneUsageDescription UIBackgroundModes UIApplicationSceneManifest; do
  plutil -extract "$key" xml1 -o - "$app/Info.plist" > /dev/null
done
# The SDK checks the static role configuration, not just the manifest or a runtime delegate.
test "$(plutil -extract UIApplicationSceneManifest.UISceneConfigurations.UIWindowSceneSessionRoleApplication.0.UISceneDelegateClassName raw "$app/Info.plist")" = TaoSceneDelegate
test "$(plutil -extract UIApplicationSceneManifest.UIApplicationSupportsMultipleScenes raw "$app/Info.plist")" = false
plutil -p "$app/Info.plist"
test ! -e "$app/libapp.a"
# The app's own code is tens of megabytes, so it can't be missing.
test "$(find "$app" -type f -size +5M | wc -l)" -ge 1
cd "$work"
rm -f "$root/spacetime-iphone.zip"
zip -qry "$root/spacetime-iphone.zip" "$(basename "$kit")"
ls -lh "$root/spacetime-iphone.zip"
