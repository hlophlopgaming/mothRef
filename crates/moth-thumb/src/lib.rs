// SPDX-License-Identifier: GPL-3.0-or-later
//! Shell thumbnail readers only touch the checksummed preview, never scene originals.
use image::{DynamicImage, ImageDecoder, Limits, RgbaImage, codecs::png::PngDecoder};
use moth_format::board;
use std::io::{Cursor, Read, Seek};

#[cfg(windows)]
mod explorer;
#[cfg(target_os = "macos")]
mod finder;

/// Decode a complete board, rejecting legacy contact sheets and oversized PNGs.
pub fn thumbnail(reader: &mut (impl Read + Seek), side: u32) -> Option<RgbaImage> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let record = board::peek_preview(reader).ok()??;
        let picture = record.composite()?;
        let mut limits = Limits::default();
        limits.max_image_width = Some(board::MAX_THUMBNAIL_SIDE.into());
        limits.max_image_height = limits.max_image_width;
        limits.max_alloc = Some(4 * 1024 * 1024);
        let decoder = PngDecoder::with_limits(Cursor::new(&picture.image), limits).ok()?;
        if decoder.dimensions() != (picture.width.into(), picture.height.into()) || side == 0 {
            return None;
        }
        let image = DynamicImage::from_decoder(decoder).ok()?;
        Some(if image.width().max(image.height()) > side {
            image
                .resize(side, side, image::imageops::FilterType::Triangle)
                .into_rgba8()
        } else {
            image.into_rgba8()
        })
    }))
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_image_samples_are_not_board_previews() {
        let mut data = Cursor::new(include_bytes!("../../../corpus/moth/v7.moth").as_slice());
        assert!(thumbnail(&mut data, 128).is_none());
    }
}
