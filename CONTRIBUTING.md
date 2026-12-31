# Contributing to Spacetime

Thanks for your interest in Spacetime. This guide covers dev setup, how the code
is organized, and the project values that shape how we review changes.

## Prerequisites

- **Rust** — pinned by [`rust-toolchain.toml`](rust-toolchain.toml); `rustup`
  installs the right version automatically on first build.
- **Node.js 20+** — for the `src-ui` frontend.
- **CMake and a C/C++ toolchain** — for the call's codecs (Opus, OpenH264) and the
  optional bundled FFmpeg. On macOS,
  `xcode-select --install`. Nothing else FFmpeg-related is assumed installed.

You do **not** need a system FFmpeg: the video features link a bundled build
produced by `cargo xtask vendor-ffmpeg`. If you'd rather use an FFmpeg you
already have, see [Working on the video path](#working-on-the-video-path).

## Building and testing

Build the interface first, and again whenever it changes. `tauri/custom-protocol` puts it
inside the app; without that, the app expects a development server, which
`cargo xtask dev` runs for you:

```sh
(cd src-ui && npm ci && npm run build)
```

The default build is **audio-only** and needs no FFmpeg:

```sh
cargo test                       # workspace tests (see note on the app crate)
cargo run -p spacetime-app --features tauri/custom-protocol       # audio recording + call
```

Enable **video** (camera capture + H.264/fMP4 encode) by building the encoder
helper against the bundled FFmpeg. The app finds it beside itself and uses it:

```sh
cargo xtask vendor-ffmpeg                        # build third_party/ffmpeg (once)
cargo build -p spacetime-encoder
cargo run -p spacetime-app --features tauri/custom-protocol
```

If building the encoder fails with errors like ``no field `pb` on type
`AVFormatContext` ``, your system clang is too new for the pinned `bindgen`
(seen with clang 23; 18 works). Point `LIBCLANG_PATH` at the directory holding an
older `libclang.so`, then run `cargo clean -p rusty_ffmpeg` and rebuild.

### Working on the video path

The encoder has real tests — they encode synthetic frames and demux/decode the
result — so you can iterate on it without a camera, and without vendoring
FFmpeg if you already have one installed. `FFMPEG_PKG_CONFIG_PATH` (set to the
vendored build by `.cargo/config.toml`) is what selects the FFmpeg to link, and
an environment variable overrides it. Match the ABI feature to that FFmpeg's
major version — `ffmpeg7` for 7.x (what `vendor-ffmpeg` builds), `ffmpeg6` for
6.x:

```sh
# Vendored FFmpeg 7 (nothing to override):
cargo test -p spacetime-encode --features camera,ffmpeg7

# System FFmpeg 6 — e.g. Ubuntu's libav*-dev packages, which is what CI uses:
FFMPEG_PKG_CONFIG_PATH=/usr/lib/x86_64-linux-gnu/pkgconfig \
  cargo test -p spacetime-encode --features camera,ffmpeg6
```

The app itself has no video feature and links no FFmpeg — see
[ARCHITECTURE.md](ARCHITECTURE.md) for why. Camera capture runs in the
`spacetime-encoder` helper, which the app looks for beside itself at runtime, so
building that helper is what turns a local build into a video build:

```sh
# Against the vendored FFmpeg 7:
cargo build -p spacetime-encoder
# Or against a distribution's 6.x:
FFMPEG_PKG_CONFIG_PATH=/usr/lib/x86_64-linux-gnu/pkgconfig \
  cargo build -p spacetime-encoder --no-default-features --features ffmpeg6

cargo run -p spacetime-app --features tauri/custom-protocol   # finds the helper in target/debug
```

The helper takes `--synthetic` (or `SPACETIME_ENCODER_SYNTHETIC=1`) to generate
a test pattern instead of opening a camera. Point `SPACETIME_ENCODER` at a built
helper and `cargo test -p spacetime-session` runs whole sessions with video too.
On a slow machine, `SPACETIME_ENCODER_PATTERN=1280x720@10` asks for fewer pictures.

The round-trip tests skip themselves when the linked FFmpeg has no usable H.264
encoder (an LGPL build with no hardware encoder available). Set
`SPACETIME_REQUIRE_H264=1` — as CI does — to turn that skip into a failure.

Run two participants side by side, with generated sound and pictures:

```sh
cargo xtask dev          # offline, no devices touched
cargo xtask dev --real   # your devices and the real network
```

These variables configure any copy of the app:

| Variable | Effect |
|---|---|
| `SPACETIME_DIR` | Save recordings here instead of `~/Spacetime` |
| `SPACETIME_SYNTHETIC=1` | Generated tone and test pattern instead of devices |
| `SPACETIME_LOCAL=1` | Connect on this machine only: no relays, no discovery |
| `SPACETIME_ENCODER` | Path to the encoder helper |

Without the system libraries the app needs (a webview, and ALSA on Linux), you can
still run everything else:

```sh
cargo test --workspace --exclude spacetime-app --exclude spacetime-encoder \
           --exclude spacetime-session
cargo test -p spacetime-session --no-default-features
```

One test uses the public network, and only runs on request:
`cargo test -p spacetime-session -- --ignored`.

### Android

Needs JDK 21, the Android SDK (platform 36, build-tools 36.1) and NDK r29, plus
`rustup target add aarch64-linux-android`:

```sh
export JAVA_HOME=… ANDROID_HOME=… NDK_HOME=$ANDROID_HOME/ndk/29.0.14206865
cargo xtask android             # prints where the APK is
cargo xtask android --install   # and installs it over USB; needs adb
```

Google publishes these tools for x86-64 only. On ARM Linux, run
`scripts/android-on-arm-linux.sh` once first; it explains what it needs.

The APK is signed with your machine's debug key, which is enough for your own
phone. Phones have no helper process: `PhoneCamera.kt` supplies the camera and
hardware H.264, and `spacetime-session` writes the MP4 itself (`fmp4.rs`).

For every pull request, `.github/workflows/android.yml` builds the APK and records
a session with it in an emulator. `scripts/open-on-android.sh <apk>` does the same
with whatever `adb` is connected to.

### iPhone

Building needs a Mac with Xcode, so `.github/workflows/ios.yml` does it for every
pull request, and tries the app in a simulator. On a Mac, with
`cargo install tauri-cli`, from `crates/spacetime-app`:

```sh
../../scripts/iphone-project.sh                                       # once
cargo tauri ios dev                                                   # in a simulator
cargo test -p spacetime-app --lib --target aarch64-apple-ios-sim      # see ios.rs
```

`ios/phone.m` supplies the camera and hardware H.264, as `PhoneCamera.kt` does on
Android. The `spacetime-iphone` artifact is an Xcode project with the app already
compiled inside, to install from a Mac with only Xcode. Running the workflow by hand with `upload` sends a build to TestFlight;
the secrets it needs are listed at its top.

CI runs one more job on top of these: the FFmpeg-backed half of
`spacetime-encode`, built against Ubuntu's system FFmpeg (see above). Without
it, the encoder and camera source would never be compiled by CI at all — the
crate's default features leave both out.

## Code map

See [ARCHITECTURE.md](ARCHITECTURE.md) for the full design. In short: `core`
holds the dependency-free data model and state machine; `capture`/`encode`/
`storage` are the media pieces; `record` orchestrates them; `wormhole` is the
peer connection layer; `mix` is the live call's sound and picture; `session`
ties it all into one studio; `app` + `src-ui` are the Tauri shell.

## Releasing

`.github/workflows/release.yml` builds installers for macOS (Apple Silicon and
Intel), Linux (PC and ARM) and Windows. Push a `v*` tag to publish a **draft** release with
the installers attached; run the workflow by hand to build them without
publishing anything.

Each platform builds its own FFmpeg from source (cached until the pinned
version changes) along with the `spacetime-encoder` helper, stages both with
`cargo xtask stage-bundle`, and bundles them into the installer — the app ships
with FFmpeg so users install nothing. An installer built without the helper is
simply an audio-only one; the app records audio and says so in the log. Dynamic linking is deliberate: the bundled build is LGPL, and
that license requires users be able to replace the libraries. The vendored
build is `--disable-static`, so there is nothing to link statically against,
and the workflow sets `FFMPEG_LINK_MODE=dynamic` so that stays true even
against an FFmpeg that does ship static archives — a distribution one, say,
which is what you get building locally against `libavcodec-dev`.

Before packaging, every platform runs the encoder round-trip tests against the
FFmpeg it just built, with `SPACETIME_REQUIRE_H264=1`. An LGPL FFmpeg has no
libx264, so each platform depends on a different encoder being present —
VideoToolbox on macOS, Media Foundation on Windows, OpenH264 on Linux — and
that gate is what stops a release whose FFmpeg cannot encode anything from
being published at all.

Afterwards `scripts/try-package.sh` takes the finished packages
apart, records whole sessions with the helper inside, and opens the app. Pictures of
it are in the run's `tried-…` artifacts.

### Updates

Installed copies look at `site/updates/` on the website when they open and once a
day, and offer what they find. To put out a new version:

1. Raise `version` in `crates/spacetime-app/tauri.conf.json`. A copy only takes a
   higher one than its own, and Android's version code comes from it too.
2. Build and publish the release.
3. Run `scripts/announce-update.sh <tag> <folder>` with the published files and
   their `.sig`s, and merge what it writes. That tells everyone.

Computers only accept files signed with the key in the `TAURI_SIGNING_PRIVATE_KEY`
secret; its public half is in `tauri.conf.json`. **Without that key, installed copies can
never update themselves again**, so keep a copy somewhere safe. Android checks the
APK against the list and only installs one signed with the same key as before.

Releases are otherwise **unsigned**. macOS blocks the app until it's allowed in System Settings,
under Privacy & Security, and Windows shows a SmartScreen warning. Signing is a matter of
adding the certificates as repository secrets and the corresponding steps to
the workflow.

## MSRV policy

The minimum supported Rust version is pinned in `rust-toolchain.toml` (currently
**1.91**, set by iroh's requirement). Bump it only when a dependency forces it,
and in its own commit.

## Project values

- **Sad-path first.** The interesting cases in this category are the failures: a
  dropped peer, a truncated chunk, a duplicated or out-of-order delivery, a
  mid-recording disconnect. Prefer changes that make the sad path explicit and
  tested over ones that only handle the happy path. New logic that can be wrong
  should come with a test that would catch it being wrong.
- **Local-first, always.** Never make a participant's own recording depend on
  the network or the host. Transfer accumulates copies; it is never the only
  copy.
- **Raw in, raw out.** No processing is applied to recorded files. Capture hands
  off raw device data; FFmpeg is used only for encode/mux, never capture.
- **No cloud by default.** No hosted storage, no accounts, no telemetry, no
  rendezvous servers. Features that would require one need a very good reason.

## Before you open a PR

```sh
cargo fmt --all
cargo clippy -p spacetime-core -p spacetime-capture -p spacetime-storage -p spacetime-identity \
             -p spacetime-record -p spacetime-encode -- -D warnings
cargo clippy -p spacetime-wormhole --no-default-features -- -D warnings
# frontend
cd src-ui && npx tsc -p tsconfig.app.json --noEmit && npx eslint src && npm run build
```

Keep commits focused and message them by intent. CI runs the above on every
push; a green run is the bar for review.
