// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded, worker-only exports. Destinations are created exclusively, never overwritten.
//! shortcut: scene/clipboard export and sampling use previews; use tiled decoding for original detail.
use crate::DesktopStorage;
use base64::{Engine, engine::general_purpose::STANDARD};
use moth_format::{Handle, Storage};
use moth_scene::{BlobId, Item, Rect, Scene, Uuid};
use std::{
    collections::HashMap,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

/// Original-backed resets derive geometry on the storage worker, never in a frame.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Geometry {
    /// Restore a frame to original pixel dimensions.
    Scale,
    /// Match the reference frame's pixels-per-source-pixel ratio.
    Normalize,
    /// Restore original aspect and remove content cropping at the current width.
    Crop,
    /// Restore original dimensions and all geometric transforms, retaining appearance.
    All,
}
/// Clipboard representation selected independently from the sampled image appearance.
#[derive(Clone, Copy, Default)]
pub enum ColorFormat {
    /// Standard hexadecimal RGB triplet.
    #[default]
    Hex,
    /// RGB channel values in the range 0–255.
    Rgb,
    /// Hue in degrees, saturation and value in percent.
    Hsv,
}
/// File format for individually rendered images.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum EditedImageFormat {
    /// Lossless output with transparency.
    #[default]
    Png,
    /// Lossy output on white.
    Jpeg,
}

impl EditedImageFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
        }
    }
}

/// Export choices share the storage worker's authoritative scene and original handles.
pub enum Target {
    /// Composited scene or selected items; an optional world rectangle crops the output.
    Scene {
        /// Destination filename.
        path: PathBuf,
        /// Replace the existing file only after writing a complete export.
        overwrite: bool,
        /// Empty means the whole scene; otherwise export these stable item identities.
        ids: Vec<Uuid>,
        /// Optional world-space crop, independent of item selection.
        region: Option<Rect>,
        /// Requested longest side, clamped to the raster budget.
        side: u32,
        /// Render each visible composition guide immediately after its image.
        with_overlays: bool,
    },
    /// Render each requested image item to its own file in a fresh directory.
    EditedImages {
        /// New output directory.
        directory: PathBuf,
        /// Empty means all images; otherwise include selected items and group members.
        ids: Vec<Uuid>,
        /// Longest side of each image, clamped to the raster budget.
        side: u32,
        /// Include each image's visible composition guides.
        with_overlays: bool,
        /// Raster format shared by the batch.
        format: EditedImageFormat,
    },
    /// Preserve an image's original encoded bytes.
    Original {
        /// Destination filename.
        path: PathBuf,
        /// Replace the existing file only after writing a complete export.
        overwrite: bool,
        /// Image whose original bytes should be preserved.
        id: Uuid,
    },
    /// Open a bounded, verified copy in the system image viewer.
    Viewer(Uuid),
    /// Copy an image as RGBA through the native clipboard backend.
    Clipboard(Uuid),
    /// Copies a composited GIF frame through the platform clipboard.
    GifClipboard(Uuid, usize),
    /// Saves a composited GIF frame as a new PNG.
    GifFrame {
        /// GIF item in the board.
        id: Uuid,
        /// Zero-based frame index.
        index: usize,
        /// New destination filename.
        path: PathBuf,
    },
    /// Original images, each as its own file, in a new directory.
    Originals {
        /// Directory created exclusively; nothing in an existing one is replaced.
        directory: PathBuf,
        /// Selected identities (a group brings its images), or empty for the board.
        ids: Vec<Uuid>,
    },
    /// A streaming ZIP of original images; empty identities means all images.
    Archive {
        /// Destination ZIP filename.
        path: PathBuf,
        /// Replace the existing file only after writing a complete export.
        overwrite: bool,
        /// Selected identities (a group brings its images), or empty for the board.
        ids: Vec<Uuid>,
    },
    /// Measure the colors an image shows for a gamut card; with `card`, the answer
    /// updates that card.
    Gamut {
        /// The image to measure.
        image: Uuid,
        /// The gamut card to update, if any.
        card: Option<Uuid>,
    },
    /// Show where an image came from: its file in the file manager, the archive it
    /// was in, or its web address in the browser.
    Source(Uuid),
    /// Reveal a local note attachment without executing it.
    NoteFile(std::path::PathBuf),
    /// Original-pixel coordinates and metadata at a world point.
    Info {
        /// Image underneath the chosen point.
        id: Uuid,
        /// World position mapped back through the content transform.
        point: [f32; 2],
    },
    /// Sample a world point through the image transform, copying its HEX value.
    Sample {
        /// Clipboard representation of the sampled value.
        format: ColorFormat,
        /// Image underneath the chosen point.
        id: Uuid,
        /// World position before the frame/content transforms are undone.
        point: [f32; 2],
    },
    /// Samples the same bounded source preview without touching the system clipboard.
    InspectSample {
        /// Image to inspect, independently of a GUI selection.
        id: Uuid,
        /// World position mapped through the image's content transform.
        point: [f32; 2],
    },
}
/// What "Open source" did, for the UI to word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceOutcome {
    /// The file was shown in the file manager.
    Shown,
    /// The archive was shown; the image is this entry inside it.
    InArchive(String),
    /// The web address was opened in the browser.
    Opened,
    /// The file (or archive) is no longer at this path.
    Missing(String),
    /// The image has no source: pasted pixels or an image from an imported board.
    Unknown,
}
/// Shows an image's source. Checks the file on the storage worker, never on the UI
/// thread, because a path on a disconnected drive can block.
pub(super) fn open_source(scene: &Scene, id: Uuid) -> io::Result<SourceOutcome> {
    use moth_scene::Source;
    let item = scene
        .get(id)
        .ok_or_else(|| error("Image no longer exists"))?;
    let reveal = |path: &str| -> io::Result<bool> {
        let path = std::path::Path::new(path);
        if !path.try_exists().unwrap_or(false) {
            return Ok(false);
        }
        super::viewer::reveal(path)?;
        Ok(true)
    };
    Ok(match &item.source {
        None => SourceOutcome::Unknown,
        Some(Source::File(path)) => {
            if reveal(path)? {
                SourceOutcome::Shown
            } else {
                SourceOutcome::Missing(path.clone())
            }
        }
        Some(Source::Archive { archive, entry }) => {
            if reveal(archive)? {
                SourceOutcome::InArchive(entry.clone())
            } else {
                SourceOutcome::Missing(archive.clone())
            }
        }
        Some(Source::Url(url)) => {
            if !web_address(url) {
                return Err(error("The saved web address is not an http or https link"));
            }
            super::viewer::open(std::path::Path::new(url))?;
            SourceOutcome::Opened
        }
    })
}
/// Measures an image's colors from a small preview of its original. Rotation and
/// crop are ignored: the gamut describes the image file, not the frame.
pub(super) fn gamut(
    storage: &DesktopStorage,
    scene: &Scene,
    sources: &HashMap<BlobId, Handle>,
    id: Uuid,
) -> io::Result<moth_scene::Gamut> {
    let item = scene
        .get(id)
        .ok_or_else(|| error("Image no longer exists"))?;
    let decoded = raster(storage, sources, item, moth_io::gamut::SIDE)?;
    if decoded.format != moth_io::ImageFormat::Rgba8 {
        return Err(error("Unexpected preview encoding"));
    }
    let mip = decoded
        .mips
        .iter()
        .find(|mip| mip.width.max(mip.height) <= moth_io::gamut::SIDE)
        .or(decoded.mips.last())
        .ok_or_else(|| error("Image has no preview"))?;
    Ok(moth_io::gamut::measure_item(
        &mip.bytes, mip.width, mip.height, item,
    ))
}
/// Only plain http and https links go to the browser; anything else could start a
/// program through the system's URL handlers.
fn web_address(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}
/// What the coordinate picker found under the pointer, for the UI to label.
#[derive(Clone, Debug, PartialEq)]
pub struct PixelInfo {
    /// The image item's name (its file name when it came from a file).
    pub name: String,
    /// The original pixel under the pointer, counted from the top-left corner.
    pub pixel: [u32; 2],
    /// The original's size in pixels, after EXIF orientation.
    pub size: [u32; 2],
    /// Encoding of the original: "PNG", "JPEG", "GIF", "BMP", "WebP" or "RGBA".
    pub format: &'static str,
    /// Size of the original file in bytes.
    pub bytes: u64,
    /// The item's frame on the board, in board units.
    pub frame: [f32; 2],
}
impl PixelInfo {
    /// One line, for logs and tests; the UI shows labelled rows instead.
    pub fn summary(&self) -> String {
        format!(
            "{} · X {} Y {} · {} × {}",
            self.name, self.pixel[0], self.pixel[1], self.size[0], self.size[1]
        )
    }
}
/// Reads the original's header only (not its pixels), so a click on a 100-megapixel
/// image answers at once.
pub(super) fn pixel_info(
    storage: &DesktopStorage,
    scene: &Scene,
    sources: &HashMap<BlobId, Handle>,
    id: Uuid,
    point: [f32; 2],
) -> io::Result<PixelInfo> {
    let item = item(scene, id)?;
    let bytes = original(storage, sources, item)?;
    let size = if item.pdf_index().is_some() {
        pdf_preview(storage, sources, item, 1)?.original
    } else {
        moth_io::tiles::dimensions(&bytes).map_err(error)?
    };
    let uv = item
        .source_uv(point, size)
        .ok_or_else(|| error("No image pixel at this position"))?;
    let pixel =
        |axis: usize| ((uv[axis] * size[axis] as f32).floor().max(0.) as u32).min(size[axis] - 1);
    let format = match extension(&bytes) {
        "pdf" => "PDF",
        "png" => "PNG",
        "jpg" => "JPEG",
        "gif" => "GIF",
        "bmp" => "BMP",
        "webp" => "WebP",
        "avif" => "AVIF",
        _ => "RGBA",
    };
    Ok(PixelInfo {
        name: item.name.clone(),
        pixel: [pixel(0), pixel(1)],
        size,
        format,
        bytes: bytes.len() as u64,
        frame: [item.rect.width, item.rect.height],
    })
}
/// A single slot bounds viewer copies to one original per board (MAX_RECORD bytes).
fn viewer_image(
    storage: &DesktopStorage,
    sources: &HashMap<BlobId, Handle>,
    item: &Item,
) -> io::Result<PathBuf> {
    let hash = item.blob().ok_or_else(|| error("Select an image"))?;
    let handle = sources
        .get(&hash)
        .ok_or_else(|| error("Image source unavailable"))?;
    let mut header = [0u8; 16];
    let count = storage.open(*handle)?.read(&mut header)?;
    let extension = extension(&header[..count]);
    if extension == "mothrgba" {
        return Err(error(
            "This original cannot be opened in a system viewer; export it as PNG",
        ));
    }
    let directory = storage.recovery_directory()?.join("viewer");
    std::fs::create_dir_all(&directory)?;
    let path = directory.join(format!("{hash}.{extension}"));
    // Recreate the slot so a viewer's edits can never masquerade as the board original.
    for entry in std::fs::read_dir(&directory)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            std::fs::remove_file(entry.path())?;
        }
    }
    if let Err(error) = copy_original(storage, sources, item, &path, false) {
        let _ = std::fs::remove_file(&path);
        return Err(error);
    }
    Ok(path)
}
/// HEX, RGB and HSV texts of a color, as the pickers copy them.
pub(crate) fn color_texts(p: [u8; 3]) -> (String, String, String) {
    color(p)
}
fn color(p: [u8; 3]) -> (String, String, String) {
    let hex = format!("#{:02X}{:02X}{:02X}", p[0], p[1], p[2]);

    let rgb = [p[0] as f32 / 255., p[1] as f32 / 255., p[2] as f32 / 255.];
    let max = rgb.into_iter().fold(0f32, f32::max);
    let min = rgb.into_iter().fold(1f32, f32::min);
    let d = max - min;
    let hue = if d == 0. {
        0.
    } else if max == rgb[0] {
        60. * ((rgb[1] - rgb[2]) / d).rem_euclid(6.)
    } else if max == rgb[1] {
        60. * ((rgb[2] - rgb[0]) / d + 2.)
    } else {
        60. * ((rgb[0] - rgb[1]) / d + 4.)
    };
    let rgb = format!("RGB {}, {}, {}", p[0], p[1], p[2]);
    let hsv = format!(
        "HSV {:.0}°, {:.0}%, {:.0}%",
        hue,
        if max == 0. { 0. } else { 100. * d / max },
        100. * max
    );
    (hex, rgb, hsv)
}
fn error(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}
fn original(
    storage: &DesktopStorage,
    sources: &HashMap<BlobId, Handle>,
    item: &Item,
) -> io::Result<Vec<u8>> {
    let hash = item.blob().ok_or_else(|| error("Select an image"))?;
    let handle = sources
        .get(&hash)
        .ok_or_else(|| error("Image source unavailable"))?;
    let mut bytes = Vec::new();
    storage
        .open(*handle)?
        .take(moth_io::MAX_INPUT_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > moth_io::MAX_INPUT_BYTES || blake3::hash(&bytes) != hash {
        return Err(error("Image exceeds export budget or source changed"));
    }
    Ok(bytes)
}
/// Bounded original image or PDF preview. Call from a decode worker.
pub fn raster(
    storage: &DesktopStorage,
    sources: &HashMap<BlobId, Handle>,
    item: &Item,
    side: u32,
) -> io::Result<moth_io::Decoded> {
    if item.pdf_index().is_some() {
        return pdf_preview(storage, sources, item, side);
    }
    moth_io::decode(&original(storage, sources, item)?, side).map_err(error)
}

pub(super) fn pdf_preview(
    storage: &DesktopStorage,
    sources: &HashMap<BlobId, Handle>,
    item: &Item,
    side: u32,
) -> io::Result<moth_io::Decoded> {
    let handle = item
        .blob()
        .and_then(|blob| sources.get(&blob))
        .copied()
        .ok_or_else(|| error("PDF source unavailable"))?;
    let hash = item
        .render_key()
        .ok_or_else(|| error("PDF page unavailable"))?;
    let format = moth_io::ImageFormat::Rgba8;
    let (bitmap, original) = super::pdf::decode(
        storage,
        moth_io::Request {
            pdf_page: item.pdf_index(),
            tile: None,
            handle,
            side,
            format,
            blob: Some(hash),
        },
        None,
    )?;
    Ok(moth_io::Decoded {
        pdf_page: true,
        hash,
        tile: None,
        original,
        mips: vec![bitmap],
        format,
    })
}

fn copy_original(
    storage: &DesktopStorage,
    sources: &HashMap<BlobId, Handle>,
    item: &Item,
    path: &Path,
    overwrite: bool,
) -> io::Result<()> {
    let hash = item.blob().ok_or_else(|| error("Select an image"))?;
    let handle = sources
        .get(&hash)
        .ok_or_else(|| error("Image source unavailable"))?;
    let mut source = storage.open(*handle)?;
    if source.seek(SeekFrom::End(0))? > moth_format::board::MAX_RECORD {
        return Err(error("Original exceeds export budget"));
    }
    source.seek(SeekFrom::Start(0))?;
    write_export(path, overwrite, |output| {
        let mut buffer = [0u8; 64 * 1024];
        let mut hash_check = blake3::Hasher::new();
        let mut total = 0u64;
        loop {
            let count = source.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            total += count as u64;
            if total > moth_format::board::MAX_RECORD {
                return Err(error("Original exceeds export budget"));
            }
            hash_check.update(&buffer[..count]);
            output.write_all(&buffer[..count])?;
        }
        if hash_check.finalize() != hash {
            return Err(error("Image source changed"));
        }
        Ok(())
    })
}
/// Expand selected groups without rendering their backdrops as part of the selection.
fn picture_items<'a>(scene: &'a Scene, ids: &[Uuid]) -> io::Result<Vec<&'a Item>> {
    let mut items: Vec<_> = if ids.is_empty() {
        scene
            .items()
            .filter(|item| !item.is_drawing_layer())
            .collect()
    } else {
        let mut pending = ids.to_vec();
        let mut visited = std::collections::HashSet::new();
        let mut items = Vec::new();
        while let Some(id) = pending.pop() {
            if visited.insert(id) {
                let item = item(scene, id)?;
                if item.is_group() {
                    pending.extend(scene.children(id).map(|child| child.id));
                } else {
                    items.push(item);
                }
            }
        }
        items
    };
    items.sort_unstable_by(|a, b| a.z.cmp(&b.z).then(a.id.cmp(&b.id)));
    Ok(items)
}
/// The images to export: the chosen items (a group brings every image inside it), or
/// the whole board when none are chosen. One entry per original, in stacking order, so
/// copies of the same image are written once.
fn originals<'a>(scene: &'a Scene, ids: &[Uuid]) -> Vec<(&'a Item, BlobId)> {
    let chosen: std::collections::HashSet<Uuid> = ids
        .iter()
        .flat_map(|id| std::iter::once(*id).chain(scene.descendants(*id)))
        .collect();
    let mut items: Vec<_> = scene
        .items()
        .filter(|item| ids.is_empty() || chosen.contains(&item.id))
        .filter_map(|item| item.blob().map(|hash| (item, hash)))
        .collect();
    items.sort_unstable_by(|a, b| a.0.z.cmp(&b.0.z).then(a.0.id.cmp(&b.0.id)));
    let mut seen = std::collections::HashSet::new();
    items.retain(|(_, hash)| seen.insert(*hash));
    items
}
/// A file name for an exported original: the image's own name with the extension of
/// its actual encoding. Characters no file system accepts become `_`; a name already
/// used in this export (compared without case, as on Windows and macOS) gets
/// " (2)", " (3)"…; an image without a usable name falls back to its content hash.
fn file_name(
    name: &str,
    hash: BlobId,
    extension: &str,
    taken: &mut std::collections::HashSet<String>,
) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let stem = match name.rsplit_once('.') {
        Some((stem, _)) if !stem.trim().is_empty() => stem,
        _ => name,
    };
    let mut stem: String = stem
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .take(120)
        .collect();
    stem = stem.trim().trim_end_matches('.').trim().to_owned();
    let reserved = |s: &str| {
        let upper = s.to_ascii_uppercase();
        matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || ((upper.starts_with("COM") || upper.starts_with("LPT"))
                && upper.len() == 4
                && upper.as_bytes()[3].is_ascii_digit())
    };
    if stem.is_empty() || stem.starts_with('.') {
        stem = hash.to_hex()[..16].to_owned();
    } else if reserved(&stem) {
        stem.push('_');
    }
    let mut candidate = format!("{stem}.{extension}");
    let mut number = 2;
    while !taken.insert(candidate.to_lowercase()) {
        candidate = format!("{stem} ({number}).{extension}");
        number += 1;
    }
    candidate
}
fn write_export(
    path: &Path,
    overwrite: bool,
    write: impl FnOnce(&mut std::fs::File) -> io::Result<()>,
) -> io::Result<()> {
    if overwrite
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("moth"))
    {
        return Err(error("Export cannot replace a MothRef board"));
    }
    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    write(temporary.as_file_mut())?;
    temporary.as_file().sync_all()?;
    if overwrite {
        temporary.persist(path)?;
    } else {
        temporary.persist_noclobber(path)?;
    }
    Ok(())
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
fn copy_pixels(
    clipboard: &mut Option<arboard::Clipboard>,
    width: u32,
    height: u32,
    bytes: &[u8],
) -> io::Result<()> {
    if clipboard.is_none() {
        *clipboard = Some(arboard::Clipboard::new().map_err(error)?);
    }
    clipboard
        .as_mut()
        .ok_or_else(|| error("Clipboard unavailable"))?
        .set_image(arboard::ImageData {
            width: width as usize,
            height: height as usize,
            bytes: std::borrow::Cow::Borrowed(bytes),
        })
        .map_err(error)
}

/// Resolves an image identity through the board's journal-backed originals.
pub fn gif_source(
    scene: &Scene,
    sources: &HashMap<BlobId, Handle>,
    id: Uuid,
) -> io::Result<Handle> {
    let hash = item(scene, id)?
        .blob()
        .ok_or_else(|| error("Expected an image"))?;
    sources
        .get(&hash)
        .copied()
        .ok_or_else(|| error("Image source unavailable"))
}

fn item(scene: &Scene, id: Uuid) -> io::Result<&Item> {
    scene.get(id).ok_or_else(|| error("Item no longer exists"))
}
pub(super) fn image_geometry(
    storage: &DesktopStorage,
    scene: &Scene,
    sources: &HashMap<BlobId, Handle>,
    ids: &[Uuid],
    mode: Geometry,
) -> io::Result<Vec<moth_scene::Command>> {
    let mut scale = None;
    let mut commands = Vec::new();
    for id in ids {
        let item = item(scene, *id)?;
        if let Some(note) = item.note() {
            if mode == Geometry::All {
                let size = moth_scene::note_size(note);
                let rect = Rect {
                    width: size[0],
                    height: size[1],
                    ..item.rect
                };
                if !rect.valid() {
                    return Err(error("Note dimensions exceed scene limits"));
                }
                commands.push(moth_scene::Command::SetRect { id: *id, rect });
                commands.push(moth_scene::Command::SetTransform {
                    id: *id,
                    transform: moth_scene::Transform {
                        note_font_size: moth_scene::NOTE_FONT_SIZE,
                        note_wrap: false,
                        ..item.transform.reset_geometry()
                    },
                });
            }
            continue;
        }
        if item.blob().is_none() {
            if mode == Geometry::All && item.stroke().is_some() {
                commands.push(moth_scene::Command::SetTransform {
                    id: *id,
                    transform: item.transform.reset_geometry(),
                });
            }
            continue;
        }
        let dimensions = if let Some(page) = item.pdf_index() {
            let handle = item
                .blob()
                .and_then(|blob| sources.get(&blob))
                .copied()
                .ok_or_else(|| error("PDF source unavailable"))?;
            let original = super::pdf::open_stored(storage, handle, None)?;
            *original
                .pages()
                .get(page as usize)
                .ok_or_else(|| error("Invalid PDF page"))?
        } else {
            raster(storage, sources, item, 1)?
                .original
                .map(|side| side as f32)
        };
        let factor = match mode {
            Geometry::Normalize => *scale.get_or_insert(item.rect.width / dimensions[0]),
            Geometry::Crop => item.rect.width / dimensions[0],
            _ => 1.,
        };
        let rect = Rect {
            width: dimensions[0] * factor,
            height: dimensions[1] * factor,
            ..item.rect
        };
        if !rect.valid() {
            return Err(error("Original dimensions exceed scene limits"));
        }
        commands.push(moth_scene::Command::SetRect { id: *id, rect });
        if matches!(mode, Geometry::Crop | Geometry::All) {
            let mut transform = item.transform;
            transform.content_scale = 1.;
            transform.content_offset = [0.; 2];
            transform.content_rotation = 0.;
            if mode == Geometry::All {
                transform = transform.reset_geometry();
            }
            commands.push(moth_scene::Command::SetTransform { id: *id, transform });
        }
    }
    Ok(commands)
}
/// Runs inside a panic boundary on the serial storage worker, with bounded raster output.
pub(super) fn run(
    storage: &DesktopStorage,
    scene: &Scene,
    sources: &HashMap<BlobId, Handle>,
    target: Target,
    clipboard: &mut Option<arboard::Clipboard>,
) -> io::Result<String> {
    match target {
        Target::NoteFile(_) => return Err(error("Note attachments require the storage worker")),
        Target::Gamut { image: id, .. } | Target::Source(id) => {
            return Err(error(format!(
                "Source of {id} is answered by the storage worker"
            )));
        }
        Target::Viewer(id) => {
            use crate::Platform;
            let item = scene
                .get(id)
                .ok_or_else(|| error("Image no longer exists"))?;
            let path = viewer_image(storage, sources, item)?;
            crate::Desktop.open_image(&path)?;
            return Ok("Image opened in system viewer".into());
        }
        Target::Archive {
            path,
            ids,
            overwrite,
        } => {
            write_export(&path, overwrite, |file| {
                let mut zip = zip::ZipWriter::new(file);
                let mut taken = std::collections::HashSet::new();
                for (item, hash) in originals(scene, &ids) {
                    let handle = sources
                        .get(&hash)
                        .ok_or_else(|| error("Image source unavailable"))?;
                    let mut source = storage.open(*handle)?;
                    let length = source.seek(SeekFrom::End(0))?;
                    if length > moth_format::board::MAX_RECORD {
                        return Err(error("Original exceeds export budget"));
                    }
                    source.seek(SeekFrom::Start(0))?;
                    let mut header = [0u8; 16];
                    let count = source.read(&mut header)?;
                    source.seek(SeekFrom::Start(0))?;
                    zip.start_file(
                        file_name(&item.name, hash, extension(&header[..count]), &mut taken),
                        zip::write::SimpleFileOptions::default()
                            .compression_method(zip::CompressionMethod::Stored),
                    )
                    .map_err(error)?;
                    let mut hasher = blake3::Hasher::new();
                    let mut buffer = [0u8; 64 * 1024];
                    let mut total = 0;
                    loop {
                        let n = source.read(&mut buffer)?;
                        if n == 0 {
                            break;
                        }
                        total += n as u64;
                        if total > moth_format::board::MAX_RECORD {
                            return Err(error("Original exceeds export budget"));
                        }
                        hasher.update(&buffer[..n]);
                        zip.write_all(&buffer[..n])?;
                    }
                    if hasher.finalize() != hash {
                        return Err(error("Image source changed"));
                    }
                }
                zip.finish().map_err(error)?;
                Ok(())
            })?;
        }
        Target::Info { id, point } => {
            return pixel_info(storage, scene, sources, id, point).map(|info| info.summary());
        }
        Target::Original {
            path,
            id,
            overwrite,
        } => {
            copy_original(storage, sources, item(scene, id)?, &path, overwrite)?;
        }
        Target::Originals { directory, ids } => {
            // A fresh directory makes collisions and partial exports visible without replacing files.
            std::fs::create_dir(&directory)?;
            let mut taken = std::collections::HashSet::new();
            for (item, hash) in originals(scene, &ids) {
                let handle = sources
                    .get(&hash)
                    .ok_or_else(|| error("Image source unavailable"))?;
                let mut header = [0u8; 16];
                let count = storage.open(*handle)?.read(&mut header)?;
                let name = file_name(&item.name, hash, extension(&header[..count]), &mut taken);
                copy_original(storage, sources, item, &directory.join(name), false)?;
            }
        }
        Target::GifClipboard(id, index) | Target::GifFrame { id, index, .. } => {
            let source = gif_source(scene, sources, id)?;
            let frame = moth_io::gif_animation::Reader::default()
                .frame(storage, source, index)
                .map_err(error)?;
            if let Target::GifFrame { path, .. } = target {
                if !path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
                {
                    return Err(error("GIF frame export requires a .png destination"));
                }
                let mut bytes = Vec::new();
                image::ImageEncoder::write_image(
                    image::codecs::png::PngEncoder::new(&mut bytes),
                    frame.as_raw(),
                    frame.width(),
                    frame.height(),
                    image::ExtendedColorType::Rgba8,
                )
                .map_err(error)?;
                write_export(&path, false, |file| file.write_all(&bytes))?;
            } else {
                copy_pixels(clipboard, frame.width(), frame.height(), frame.as_raw())?;
            }
        }
        Target::Clipboard(id) | Target::Sample { id, .. } | Target::InspectSample { id, .. } => {
            let decoded = raster(storage, sources, item(scene, id)?, moth_io::MAX_SIDE)?;
            let mip = decoded
                .mips
                .first()
                .ok_or_else(|| error("No image pixels"))?;
            if let Target::Sample { point, .. } | Target::InspectSample { point, .. } = target {
                let uv = item(scene, id)?
                    .source_uv(point, decoded.original)
                    .ok_or_else(|| error("No image pixel at this position"))?;
                if !uv.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)) {
                    return Err(error("Invalid sample position"));
                }
                let x = (uv[0] * mip.width as f32) as u32;
                let y = (uv[1] * mip.height as f32) as u32;
                let offset =
                    ((y.min(mip.height - 1) * mip.width + x.min(mip.width - 1)) * 4) as usize;
                let p = &mip.bytes[offset..offset + 3];
                let (hex, rgb, hsv) = color([p[0], p[1], p[2]]);
                let Target::Sample { format, .. } = target else {
                    return Ok(format!("{hex} | {rgb} | {hsv}"));
                };
                if clipboard.is_none() {
                    *clipboard = Some(arboard::Clipboard::new().map_err(error)?);
                }
                let clipboard = clipboard
                    .as_mut()
                    .ok_or_else(|| error("Clipboard unavailable"))?;
                clipboard
                    .set_text(match format {
                        ColorFormat::Hex => hex.clone(),
                        ColorFormat::Rgb => rgb.clone(),
                        ColorFormat::Hsv => hsv.clone(),
                    })
                    .map_err(error)?;
                return Ok(format!("{hex} · {rgb} · {hsv}"));
            }
            copy_pixels(clipboard, mip.width, mip.height, &mip.bytes)?;
        }
        Target::Scene {
            path,
            ids,
            region,
            side,
            with_overlays,
            overwrite,
        } => {
            let items = picture_items(scene, &ids)?;
            let bounds = bounds(&items, region)?;
            let svg = svg(storage, sources, &items, bounds, side, with_overlays, None)?;
            write_picture(&path, &svg, overwrite)?;
        }
        Target::EditedImages {
            directory,
            ids,
            side,
            with_overlays,
            format,
        } => {
            let items = picture_items(scene, &ids)?;
            let mut images = items
                .into_iter()
                .filter_map(|item| Some((item, item.blob()?)))
                .peekable();
            if images.peek().is_none() {
                return Err(error("No images to export"));
            }
            std::fs::create_dir(&directory)?;
            let mut taken = std::collections::HashSet::new();
            for (item, hash) in images {
                let name = file_name(&item.name, hash, format.extension(), &mut taken);
                let items = [item];
                let svg = svg(
                    storage,
                    sources,
                    &items,
                    bounds(&items, None)?,
                    side,
                    with_overlays,
                    None,
                )?;
                write_picture(&directory.join(name), &svg, false)?;
            }
        }
    }
    Ok(String::new())
}

fn render_picture(svg: &str) -> io::Result<resvg::tiny_skia::Pixmap> {
    let mut options = resvg::usvg::Options::default();
    load_note_fonts(&mut options);
    let tree = resvg::usvg::Tree::from_str(svg, &options).map_err(error)?;
    let size = tree.size().to_int_size();
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size.width(), size.height())
        .ok_or_else(|| error("Export allocation failed"))?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap)
}

/// Hash the inputs used by the preview branch of svg, in paint order. Filenames,
/// source URLs, marks and composition guides never appear in the rendered PNG.
fn preview_key(items: &[&Item]) -> blake3::Hash {
    let mut hash = blake3::Hasher::new();
    for item in items {
        let r = item.rect;
        let t = item.transform;
        for value in [r.x, r.y, r.width, r.height, t.rotation, t.opacity] {
            hash.update(&value.to_le_bytes());
        }
        if let Some(key) = item.render_key() {
            hash.update(b"i").update(key.as_bytes());
            hash.update(&[
                t.grayscale as u8,
                t.sampling as u8,
                t.flip[0] as u8,
                t.flip[1] as u8,
            ]);
            for value in [
                t.content_scale,
                t.content_rotation,
                t.content_offset[0],
                t.content_offset[1],
            ] {
                hash.update(&value.to_le_bytes());
            }
        } else if let Some(group) = item.group_style() {
            hash.update(b"g").update(&group.color.to_le_bytes());
            hash.update(&group.title.len().to_le_bytes())
                .update(group.title.as_bytes());
        } else if let Some(text) = item.note() {
            hash.update(b"n")
                .update(&item.note_font_size().to_le_bytes());
            hash.update(&[t.note_kind as u8, t.note_wrap as u8, t.note_markup as u8]);
            hash.update(&text.len().to_le_bytes())
                .update(text.as_bytes());
        } else if let Some(stroke) = item.stroke() {
            hash.update(b"s")
                .update(&stroke.color)
                .update(&stroke.width.to_le_bytes());
            hash.update(&[t.flip[0] as u8, t.flip[1] as u8]);
            hash.update(&stroke.points.len().to_le_bytes());
            for value in stroke.points.iter().flatten() {
                hash.update(&value.to_le_bytes());
            }
        } else if let Some(gamut) = item.gamut() {
            hash.update(b"c").update(&gamut.colors.len().to_le_bytes());
            for (rgb, _) in &gamut.colors {
                hash.update(rgb);
            }
        }
    }
    hash.finalize()
}

// A placeholder should be retried even after the board is reopened.
const PARTIAL: &[u8] = b"tEXtMothRefPartial\x001";

/// Reuse small rasters between saves. Limit decoded pixels independently of board size.
#[derive(Default)]
pub(super) struct PreviewCache {
    // At most one encoded record (MAX_PREVIEW) per open board.
    last: Option<(blake3::Hash, Arc<[u8]>)>,
    incomplete: bool,
    #[cfg(test)]
    pub(super) renders: usize,
    images: HashMap<BlobId, (u64, moth_io::Decoded)>,
    clock: u64,
    bytes: usize,
}
impl PreviewCache {
    pub(super) fn restore(&mut self, scene: &Scene, preview: moth_format::board::Preview) {
        let Some(picture) = preview.composite() else {
            return;
        };
        if preview.items as usize != scene.len()
            || scene.is_empty()
            || picture.image[..picture.image.len().min(128)]
                .windows(PARTIAL.len())
                .any(|w| w == PARTIAL)
            || moth_io::decode(&picture.image, 256).is_err()
        {
            return;
        }
        if let Ok(items) = picture_items(scene, &[])
            && let Ok(bytes) = moth_format::board::encode_preview(&preview)
        {
            self.last = Some((preview_key(&items), bytes.into()));
        }
    }

    pub(super) fn record(
        &mut self,
        storage: &DesktopStorage,
        sources: &HashMap<BlobId, Handle>,
        scene: &Scene,
    ) -> io::Result<Arc<[u8]>> {
        use moth_format::board;
        let items = picture_items(scene, &[])?;
        let key = preview_key(&items);
        if let Some((saved, bytes)) = &self.last
            && *saved == key
        {
            return Ok(bytes.clone());
        }
        self.incomplete = false;
        let thumbnails = if items.is_empty() {
            Vec::new()
        } else {
            vec![render_preview(storage, sources, &items, self)?]
        };
        let bytes: Arc<[u8]> = board::encode_preview(&board::Preview {
            items: items.len() as u32,
            thumbnails,
        })
        .map_err(error)?
        .into();
        if !self.incomplete {
            self.last = Some((key, bytes.clone()));
        }
        Ok(bytes)
    }

    fn image(
        &mut self,
        item: &Item,
        side: u32,
        load: impl FnOnce(u32) -> io::Result<moth_io::Decoded>,
    ) -> io::Result<&moth_io::Decoded> {
        let key = item
            .render_key()
            .ok_or_else(|| error("Missing preview key"))?;
        self.clock += 1;
        if self.images.get(&key).is_none_or(|(_, d)| {
            let m = &d.mips[0];
            m.width.max(m.height) < side.min(d.original[0].max(d.original[1]))
        }) {
            let mut decoded = if item.pdf_index().is_none() {
                moth_io::LodCache::shared().lookup(key, moth_io::ImageFormat::Rgba8, side)
            } else {
                None
            }
            .map(Ok)
            .unwrap_or_else(|| load(side))?;
            decoded.mips.truncate(1);
            let mip = decoded
                .mips
                .first()
                .ok_or_else(|| error("No preview pixels"))?;
            if let Some((_, old)) = self.images.remove(&key) {
                self.bytes -= old.mips[0].bytes.len();
            }
            self.bytes += mip.bytes.len();
            while self.bytes > 16 * 1024 * 1024 || self.images.len() >= 4096 {
                let Some((&old, _)) = self.images.iter().min_by_key(|(_, entry)| entry.0) else {
                    break;
                };
                if let Some((_, d)) = self.images.remove(&old) {
                    self.bytes -= d.mips[0].bytes.len();
                }
            }
            self.images.insert(key, (self.clock, decoded));
        }
        let entry = self
            .images
            .get_mut(&key)
            .ok_or_else(|| error("Missing preview"))?;
        entry.0 = self.clock;
        Ok(&entry.1)
    }
}
/// Library can show placeholders but must retry missing sources on the next launch.
pub(super) fn board_preview(
    storage: &DesktopStorage,
    sources: &HashMap<BlobId, Handle>,
    scene: &Scene,
) -> io::Result<(moth_format::board::Thumbnail, bool)> {
    let mut cache = PreviewCache::default();
    let picture = render_preview(storage, sources, &picture_items(scene, &[])?, &mut cache)?;
    Ok((picture, !cache.incomplete))
}

fn render_preview(
    storage: &DesktopStorage,
    sources: &HashMap<BlobId, Handle>,
    items: &[&Item],
    cache: &mut PreviewCache,
) -> io::Result<moth_format::board::Thumbnail> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        #[cfg(test)]
        {
            cache.renders += 1;
        }
        let bounds = bounds(items, None)?;
        let content = svg(storage, sources, items, bounds, 256, false, Some(cache))?;
        let pixels = render_picture(&content)?;
        let (width, height) = (pixels.width(), pixels.height());
        let mut image = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut image, width, height);
            encoder.set_color(png::ColorType::Rgba);
            if cache.incomplete {
                encoder
                    .add_text_chunk("MothRefPartial".into(), "1".into())
                    .map_err(error)?;
            }
            encoder
                .add_text_chunk("MothRef".into(), "board-v1".into())
                .map_err(error)?;
            encoder
                .write_header()
                .map_err(error)?
                .write_image_data(&pixels.take_demultiplied())
                .map_err(error)?;
        }
        Ok(moth_format::board::Thumbnail {
            width: width as u16,
            height: height as u16,
            image,
        })
    }))
    .unwrap_or_else(|_| Err(error("Board preview failed")))
}

fn write_picture(path: &Path, svg: &str, overwrite: bool) -> io::Result<()> {
    let ext = path
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or_default();
    if ext.eq_ignore_ascii_case("svg") {
        return write_export(path, overwrite, |file| file.write_all(svg.as_bytes()));
    }
    let is_pdf = ext.eq_ignore_ascii_case("pdf");
    let is_jpeg = ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg");
    if !is_pdf && !is_jpeg && !ext.eq_ignore_ascii_case("png") {
        return Err(error("Choose a .png, .jpg, .jpeg, .svg or .pdf filename"));
    }
    let pixmap = render_picture(svg)?;
    if is_pdf {
        write_export(path, overwrite, |file| pdf(file, &pixmap))
    } else if is_jpeg {
        let rgb: Vec<u8> = pixmap
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(rgb_on_white)
            .collect();
        write_export(path, overwrite, |file| {
            image::codecs::jpeg::JpegEncoder::new_with_quality(file, 92)
                .encode(
                    &rgb,
                    pixmap.width(),
                    pixmap.height(),
                    image::ExtendedColorType::Rgb8,
                )
                .map_err(error)
        })
    } else {
        let bytes = pixmap.encode_png().map_err(error)?;
        write_export(path, overwrite, |file| file.write_all(&bytes))
    }
}

// tiny-skia already premultiplied the color by alpha.
fn rgb_on_white([r, g, b, alpha]: &[u8; 4]) -> [u8; 3] {
    [*r, *g, *b].map(|channel| channel.saturating_add(255 - alpha))
}

// A single raster page shares the PNG/SVG bounds and raster budget.
fn pdf(file: &mut std::fs::File, pixmap: &resvg::tiny_skia::Pixmap) -> io::Result<()> {
    file.write_all(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n")?;
    let (w, h) = (pixmap.width(), pixmap.height());
    let draw = format!("q {w} 0 0 {h} 0 0 cm /Im0 Do Q\n");
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Resources << /XObject << /Im0 5 0 R >> >> /Contents 4 0 R >>"
        ),
        format!("<< /Length {} >>\nstream\n{draw}endstream", draw.len()),
    ];
    let mut offsets = vec![0];
    for (index, object) in objects.iter().enumerate() {
        offsets.push(file.stream_position()?);
        writeln!(file, "{} 0 obj\n{object}\nendobj", index + 1)?;
    }
    offsets.push(file.stream_position()?);
    writeln!(
        file,
        "5 0 obj\n<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length {} >>\nstream",
        u64::from(w) * u64::from(h) * 3
    )?;
    let mut row = Vec::with_capacity(w as usize * 3);
    for pixels in pixmap.data().chunks_exact(w as usize * 4) {
        row.clear();
        for p in pixels.as_chunks::<4>().0 {
            row.extend(rgb_on_white(p));
        }
        file.write_all(&row)?;
    }
    file.write_all(b"\nendstream\nendobj\n")?;
    let xref = file.stream_position()?;
    writeln!(file, "xref\n0 6\n0000000000 65535 f ")?;
    for offset in &offsets[1..] {
        writeln!(file, "{offset:010} 00000 n ")?;
    }
    write!(
        file,
        "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
    )
}
fn extension(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"%PDF-") {
        "pdf"
    } else if bytes.starts_with(b"\x89PNG") {
        "png"
    } else if bytes.starts_with(b"\xff\xd8") {
        "jpg"
    } else if bytes.starts_with(b"GIF8") {
        "gif"
    } else if bytes.starts_with(b"BM") {
        "bmp"
    } else if bytes.starts_with(b"RIFF") {
        "webp"
    } else if image::guess_format(bytes).ok() == Some(image::ImageFormat::Avif) {
        "avif"
    } else {
        "mothrgba"
    }
}

#[cfg(test)]
#[test]
fn avif_originals_keep_their_real_extension() {
    assert_eq!(
        extension(&include_bytes!("../../../corpus/images/still.avif")[..16]),
        "avif"
    );
    assert_eq!(
        extension(&include_bytes!("../../../corpus/images/alpha.avif")[..16]),
        "avif"
    );
}
fn bounds(items: &[&Item], region: Option<Rect>) -> io::Result<Rect> {
    if let Some(rect) = region {
        return rect
            .valid()
            .then_some(rect)
            .ok_or_else(|| error("Invalid export region"));
    }
    let first = items.first().ok_or_else(|| error("Board is empty"))?;
    let mut min = first
        .rect
        .rotated_envelope(first.transform.rotation)
        .lower();
    let mut max = first
        .rect
        .rotated_envelope(first.transform.rotation)
        .upper();
    for item in items {
        let b = item.rect.rotated_envelope(item.transform.rotation);
        for i in 0..2 {
            min[i] = min[i].min(b.lower()[i]);
            max[i] = max[i].max(b.upper()[i]);
        }
    }
    let rect = Rect {
        x: min[0],
        y: min[1],
        width: max[0] - min[0],
        height: max[1] - min[1],
    };
    rect.valid()
        .then_some(rect)
        .ok_or_else(|| error("Export bounds exceed budget"))
}
fn note_svg_text(line: &str) -> String {
    let body = line.trim_start_matches([' ', '\t']);
    let indent = &line[..line.len() - body.len()];
    match body.chars().next() {
        Some(marker @ ('□' | '▣')) => format!(
            r#"{indent}<tspan font-family="Hack">{marker}</tspan>{}"#,
            escape(&body[marker.len_utf8()..])
        ),
        _ => escape(line),
    }
}

fn note_export_width(line: &str, size: f32, options: &resvg::usvg::Options) -> io::Result<f32> {
    if line.trim().is_empty() {
        return Ok(0.);
    }
    let source = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><text xml:space="preserve" y="{size}" font-family="Noto Sans" font-size="{size}">{}</text></svg>"#,
        note_svg_text(line)
    );
    let tree = resvg::usvg::Tree::from_str(&source, options).map_err(error)?;
    Ok(tree
        .root()
        .abs_bounding_box()
        .map_or(0., |bounds| bounds.width()))
}
fn note_export_lines(
    text: &str,
    size: f32,
    width: f32,
    options: &resvg::usvg::Options,
) -> io::Result<Vec<String>> {
    let measure = |line: &str| note_export_width(line, size, options);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            lines.push(String::new());
            continue;
        }
        let ends: Vec<_> = paragraph
            .char_indices()
            .map(|(i, c)| i + c.len_utf8())
            .collect();
        let mut start = 0;
        while start < ends.len() {
            let begin = if start == 0 { 0 } else { ends[start - 1] };
            // Exponential probing bounds shaping work even for a 32 KiB line in a narrow frame.
            let mut fit = start + 1;
            let mut high = fit;
            while high < ends.len() && measure(&paragraph[begin..ends[high - 1]])? <= width {
                fit = high;
                high = (start + (high - start) * 2).min(ends.len());
            }
            if measure(&paragraph[begin..ends[high - 1]])? <= width {
                fit = high;
            } else {
                while high > fit + 1 {
                    let middle = fit + (high - fit) / 2;
                    if measure(&paragraph[begin..ends[middle - 1]])? <= width {
                        fit = middle;
                    } else {
                        high = middle;
                    }
                }
            }
            if fit < ends.len()
                && let Some(boundary) = (start..fit).rev().find(|&i| {
                    paragraph[..ends[i]]
                        .chars()
                        .next_back()
                        .is_some_and(char::is_whitespace)
                })
            {
                fit = boundary + 1;
            }
            lines.push(paragraph[begin..ends[fit - 1]].to_owned());
            start = fit;
        }
    }
    Ok(lines)
}
fn load_note_fonts(options: &mut resvg::usvg::Options) {
    let db = options.fontdb_mut();
    db.load_font_data(include_bytes!("../../moth-ui/fonts/NotoSans-Regular.ttf").to_vec());
    db.load_font_data(include_bytes!("../../moth-ui/fonts/Hack-Regular.ttf").to_vec());
    db.set_monospace_family("Hack");
}

fn note_svg(
    svg: &mut String,
    item: &Item,
    text: &str,
    options: &resvg::usvg::Options,
) -> io::Result<()> {
    use moth_scene::NoteLine;
    use std::fmt::Write as _;

    let r = item.rect;
    let size = item.note_font_size();
    let padding = item
        .transform
        .note_kind
        .padding(size, item.transform.note_wrap)
        .min(r.width.min(r.height) / 4.);
    let width = (r.width - 2. * padding).max(f32::EPSILON);
    let height = (r.height - 2. * padding).max(f32::EPSILON);
    let mut rows = Vec::new();
    let mut total_height = 0.;
    let mut longest = 0.0f32;
    for paragraph in text.split('\n') {
        let (indent, style, body) = if item.transform.note_markup {
            NoteLine::parse(paragraph)
        } else {
            ("", NoteLine::Plain, paragraph)
        };
        // shortcut: inline emphasis is flattened for vector export; the markers are
        // stripped so `**bold**` never leaks into the SVG.
        let body_plain: String = if style == NoteLine::Code {
            body.to_owned()
        } else if let Some((label, target)) = body
            .trim()
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(')'))
            .and_then(|link| link.split_once("]("))
            && !label.is_empty()
            && (target.starts_with("mothref://item/")
                || target.starts_with("file://")
                || target.starts_with('/')
                || target.as_bytes().get(1) == Some(&b':'))
        {
            // A board can be exported on a different OS from the one that created the link.
            label.to_owned()
        } else if item.transform.note_markup {
            moth_scene::inline_spans(body)
                .into_iter()
                .map(|s| s.text)
                .collect()
        } else {
            body.to_owned()
        };
        let line = format!("{indent}{}{body_plain}", style.marker());
        let font = size * style.scale();
        let wrapped = if item.transform.note_wrap {
            note_export_lines(&line, font, width, options)?
        } else {
            vec![line]
        };
        for line in wrapped {
            longest = longest.max(note_export_width(&line, font, options)?);
            rows.push((font, total_height + font, line, style));
            total_height += font * 1.3;
        }
    }
    let scale = (width / longest.max(f32::EPSILON))
        .min(height / total_height.max(f32::EPSILON))
        .min(1.);
    let x = -r.width / 2. + padding;
    let y = -r.height / 2. + padding;
    if item.transform.note_kind != moth_scene::NoteKind::Label {
        let _ = write!(
            svg,
            r##"<rect x="{}" y="{}" width="{}" height="{}" fill="#272a32" fill-opacity="0.9215686" stroke="#30343c"/>"##,
            -r.width / 2.,
            -r.height / 2.,
            r.width,
            r.height
        );
    }
    let ink = if item.transform.note_kind == moth_scene::NoteKind::Label {
        "#202229"
    } else {
        "#e0e2e7"
    };
    let _ = write!(
        svg,
        r#"<text fill="{ink}" font-family="Noto Sans" xml:space="preserve">"#
    );
    for (font, offset, line, style) in rows {
        let (x, attr) = match style {
            NoteLine::Center => (0., r#" text-anchor="middle""#),
            NoteLine::Code => (x, r#" font-family="monospace""#),
            NoteLine::Quote => (x, r#" font-style="italic""#),
            _ => (x, ""),
        };
        let _ = write!(
            svg,
            r#"<tspan{attr} x="{x}" y="{}" font-size="{}">{}</tspan>"#,
            y + offset * scale,
            font * scale,
            note_svg_text(&line)
        );
    }
    svg.push_str("</text>");
    Ok(())
}
/// Group backdrop colors by palette code, the dark theme's swatches.
const GROUP_SWATCHES: [&str; moth_scene::GROUP_COLORS as usize] = [
    "#9a9f94", "#a6c47a", "#e0b46c", "#8fb8de", "#e58fae", "#b4a0d8",
];
fn svg(
    storage: &DesktopStorage,
    sources: &HashMap<BlobId, Handle>,
    items: &[&Item],
    bounds: Rect,
    side: u32,
    with_overlays: bool,
    mut preview: Option<&mut PreviewCache>,
) -> io::Result<String> {
    let scale = side.clamp(1, 4096) as f32 / bounds.width.max(bounds.height);
    let width = (bounds.width * scale)
        .ceil()
        .clamp(1., side.clamp(1, 4096) as f32) as u32;
    let height = (bounds.height * scale)
        .ceil()
        .clamp(1., side.clamp(1, 4096) as f32) as u32;
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{width}" height="{height}" viewBox="{} {} {} {}"><defs><filter id="gray" color-interpolation-filters="linearRGB"><feColorMatrix type="saturate" values="0"/></filter></defs>"#,
        bounds.x, bounds.y, bounds.width, bounds.height
    );
    let mut note_options = resvg::usvg::Options::default();
    if items.iter().any(|item| item.note().is_some()) {
        load_note_fonts(&mut note_options);
    }
    let mut pdf = None::<(BlobId, super::pdf::Document)>;
    // Backdrops go first, outer groups before inner ones, so no tint covers an image.
    let mut groups: Vec<_> = items.iter().filter(|item| item.is_group()).collect();
    groups
        .sort_by(|a, b| (b.rect.width * b.rect.height).total_cmp(&(a.rect.width * a.rect.height)));
    for item in groups {
        let (Some(style), r) = (item.group_style(), item.rect) else {
            continue;
        };
        let swatch = style.rgb().map_or_else(
            || GROUP_SWATCHES[style.color as usize % GROUP_SWATCHES.len()].to_owned(),
            |[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}"),
        );
        svg.push_str(&format!(
            r##"<rect x="{}" y="{}" width="{}" height="{}" rx="14" fill="{swatch}" fill-opacity="0.1" stroke="{swatch}" stroke-opacity="0.4"/>"##,
            r.x, r.y, r.width, r.height
        ));
        if !style.title.is_empty() {
            svg.push_str(&format!(
                r##"<text x="{}" y="{}" fill="{swatch}" font-family="Noto Sans" font-size="16">{}</text>"##,
                r.x + 24.,
                r.y + 24.,
                escape(&style.title)
            ));
        }
    }
    for (index, item) in items.iter().filter(|item| !item.is_group()).enumerate() {
        let r = item.rect;
        let t = item.transform;
        let (cx, cy) = (r.x + r.width / 2., r.y + r.height / 2.);
        svg.push_str(&format!(r#"<g opacity="{}" transform="translate({cx} {cy}) rotate({})"><defs><clipPath id="c{index}"><rect x="{}" y="{}" width="{}" height="{}"/></clipPath></defs><g clip-path="url(#c{index})">"#,t.opacity,t.rotation.to_degrees(),-r.width/2.,-r.height/2.,r.width,r.height));
        if item.blob().is_some() {
            let mut load = |side: u32| -> io::Result<moth_io::Decoded> {
                Ok(if let Some(page) = item.pdf_index() {
                    let blob = item.blob().ok_or_else(|| error("PDF source unavailable"))?;
                    if pdf.as_ref().is_none_or(|(current, _)| *current != blob) {
                        drop(pdf.take());
                        let handle = *sources
                            .get(&blob)
                            .ok_or_else(|| error("PDF source unavailable"))?;
                        pdf = Some((blob, super::pdf::open_stored(storage, handle, None)?));
                    }
                    let (_, document) = pdf.as_mut().expect("PDF has been opened for this page");
                    let dimensions = *document
                        .pages()
                        .get(page as usize)
                        .ok_or_else(|| error("Invalid PDF page"))?;
                    let bitmap = document.render(page, side as u16)?;
                    moth_io::Decoded {
                        pdf_page: true,
                        hash: blob,
                        tile: None,
                        original: super::pdf::virtual_size(dimensions),
                        mips: vec![bitmap],
                        format: moth_io::ImageFormat::Rgba8,
                    }
                } else {
                    raster(storage, sources, item, side)?
                })
            };
            let original;
            let size = (r.width.max(r.height) * scale * t.content_scale).ceil();
            let decoded = if let Some(cache) = preview.as_deref_mut() {
                let side = size.clamp(1., 256.) as u32;
                match cache.image(item, side.next_power_of_two(), load) {
                    Ok(decoded) => decoded,
                    Err(e) => {
                        cache.incomplete = true;
                        tracing::debug!(%e,"unavailable image in board preview");
                        svg.push_str(&format!(
                            r#"<rect x="{}" y="{}" width="{}" height="{}" fill="gray"/></g></g>"#,
                            -r.width / 2.,
                            -r.height / 2.,
                            r.width,
                            r.height
                        ));
                        continue;
                    }
                }
            } else {
                let side = if item.pdf_index().is_some() {
                    size.clamp(1., moth_io::MAX_SIDE as f32) as u32
                } else {
                    moth_io::MAX_SIDE
                };
                original = load(side)?;
                &original
            };
            let mip = decoded
                .mips
                .first()
                .ok_or_else(|| error("No image pixels"))?;
            let mut png = Vec::new();
            moth_io::write_png(&mut png, mip.width, mip.height, &mip.bytes).map_err(error)?;
            let fit = (r.width / decoded.original[0] as f32)
                .max(r.height / decoded.original[1] as f32)
                * t.content_scale;
            let (w, h) = (
                decoded.original[0] as f32 * fit,
                decoded.original[1] as f32 * fit,
            );
            svg.push_str(&format!(r#"<g transform="rotate({}) translate({} {}) scale({} {})"><image x="{}" y="{}" width="{w}" height="{h}" image-rendering="{}" {} xlink:href="data:image/png;base64,{}"/></g>"#,t.content_rotation.to_degrees(),t.content_offset[0]*r.width,t.content_offset[1]*r.height,if t.flip[0]{-1}else{1},if t.flip[1]{-1}else{1},-w/2.,-h/2.,if t.sampling.nearest(moth_scene::Sampling::Smooth, fit * scale){"optimizeSpeed"}else{"optimizeQuality"},if t.grayscale{r#"filter="url(#gray)""#}else{""},STANDARD.encode(png)));
            let composition = t.composition;
            if with_overlays && composition.enabled && composition.opacity > 0 {
                use std::fmt::Write as _;
                let [red, green, blue] = composition.color;
                let mut path = String::new();
                composition.segments(r, t, decoded.original, |[[ax, ay], [bx, by]]| {
                    let _ = write!(
                        path,
                        "M{} {}L{} {}",
                        (ax - 0.5) * r.width,
                        (ay - 0.5) * r.height,
                        (bx - 0.5) * r.width,
                        (by - 0.5) * r.height
                    );
                });
                if !path.is_empty() {
                    let _ = write!(
                        svg,
                        r##"<path d="{path}" fill="none" stroke="#{red:02x}{green:02x}{blue:02x}" stroke-opacity="{}" stroke-width="{}"/>"##,
                        f32::from(composition.opacity) / 100.,
                        1.5 / scale
                    );
                }
            }
        } else if let Some(stroke) = item.stroke() {
            use std::fmt::Write as _;
            let [red, green, blue] = stroke.color;
            let fx = if t.flip[0] { -1. } else { 1. };
            let fy = if t.flip[1] { -1. } else { 1. };
            if let Some([x, y]) = stroke.dot_center() {
                let _ = write!(
                    svg,
                    r##"<circle cx="{}" cy="{}" r="{}" fill="#{red:02X}{green:02X}{blue:02X}"/>"##,
                    (x - 0.5) * r.width * fx,
                    (y - 0.5) * r.height * fy,
                    stroke.world_width(r) / 2.
                );
            } else {
                let _ = write!(
                    svg,
                    r##"<polyline fill="none" stroke="#{red:02X}{green:02X}{blue:02X}" stroke-width="{}" stroke-linecap="round" stroke-linejoin="round" points=""##,
                    stroke.world_width(r)
                );
                for [x, y] in &stroke.points {
                    let _ = write!(
                        svg,
                        "{},{} ",
                        (x - 0.5) * r.width * fx,
                        (y - 0.5) * r.height * fy
                    );
                }
                svg.push_str(r#""/>"#);
            }
        } else if let Some(text) = item.note() {
            note_svg(&mut svg, item, text, &note_options)?;
        } else if let Some(gamut) = item.gamut()
            && preview.is_some()
        {
            let width = r.width / gamut.colors.len().max(1) as f32;
            for (i, ([red, green, blue], _)) in gamut.colors.iter().enumerate() {
                svg.push_str(&format!(r##"<rect x="{}" y="{}" width="{width}" height="{}" fill="#{red:02x}{green:02x}{blue:02x}"/>"##,i as f32*width-r.width/2.,-r.height/2.,r.height));
            }
        }
        svg.push_str("</g></g>");
        if svg.len() > 64 * 1024 * 1024 {
            return Err(error("SVG exceeds 64 MiB export budget"));
        }
    }
    svg.push_str("</svg>");
    Ok(svg)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_tracks_paint_order_and_crop_but_ignores_image_metadata() {
        let rect = Rect {
            x: 0.,
            y: 0.,
            width: 100.,
            height: 100.,
        };
        let mut a = Item::image(blake3::hash(b"a"), rect, None);
        let b = Item::image(blake3::hash(b"b"), rect, Some(&a.z));
        let key = preview_key(&[&a, &b]);
        a.name = "renamed".into();
        a.transform.image_mark = moth_scene::ImageMark::Star;
        assert_eq!(preview_key(&[&a, &b]), key);
        assert_ne!(preview_key(&[&b, &a]), key);
        a.transform.content_scale = 2.;
        assert_ne!(preview_key(&[&a, &b]), key);
    }

    #[test]
    fn exported_file_names_are_readable_and_unique() {
        let hash = blake3::hash(b"image");
        let mut taken = std::collections::HashSet::new();
        let mut name = |n: &str, ext: &str| file_name(n, hash, ext, &mut taken);
        assert_eq!(name("fox.jpg", "jpg"), "fox.jpg");
        // Same name again, in another case, or with a different stored extension.
        assert_eq!(name("Fox.JPG", "jpg"), "Fox (2).jpg");
        assert_eq!(name("fox.jpeg", "jpg"), "fox (3).jpg");
        // The extension follows the real encoding, not the name.
        assert_eq!(name("fox.jpg", "png"), "fox.png");
        assert_eq!(name("a:b*c?.png", "png"), "a_b_c_.png");
        assert_eq!(name("dir/sub\\photo.webp", "webp"), "photo.webp");
        assert_eq!(name("CON.png", "png"), "CON_.png");
        assert_eq!(name("trailing. .gif", "gif"), "trailing.gif");
        let fallback = name("", "png");
        assert_eq!(fallback, format!("{}.png", &hash.to_hex()[..16]));
        assert_eq!(
            name(".hidden", "png"),
            format!("{} (2).png", &hash.to_hex()[..16])
        );
    }
    #[test]
    fn viewer_copy_preserves_original_replaces_edited_copy_and_bounds_slot() {
        let root = std::env::temp_dir().join(format!("moth-viewer-{}", Uuid::now_v7()));
        let storage = DesktopStorage::in_directory(root.clone());
        let handle = storage.stage_rgba(2, 1, &[255; 8]).unwrap();
        let mut bytes = Vec::new();
        storage
            .open(handle)
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        let hash = blake3::hash(&bytes);
        let item = Item::image(
            hash,
            Rect {
                x: 0.,
                y: 0.,
                width: 2.,
                height: 1.,
            },
            None,
        );
        let sources = HashMap::from([(hash, handle)]);
        let path = viewer_image(&storage, &sources, &item).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        std::fs::write(&path, b"viewer edits").unwrap();
        assert_eq!(viewer_image(&storage, &sources, &item).unwrap(), path);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let mut original = Vec::new();
        storage
            .open(handle)
            .unwrap()
            .read_to_end(&mut original)
            .unwrap();
        assert_eq!(original, bytes);
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );
        let wrong = Item::image(blake3::hash(b"wrong"), item.rect, None);
        assert!(
            viewer_image(
                &storage,
                &HashMap::from([(wrong.blob().unwrap(), handle)]),
                &wrong
            )
            .is_err()
        );
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            0
        );
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn stroke_and_formatted_note_render_in_svg() {
        let storage = DesktopStorage::in_directory(std::env::temp_dir());
        let stroke = moth_scene::Stroke::item(
            vec![[12., 90.], [108., 90.]],
            moth_scene::StrokeStyle::Pen,
            5.,
            [220, 40, 20],
            None,
        )
        .unwrap();
        let mut note = Item::text(
            "# Study\n- [x] Light",
            Rect {
                x: 1.,
                y: 1.,
                width: 105.,
                height: 70.,
            },
            None,
        );
        note.transform.note_markup = true;
        note.transform.note_font_size = 14.;
        let content = svg(
            &storage,
            &HashMap::new(),
            &[&note, &stroke],
            Rect {
                x: 0.,
                y: 0.,
                width: 120.,
                height: 100.,
            },
            120,
            false,
            None,
        )
        .unwrap();
        assert!(content.contains(">Study</tspan>"));
        assert!(content.contains(r#"font-family="Hack">▣</tspan> Light</tspan>"#));
        let mut options = resvg::usvg::Options::default();
        load_note_fonts(&mut options);
        let tree = resvg::usvg::Tree::from_str(&content, &options).unwrap();
        let mut pixmap = resvg::tiny_skia::Pixmap::new(120, 100).unwrap();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::identity(),
            &mut pixmap.as_mut(),
        );
        let sample = pixmap.pixel(60, 90).unwrap();
        assert!(
            sample.red().abs_diff(220) <= 3
                && sample.green().abs_diff(40) <= 3
                && sample.blue().abs_diff(20) <= 3
        );
        assert_eq!(pixmap.pixel(60, 99).unwrap().alpha(), 0);
    }

    #[test]
    fn exported_note_uses_link_labels_and_renders_code() {
        let mut options = resvg::usvg::Options::default();
        load_note_fonts(&mut options);
        let mut note = Item::text(
            "",
            Rect {
                x: 0.,
                y: 0.,
                width: 300.,
                height: 100.,
            },
            None,
        );
        note.transform.note_markup = true;
        let render = |text: &str| {
            let mut svg = String::from(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="100"><g transform="translate(150 50)">"#,
            );
            note_svg(&mut svg, &note, text, &options).unwrap();
            svg.push_str("</g></svg>");
            svg
        };
        let links = render(&format!(
            "[Photo](/private/a.png)\n[Board](mothref://item/{})",
            Uuid::now_v7()
        ));
        assert!(links.contains(">Photo<") && links.contains(">Board<"));
        assert!(!links.contains("/private") && !links.contains("mothref://"));
        let code = render_picture(&render("``` abc_123")).unwrap();
        let blank = render_picture(&render("")).unwrap();
        assert_ne!(code.data(), blank.data());
    }
    #[test]
    fn wrapped_note_export_uses_fixed_font_and_preserves_unicode_text() {
        let text = "one two three four пять шесть\nlast line";
        let mut options = resvg::usvg::Options::default();
        options
            .fontdb_mut()
            .load_font_data(include_bytes!("../../moth-ui/fonts/NotoSans-Regular.ttf").to_vec());
        let lines = note_export_lines(text, 24., 100., &options).unwrap();
        assert!(lines.len() > 2);
        assert_eq!(lines.concat(), text.replace('\n', ""));
        let narrow = note_export_lines("Русский", 24., 0.001, &options).unwrap();
        assert_eq!(narrow.len(), 7);
        assert_eq!(narrow.concat(), "Русский");
        let empty = note_export_lines("\n", 24., 100., &options).unwrap();
        assert_eq!(empty, ["", ""]);
    }
    #[test]
    fn color_formats_cover_hue_gray_and_black() {
        assert_eq!(
            color([255, 0, 0]),
            (
                "#FF0000".into(),
                "RGB 255, 0, 0".into(),
                "HSV 0°, 100%, 100%".into()
            )
        );
        assert_eq!(color([0, 255, 0]).2, "HSV 120°, 100%, 100%");
        assert_eq!(color([0, 0, 255]).2, "HSV 240°, 100%, 100%");
        assert_eq!(color([128; 3]).2, "HSV 0°, 0%, 50%");
        assert_eq!(color([0; 3]).2, "HSV 0°, 0%, 0%");
    }
    #[test]
    fn crop_and_all_resets_restore_original_geometry_and_preserve_appearance() {
        let root = std::env::temp_dir().join(format!("moth-reset-original-{}", Uuid::now_v7()));
        let storage = DesktopStorage::in_directory(root.clone());
        let (handle, image) = storage.stage_preview(2, 1, &[255; 8]).unwrap();
        let mut item = Item::image(
            image.hash,
            Rect {
                x: 10.,
                y: 20.,
                width: 20.,
                height: 20.,
            },
            None,
        );
        item.transform = moth_scene::Transform {
            rotation: 1.,
            flip: [true, false],
            content_scale: 2.,
            content_offset: [0.2, 0.3],
            content_rotation: 0.5,
            opacity: 0.4,
            grayscale: true,
            ..Default::default()
        };
        let id = item.id;
        let mut scene = Scene::default();
        scene.apply(moth_scene::Command::Insert(item)).unwrap();
        let sources = HashMap::from([(image.hash, handle)]);
        for mode in [Geometry::Crop, Geometry::All] {
            let commands = image_geometry(&storage, &scene, &sources, &[id], mode).unwrap();
            let mut undo = Vec::new();
            for c in commands {
                undo.push(scene.apply(c).unwrap());
            }
            let item = scene.get(id).unwrap();
            assert_eq!(item.rect.width / item.rect.height, 2.);
            assert_eq!(item.transform.content_scale, 1.);
            assert_eq!(item.transform.content_offset, [0.; 2]);
            assert_eq!(item.transform.opacity, 0.4);
            assert!(item.transform.grayscale);
            if mode == Geometry::All {
                assert_eq!(item.rect.width, 2.);
                assert_eq!(item.transform.rotation, 0.);
                assert_eq!(item.transform.flip, [false; 2]);
            } else {
                assert_eq!(item.rect.width, 20.);
                assert_eq!(item.transform.rotation, 1.);
            }
            for c in undo.into_iter().rev() {
                scene.apply(c).unwrap();
            }
            assert_eq!(scene.get(id).unwrap().rect.height, 20.);
        }
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn pdf_offsets_archive_crc_and_original_scale() {
        let root = std::env::temp_dir().join(format!("moth-export-variants-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&root).unwrap();
        let storage = DesktopStorage::in_directory(root.clone());
        let (handle, image) = storage
            .stage_preview(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255])
            .unwrap();
        let item = Item::image(
            image.hash,
            Rect {
                x: 0.,
                y: 0.,
                width: 20.,
                height: 10.,
            },
            None,
        );
        let id = item.id;
        let mut scene = Scene::default();
        scene.apply(moth_scene::Command::Insert(item)).unwrap();
        let sources = HashMap::from([(image.hash, handle)]);
        let path = root.join("board.pdf");
        run(
            &storage,
            &scene,
            &sources,
            Target::Scene {
                overwrite: false,
                path: path.clone(),
                ids: vec![id],
                region: None,
                side: 2,
                with_overlays: false,
            },
            &mut None,
        )
        .unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.starts_with("%PDF-1.4"));
        assert!(text.contains("/MediaBox [0 0 2 1]"));
        let xref = text
            .rsplit_once("startxref\n")
            .unwrap()
            .1
            .lines()
            .next()
            .unwrap()
            .parse::<usize>()
            .unwrap();
        assert!(bytes[xref..].starts_with(b"xref\n0 6\n"));
        let offsets = std::str::from_utf8(&bytes[xref..])
            .unwrap()
            .lines()
            .skip(3)
            .take(5);
        for (i, line) in offsets.enumerate() {
            let offset = line[..10].parse::<usize>().unwrap();
            assert!(bytes[offset..].starts_with(format!("{} 0 obj", i + 1).as_bytes()));
        }
        assert!(bytes.windows(6).any(|w| w == [255, 0, 0, 0, 255, 0]));
        assert!(
            run(
                &storage,
                &scene,
                &sources,
                Target::Scene {
                    overwrite: false,
                    path: path.clone(),
                    ids: vec![],
                    region: None,
                    side: 2,
                    with_overlays: false,
                },
                &mut None
            )
            .is_err()
        );
        let path = root.join("originals.zip");
        run(
            &storage,
            &scene,
            &sources,
            Target::Archive {
                overwrite: false,
                path: path.clone(),
                ids: vec![id],
            },
            &mut None,
        )
        .unwrap();
        let mut archive = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        assert_eq!(archive.len(), 1);
        let mut original_bytes = Vec::new();
        archive
            .by_index(0)
            .unwrap()
            .read_to_end(&mut original_bytes)
            .unwrap();
        assert_eq!(blake3::hash(&original_bytes), image.hash);
        let commands = image_geometry(&storage, &scene, &sources, &[id], Geometry::Scale).unwrap();
        assert!(
            matches!(commands[0],moth_scene::Command::SetRect{rect,..} if rect.width==2.&&rect.height==1.)
        );
        let info = run(
            &storage,
            &scene,
            &sources,
            Target::Info {
                id,
                point: [15., 5.],
            },
            &mut None,
        )
        .unwrap();
        assert!(info.contains("X 1 Y 0"));
        assert!(info.contains("2 × 1"));
        drop(archive);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn scene_region_svg_and_original_exports_preserve_content() {
        let root = std::env::temp_dir().join(format!("moth-export-scene-{}", Uuid::now_v7()));
        std::fs::create_dir(&root).unwrap();
        let storage = DesktopStorage::in_directory(root.clone());
        let (handle, decoded) = storage
            .stage_preview(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255])
            .unwrap();
        let image = Item::image(
            decoded.hash,
            Rect {
                x: 0.,
                y: 0.,
                width: 2.,
                height: 1.,
            },
            None,
        );
        let id = image.id;
        let mut scene = Scene::default();
        scene.apply(moth_scene::Command::Insert(image)).unwrap();
        let sources = HashMap::from([(decoded.hash, handle)]);
        let mut clipboard = None;
        let png = root.join("scene.png");
        run(
            &storage,
            &scene,
            &sources,
            Target::Scene {
                overwrite: false,
                path: png.clone(),
                ids: vec![id],
                region: None,
                side: 2,
                with_overlays: false,
            },
            &mut clipboard,
        )
        .unwrap();
        let rendered = moth_io::decode(&std::fs::read(&png).unwrap(), 2).unwrap();
        assert_eq!(rendered.original, [2, 1]);
        assert_eq!(rendered.mips[0].bytes, [255, 0, 0, 255, 0, 255, 0, 255]);
        let crop = root.join("crop.png");
        run(
            &storage,
            &scene,
            &sources,
            Target::Scene {
                overwrite: false,
                path: crop.clone(),
                ids: vec![],
                region: Some(Rect {
                    x: 1.,
                    y: 0.,
                    width: 1.,
                    height: 1.,
                }),
                side: 1,
                with_overlays: false,
            },
            &mut clipboard,
        )
        .unwrap();
        let rendered = moth_io::decode(&std::fs::read(crop).unwrap(), 1).unwrap();
        assert_eq!(rendered.mips[0].bytes, [0, 255, 0, 255]);
        let svg_path = root.join("scene.svg");
        run(
            &storage,
            &scene,
            &sources,
            Target::Scene {
                overwrite: false,
                path: svg_path.clone(),
                ids: vec![],
                region: None,
                side: 2,
                with_overlays: false,
            },
            &mut clipboard,
        )
        .unwrap();
        let svg = std::fs::read_to_string(svg_path).unwrap();
        assert!(svg.contains("data:image/png;base64,"));
        assert!(svg.contains("clip-path"));
        let original_path = root.join("original.png");
        run(
            &storage,
            &scene,
            &sources,
            Target::Original {
                overwrite: false,
                path: original_path.clone(),
                id,
            },
            &mut clipboard,
        )
        .unwrap();
        assert_eq!(
            std::fs::read(original_path).unwrap(),
            original(&storage, &sources, scene.get(id).unwrap()).unwrap()
        );
        let directory = root.join("originals");
        run(
            &storage,
            &scene,
            &sources,
            Target::Originals {
                directory: directory.clone(),
                ids: vec![],
            },
            &mut clipboard,
        )
        .unwrap();
        assert_eq!(std::fs::read_dir(directory).unwrap().count(), 1);
        // A chosen image alone: its own name, the extension of its real encoding.
        let picked = root.join("picked");
        run(
            &storage,
            &scene,
            &sources,
            Target::Originals {
                directory: picked.clone(),
                ids: vec![id],
            },
            &mut clipboard,
        )
        .unwrap();
        let names: Vec<_> = std::fs::read_dir(&picked)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names.len(), 1);
        assert!(names[0].ends_with(".png"), "{names:?}");
        let mut notes = Scene::default();
        notes
            .apply(moth_scene::Command::Insert(Item::text(
                "<& Привет",
                Rect {
                    x: 0.,
                    y: 0.,
                    width: 160.,
                    height: 31.2,
                },
                None,
            )))
            .unwrap();
        let note_svg = root.join("notes.svg");
        run(
            &storage,
            &notes,
            &HashMap::new(),
            Target::Scene {
                overwrite: false,
                path: note_svg.clone(),
                ids: vec![],
                region: None,
                side: 160,
                with_overlays: false,
            },
            &mut clipboard,
        )
        .unwrap();
        assert!(
            std::fs::read_to_string(note_svg)
                .unwrap()
                .contains("&lt;&amp; Привет")
        );
        let note_png = root.join("notes.png");
        run(
            &storage,
            &notes,
            &HashMap::new(),
            Target::Scene {
                overwrite: false,
                path: note_png.clone(),
                ids: vec![],
                region: None,
                side: 160,
                with_overlays: false,
            },
            &mut clipboard,
        )
        .unwrap();
        let rendered = moth_io::decode(&std::fs::read(note_png).unwrap(), 160).unwrap();
        assert!(
            rendered.mips[0]
                .bytes
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] > 0)
        );
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn jpeg_export_composites_transparency_over_white() {
        let directory = tempfile::tempdir().unwrap();
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="16"><rect width="16" height="16" fill="#ff0000" fill-opacity="0.5"/></svg>"##;
        for extension in ["jpg", "JPEG"] {
            let path = directory.path().join(format!("picture.{extension}"));
            write_picture(&path, svg, false).unwrap();
            let bytes = std::fs::read(path).unwrap();
            let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
                .unwrap()
                .to_rgb8();
            assert_eq!(image.dimensions(), (32, 16));
            for (pixel, expected) in [
                (image.get_pixel(4, 8), [255, 127, 127]),
                (image.get_pixel(28, 8), [255; 3]),
            ] {
                assert!(
                    pixel
                        .0
                        .into_iter()
                        .zip(expected)
                        .all(|(value, expected)| value.abs_diff(expected) <= 4)
                );
            }
        }
    }

    #[test]
    fn escaped_notes_and_exclusive_writes() {
        assert_eq!(escape("<&\""), "&lt;&amp;&quot;");
        let path = std::env::temp_dir().join(format!("moth-export-{}", Uuid::now_v7()));
        write_export(&path, false, |file| file.write_all(b"original")).unwrap();
        assert!(write_export(&path, false, |file| file.write_all(b"replacement")).is_err());
        assert!(
            write_export(&path, true, |file| {
                file.write_all(b"incomplete")?;
                Err(error("export failed"))
            })
            .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
        write_export(&path, true, |file| file.write_all(b"replacement")).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"replacement");
        std::fs::remove_file(path).unwrap();
    }
}
