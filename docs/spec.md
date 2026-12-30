# Spacetime: Specification

## What it is

Spacetime is a local-first, native multi-track recorder for single and multiplayer use cases like podcasts, interviews, and shows. It captures every microphone, every camera, and every screen as separate raw tracks on the participants' own machines, with no cloud storage, no hosted recordings, and no subscription. Participants can be in the same room with multiple sources or remote across the internet. The host's machine accumulates everyone's tracks via direct peer-to-peer transfer.

## Thesis

Browser-based remote recording tools force three compromises: processed (not raw) media, cloud-hosted recordings,  and a single-mic-single-camera model that doesn't reflect how real recording works. Spacetime ditches all three. Native clients capture raw media at the device level, peers transfer files directly to each other, and a single participant can publish multiple sources — multi-mic in-person setups, multi-cam YouTube-style recording, screen capture for software demos — all as separate tracks. The remote case is one configuration among several; the underlying architecture handles the broader category of "human recording where people are talking."

The category Spacetime explicitly does not target is music recording. Music has fundamentally different latency, clock-sync, and signal-chain requirements that contradict the architecture choices made here.

## Manifesto

- No browser media
- No cloud storage, hosting, databases
- No processing applied to recorded files
- No subscription, no account, no telemetry-by-default

## License

Apache 2.0. Permissive, includes explicit patent grant.

## Audience

Spacetime is for creators who care enough about recording quality and data ownership to install native software on their desktop. Concretely:

- Podcasters who want studio-quality multi-track output without cloud subscriptions
- Journalists conducting remote interviews where source audio shouldn't live on a vendor's servers
- Researchers and academics on managed machines that may block browser audio APIs
- In-person podcast hosts using multiple mics and cameras who currently combine OBS plus a Zoom H6 plus a separate remote-recording subscription
- Educators and YouTubers recording multi-cam single-presenter content with screen capture

Spacetime is not for the audience that needs guests to join via a one-click browser link with no install. That audience is well-served by Riverside and Descript Rooms; Spacetime structurally cannot serve them and won't try.

## Architecture

### Workspace layout

```
spacetime/
├── Cargo.toml                          # virtual workspace
├── crates/
│   ├── spacetime-app/                  # Tauri 2 entrypoint, IPC commands, window management
│   ├── spacetime-core/                 # session state machine, recording lifecycle
│   ├── spacetime-capture/              # cpal + nokhwa wrappers, source abstractions
│   ├── spacetime-encode/               # rsmpeg pipelines, hardware encoder selection
│   ├── spacetime-mix/                  # audio mixer, video compositor (passthrough in v0.5)
│   ├── spacetime-storage/              # WAV (hound) and MP4 file writing, manifest persistence
│   └── wormhole/                       # internal crate: connection abstraction (see below)
├── src-ui/                             # React + Vite + TypeScript + Tailwind + shadcn/ui
└── xtask/                              # Rust-based build automation
```

### The Wormhole crate (internal)

`wormhole` is the internal abstraction for the robust connection between session participants. The name is used in code and architecture documentation only; it does not appear in user-facing copy. Magic Wormhole owns the public meaning of the term in the Rust ecosystem; using it externally would create confusion.

Wormhole owns six responsibilities:

| Sub-component | Responsibility | Underlying tech |
|---|---|---|
| **Transport** | Byte and media pipes, connection lifecycle. Three concrete implementations: `MediaTransport` (the call), `DataTransport` (CRDT updates and RPC), `BlobTransport` (recording chunk transfer). | LiveKit (or Daily-via-webview) for media; iroh QUIC streams for data and blobs |
| **Presence** | Ephemeral awareness — online status, mic levels, "is recording" pings, focus indicators. Heartbeat with timeout. Never persisted. | iroh-gossip |
| **Sync** | yrs document replication for converged session state. Persisted, eventually consistent. Carries opaque update bytes. | yrs (Y-CRDT Rust port) over iroh stream |
| **Admission** | Identity, capabilities (host vs guest), join/approve/kick, per-pipe permissions. Distinct from Prompts because it mutates membership. | Custom protocol over the data transport |
| **Rpc** | Request/response between participants for content actions: host suggests config change, host requests recording start, etc. Stateless, request-scoped. | Custom protocol over the data transport |
| **Blobs** | BLAKE3-content-addressed recording chunk transfer. Resumable, idempotent. Hashes appear in Sync; bytes never do. | iroh-blobs |

The top-level `Wormhole` struct owns local participant identity, the set of `Transport`s, registration of the five services (Presence, Sync, Admission, Rpc, Blobs), and a top-level event bus. Other crates depend on `wormhole` and instantiate it once per session.

The architectural commitment that drives the simplicity gain: **bulk data, real-time CRDT state, ephemeral presence, media, and RPC are always separate concerns, routed independently.** This is the same factoring used by Figma's multiplayer engine, Zed's collaboration crates, Tldraw's sync layer, and LiveKit's room model. The biggest mistake in this category — confirmed by Figma's own postmortems — is sharing a pipe between bulk transfer and real-time sync.

### Capture and encoding

Each participant's app captures from one or more local sources:

- **Audio sources** via `cpal` — any number of input devices, each opened independently. cpal supports 24-bit input across all platform backends as of 2025.
- **Video sources** via `nokhwa` (cross-platform webcam abstraction). Pinned to 0.10.x, gated behind an internal `VideoSource` trait so `openpnp_capture` can be a fallback if nokhwa's maintenance velocity continues to slow.
- **Screen sources** (v0.7+) via `scap` — the cross-platform screen capture crate used by Cap, wrapping ScreenCaptureKit on macOS, Windows.Graphics.Capture on Windows, PipeWire portal on Linux.
- **System audio** (v0.7+) via the platform-specific paths (ScreenCaptureKit on macOS 14.6+, WASAPI loopback on Windows, PipeWire monitor on Linux).

Each source has two destinations:

1. **Recording branch.** Raw samples or frames → encoder → local disk. Audio uses `hound` for WAV with periodic `flush()` checkpoints to limit data loss on crash. Video uses `rsmpeg` (or `ffmpeg-the-third` for the more ergonomic API) with hardware encoders (`h264_videotoolbox`, `h264_nvenc`, `h264_qsv`, `h264_amf`, `h264_vaapi`). FFmpeg is built LGPL/shared with hardware encoders only — no x264, to avoid GPL contamination.

2. **Live branch.** Raw samples and frames flow through the mixer (audio) and compositor (video), then are injected into the call. In v0.5 the mixer and compositor are passthrough (one input, one output). In later versions they combine multiple sources into a single mixed audio track and composited video frame for the call.

`ffmpeg-next` is explicitly avoided — its maintainer declared maintenance-only mode. `rsmpeg` and `ffmpeg-the-third` are both actively maintained against FFmpeg 7.x/8.x.

### The participant model

Each participant publishes:

- **One mixed audio track** to the call (derived from one or more captured AudioSources)
- **One composited video track** to the call (derived from one or more captured VideoSources, including screen)
- **Per-source raw files** to local disk (every captured source gets its own untouched file)
- **Manifest entries** describing each source and how they were combined live

The manifest schema (CRDT) supports this from v0.5. The v0.5 product surface only exposes one audio source and one video source per participant; the schema and code paths support N from day one so v0.6 multi-source is a UI feature, not a data migration.

### The call layer

> **Decided, December 2026:** the call runs peer to peer over iroh, with no media
> server or provider. It needs no infrastructure, accounts or tokens, and one code
> joins both the call and the recording. The original evaluation is kept below for
> context. See [ARCHITECTURE.md](../ARCHITECTURE.md#the-live-call).

**Primary recommendation: LiveKit Rust SDK.** Apache 2.0, mature, has the WebRTC audio processing module (AEC3, noise suppression, AGC, high-pass filter) built in. Zed uses it in production for the same dual role Spacetime needs (voice/video plus low-latency state broadcast). LiveKit Cloud or self-host both work.

**Alternative: Daily.co via webview JS SDK.** Daily's call machine is written in Rust internally — confirmed via founder relationship — but is not published as a public Rust crate as of mid-2026. Daily's web SDK is a WASM wrapper around the same Rust core. The integration path is `daily-js` running inside the Tauri webview, with the dual-capture problem solved by injecting cpal-captured audio into the webview as a `MediaStreamTrackGenerator` (the same architectural pattern SquadCast used in-browser, adapted to native+webview). This requires the Tauri webview to support MediaStreamTrackGenerator, which is reliable on Chromium-based webviews (WebView2, modern WebKitGTK) but historically gated behind experimental flags on macOS WKWebView; verify on macOS before committing.

**A direct conversation with Daily's founders/CTO is a near-term action item.** Possible outcomes range from API key sponsorship to access to the underlying Rust crate to a co-marketing partnership. Any of these materially improves the call layer story.

**Excluded: building on `webrtc-rs` or `str0m`.** Both are real options for vendor independence but represent significantly more engineering work than is justified for v0.5.

### Echo cancellation

The unanimous practice across SquadCast, Riverside, and Zencastr is to strongly recommend headphones rather than engineer around their absence. Spacetime adopts this as the default UX with hardware-class detection.

For users who do use speakers, a recording-path AEC pipeline activates conditionally:

1. cpal mic capture (near-end signal)
2. cpal loopback for system playback (WASAPI loopback / ScreenCaptureKit / PipeWire monitor) as the far-end reference
3. `webrtc-audio-processing` (the tonarino crate wrapping libwebrtc's audio_processing — AEC3, NS, AGC, HPF in one processor, battle-tested via PulseAudio and PipeWire's `module-echo-cancel`)
4. Optional `DeepFilterNet3` (Rust-native via `libdf`) for residual noise

This pipeline only runs when speakers are detected. With headphones, the recording is purely raw cpal output.

The on-disk recording is **always raw from the capture pipeline**, never from the AEC-processed path. The processed audio is sent to the call only.

### Identity, discovery, admission

Each Spacetime install generates a long-lived iroh keypair on first launch, stored in `~/.spacetime/identity`. This is the machine's persistent peer identity across sessions.

Sessions are identified by a session name + access code. The access code is hashed in the manifest and on the network; only participants with the cleartext code can join.

Discovery uses the call layer's room as the bootstrap: joining the room (with the access code) gives access to the data transport, where iroh node IDs are exchanged so peers can establish iroh QUIC connections for sync and blobs.

Host approves each new participant explicitly via UI prompt. No auto-admit in v0.5.

### Session lifecycle

1. Host creates session: name, access code, initial config (target sample rate, bit depth, video resolution, framerate). App generates session ID, initializes CRDT manifest, registers iroh node, joins call layer room.

2. Host shares join info out-of-band (Slack, email, calendar invite — Spacetime doesn't manage this).

3. Guest joins: enters name + code, app joins call room, retrieves manifest seed via data channel, initializes local CRDT replica. Host sees admission request; admits or denies.

4. Device negotiation: each participant publishes available devices and current selection to their CRDT entry. Everyone sees everyone's setup. Host can suggest changes (via Rpc); guests confirm or reject. Host sees actual capture format per participant.

5. Recording starts: synchronized "recording started" event written to manifest. Each participant's app captures from devices, writes raw files to local disk, hashes chunks, publishes them via Blobs. Host's iroh node pulls chunks as they appear. Awareness updates broadcast progress and speeds.

6. Recording ends: each participant finalizes local files. Outstanding chunks finish transferring. If transfer mode is "defer," transfer begins now.

7. Session closes: manifest finalized, written to host's disk and each participant's disk. Host has all participants' files; participants have only their own.

### File layout

On host:
```
~/Spacetime/
  episode-42/
    session.yjs                          # CRDT, source of truth
    session.json                         # derived snapshot, regenerated on writes
    zach_mic.wav                         # source-of-truth raw audio
    zach_camera.mp4                      # raw video
    rebecca_mic.wav
    rebecca_camera.mp4
```

On each guest, only their own files plus the manifest.

Default location is `~/Spacetime/`, user-configurable in settings; changes apply to future sessions only.

### Manifest

CRDT document (`session.yjs`, binary Yjs format, source of truth) plus derived JSON snapshot (`session.json`, regenerated on changes for human and tool readability).

Document contains:

- **Session metadata**: id, name, access code hash, created_at, host_peer_id, spacetime_version
- **Config**: target audio (sample rate, bit depth, channels), target video (resolution, framerate, codec, bitrate), transfer mode (stream / defer), prioritize-call-quality flag
- **Participants** (map keyed by peer_id): display_name, joined_at, left_at
  - **Sources** (list per participant): id, type (audio/video/screen/system_audio), device, settings, file path, recording_started_at, recording_stopped_at, chunks_total, chunks_transferred, transfer_state
  - **Mix** (per participant): audio mix gains per source, video composition layout
- **Events** (durable log): session_created, participant_joined, participant_left, recording_started, recording_stopped, host_changed_config, guest_overrode_config

Awareness (in-memory, ephemeral, via iroh-gossip):

- per-peer current transfer speed, current network RTT, current encoder load, mic level, liveness heartbeat

### Encoding defaults

| Stream | Format | Settings |
|---|---|---|
| Audio source-of-truth | WAV / PCM | 48 kHz, 24-bit, mono per source (stereo selectable) |
| Video | MP4 / H.264 High | 1080p30 default, 4K30 opt-in, 2-second keyframes, hardware encoder per platform |
| Video's muxed audio track | AAC | 256 kbps, 48 kHz (for playback convenience; WAV remains master) |

Hardware encoders by platform: VideoToolbox (macOS), NVENC/QuickSync/AMF (Windows), VAAPI (Linux). Software fallback exists but warned against for 4K.

48 kHz everywhere — matches video container expectations, eliminates resampling in post.

Per-participant overrides: if a participant's device can't meet session config, their app records at the highest quality their hardware supports and reports actual format in manifest.

### UI

**Tauri 2 + React + Vite + TypeScript + Tailwind + shadcn/ui.**

GPUI was considered and rejected for v0.5: still pre-1.0 in May 2026, no published crates.io release (depends via git), no documented path for live webcam rendering (would require custom Metal/Vulkan/DirectX texture upload code per platform), single primary consumer (Zed itself), no community of external users to learn from. Reconsider in v1.0+ if it ships standalone with a video element.

The Tauri webview gets HTML `<video>` elements with hardware-accelerated decode for free, which is the right path for participant tile rendering. CapSoftware/Cap is the reference architecture — Tauri 2 + frontend + Rust backend, shipping cross-platform today.

Multi-window support (Tauri 2 native capability) is reserved for v0.7+. Each participant tile in its own draggable, positionable window is a meaningful differentiator that browser-based competitors structurally cannot ship, but the call architecture across multiple windows requires more thought (per-window LiveKit/Daily connections vs. frame relay through Rust). v0.5 ships single-window.

### Failure modes (sad path)

Sad-path-first is a project value, codified in CONTRIBUTING.md. The non-negotiable invariants:

1. Local recording never stops because the network failed. Disk write is the only thing that can lose data.
2. Hash every chunk on write. If a chunk fails verification on the host, re-request just that chunk.
3. Resume on reconnect. Both the call (handled by call SDK) and the transfer (iroh resumes naturally with content-addressed chunks).
4. If the host crashes, each guest's local files are intact. Host relaunches and re-pulls.

Specific failure handling:

| Failure | Behavior |
|---|---|
| Network drops mid-session | Call SDK reconnects automatically. iroh transfers resume from last verified chunk. CRDT diverges briefly, merges on reconnection. Recording continues uninterrupted on each peer's disk. |
| Host machine crashes | Each peer's local recording continues if they didn't crash. Host relaunches, reads `~/Spacetime/sessions/active/`, offers to resume. iroh identity persists, peers re-find host. Manifest replays from disk. |
| Guest machine crashes | Guest's local recording is lost from crash point forward (whatever cpal/encoder hadn't flushed via `hound::flush()`). Already-transferred chunks remain valid on host. Guest relaunches, can rejoin session in progress. |
| Host machine permanently lost | Out of v0.5 scope. Each guest still has their own raw recording locally. Separate recovery tool (post-v0.5) reassembles session from per-participant fragments. |
| Call quality degrades during streaming transfer | Call SDK connection stats monitored continuously. If RTT, jitter, or packet loss exceed thresholds for >N seconds, iroh throttles. If degradation continues, iroh pauses; transfers resume after recording ends. UI surfaces current mode. |
| Participant device fails mid-recording (mic unplugged, camera disconnected) | cpal/nokhwa errors propagate; recording branch logs failure. Participant's UI surfaces error. Other participants' recordings continue. Manifest reflects participant's recording_stopped_at. |

## Roadmap

### v0.5

- 2-4 person remote sessions
- Native desktop apps for macOS and Linux (P0), Windows (P1)
- One audio source + one video source per participant
- Audio + video recording, raw to disk, MP4 with muxed AAC for video, WAV for source-of-truth audio
- Peer-to-peer call over iroh
- iroh + iroh-blobs for P2P transfer with streaming-during-record (auto-defer fallback)
- yrs CRDT manifest synced over iroh stream
- iroh-gossip for ephemeral presence
- Conditional WebRTC AEC for speakers; raw recording always
- Persistent iroh identity per machine; crash-resume
- Local event log (opt-in, never auto-transmitted)
- Sentry crash reporting (opt-in at first launch)
- Tauri 2 + React UI, single window

### v0.6 — Multi-source audio per participant

- N audio sources per participant (multi-mic in-person setups)
- Audio mixer with per-source gain
- Per-source raw WAV files
- Manifest schema exposed in UI
- The "in-person multi-mic interview" use case is now first-class

### v0.7 — Screen + system audio + multi-window

- Screen capture as a video source type (`scap`)
- System audio capture as an audio source type
- Multi-window support: each participant tile in its own draggable window
- Per-window call layer connection model

### v0.8 — Multi-camera + live mixing

- N video sources per participant (multi-cam)
- Video compositor with layout templates (PiP, side-by-side, hard cut)
- Live source switching during recording
- Manifest captures composition decisions for editor reconstruction

### v1.0 — Hybrid sessions

- Multi-source per-participant + remote single-source participants in same session
- Polish, performance, comprehensive docs
- "The local-first multi-track recorder for everything that isn't music"

### Out of v1.0 scope (deferred or never)

- Browser guests (probably needed for adoption beyond technical users; revisit in v1.x)
- Mobile clients (iOS first if pursued; large scope)
- More than 4 participants validated (works above but unsupported)
- Transcription and post-processing. Editing is limited to cutting and arranging a recording, and exporting its sound
- Cloud backup or hosted recording (against the manifesto)
- Team accounts, billing, auth servers (against the manifesto)
- Music recording use cases (different latency/sync requirements)
- Host failover (v1.x; recovery tool covers permanent host loss)

## Open source practice

### Workspace and code

- Flat `crates/*` under a virtual workspace root, matching Zed, Bevy, Tauri convention
- Folder name = crate name
- Shared deps pinned in `[workspace.dependencies]`; lints in `[workspace.lints]`
- Build automation in an `xtask` Rust crate, not bash
- Rust 2024 edition, MSRV documented in `[workspace.package]`

### Documentation

- README with demo gif, one-line tagline, quickstart, badges, sponsors
- ARCHITECTURE.md at root, following matklad's pattern, including an "Architecture Invariants" section listing things deliberately *absent*
- CONTRIBUTING.md with dev setup, MSRV policy (Helix's "follow Firefox's MSRV" approach is the model), and the sad-path-first project value codified
- `docs/` folder served via mdbook on GitHub Pages
- Design decisions in PRs until ~20 contributors; RFC repo only when the project graduates to that scale (Bevy's RFC repo as the model)

### CI/CD

- GitHub Actions matrix on macos-14 (arm64), macos-13 (x86_64), windows-latest, ubuntu-22.04, ubuntu-22.04-arm
- `Swatinem/rust-cache@v2` for cargo caching
- `cargo-nextest` as test runner (parallelism + flake retries)
- `cargo-deny` for advisories, licenses, bans, sources (via EmbarkStudios/cargo-deny-action@v2)
- `cargo-vet` for supply-chain audits (initialize day one, import Mozilla/Google/ISRG audit registries)
- `dist` (formerly cargo-dist) for release matrix: DMG, MSI, .deb, AppImage, Homebrew tap, SBOMs
- `rcodesign` (Indygreg's apple-codesign) for macOS notarization on Linux runners
- Velopack for in-app auto-update (delta updates, ~2-second restart, Rust-native API)
- Snapshot testing via `insta` for UI and manifest fixtures

### Governance

- YAML issue forms (not markdown), `config.yml` disabling blank issues
- Strict Issues-vs-Discussions split
- Triage labels in Bevy's `A-/C-/S-/D-/P-` pattern
- CODEOWNERS from day one (initially `* @founder`)
- Bevy's "two SME approvals can merge" pattern when contributor count justifies it
- Contributor Covenant 2.1 verbatim with customized enforcement

### Community

- **Discord-first for traction.** Bevy (~30k), Tauri (~17.7k), Iroh all Discord-first; matches the mainstream OSS Rust audience.
- **Zulip optional, added later if async technical depth becomes the bottleneck.** The Rust language team migrated to Zulip and didn't move away; it's the right tool for serious technical projects but not the right tool for early traction.
- GitHub Discussions for forum-shaped questions
- Avoid Slack (10K message limit hostile to OSS)
- Avoid Matrix unless audience is already Matrix-native

### Security

- SECURITY.md plus enabled GitHub Private Vulnerability Reporting
- `cargo-deny advisories` on every PR
- `cargo-vet` for trust
- OpenSSF Scorecard action runs weekly
- Coordinated disclosure: 90-day default, CVE attribution

### Funding

- GitHub Sponsors + Open Source Collective fiscal hosting from day one (zero overhead, both invoiceable and individual-friendly)
- Apply to NLnet NGI0 (€5k–€50k rolling grants until 2027, perfect fit for P2P/privacy/comms) once 6 months of public momentum
- Sovereign Tech Fund (Germany, €17M/year) when project becomes load-bearing
- No foundation until Bevy/Tauri scale (~$200k+/yr revenue)

### Versioning

- CalVer (`2026.04.0`, à la Helix) — removes the "is this a breaking change" debate for an application
- Monthly stable releases
- Nightly auto-built from `main`

### Telemetry

- Website analytics: Plausible, no in-app tracking
- Local event log: opt-in, written to `~/Spacetime/.events/YYYY-MM.jsonl`, never automatically transmitted. Settings panel exposes "Share diagnostics" which opens the file for manual attachment to bug reports.
- Crash reporting: Sentry, opt-in at first launch with clear consent dialog. Sends stack traces and minimal context, never recording content or session data.
- Updates: Velopack for in-app auto-update, opt-out at first launch.

## Patent and prior art posture

The Squadcast/Descript progressive-upload patent family is the patent cluster most relevant to remote recording with chunked transfer. High-level reading of the issued claims (not legal advice) suggests they are heavily anchored in client-server cloud architecture: recurring limitations include "uploading to a cloud storage system," "HTTP POST to backend web service," "Cloud Tasks Manager for asynchronous execution," "server-side application," and "web application running in browser."

Spacetime's architecture differs structurally on multiple enumerated claim elements — native Rust desktop, no server, no cloud storage, peer-to-peer with BLAKE3 content addressing, no HTTP. Claim construction is fact-specific and a formal Freedom-to-Operate study is required before any commercial launch or fundraising. As an Apache 2.0 open source project with the Apache patent grant, Spacetime is in a stronger defensive position than a closed commercial product would be.

P2P chunked transfer is heavily-developed prior-art (BitTorrent 2001+, IPFS 2014, iroh 2022+) which supports the architectural difference but is not a defense by itself.

## Done definition for v0.5

Two specific people on two specific machines, on different residential internet connections, complete a 30-minute recording session. The host has both participants' WAV and MP4 files at the configured quality. The manifest correctly captures the session. At least one network blip is survived without data loss.

macOS and Linux release binaries published on GitHub. Website live at the chosen domain with the manifesto above the fold and a download link. Apache 2.0 LICENSE, README, ARCHITECTURE.md, CONTRIBUTING.md, SECURITY.md, CODE_OF_CONDUCT.md all in place.
