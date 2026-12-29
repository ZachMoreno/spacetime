//! The whole video path in one test: encode → chunk → transfer → reassemble.
//!
//! Everything below the camera runs for real here — the encoder, the chunker,
//! an iroh connection over loopback, and the host writing the track back out.
//! The check that matters is at the far end: the bytes the *host* accumulated
//! are decoded by FFmpeg and must be the same video the guest recorded. A
//! chunker that dropped a boundary, a transfer that reordered a chunk, or a
//! reassembly that appended out of order all produce a file that no longer
//! decodes to the right frames.
//!
//! Audio already had this coverage (a `SineSource` streamed to a `Collector`);
//! video had none, because it had no source that works without a camera.
#![cfg(any(feature = "ffmpeg6", feature = "ffmpeg7"))]

mod support;

use spacetime_core::manifest::{TrackId, TrackKind};
use spacetime_encode::{EncodeError, EncoderConfig, H264Encoder, SyntheticVideoSource};
use spacetime_record::{Collector, Recorder, RecorderConfig, read_track_data};
use std::time::{Duration, Instant};
use support::{decode, top_level_boxes};

const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;
const FPS: u32 = 30;
/// Generous: the source is unpaced, so it runs until stopped and this is only
/// a ceiling. Debug-build RGB→I420 conversion, not the encoder, sets the pace.
const FRAMES: usize = 600;
/// Wait until this much has been chunked and sent, so the test always crosses
/// several chunk boundaries no matter how slow the machine is.
const MIN_TRANSFERRED: u64 = (CHUNK_SIZE * 4) as u64;
/// Small enough that a couple of seconds of video is many chunks, so the test
/// actually exercises chunk boundaries rather than sending one blob.
const CHUNK_SIZE: usize = 4096;

/// Whether this FFmpeg build can encode H.264 at all; see `fmp4_roundtrip.rs`.
fn h264_available() -> bool {
    match H264Encoder::new(EncoderConfig::new(WIDTH, HEIGHT, FPS), Box::new(|_| {})) {
        Ok(_) => true,
        Err(EncodeError::NoEncoder { tried }) => {
            assert!(
                std::env::var("SPACETIME_REQUIRE_H264").as_deref() != Ok("1"),
                "SPACETIME_REQUIRE_H264=1 but no H.264 encoder is usable (tried: {tried})"
            );
            eprintln!("skipping: no usable H.264 encoder in this FFmpeg build ({tried})");
            false
        }
        Err(e) => panic!("encoder setup failed: {e}"),
    }
}

#[tokio::test]
async fn video_reaches_the_host_intact_over_the_wormhole() {
    if !h264_available() {
        return;
    }
    let host_dir = tempfile::tempdir().unwrap();
    let guest_dir = tempfile::tempdir().unwrap();

    // Host: bind an offline collector (loopback, no relay) and serve.
    let collector = Collector::bind_local(host_dir.path()).await.unwrap();
    let host_addr = collector.addr().await.unwrap();
    let handle = collector.serve();

    // Guest: record the synthetic camera and stream it to the host as it goes.
    let cfg = RecorderConfig::new("s1", "bob", guest_dir.path())
        .with_host(host_addr)
        .with_chunk_size(CHUNK_SIZE)
        .local_transport(true);
    let source = Box::new(SyntheticVideoSource::test(WIDTH, HEIGHT, FPS, FRAMES));
    let recorder = Recorder::start(cfg, vec![source]).await.unwrap();

    // Record until several chunks have gone across, then stop mid-stream — the
    // realistic case, and one a fixed sleep gets wrong on a slow machine.
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let sent = recorder
            .transfer_progress()
            .expect("transferring to a host")
            .sent_bytes;
        if sent >= MIN_TRANSFERRED {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "only {sent} bytes transferred in 30s"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let mut finished = recorder.stop().await.unwrap();
    let upload = finished.upload.as_mut().expect("uploading to a host");
    upload.wait().await.unwrap();
    let manifest = finished.manifest;
    handle.finalize().await.unwrap();

    // The manifest describes video, not audio, and has no gaps.
    let track_id = TrackId::new("bob", 0);
    let track = manifest.track(&track_id).expect("video track in manifest");
    assert_eq!(track.kind, TrackKind::Video);
    let params = track.video.as_ref().expect("video params");
    assert_eq!((params.width, params.height), (WIDTH, HEIGHT));
    assert!(track.is_contiguous(), "gap in the recorded track");
    assert!(
        track.total_bytes >= MIN_TRANSFERRED,
        "only {} bytes recorded; the test would not cross a chunk boundary",
        track.total_bytes
    );

    // Byte-for-byte: what the host reassembled is what the guest recorded.
    let guest_bytes = read_track_data(guest_dir.path(), track).unwrap();
    let host_bytes = read_track_data(host_dir.path(), track).unwrap();
    assert_eq!(
        guest_bytes.len() as u64,
        track.total_bytes,
        "local copy disagrees with the manifest"
    );
    assert_eq!(
        host_bytes,
        guest_bytes,
        "host received {} bytes, guest recorded {}",
        host_bytes.len(),
        guest_bytes.len()
    );

    // And it is still video: the host's copy is a well-formed fMP4 that decodes
    // to exactly the same frames as the guest's local master. Stopping
    // mid-recording means the frame count is whatever was captured by then —
    // what must hold is that the host's copy is not one frame short of it.
    let boxes = top_level_boxes(&host_bytes).expect("host copy should be a valid box stream");
    assert_eq!(boxes.first().map(String::as_str), Some("ftyp"), "{boxes:?}");
    let host_video = decode(&host_bytes, "host");
    let guest_video = decode(&guest_bytes, "guest");
    assert_eq!((host_video.width, host_video.height), (WIDTH, HEIGHT));
    assert_eq!(
        host_video.frames, guest_video.frames,
        "host's copy decodes to {} frames, the guest's local master to {}",
        host_video.frames, guest_video.frames
    );
    assert!(
        host_video.frames > 0,
        "the host received bytes that decode to no frames at all"
    );
}
