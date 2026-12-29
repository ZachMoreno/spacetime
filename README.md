<p align="center">
  <!-- Files are named for their ink, not the theme they appear in: the
       light (white) wordmark is the one a dark background needs. -->
  <picture>
    <source
      media="(prefers-color-scheme: dark)"
      srcset="docs/assets/spacetime-wordmark-light.png">
    <img
      src="docs/assets/spacetime-wordmark-dark.png"
      alt="Spacetime"
      width="520">
  </picture>
</p>

**Local-first, native multi-track recorder for podcasts, interviews, and shows.**

Every mic, every camera, every screen. Captured as separate raw tracks on each participant's own machine. No cloud storage. No subscriptions. No browser.

<!-- demo gif -->

[![License](https://img.shields.io/badge/license-Apache%202.0-blue.svg)](LICENSE)
[![Build](https://github.com/zachmoreno/spacetime/actions/workflows/ci.yml/badge.svg)](https://github.com/zachmoreno/spacetime/actions)

---

## What it is

Spacetime captures raw, unprocessed media from native desktop clients and transfers files peer-to-peer directly to a host's machine. Participants can be in the same room with multiple sources and/or remote across the internet.

The category Spacetime explicitly does not target is music recording. Music has fundamentally different latency, clock-sync, and signal-chain requirements.

## How a session works

1. The host clicks **Start a session** and sends guests the code.
2. Guests paste it. Everyone sees and hears each other live, connected directly.
   There's no account, no server to run, and no per-minute bill.
3. The host clicks **Record everyone**. Each person's microphone and camera are recorded
   at full quality on their own computer, and sent to the host as they go.

The live call is only for talking. Its glitches never reach the recordings, and if
someone's connection drops, their recording carries on and catches up afterwards. Voice is
echo-cancelled, though headphones still give the best recordings.

When a direct connection isn't possible, traffic passes end-to-end encrypted through the
public relays run by [n0](https://n0.computer), the makers of iroh.

## Principles

- No browser media
- No cloud storage, hosting, or databases
- No processing applied to recorded files
- No subscription, no account, no telemetry by default

## Who it's for

- Podcasters who want studio-quality multi-track output without cloud subscriptions
- Journalists conducting remote interviews where source audio shouldn't live on a vendor's servers
- Researchers and academics on managed machines that may block browser audio APIs
- In-person hosts using multiple mics and cameras
- Educators and YouTubers recording multi-cam content with screen capture

Spacetime is not for guests who need a one-click browser join link with no install. That audience is well-served by Riverside and Descript Rooms.

## Download

Builds for macOS (Apple Silicon and Intel), Linux, and Windows are published on
the [releases page](https://github.com/zachmoreno/spacetime/releases). FFmpeg is
bundled — there is nothing else to install.

They are currently **unsigned**: macOS needs a right-click → Open the first
time, and Windows shows a SmartScreen warning.

## Building from source

**Prerequisites:** Rust (pinned by `rust-toolchain.toml`), Node.js 20+, CMake (to build
the Opus codec). On macOS, the
Xcode Command Line Tools (`xcode-select --install`) provide the C toolchain used to
build the bundled FFmpeg. **No system FFmpeg install is required** — the video build
compiles its own.

```sh
# Audio-only: records the mic and streams it peer-to-peer. Needs no FFmpeg.
cargo test                      # run the workspace tests
cargo run -p spacetime-app      # launch the app (audio recording + call)

# Video: build a bundled LGPL FFmpeg once, then the encoder helper.
cargo xtask vendor-ffmpeg       # builds third_party/ffmpeg (a few minutes)
cargo build -p spacetime-encoder
cargo run -p spacetime-app      # picks up the helper it finds beside itself
```

The `spacetime-encoder` helper adds camera capture + H.264/fragmented-MP4 encoding and
links the bundled FFmpeg via `FFMPEG_PKG_CONFIG_PATH` (wired in `.cargo/config.toml`).
It runs as a separate process so a codec or camera driver that crashes can't take the
recording with it — see [ARCHITECTURE.md](ARCHITECTURE.md). The mic
records to WAV and the camera to MP4 as separate raw tracks, both transferred
progressively while recording — the encoder runs in low-delay mode and caps
fragments at one second, so video reaches the host continuously rather than in a
lump at the end. Already have an FFmpeg installed? See
[CONTRIBUTING.md](CONTRIBUTING.md#working-on-the-video-path).

### Testing on Apple Silicon (M1/M2/M3)

```sh
xcode-select --install                  # C toolchain + AVFoundation/VideoToolbox
cargo test                              # audio + transfer, fully offline
cargo run -p spacetime-app              # audio-only app
cargo xtask vendor-ffmpeg               # optional: bundle FFmpeg for video
cargo build -p spacetime-encoder        # the encoder helper
cargo run -p spacetime-app
```

The peer-to-peer transfer uses the n0 relay + discovery network by default, so a host
and guest on different machines/networks connect without any manual port setup. Tests
use an offline loopback transport and never touch the network.

Recordings are saved in `~/Spacetime`. A hosted session gets its own folder with the
host's and every guest's tracks as ordinary WAV and MP4 files.

See [CONTRIBUTING.md](CONTRIBUTING.md) for full dev setup.

## Roadmap

| Version | Focus |
|---|---|
| **v0.5** | 2–4 person remote sessions, one audio + one video source per participant, macOS + Linux |
| **v0.6** | Multi-source audio per participant (multi-mic in-person setups) |
| **v0.7** | Screen capture, system audio, multi-window |
| **v0.8** | Multi-camera, live video mixing |
| **v1.0** | Hybrid sessions, polish, comprehensive docs |

## Documentation

- [ARCHITECTURE.md](ARCHITECTURE.md) — system design and invariants
- [CONTRIBUTING.md](CONTRIBUTING.md) — dev setup, MSRV policy, sad-path-first project value
- [docs/](docs/) — full documentation (served via GitHub Pages)

## Sponsors

Spacetime is supported by [GitHub Sponsors](https://github.com/sponsors/zachmoreno) and [Open Source Collective](https://opencollective.com/spacetime).

## License

Apache 2.0 — see [LICENSE](LICENSE). Includes an explicit patent grant.
