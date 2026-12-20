---
name: cli-anything-mothref
description: Create, inspect, arrange, annotate and export MothRef reference boards using the native mothref binary, ordinary subcommands and a stateful JSON-lines transport.
---
## Find references on an existing board

Use `mothref find BOARD --query TEXT --json` to get item IDs and bounds. Combine `--tag NAME` and `--mark star` to narrow results. Page with `--offset 1000`. Use `mothref tag BOARD --id UUID --tags "one, two"` to replace the entire local tag list on a saved image. Preserve existing tags when asked to add one. Tags and bookmarks are device-local and tied to the board path.

## Find and collect visual references

When the user gives a topic, use the available image search or browser.
If the agent-browser skill is installed, use it to browse public collections
and object galleries. No search API key is required. If this environment has
no search or browser access, say so and offer to import supplied URLs or files.

For a broad topic with no requested count, aim for 50 distinct, relevant images.
Start with at least three independent sources. Search in the user's language,
English, and the language used by relevant collections. Expand the query by
period, object type, and visual detail. Include works with unknown or restrictive
licenses unless the user requests a license filter.

If a source times out, move to the next source immediately. Allow one later
retry. Respect Retry-After on HTTP 429. Skip CAPTCHA-protected pages.
A single unavailable source is never a reason to end the whole search.

Import each direct image URL separately with `mothref add BOARD --url URL`.
Count successful imports. Skip the same photograph at different resolutions.
Keep distinct views of one object when they show the artist something new.
Keep the object-page URL alongside the image URL in the collection notes.

Stop when the target is reached or two successive rounds with fresh queries
and different sources produce no new imports. Report the actual image count,
the sources represented, and any shortfall.

# Operate MothRef boards

Use the installed `mothref` executable. The same binary contains the GUI, native
subcommands and `--agent`. From a source checkout build `cargo build -p mothref
--release` and use `target/release/mothref` (Windows: `mothref.exe`).

Start with `mothref commands --json` for the operation catalog, GUI-action coverage
and this embedded guide. Read `mothref COMMAND --help` for exact flags. Ordinary
commands auto-save successful board edits; query commands leave board files alone.

```sh
mothref create references.moth
mothref add references.moth image-a.jpg image-b.png
mothref import-zip references.moth sheets.zip --images 1-3,7
mothref import-pdf references.moth artbook.pdf --pages 1-3,7
mothref arrange references.moth --mode grid --gap 24
mothref note references.moth "Lighting study" --at 0,-100
mothref info references.moth --json
mothref export references.moth preview.png --side 1024
```

Coordinates are absolute board units: X right, Y down, independent of GUI pan/zoom.
`rect` is the unrotated frame, `bounds` its rotated envelope, and `center` its center.
Use visible bounds to space rotated items. New images start at original pixel size.
Default add/note placement is beside board bounds with a 24-unit gap; default
copies move beyond the right edge, preserving relative positions/Y. Explicit zero
positions/deltas permit overlap. Insertions preserve existing item positions.

Read UUIDs and geometry before edits. `info` is paginated at 1000 items; continue
with `--offset 1000 --limit 1000`. Global bounds cover every item. Use `--id` with
UUIDs to scope operations; omitted ids means the board for geometry/export.
Delete/group/ungroup/order require nonempty ids. Selected groups carry members.
Move takes a relative `--by dx,dy`; edit `--rect x,y,w,h` is absolute. Angles are
clockwise radians. To place B right of A, derive from their visible bounds:
`delta=[A.x+A.width+gap-B.x, A.y-B.y]`, then move B (or its group UUID).

```sh
mothref move references.moth --id UUID --by 100,-50
mothref edit references.moth --id UUID --rotation 0.3 --flip true,false
mothref group references.moth --id UUID_A UUID_B --title Lighting --color 2
mothref check references.moth --json
mothref preview references.moth ./previews --side 1024 --json
mothref preview-latest ./previews --json
```

Mutation replies return `changed` geometry (up to 1000 surviving affected objects),
`changed_total` and board bounds; inserts also return `id` and `item`. Layout grid
and optimal account for rotated envelopes. Capture a preview after layout before
making visual corrections. Bundle artifact `coordinates` and summary `preview`
provide actual `pixel_size`, `board_to_pixel` and `pixel_to_board`: per axis,
`output = input * scale + offset`. This includes native aspect-ratio padding and
is specific to that capture. Pixel [u,v] has center [u+0.5,v+0.5].

Use `mothref batch workflow.json` for JSON operation arrays (or `{ops,dry_run}`),
or `mothref batch -` for stdin. Batch saves after success. The raw operation name
for arrange is `layout`; JSON parameters use arrays, not comma-separated strings.
Use `mothref --agent` for multiple JSON-lines requests in one process:

```json
{"ops":[{"op":"create","path":"references.moth"},{"op":"add","path":"image.jpg"}]}
{"ops":[{"op":"layout","mode":"grid","gap":24},{"op":"save"},{"op":"info"}]}
```

Raw transport saves only on explicit `save`. Its undo/redo history lasts for that
process; batch can also undo earlier operations in the same invocation. One-shot
undo/redo is rejected. Scripts have at most 1000 operations and 4 MiB of JSON.
Check `ok` and the process exit status. A raw native error ends that session.

Use `--dry-run` to validate without saving board files; it still uses private
staging, but exports/preview captures are refused. `.bee`/`.pur` conversion requires
an explicit native destination, e.g. `mothref open legacy.bee -o converted.moth`.
HTTP(S) imports require explicit `add --url URL` or a raw add with `url`; the native
downloader enforces size, redirects and a total timeout. Each added image keeps
its source (absolute file path, ZIP archive and entry, or URL) in the item's
`source` field; `arrange --order path` sorts by it, folders together.
Use horizontal or vertical flow for strict ordering. Names sort by numeric value
within text. Grid and optimal pack larger items first. All layouts preserve
drawing layers and use rotated bounds.

Scripts are sequential, not transactions: earlier explicit saves/exports remain
if a later operation fails; unsaved acknowledged edits remain in GUI recovery.
Updated processes share board writer locks. Older app versions/different recovery
roots do not share that protection. Never bypass a busy-board error.

Preview is a static `preview-bundle/v1` capture from the native PNG exporter.
Optional `cli-hub previews inspect BUNDLE_DIR` only reads it. No live GUI control,
live/diff/poll preview or automated recovery selection is provided. Scene export
PNG/SVG/PDF and color sampling use bounded source previews; original/originals/ZIP
exports preserve encoded source bytes. Read `docs/CLI.md` in the checkout for the
full protocol. Ordinary file arguments (`mothref board.moth`) launch the GUI.

When grouping by source, use `group-origin` (all loose images, or `--id ...`), or
`add --group-origin` for new files. Inspect `info`'s `origin` first: older boards
and clipboard/web images have no recoverable folder label. Existing groups stay
intact and equal folder basenames can represent different origins. See
[the source grouping rules](../../docs/CLI.md#source-grouping).

Use `snap-grid --id UUID --step 100` for a point-snapping board edit on both axes.
Use `move-to-frame-edge BOARD --edge right --frame x,y,width,height --id UUID`
to move items together against an explicit board-space frame. In JSON, pass
`edge` and `frame: [x,y,width,height]`. Omit IDs to move the entire board.
The first z-sorted selected item/group supplies the anchor; selected members keep
their relative positions. The GUI context menu offers a persistent mode toggle and grid spacing together;
the mode displays its own dot grid. See [point snapping](../../docs/CLI.md#point-snapping-on-the-canvas).

Use `note BOARD TEXT --parent UUID` (JSON `parent`) with an existing group or image. Images get a new named group containing the image and note. Use the returned `item.parent` for additional notes. The `parent` command also wraps a leaf target in a group. Use `--kind heading` for a large borderless label.
Start lines with `## ` for a large heading, `> ` for a quote, `-> ` to center, three backticks and a space for literal code, `. ` for a bullet or `[ ] ` for a task. Put `[label](/absolute/path)` or `file:///absolute/path` on a separate line. In the GUI a click opens a board or reveals another file in the file manager.

Use `note` with `# Heading`, `- Item`, `1. Item` and `- [ ] Task` for
formatted cards. Use `--kind label` for a borderless literal label or `--kind list`
for a list card. JSON takes the optional `kind` field. Text and font-size edits reflow the card. Use `edit --note-markup`
to enable formatting on a legacy note and `--rect` to specify its frame explicitly.
Regular note cards wrap at their initial width and grow to fit the text.
A note card's color is set with `--note-color 0..7` on `note` or `edit` (0 is the
neutral default). Inline emphasis is written as Markdown markers (`**bold**`,
`*italic*`, `__underline__`, `~~strike~~`, `==highlight==`).

Use `mothref edit BOARD --id ID --image-mark star` to attach a mark above an
image. Values are `star`, `diamond`, `yellow`, `blue`, `green` and `none` to
remove it. In JSON, set `transform.image_mark` on `edit` and inspect it with
`info`.

Create a vector annotation with
`mothref stroke BOARD --style arrow --point 40,40 --point 160,90`. Use `--style line` for a plain
segment or `--style rectangle` and `--style ellipse` with opposite corners of
the bounding box. Each shape is a single stroke and can anchor a connector.
For freehand or
translucent strokes, use `--style pen` or `--style marker` and pass the path with
repeated `--point`. Set `--color 0xRRGGBB` and `--width N` in board units.
Use `--drawing-layer` (JSON `"drawing_layer":true`) with pen or marker to create or reuse the shared vector layer. The CLI keeps strokes separate when omitted.

JSON uses `{"op":"stroke","style":"arrow","points":[[40,40],[160,90]]}`.
Attach an arrow to two canvas frames with
`mothref stroke BOARD --style arrow --from SOURCE_UUID --to TARGET_UUID` or
`{"op":"stroke","style":"arrow","from":"SOURCE_UUID","to":"TARGET_UUID"}`.
Use `info` for item IDs and `content.targets`. A note can point to an item on
the same board with `mothref://item/UUID` or `[Detail](mothref://item/UUID)`
on its own line.



For animated references, use `mothref gif-info BOARD --id UUID` to read frame delays.
Use `mothref edit BOARD --id UUID --sampling 0..3` to set image smoothing during playback.
Use `mothref gif-frame BOARD frame.png --id UUID --frame 3` to export a composited PNG.
Omit the PNG filename to add a still to the board. Frame numbers start at 1.


## Composition guides

Use `mothref edit BOARD --id UUID --overlay thirds,cross` to stack guides, or
`--overlay spiral --overlay-turn 1 --overlay-inscribed --overlay-mirror` for an
inscribed golden spiral. Use `off`, `toggle` or `cycle` to change visibility or
preset. Other `--overlay-*` flags configure grid dimensions, custom aspect ratio,
sRGB color and opacity. JSON uses underscore names under `transform`.
Read saved settings in `transform.composition`. Use
`mothref export BOARD scene.svg --with-overlays` or JSON `"with_overlays":true`
to include visible guides in a scene export. Add `--id UUID` for one edited image.
Use `--overwrite` or JSON `"overwrite":true` to replace an existing export file.


Use `export BOARD combined.png --id GROUP_UUID --with-overlays` to render
the group members together. Use `export BOARD edited --kind edited-images
--id GROUP_UUID --with-overlays` for one PNG per edited image in a new folder.
Add `--image-format jpg` for separate JPEGs, or use a `.jpg` destination to
render one JPEG.
