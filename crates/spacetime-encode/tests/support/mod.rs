//! Helpers shared by the FFmpeg-backed integration tests: parsing the muxer's
//! output as an MP4 box stream, and decoding it back with FFmpeg.
#![cfg(any(feature = "ffmpeg6", feature = "ffmpeg7"))]
#![allow(dead_code)] // each test binary uses a different subset

use rsmpeg::avcodec::AVCodecContext;
use rsmpeg::avformat::AVFormatContextInput;
use rsmpeg::error::RsmpegError;
use rsmpeg::ffi;
use std::ffi::CString;

/// Top-level MP4 box types, in order. Returns `Err` if the box chain doesn't
/// tile the buffer exactly — which is how a truncated or misaligned container
/// gets caught.
pub fn top_level_boxes(bytes: &[u8]) -> Result<Vec<String>, String> {
    let mut boxes = Vec::new();
    let mut at = 0usize;
    while at < bytes.len() {
        if at + 8 > bytes.len() {
            return Err(format!("{} trailing bytes at {at}", bytes.len() - at));
        }
        let size = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        let name = String::from_utf8_lossy(&bytes[at + 4..at + 8]).to_string();
        let size = match size {
            // 0 means "extends to end of file"; 1 means a 64-bit size follows.
            0 => bytes.len() - at,
            1 => {
                if at + 16 > bytes.len() {
                    return Err(format!("truncated 64-bit size for `{name}` at {at}"));
                }
                u64::from_be_bytes(bytes[at + 8..at + 16].try_into().unwrap()) as usize
            }
            n if n < 8 => return Err(format!("nonsense box size {n} for `{name}` at {at}")),
            n => n,
        };
        if at + size > bytes.len() {
            return Err(format!(
                "box `{name}` at {at} claims {size} bytes, only {} left",
                bytes.len() - at
            ));
        }
        boxes.push(name);
        at += size;
    }
    Ok(boxes)
}

/// What decoding the produced file yields.
pub struct Decoded {
    pub frames: usize,
    pub width: u32,
    pub height: u32,
    pub codec_id: ffi::AVCodecID,
    pub streams: usize,
    /// Presentation time of the last packet, in seconds.
    pub last_pts_secs: f64,
}

/// Demux and decode an fMP4 byte stream by handing it to FFmpeg as a file.
pub fn decode(bytes: &[u8], tag: &str) -> Decoded {
    let path =
        std::env::temp_dir().join(format!("spacetime-fmp4-{}-{tag}.mp4", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    let cpath = CString::new(path.to_str().unwrap()).unwrap();

    let decoded = {
        let mut input = AVFormatContextInput::open(&cpath, None, &mut None)
            .unwrap_or_else(|e| panic!("demuxer rejected our own output: {e:?}"));
        let streams = input.streams().len();
        let (index, decoder) = input
            .find_best_stream(ffi::AVMEDIA_TYPE_VIDEO)
            .unwrap()
            .expect("no video stream in the output");
        // Scoped so the stream borrow ends before the demuxing loop below.
        let (time_base, codec_id, width, height, mut dec_ctx) = {
            let stream = &input.streams()[index];
            let codecpar = stream.codecpar();
            let mut dec_ctx = AVCodecContext::new(&decoder);
            dec_ctx.apply_codecpar(&codecpar).unwrap();
            dec_ctx.open(None).unwrap();
            (
                stream.time_base,
                codecpar.codec_id,
                codecpar.width as u32,
                codecpar.height as u32,
                dec_ctx,
            )
        };

        let mut frames = 0usize;
        let mut max_pts = i64::MIN;
        let drain = |ctx: &mut AVCodecContext, frames: &mut usize| loop {
            match ctx.receive_frame() {
                Ok(_) => *frames += 1,
                Err(RsmpegError::DecoderDrainError | RsmpegError::DecoderFlushedError) => break,
                Err(e) => panic!("decode failed: {e:?}"),
            }
        };
        while let Some(packet) = input.read_packet().unwrap() {
            if packet.stream_index as usize != index {
                continue;
            }
            max_pts = max_pts.max(packet.pts);
            dec_ctx.send_packet(Some(&packet)).unwrap();
            drain(&mut dec_ctx, &mut frames);
        }
        dec_ctx.send_packet(None).unwrap();
        drain(&mut dec_ctx, &mut frames);

        Decoded {
            frames,
            width,
            height,
            codec_id,
            streams,
            last_pts_secs: max_pts as f64 * time_base.num as f64 / time_base.den as f64,
        }
    };

    let _ = std::fs::remove_file(&path);
    decoded
}
