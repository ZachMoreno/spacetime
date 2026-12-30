//! Link codes as pictures: drawing one, and finding one in what a camera sees.

use crate::LinkCode;
use anyhow::Result;
use qrcode::{Color, EcLevel, QrCode};
use rqrr::PreparedImage;
use serde::Serialize;
use std::fmt::Write;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

/// Tells ours from every other QR code. In capitals, which take less room.
const PREFIX: &str = "SPACETIME:";

/// A QR code to draw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Drawing {
    /// Squares along each side, without the empty border it needs around it.
    pub size: usize,
    /// An SVG path of the dark ones, each 1 by 1.
    pub path: String,
}

pub fn draw(code: &LinkCode) -> Result<Drawing> {
    let text = format!("{PREFIX}{code}");
    let qr = QrCode::with_error_correction_level(text, EcLevel::M)?;
    let size = qr.width();
    let mut path = String::new();
    for (i, color) in qr.to_colors().into_iter().enumerate() {
        if color == Color::Dark {
            write!(path, "M{} {}h1v1h-1z", i % size, i / size)?;
        }
    }
    Ok(Drawing { size, path })
}

/// The link code in a JPEG, if there is one.
pub fn read(jpeg: &[u8]) -> Option<LinkCode> {
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::Luma);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(jpeg), options);
    let grey = decoder.decode().ok()?;
    let (width, height) = decoder.dimensions()?;
    if grey.len() != width * height {
        return None;
    }
    let mut image =
        PreparedImage::prepare_from_greyscale(width, height, |x, y| grey[y * width + x]);
    image.detect_grids().into_iter().find_map(|grid| {
        let (_, text) = grid.decode().ok()?;
        text.strip_prefix(PREFIX)?.parse().ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use jpeg_encoder::{ColorType, Encoder};

    /// As a camera might see it: off to one side, small, and not quite white.
    fn seen(text: &str) -> Vec<u8> {
        let (w, h, square, left, top) = (640, 360, 5, 330, 60);
        let qr = QrCode::with_error_correction_level(text, EcLevel::M).unwrap();
        let (size, colors) = (qr.width(), qr.to_colors());
        let mut rgb = vec![90; w * h * 3];
        for y in 0..(size + 8) * square {
            for x in 0..(size + 8) * square {
                let (cx, cy) = ((x / square).wrapping_sub(4), (y / square).wrapping_sub(4));
                let dark = cx < size && cy < size && colors[cy * size + cx] == Color::Dark;
                let at = ((y + top) * w + x + left) * 3;
                rgb[at..at + 3].fill(if dark { 40 } else { 200 });
            }
        }
        let mut jpeg = Vec::new();
        Encoder::new(&mut jpeg, 60)
            .encode(&rgb, w as u16, h as u16, ColorType::Rgb)
            .unwrap();
        jpeg
    }

    #[test]
    fn a_code_is_read_from_a_picture_and_others_are_not() {
        let code: LinkCode = "K7QF-2M9X-WD4T".parse().unwrap();
        assert!(read(&seen(&format!("{PREFIX}{code}"))).unwrap() == code);
        assert!(read(&seen("https://example.com")).is_none());
        assert!(read(&seen("SPACETIME:NOPE")).is_none());
        assert!(read(b"not a picture").is_none());

        let drawing = draw(&code).unwrap();
        assert_eq!(drawing.size, 25);
        assert!(drawing.path.starts_with("M0 0h1v1h-1z"));
    }
}
