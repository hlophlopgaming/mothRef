# MothRef format, schema 17

All integers and IEEE-754 f32 coordinates are little-endian. Core readers accept
seekable byte streams and never open a path. From schema 9 an image may carry its
source (where it was added from) as text the user can open again; readers treat it
as opaque metadata, see decision 0027. Schema 1 is the
first persistent format; there is no schema 0 board to migrate. Schema 2 adds item
content transforms; schema 3 adds text notes; schema 4 adds appearance and source
filenames; schema 5 adds image sampling and fixed-width note metrics; schema 6 adds
nested groups; schema 7 adds the board preview record; schema 8 adds custom RGB
group colors; schema 9 adds image sources and color gamut cards. Schema 10 adds
automatic group origins. Schema 11 adds vector annotations and formatted notes.
Schema 12 adds note card colors. Schema 13 adds image marks. Schema 14 adds composition guides. Schema 15 allows several guides on an image. Schema 16 adds PDF pages. Schema 17 adds attached arrows. The reader keeps
the older record layouts, so older boards and journals still open. A schema 1
insert carries no transform and migrates to the identity transform. Future
schemas must retain those readers and provide explicit migrations.

The 16-byte header is `MOTH`, u32 schema version `17`, then eight zero bytes.
Readers accept versions 1 through 16 and reject every other version. Every record
consists of a payload followed by a 96-byte footer:

| Footer offset | Size | Meaning |
| --- | --- | --- |
| 0 | 8 | ASCII `MOTHEND1` |
| 8 | 8 | Absolute payload offset |
| 16 | 8 | Payload length |
| 24 | 1 | Kind: 1 original blob, 2 command, 3 checkpoint, 4 board preview (schema 7) |
| 25 | 7 | Reserved, zero |
| 32 | 32 | BLAKE3 of payload |
| 64 | 32 | BLAKE3 of footer bytes 0–63 |

A footer commits exactly one payload. Writers append only, including after a
failed/torn write. Readers scan bounded windows for valid footers, verify lengths,
offsets and both checksums, and replay committed records in byte order. Records
cannot overlap a previous committed record. Junk gaps and trailing bytes set the
recovery flag. A corrupt payload is skipped; a semantically invalid committed
command returns an error, never a panic. Unsupported headers are rejected.

Original blobs contain encoded source bytes unchanged. Their payload checksum is
their content identity. The reader retains only offsets and lengths, never decoded
pixels. A command inserting an image must reference a previously committed blob.
No GPU texture format or disposable LOD cache is persisted in any schema.

Commands use these layouts:

- Insert (schema 1, tag `1`): UUIDv7 (16 bytes), BLAKE3 blob id (32 bytes),
  rectangle (four f32: x, y, width, height), remaining bytes are a validated
  fractional index. The rectangle starts at payload offset 49.
- Insert (schema 2, tag `4`): tag `1` layout with a transform (21 bytes) between the
  rectangle and the fractional index; the index starts at payload offset 86.
- Insert note (schema 3, tag `6`): UUIDv7 (16 bytes), u32 UTF-8 byte length, the
  note text, a rectangle (four f32), a transform (21 bytes), then a validated
  fractional index. The rectangle starts after the text.
- Remove: u8 `2`, UUID (16 bytes).
- SetRect: u8 `3`, UUID (16 bytes), rectangle (four f32).
- SetTransform: u8 `5`, UUID (16 bytes), transform (21 bytes).
- SetText (schema 3, tag `7`): u8 `7`, UUID (16 bytes), u32 UTF-8 byte length, the
  note text. The inverse carries the previous text.

A transform is f32 `rotation` (radians, around the frame centre), one u8 flag byte
(bit 0 flips content horizontally, bit 1 flips it vertically), two f32
`content_offset` values (content pan in frame widths and heights), f32
`content_scale` (1.0 fills the frame without distortion, clipped to it) and f32
`content_rotation` (radians inside the frame). A writer rejects non-finite values
and a non-positive `content_scale`. The scene rejects the same values, so a corrupt
transform never enters a board. Content stays clipped by the frame, which keeps the
item's indexed footprint the rotated rectangle.

Schema 4 uses new tags `8` (image insert), `9` (note insert), and `10`
(SetTransform). The 21-byte transform is extended by f32 opacity in `[0,1]` and
one grayscale byte (`0` or `1`). Insert tags then store a u16 UTF-8 filename
length (at most 1024 bytes), the filename, and the remaining fractional index.
Thus image insert tag `8` has its filename length at offset 91. Note tag `9`
places it immediately after the 26-byte transform. Tag `10` is 43 bytes total.
Names are metadata only, never filesystem paths. Readers migrate tags `1`, `4`,
`5`, `6` and `7` with opacity `1`, grayscale `false`, and an empty filename.
Frozen migration fixtures are `corpus/moth/v1.moth` through `v4.moth`.

### Migration 4 → 5

Schema 5 writes tags `11` (image insert), `12` (note insert) and `13`
(SetTransform). Its transform is 32 bytes: the existing 26 bytes followed by
u8 sampling (`0` inherit canvas preference, `1` smooth, `2` nearest neighbor,
`3` automatic), f32 note font size in world units, and a u8 whose low bit stores note wrapping. From schema 13 its upper bits store the image mark.
The font size must be finite in `[0, 1e9]`; wrapping requires a positive font size.
Unknown sampling and image mark codes are rejected. Image tag `11`
stores the filename length at offset 97; note tag `12` stores it immediately after
the transform. Tag `13` is 49 bytes total. Appearance resets preserve sampling.

Older tags migrate with sampling `0`, note font size `0` and wrapping `false`.
Zero font size retains the legacy formula: frame height divided by the explicit
line count (at least one) and by `1.3`. Creating or editing a note freezes its font
size; changing its manual width enables wrapping, while auto-sized notes expand
to their text. Multi-item proportional scaling changes both note frames and fonts.
Automatic sampling uses nearest neighbor at two screen pixels per original pixel
or above, independently of the currently resident mip. It changes neither source
bytes nor decode/cache budgets.

`corpus/moth/v5.moth` contains a sampling override and a wrapped note; regenerate
only the current fixture with `cargo xtask fixture`. Desktop saves atomically
compact an older board to schema 5 before appending a schema-5 checkpoint;
journals start with the current header. No header or committed payload is
rewritten in place. Applications that only support schemas 1–4 reject schema 5.

### Migration 5 → 6

Schema 6 adds groups: a titled backdrop that hugs its members. Every item gains an
optional parent group, written as 16 bytes where the nil UUID means "directly on the
board" (item ids are UUIDv7, never nil). New tags:

- `14` image insert: tag `11` layout with the parent between the filename and the
  fractional index.
- `15` note insert: tag `12` layout with the parent between the filename and the
  fractional index.
- `16` group insert: UUIDv7, rectangle (four f32, offset 17), u8 color code
  (offset 33, below `6`), u16 UTF-8 title length (at most 256 bytes), the title,
  the parent, then the fractional index.
- `17` SetParent: UUID, parent (33 bytes total). The inverse carries the old parent.
- `18` SetGroup: UUID, u8 color code, u16 title length, the title.

A group's rectangle is derived, not stored state: while it has members it is the
union of their rotated footprints, padded by 24 world units on the sides and bottom
and 36 on top for the title chip; while empty it shows its resting rectangle, which
is the one written in its insert and changed by SetRect. Groups keep the identity
transform; SetTransform on a group is rejected. A group can be removed only once
it is empty, groups nest at most 16 levels, and a group can never contain itself.
Color codes index theme tokens, never literal colors.

Checkpoints write parents before their members, so replaying inserts in order never
names a group that does not exist yet; the checkpoint writes a group's current
frame as its resting rectangle. Older tags migrate with no parent. `corpus/moth/v5.moth`
is now frozen; `corpus/moth/v6.moth` holds two nested groups, an image and a note.
Applications that only support schemas 1–5 reject schema 6.

### Migration 6 → 7

Schema 7 adds record kind `4`, the board preview: derived data the library shows
without reading the board. Its payload is u8 version `1`, u32 item count, u8
thumbnail count (at most 4), then per thumbnail u16 width and u16 height (1–256
pixels each), u32 byte length and that many bytes of an encoded image (PNG). The
whole payload is at most 1 MiB, and anything malformed is rejected as a whole.

Current desktop saves write one aspect-fitted PNG of the entire nonempty board.
Its PNG header carries a `tEXt` chunk with keyword `MothRef` and value `board-v1`
in the first 128 bytes. Legacy samples lack this marker, even on single-image
boards. Library renders those scenes in the background. Shell handlers only
read the embedded composite and can show it after the next desktop save.

The scene never reads a preview: readers verify its footer and checksums like any
record and skip it. A schema-6 or older file with a kind-4 record is invalid. Every
desktop save appends a fresh preview as the last record, after compaction, so a
preview is current only while it is the last committed record; the library reads it
from the end of the file (`peek_preview`) and falls back to reading the whole board
when the last record is anything else, a checksum fails or the file is older than
schema 7. Writing the preview is best effort and never fails a save. Older files need
no migration of their records: the next save compacts them to schema 7 as before
and ends with a preview. `corpus/moth/v6.moth` is now frozen; `corpus/moth/v7.moth`
holds the same items followed by a one-thumbnail preview. Applications that only
support schemas 1–6 reject schema 7.

A checkpoint contains zero or more u32-length-prefixed Insert commands. The
entire checkpoint is one record, so replacing the scene is atomic. Commands after
the last checkpoint replay through the same scene command API. Journal and board
streams share this encoding. The desktop worker appends an original before its
insertion command and syncs both before acknowledging the command to the UI.
For a command batch it appends the records in order and syncs once with the last
command, before acknowledging the entire batch. The encoding is unchanged; a
crash can recover a valid prefix of an unacknowledged batch, while every member of
an acknowledged batch is durable.
Acknowledged mutations therefore need no deferred shutdown flush.

Saving a board also appends missing live originals without syncing each record
separately. The checkpoint sync covers those originals before the save is
acknowledged; an interrupted save retains the last valid checkpoint, and the
working journal remains the independent recovery source. No encoding changes are
required for this batching.

Limits: 256 MiB per record; 64 MiB per checkpoint; 5,235 bytes per image command
(including a 1,024-byte name, a parent and a 4,096-byte fractional index);
32 KiB of note text per insert/SetText; one million scene items and blob entries
in the reader. The current UI still limits boards to 10,000 items. The desktop
journal/file budget is 8 GiB; exhaustion rejects new work instead of evicting
originals. Undo/redo retains at most 256 commands.

Explicit saves append missing blobs and one checkpoint. When backup copies are
enabled, before updating a nonempty board the desktop worker syncs an immutable
backup in app-owned storage and keeps the latest three per destination. Creation
is off by default, independently of timed autosave; a nullable `backups` field in
`library.json` overrides the global `backup_copies` setting. Older library records
inherit the global setting. Existing copies remain available after disabling
creation. A missing library card can open the latest copy as an unnamed, dirty
board with its own journal; Save As chooses its destination. Neither source is
modified by opening a copy. These preferences do not change the `.moth` encoding. Compaction writes only live originals
and a checkpoint to an exclusive temporary object beside the destination, syncs
it, then atomically replaces the destination (`ReplaceFileW` on Windows, rename
and directory sync on Unix). Failed compaction cannot destroy the previous board.
Compaction runs on the storage worker after a save when the bytes stranded among the
live originals (removed originals, and checkpoints or previews that newer originals
were appended after) exceed an eighth of the live bytes and at least 1 MiB.

Everything after the last live original is history a save reclaims in place,
without copying originals. After the new checkpoint is synced at the end of the
file, the writer writes the same checkpoint again right after the last live
original (`checkpoint_over`) and fills the rest of that space up to the new
checkpoint with empty kind-4 records, so the records still chain into it. It syncs,
then cuts the file after the rewritten checkpoint and syncs again, and the preview
follows. Until the cut, the later copy of the checkpoint stays intact: a crash at
any point reads as the board just saved, and only a crash in the middle of the
rewrite can make the reader scan for it. When a save appends new originals, it first
cuts a trailing preview, which is derived data. A save of a board that only moved
or edited items therefore leaves the file the size of its originals, one checkpoint
and one preview, and the same rewrite removes a torn tail after the originals.

## Migration 7 → 8

Schema 8 adds exact sRGB group colors while retaining the six theme palette codes.
Tags 16 and 18 keep their frozen schema-6 layouts for palette group inserts and
SetGroup commands. Two additional command tags carry custom colors:

- `19`: group insert, identical to tag 16 except the color at offset 33 is a
  little-endian u32 `0x01RRGGBB`, followed by the u16 title length, UTF-8 title,
  parent UUID and fractional index.
- `20`: SetGroup, identical to tag 18 except the color at offset 17 is that u32.

The high byte must be 1 for RGB; palette codes remain 0 through 5. Invalid colors
and overlong titles are rejected. Alpha is a presentation choice and is not stored.
Checkpoints use the same insert tags. Preview records keep the schema-7 layout.

Migration reads schemas 1–7 through their existing layouts; the next save uses the
existing atomic compaction path to write schema 8, never rewriting an old header
in place. `corpus/moth/v7.moth` remains frozen; `v8.moth` includes nested groups,
a custom RGB group, palette groups, images and notes. Older applications reject
schema 8, including boards whose groups still use palette colors.

## Migration 8 → 9

Schema 9 records where each image came from, so it can be opened again ("Open
source") and images can be arranged by file path. One command tag is added:

- `21`: image insert, identical to tag 14 up to the end of the name, then a source
  block, then the parent UUID and the fractional index. The source block is a kind
  byte and one or two strings, each a u16 byte length and UTF-8 text of 1 to 4096
  bytes:
  - `1`, path: a file, as an absolute path;
  - `2`, archive path, entry name: an entry inside a ZIP archive;
  - `3`, URL: an http(s) address the image was downloaded from.

Writers use tag 14 for an image without a source (pasted pixels, images from
imported `.bee`/`.pur` boards, images added before schema 9) and tag 21 otherwise.
Any other kind byte, an empty or overlong string, or invalid UTF-8 rejects the
command. Notes and groups never carry a source. Checkpoints use the same insert
tags; preview records keep the schema-7 layout.

Schema 9 also adds color gamut cards (decision 0028), with one more tag:

- `22`: gamut insert. Offset 0 tag, 1 item UUID, 17 rectangle (four f32), 33 the
  32-byte transform of tag 14, 65 parent UUID (nil: on the board), 81 image UUID
  (nil: none; the image the card was measured from, which need not exist), 97 view
  (0 windows, 1 cells, 2 shares), 98 sort (0 share, 1 warm to cold, 2 light to dark,
  3 hue, 4 saturation), 99 a u32 basis (a fingerprint of the image's original,
  frame proportions and content transform when measured; a different value now marks
  the card as out of date), 103 the coverage grid of 72 hue sectors × 20 saturation
  rings (1440 bytes, row-major by hue, the fullest cell 255), then a color count (0–8),
  that many colors as sRGB plus a share byte, and the fractional index.

A view or sort outside its range, more than eight colors or a short grid rejects the
command. Changing a card's view or order journals Remove plus Insert, so no update
command is needed.

Sources are metadata only: the original bytes stay in the board, and no reader
opens a source to show an image. Migration reads schemas 1–8 through their existing
layouts, where every image has no source; the next save compacts to schema 9 with
the existing atomic path. `corpus/moth/v8.moth` remains frozen; `v9.moth` holds one
image of each source kind, one without, and a gamut card. Older applications reject schema 9.

## Migration 9 → 10: automatic group origins

Grouping by source folder derives each image's folder from its existing file or
archive source. It records the folder identity on the generated group so future
imports can join it after a save, including when the group is renamed or empty.

A group with an origin uses tag `23`: u8 tag, u16 UTF-8 byte length (1–4096),
origin bytes, then one complete group insert (tag `16` or `19`). The origin
is metadata only. Nested envelopes and other insert types are rejected.

Older groups open without an origin. The next checkpoint uses the existing
atomic compaction path to migrate the board to schema 10. The schema-9 fixture
stays frozen, and `corpus/moth/v10.moth` adds a group with an origin.

## Migration 10 → 11: annotations

The shared drawing layer uses an ordinary tag `23` group with the reserved
origin `\0mothref:drawing` (a NUL byte followed by ASCII). The prefix keeps
it distinct from folder paths. Its strokes use the existing parent UUID.
Older readers that support annotations show the layer as an ordinary group.

Tag `24` inserts a vector stroke. After the tag are a UUIDv7, the frame rectangle
(four f32), the schema-5 transform (32 bytes), and the parent UUID (zero when
loose). Three u8 encode sRGB, then an f32 gives the line width as a fraction of
the frame’s shorter side, in (0, 1]. A u16 point count (2–2048) precedes that many
f32 x/y pairs normalized to [0, 1] in the unrotated frame. A u16 name length
(0–1024), its UTF-8 bytes and the fractional index finish the record. An arrow
stores its shaft and head as one path. A marker uses the item's opacity.

Bit 2 of the transform flag byte enables formatted notes without changing the
record size. Notes recognize headings, bullets, numbered entries and checklists at
the beginning of a line, with optional indentation for list entries. Either the
Markdown prefix or its visible bullet or checkbox is stored with the text.
A formatted note stores inline styles in its UTF-8 text. Distinct delimiters
can be nested, and `***` applies bold and italic together. A backslash escapes
literal inline delimiters and backslashes.
A leading backslash escapes a formatting prefix. Bits 3–4 store the presentation
(0 for a note card, 1 for a borderless label, 2 for a list card, 3 reserved).
Schema 10 and earlier use plain text and the note card presentation. The next save of an older board uses atomic compaction and writes schema 11.
The frozen schema-10 fixture stays readable. Schema 11 includes grouped and loose
strokes and a formatted note in `corpus/moth/v11.moth`.

## Migration 11 → 12: note card colors

Bits 5–7 of the transform flag byte store a note's card color (0–7). Code 0 is the
neutral default; codes 1–7 map to the theme's pastel swatches and render with the
same translucency as the default card. The record size is unchanged, so every
schema-11 tag keeps its layout; older files simply read these bits as 0 (neutral).
The next save of an older board uses atomic compaction and writes schema 12. The
frozen schema-11 fixture stays readable, and `corpus/moth/v12.moth` holds a colored
note.

## Migration 12 → 13: image marks

Bit 0 of the final transform byte still stores note wrapping. The upper bits
store the image mark code: 0 (none), 1 (star), 2 (diamond), 3 (yellow dot),
4 (blue dot), 5 (green dot). Other codes are reserved. Only images can carry
a nonzero mark. Schema 12 and earlier used 0 or 1 for the entire byte, so they
read with no mark and keep their original wrapping and note colors. The next
save uses atomic compaction to update the header. The schema-12 fixture stays
frozen, and `corpus/moth/v13.moth` includes a marked image.


### Schema 14 — composition guides

Tag `25` wraps exactly one image insert (tag `14` or `21`) or SetTransform (tag
`13`). The 14-byte prefix includes the tag and the fields below in order. The
rest of the record is the complete inner command, including its tag.

| Field | Encoding |
| --- | --- |
| Guide | u8 in cycle order, starting at zero. Thirds, grid, squares, cross, phi, spiral, golden triangles, main diagonals, baroque, sinister, dynamic symmetry, 3:4, 4:3, 1:1, 16:9, custom ratio |
| Flags | u8. Bit 0 visible, bit 1 spiral mirror, bit 2 inscribed golden rectangle. Other bits are zero |
| Grid | u8 columns, u8 rows, each 1–64. Squares use columns as the short-side count |
| Spiral orientation | u8 clockwise quarter turns, 0–3 |
| Aspect ratio | f32 little-endian width divided by height, 0.01–100 |
| Color | 3 bytes of straight sRGB, red, green, blue |
| Opacity | u8 percent, 0–100 |

The guide parameters describe normalized geometry over the visible crop. The
original blob, rectangle and transform retain their existing layouts.
An unwrapped image insert or SetTransform uses hidden thirds with a 5 × 5 grid,
orientation zero, stretching, no mirror, ratio 1.5, white and 85% opacity.
Schema 13 and earlier therefore open with hidden guides. The next save uses the
existing compaction path to migrate the header to 14. The frozen schema-13 fixture
stays readable. `corpus/moth/v14.moth` exercises the new wrapper with image source
metadata, and the same wrapper round-trips through journal replay.


### Schema 15 — stacked composition guides

Tag `26` wraps the same image inserts and SetTransform records as tag `25`.
Its 16-byte prefix replaces the single guide code with a little-endian u16
bitset. Each bit uses the guide's schema-14 code as its position. The other
fields retain their order, followed by a u8 square count (1–64). Rectangular grid
columns and square count are independent. An enabled bitset must be nonempty.

Tag `25` migrates its preset to a one-bit set and copies the first grid
dimension into the square count. The schema-14 fixture stays readable, and
`corpus/moth/v15.moth` stores more than one guide on the same image.


### Schema 16 — PDF page references

Tag `27` wraps a zero-based little-endian `u32` page index followed by an
image insert (tag `14` or `21`). The insert's blob hash identifies the entire
original PDF. It is shared by all pages from that PDF and remains a regular
original blob record. Tag `26` can wrap tag `27` to preserve composition guides.
Rasterized pages are rebuildable data.

Migrating from schema 15 preserves every existing record and item. The writer
uses the schema-16 header when it next compacts a schema-15 board.

Record kind `5` stores a group of new PDF page inserts using the checkpoint
payload layout. Its footer commits the entire import. The preceding original
blob must already exist, and replay adds the pages to the current scene without
replacing existing items. A torn record commits no pages.

### Schema 17 — attached arrows

Insert tag `28` wraps a tag-`24` stroke insert. Before the stroke record it
stores the source and destination UUIDv7s (16 bytes each), their fallback
world-space edge coordinates (four little-endian f32s in source x/y,
destination x/y order), and the width in board units (little-endian f32).
The stroke's frame and path are derived from the current target frames where
available. If a target is missing, its fallback edge position is used until
the target returns. The checkpoint orders attached arrows after any targets
it contains. A schema-16 board migrates on its next compaction, keeping its
PDF pages and all existing stroke records.

Notes store in-board item links as ordinary UTF-8 text. The desktop canvas
recognizes `mothref://item/UUID` and `[label](mothref://item/UUID)` on their
own lines. Targets are resolved by UUID on the currently open board.
