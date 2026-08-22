# Architecture

This document describes Spacetime's system design and the invariants that hold
it together. For the full product specification and rationale, see
[`docs/spec.md`](docs/spec.md).

## Thesis in one line

Native clients capture **raw** media at the device level, split it into
content-addressed chunks, and move those chunks **peer-to-peer** to the host —
**while recording** — with no cloud storage and no processing applied to the
recorded files.

## Workspace layout

```
spacetime/
├── crates/
│   ├── spacetime-core/       # data model + recording state machine (no I/O, no native deps)
│   ├── spacetime-capture/    # Source trait; cpal (audio), synthetic sine
│   ├── spacetime-encode/     # rsmpeg H.264 → fragmented MP4; nokhwa camera source
│   ├── spacetime-encoder/    # the above as a helper process (see below)
│   ├── spacetime-storage/    # content-addressed chunk store, WAV mux, manifests
│   ├── spacetime-record/     # orchestration: capture → chunk → local + transfer
│   ├── spacetime-wormhole/   # the connection layer (see below)
│   └── spacetime-app/        # Tauri 2 entrypoint, IPC commands, window management
├── src-ui/                   # React + Vite + TypeScript + Tailwind + shadcn/ui
└── xtask/                    # Rust build automation (dev harness, vendor-ffmpeg)
```

Dependency direction is strictly downward: `core` depends on nothing in the
workspace; `capture`, `storage`, and `wormhole` depend on `core`; `encode`
depends on `capture` + `core`; `record` depends on `capture`/`encode`/`storage`/
`wormhole`; `app` sits on top. `core` never gains a workspace dependency — that
is what keeps it (and its tests) free of native libraries.

## The central data model (`spacetime-core`)

- **Track** — one source (mic, camera, screen) belonging to one participant,
  identified by `TrackId { participant, source }`.
- **Chunk** — a fixed-size slice of a track's byte stream, addressed by its
  **BLAKE3 hash**. The `Chunker` closes a chunk the instant enough bytes have
  accumulated, which is what makes transfer progressive.
- **Manifest** — the reassembly instruction set: an ordered list of chunk
  hashes per track plus the container/codec parameters. **Chunk bytes never
  appear in a manifest — only their hashes.** This is the invariant that lets a
  manifest replicate over the Sync transport while the bytes travel over Blobs.
- **RecordingSession** — the `Idle → Recording → Stopped` state machine. It
  enforces dense, monotonic chunk sequencing so a dropped or duplicated chunk is
  caught immediately rather than surfacing as a corrupt file at reassembly.

Reassembly is exact and trivial: concatenate a track's chunk bytes in `seq`
order and you have the original stream back.

## Capture and encode

- **Audio** via `cpal` (CoreAudio / WASAPI / ALSA) → raw interleaved PCM. A
  `SineSource` provides a synthetic signal for tests and headless environments.
- **Video** via `nokhwa` (AVFoundation / MediaFoundation / V4L2) → raw frames,
  encoded by `rsmpeg` to H.264 in a **fragmented MP4** (`movflags=frag_keyframe+
  empty_moov`). fMP4 has no trailer to patch, so bytes flow continuously — the
  same progressive model as audio. FFmpeg is used **only** for encode/mux, never
  device capture (see spec for why).
- Progressive video is a property that has to be *held*, not just declared: an
  encoder's rate-control lookahead and a muxer that only cuts fragments at
  keyframes will each happily sit on seconds of video. So the encoder is opened
  in low-delay mode and fragments are capped at one second, and
  `spacetime-encode/tests/fmp4_roundtrip.rs` asserts the resulting latency —
  video that has not left the guest is video the host loses if that machine
  dies.
- Every source implements one `Source` trait and delivers bytes through a
  `FrameSink`, so the pipeline is oblivious to whether bytes came from a mic, a
  webcam, or a generator.
- **Video encoding runs in its own process.** The app links LiveKit, whose
  `libwebrtc.a` statically contains its own FFmpeg and exports those symbols
  globally. Linking a second FFmpeg into the same binary loses: the encoder's
  calls bind to WebRTC's decode-only copy, built from different headers, so
  video silently never records and struct layouts disagree. No link ordering
  makes two FFmpeg copies in one address space safe, so the app links none —
  it runs `spacetime-encoder` and reads fMP4 bytes off its stdout. That helper
  is a `Source` like any other from the pipeline's point of view; closing its
  stdin is the stop signal, so it flushes the trailer instead of dying
  mid-file.

## The Wormhole (`spacetime-wormhole`)

Wormhole is the connection layer between participants. Its defining commitment:
**bulk data, real-time CRDT state, ephemeral presence, and media are always
separate concerns, routed independently** — the factoring used by Figma, Zed,
and LiveKit, and the one whose absence Figma's own postmortems blame for the
category's biggest mistakes.

| Responsibility | What it carries | Tech | Status |
|---|---|---|---|
| **MediaTransport** | the live call | LiveKit | ✅ (feature-gated) |
| **Blobs** | recording chunks (BLAKE3, resumable, idempotent) | iroh QUIC streams | ✅ |
| **Presence** | ephemeral awareness (online, mic level, "is recording"); heartbeat + timeout, never persisted | iroh-gossip | ✅ |
| **Sync** | converged session state (track list, settings); opaque CRDT updates | yrs (Y-CRDT) over gossip | ✅ |
| **Admission** | identity, capabilities, join/approve/kick | custom over data transport | ⏳ |
| **Rpc** | request/response between peers | custom over data transport | ⏳ |

- **Blobs**: a guest streams each finalized chunk over an iroh bi-stream; the
  host verifies it against its advertised hash (content-addressed) and persists
  it. Re-sending an already-seen chunk is idempotent. Production uses the n0
  relay + discovery preset so peers connect across NATs; `bind_local()` disables
  relays for hermetic tests.
- **Presence**: participants broadcast heartbeats; peers expire on timeout. The
  bug-prone last-seen/timeout bookkeeping is the pure, unit-tested
  `PresenceTracker`.
- **Sync**: a `yrs` document replicated over gossip. Local edits broadcast;
  remote updates apply under a `"remote"` transaction origin so they aren't
  echoed back; a new neighbor receives full state to catch up.

## The session code

A session code is the host's **iroh endpoint id** — self-contained, with no
rendezvous server (per the no-cloud principle). Guests dial it; n0 discovery
resolves the host's live addresses. The Blobs, Presence, and Sync transports all
key off it (the gossip topic is derived from it via BLAKE3).

## Local-first invariant

Every participant keeps a complete local copy of their own tracks (PCM/WAV for
audio, fMP4 for video) regardless of transfer. Transfer accumulates copies on
the host; it is never the only copy. A dropped connection or a host crash costs
zero recorded audio or video.

## Testing strategy

Logic that can be wrong is tested where it lives: chunking/reassembly, the
recording state machine, WAV muxing, RGB→I420 conversion, presence
timeout/change tracking, and CRDT convergence all have unit or in-process
loopback tests.

The video encoder is tested end to end against a real FFmpeg: synthetic frames
go in, and the fMP4 bytes that come out are parsed as a box stream and then
demuxed and decoded back, checking dimensions, frame count, playback timing and
how early media leaves the encoder. `SyntheticVideoSource` supplies that stream
without a camera — the video counterpart to `SineSource` — so the pipeline below
the device runs for real too: encoded video is chunked, streamed over a loopback
iroh connection to a `Collector`, and the host's reassembled copy must be
byte-identical to the guest's local master *and* still decode to the same video.
What remains hardware-only is the camera *device* itself; LiveKit media and live gossip across machines are likewise
compile-verified in CI and exercised on real hardware. See
[CONTRIBUTING.md](CONTRIBUTING.md) for how to run them.
