# Spacetime

**Local-first, native multi-track recorder for podcasts, interviews, and shows.**

Every mic, every camera, every screen. Captured as separate raw tracks on each participant's own machine. No cloud storage. No subscriptions. No browser.

<!-- demo gif -->

[![License](https://img.shields.io/badge/license-Apache%202.0-blue.svg)](LICENSE)
[![Build](https://github.com/zachmoreno/spacetime/actions/workflows/ci.yml/badge.svg)](https://github.com/zachmoreno/spacetime/actions)

---

## What it is

Spacetime captures raw, unprocessed media from native desktop clients and transfers files peer-to-peer directly to a host's machine. Participants can be in the same room with multiple sources and/or remote across the internet.

The category Spacetime explicitly does not target is music recording. Music has fundamentally different latency, clock-sync, and signal-chain requirements.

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

Builds for macOS, Linux, and Windows are published on the [releases page](https://github.com/zachmoreno/spacetime/releases).

## Building from source

**Prerequisites:** Rust (see `rust-toolchain.toml`), FFmpeg 7.x/8.x (shared/LGPL build), Node.js 20+.

```sh
cargo xtask build        # build all crates
cargo xtask build --app  # build + package the Tauri app
```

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
