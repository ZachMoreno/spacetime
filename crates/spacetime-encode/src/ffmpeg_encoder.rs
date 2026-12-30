//! rsmpeg-backed H.264 → fragmented-MP4 encoder.
//!
//! Feeds raw frames to an H.264 encoder and muxes the packets into a fragmented
//! MP4 whose bytes are handed to a [`ByteSink`] the moment libavformat writes
//! them (via a custom AVIO write callback). No temp file, no trailer to patch —
//! bytes flow while recording.
//!
//! Field access goes through the raw `ffi` structs (stable C layout) rather than
//! guessing wrapper setters. Output correctness needs a real H.264 encoder in
//! the FFmpeg build, so `tests/fmp4_roundtrip.rs` encodes synthetic frames and
//! demuxes/decodes the bytes back; no camera is involved.

use crate::{ByteSink, EncodeError, EncoderConfig, RawFrame, rgb_to_i420};
use rsmpeg::avcodec::{AVCodec, AVCodecContext, AVCodecRef};
use rsmpeg::avformat::{AVFormatContextOutput, AVIOContextContainer, AVIOContextCustom};
use rsmpeg::avutil::{AVDictionary, AVFrame, AVMem};
use rsmpeg::error::RsmpegError;
use rsmpeg::ffi;
use std::ffi::{CStr, CString};
use std::time::Duration;

/// H.264 encoders to try, best first.
///
/// A bundled LGPL FFmpeg has no `libx264` (GPL), so the encoders that ship with
/// the OS come first — `h264_videotoolbox` on macOS, `h264_mf` (Media
/// Foundation) on Windows — followed by software and vendor-specific hardware
/// encoders. Linux has no OS-provided encoder, which is why the bundled build
/// links OpenH264; see `xtask/src/vendor_ffmpeg.rs`.
const H264_ENCODERS: &[&str] = &[
    "h264_videotoolbox",
    "h264_mf",
    "libx264",
    "libopenh264",
    "h264_nvenc",
    "h264_qsv",
    "h264_amf",
    "h264_vaapi",
    "h264_v4l2m2m",
];

/// Open the first H.264 encoder that both exists *and* accepts `cfg`.
///
/// Presence is not usability: a build can carry `h264_nvenc` on a machine with
/// no NVIDIA GPU, or `h264_vaapi` with no render node, and the failure only
/// shows up at `open`. So each candidate is configured and opened for real, and
/// a failure moves to the next one rather than sinking the recording.
fn open_h264_encoder(cfg: EncoderConfig) -> Result<(AVCodecContext, &'static str), EncodeError> {
    let mut tried: Vec<String> = Vec::new();
    for name in H264_ENCODERS {
        let Ok(cname) = CString::new(*name) else {
            continue;
        };
        let Some(codec) = AVCodec::find_encoder_by_name(&cname) else {
            continue;
        };
        match configure_and_open(&codec, cfg) {
            Ok(ctx) => {
                log::info!("using H.264 encoder: {name}");
                return Ok((ctx, name));
            }
            Err(e) => {
                log::warn!("H.264 encoder {name} unusable: {e}");
                tried.push(format!("{name} ({e})"));
            }
        }
    }
    // Last resort: whatever this build calls the default H.264 encoder.
    if let Some(codec) = AVCodec::find_encoder(ffi::AV_CODEC_ID_H264) {
        match configure_and_open(&codec, cfg) {
            Ok(ctx) => {
                log::info!("using default H.264 encoder");
                return Ok((ctx, "default"));
            }
            Err(e) => tried.push(format!("default ({e})")),
        }
    }
    Err(EncodeError::NoEncoder {
        tried: if tried.is_empty() {
            "none present".into()
        } else {
            tried.join(", ")
        },
    })
}

/// Apply `cfg` to a fresh context for `codec` and open it.
fn configure_and_open(
    codec: &AVCodecRef<'static>,
    cfg: EncoderConfig,
) -> Result<AVCodecContext, EncodeError> {
    let mut enc_ctx = AVCodecContext::new(codec);
    // SAFETY: raw field writes on a freshly-created, exclusively-owned
    // context before it is opened.
    unsafe {
        let c = enc_ctx.as_mut_ptr();
        (*c).width = cfg.width as i32;
        (*c).height = cfg.height as i32;
        (*c).pix_fmt = ffi::AV_PIX_FMT_YUV420P;
        (*c).time_base = rational(1, CLOCK);
        (*c).framerate = rational(cfg.fps as i32, 1);
        (*c).bit_rate = cfg.bitrate;
        (*c).gop_size = (cfg.fps * 2) as i32;
        // No B-frames: they hold a frame back for reordering and make dts
        // diverge from pts, both of which fight progressive output.
        (*c).max_b_frames = 0;
        // MP4 needs the codec's extradata in the container global header.
        (*c).flags |= ffi::AV_CODEC_FLAG_GLOBAL_HEADER as i32;
    }

    // Ask for low-delay behaviour. Left unset, libx264 buffers its full
    // rate-control lookahead (~40 frames) plus frame-threading delay before it
    // emits a single packet — over a second of video sitting in the encoder,
    // which is video the host has not received and a crashed machine loses.
    // `tune=zerolatency` drops the lookahead and switches to sliced threads, so
    // multi-core throughput survives; `realtime` is the videotoolbox spelling.
    // `allow_sw` lets videotoolbox do without a hardware encoder, which may be
    // missing or busy.
    //
    // Set one by one because rsmpeg's `open` frees a dictionary of them twice
    // when the encoder refuses. Encoders don't know every option, which is fine.
    for (name, value) in [
        (c"tune", c"zerolatency"),
        (c"realtime", c"1"),
        (c"allow_sw", c"1"),
    ] {
        // SAFETY: the context is ours and its private options were allocated
        // with it, for this codec.
        unsafe {
            let private = (*enc_ctx.as_mut_ptr()).priv_data;
            if !private.is_null() {
                ffi::av_opt_set(private, name.as_ptr(), value.as_ptr(), 0);
            }
        }
    }
    enc_ctx.open(None).map_err(ff)?;
    Ok(enc_ctx)
}

/// Ticks per second. Much finer than any frame rate, as frames are stamped with
/// when they really came.
const CLOCK: i32 = 90_000;

/// Longest a muxed fragment may buffer before it is flushed to the sink, in
/// microseconds. Every fragment costs ~100 bytes of `moof` overhead, so one per
/// second is negligible next to the media itself.
const FRAGMENT_DURATION_US: i64 = 1_000_000;

fn ff<E: std::fmt::Debug>(e: E) -> EncodeError {
    EncodeError::Ffmpeg(format!("{e:?}"))
}

fn rational(num: i32, den: i32) -> ffi::AVRational {
    ffi::AVRational { num, den }
}

/// Encodes RGB24 frames into a fragmented-MP4 byte stream.
pub struct H264Encoder {
    enc_ctx: AVCodecContext,
    fmt_ctx: AVFormatContextOutput,
    cfg: EncoderConfig,
    /// Time base libavformat settled on for the stream, read back after
    /// `write_header`. The muxer is free to change it (MP4 picks its own
    /// timescale), and packets must be stamped in *its* units, not ours.
    stream_time_base: ffi::AVRational,
    /// Name of the encoder actually opened, for diagnostics.
    encoder_name: &'static str,
    /// How many frames `encode` has spaced evenly.
    evenly: u32,
    last_pts: Option<i64>,
    finished: bool,
}

impl H264Encoder {
    /// Build an encoder writing fMP4 bytes to `sink`.
    pub fn new(cfg: EncoderConfig, sink: ByteSink) -> Result<Self, EncodeError> {
        cfg.validate()?;
        let (enc_ctx, encoder_name) = open_h264_encoder(cfg)?;

        // Custom AVIO: forward every muxed byte straight to the sink.
        let mut sink = sink;
        let write_cb: rsmpeg::avformat::WritePacketCallback = Box::new(move |_opaque, buf| {
            sink(buf.to_vec());
            buf.len() as i32
        });
        let io = AVIOContextCustom::alloc_context(
            AVMem::new(4096),
            true,
            Vec::new(),
            None,
            Some(write_cb),
            None,
        );

        let mut fmt_ctx =
            AVFormatContextOutput::create(c"video.mp4", Some(AVIOContextContainer::Custom(io)))
                .map_err(ff)?;

        {
            let mut stream = fmt_ctx.new_stream();
            stream.set_codecpar(enc_ctx.extract_codecpar());
            // SAFETY: exclusive &mut to the stream we just created.
            unsafe {
                (*stream.as_mut_ptr()).time_base = rational(1, CLOCK);
            }
        }

        // Fragmented MP4 so bytes are emitted continuously with no trailer patch.
        //
        // `frag_keyframe` alone cuts a fragment only when the *next* keyframe
        // arrives, so with a multi-second GOP the muxer sits on every byte of
        // media until the recording ends — the opposite of progressive. Capping
        // fragment duration bounds that: media reaches the host at least every
        // `FRAGMENT_DURATION_US`, and a crash can lose at most that much video.
        let dict = AVDictionary::new(
            c"movflags",
            c"frag_keyframe+empty_moov+default_base_moof",
            0,
        )
        .set_int(c"frag_duration", FRAGMENT_DURATION_US, 0);
        let mut dict = Some(dict);
        fmt_ctx.write_header(&mut dict).map_err(ff)?;

        // write_header may overwrite the time base we asked for with the
        // container's own timescale; read back what the muxer chose so packet
        // timestamps land in the right units.
        let stream_time_base = fmt_ctx
            .streams()
            .first()
            .ok_or_else(|| EncodeError::Ffmpeg("muxer dropped the video stream".into()))?
            .time_base;

        Ok(Self {
            enc_ctx,
            fmt_ctx,
            cfg,
            stream_time_base,
            encoder_name,
            evenly: 0,
            last_pts: None,
            finished: false,
        })
    }

    /// Name of the H.264 encoder this instance opened.
    pub fn encoder_name(&self) -> &'static str {
        self.encoder_name
    }

    /// Encode the next of frames that come exactly at the configured rate.
    pub fn encode(&mut self, frame: &RawFrame) -> Result<(), EncodeError> {
        let at = Duration::from_secs(self.evenly.into()) / self.cfg.fps;
        self.encode_at(frame, at)?;
        self.evenly += 1;
        Ok(())
    }

    /// Encode one RGB24 frame, emitting fMP4 bytes for any packets it produces.
    ///
    /// `at` is when it came, since the first. Cameras slow down in the dark and
    /// busy computers miss frames, so counting them would have the picture run
    /// ahead of the sound.
    pub fn encode_at(&mut self, frame: &RawFrame, at: Duration) -> Result<(), EncodeError> {
        let expected = RawFrame::expected_len(self.cfg.width, self.cfg.height);
        if frame.rgb.len() != expected {
            return Err(EncodeError::FrameSize {
                expected,
                got: frame.rgb.len(),
            });
        }
        let img = rgb_to_i420(&frame.rgb, self.cfg.width, self.cfg.height)?;
        // Time only goes forwards in a video.
        let pts = ((at.as_secs_f64() * f64::from(CLOCK)).round() as i64)
            .max(self.last_pts.map_or(0, |last| last + 1));

        let mut av = AVFrame::new();
        // SAFETY: configuring a fresh, owned frame before allocating its buffer.
        unsafe {
            let f = av.as_mut_ptr();
            (*f).width = self.cfg.width as i32;
            (*f).height = self.cfg.height as i32;
            (*f).format = ffi::AV_PIX_FMT_YUV420P;
        }
        av.alloc_buffer().map_err(ff)?;
        av.make_writable().map_err(ff)?;
        // SAFETY: planes are allocated and writable; we copy row-by-row honoring
        // each plane's linesize (which may exceed the visible width).
        unsafe {
            let f = av.as_mut_ptr();
            copy_plane(
                (*f).data[0],
                (*f).linesize[0],
                &img.y,
                self.cfg.width as usize,
            );
            let cw = (self.cfg.width / 2) as usize;
            copy_plane((*f).data[1], (*f).linesize[1], &img.u, cw);
            copy_plane((*f).data[2], (*f).linesize[2], &img.v, cw);
            (*f).pts = pts;
        }
        self.last_pts = Some(pts);

        self.enc_ctx.send_frame(Some(&av)).map_err(ff)?;
        self.drain()
    }

    /// Pull and mux any ready packets. `EncoderDrainError` (EAGAIN) just means
    /// "no packet yet", which is normal.
    fn drain(&mut self) -> Result<(), EncodeError> {
        loop {
            let mut packet = match self.enc_ctx.receive_packet() {
                Ok(p) => p,
                Err(RsmpegError::EncoderDrainError | RsmpegError::EncoderFlushedError) => {
                    return Ok(());
                }
                Err(e) => return Err(ff(e)),
            };
            // SAFETY: rescale timestamps from the codec's time base into the
            // one the muxer chose, and route the packet to stream 0.
            unsafe {
                let p = packet.as_mut_ptr();
                ffi::av_packet_rescale_ts(p, rational(1, CLOCK), self.stream_time_base);
                (*p).stream_index = 0;
            }
            self.fmt_ctx
                .interleaved_write_frame(&mut packet)
                .map_err(ff)?;
        }
    }

    /// Flush the encoder, write the final fragment, and finish the container.
    pub fn finish(mut self) -> Result<(), EncodeError> {
        self.finalize()
    }

    fn finalize(&mut self) -> Result<(), EncodeError> {
        if self.finished {
            return Ok(());
        }
        self.finished = true;
        // Draining flush: send a null frame, then mux everything left.
        self.enc_ctx.send_frame(None).map_err(ff)?;
        self.drain()?;
        self.fmt_ctx.write_trailer().map_err(ff)?;
        Ok(())
    }
}

impl Drop for H264Encoder {
    fn drop(&mut self) {
        // Best-effort finalize so a dropped encoder still produces a valid file.
        let _ = self.finalize();
    }
}

/// Copy `width` bytes per row from a tightly-packed plane into a destination
/// whose rows are `stride` bytes apart.
///
/// # Safety
/// `dst` must point to at least `stride * (src.len() / width)` writable bytes.
unsafe fn copy_plane(dst: *mut u8, stride: i32, src: &[u8], width: usize) {
    let stride = stride as usize;
    let rows = src.len() / width;
    for row in 0..rows {
        unsafe {
            std::ptr::copy_nonoverlapping(
                src.as_ptr().add(row * width),
                dst.add(row * stride),
                width,
            );
        }
    }
}

// Keep the CStr import meaningful across FFmpeg minor versions.
const _: &CStr = c"video.mp4";

#[cfg(test)]
mod tests {
    use super::*;

    /// The next encoder is tried after one refuses, so refusing has to be safe.
    #[test]
    fn an_encoder_that_refuses_to_open_does_no_harm() {
        let Some(codec) = H264_ENCODERS
            .iter()
            .find_map(|name| AVCodec::find_encoder_by_name(&CString::new(*name).unwrap()))
        else {
            return;
        };
        let mut cfg = EncoderConfig::new(640, 360, 30);
        cfg.width = 0;
        for _ in 0..50 {
            assert!(configure_and_open(&codec, cfg).is_err());
        }
    }
}
