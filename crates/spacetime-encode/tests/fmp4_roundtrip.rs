//! End-to-end checks on the fragmented-MP4 output of [`H264Encoder`].
//!
//! Synthetic frames go in; the bytes that come out are parsed as an MP4 box
//! stream and then demuxed and decoded by FFmpeg. This is what stops the FFI
//! layer from being "compiles, therefore works": a wrong time base, a dropped
//! stream, a truncated container or a lost frame all show up here.
//!
//! Requires an H.264 encoder in the linked FFmpeg build. Builds without one
//! skip, unless `SPACETIME_REQUIRE_H264=1` is set (CI does) — then a missing
//! encoder is a failure rather than silence.
#![cfg(any(feature = "ffmpeg6", feature = "ffmpeg7"))]

mod support;

use rsmpeg::ffi;
use spacetime_encode::{EncodeError, EncoderConfig, H264Encoder, RawFrame, test_pattern_frame};
use std::sync::{Arc, Mutex};
use support::{decode, top_level_boxes};

const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;
const FPS: u32 = 30;
/// Three seconds: longer than the 2-second GOP, so the muxer must emit at least
/// one media fragment *before* the recording is finished.
const FRAMES: usize = 90;

/// The crate's test pattern at this test's geometry.
fn synthetic_frame(index: usize) -> RawFrame {
    test_pattern_frame(WIDTH, HEIGHT, index)
}

fn config() -> EncoderConfig {
    EncoderConfig::new(WIDTH, HEIGHT, FPS)
}

/// A sink that accumulates every byte the muxer writes.
fn collecting_sink() -> (Arc<Mutex<Vec<u8>>>, spacetime_encode::ByteSink) {
    let buf = Arc::new(Mutex::new(Vec::new()));
    let sink_buf = buf.clone();
    (
        buf,
        Box::new(move |bytes| sink_buf.lock().unwrap().extend_from_slice(&bytes)),
    )
}

/// `Some(encoder)`, or `None` when this FFmpeg build has no usable H.264
/// encoder and the test should be skipped.
fn try_encoder(sink: spacetime_encode::ByteSink) -> Option<H264Encoder> {
    match H264Encoder::new(config(), sink) {
        Ok(e) => Some(e),
        Err(EncodeError::NoEncoder { tried }) => {
            assert!(
                std::env::var("SPACETIME_REQUIRE_H264").as_deref() != Ok("1"),
                "SPACETIME_REQUIRE_H264=1 but no H.264 encoder is usable (tried: {tried})"
            );
            eprintln!("skipping: no usable H.264 encoder in this FFmpeg build ({tried})");
            None
        }
        Err(e) => panic!("encoder setup failed: {e}"),
    }
}

/// Encode `FRAMES` synthetic frames, returning all bytes plus the prefix that
/// had already been emitted before `finish()` was called.
fn encode_clip() -> Option<(Vec<u8>, Vec<u8>)> {
    let (buf, sink) = collecting_sink();
    let mut encoder = try_encoder(sink)?;
    for i in 0..FRAMES {
        encoder.encode(&synthetic_frame(i)).unwrap();
    }
    let progressive = buf.lock().unwrap().clone();
    encoder.finish().unwrap();
    let complete = buf.lock().unwrap().clone();
    Some((complete, progressive))
}

#[test]
fn output_is_a_well_formed_fragmented_mp4() {
    let Some((bytes, _)) = encode_clip() else {
        return;
    };
    let boxes = top_level_boxes(&bytes).expect("box chain should tile the output exactly");
    assert_eq!(boxes.first().map(String::as_str), Some("ftyp"), "{boxes:?}");
    assert!(boxes.iter().any(|b| b == "moov"), "no moov: {boxes:?}");
    assert!(
        boxes.iter().filter(|b| *b == "moof").count() >= 1,
        "no media fragments: {boxes:?}"
    );
    assert!(boxes.iter().any(|b| b == "mdat"), "no mdat: {boxes:?}");
}

#[test]
fn media_bytes_flow_while_the_recording_is_still_running() {
    let (buf, sink) = collecting_sink();
    let Some(mut encoder) = try_encoder(sink) else {
        return;
    };

    // Record how much had left the encoder by each frame, so a regression shows
    // up as *latency*, not just as "some bytes eventually appeared".
    let mut emitted_by_frame = Vec::with_capacity(FRAMES);
    for i in 0..FRAMES {
        encoder.encode(&synthetic_frame(i)).unwrap();
        emitted_by_frame.push(buf.lock().unwrap().len());
    }
    let progressive = buf.lock().unwrap().clone();
    encoder.finish().unwrap();
    let complete = buf.lock().unwrap().clone();

    // The whole point of fMP4 here: a guest's video reaches the host while the
    // session is still running, not in one lump at the end. Both halves of that
    // have bitten us — the muxer sitting on fragments until the next keyframe,
    // and libx264 buffering its rate-control lookahead before emitting anything.
    let header = emitted_by_frame[0];
    let first_media = emitted_by_frame
        .iter()
        .position(|&n| n > header)
        .unwrap_or_else(|| panic!("no media left the encoder in {FRAMES} frames"));
    let deadline = (2 * FPS) as usize;
    assert!(
        first_media <= deadline,
        "first media byte only at frame {first_media}; more than {deadline} frames          ({:.1}s) of video was buffered inside the encoder/muxer",
        deadline as f64 / FPS as f64
    );

    let boxes = top_level_boxes(&progressive).expect("progressive prefix should parse");
    assert!(
        boxes.iter().filter(|b| *b == "moof").count() >= 2,
        "expected a fragment per second of the {}s clip, got {boxes:?}",
        FRAMES as u32 / FPS
    );
    // Only the final in-flight fragment should be waiting on finish().
    assert!(
        progressive.len() * 2 > complete.len(),
        "only {} of {} bytes had flowed before finish()",
        progressive.len(),
        complete.len()
    );
    assert!(complete.len() > progressive.len(), "finish() wrote nothing");
}

#[test]
fn every_frame_survives_the_round_trip_at_the_right_timing() {
    let Some((bytes, _)) = encode_clip() else {
        return;
    };
    let d = decode(&bytes, "roundtrip");
    assert_eq!(d.streams, 1, "expected exactly one video stream");
    assert_eq!(d.codec_id, ffi::AV_CODEC_ID_H264);
    assert_eq!((d.width, d.height), (WIDTH, HEIGHT));
    assert_eq!(d.frames, FRAMES, "frames lost between encode and decode");

    // Guards the packet time base: stamping packets in the encoder's 1/fps
    // units when the muxer chose its own timescale plays the clip back at the
    // wrong speed, which shows up here as a wildly wrong duration.
    let expected = (FRAMES - 1) as f64 / FPS as f64;
    assert!(
        (d.last_pts_secs - expected).abs() < 0.1,
        "last pts {:.3}s, expected ~{expected:.3}s",
        d.last_pts_secs
    );
}

/// A camera slowing down, or a computer falling behind, mustn't make the
/// picture run ahead of the sound.
#[test]
fn late_frames_are_shown_late() {
    let (buf, sink) = collecting_sink();
    let Some(mut encoder) = try_encoder(sink) else {
        return;
    };
    // Every other one goes missing, and then nothing for two seconds.
    let at = |i: usize| (2 * i) as f64 / FPS as f64 + if i < 30 { 0.0 } else { 2.0 };
    for i in 0..60 {
        let at = std::time::Duration::from_secs_f64(at(i));
        encoder.encode_at(&synthetic_frame(i), at).unwrap();
    }
    encoder.finish().unwrap();
    let d = decode(&buf.lock().unwrap(), "late");
    assert_eq!(d.frames, 60);
    assert!(
        (d.last_pts_secs - at(59)).abs() < 0.1,
        "{}",
        d.last_pts_secs
    );
}

#[test]
fn a_dropped_encoder_still_finalizes_the_container() {
    let (buf, sink) = collecting_sink();
    let Some(mut encoder) = try_encoder(sink) else {
        return;
    };
    for i in 0..FRAMES {
        encoder.encode(&synthetic_frame(i)).unwrap();
    }
    drop(encoder); // e.g. the capture thread unwinds mid-session
    let bytes = buf.lock().unwrap().clone();

    top_level_boxes(&bytes).expect("dropped encoder should leave a complete box chain");
    let d = decode(&bytes, "dropped");
    assert_eq!(d.frames, FRAMES, "frames lost when the encoder was dropped");
}

#[test]
fn a_wrongly_sized_frame_is_rejected_not_encoded() {
    let (_buf, sink) = collecting_sink();
    let Some(mut encoder) = try_encoder(sink) else {
        return;
    };
    let mut frame = synthetic_frame(0);
    frame.rgb.truncate(frame.rgb.len() - 3);
    assert!(matches!(
        encoder.encode(&frame),
        Err(EncodeError::FrameSize { .. })
    ));
    // ...and the encoder keeps working afterwards.
    encoder.encode(&synthetic_frame(1)).unwrap();
}

#[test]
fn an_invalid_config_is_rejected_before_touching_ffmpeg() {
    let (buf, sink) = collecting_sink();
    // Odd width: no 4:2:0 encoder can represent it.
    let cfg = EncoderConfig::new(WIDTH + 1, HEIGHT, FPS);
    assert!(matches!(
        H264Encoder::new(cfg, sink),
        Err(EncodeError::InvalidConfig(_))
    ));
    assert!(
        buf.lock().unwrap().is_empty(),
        "a rejected config should not write container bytes"
    );
}
