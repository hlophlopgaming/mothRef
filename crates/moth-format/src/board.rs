// SPDX-License-Identifier: GPL-3.0-or-later
//! Versioned append-only records. A checksummed footer commits one record.
use crate::ReadSeek;
use moth_scene::{
    ArrowAttachment, BlobId, Command, ConnectedStroke, Content, Gamut, Group, ImageMark, Item,
    NoteKind, Rect, Scene, Source, Stroke, Transform, Uuid,
};
use std::{
    collections::HashMap,
    io::{self, SeekFrom, Write},
};

/// Schema the writer produces. Boards with an older header are compacted to it before
/// a checkpoint is appended, so a file never mixes record layouts across headers.
pub const SCHEMA: u8 = 17;
const HEADER: &[u8; 16] = b"MOTH\x11\0\0\0\0\0\0\0\0\0\0\0";
const HEADER_V16: &[u8; 16] = b"MOTH\x10\0\0\0\0\0\0\0\0\0\0\0";
const HEADER_V15: &[u8; 16] = b"MOTH\x0f\0\0\0\0\0\0\0\0\0\0\0";
const HEADER_V14: &[u8; 16] = b"MOTH\x0e\0\0\0\0\0\0\0\0\0\0\0";
const HEADER_V13: &[u8; 16] = b"MOTH\x0d\0\0\0\0\0\0\0\0\0\0\0";
/// Schema-12 boards use only the low bit of the note wrap byte.
const HEADER_V12: &[u8; 16] = b"MOTH\x0c\0\0\0\0\0\0\0\0\0\0\0";
/// Schema-11 boards predate note card colors.
const HEADER_V11: &[u8; 16] = b"MOTH\x0b\0\0\0\0\0\0\0\0\0\0\0";
const HEADER_V10: &[u8; 16] = b"MOTH\x0a\0\0\0\0\0\0\0\0\0\0\0";
const HEADER_V9: &[u8; 16] = b"MOTH\x09\0\0\0\0\0\0\0\0\0\0\0";
/// Schema-8 boards predate image sources.
const HEADER_V8: &[u8; 16] = b"MOTH\x08\0\0\0\0\0\0\0\0\0\0\0";
const HEADER_V7: &[u8; 16] = b"MOTH\x07\0\0\0\0\0\0\0\0\0\0\0";
/// Schema-6 boards predate the board preview record.
const HEADER_V6: &[u8; 16] = b"MOTH\x06\0\0\0\0\0\0\0\0\0\0\0";
/// Schema-5 boards predate groups.
const HEADER_V5: &[u8; 16] = b"MOTH\x05\0\0\0\0\0\0\0\0\0\0\0";
/// Schema-4 boards predate sampling and fixed-width notes.
const HEADER_V4: &[u8; 16] = b"MOTH\x04\0\0\0\0\0\0\0\0\0\0\0";
/// Schema-3 boards predate appearance and source names.
const HEADER_V3: &[u8; 16] = b"MOTH\x03\0\0\0\0\0\0\0\0\0\0\0";
/// Schema-2 boards predate notes; the reader still accepts them.
const HEADER_V2: &[u8; 16] = b"MOTH\x02\0\0\0\0\0\0\0\0\0\0\0";
/// Schema-1 boards predate content transforms; the reader still accepts them.
const HEADER_V1: &[u8; 16] = b"MOTH\x01\0\0\0\0\0\0\0\0\0\0\0";
const FOOTER: &[u8; 8] = b"MOTHEND1";
/// Bytes each record's commit footer adds after its payload.
pub const FOOTER_SIZE: u64 = 96;
/// Bounds allocations even for malicious input lengths.
pub const MAX_RECORD: u64 = 256 * 1024 * 1024;
/// Record kind of the board preview (schema 7): a rebuildable summary written last by
/// every save, so the library reads a card from the end of the file.
pub const PREVIEW: u8 = 4;
/// A checked group of PDF page inserts made visible by one durable footer.
pub const PDF_IMPORT: u8 = 5;
/// Largest preview record.
pub const MAX_PREVIEW: u64 = 1024 * 1024;
/// Thumbnails a preview holds at most.
pub const MAX_THUMBNAILS: usize = 4;
/// Longest side of a preview thumbnail, in pixels.
pub const MAX_THUMBNAIL_SIDE: u16 = 256;
const PREVIEW_VERSION: u8 = 1;
/// Longest accepted image command payload: the largest fractional index plus its fixed
/// fields and, from schema 6, the parent id.
const MAX_COMMAND: u64 = 5219 + 16 + SOURCE_BLOCK;
/// Largest source block of a schema-9 image insert: kind, then one or two
/// length-prefixed strings.
const SOURCE_BLOCK: u64 = 1 + 2 * (2 + moth_scene::MAX_SOURCE as u64);
/// Longest fractional index any insert may carry.
const MAX_INDEX: usize = 4096;
/// Bytes of a group insert before its title: tag, id, rectangle, color and u16 length.
const INSERT_GROUP_FIXED: usize = 1 + 16 + 16 + 1 + 2;
/// Bytes of fixed command fields after the tag, before a schema-2 insert's fractional index.
const INSERT_V2_FIXED: usize = 86;
/// Bytes of fixed fields before a text insert's fractional index: tag, id, u32 length,
/// rectangle and transform (the UTF-8 text sits between the length and the rectangle).
const INSERT_TEXT_FIXED: usize = 1 + 16 + 4 + 16 + 32;
/// Longest accepted text insert or SetText command (text plus a fractional index).
const MAX_TEXT_COMMAND: u64 =
    INSERT_TEXT_FIXED as u64 + moth_scene::MAX_NOTE_BYTES as u64 + 4096 + 1026 + 16;
const COMPOSITION_PREFIX: usize = 16;
/// Bytes of fixed command fields in a legacy transform record.
const SET_TRANSFORM_LEN: usize = 1 + 16 + 21;
/// Distinguishes unsupported files from recoverable torn tails.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Storage failures must reach the UI without acknowledging a mutation.
    #[error("board I/O: {0}")]
    Io(#[from] io::Error),
    /// Version checks prevent accidental interpretation of future formats.
    #[error("invalid or unsupported MothRef board")]
    Invalid,
    /// Limits bound both disk records and metadata.
    #[error("board record exceeds budget")]
    Budget,
    /// Invalid scene commands never partially mutate a board.
    #[error(transparent)]
    Scene(#[from] moth_scene::SceneError),
}
/// Original bytes stay in storage; only their locations live in memory.
#[derive(Clone, Copy, Debug)]
pub struct Blob {
    /// Offset into the byte stream, independent of native paths.
    pub offset: u64,
    /// Original encoded length, checked before allocation.
    pub length: u64,
}
/// Recovered metadata and source locations; no decoded pixels.
pub struct Board {
    /// All changes were replayed through the command layer.
    pub scene: Scene,
    /// Content-addressed original data, deduplicated per board.
    pub blobs: HashMap<BlobId, Blob>,
    /// True when bytes after the last committed footer were ignored.
    pub recovered: bool,
}
/// What the library shows for a board without reading it: the item count and up to
/// four small images. It is derived data; a reader may ignore it, and a missing or
/// stale preview only means the board is read in full.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Preview {
    /// Items on the board when it was saved.
    pub items: u32,
    /// Up to [`MAX_THUMBNAILS`] thumbnails, in the board's order.
    pub thumbnails: Vec<Thumbnail>,
}
impl Preview {
    /// A complete board rendering, distinguished from older samples by PNG metadata.
    pub fn composite(&self) -> Option<&Thumbnail> {
        let [picture] = self.thumbnails.as_slice() else {
            return None;
        };
        let png = &picture.image;
        if !png.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
            || png.get(16..20)? != u32::from(picture.width).to_be_bytes()
            || png.get(20..24)? != u32::from(picture.height).to_be_bytes()
        {
            return None;
        }
        const MARK: &[u8] = b"tEXtMothRef\0board-v1";
        png[..png.len().min(128)]
            .windows(MARK.len())
            .any(|w| w == MARK)
            .then_some(picture)
    }
}
/// One encoded preview image; the format crate never decodes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thumbnail {
    /// Width in pixels, at most [`MAX_THUMBNAIL_SIDE`].
    pub width: u16,
    /// Height in pixels, at most [`MAX_THUMBNAIL_SIDE`].
    pub height: u16,
    /// Encoded image bytes (PNG).
    pub image: Vec<u8>,
}
/// Lays a preview out as `u8 version, u32 items, u8 count`, then per thumbnail
/// `u16 width, u16 height, u32 length` and the encoded bytes.
pub fn encode_preview(preview: &Preview) -> Result<Vec<u8>, Error> {
    if preview.thumbnails.len() > MAX_THUMBNAILS {
        return Err(Error::Budget);
    }
    let mut bytes = vec![PREVIEW_VERSION];
    bytes.extend_from_slice(&preview.items.to_le_bytes());
    bytes.push(preview.thumbnails.len() as u8);
    for thumbnail in &preview.thumbnails {
        if !valid_side(thumbnail.width) || !valid_side(thumbnail.height) {
            return Err(Error::Invalid);
        }
        bytes.extend_from_slice(&thumbnail.width.to_le_bytes());
        bytes.extend_from_slice(&thumbnail.height.to_le_bytes());
        bytes.extend_from_slice(&(thumbnail.image.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&thumbnail.image);
    }
    if bytes.len() as u64 > MAX_PREVIEW {
        return Err(Error::Budget);
    }
    Ok(bytes)
}
fn valid_side(side: u16) -> bool {
    (1..=MAX_THUMBNAIL_SIDE).contains(&side)
}
/// Reads a preview payload; anything malformed is an error, never a partial preview.
pub fn decode_preview(bytes: &[u8]) -> Result<Preview, Error> {
    let take = |at: &mut usize, n: usize| -> Result<&[u8], Error> {
        let slice = bytes.get(*at..at.checked_add(n).ok_or(Error::Invalid)?);
        *at += n;
        slice.ok_or(Error::Invalid)
    };
    if bytes.len() as u64 > MAX_PREVIEW {
        return Err(Error::Budget);
    }
    let mut at = 0;
    if take(&mut at, 1)? != [PREVIEW_VERSION] {
        return Err(Error::Invalid);
    }
    let items = u32::from_le_bytes(take(&mut at, 4)?.try_into().map_err(|_| Error::Invalid)?);
    let count = take(&mut at, 1)?[0] as usize;
    if count > MAX_THUMBNAILS {
        return Err(Error::Invalid);
    }
    let mut thumbnails = Vec::with_capacity(count);
    for _ in 0..count {
        let width = u16::from_le_bytes(take(&mut at, 2)?.try_into().map_err(|_| Error::Invalid)?);
        let height = u16::from_le_bytes(take(&mut at, 2)?.try_into().map_err(|_| Error::Invalid)?);
        let length =
            u32::from_le_bytes(take(&mut at, 4)?.try_into().map_err(|_| Error::Invalid)?) as usize;
        if !valid_side(width) || !valid_side(height) {
            return Err(Error::Invalid);
        }
        thumbnails.push(Thumbnail {
            width,
            height,
            image: take(&mut at, length)?.to_vec(),
        });
    }
    if at != bytes.len() {
        return Err(Error::Invalid);
    }
    Ok(Preview { items, thumbnails })
}
/// The board's preview when it is the last committed record of a schema-7 file, read
/// from the end without scanning or hashing the originals. `None` when the board has
/// no preview, changed after it, or the record does not check out: the caller then
/// reads the board in full.
pub fn peek_preview(
    reader: &mut (impl io::Read + io::Seek + ?Sized),
) -> Result<Option<Preview>, Error> {
    reader.seek(SeekFrom::Start(0))?;
    let mut header = [0; 16];
    reader.read_exact(&mut header)?;
    if &header != HEADER
        && &header != HEADER_V16
        && &header != HEADER_V15
        && &header != HEADER_V14
        && &header != HEADER_V13
        && &header != HEADER_V12
        && &header != HEADER_V11
        && &header != HEADER_V10
        && &header != HEADER_V9
        && &header != HEADER_V8
        && &header != HEADER_V7
    {
        return Ok(None);
    }
    let length = reader.seek(SeekFrom::End(0))?;
    if length < 16 + FOOTER_SIZE {
        return Ok(None);
    }
    let mut footer = [0; FOOTER_SIZE as usize];
    reader.seek(SeekFrom::Start(length - FOOTER_SIZE))?;
    reader.read_exact(&mut footer)?;
    if &footer[..8] != FOOTER
        || blake3::hash(&footer[..64]).as_bytes() != &footer[64..]
        || footer[24] != PREVIEW
    {
        return Ok(None);
    }
    let start = u64::from_le_bytes(footer[8..16].try_into().map_err(|_| Error::Invalid)?);
    let size = u64::from_le_bytes(footer[16..24].try_into().map_err(|_| Error::Invalid)?);
    if start < 16 || size > MAX_PREVIEW || start.checked_add(size) != Some(length - FOOTER_SIZE) {
        return Ok(None);
    }
    let mut payload = vec![0; size as usize];
    reader.seek(SeekFrom::Start(start))?;
    reader.read_exact(&mut payload)?;
    if blake3::hash(&payload).as_bytes() != &footer[32..64] {
        return Ok(None);
    }
    Ok(decode_preview(&payload).ok())
}
/// Where the board's trailing preview record starts, when the last committed record is
/// one. A writer may cut the file there: a preview is derived data, so the board reads
/// the same without it.
pub fn trailing_preview(reader: &mut dyn ReadSeek) -> Result<Option<u64>, Error> {
    let length = reader.seek(SeekFrom::End(0))?;
    if length < 16 + FOOTER_SIZE {
        return Ok(None);
    }
    let mut footer = [0; FOOTER_SIZE as usize];
    reader.seek(SeekFrom::Start(length - FOOTER_SIZE))?;
    reader.read_exact(&mut footer)?;
    if &footer[..8] != FOOTER
        || blake3::hash(&footer[..64]).as_bytes() != &footer[64..]
        || footer[24] != PREVIEW
    {
        return Ok(None);
    }
    let start = u64::from_le_bytes(footer[8..16].try_into().map_err(|_| Error::Invalid)?);
    let size = u64::from_le_bytes(footer[16..24].try_into().map_err(|_| Error::Invalid)?);
    if start < 16 || size > MAX_PREVIEW || start.checked_add(size) != Some(length - FOOTER_SIZE) {
        return Ok(None);
    }
    Ok(Some(start))
}
/// Writes `checkpoint` at `offset` over records that are no longer live, then fills
/// the rest of the space up to `end` with empty preview records, so the records from
/// `offset` to `end` still chain into whatever follows. Returns where the checkpoint
/// record ends, or `None` (writing nothing) when the space cannot be filled exactly.
///
/// The bytes from `offset` to `end` must hold nothing the board still needs, and a
/// later checkpoint with the same scene must follow `end`: while this write is torn the
/// reader still finds that one. Once these bytes are durable, the caller may cut the
/// file at the returned end.
pub fn checkpoint_over(
    writer: &mut impl Write,
    offset: u64,
    end: u64,
    checkpoint: &[u8],
) -> Result<Option<u64>, Error> {
    let Some(mut rest) = end
        .checked_sub(offset)
        .and_then(|space| space.checked_sub(checkpoint.len() as u64 + FOOTER_SIZE))
    else {
        return Ok(None);
    };
    if rest != 0 && rest < FOOTER_SIZE {
        return Ok(None);
    }
    let checkpoint_end = append(writer, offset, 3, checkpoint)?;
    let mut position = checkpoint_end;
    let padding = vec![0; MAX_PREVIEW as usize];
    while rest > 0 {
        let mut record = rest.min(MAX_PREVIEW + FOOTER_SIZE);
        if rest - record != 0 && rest - record < FOOTER_SIZE {
            record -= FOOTER_SIZE;
        }
        position = append(
            writer,
            position,
            PREVIEW,
            &padding[..(record - FOOTER_SIZE) as usize],
        )?;
        rest -= record;
    }
    debug_assert_eq!(position, end);
    Ok(Some(checkpoint_end))
}
/// Starts a new stream; callers must use create-new storage, never an existing file.
pub fn initialize(writer: &mut impl Write) -> Result<(), Error> {
    writer.write_all(HEADER)?;
    Ok(())
}
/// Appends a record and its commit footer without changing existing bytes.
/// Durability is the caller's responsibility: sync before acknowledging a command.
pub fn append(
    writer: &mut impl Write,
    offset: u64,
    kind: u8,
    payload: &[u8],
) -> Result<u64, Error> {
    if payload.len() as u64 > MAX_RECORD
        || offset < HEADER.len() as u64
        || !matches!(kind, 1..=PDF_IMPORT)
        || (kind == PREVIEW && payload.len() as u64 > MAX_PREVIEW)
    {
        return Err(Error::Budget);
    }
    let mut footer = [0u8; FOOTER_SIZE as usize];
    footer[..8].copy_from_slice(FOOTER);
    footer[8..16].copy_from_slice(&offset.to_le_bytes());
    footer[16..24].copy_from_slice(&(payload.len() as u64).to_le_bytes());
    footer[24] = kind;
    footer[32..64].copy_from_slice(blake3::hash(payload).as_bytes());
    let checksum = blake3::hash(&footer[..64]);
    footer[64..].copy_from_slice(checksum.as_bytes());
    writer.write_all(payload)?;
    writer.write_all(&footer)?;
    Ok(offset + payload.len() as u64 + FOOTER_SIZE)
}
/// Encodes a command without relying on Rust enum layout or process-local keys.
pub fn encode(command: &Command) -> Vec<u8> {
    let mut bytes = Vec::new();
    match command {
        Command::Insert(item) => match &item.content {
            Content::Image(blob) | Content::PdfPage { document: blob, .. } => {
                if let Some(index) = item.pdf_index() {
                    bytes.push(27);
                    bytes.extend_from_slice(&index.to_le_bytes());
                }
                bytes.push(if item.source.is_some() { 21 } else { 14 });
                bytes.extend_from_slice(item.id.as_bytes());
                bytes.extend_from_slice(blob.as_bytes());
                rect_bytes(&mut bytes, item.rect);
                transform_bytes(&mut bytes, item.transform);
                bytes.extend_from_slice(&(item.name.len() as u16).to_le_bytes());
                bytes.extend_from_slice(item.name.as_bytes());
                if let Some(source) = &item.source {
                    source_bytes(&mut bytes, source);
                }
                bytes.extend_from_slice(parent_bytes(item.parent).as_bytes());
                bytes.extend_from_slice(item.z.as_bytes());
            }
            Content::Text(text) => {
                bytes.push(15);
                bytes.extend_from_slice(item.id.as_bytes());
                bytes.extend_from_slice(&(text.len() as u32).to_le_bytes());
                bytes.extend_from_slice(text.as_bytes());
                rect_bytes(&mut bytes, item.rect);
                transform_bytes(&mut bytes, item.transform);
                bytes.extend_from_slice(&(item.name.len() as u16).to_le_bytes());
                bytes.extend_from_slice(item.name.as_bytes());
                bytes.extend_from_slice(parent_bytes(item.parent).as_bytes());
                bytes.extend_from_slice(item.z.as_bytes());
            }
            Content::Gamut(gamut) => {
                bytes.push(22);
                bytes.extend_from_slice(item.id.as_bytes());
                rect_bytes(&mut bytes, item.rect);
                transform_bytes(&mut bytes, item.transform);
                bytes.extend_from_slice(parent_bytes(item.parent).as_bytes());
                gamut_bytes(&mut bytes, gamut);
                bytes.extend_from_slice(item.z.as_bytes());
            }
            Content::Stroke(stroke) => stroke_bytes(&mut bytes, item, stroke),
            Content::ConnectedStroke(arrow) => {
                let attachment = arrow.attachment;
                bytes.push(28);
                for id in attachment.targets {
                    bytes.extend_from_slice(id.as_bytes());
                }
                for value in attachment
                    .fallback
                    .into_iter()
                    .flatten()
                    .chain([attachment.width])
                {
                    bytes.extend_from_slice(&value.to_le_bytes());
                }
                stroke_bytes(&mut bytes, item, &arrow.stroke);
            }
            Content::Group(group) => {
                bytes.push(if group.rgb().is_some() { 19 } else { 16 });
                bytes.extend_from_slice(item.id.as_bytes());
                rect_bytes(&mut bytes, item.rect);
                group_bytes(&mut bytes, group);
                bytes.extend_from_slice(parent_bytes(item.parent).as_bytes());
                bytes.extend_from_slice(item.z.as_bytes());
            }
        },
        Command::Remove(id) => {
            bytes.push(2);
            bytes.extend_from_slice(id.as_bytes());
        }
        Command::SetRect { id, rect } => {
            bytes.push(3);
            bytes.extend_from_slice(id.as_bytes());
            rect_bytes(&mut bytes, *rect);
        }
        Command::SetTransform { id, transform } => {
            bytes.push(13);
            bytes.extend_from_slice(id.as_bytes());
            transform_bytes(&mut bytes, *transform);
        }
        Command::SetText { id, text } => {
            bytes.push(7);
            bytes.extend_from_slice(id.as_bytes());
            bytes.extend_from_slice(&(text.len() as u32).to_le_bytes());
            bytes.extend_from_slice(text.as_bytes());
        }
        Command::SetParent { id, parent } => {
            bytes.push(17);
            bytes.extend_from_slice(id.as_bytes());
            bytes.extend_from_slice(parent_bytes(*parent).as_bytes());
        }
        Command::SetGroup { id, group } => {
            bytes.push(if group.rgb().is_some() { 20 } else { 18 });
            bytes.extend_from_slice(id.as_bytes());
            group_bytes(&mut bytes, group);
        }
    }
    if let Command::Insert(item) = command
        && !item.origin.is_empty()
    {
        let mut wrapped = vec![23];
        wrapped.extend_from_slice(&(item.origin.len() as u16).to_le_bytes());
        wrapped.extend_from_slice(item.origin.as_bytes());
        wrapped.extend_from_slice(&bytes);
        return wrapped;
    }
    let composition = match command {
        Command::Insert(item) if item.blob().is_some() => item.transform.composition,
        Command::SetTransform { transform, .. } => transform.composition,
        _ => return bytes,
    };
    if composition == moth_scene::Composition::default() {
        return bytes;
    }
    let mut wrapped = Vec::with_capacity(COMPOSITION_PREFIX + bytes.len());
    wrapped.push(26);
    wrapped.extend(composition.guides.to_le_bytes());
    wrapped.extend([
        u8::from(composition.enabled)
            | u8::from(composition.mirror) << 1
            | u8::from(composition.inscribed) << 2,
        composition.grid[0],
        composition.grid[1],
        composition.turn,
    ]);
    wrapped.extend(composition.ratio.to_le_bytes());
    wrapped.extend(composition.color);
    wrapped.push(composition.opacity);
    wrapped.push(composition.square_count);
    wrapped.extend(bytes);
    wrapped
}
fn source_bytes(bytes: &mut Vec<u8>, source: &Source) {
    match source {
        Source::File(path) => {
            bytes.push(1);
            text_into(bytes, path);
        }
        Source::Archive { archive, entry } => {
            bytes.push(2);
            text_into(bytes, archive);
            text_into(bytes, entry);
        }
        Source::Url(url) => {
            bytes.push(3);
            text_into(bytes, url);
        }
    }
}
fn gamut_bytes(bytes: &mut Vec<u8>, gamut: &Gamut) {
    bytes.extend_from_slice(parent_bytes(gamut.image).as_bytes());
    bytes.push(gamut.view);
    bytes.push(gamut.sort);
    bytes.extend_from_slice(&gamut.basis.to_le_bytes());
    bytes.extend_from_slice(&gamut.grid);
    bytes.push(gamut.colors.len() as u8);
    for ([r, g, b], share) in &gamut.colors {
        bytes.extend_from_slice(&[*r, *g, *b, *share]);
    }
}
/// Bytes of a gamut insert before its fractional index, with no colors: tag, id,
/// rectangle, transform, parent, image, view, sort, basis, grid and color count.
const INSERT_GAMUT_FIXED: usize =
    1 + 16 + 16 + 32 + 16 + 16 + 2 + 4 + moth_scene::GAMUT_HUES * moth_scene::GAMUT_RINGS + 1;
fn text_into(bytes: &mut Vec<u8>, text: &str) {
    bytes.extend_from_slice(&(text.len() as u16).to_le_bytes());
    bytes.extend_from_slice(text.as_bytes());
}
/// The nil UUID marks "on the board"; it is never a valid item id (ids are UUIDv7).
fn parent_bytes(parent: Option<Uuid>) -> Uuid {
    parent.unwrap_or(Uuid::nil())
}
fn group_bytes(bytes: &mut Vec<u8>, group: &Group) {
    if group.rgb().is_some() {
        bytes.extend_from_slice(&group.color.to_le_bytes());
    } else {
        bytes.push(group.color as u8);
    }
    bytes.extend_from_slice(&(group.title.len() as u16).to_le_bytes());
    bytes.extend_from_slice(group.title.as_bytes());
}
/// Encodes an atomic checkpoint; the footer commits the entire replacement scene.
pub fn snapshot(scene: &Scene) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    // Parents first: replaying a checkpoint must never name a group before it exists.
    for item in scene.items_in_insertion_order() {
        let command = encode(&Command::Insert(item.clone()));
        if bytes.len() + command.len() + 4 > 64 * 1024 * 1024 {
            return Err(Error::Budget);
        }
        bytes.extend_from_slice(&(command.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&command);
    }
    Ok(bytes)
}
fn restore(bytes: &[u8], blobs: &HashMap<BlobId, Blob>) -> Result<Scene, Error> {
    let mut scene = Scene::default();
    let mut rest = bytes;
    while !rest.is_empty() {
        let size = u32::from_le_bytes(
            rest.get(..4)
                .ok_or(Error::Invalid)?
                .try_into()
                .map_err(|_| Error::Invalid)?,
        ) as usize;
        rest = &rest[4..];
        let command = decode(rest.get(..size).ok_or(Error::Invalid)?)?;
        match &command {
            // A checkpoint may only insert items; image inserts must reference a committed blob.
            Command::Insert(item) if item.blob().is_none_or(|blob| blobs.contains_key(&blob)) => {}
            _ => return Err(Error::Invalid),
        }
        scene.apply(command)?;
        rest = &rest[size..];
    }
    Ok(scene)
}
fn rect_bytes(bytes: &mut Vec<u8>, r: Rect) {
    for v in [r.x, r.y, r.width, r.height] {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
}
fn transform_bytes(bytes: &mut Vec<u8>, t: Transform) {
    bytes.extend_from_slice(&t.rotation.to_le_bytes());
    let kind = match t.note_kind {
        NoteKind::Card => 0,
        NoteKind::Label => 8,
        NoteKind::List => 16,
    };
    bytes.push(
        t.flip[0] as u8
            | (t.flip[1] as u8) << 1
            | (t.note_markup as u8) << 2
            | kind
            | (t.note_color << 5),
    );
    for v in t.content_offset {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    bytes.extend_from_slice(&t.content_scale.to_le_bytes());
    bytes.extend_from_slice(&t.content_rotation.to_le_bytes());
    bytes.extend_from_slice(&t.opacity.to_le_bytes());
    bytes.push(t.grayscale as u8);
    bytes.push(t.sampling as u8);
    bytes.extend_from_slice(&t.note_font_size.to_le_bytes());
    bytes.push(t.note_wrap as u8 | (t.image_mark as u8) << 1);
}
fn stroke_bytes(bytes: &mut Vec<u8>, item: &Item, stroke: &Stroke) {
    bytes.push(24);
    bytes.extend_from_slice(item.id.as_bytes());
    rect_bytes(bytes, item.rect);
    transform_bytes(bytes, item.transform);
    bytes.extend_from_slice(parent_bytes(item.parent).as_bytes());
    bytes.extend_from_slice(&stroke.color);
    bytes.extend_from_slice(&stroke.width.to_le_bytes());
    bytes.extend_from_slice(&(stroke.points.len() as u16).to_le_bytes());
    for point in &stroke.points {
        for value in point {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    bytes.extend_from_slice(&(item.name.len() as u16).to_le_bytes());
    bytes.extend_from_slice(item.name.as_bytes());
    bytes.extend_from_slice(item.z.as_bytes());
}

fn decode(bytes: &[u8]) -> Result<Command, Error> {
    if let Some(tag @ (25 | 26)) = bytes.first().copied() {
        let (guides, start) = if tag == 25 {
            let code = *bytes.get(1).ok_or(Error::Invalid)?;
            (
                moth_scene::Guide::ALL
                    .get(code as usize)
                    .ok_or(Error::Invalid)?
                    .bit(),
                2,
            )
        } else {
            let mask = bytes.get(1..3).ok_or(Error::Invalid)?;
            (
                u16::from_le_bytes(mask.try_into().map_err(|_| Error::Invalid)?),
                3,
            )
        };
        let end = if tag == 25 { 14 } else { COMPOSITION_PREFIX };
        let header = bytes.get(start..end).ok_or(Error::Invalid)?;
        let inner = &bytes[end..];
        if !matches!(inner.first(), Some(13 | 14 | 21 | 27)) || header[0] > 7 {
            return Err(Error::Invalid);
        }
        let composition = moth_scene::Composition {
            guides,
            enabled: header[0] & 1 != 0,
            mirror: header[0] & 2 != 0,
            inscribed: header[0] & 4 != 0,
            grid: [header[1], header[2]],
            square_count: header.get(12).copied().unwrap_or(header[1]),
            turn: header[3],
            ratio: f32::from_le_bytes(header[4..8].try_into().map_err(|_| Error::Invalid)?),
            color: [header[8], header[9], header[10]],
            opacity: header[11],
        };
        if !composition.valid() {
            return Err(Error::Invalid);
        }
        let mut command = decode(inner)?;
        match &mut command {
            Command::Insert(item) => item.transform.composition = composition,
            Command::SetTransform { transform, .. } => transform.composition = composition,
            _ => return Err(Error::Invalid),
        }
        return Ok(command);
    }

    if bytes.first() == Some(&28) {
        let header = bytes.get(1..53).ok_or(Error::Invalid)?;
        let inner = bytes
            .get(53..)
            .filter(|inner| inner.first() == Some(&24))
            .ok_or(Error::Invalid)?;
        let uuid =
            |start: usize| Uuid::from_slice(&header[start..start + 16]).map_err(|_| Error::Invalid);
        let float = |start: usize| {
            header[start..start + 4]
                .try_into()
                .map(f32::from_le_bytes)
                .map_err(|_| Error::Invalid)
        };
        let attachment = ArrowAttachment {
            targets: [uuid(0)?, uuid(16)?],
            fallback: [[float(32)?, float(36)?], [float(40)?, float(44)?]],
            width: float(48)?,
        };
        if !attachment.valid() {
            return Err(Error::Invalid);
        }
        let Command::Insert(mut item) = decode(inner)? else {
            return Err(Error::Invalid);
        };
        let Content::Stroke(stroke) = item.content else {
            return Err(Error::Invalid);
        };
        item.content = Content::ConnectedStroke(Box::new(ConnectedStroke { attachment, stroke }));
        return Ok(Command::Insert(item));
    }

    if bytes.first() == Some(&27) {
        let index = u32::from_le_bytes(
            bytes
                .get(1..5)
                .ok_or(Error::Invalid)?
                .try_into()
                .map_err(|_| Error::Invalid)?,
        );
        let inner = bytes.get(5..).ok_or(Error::Invalid)?;
        if index >= moth_scene::MAX_PDF_PAGES || !matches!(inner.first(), Some(14 | 21)) {
            return Err(Error::Invalid);
        }
        let Command::Insert(mut item) = decode(inner)? else {
            return Err(Error::Invalid);
        };
        let document = item.blob().ok_or(Error::Invalid)?;
        item.content = Content::PdfPage { document, index };
        return Ok(Command::Insert(item));
    }

    if bytes.first() == Some(&23) {
        let length = u16::from_le_bytes(
            bytes
                .get(1..3)
                .ok_or(Error::Invalid)?
                .try_into()
                .map_err(|_| Error::Invalid)?,
        ) as usize;
        if length == 0 || length > moth_scene::MAX_SOURCE {
            return Err(Error::Budget);
        }
        let origin = std::str::from_utf8(bytes.get(3..3 + length).ok_or(Error::Invalid)?)
            .map_err(|_| Error::Invalid)?;
        let inner = bytes.get(3 + length..).ok_or(Error::Invalid)?;
        // A wrapper contains exactly one group insert, never another wrapper.
        if !matches!(inner.first(), Some(16 | 19)) {
            return Err(Error::Invalid);
        }
        let Command::Insert(mut item) = decode(inner)? else {
            return Err(Error::Invalid);
        };
        item.origin = origin.to_owned();
        return Ok(Command::Insert(item));
    }

    let id =
        Uuid::from_slice(bytes.get(1..17).ok_or(Error::Invalid)?).map_err(|_| Error::Invalid)?;
    let float = |start: usize, index: usize| -> Result<f32, Error> {
        Ok(f32::from_le_bytes(
            bytes
                .get(start + index * 4..start + index * 4 + 4)
                .ok_or(Error::Invalid)?
                .try_into()
                .map_err(|_| Error::Invalid)?,
        ))
    };
    let rect = || -> Result<Rect, Error> {
        let start = if matches!(bytes[0], 1 | 4 | 8 | 11 | 14 | 21) {
            49
        } else {
            17
        };
        Ok(Rect {
            x: float(start, 0)?,
            y: float(start, 1)?,
            width: float(start, 2)?,
            height: float(start, 3)?,
        })
    };
    let transform = |start: usize| -> Result<Transform, Error> {
        let flags = *bytes.get(start + 4).ok_or(Error::Invalid)?;
        let wrap_and_mark = if matches!(bytes[0], 11..=15 | 21 | 22 | 24) {
            *bytes.get(start + 31).ok_or(Error::Invalid)?
        } else {
            0
        };
        Ok(Transform {
            rotation: float(start, 0)?,
            opacity: if matches!(bytes[0], 8..=15 | 21 | 22 | 24) {
                float(start + 21, 0)?
            } else {
                1.0
            },
            grayscale: if matches!(bytes[0], 8..=15 | 21 | 22 | 24) {
                match bytes.get(start + 25) {
                    Some(0) => false,
                    Some(1) => true,
                    _ => return Err(Error::Invalid),
                }
            } else {
                false
            },
            sampling: if matches!(bytes[0], 11..=15 | 21 | 22 | 24) {
                moth_scene::Sampling::from_code(*bytes.get(start + 26).ok_or(Error::Invalid)?)
                    .ok_or(Error::Invalid)?
            } else {
                moth_scene::Sampling::Default
            },
            note_font_size: if matches!(bytes[0], 11..=15 | 21 | 22 | 24) {
                float(start + 27, 0)?
            } else {
                0.
            },
            note_wrap: wrap_and_mark & 1 != 0,
            image_mark: ImageMark::from_code(wrap_and_mark >> 1).ok_or(Error::Invalid)?,
            composition: moth_scene::Composition::default(),
            note_markup: flags & 4 != 0,
            note_kind: match flags & 24 {
                0 => NoteKind::Card,
                8 => NoteKind::Label,
                16 => NoteKind::List,
                _ => return Err(Error::Invalid),
            },
            note_color: (flags >> 5) & 7,
            flip: [flags & 1 != 0, flags & 2 != 0],
            content_offset: [float(start + 5, 0)?, float(start + 5, 1)?],
            content_scale: float(start + 13, 0)?,
            content_rotation: float(start + 17, 0)?,
        })
    };
    let name_index = |start: usize| -> Result<(String, usize), Error> {
        let len = u16::from_le_bytes(
            bytes
                .get(start..start + 2)
                .ok_or(Error::Invalid)?
                .try_into()
                .map_err(|_| Error::Invalid)?,
        ) as usize;
        if len > 1024 {
            return Err(Error::Budget);
        }
        let end = start + 2 + len;
        let name = std::str::from_utf8(bytes.get(start + 2..end).ok_or(Error::Invalid)?)
            .map_err(|_| Error::Invalid)?
            .to_owned();
        Ok((name, end))
    };
    // Schema 9 stores the image source between the name and the parent.
    let source = |start: usize| -> Result<(Option<Source>, usize), Error> {
        if bytes[0] != 21 {
            return Ok((None, start));
        }
        let text = |start: usize| -> Result<(String, usize), Error> {
            let len = u16::from_le_bytes(
                bytes
                    .get(start..start + 2)
                    .ok_or(Error::Invalid)?
                    .try_into()
                    .map_err(|_| Error::Invalid)?,
            ) as usize;
            if len > moth_scene::MAX_SOURCE {
                return Err(Error::Budget);
            }
            let end = start + 2 + len;
            let text = std::str::from_utf8(bytes.get(start + 2..end).ok_or(Error::Invalid)?)
                .map_err(|_| Error::Invalid)?
                .to_owned();
            Ok((text, end))
        };
        let (source, end) = match bytes.get(start).ok_or(Error::Invalid)? {
            1 => {
                let (path, end) = text(start + 1)?;
                (Source::File(path), end)
            }
            2 => {
                let (archive, end) = text(start + 1)?;
                let (entry, end) = text(end)?;
                (Source::Archive { archive, entry }, end)
            }
            3 => {
                let (url, end) = text(start + 1)?;
                (Source::Url(url), end)
            }
            _ => return Err(Error::Invalid),
        };
        if !source.valid() {
            return Err(Error::Invalid);
        }
        Ok((Some(source), end))
    };
    // Schema 6 stores the parent between the name and the fractional index.
    let parent = |start: usize| -> Result<(Option<Uuid>, usize), Error> {
        if bytes[0] < 14 {
            return Ok((None, start));
        }
        let id = Uuid::from_slice(bytes.get(start..start + 16).ok_or(Error::Invalid)?)
            .map_err(|_| Error::Invalid)?;
        Ok(((!id.is_nil()).then_some(id), start + 16))
    };
    let group = |start: usize| -> Result<(Group, usize), Error> {
        let custom = matches!(bytes[0], 19 | 20);
        let color = if custom {
            u32::from_le_bytes(
                bytes
                    .get(start..start + 4)
                    .ok_or(Error::Invalid)?
                    .try_into()
                    .map_err(|_| Error::Invalid)?,
            )
        } else {
            u32::from(*bytes.get(start).ok_or(Error::Invalid)?)
        };
        let start = start + if custom { 3 } else { 0 };
        let len = u16::from_le_bytes(
            bytes
                .get(start + 1..start + 3)
                .ok_or(Error::Invalid)?
                .try_into()
                .map_err(|_| Error::Invalid)?,
        ) as usize;
        if len > moth_scene::MAX_GROUP_TITLE
            || !(Group {
                title: String::new(),
                color,
            })
            .valid()
        {
            return Err(Error::Invalid);
        }
        if custom && (color >> 24) != 1 {
            return Err(Error::Invalid);
        }
        let end = start + 3 + len;
        let title = std::str::from_utf8(bytes.get(start + 3..end).ok_or(Error::Invalid)?)
            .map_err(|_| Error::Invalid)?
            .to_owned();
        Ok((Group { title, color }, end))
    };
    match bytes[0] {
        // Schema-1 insert: no transform fields, so content starts at identity.
        1 if bytes.len() > 65 && bytes.len() <= 4161 => Ok(Command::Insert(Item {
            id,
            name: String::new(),
            origin: String::new(),
            content: Content::Image(BlobId::from_bytes(
                bytes[17..49].try_into().map_err(|_| Error::Invalid)?,
            )),
            rect: rect()?,
            transform: Transform::default(),
            z: fractional_index::FractionalIndex::from_bytes(bytes[65..].to_vec())
                .map_err(|_| Error::Invalid)?,
            parent: None,
            source: None,
        })),
        4 | 8 | 11 | 14 | 21
            if bytes.len() > INSERT_V2_FIXED + if bytes[0] >= 8 { 5 } else { 0 }
                && bytes.len() as u64 <= MAX_COMMAND =>
        {
            let (name, index) = if bytes[0] >= 8 {
                name_index(if bytes[0] >= 11 { 97 } else { 91 })?
            } else {
                (String::new(), 86)
            };
            let (source, index) = source(index)?;
            let (parent, index) = parent(index)?;
            Ok(Command::Insert(Item {
                id,
                name,
                origin: String::new(),
                content: Content::Image(BlobId::from_bytes(
                    bytes[17..49].try_into().map_err(|_| Error::Invalid)?,
                )),
                rect: rect()?,
                transform: transform(65)?,
                z: fractional_index::FractionalIndex::from_bytes(
                    bytes.get(index..).ok_or(Error::Invalid)?.to_vec(),
                )
                .map_err(|_| Error::Invalid)?,
                parent,
                source,
            }))
        }
        6 | 9 | 12 | 15
            if bytes.len()
                > INSERT_TEXT_FIXED
                    - if bytes[0] == 6 {
                        11
                    } else if bytes[0] == 9 {
                        6
                    } else {
                        0
                    }
                && bytes.len() as u64 <= MAX_TEXT_COMMAND =>
        {
            let text_len =
                u32::from_le_bytes(bytes[17..21].try_into().map_err(|_| Error::Invalid)?) as usize;
            if text_len > moth_scene::MAX_NOTE_BYTES {
                return Err(Error::Invalid);
            }
            let text_end = 21 + text_len;
            let text = std::str::from_utf8(bytes.get(21..text_end).ok_or(Error::Invalid)?)
                .map_err(|_| Error::Invalid)?;
            let rect_start = text_end;
            let rect = Rect {
                x: float(rect_start, 0)?,
                y: float(rect_start, 1)?,
                width: float(rect_start, 2)?,
                height: float(rect_start, 3)?,
            };
            let transform_start = rect_start + 16;
            let (name, index) = if bytes[0] >= 9 {
                name_index(transform_start + if bytes[0] >= 12 { 32 } else { 26 })?
            } else {
                (String::new(), transform_start + 21)
            };
            let (parent, index) = parent(index)?;
            Ok(Command::Insert(Item {
                id,
                name,
                origin: String::new(),
                content: Content::Text(text.to_owned()),
                rect,
                transform: transform(transform_start)?,
                z: fractional_index::FractionalIndex::from_bytes(
                    bytes.get(index..).ok_or(Error::Invalid)?.to_vec(),
                )
                .map_err(|_| Error::Invalid)?,
                parent,
                source: None,
            }))
        }
        16 | 19
            if bytes.len() > INSERT_GROUP_FIXED + 16
                && bytes.len()
                    <= INSERT_GROUP_FIXED + 3 + moth_scene::MAX_GROUP_TITLE + 16 + MAX_INDEX =>
        {
            let (group, index) = group(33)?;
            let (parent, index) = parent(index)?;
            Ok(Command::Insert(Item {
                id,
                name: String::new(),
                origin: String::new(),
                content: Content::Group(group),
                rect: rect()?,
                transform: Transform::default(),
                z: fractional_index::FractionalIndex::from_bytes(
                    bytes.get(index..).ok_or(Error::Invalid)?.to_vec(),
                )
                .map_err(|_| Error::Invalid)?,
                parent,
                source: None,
            }))
        }
        22 if bytes.len() > INSERT_GAMUT_FIXED
            && bytes.len() <= INSERT_GAMUT_FIXED + 4 * moth_scene::GAMUT_COLORS + MAX_INDEX =>
        {
            let uuid = |start: usize| -> Result<Option<Uuid>, Error> {
                let id = Uuid::from_slice(bytes.get(start..start + 16).ok_or(Error::Invalid)?)
                    .map_err(|_| Error::Invalid)?;
                Ok((!id.is_nil()).then_some(id))
            };
            let parent = uuid(17 + 16 + 32)?;
            let at = 17 + 16 + 32 + 16;
            let image = uuid(at)?;
            let at = at + 16;
            let cells = moth_scene::GAMUT_HUES * moth_scene::GAMUT_RINGS;
            let (view, sort) = (bytes[at], bytes[at + 1]);
            let basis = u32::from_le_bytes(
                bytes[at + 2..at + 6]
                    .try_into()
                    .map_err(|_| Error::Invalid)?,
            );
            let grid = bytes[at + 6..at + 6 + cells].to_vec();
            let at = at + 6 + cells;
            let count = bytes[at] as usize;
            if count > moth_scene::GAMUT_COLORS {
                return Err(Error::Invalid);
            }
            let colors = bytes
                .get(at + 1..at + 1 + 4 * count)
                .ok_or(Error::Invalid)?
                .as_chunks::<4>()
                .0
                .iter()
                .map(|[r, g, b, share]| ([*r, *g, *b], *share))
                .collect();
            let gamut = Gamut {
                image,
                view,
                sort,
                basis,
                grid,
                colors,
            };
            if !gamut.valid() {
                return Err(Error::Invalid);
            }
            Ok(Command::Insert(Item {
                id,
                name: String::new(),
                origin: String::new(),
                content: Content::Gamut(Box::new(gamut)),
                rect: rect()?,
                transform: transform(33)?,
                z: fractional_index::FractionalIndex::from_bytes(
                    bytes
                        .get(at + 1 + 4 * count..)
                        .ok_or(Error::Invalid)?
                        .to_vec(),
                )
                .map_err(|_| Error::Invalid)?,
                parent,
                source: None,
            }))
        }
        24 if bytes.len() <= 90 + moth_scene::MAX_STROKE_POINTS * 8 + 1024 + MAX_INDEX => {
            let (parent, at) = parent(65)?;
            let color = bytes
                .get(at..at + 3)
                .ok_or(Error::Invalid)?
                .try_into()
                .map_err(|_| Error::Invalid)?;
            let width = float(at + 3, 0)?;
            let count = u16::from_le_bytes(
                bytes
                    .get(at + 7..at + 9)
                    .ok_or(Error::Invalid)?
                    .try_into()
                    .map_err(|_| Error::Invalid)?,
            ) as usize;
            if !(2..=moth_scene::MAX_STROKE_POINTS).contains(&count) {
                return Err(Error::Invalid);
            }
            let points_at = at + 9;
            let points = (0..count)
                .map(|i| Ok([float(points_at, i * 2)?, float(points_at, i * 2 + 1)?]))
                .collect::<Result<Vec<_>, Error>>()?;
            let stroke = Stroke {
                points,
                width,
                color,
            };
            if !stroke.valid() {
                return Err(Error::Invalid);
            }
            let (name, index) = name_index(points_at + count * 8)?;
            Ok(Command::Insert(Item {
                id,
                name,
                origin: String::new(),
                rect: rect()?,
                content: Content::Stroke(stroke),
                transform: transform(33)?,
                z: fractional_index::FractionalIndex::from_bytes(
                    bytes.get(index..).ok_or(Error::Invalid)?.to_vec(),
                )
                .map_err(|_| Error::Invalid)?,
                parent,
                source: None,
            }))
        }
        17 if bytes.len() == 33 => Ok(Command::SetParent {
            id,
            parent: parent(17)?.0,
        }),
        18 | 20 if bytes.len() >= 20 && bytes.len() <= 23 + moth_scene::MAX_GROUP_TITLE => {
            let (group, end) = group(17)?;
            if end != bytes.len() {
                return Err(Error::Invalid);
            }
            Ok(Command::SetGroup { id, group })
        }
        2 if bytes.len() == 17 => Ok(Command::Remove(id)),
        3 if bytes.len() == 33 => Ok(Command::SetRect { id, rect: rect()? }),
        5 | 10 | 13
            if bytes.len()
                == SET_TRANSFORM_LEN
                    + match bytes[0] {
                        13 => 11,
                        10 => 5,
                        _ => 0,
                    } =>
        {
            Ok(Command::SetTransform {
                id,
                transform: transform(17)?,
            })
        }
        7 if bytes.len() >= 21 && bytes.len() as u64 <= MAX_TEXT_COMMAND => {
            let text_len =
                u32::from_le_bytes(bytes[17..21].try_into().map_err(|_| Error::Invalid)?) as usize;
            if text_len > moth_scene::MAX_NOTE_BYTES {
                return Err(Error::Invalid);
            }
            if bytes.len() != 21 + text_len {
                return Err(Error::Invalid);
            }
            let text = std::str::from_utf8(&bytes[21..]).map_err(|_| Error::Invalid)?;
            Ok(Command::SetText {
                id,
                text: text.to_owned(),
            })
        }
        _ => Err(Error::Invalid),
    }
}
/// Reads adjacent footers directly, retaining bounded scanning for damaged streams.
/// Torn tails and abandoned writes never prevent recovering later valid appends.
pub fn read(reader: &mut dyn ReadSeek) -> Result<Board, Error> {
    reader.seek(SeekFrom::Start(0))?;
    let mut header = [0; 16];
    reader.read_exact(&mut header)?;
    if &header != HEADER
        && &header != HEADER_V16
        && &header != HEADER_V15
        && &header != HEADER_V14
        && &header != HEADER_V13
        && &header != HEADER_V12
        && &header != HEADER_V11
        && &header != HEADER_V10
        && &header != HEADER_V9
        && &header != HEADER_V8
        && &header != HEADER_V7
        && &header != HEADER_V6
        && &header != HEADER_V5
        && &header != HEADER_V4
        && &header != HEADER_V3
        && &header != HEADER_V2
        && &header != HEADER_V1
    {
        return Err(Error::Invalid);
    }
    let length = reader.seek(SeekFrom::End(0))?;
    let mut footers = footer_chain(reader, length)?.map(Vec::into_iter);
    let mut board = Board {
        scene: Scene::default(),
        blobs: HashMap::new(),
        recovered: false,
    };
    let mut position = 16u64;
    let mut committed = 16u64;
    let mut buffer = vec![0; 64 * 1024 + FOOTER_SIZE as usize];
    'records: while position + FOOTER_SIZE <= length {
        let indexed = footers.as_mut().and_then(Iterator::next);
        if let Some(offset) = indexed {
            position = offset;
        } else if footers.is_some() {
            break;
        }
        reader.seek(SeekFrom::Start(position))?;
        let count = if indexed.is_some() {
            FOOTER_SIZE as usize
        } else {
            ((length - position).min(buffer.len() as u64)) as usize
        };
        reader.read_exact(&mut buffer[..count])?;
        let mut advance = count.saturating_sub(FOOTER_SIZE as usize - 1);
        for i in 0..advance {
            let f = &buffer[i..i + FOOTER_SIZE as usize];
            if &f[..8] != FOOTER || blake3::hash(&f[..64]).as_bytes() != &f[64..96] {
                if indexed.is_some() {
                    footers = None;
                    position = committed;
                    continue 'records;
                }
                continue;
            }
            let start = u64::from_le_bytes(f[8..16].try_into().map_err(|_| Error::Invalid)?);
            let size = u64::from_le_bytes(f[16..24].try_into().map_err(|_| Error::Invalid)?);
            let end = position + i as u64;
            if start < committed || size > MAX_RECORD || start.checked_add(size) != Some(end) {
                continue;
            }
            reader.seek(SeekFrom::Start(start))?;
            let mut hash = blake3::Hasher::new();
            let mut remaining = size;
            let mut scratch = [0; 64 * 1024];
            while remaining > 0 {
                let n = remaining.min(scratch.len() as u64) as usize;
                reader.read_exact(&mut scratch[..n])?;
                hash.update(&scratch[..n]);
                remaining -= n as u64;
            }
            if hash.finalize().as_bytes() != &f[32..64] {
                if indexed.is_some() {
                    // Corruption keeps the scanner's existing skip-and-recover semantics.
                    footers = None;
                    position = committed;
                    continue 'records;
                }
                continue;
            }
            match f[24] {
                1 => {
                    if board.blobs.len() >= 1_000_000 {
                        return Err(Error::Budget);
                    }
                    board.blobs.insert(
                        hash.finalize(),
                        Blob {
                            offset: start,
                            length: size,
                        },
                    );
                }
                2 => {
                    if size > MAX_TEXT_COMMAND || board.scene.len() >= 1_000_000 {
                        return Err(Error::Budget);
                    }
                    reader.seek(SeekFrom::Start(start))?;
                    let mut bytes = vec![0; size as usize];
                    reader.read_exact(&mut bytes)?;
                    let command = decode(&bytes)?;
                    if let Command::Insert(item) = &command
                        && item
                            .blob()
                            .is_some_and(|blob| !board.blobs.contains_key(&blob))
                    {
                        return Err(Error::Invalid);
                    }
                    board.scene.apply(command)?;
                }
                3 => {
                    if size > 64 * 1024 * 1024 {
                        return Err(Error::Budget);
                    }
                    reader.seek(SeekFrom::Start(start))?;
                    let mut bytes = vec![0; size as usize];
                    reader.read_exact(&mut bytes)?;
                    board.scene = restore(&bytes, &board.blobs)?;
                }
                PDF_IMPORT if &header == HEADER || &header == HEADER_V16 => {
                    if size > 32 * 1024 * 1024 {
                        return Err(Error::Budget);
                    }
                    reader.seek(SeekFrom::Start(start))?;
                    let mut bytes = vec![0; size as usize];
                    reader.read_exact(&mut bytes)?;
                    let pages = restore(&bytes, &board.blobs)?;
                    if pages.is_empty()
                        || pages.len() > moth_scene::MAX_PDF_PAGES as usize
                        || board.scene.len() + pages.len() > 1_000_000
                        || pages.items().any(|item| {
                            item.pdf_index().is_none()
                                || item.parent.is_some()
                                || board.scene.get(item.id).is_some()
                        })
                    {
                        return Err(Error::Invalid);
                    }
                    for item in pages.items() {
                        board.scene.apply(Command::Insert(item.clone()))?;
                    }
                }
                // Previews are derived data for the library: the scene never reads them.
                PREVIEW
                    if &header == HEADER
                        || &header == HEADER_V16
                        || &header == HEADER_V15
                        || &header == HEADER_V14
                        || &header == HEADER_V13
                        || &header == HEADER_V12
                        || &header == HEADER_V11
                        || &header == HEADER_V10
                        || &header == HEADER_V9
                        || &header == HEADER_V8
                        || &header == HEADER_V7 => {}
                _ => return Err(Error::Invalid),
            }
            board.recovered |= start != committed;
            committed = end + FOOTER_SIZE;
            advance = i + FOOTER_SIZE as usize;
            break;
        }
        position += advance as u64;
    }
    board.recovered |= committed != length;
    Ok(board)
}

// Healthy files link backwards through adjacent footers; torn/gapped files use the scanner.
fn footer_chain(reader: &mut dyn ReadSeek, mut end: u64) -> Result<Option<Vec<u64>>, Error> {
    let mut offsets = Vec::new();
    let mut footer = [0; FOOTER_SIZE as usize];
    while end != 16 {
        if end < 16 + FOOTER_SIZE || offsets.len() == 1_000_000 {
            return Ok(None);
        }
        let offset = end - FOOTER_SIZE;
        reader.seek(SeekFrom::Start(offset))?;
        reader.read_exact(&mut footer)?;
        if &footer[..8] != FOOTER || blake3::hash(&footer[..64]).as_bytes() != &footer[64..] {
            return Ok(None);
        }
        let start = u64::from_le_bytes(footer[8..16].try_into().map_err(|_| Error::Invalid)?);
        let size = u64::from_le_bytes(footer[16..24].try_into().map_err(|_| Error::Invalid)?);
        if start < 16 || size > MAX_RECORD || start.checked_add(size) != Some(offset) {
            return Ok(None);
        }
        offsets.push(offset);
        end = start;
    }
    offsets.reverse();
    Ok(Some(offsets))
}

/// Compacts live originals and one checkpoint through an atomic storage replacement.
/// Failure before replacement leaves the original stream intact.
pub fn compact(storage: &dyn crate::Storage, handle: crate::Handle) -> Result<(), Error> {
    let mut reader = storage.open(handle)?;
    let board = read(reader.as_mut())?;
    let temporary = storage.temporary(handle)?;
    let mut writer = storage.append(temporary)?;
    initialize(&mut writer)?;
    let mut offset = 16;
    let mut copied = std::collections::HashSet::new();
    for item in board.scene.items() {
        // Notes carry no original bytes; only image blobs are copied forward.
        let Some(blob_id) = item.blob() else {
            continue;
        };
        if !copied.insert(blob_id) {
            continue;
        }
        let blob = board.blobs.get(&blob_id).ok_or(Error::Invalid)?;
        reader.seek(SeekFrom::Start(blob.offset))?;
        let mut bytes = vec![0; blob.length as usize];
        reader.read_exact(&mut bytes)?;
        if blake3::hash(&bytes) != blob_id {
            return Err(Error::Invalid);
        }
        offset = append(&mut writer, offset, 1, &bytes)?;
    }
    append(&mut writer, offset, 3, &snapshot(&board.scene)?)?;
    writer.flush()?;
    drop(writer);
    drop(reader);
    storage.sync(temporary)?;
    storage.replace(temporary, handle)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn pdf_import_footer_commits_every_page_or_none() {
        let original = include_bytes!("../../../corpus/pdf/rotated-vector.pdf");
        let hash = blake3::hash(original);
        let mut scene = moth_scene::Scene::default();
        let mut file = Vec::new();
        super::initialize(&mut file).unwrap();
        let offset = super::append(&mut file, 16, 1, original).unwrap();
        for index in 0..2 {
            let item = moth_scene::Item::pdf_page(
                hash,
                index,
                moth_scene::Rect {
                    x: index as f32 * 100.,
                    y: 0.,
                    width: 100.,
                    height: 100.,
                },
                scene.top(),
            );
            let id = item.id;
            let inverse = scene
                .apply(moth_scene::Command::Insert(item.clone()))
                .unwrap();
            scene.apply(inverse).unwrap();
            assert!(scene.get(id).is_none());
            scene.apply(moth_scene::Command::Insert(item)).unwrap();
        }
        let batch = super::snapshot(&scene).unwrap();
        super::append(&mut file, offset, super::PDF_IMPORT, &batch).unwrap();
        for cut in offset as usize..file.len() {
            let truncated = super::read(&mut std::io::Cursor::new(&file[..cut])).unwrap();
            assert!(truncated.scene.is_empty());
        }
        let loaded = super::read(&mut std::io::Cursor::new(file)).unwrap();
        assert_eq!(loaded.blobs.len(), 1);
        assert_eq!(loaded.scene.len(), 2);
        for item in scene.items() {
            assert_eq!(loaded.scene.get(item.id), Some(item));
        }
    }

    use super::*;
    use proptest::prelude::*;
    use std::io::Cursor;
    #[test]
    fn healthy_records_are_hashed_without_scanning_their_payloads() {
        struct Count(Cursor<Vec<u8>>, usize);
        impl std::io::Read for Count {
            fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
                let count = std::io::Read::read(&mut self.0, bytes)?;
                self.1 += count;
                Ok(count)
            }
        }
        impl std::io::Seek for Count {
            fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
                std::io::Seek::seek(&mut self.0, from)
            }
        }
        let original = vec![42; 2 * 1024 * 1024];
        let (_, mut item) = base();
        item.content = Content::Image(blake3::hash(&original));
        let mut bytes = Vec::new();
        initialize(&mut bytes).unwrap();
        append(&mut bytes, 16, 1, &original).unwrap();
        let offset = bytes.len() as u64;
        append(
            &mut bytes,
            offset,
            2,
            &encode(&Command::Insert(item.clone())),
        )
        .unwrap();
        let mut reader = Count(Cursor::new(bytes), 0);
        assert_eq!(read(&mut reader).unwrap().scene.get(item.id), Some(&item));
        assert!(reader.1 < original.len() + 2048);
    }
    #[test]
    fn provenance_checkpoint_roundtrip_and_every_torn_tail_keep_the_previous_board() {
        let (mut bytes, image) = base();
        let mut board = read(&mut Cursor::new(&bytes)).unwrap();
        let mut group = Item::group(
            Group {
                title: "Source".into(),
                color: 1,
            },
            image.rect,
            Default::default(),
        );
        group.origin = "я".repeat(moth_scene::MAX_SOURCE / 2);
        board.scene.apply(Command::Insert(group.clone())).unwrap();
        let start = bytes.len();
        append(
            &mut bytes,
            start as u64,
            3,
            &snapshot(&board.scene).unwrap(),
        )
        .unwrap();
        for cut in start..bytes.len() {
            let restored = read(&mut Cursor::new(&bytes[..cut])).unwrap();
            assert_eq!(restored.scene.get(image.id), Some(&image), "cut at {cut}");
            assert!(restored.scene.get(group.id).is_none());
        }
        let restored = read(&mut Cursor::new(&bytes)).unwrap();
        assert_eq!(restored.scene.get(group.id), Some(&group));

        let mut oversized = group.clone();
        oversized.origin.push('a');
        assert!(Scene::default().apply(Command::Insert(oversized)).is_err());
        let encoded = encode(&Command::Insert(group));
        let mut nested = vec![23, 1, 0, b'x'];
        nested.extend_from_slice(&encoded);
        assert!(decode(&nested).is_err());
        let mut invalid = encoded;
        invalid[3] = 0xff;
        assert!(decode(&invalid).is_err());
        invalid[1..3].copy_from_slice(&4097u16.to_le_bytes());
        assert!(decode(&invalid).is_err());
        assert!(decode(&[23, 1, 0, b'x', 2]).is_err());
    }

    #[test]
    fn schema_nine_migrates_to_ten_without_changing_items() {
        let old = read(&mut Cursor::new(
            include_bytes!("../../../corpus/moth/v9.moth").as_slice(),
        ))
        .unwrap();
        assert!(old.scene.items().all(|item| item.origin.is_empty()));
        let restored = restore(&snapshot(&old.scene).unwrap(), &old.blobs).unwrap();
        for item in old.scene.items() {
            assert_eq!(restored.get(item.id), Some(item));
        }
    }

    #[test]
    fn schema_thirteen_opens_without_guides_and_overlay_commands_survive_replay() {
        let fixture = include_bytes!("../../../corpus/moth/v13.moth");
        let mut board = read(&mut Cursor::new(fixture)).unwrap();
        assert!(
            board
                .scene
                .items()
                .all(|item| item.transform.composition == Default::default())
        );
        let item = board
            .scene
            .items()
            .find(|item| item.blob().is_some())
            .unwrap();
        let id = item.id;
        let mut transform = item.transform;
        transform.composition = moth_scene::Composition {
            enabled: true,
            guides: moth_scene::Guide::Spiral.bit() | moth_scene::Guide::Cross.bit(),
            grid: [3, 5],
            square_count: 7,
            turn: 3,
            mirror: true,
            inscribed: true,
            ratio: 1.25,
            color: [12, 34, 56],
            opacity: 77,
        };
        let command = encode(&Command::SetTransform { id, transform });
        for i in 0..command.len() {
            assert!(decode(&command[..i]).is_err());
        }
        board.scene.apply(decode(&command).unwrap()).unwrap();
        assert_eq!(board.scene.get(id).unwrap().transform, transform);
        let mut broken = command;
        broken[6] = 4;
        assert!(decode(&broken).is_err());
    }

    #[test]
    fn schema_fourteen_migrates_its_single_preset() {
        let bytes = include_bytes!("../../../corpus/moth/v14.moth");
        assert_eq!(bytes[4], 14);
        let board = read(&mut Cursor::new(bytes)).unwrap();
        let guide = board
            .scene
            .items()
            .find(|item| item.transform.composition.enabled)
            .unwrap()
            .transform
            .composition;
        assert_eq!(
            guide.selected().collect::<Vec<_>>(),
            [moth_scene::Guide::Spiral]
        );
        assert_eq!(guide.opacity, 73);
    }

    #[test]
    fn schema_twelve_migrates_with_unmarked_images_and_keeps_note_colors() {
        let bytes = include_bytes!("../../../corpus/moth/v12.moth");
        assert_eq!(bytes[4], 12);
        let old = read(&mut Cursor::new(bytes.as_slice())).unwrap();
        assert!(
            old.scene
                .items()
                .all(|item| item.transform.image_mark == ImageMark::None)
        );
        assert!(
            old.scene
                .items()
                .any(|item| item.note().is_some() && item.transform.note_color != 0)
        );
        let migrated = restore(&snapshot(&old.scene).unwrap(), &old.blobs).unwrap();
        for item in old.scene.items() {
            assert_eq!(migrated.get(item.id), Some(item));
        }
    }

    fn base() -> (Vec<u8>, Item) {
        let mut bytes = Vec::new();
        initialize(&mut bytes).unwrap();
        append(&mut bytes, 16, 1, b"original").unwrap();
        let item = Item::image(
            blake3::hash(b"original"),
            Rect {
                x: 0.,
                y: 0.,
                width: 1.,
                height: 1.,
            },
            None,
        );
        let offset = bytes.len() as u64;
        append(
            &mut bytes,
            offset,
            2,
            &encode(&Command::Insert(item.clone())),
        )
        .unwrap();
        (bytes, item)
    }
    #[test]
    fn every_truncation_retains_previous_checkpoint() {
        let (mut bytes, item) = base();
        let previous = bytes.len();
        append(
            &mut bytes,
            previous as u64,
            2,
            &encode(&Command::Remove(item.id)),
        )
        .unwrap();
        for cut in previous..bytes.len() {
            let board = read(&mut Cursor::new(&bytes[..cut])).unwrap();
            assert_eq!(board.scene.get(item.id), Some(&item));
        }
        assert!(read(&mut Cursor::new(&bytes)).unwrap().scene.is_empty());
    }
    #[test]
    fn marked_checkpoint_with_guide_is_atomic_at_every_truncation() {
        let (mut bytes, item) = base();
        let mut scene = Scene::default();
        let mut marked = item.clone();
        marked.transform.image_mark = ImageMark::Star;
        marked.transform.composition = moth_scene::Composition {
            enabled: true,
            guides: moth_scene::Guide::Armature.bit(),
            ..Default::default()
        };
        scene.apply(Command::Insert(marked.clone())).unwrap();
        let start = bytes.len();
        append(&mut bytes, start as u64, 3, &snapshot(&scene).unwrap()).unwrap();
        for cut in start..bytes.len() {
            let board = read(&mut Cursor::new(&bytes[..cut])).unwrap();
            assert_eq!(board.scene.get(item.id), Some(&item));
        }
        let board = read(&mut Cursor::new(bytes)).unwrap();
        assert_eq!(board.scene.get(item.id), Some(&marked));
    }

    #[test]
    fn checkpoint_is_atomic_at_every_truncation() {
        let (mut bytes, item) = base();
        let start = bytes.len();
        append(
            &mut bytes,
            start as u64,
            3,
            &snapshot(&Scene::default()).unwrap(),
        )
        .unwrap();
        for cut in start..bytes.len() {
            assert_eq!(
                read(&mut Cursor::new(&bytes[..cut]))
                    .unwrap()
                    .scene
                    .get(item.id),
                Some(&item)
            );
        }
        assert!(read(&mut Cursor::new(bytes)).unwrap().scene.is_empty());
    }
    #[test]
    fn a_checkpoint_rewritten_over_history_reads_the_same_at_every_torn_byte() {
        let (mut bytes, item) = base();
        let history = bytes.len() as u64;
        // Older checkpoints and previews, then the checkpoint the save just made.
        let mut moved = item.clone();
        let mut offset = history;
        for x in 1..6 {
            moved.rect.x = x as f32;
            let mut scene = Scene::default();
            scene.apply(Command::Insert(moved.clone())).unwrap();
            offset = append(&mut bytes, offset, 3, &snapshot(&scene).unwrap()).unwrap();
            offset = append(&mut bytes, offset, PREVIEW, &[7; 300]).unwrap();
        }
        let checkpoint = snapshot(&{
            let mut scene = Scene::default();
            scene.apply(Command::Insert(moved.clone())).unwrap();
            scene
        })
        .unwrap();
        let end = append(&mut bytes, offset, 3, &checkpoint).unwrap();
        let mut over = Vec::new();
        let cut = checkpoint_over(&mut over, history, offset, &checkpoint)
            .unwrap()
            .unwrap();
        assert_eq!(over.len() as u64, offset - history);
        let at = history as usize;
        for torn in 0..=over.len() {
            let mut file = bytes.clone();
            file[at..at + torn].copy_from_slice(&over[..torn]);
            let board = read(&mut Cursor::new(&file)).unwrap();
            assert_eq!(board.scene.get(item.id), Some(&moved), "torn at {torn}");
            if torn == over.len() {
                assert!(!board.recovered, "the filled space chains like history did");
            }
        }
        let mut file = bytes.clone();
        file[at..offset as usize].copy_from_slice(&over);
        file.truncate(cut as usize);
        let board = read(&mut Cursor::new(&file)).unwrap();
        assert!(!board.recovered);
        assert_eq!(board.scene.get(item.id), Some(&moved));
        assert!(end > cut);
        // Space it cannot fill exactly is left alone.
        let tight = history + checkpoint.len() as u64 + FOOTER_SIZE;
        for space in [tight - 1, tight + 1, tight + FOOTER_SIZE - 1] {
            let mut none = Vec::new();
            assert!(
                checkpoint_over(&mut none, history, space, &checkpoint)
                    .unwrap()
                    .is_none()
            );
            assert!(none.is_empty());
        }
        let mut exact = Vec::new();
        assert!(
            checkpoint_over(&mut exact, history, tight + FOOTER_SIZE, &checkpoint)
                .unwrap()
                .is_some()
        );
        // Space larger than one filler record is split without leaving a sliver.
        let wide = tight + 2 * (MAX_PREVIEW + FOOTER_SIZE) + 10;
        let mut large = Vec::new();
        checkpoint_over(&mut large, history, wide, &checkpoint)
            .unwrap()
            .unwrap();
        assert_eq!(large.len() as u64, wide - history);
    }
    #[test]
    fn schema_ten_keeps_plain_notes_and_previews() {
        let fixture = include_bytes!("../../../corpus/moth/v10.moth");
        let mut reader = std::io::Cursor::new(&fixture[..]);
        assert!(peek_preview(&mut reader).unwrap().is_some());
        let board = read(&mut reader).unwrap();
        assert!(
            board
                .scene
                .items()
                .filter(|item| item.note().is_some())
                .all(|item| !item.transform.note_markup)
        );
    }

    #[test]
    fn stroke_roundtrip_validates_points_and_rejects_truncated_payloads() {
        let item = Stroke::item(
            vec![[0., 12.], [30., 40.], [45., 20.]],
            moth_scene::StrokeStyle::Marker,
            11.,
            [255, 190, 10],
            None,
        )
        .unwrap();
        let command = Command::Insert(item.clone());
        let encoded = encode(&command);
        let mut scene = Scene::default();
        let inverse = scene.apply(decode(&encoded).unwrap()).unwrap();
        assert_eq!(scene.get(item.id), Some(&item));
        let (mut bytes, previous) = base();
        let offset = bytes.len() as u64;
        append(&mut bytes, offset, 3, &snapshot(&scene).unwrap()).unwrap();
        for cut in offset as usize..bytes.len() {
            let loaded = read(&mut Cursor::new(&bytes[..cut])).unwrap();
            assert!(loaded.scene.get(previous.id).is_some());
            assert!(loaded.scene.get(item.id).is_none());
        }
        let loaded = read(&mut Cursor::new(&bytes)).unwrap();
        assert_eq!(loaded.scene.get(item.id), Some(&item));
        scene.apply(inverse).unwrap();
        assert!(scene.is_empty());
        for n in 0..90 + 3 * 8 + 2 {
            assert!(decode(&encoded[..n]).is_err());
        }
        let mut invalid = encoded;
        invalid[90..94].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(decode(&invalid).is_err());
    }

    #[test]
    fn marker_tap_round_trips_as_a_round_stroke() {
        let point = [10., -15.];
        let dot = Stroke::dot(
            point,
            moth_scene::StrokeStyle::Marker,
            12.,
            [23, 45, 67],
            None,
        )
        .unwrap();
        let data = encode(&Command::Insert(dot.clone()));
        let Command::Insert(decoded) = decode(&data).unwrap() else {
            panic!("expected a stroke insert");
        };
        assert_eq!(decoded, dot);
        assert_eq!(decoded.stroke().unwrap().dot_center(), Some([0.5; 2]));
        assert!(decoded.hits(point, 0.));
        assert!(!decoded.hits([17., -15.], 0.));
    }

    #[test]
    fn attached_arrow_survives_checkpoint_and_truncation() {
        let (mut bytes, previous) = base();
        let mut scene = read(&mut Cursor::new(&bytes)).unwrap().scene;
        let from = Item::text(
            "A",
            Rect {
                x: 10.,
                y: 0.,
                width: 20.,
                height: 20.,
            },
            None,
        );
        let to = Item::text(
            "B",
            Rect {
                x: 150.,
                ..from.rect
            },
            None,
        );
        let arrow = Stroke::connector(&from, &to, 4., [23, 45, 67], None).unwrap();
        let encoded = encode(&Command::Insert(arrow.clone()));
        assert_eq!(encoded[0], 28);
        for length in 0..53 {
            assert!(decode(&encoded[..length]).is_err());
        }
        let mut corrupt = encoded.clone();
        corrupt[49..53].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(decode(&corrupt).is_err());
        scene.apply(Command::Insert(from)).unwrap();
        let target = to.id;
        let rect = to.rect;
        scene.apply(Command::Insert(to)).unwrap();
        scene.apply(decode(&encoded).unwrap()).unwrap();
        scene
            .apply(Command::SetRect {
                id: target,
                rect: Rect { y: 80., ..rect },
            })
            .unwrap();
        let offset = bytes.len() as u64;
        append(&mut bytes, offset, 3, &snapshot(&scene).unwrap()).unwrap();
        for cut in offset as usize..bytes.len() {
            let loaded = read(&mut Cursor::new(&bytes[..cut])).unwrap();
            assert!(loaded.scene.get(previous.id).is_some());
            assert!(loaded.scene.get(arrow.id).is_none());
        }
        let loaded = read(&mut Cursor::new(&bytes)).unwrap();
        assert_eq!(loaded.scene.len(), scene.len());
        for item in scene.items() {
            assert_eq!(loaded.scene.get(item.id), Some(item));
        }
    }

    #[test]
    fn unsupported_schema_is_rejected() {
        let (mut bytes, _) = base();
        bytes[4] = SCHEMA + 1;
        assert!(matches!(read(&mut Cursor::new(bytes)), Err(Error::Invalid)));
    }
    #[test]
    fn schema_six_fixture_keeps_nested_groups() {
        let bytes = include_bytes!("../../../corpus/moth/v6.moth");
        assert_eq!(bytes[4], 6);
        let board = read(&mut Cursor::new(bytes.as_slice())).unwrap();
        let outer = board
            .scene
            .items()
            .find(|item| item.group_style().is_some_and(|g| g.title == "outer"))
            .unwrap();
        let inner = board
            .scene
            .items()
            .find(|item| item.parent == Some(outer.id))
            .unwrap();
        assert!(inner.is_group());
        assert_eq!(board.scene.children(inner.id).count(), 2);
        let restored = restore(&snapshot(&board.scene).unwrap(), &board.blobs).unwrap();
        for item in board.scene.items() {
            assert_eq!(restored.get(item.id), Some(item));
        }
    }
    #[test]
    fn schema_seven_fixture_ends_with_a_preview_the_reader_skips() {
        let bytes = include_bytes!("../../../corpus/moth/v7.moth");
        assert_eq!(bytes[4], 7);
        let board = read(&mut Cursor::new(bytes.as_slice())).unwrap();
        assert!(!board.recovered);
        let preview = peek_preview(&mut Cursor::new(bytes.as_slice()))
            .unwrap()
            .unwrap();
        assert_eq!(preview.items as usize, board.scene.len());
        assert_eq!(preview.thumbnails.len(), 1);
        assert!(preview.thumbnails[0].image.starts_with(b"\x89PNG"));
        // The older fixture has no preview: the library reads it in full.
        let v6 = include_bytes!("../../../corpus/moth/v6.moth");
        assert_eq!(peek_preview(&mut Cursor::new(v6.as_slice())).unwrap(), None);
    }
    #[test]
    fn schema_seven_migrates_to_eight_without_changing_palette_groups() {
        let old = read(&mut Cursor::new(
            include_bytes!("../../../corpus/moth/v7.moth").as_slice(),
        ))
        .unwrap();
        let current = read(&mut Cursor::new(
            include_bytes!("../../../corpus/moth/v8.moth").as_slice(),
        ))
        .unwrap();
        assert!(current.scene.items().any(|item| {
            item.group_style()
                .is_some_and(|g| g.rgb() == Some([12, 128, 240]))
        }));
        let restored = restore(&snapshot(&old.scene).unwrap(), &old.blobs).unwrap();
        for item in old.scene.items() {
            assert_eq!(restored.get(item.id), Some(item));
        }
    }
    #[test]
    fn schema_eight_migrates_to_nine_and_sources_round_trip() {
        let old = read(&mut Cursor::new(
            include_bytes!("../../../corpus/moth/v8.moth").as_slice(),
        ))
        .unwrap();
        assert!(old.scene.items().all(|item| item.source.is_none()));
        let current = read(&mut Cursor::new(
            include_bytes!("../../../corpus/moth/v9.moth").as_slice(),
        ))
        .unwrap();
        let sources: Vec<_> = current
            .scene
            .items()
            .filter_map(|item| item.source.clone())
            .collect();
        assert_eq!(
            sources.len(),
            3,
            "the fixture holds a file, an archive entry and a URL"
        );
        assert!(sources.contains(&Source::Url("https://example.com/rows.png".into())));
        // A checkpoint keeps every source exactly, and images without one stay without.
        for scene in [&old.scene, &current.scene] {
            let blobs = if std::ptr::eq(scene, &old.scene) {
                &old.blobs
            } else {
                &current.blobs
            };
            let restored = restore(&snapshot(scene).unwrap(), blobs).unwrap();
            for item in scene.items() {
                assert_eq!(restored.get(item.id), Some(item));
            }
        }
    }
    #[test]
    fn gamut_cards_round_trip_and_reject_bad_shapes() {
        let gamut = moth_scene::Gamut {
            image: Some(Uuid::now_v7()),
            view: 1,
            sort: 3,
            basis: 0xDEAD_BEEF,
            grid: (0..moth_scene::GAMUT_HUES * moth_scene::GAMUT_RINGS)
                .map(|i| i as u8)
                .collect(),
            colors: vec![([1, 2, 3], 200), ([250, 128, 0], 55)],
        };
        let rect = Rect {
            x: 1.,
            y: 2.,
            width: 30.,
            height: 40.,
        };
        let mut card = Item::gamut_card(gamut, rect, None);
        card.parent = Some(Uuid::now_v7());
        card.transform.opacity = 0.5;
        let bytes = encode(&Command::Insert(card.clone()));
        let Command::Insert(decoded) = decode(&bytes).unwrap() else {
            panic!("a gamut insert decodes to an insert");
        };
        assert_eq!(decoded, card);
        let view =
            INSERT_GAMUT_FIXED - 1 - moth_scene::GAMUT_HUES * moth_scene::GAMUT_RINGS - 4 - 2;
        for (offset, value) in [(view, 3), (view + 1, 9), (INSERT_GAMUT_FIXED - 1, 9)] {
            let mut bad = bytes.clone();
            bad[offset] = value;
            assert!(decode(&bad).is_err(), "byte {offset} = {value}");
        }
        assert!(decode(&bytes[..INSERT_GAMUT_FIXED]).is_err());
    }
    #[test]
    fn malformed_sources_are_rejected() {
        let mut item = Item::image(
            BlobId::from_bytes([3; 32]),
            Rect {
                x: 0.,
                y: 0.,
                width: 1.,
                height: 1.,
            },
            None,
        );
        item.source = Some(Source::Archive {
            archive: "/a.zip".into(),
            entry: "b.png".into(),
        });
        let bytes = encode(&Command::Insert(item.clone()));
        assert_eq!(bytes[0], 21);
        let Command::Insert(decoded) = decode(&bytes).unwrap() else {
            panic!("an image insert decodes to an insert");
        };
        assert_eq!(decoded, item);
        // The source kind sits right after the empty name, at offset 97 + 2.
        let mut unknown = bytes.clone();
        unknown[99] = 9;
        assert!(decode(&unknown).is_err());
        let mut empty = item.clone();
        empty.source = Some(Source::File(String::new()));
        assert!(decode(&encode(&Command::Insert(empty))).is_err());
        let mut long = item;
        long.source = Some(Source::Url("x".repeat(moth_scene::MAX_SOURCE + 1)));
        assert!(decode(&encode(&Command::Insert(long))).is_err());
    }
    #[test]
    fn previews_round_trip_and_reject_what_does_not_fit() {
        let thumbnail = |side| Thumbnail {
            width: side,
            height: 10,
            image: vec![7; 20],
        };
        let preview = Preview {
            items: 42,
            thumbnails: vec![thumbnail(12), thumbnail(256)],
        };
        let bytes = encode_preview(&preview).unwrap();
        assert_eq!(decode_preview(&bytes).unwrap(), preview);
        for cut in 0..bytes.len() {
            assert!(decode_preview(&bytes[..cut]).is_err(), "cut at {cut}");
        }
        let mut longer = bytes.clone();
        longer.push(0);
        assert!(decode_preview(&longer).is_err());
        assert!(
            encode_preview(&Preview {
                items: 1,
                thumbnails: vec![thumbnail(257)],
            })
            .is_err()
        );
        assert!(
            encode_preview(&Preview {
                items: 1,
                thumbnails: vec![thumbnail(1); 5],
            })
            .is_err()
        );
    }
    #[test]
    fn only_a_last_preview_counts_and_older_headers_reject_one() {
        let preview = encode_preview(&Preview {
            items: 0,
            thumbnails: Vec::new(),
        })
        .unwrap();
        let mut bytes = Vec::new();
        initialize(&mut bytes).unwrap();
        let offset = bytes.len() as u64;
        append(&mut bytes, offset, PREVIEW, &preview).unwrap();
        assert!(peek_preview(&mut Cursor::new(&bytes)).unwrap().is_some());
        assert!(read(&mut Cursor::new(&bytes)).unwrap().scene.is_empty());
        // A checkpoint after the preview makes it stale.
        let offset = bytes.len() as u64;
        append(&mut bytes, offset, 3, &snapshot(&Scene::default()).unwrap()).unwrap();
        assert_eq!(peek_preview(&mut Cursor::new(&bytes)).unwrap(), None);
        // A torn preview payload is ignored, never trusted.
        let mut torn = Vec::new();
        initialize(&mut torn).unwrap();
        append(&mut torn, 16, PREVIEW, &preview).unwrap();
        torn[16] ^= 1;
        assert_eq!(peek_preview(&mut Cursor::new(&torn)).unwrap(), None);
        // Schema 6 has no preview record.
        let mut old = bytes.clone();
        old[4] = 6;
        old.truncate(16 + preview.len() + FOOTER_SIZE as usize);
        assert!(read(&mut Cursor::new(&old)).is_err());
    }
    #[test]
    fn schema_five_migrates_to_ungrouped_items() {
        // Frozen: regenerating it with the current writer would erase this migration case.
        let bytes = include_bytes!("../../../corpus/moth/v5.moth");
        assert_eq!(bytes[4], 5);
        let board = read(&mut Cursor::new(bytes.as_slice())).unwrap();
        assert!(board.scene.items().any(|item| item.blob().is_some()
            && item.transform.sampling == moth_scene::Sampling::Nearest));
        assert!(board.scene.items().any(|item| item.note().is_some()
            && item.transform.note_wrap
            && item.transform.note_font_size == 24.));
        assert!(board.scene.items().all(|item| item.parent.is_none()));
        let restored = restore(&snapshot(&board.scene).unwrap(), &board.blobs).unwrap();
        for item in board.scene.items() {
            assert_eq!(restored.get(item.id), Some(item));
        }
    }
    #[test]
    fn group_records_survive_journal_checkpoint_and_truncation() {
        let (mut bytes, mut item) = base();
        let group = Item::group(
            Group {
                title: "refs".into(),
                color: 2,
            },
            Rect {
                x: 0.,
                y: 0.,
                width: 5.,
                height: 5.,
            },
            fractional_index::FractionalIndex::default(),
        );
        let records = [
            Command::Insert(group.clone()),
            Command::SetParent {
                id: item.id,
                parent: Some(group.id),
            },
            Command::SetGroup {
                id: group.id,
                group: Group {
                    title: "renamed".into(),
                    color: Group::custom_color([12, 128, 240]),
                },
            },
        ];
        let mut scene = read(&mut Cursor::new(&bytes)).unwrap().scene;
        let mut cuts = Vec::new();
        for command in records {
            assert_eq!(
                decode(&encode(&command)).map(|c| encode(&c)).unwrap(),
                encode(&command)
            );
            scene.apply(command.clone()).unwrap();
            let start = bytes.len();
            cuts.push(start);
            append(&mut bytes, start as u64, 2, &encode(&command)).unwrap();
        }
        item.parent = Some(group.id);
        let board = read(&mut Cursor::new(&bytes)).unwrap();
        assert_eq!(board.scene.get(item.id), Some(&item));
        assert_eq!(board.scene.get(group.id), scene.get(group.id));
        assert_eq!(
            board
                .scene
                .get(group.id)
                .unwrap()
                .group_style()
                .unwrap()
                .title,
            "renamed"
        );
        // A torn SetParent never moves the item.
        for cut in cuts[1]..cuts[2] {
            let torn = read(&mut Cursor::new(&bytes[..cut])).unwrap();
            assert_eq!(torn.scene.get(item.id).unwrap().parent, None);
        }
        let checkpoint = snapshot(&board.scene).unwrap();
        let restored = restore(&checkpoint, &board.blobs).unwrap();
        assert_eq!(restored.get(item.id), Some(&item));
        assert_eq!(restored.get(group.id), board.scene.get(group.id));
        let checkpoint_start = bytes.len();
        append(&mut bytes, checkpoint_start as u64, 3, &checkpoint).unwrap();
        for cut in checkpoint_start..bytes.len() {
            let partial = read(&mut Cursor::new(&bytes[..cut])).unwrap();
            assert_eq!(partial.scene.get(group.id), board.scene.get(group.id));
        }
        // Bad color codes, long titles and truncated records are rejected, never panics.
        let valid = encode(&Command::Insert(group));
        let mut bad = valid.clone();
        bad[33] = moth_scene::GROUP_COLORS;
        assert!(decode(&bad).is_err());
        for cut in 0..valid.len() {
            assert!(decode(&valid[..cut]).is_err());
        }
    }
    #[test]
    fn schema_four_migrates_without_losing_appearance_or_text() {
        let bytes = include_bytes!("../../../corpus/moth/v4.moth");
        assert_eq!(bytes[4], 4);
        let old = read(&mut Cursor::new(bytes.as_slice())).unwrap();
        let migrated = restore(&snapshot(&old.scene).unwrap(), &old.blobs).unwrap();
        for item in old.scene.items() {
            assert_eq!(item.transform.sampling, moth_scene::Sampling::Default);
            assert_eq!(item.transform.note_font_size, 0.);
            assert!(!item.transform.note_wrap);
            assert_eq!(migrated.get(item.id), Some(item));
        }
    }
    #[test]
    fn invalid_sampling_and_wrap_mark_byte_are_rejected() {
        let (_, item) = base();
        let transform = Transform {
            note_font_size: 24.,
            note_wrap: true,
            ..Default::default()
        };
        let valid = encode(&Command::SetTransform {
            id: item.id,
            transform,
        });
        assert!(decode(&valid).is_ok());
        for (offset, value) in [(17 + 26, 4), (17 + 31, 0xfe)] {
            let mut invalid = valid.clone();
            invalid[offset] = value;
            assert!(decode(&invalid).is_err());
        }
        for cut in 0..valid.len() {
            assert!(decode(&valid[..cut]).is_err());
        }
    }
    #[test]
    fn schema_three_migrates_appearance_and_names() {
        let bytes = include_bytes!("../../../corpus/moth/v3.moth");
        assert_eq!(bytes[4], 3);
        let old = read(&mut Cursor::new(bytes.as_slice())).unwrap();
        for item in old.scene.items() {
            assert_eq!(item.transform.opacity, 1.);
            assert!(!item.transform.grayscale);
            assert!(item.name.is_empty());
        }
        let migrated = restore(&snapshot(&old.scene).unwrap(), &old.blobs).unwrap();
        for item in old.scene.items() {
            assert_eq!(migrated.get(item.id), Some(item));
        }
    }
    #[test]
    fn schema_one_board_still_loads() {
        // Frozen schema-1 fixture: regenerating it with the current writer would erase the
        // migration case this test exists for.
        const V1: &[u8] = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../corpus/moth/v1.moth"
        ));
        assert_eq!(V1[4], 1, "corpus/moth/v1.moth must stay schema 1");
        let board = read(&mut Cursor::new(V1)).unwrap();
        assert_eq!(board.scene.len(), 1);
        let item = board.scene.items().next().unwrap();
        assert_eq!(item.transform, Transform::default());
        assert!(board.blobs.contains_key(&item.blob().unwrap()));
    }
    #[test]
    fn transform_survives_records_checkpoints_and_truncation() {
        let (mut bytes, item) = base();
        let transform = Transform {
            image_mark: ImageMark::Diamond,
            rotation: 0.75,
            flip: [true, false],
            content_offset: [-0.25, 1.5],
            content_scale: 2.5,
            content_rotation: -0.5,
            sampling: moth_scene::Sampling::Nearest,
            note_font_size: 24.,
            note_wrap: true,
            ..Transform::default()
        };
        let mut scene = read(&mut Cursor::new(&bytes)).unwrap().scene;
        scene
            .apply(Command::SetTransform {
                id: item.id,
                transform,
            })
            .unwrap();
        let start = bytes.len();
        append(
            &mut bytes,
            start as u64,
            2,
            &encode(&Command::SetTransform {
                id: item.id,
                transform,
            }),
        )
        .unwrap();
        assert_eq!(
            read(&mut Cursor::new(&bytes))
                .unwrap()
                .scene
                .get(item.id)
                .unwrap()
                .transform,
            transform
        );
        let mut restored = restore(
            &snapshot(&scene).unwrap(),
            &read(&mut Cursor::new(&bytes)).unwrap().blobs,
        )
        .unwrap();
        assert_eq!(restored.get(item.id).unwrap().transform, transform);
        restored
            .apply(Command::SetTransform {
                id: item.id,
                transform: Transform::default(),
            })
            .unwrap();
        assert_eq!(
            restored.get(item.id).unwrap().transform,
            Transform::default()
        );
        // A torn transform record never becomes a committed change.
        for cut in start..bytes.len() {
            assert_eq!(
                read(&mut Cursor::new(&bytes[..cut]))
                    .unwrap()
                    .scene
                    .get(item.id)
                    .unwrap()
                    .transform,
                Transform::default()
            );
        }
    }
    #[test]
    fn append_after_torn_record_and_corrupt_record() {
        let (mut bytes, item) = base();
        bytes.extend_from_slice(b"abandoned write");
        let offset = bytes.len() as u64;
        append(&mut bytes, offset, 2, &encode(&Command::Remove(item.id))).unwrap();
        assert!(read(&mut Cursor::new(&bytes)).unwrap().scene.is_empty());
        bytes[offset as usize] ^= 1;
        assert_eq!(
            read(&mut Cursor::new(bytes)).unwrap().scene.get(item.id),
            Some(&item)
        );
    }
    #[test]
    fn note_survives_insert_edit_checkpoint_and_truncation() {
        let mut bytes = Vec::new();
        initialize(&mut bytes).unwrap();
        let rect = Rect {
            x: 5.,
            y: 6.,
            width: 20.,
            height: 10.,
        };
        let note = Item::text("hello", rect, None);
        let id = note.id;
        let offset = bytes.len() as u64;
        append(&mut bytes, offset, 2, &encode(&Command::Insert(note))).unwrap();
        let start = bytes.len();
        append(
            &mut bytes,
            start as u64,
            2,
            &encode(&Command::SetText {
                id,
                text: "world".into(),
            }),
        )
        .unwrap();
        // A torn SetText never becomes a committed change.
        for cut in start..bytes.len() {
            let board = read(&mut Cursor::new(&bytes[..cut])).unwrap();
            assert_eq!(board.scene.get(id).unwrap().note(), Some("hello"));
        }
        let board = read(&mut Cursor::new(&bytes)).unwrap();
        assert_eq!(board.scene.get(id).unwrap().note(), Some("world"));
        assert!(board.blobs.is_empty());
        // A checkpoint restores notes without any blob, and undo removes cleanly.
        let restored = restore(&snapshot(&board.scene).unwrap(), &board.blobs).unwrap();
        assert_eq!(restored.get(id), board.scene.get(id));
        let mut scene = restored;
        let inverse = scene.apply(Command::Remove(id)).unwrap();
        assert!(scene.get(id).is_none());
        scene.apply(inverse).unwrap();
        assert_eq!(scene.get(id).unwrap().note(), Some("world"));
    }
    proptest! {
        #[test]
        fn connected_shapes_roundtrip(x in -1000i16..1000, y in -1000i16..1000) {
            use moth_scene::StrokeStyle;
            let (x,y) = (f32::from(x),f32::from(y));
            let mut scene = Scene::default();
            let note = Item::text("Target", Rect { x: x+300., y, width: 50., height: 50. }, None);
            scene.apply(Command::Insert(note.clone())).unwrap();
            for style in [StrokeStyle::Line, StrokeStyle::Rectangle, StrokeStyle::Ellipse] {
                let shape = Stroke::item(vec![[x+80.,y+40.],[x,y]], style, 4., [7;3], scene.top()).unwrap();
                scene.apply(Command::Insert(shape.clone())).unwrap();
                let arrow = Stroke::connector(&shape,&note,4.,[0;3],scene.top()).unwrap();
                prop_assert!(arrow.connector_frame().is_none());
                scene.apply(Command::Insert(arrow)).unwrap();
            }
            let mut file = Vec::new();
            initialize(&mut file).unwrap();
            let offset = file.len() as u64;
            append(&mut file, offset, 3, &snapshot(&scene).unwrap()).unwrap();
            let saved = read(&mut Cursor::new(file)).unwrap();
            for item in scene.items() {
                prop_assert_eq!(saved.scene.get(item.id), Some(item));
            }
        }

        #[test]
        fn pdf_page_roundtrips_and_undoes(index in 0..2u32, x in -4000f32..4000.) {
            let original = include_bytes!("../../../corpus/pdf/rotated-vector.pdf");
            let mut scene = Scene::default();
            let page = Item::pdf_page(blake3::hash(original), index, Rect { x, y: 0., width: 20., height: 30. }, None);
            let inverse = scene.apply(Command::Insert(page.clone())).unwrap();
            scene.apply(inverse).unwrap();
            prop_assert!(scene.is_empty());
            scene.apply(Command::Insert(page.clone())).unwrap();
            let mut file = Vec::new();
            initialize(&mut file).unwrap();
            let offset = append(&mut file, 16, 1, original).unwrap();
            append(&mut file, offset, 3, &snapshot(&scene).unwrap()).unwrap();
            let saved = read(&mut Cursor::new(file)).unwrap();
            prop_assert_eq!(saved.scene.get(page.id), Some(&page));
        }

        #[test]
        fn scene_roundtrip(x in -10000f32..10000., y in -10000f32..10000., rotation in -10f32..10., scale in 0.01f32..100., dx in -5f32..5., dy in -5f32..5., mirror in any::<bool>(), spin in -10f32..10., opacity in 0f32..=1., grayscale in any::<bool>(), sampling in 0u8..4, note_font_size in 1f32..200., note_wrap in any::<bool>(), note_markup in any::<bool>(), note_color in 0u8..moth_scene::NOTE_COLORS, mark in 0..ImageMark::ALL.len(), guide in 0..moth_scene::Guide::ALL.len(), visible in any::<bool>(), name in "[a-zA-Z0-9_]{0,40}[.]png") {
            let (mut bytes,mut item)=base();
            item.rect.x=x; item.rect.y=y; item.name=name;
            item.transform=Transform{opacity,grayscale,sampling:moth_scene::Sampling::from_code(sampling).unwrap(),note_font_size,note_wrap,note_markup,note_kind: NoteKind::Card,note_color,image_mark:ImageMark::ALL[mark],composition:moth_scene::Composition{guides: moth_scene::Guide::ALL[guide].bit(),enabled:visible,..Default::default()},rotation,flip:[mirror,!mirror],content_offset:[dx,dy],content_scale:scale,content_rotation:spin};
            let offset=bytes.len() as u64;
            append(&mut bytes,offset,2,&encode(&Command::Remove(item.id))).unwrap();
            let offset=bytes.len() as u64;
            append(&mut bytes,offset,2,&encode(&Command::Insert(item.clone()))).unwrap();
            let offset=bytes.len() as u64;
            append(&mut bytes,offset,2,&encode(&Command::SetRect{id:item.id,rect:item.rect})).unwrap();
            let offset=bytes.len() as u64;
            append(&mut bytes,offset,2,&encode(&Command::SetTransform{id:item.id,transform:item.transform})).unwrap();
            let board=read(&mut Cursor::new(bytes)).unwrap();
            prop_assert_eq!(board.scene.get(item.id),Some(&item));
            prop_assert_eq!(board.scene.top(),Some(&item.z));
            let checkpoint=snapshot(&board.scene).unwrap();
            let mut restored=restore(&checkpoint,&board.blobs).unwrap();
            prop_assert_eq!(restored.get(item.id),Some(&item));
            prop_assert_eq!(restored.top(),Some(&item.z));
            restored.apply(Command::Remove(item.id)).unwrap();
            prop_assert!(restored.top().is_none());
        }
        #[test]
        fn group_roundtrip(title in "[a-zA-Z0-9 ]{0,60}", color in proptest::prop_oneof![0u32..u32::from(moth_scene::GROUP_COLORS), (0u32..=0xffffff).prop_map(|c| c | 0x1000000)], nested in any::<bool>()) {
            let (mut bytes, mut item) = base();
            let rect = Rect { x: 0., y: 0., width: 1., height: 1. };
            let outer = Item::group(Group { title: title.clone(), color }, rect, fractional_index::FractionalIndex::default());
            let mut inner = Item::group(Group { title, color }, rect, fractional_index::FractionalIndex::default());
            inner.parent = nested.then_some(outer.id);
            for command in [Command::Insert(outer.clone()), Command::Insert(inner.clone()), Command::SetParent { id: item.id, parent: Some(inner.id) }] {
                let offset = bytes.len() as u64;
                append(&mut bytes, offset, 2, &encode(&command)).unwrap();
            }
            item.parent = Some(inner.id);
            let board = read(&mut Cursor::new(bytes)).unwrap();
            prop_assert_eq!(board.scene.get(item.id), Some(&item));
            let restored = restore(&snapshot(&board.scene).unwrap(), &board.blobs).unwrap();
            for id in [outer.id, inner.id, item.id] {
                prop_assert_eq!(restored.get(id), board.scene.get(id));
            }
        }
        #[test]
        fn arbitrary_input_never_panics(bytes in proptest::collection::vec(any::<u8>(),0..8192)) {
            let _=read(&mut Cursor::new(bytes));
        }
    }
}
