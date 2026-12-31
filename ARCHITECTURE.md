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
│   ├── spacetime-identity/   # one person on many devices: keys, recovery words, linking
│   ├── spacetime-storage/    # track files (always-playable WAV/MP4), chunk store, manifests
│   ├── spacetime-record/     # orchestration: capture → local files; upload follows behind
│   ├── spacetime-wormhole/   # the connection layer (see below)
│   ├── spacetime-mix/        # the live call's voice and video processing
│   ├── spacetime-session/    # devices + call + recording as one studio, no UI
│   └── spacetime-app/        # Tauri 2 shell: buttons in, snapshots out
├── src-ui/                   # React + Vite + TypeScript + Tailwind + shadcn/ui
├── relay/                    # a Firebase function that has closed phones ring; keeps nothing
└── xtask/                    # Rust build automation (dev harness, vendor-ffmpeg)
```

Dependency direction is strictly downward: `core` depends on nothing in the
workspace; `capture`, `storage`, and `wormhole` depend on `core`; `encode`
depends on `capture` + `core`; `record` depends on `capture`/`encode`/`storage`/
`wormhole`; `mix` depends on `core`; `session` combines them all, and `app` sits
on top. `core` never gains a workspace dependency — that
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
- **The camera lives in its own process.** `spacetime-encoder` owns the device and
  is the only thing that links FFmpeg, so a codec or driver crash costs the
  picture and nothing else. Most systems let one program open a camera, so it
  supplies both the live preview and, on request, the full-quality recording;
  starting a recording never reopens the camera. Closing its stdin is the stop
  signal, so it flushes the trailer instead of dying mid-file.
- **Phones have no helper.** The app drives the camera and the phone's hardware
  encoder itself (`PhoneCamera.kt`, `phone.m`), speaking the helper's protocol
  over pipes.
  The rest of the studio can't tell the difference.
- **The microphone is opened once** and fanned out (`Mic`) to the call, the
  recording and the level meter, which therefore can't disagree about the device.

## The live call

There is no media server. Everyone connects directly to everyone over iroh, which
suits 2–4 people; each participant's upload grows with the room.

| Media | Carried by | When the network misbehaves |
|---|---|---|
| Voice | Opus in QUIC datagrams, each repeating the previous 20 ms | never retransmitted; single losses are repaired from the copy, longer ones concealed |
| Video | H.264 (640 px), one QUIC stream per group of pictures | a peer that falls behind is skipped ahead to a fresh keyframe |
| Presence | JSON on one control stream | reconnects and resends |

- **`spacetime-mix`** does echo cancellation, noise suppression, leveling, adaptive
  jitter buffering and mixing. It touches neither devices nor sockets, so tests
  measure what a listener would hear. Nothing in it is in the recording path.
- **Introductions.** The code identifies only the host. The host tells guests about
  each other over the call; guests accept calls only from people so introduced.
  They stay connected to each other if the host drops.
- **Recording follows the host.** "Recording" is part of the host's presence, and
  guests' studios match it. Late joiners and reconnections need no special case.
  Losing the host does *not* stop a guest's recording; the host leaving does.
- **Clocks.** Pings on the control stream measure how far each guest's clock is
  from the host's, and recordings are stamped in host time. Every track has its
  own start: when its first sound or picture arrived. It's kept by the local
  clock and corrected as the comparison improves, so someone who joins halfway
  through a recording still lands in the right place. The host's clock is the
  reference, so there's no average to agree on.
- **The upload yields.** When round trips to anyone inflate, uploads slow down
  sharply and then creep back up, so moving files doesn't spoil the conversation.
- **Pictures reach the UI as JPEGs**, fetched one at a time from a `live:` scheme.
  Webviews vary too much in what video they can decode, and pulling means a slow
  window drops frames instead of falling behind.

## The Wormhole (`spacetime-wormhole`)

Wormhole is the connection layer between participants. Its defining commitment:
**bulk data, real-time CRDT state, ephemeral presence, and media are always
separate concerns, routed independently** — the factoring used by Figma and Zed,
and the one whose absence Figma's own postmortems blame for the
category's biggest mistakes.

| Responsibility | What it carries | Tech | Status |
|---|---|---|---|
| **Call** | live voice, video, presence and chat | iroh QUIC datagrams and streams | ✅ |
| **Blobs** | recording chunks (BLAKE3, resumable, idempotent) | iroh QUIC streams | ✅ |
| **Sync** | converged session state; opaque CRDT updates | yrs (Y-CRDT) over gossip | built, not used by the app |
| **Rpc** | request/response between peers | iroh QUIC streams | built, not used by the app |
| **Admission** | approve or remove participants | — | ⏳ |

Each participant runs one iroh endpoint (`Node`) that serves the call and, on the
host, receives recordings. Protocols are told apart by ALPN and keep separate
connections, so bulk transfer and speech never share a stream or a queue.

- **Blobs**: a guest opens an iroh bi-stream by describing its tracks, and the
  host answers with how many chunks of each it already holds. The guest sends the
  rest; the host verifies each against its hash, writes it, and only then acks.
  Reconnecting is the same handshake, so resuming is not a special case.
  Recordings are keyed by the guest's endpoint id, names from the wire never
  choose a path, and frame sizes are bounded. Production uses the n0
  relay + discovery preset so peers connect across NATs; `bind_local()` disables
  relays for hermetic tests.
  Guests also say how much they have recorded, on a stream beside the chunks, so
  the host can show progress. Only the host hears it: guests see their own files
  and nobody else's.
- **Chat** goes over the call's control streams. Nobody holds it for everyone:
  each person sends their own messages and reactions, and sends them all again to
  anyone who connects, so late arrivals and dropped connections catch up. It lasts
  as long as the session and isn't saved. What someone who left had said is only
  known to those who were there.
- **Sync**: a `yrs` document replicated over gossip. Local edits broadcast;
  remote updates apply under a `"remote"` transaction origin so they aren't
  echoed back; a new neighbor receives full state to catch up.

## The session code

A session code is the host's **iroh endpoint id** — self-contained, with no
rendezvous server (per the no-cloud principle). Guests dial it; n0 discovery
resolves the host's live addresses. It stops working when the session ends.

The code only gets you to the door. A guest's `Hello` is a knock: until the host
admits them they are sent nothing but `Wait` once a second, and nobody else
learns of them. Whoever is admitted can drop out and reconnect without knocking
again. Whoever is denied is turned away, though joining afresh knocks afresh,
as each attempt has a new endpoint id. The host's `Hello` carries a random
pass, which uploads must show, since they come from an endpoint id of their own.

Versions from before this can't wait. They time out and call again every few
seconds, stay listed meanwhile, and get in on the next call after being
admitted. They know of no pass, so once one of them is in, uploads without a
pass are accepted for that session.

## Servers, and using your own

| Server | What it's for | What it can see |
|---|---|---|
| Relays, run by n0 | Pass a call along when two devices can't connect directly | Both network addresses, and when and how much they send |
| Address lookup, run by n0 | Finds a device from its id, which is what an invite code is | Which ids are looked up and from where, and the relay each uses |
| `relay/`, on Firebase | Has Google wake a closed Android phone for a call | The caller's network address, and which phone to ring and when |
| The website and GitHub | Newer versions | The network address |

None can see or hear a call, or read a ring. The first three can be swapped in
Settings (`servers.json` in the app's config folder):

- **Relays:** any [iroh relay](https://github.com/n0-computer/iroh/tree/main/iroh-relay).
  People on different relays can still reach each other.
- **Address lookup:** an [iroh DNS server](https://github.com/n0-computer/iroh/tree/main/iroh-dns-server).
  Only people using the same one can find each other.
- **Ringing:** `relay/` deployed to your own Firebase project. Google only lets a
  project wake apps built with its settings (`gen/android/firebase.properties`), so
  phones need a build of yours, unless your server passes rings on to ours.

New sessions use a new choice at once, and friends reconnect through it. Where updates
come from can't be changed there, as that would be a way to be given someone else's app.

## Local-first invariant

Every participant keeps a complete local copy of their own tracks (WAV for
audio, fMP4 for video) regardless of transfer. Transfer accumulates copies on
the host; it is never the only copy. A dropped connection or a host crash costs
zero recorded audio or video.

What holds that up:

- **Recording never waits for the network.** One writer thread owns the local
  files. The upload is a separate task that reads finished chunks back from
  disk, so an outage costs neither memory nor audio, and stopping a recording
  returns as soon as the local files are done.
- **Files are playable at every moment.** Media is appended straight into its
  final container, and the WAV header is re-patched and synced every second, so
  a crash costs about a second. Past 4 GB the header becomes RF64.
- **No recording can replace another.** File names carry a unique recording id
  and files are only ever created, never truncated.

Known limits: an upload doesn't survive quitting the app (the guest's own files
do), and a restarted host gets a new session code, so uploads can't resume into
it.

## Playback

The host plays files from the session it runs, or last ran. The app decodes them
itself (`film.rs`, `player.rs` in `spacetime-session`), because what a webview
can play on Linux depends on which system packages are installed. The sound card
keeps time and pictures follow it. Guests' files are untrusted input, so every
size and offset in them is checked. Playback is refused while recording, which
would pick it up.

Each file is listed as its own timeline, bars for sound and a strip of pictures
for video (`previews.rs`), which grows as the file does. Only what is new is read
each time, and pictures come from keyframes, so this stays cheap during a call.

## Editing

An edit (`edit.rs`) is a list of clips, each a stretch of someone's part and when
it plays, saved as `edit-N.json` beside the recordings. The recordings are never
changed. Someone's camera and microphone are cut together. Clips count time from
when the first track began, so one that hasn't been moved sits where it was
recorded. A guest's stated start is only believed if it falls within the host's
own recording.

Playing an edit and playing one file are the same thing to `player.rs`: any number
of recordings, each with the spans it plays in. `mix.rs` mixes their sound, and
also writes it to a 48 kHz, 32-bit float WAV for export. Edited video can't be
exported yet, and clocks that drift apart during a long recording aren't corrected.

A past session is reopened (`past.rs`) by reading the manifests in its folder back
into what the app holds just after a session ends, so everything else works as it
did then. A guest's manifest says whether all of it arrived, which also tells it
from the host's. In folders from before that was written, whoever began recording
first was the host.

## Testing strategy

Logic that can be wrong is tested where it lives: chunking/reassembly, the
recording state machine, WAV headers, resuming after an outage, RGB→I420 conversion, presence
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
`spacetime-session` runs whole sessions in-process: several studios with generated
sound and pictures talk over real QUIC, record, lose their host, and end with the
host's files compared byte for byte. What remains hardware-only is the devices
themselves: cameras, microphones and speakers. See
[CONTRIBUTING.md](CONTRIBUTING.md) for how to run them.
