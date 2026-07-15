//! rsmpeg-backed H.264 → fragmented-MP4 encoder.
//!
//! Feeds raw frames to an H.264 encoder and muxes the packets into a fragmented
//! MP4 whose bytes are handed to a [`ByteSink`] the moment libavformat writes
//! them (via a custom AVIO write callback). No temp file, no trailer to patch —
//! bytes flow while recording.
//!
//! Field access goes through the raw `ffi` structs (stable C layout) rather than
//! guessing wrapper setters. Correct *output* needs a real H.264 encoder in the
//! FFmpeg build and a camera; this module is compile-checked against system
//! FFmpeg here and verified for real on-device.

use crate::{ByteSink, EncodeError, EncoderConfig, RawFrame, rgb_to_i420};
use rsmpeg::avcodec::{AVCodec, AVCodecContext, AVCodecRef};
use rsmpeg::avformat::{AVFormatContextOutput, AVIOContextContainer, AVIOContextCustom};
use rsmpeg::avutil::{AVDictionary, AVFrame, AVMem};
use rsmpeg::error::RsmpegError;
use rsmpeg::ffi;
use std::ffi::{CStr, CString};

/// Find an H.264 encoder available in this FFmpeg build.
///
/// A bundled LGPL FFmpeg has no `libx264` (GPL), so we prefer hardware encoders
/// that ship with the OS: `h264_videotoolbox` (macOS), then common software and
/// other hardware encoders, and finally whatever `find_encoder` defaults to.
fn find_h264_encoder() -> Option<AVCodecRef<'static>> {
    for name in [
        "h264_videotoolbox",
        "libx264",
        "libopenh264",
        "h264_nvenc",
        "h264_vaapi",
        "h264_v4l2m2m",
    ] {
        if let Ok(cname) = CString::new(name)
            && let Some(codec) = AVCodec::find_encoder_by_name(&cname)
        {
            log::info!("using H.264 encoder: {name}");
            return Some(codec);
        }
    }
    AVCodec::find_encoder(ffi::AV_CODEC_ID_H264)
}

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
    next_pts: i64,
    finished: bool,
}

impl H264Encoder {
    /// Build an encoder writing fMP4 bytes to `sink`.
    pub fn new(cfg: EncoderConfig, sink: ByteSink) -> Result<Self, EncodeError> {
        let codec = find_h264_encoder().ok_or(EncodeError::NoEncoder)?;
        let mut enc_ctx = AVCodecContext::new(&codec);
        // SAFETY: raw field writes on a freshly-created, exclusively-owned
        // context before it is opened.
        unsafe {
            let c = enc_ctx.as_mut_ptr();
            (*c).width = cfg.width as i32;
            (*c).height = cfg.height as i32;
            (*c).pix_fmt = ffi::AV_PIX_FMT_YUV420P;
            (*c).time_base = rational(1, cfg.fps as i32);
            (*c).framerate = rational(cfg.fps as i32, 1);
            (*c).bit_rate = cfg.bitrate;
            (*c).gop_size = (cfg.fps * 2) as i32;
            (*c).max_b_frames = 1;
            // MP4 needs the codec's extradata in the container global header.
            (*c).flags |= ffi::AV_CODEC_FLAG_GLOBAL_HEADER as i32;
        }
        enc_ctx.open(None).map_err(ff)?;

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
                (*stream.as_mut_ptr()).time_base = rational(1, cfg.fps as i32);
            }
        }

        // Fragmented MP4 so bytes are emitted continuously with no trailer patch.
        let dict = AVDictionary::new(
            c"movflags",
            c"frag_keyframe+empty_moov+default_base_moof",
            0,
        );
        let mut dict = Some(dict);
        fmt_ctx.write_header(&mut dict).map_err(ff)?;

        Ok(Self {
            enc_ctx,
            fmt_ctx,
            cfg,
            next_pts: 0,
            finished: false,
        })
    }

    /// Encode one RGB24 frame, emitting fMP4 bytes for any packets it produces.
    pub fn encode(&mut self, frame: &RawFrame) -> Result<(), EncodeError> {
        let expected = RawFrame::expected_len(self.cfg.width, self.cfg.height);
        if frame.rgb.len() != expected {
            return Err(EncodeError::FrameSize {
                expected,
                got: frame.rgb.len(),
            });
        }
        let img = rgb_to_i420(&frame.rgb, self.cfg.width, self.cfg.height);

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
            (*f).pts = self.next_pts;
        }
        self.next_pts += 1;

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
            // stream's, and route the packet to stream 0.
            unsafe {
                let p = packet.as_mut_ptr();
                ffi::av_packet_rescale_ts(
                    p,
                    rational(1, self.cfg.fps as i32),
                    rational(1, self.cfg.fps as i32),
                );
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
