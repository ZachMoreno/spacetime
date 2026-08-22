# Contributing to Spacetime

Thanks for your interest in Spacetime. This guide covers dev setup, how the code
is organized, and the project values that shape how we review changes.

## Prerequisites

- **Rust** — pinned by [`rust-toolchain.toml`](rust-toolchain.toml); `rustup`
  installs the right version automatically on first build.
- **Node.js 20+** — for the `src-ui` frontend.
- **A C toolchain** — for the optional bundled FFmpeg. On macOS,
  `xcode-select --install`. Nothing else FFmpeg-related is assumed installed.

You do **not** need a system FFmpeg: the video features link a bundled build
produced by `cargo xtask vendor-ffmpeg`. If you'd rather use an FFmpeg you
already have, see [Working on the video path](#working-on-the-video-path).

## Building and testing

The default build is **audio-only** and needs no FFmpeg:

```sh
cargo test                       # workspace tests (see note on the app crate)
cargo run -p spacetime-app       # audio recording + call
```

Enable **video** (camera capture + H.264/fMP4 encode) with the bundled FFmpeg:

```sh
cargo xtask vendor-ffmpeg                        # build third_party/ffmpeg (once)
cargo run -p spacetime-app --features video
```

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

The app has the same pair: `--features video` links the vendored 7.x, and
`--features video-ffmpeg6` links a 6.x, which is what distributions currently
package:

```sh
FFMPEG_PKG_CONFIG_PATH=/usr/lib/x86_64-linux-gnu/pkgconfig \
  cargo run -p spacetime-app --features video-ffmpeg6
```

The round-trip tests skip themselves when the linked FFmpeg has no usable H.264
encoder (an LGPL build with no hardware encoder available). Set
`SPACETIME_REQUIRE_H264=1` — as CI does — to turn that skip into a failure.

Run the two-window local dev harness (spins up a LiveKit dev server in Docker,
Vite, and two app instances with join tokens):

```sh
cargo xtask dev
```

### A note on `cargo test --workspace`

`spacetime-app` and the default `spacetime-wormhole` link LiveKit, which pulls a
prebuilt `webrtc-sys` download. If you're iterating on the recording/transfer
core, test the crates that don't need it — this is also exactly what CI runs:

```sh
cargo test -p spacetime-core -p spacetime-capture -p spacetime-storage \
           -p spacetime-record -p spacetime-encode
cargo test -p spacetime-wormhole --no-default-features
```

CI runs one more job on top of these: the FFmpeg-backed half of
`spacetime-encode`, built against Ubuntu's system FFmpeg (see above). Without
it, the encoder and camera source would never be compiled by CI at all — the
crate's default features leave both out.

## Code map

See [ARCHITECTURE.md](ARCHITECTURE.md) for the full design. In short: `core`
holds the dependency-free data model and state machine; `capture`/`encode`/
`storage` are the media pieces; `record` orchestrates them; `wormhole` is the
peer connection layer (Blobs/Presence/Sync); `app` + `src-ui` are the Tauri
shell.

## Releasing

`.github/workflows/release.yml` builds installers for macOS (Apple Silicon and
Intel), Linux and Windows. Push a `v*` tag to publish a **draft** release with
the installers attached; run the workflow by hand to build them without
publishing anything.

Each platform builds its own FFmpeg from source (cached until the pinned
version changes), stages the shared libraries with `cargo xtask stage-ffmpeg`,
and bundles them into the installer — the app ships with FFmpeg so users
install nothing. Dynamic linking is deliberate: the bundled build is LGPL, and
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

Releases are **unsigned**. macOS shows a Gatekeeper warning (right-click →
Open the first time) and Windows a SmartScreen one. Signing is a matter of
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
cargo clippy -p spacetime-core -p spacetime-capture -p spacetime-storage \
             -p spacetime-record -p spacetime-encode -- -D warnings
cargo clippy -p spacetime-wormhole --no-default-features -- -D warnings
# frontend
cd src-ui && npx tsc -p tsconfig.app.json --noEmit && npx eslint src && npm run build
```

Keep commits focused and message them by intent. CI runs the above on every
push; a green run is the bar for review.
