// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded timing inspection and sequential compositing for animated GIFs.
use crate::{DecodeError, Decoded};
use image::{AnimationDecoder, Frames, ImageDecoder, RgbaImage};
use moth_format::{Handle, Storage};
use std::{
    io::{BufReader, Read, Seek, SeekFrom},
    panic::{AssertUnwindSafe, catch_unwind},
    time::Duration,
};

const MAX_FRAMES: usize = 10_000;
const MAX_PIXELS: u64 = 16 * 1024 * 1024;

fn frame_delay(milliseconds: u32) -> Duration {
    // Common GIF viewers treat absent or single-tick delays as 100 ms.
    Duration::from_millis(u64::from(if milliseconds <= 10 {
        100
    } else {
        milliseconds
    }))
}

fn source(
    storage: &dyn Storage,
    handle: Handle,
) -> Result<Box<dyn moth_format::ReadSeek>, DecodeError> {
    let mut input = storage.open(handle)?;
    if input.seek(SeekFrom::End(0))? > crate::MAX_INPUT_BYTES {
        return Err(DecodeError::Budget);
    }
    input.seek(SeekFrom::Start(0))?;
    Ok(input)
}

fn dimensions(w: u32, h: u32) -> Result<u64, DecodeError> {
    let pixels = u64::from(w) * u64::from(h);
    if pixels == 0 || pixels > MAX_PIXELS || w > crate::MAX_DIMENSION || h > crate::MAX_DIMENSION {
        return Err(DecodeError::Budget);
    }
    Ok(pixels)
}

fn metadata(input: impl Read) -> Result<gif::Decoder<impl Read>, DecodeError> {
    let mut options = gif::DecodeOptions::new();
    options.skip_frame_decoding(true);
    options.check_frame_consistency(true);
    Ok(options.read_info(BufReader::new(input))?)
}

pub(crate) fn has_animation(bytes: &[u8]) -> Result<bool, DecodeError> {
    let mut reader = metadata(bytes)?;
    Ok(reader.next_frame_info()?.is_some() && reader.next_frame_info()?.is_some())
}

/// Inspects frame delays without allocating decoded pixels. Non-GIF and one-frame images stay static.
pub fn timeline(
    storage: &dyn Storage,
    handle: Handle,
) -> Result<Option<Vec<Duration>>, DecodeError> {
    catch_unwind(AssertUnwindSafe(|| {
        let mut input = storage.open(handle)?;
        let mut header = [0; 6];
        if input.read_exact(&mut header).is_err() || !matches!(&header, b"GIF87a" | b"GIF89a") {
            return Ok(None);
        }
        if input.seek(SeekFrom::End(0))? > crate::MAX_INPUT_BYTES {
            return Err(DecodeError::Budget);
        }
        input.seek(SeekFrom::Start(0))?;
        let mut reader = metadata(input)?;
        let mut delays = Vec::new();
        while let Some(frame) = reader.next_frame_info()? {
            if delays.len() == MAX_FRAMES || frame.width == 0 || frame.height == 0 {
                return Err(DecodeError::Budget);
            }
            delays.push(frame_delay(u32::from(frame.delay) * 10));
        }
        if delays.len() < 2 {
            return Ok(None);
        }
        dimensions(reader.width().into(), reader.height().into())?;
        Ok(Some(delays))
    }))
    .map_err(|_| DecodeError::Panic)?
}

/// Keeps only the compositor's current canvas. Seeking backwards reopens the original.
#[derive(Default)]
pub struct Reader {
    frames: Option<Frames<'static>>,
    admission: Option<crate::frames::Admission>,
    next: usize,
}

impl Reader {
    /// Reads the full composited frame, including transparency and the earlier frames' disposal.
    pub fn frame(
        &mut self,
        storage: &dyn Storage,
        handle: Handle,
        index: usize,
    ) -> Result<RgbaImage, DecodeError> {
        let result = catch_unwind(AssertUnwindSafe(|| {
            if index >= MAX_FRAMES {
                return Err(DecodeError::Budget);
            }
            if self.frames.is_none() || index < self.next {
                *self = Self::default();
                let mut decoder =
                    image::codecs::gif::GifDecoder::new(BufReader::new(source(storage, handle)?))?;
                let (w, h) = decoder.dimensions();
                let pixels = dimensions(w, h)?;
                let mut limits = image::Limits::default();
                limits.max_alloc = Some(pixels * 12);
                self.admission = crate::frames::admit(pixels * 12);
                limits.max_image_width = Some(crate::MAX_DIMENSION);
                limits.max_image_height = Some(crate::MAX_DIMENSION);
                decoder.set_limits(limits)?;
                self.frames = Some(decoder.into_frames());
                self.next = 0;
            }
            let frames = self.frames.as_mut().ok_or(DecodeError::Budget)?;
            while let Some(frame) = frames.next().transpose()? {
                let current = self.next;
                self.next += 1;
                if current == index {
                    return Ok(frame.into_buffer());
                }
            }
            Err(DecodeError::Budget)
        }))
        .map_err(|_| DecodeError::Panic)
        .and_then(|result| result);
        if result.is_err() {
            *self = Self::default();
        }
        result
    }
}

/// Builds an uncompressed viewport preview. Live frames bypass BC7 encoding, and
/// nearest-neighbor downsampling preserves sharp texels when the source is larger.
pub fn preview(frame: RgbaImage, key: blake3::Hash, side: u32, sharp: bool) -> Decoded {
    let [w, h] = [frame.width(), frame.height()];
    let longer = w.max(h);
    let side = side.clamp(1, crate::MAX_SIDE);
    let downsample = |frame: &RgbaImage, w, h| {
        if sharp {
            image::imageops::resize(frame, w, h, image::imageops::FilterType::Nearest)
        } else if u64::from(frame.width()) * u64::from(frame.height()) > 256 * 256 {
            // The first, large downscale dominates: run it across the rayon pool.
            box_downsample(frame, w, h)
        } else {
            image::imageops::thumbnail(frame, w, h)
        }
    };
    let frame = if longer > side {
        downsample(
            &frame,
            (w * side / longer).max(1),
            (h * side / longer).max(1),
        )
    } else {
        frame
    };
    crate::pyramid_with(frame, key, [w, h], downsample)
}

/// Parallel integer area average for playback frames. Each output row sums its
/// source rows into u32 accumulators and slides a window horizontally; rows run
/// on the rayon pool, so one large frame spreads across cores. Tiled windows
/// replace thumbnail's fractional edges: every source pixel counts exactly once.
fn box_downsample(image: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    use rayon::prelude::*;
    let (src_w, src_h) = image.dimensions();
    debug_assert!(width >= 1 && height >= 1);
    let source = image.as_raw();
    let mut out = vec![0u8; width as usize * height as usize * 4];
    out.par_chunks_mut(width as usize * 4)
        .enumerate()
        .for_each(|(oy, out_row)| {
            let oy = oy as u64;
            let bottom = oy * u64::from(src_h) / u64::from(height);
            let top = ((oy + 1) * u64::from(src_h) / u64::from(height)).max(bottom + 1);
            // Sum this output row's source rows into per-column accumulators.
            let mut sums = vec![0u32; src_w as usize * 4];
            for y in bottom..top {
                let start = y as usize * src_w as usize * 4;
                let row = &source[start..start + src_w as usize * 4];
                for (sum, &pixel) in sums.iter_mut().zip(row) {
                    *sum += u32::from(pixel);
                }
            }
            // The windows tile the row, so averaging whole columns is exact.
            for ox in 0..u64::from(width) {
                let left = ox * u64::from(src_w) / u64::from(width);
                let right = ((ox + 1) * u64::from(src_w) / u64::from(width)).max(left + 1);
                let mut acc = [0u32; 4];
                for x in left..right {
                    let sum = &sums[x as usize * 4..][..4];
                    acc[0] += sum[0];
                    acc[1] += sum[1];
                    acc[2] += sum[2];
                    acc[3] += sum[3];
                }
                let divisor = (top - bottom) * (right - left);
                let out = &mut out_row[ox as usize * 4..][..4];
                for channel in 0..4 {
                    out[channel] = (u64::from(acc[channel]) / divisor) as u8;
                }
            }
        });
    RgbaImage::from_raw(width, height, out).expect("preview dimensions and bytes agree")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{self, Cursor, Write};

    struct Original(&'static [u8]);

    impl Storage for Original {
        fn open(&self, _: Handle) -> io::Result<Box<dyn moth_format::ReadSeek>> {
            Ok(Box::new(Cursor::new(self.0)))
        }

        fn append(&self, _: Handle) -> io::Result<Box<dyn Write + Send>> {
            Err(io::ErrorKind::Unsupported.into())
        }

        fn sync(&self, _: Handle) -> io::Result<()> {
            Err(io::ErrorKind::Unsupported.into())
        }
    }

    #[test]
    fn sharp_preview_preserves_source_colors_in_every_mip() {
        let frame = RgbaImage::from_fn(768, 2, |x, _| {
            let value = if x % 2 == 0 { 0 } else { 255 };
            image::Rgba([value, value, value, 255])
        });
        let key = crate::content_hash(b"stripes");
        let sharp = preview(frame.clone(), key, 1024, true);
        assert_eq!(sharp.mips[0].width, 768);
        assert_eq!(sharp.mips[0].bytes, frame.as_raw().as_slice());
        assert!(
            sharp
                .mips
                .iter()
                .all(|mip| mip.bytes.iter().all(|&b| b == 0 || b == 255))
        );
        let smooth = preview(frame, key, 1024, false);
        assert!(smooth.mips[1].bytes.iter().any(|&b| b != 0 && b != 255));
    }

    #[test]
    fn gif_delays_and_composited_pixels_survive_seeking_backwards() {
        let original = Original(include_bytes!("../tests/fixtures/animated.gif"));
        let handle = Handle(1);
        let delays = timeline(&original, handle).unwrap().unwrap();
        assert_eq!(delays, [20, 70, 110, 100].map(Duration::from_millis));
        assert!(timeline(&Original(b"PNG..."), handle).unwrap().is_none());

        let mut reader = Reader::default();
        let pixels = |frame: RgbaImage| frame.pixels().map(|pixel| pixel.0).collect::<Vec<_>>();
        let red = [255, 0, 0, 255];
        let green = [0, 255, 0, 255];
        let blue = [0, 0, 255, 255];
        assert_eq!(
            pixels(reader.frame(&original, handle, 2).unwrap()),
            [red, red, blue]
        );
        assert_eq!(
            pixels(reader.frame(&original, handle, 3).unwrap()),
            [green, red, [0; 4]]
        );
        assert_eq!(
            pixels(reader.frame(&original, handle, 1).unwrap()),
            [red, green, red]
        );
        assert!(reader.frame(&original, handle, 4).is_err());
    }

    #[test]
    fn box_downsample_averages_whole_source_windows() {
        let frame = RgbaImage::from_fn(4, 4, |x, y| {
            image::Rgba([x as u8 * 16, y as u8 * 16, 0, 255])
        });
        let half = box_downsample(&frame, 2, 2);
        assert_eq!(half.get_pixel(0, 0).0, [8, 8, 0, 255]);
        assert_eq!(half.get_pixel(1, 0).0, [40, 8, 0, 255]);
        assert_eq!(half.get_pixel(0, 1).0, [8, 40, 0, 255]);
        assert_eq!(half.get_pixel(1, 1).0, [40, 40, 0, 255]);

        // A uniform frame keeps its color at any size; odd ratios tile without seams.
        let flat = RgbaImage::from_pixel(31, 17, image::Rgba([11, 22, 33, 44]));
        let small = box_downsample(&flat, 8, 4);
        assert!(small.pixels().all(|pixel| pixel.0 == [11, 22, 33, 44]));
        // One output pixel averages every source pixel.
        let one = box_downsample(&flat, 1, 1);
        assert_eq!(one.get_pixel(0, 0).0, [11, 22, 33, 44]);
    }
}
