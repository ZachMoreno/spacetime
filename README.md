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

[See it in action](https://zachmoreno.github.io/spacetime/)

Every mic, every camera, every screen. Captured as separate raw tracks on each participant's own machine. No cloud storage. No subscriptions. No browser.

<!-- demo gif -->

[![License](https://img.shields.io/badge/license-Apache%202.0-blue.svg)](LICENSE)
[![Build](https://github.com/zachmoreno/spacetime/actions/workflows/ci.yml/badge.svg)](https://github.com/zachmoreno/spacetime/actions)

---

## What it is

Spacetime captures raw, unprocessed media from native apps on computers and phones, and transfers files peer-to-peer directly to a host's machine. Participants can be in the same room with multiple sources and/or remote across the internet.

The category Spacetime explicitly does not target is music recording. Music has fundamentally different latency, clock-sync, and signal-chain requirements.

## How a session works

1. The host clicks **Start a session** and sends guests the code.
2. Guests paste it, and wait in the green room until the host lets them in. Then everyone sees and hears each other live, connected directly.
   There's no account, no server to run, and no per-minute bill.
3. The host clicks **Rec**. Each person's microphone and camera are recorded at full
   quality on their own device, and sent to the host as they go.
4. The host sees every recording arrive as a waveform or filmstrip, and once recording
   stops can click anywhere on one to play it from there.
5. **Edit** puts everyone on one timeline, late arrivals where they came in. Split, trim,
   move, delete and mute, then export the mixed sound as a WAV. The recordings themselves
   never change.

Sessions you've hosted stay on your computer. Open **Past sessions** on the start screen to
go back and edit one.

There's a chat beside the recordings, with emoji reactions. It goes directly between the
people in the session, like the call, and is gone when you leave.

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

Early previews are on [the website](https://zachmoreno.github.io/spacetime/#get) and the
[releases page](https://github.com/zachmoreno/spacetime/releases), each with its
own instructions:

- **Mac**, macOS 11 or later: a disk image, for Apple Silicon or Intel. Apple hasn't
  checked it, so the first time you have to allow it in System Settings, under
  Privacy & Security.
- **Windows** 10 or 11, 64-bit PC: an installer. If Windows says it protected your PC,
  choose More info, then Run anyway.
- **Linux**, 64-bit PC or ARM: an AppImage, or a .deb for Ubuntu 22.04 or later and
  Debian 12 or later.
- **Omarchy**: `curl -fsSL https://zachmoreno.github.io/spacetime/install.sh | sh` puts
  it in your launcher, and updates it when run again. It follows your theme, corners and
  text size as they change.
- **Android** 10 or later, 64-bit ARM: an APK to open on the phone.
- **iPhone**, iOS 15 or later: an Xcode project with the app already compiled. Installing
  it takes a Mac with Xcode, a cable and an Apple ID. It's **experimental**: so far it has
  only run in Apple's simulator.

Or [build it from source](#building-from-source).

## Building from source

**Prerequisites:** Rust (pinned by `rust-toolchain.toml`), Node.js 20+, CMake (to build
the Opus codec). On macOS, the
Xcode Command Line Tools (`xcode-select --install`) provide the C toolchain used to
build the bundled FFmpeg. **No system FFmpeg install is required** — the video build
compiles its own.

```sh
# The interface. Build it again whenever it changes.
(cd src-ui && npm ci && npm run build)

# Audio-only: records the mic and streams it peer-to-peer. Needs no FFmpeg.
cargo run -p spacetime-app --features tauri/custom-protocol

# Video: build a bundled LGPL FFmpeg once, then the encoder helper. The app
# picks up the helper it finds beside itself.
cargo xtask vendor-ffmpeg       # builds third_party/ffmpeg (a few minutes)
cargo build -p spacetime-encoder
cargo run -p spacetime-app --features tauri/custom-protocol
```

Without `--features tauri/custom-protocol`, the app expects the interface from a
development server. `cargo xtask dev` starts one, with two copies of the app that can
join each other. For phones, see [Android](CONTRIBUTING.md#android) and
[iPhone](CONTRIBUTING.md#iphone).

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
cargo xtask vendor-ffmpeg               # optional: bundle FFmpeg for video
cargo build -p spacetime-encoder        # the encoder helper
(cd src-ui && npm ci && npm run build)
cargo run -p spacetime-app --features tauri/custom-protocol
```

The peer-to-peer transfer uses the n0 relay + discovery network by default, so a host
and guest on different machines/networks connect without any manual port setup. Tests
use an offline loopback transport and never touch the network.

Recordings are saved in `~/Spacetime` on computers, and in the app's own documents folder
on phones. A hosted session gets its own folder with the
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
- [docs/](docs/) — the original specification, and brand assets
- [site/](site/) — [the website](https://zachmoreno.github.io/spacetime/): plain HTML, published when `main` changes

## Sponsors

Spacetime is supported by [GitHub Sponsors](https://github.com/sponsors/zachmoreno) and [Open Source Collective](https://opencollective.com/spacetime).

## License

Apache 2.0 — see [LICENSE](LICENSE). Includes an explicit patent grant.
