# Changelog

## Unreleased

- Notes support two heading sizes, quotes, code, centering, indentation, formatting copy and paste, and links to local files. Insert a heading label for a large title without a card.
- Create a note with an image or group selected to keep them together. Use Parent to first selected for existing items. View a group alone and press Esc to return. Layers supports F2 for individual items and shows source, dimensions and status icons.
- Developers can run focused app tests with `cargo test-app` and a test name. Test builds omit debug symbols by default to save disk space.
- Arrange shows the affected item count and pairs each flow direction with its own slider. Name, date and path actions lay out ordered rows. Mosaic keeps spacing and Tight pack omits it. Rotated frames keep their spacing and drawing layers move intact.

- Marker strokes now have round ends and even opacity through sharp turns and self-intersections, both while drawing and after reopening a board.

- Pen and marker strokes now share a collapsible Drawing Vector Layer by default. Choose Settings → Canvas → Brush strokes to keep each stroke on its own layer.

- On Windows, use DirectX 12 on affected Intel Gen 9–11 integrated GPUs and reveal the blank board when dropping the first images from the Library (#53).

> **Linux x86_64 AppImage users — filename change in the next release**
>
> We are renaming `mothref-linux-x86_64.AppImage` to `MothRef-x86_64.AppImage`.
> When the release is available, download `MothRef-x86_64.AppImage` manually from
> [GitHub Releases](https://github.com/hlophlopgaming/mothRef/releases), make it
> executable with `chmod +x MothRef-x86_64.AppImage` and launch it. Update any
> shortcuts that point to the old filename. Older updaters can still use the
> identical copy published under the old name. ARM64 users need no changes.

- Keep generated Library previews of older boards in the disk cache across restarts. Clearing the cache removes these copies.
- Show Library previews as they become ready and keep the last 64 in memory across visits. Older boards render separately so they no longer hold up the catalog.
- Reuse the whole-board preview on save and autosave when the visible content and layout are unchanged.
- See the entire board in Library cards and `.moth` thumbnails in Windows Explorer, KDE Dolphin and macOS Finder. Save older boards once to embed their preview for file managers.
- Find references with Ctrl/⌘+F, filter by image tags and marks, and see thumbnails in Layers. The native CLI adds `find` and `tag`.
- Save nine named views per board, step through camera history and hold Q over a reference to preview it. Tags and bookmarks are local to the board path on this device.
- Select two images to compare their originals side by side, with a swipe divider or as an overlay. Pan and zoom together or pick matching points to align them.
- Choose images from a ZIP by thumbnail or range and add them to the board without unpacking it. The CLI supports `import-zip`.
- On Wayland, drag an image from a browser or another app onto the board. MothRef accepts image data, HTML images and direct HTTP(S) image links.

  ![Dragging images from ArtStation onto a MothRef board](docs/showcase/artstation-mothref.gif)

  [Watch the WebM at 1600 × 900](docs/showcase/artstation-mothref.webm) · [Open the GIF at 960 × 540](docs/showcase/artstation-mothref.gif) · [Artwork on ArtStation](https://www.artstation.com/arowana)

- Show a timed drawing session beside a blank Krita canvas in both READMEs.
- Cancel opening a saved MothRef board from the loading notice, the tab or the window. Closing a clean board during loading no longer asks you to save it.
- Lower the Linux x86_64 AppImage requirement from glibc 2.39 to 2.35 for Ubuntu 22.04 compatibility.

## 0.3.0-alpha.7 — 2026-12-14

- Keep keyboard focus in the command palette search field when navigating results with the arrow keys.
- Draw lines, rounded rectangles and smooth ellipses from the bottom toolbar’s Shapes menu or with `stroke`. Hold Shift while dragging for 45° increments, squares and circles. Connect items now accepts shapes and other independent strokes as endpoints.
- Keep the selection toolbar centered when reselecting an image and keep its icons, including Export edited image, from flashing after a move.
- Keep the selected command visible when filtering the palette, ignore surrounding spaces and show keyboard hints beside Cancel.
- Keep floating images sharp when the board is zoomed out and detail comes from previews.
- Keep the current Settings section highlighted when the search contains only spaces.
- Show one search field when resizing the library and match the main buttons on empty boards and in the library.
- Keep the minimap and notices clear of visible toolbars and reclaim their space when switching to View.
- Remove the artificial pen and marker thickness limit and prevent overflow when converting large widths.
- Rework Settings with compact rows and aligned controls, a stationary section list and separate scrolling for each section.

- Refresh the floating View bar and align its opacity controls. Choose a square outline or rounded outline with transparent corners in Appearance settings. Opaque surfaces use square corners.
- Start a library from a centered welcome screen. Sidebar rows give folders and board collections a full-width click target.

- Give app windows and popups consistent borders, spacing and shadows in both themes. Make the library’s empty state easier to spot and hide the tag filter when there are no tags. Show a search hint in the command palette and remove repeated category headers. Align key combinations in the shortcut reference.

- Fix Windows updates failing while preparing the rollback copy of the installed executable.

- Draw consecutive strokes while earlier strokes are being written to disk. Released ink stays visible at its final size throughout.

- Pen and marker strokes follow the pointer while drawing, preserve deliberate corners, and leave a round mark on a tap. The bottom toolbar shows the current ink color and thickness. The eraser shows its reach, and attached arrows highlight their target.
- Drag with the right mouse button to pan. A short right-click still opens the canvas context menu.
- Choose **Shapes › Connect items** in the bottom toolbar and drag between two images, PDF pages, notes or color gamut cards. The arrow follows the target frames when they move, resize or rotate. Boards save as schema 17.
- Choose **Copy link to item** from an item's context menu, then paste the link on its own line in a note. Click the link on the saved note to jump to the item on the same board.
- Choose **Eraser** in the bottom toolbar to remove vector annotations by clicking or dragging over them. Undo restores the erased strokes together.

## 0.3.0-alpha.6 — 2026-12-06

- Fix PDF import and export failing at startup on macOS while retaining the PDF worker's allocation budget.

- Fix a Windows command-line startup crash when running a subcommand directly, including `mothref add --help`.

- Import selected or all PDF pages as separate canvas references using the page picker or `mothref import-pdf`. The board keeps a single copy of each original PDF. Boards save as schema 16.

- Keep the parsed PDF document resident while its pages are on the canvas, so zooming and panning rasterize without reopening the file for every tile. The page picker keeps scrolled-away thumbnails, and the worker reuses one page's render cache across its tiles.

- Reduce zoom lag on boards with many notes by reusing text layouts and drawing only the note shapes when the text is too small to read.

- Export a board, selection or individual edited images as JPEG. Transparent areas are filled with white.

- Choose an export scope and output in one form. Save the board or a selection as one picture, or render each edited image to its own PNG. Selecting a group exports its contents.

- Add per-image composition guides with rebindable shortcuts. Click any thumbnail to show or hide that guide and combine multiple guides on one image. Adjust line color and opacity, and use Export edited image to save the result as PNG, SVG or PDF.
- Replace an existing export file after confirming the destination. The CLI accepts `export --overwrite`.

- Keep the frame player attached to the GIF while dragging it across the board.
- Enter continues bullet lists, numbered lists and checklists even when typing or IME input arrives in the same frame.
- Press Enter to edit a selected note. Change its color and text size, undo, redo or clear inline styles directly in the editor. The toolbar shows the current formatting. Switching boards or closing a window submits the draft first and keeps it open if submission fails.
- Edit and combine bold, italic, underline, strikethrough and highlight directly in notes. Text selection, line breaks, deletion and undo work on visible characters and preserve formatting.
- Zooming in on notes reuses large glyphs across frames, reducing font texture uploads during fast zooms.
- Drag a note's corner to scale the card and text together. Hold Shift to change an individual note's wrapping width at the current font size.
- Reuse the image layer when a checklist or other controls change on a stationary board. Repaint the affected area for local image moves and keep pointer repaints local to the active window.
- Keep bottom toolbar icons steady during brief writes after editing the board.
- Return to the board library with the Home button beside the MothRef menu. Open boards stay in their tabs.
- Returning from the library to the current board reuses its resident image textures. Reopening a board with a missing preview reuses any intact zoom tiles already on disk.
- Edit notes directly on pastel cards with soft shadows. New cards have more room around the text and grow down as you type. Formatting and draft actions sit in a compact bar below the card.
- Move a selection flush to a canvas edge with Shift+arrows or Arrange › Move to frame edge. Fit and Resize to contents use the full area clear of toolbars. Fast nudging uses Ctrl/⌘+Shift+arrows.
- Make the empty board prompt easier to scan, highlight the file picker, and list AVIF among the supported image formats.
- Reuse decoded previews when zooming back and forth, and avoid decoding the same original in parallel.
- Release superseded thumbnails when zooming into images that load detail on demand.
- Keep the original save path when recovering a board after a child process temporarily inherits its file lock.

## 0.3.0-alpha.3 — 2026-12-01

- Selecting an image no longer enlarges it. During a drag, the image leans gently in proportion to horizontal pointer speed and settles when the pointer stops.

- Mark images with a star, diamond or colored dot from the context menu or selection bar. Marks move with their images and support undo. The CLI adds `edit --image-mark`. Boards save as schema 13, which requires an updated MothRef to open.

- Notes support inline formatting: bold, italic, underline, strikethrough and highlight. Type Markdown-style markers (`**bold**`, `*italic*`, `__underline__`, `~~strike~~`, `==highlight==`) or use the toolbar buttons and Ctrl/⌘+B, I, U, Shift+X, Shift+H while editing. Note cards get a soft drop shadow and a folded corner, like a sticky note.
- Give a note a pastel card color from the selection bar or context menu (yellow, pink, blue, green, purple, orange, gray, or the neutral default). The CLI adds `note-color` to `note` and `edit`.
- Animated GIFs start looping when added and keep playing after deselection. They follow the image smoothing setting during playback. Select a GIF to pause, scrub, step, adjust speed or toggle looping. Copy a full-resolution frame or drag it onto the board as a still image. The CLI adds `gif-info` and `gif-frame`.
- GIFs on a reopened board start playing on their own, not only freshly added ones. Settings › Performance adds "Play GIFs automatically" and "Fast GIF previews" (nearest-neighbor downsampling instead of the parallel area average).
- Opening a board that is already open in another MothRef window shows a dialog explaining the protection instead of a bare notice.
- GIF playback follows the file's frame timing under decode load. Sharp Pixels preserves source colors at every available preview level, and short, small GIFs reuse their frames from a bounded video-memory budget.
- Short GIFs build their playback cache in one sequential decode pass, so large boards spend less time rereading earlier frames.
- Many GIFs animate at once without stuttering: each keeps its own decoder within a bounded memory budget, and frame decoding spreads across several threads so batches no longer wait on one decode. Zooming out reuses the resident frame pyramid instead of re-decoding it.
- Check for updates at startup in standalone release builds. Download and install verified Windows, macOS and Linux updates from the app, with open boards restored after restart.
- The What’s new window displays the release notes from GitHub before installation and after a successful update. Open the installed version’s notes from Settings › General.

## 0.3.0-alpha.2 — 2026-11-23

Boards stop growing on every save and use about half the memory in the default mode; drawing tools, lists and checklists, folder groups and native installers for every platform. Boards are saved as schema 11; earlier MothRef versions cannot open them.

- The RPM package depends on `libwayland-client`, which Fedora provides, instead of `wayland`.
- Default to free placement when dragging. Enable snapping to other items and its alignment guides in Settings › Canvas and navigation.
- Saving no longer makes a `.moth` file grow. Each save used to append a full layout and a library preview (about 50–100 KB) and kept the old ones until the file was twice the size of its images. A save now writes the layout back right after the images and cuts the file there, so a board whose images did not change stays the same size. Removed images are compacted away once they exceed an eighth of the board. Saving also repairs a torn tail after the images.
- Full-resolution mode uses much less memory. Detail tiles no longer reserve unused mip levels (−25% video memory), and uploads are handed to the GPU every 16 MiB, so staging buffers no longer leave holes in the texture heap. On a 150-photo board the process went from 3.48 GB to 1.87 GB.
- Boards open faster where the file system cannot clone them (Windows, ext4): the private recovery copy is now made by the operating system instead of reading, hashing and rewriting every image.

- The window and the CLI apply journal-confirmed changes through one shared path. In the CLI, a batch with a refused command still applies the rest of its journaled commands, an import starts from an empty board, and a recovered board counts as unsaved.

- Split Insert into Label, Note and List. The inline editor uses more space, applies formatting to selected lines and supports bulleted, numbered and nested lists and checklists. Enter continues a list, Shift+Enter adds a line inside an item, and Tab changes the level. Ctrl/⌘+Enter saves the draft.

- Add Pen, Marker and Arrow to the bottom toolbar. Set color and thickness in Settings › Canvas and navigation. Strokes are editable vector items and appear in PNG, SVG and PDF exports. The native CLI adds `stroke`.
- Notes size to the font used on the canvas, including when a CLI edit changes the text or font size. Text fits inside older note frames. The note editor adds headings, bullets and checklists, and checkboxes toggle on the canvas. Boards save as schema 11, which stores vector strokes and whether a note uses formatting.

- Update AVIF decoding to `avif-decode` 3 with `rav1d`. Source builds on x86 now require NASM.

- Update the desktop UI, renderer, and other Rust dependencies. Update Trash integration to use `jiff` and remove the `chrono` advisory exception.

- Release the recovery lock when a board closes, including when a child process temporarily inherited its file descriptor.

- Update the URL parser to 2.5.9 to address RUSTSEC-2026-0592.

- Add native Linux ARM64 AppImage and binary archive builds on Ubuntu 24.04 ARM runners. Both artifacts are required before release publication; ARM32 is not included.

- Expand release packaging to Windows ZIP and setup wizard, Apple Silicon/Intel app archives and DMGs, Linux tarball/DEB/RPM/AppImage, and native Arch packages with a checksummed source archive and PKGBUILD. Publication requires every format; manual workflow runs produce artifacts without publishing. Native installer and desktop qualification remains pending.

- Move “Snap to points” into the canvas context menu and the selection More menu, with its grid spacing beside the mode toggle. Point snapping shows its own dots and Shift temporarily bypasses snapping. CLI: `snap-grid`.

- Drawing sessions preserve the resized mini window's longer side when skipping or advancing to another image.
- View mode keeps groups, their titles, notes and selection visible through the shared canvas path. The optional images-only filter now belongs to Over mode.
- Group loose images by source folder from the context menu or command palette, or enable automatic grouping in Settings › Adding. CLI: `group-origin` and `add --group-origin`. Source labels survive saving and duplication; old filename-only boards cannot recover them. This metadata was introduced in schema 10.

- The moth icon has a thicker, darker outline (`#a97c4c`, nearly three times as wide), so it no longer blends into the light default theme and stays readable at small sizes: window, titlebar, Windows executable, macOS app and Linux launcher.

## 0.3.0-alpha.1 — 2026-11-19

First public alpha (0.3): BeeRef parity, PureRef import and the zoom and memory modes are done. Boards are saved as schema 9; earlier MothRef versions cannot open them.

- Running out of video memory no longer closes MothRef. Adding many images at once (reported on Windows from about 800) could fail to create a texture before the detected video-memory limit, and the graphics library then ended the app. MothRef now keeps what fits, loads the rest on demand with the existing "does not fit in video memory" notice, and writes any other graphics error to the log instead of crashing.
- Crash reports: when MothRef did not close normally — a panic, running out of memory, a graphics driver fault — the next start shows what happened with the last log lines and, if Rust caught it, the panic. Report on GitHub opens a new issue with the report filled in; Copy report and Open log folder are next to it. Settings › For developers › Log adds Report a problem for issues that do not crash.
- View mode (Tab) shows the whole board again: groups with their titles, notes and gamut cards, not only images. The View popover's Images only option still hides them for those who want it; boards that saved the old default show everything.
- Windows: attaching above a chosen window keeps MothRef above it after you click that window. Windows does not let a background app raise its window above another app's active one, so MothRef now uses the always-on-top layer while the chosen app is active and leaves it as soon as another app is.
- Board grid and snapping: View › Show grid (Ctrl/⌘+') draws dots or lines behind images, set in Settings › Canvas (style and size; every fourth mark is stronger, and zooming far out spaces it wider). Dragged images snap their edges and centers to other images (on by default) and, with View › Snap to grid (Ctrl/⌘+Shift+'), to the grid; thin guides show what they lined up with. Hold Ctrl (⌘ on macOS) while dragging to place freely. Resizing does not snap yet.
- Color gamut: right-click an image › Color gamut shows which hues and saturations it uses on a color wheel, in three views — gamut windows, painter's cells, and hue shares with the main colors marked — and its main colors, sorted by share, warm to cold, light to dark, hue or saturation; click a color to copy its HEX code. Colors come from the part of the image its frame shows, after crop, rotation and flip. Put on board adds a gamut card beside the image with a dashed arrow to it; the card keeps its colors if the image is removed, and its view and order change from the selection bar. When the image is cropped, flipped or reframed afterwards, the card shows "Image changed" and Update color gamut measures it again. Also `mothref gamut` in the CLI. Gamut cards are not included in PNG/SVG/PDF board exports yet.
- Settings › Appearance › Show menu bar adds a classic File, Edit, View, Image, Arrange, Window and Help bar under the title bar, with every command and its shortcut. Off by default.
- Images remember where they came from: the file, the entry inside a ZIP archive, or the web address. Right-click an image › Open source shows the file selected in the file manager (or the archive it was in), or opens the address in the browser; a file that has moved says where it used to be, and pasted images say they have no source. Arrange › Arrange by file path (and By file path in the arrange options, `--order path` in the CLI) keeps each folder's images together, in name order with numbers by value. Boards are now saved as schema 9; older MothRef versions cannot open them. A shared board shows the paths its images were added from.

## 0.1.0-alpha.27 — 2026-11-17

- Agent CLI inserts images and notes beside existing board content by default and places duplicates beside the board, preserving explicit coordinates for intentional overlap. Geometry replies include world bounds and centers; preview bundles supply pixel-to-board transforms for precise visual edits.

- Add native CLI subcommands and a stateful `mothref --agent` JSON-lines interface in the same binary as the GUI: native board creation/import, images and explicit URL downloads, layout, notes/groups, transforms, undo/redo, integrity checks, originals/PNG/SVG export and preview bundles. See `docs/CLI.md` for installation, JSON scripts and agent usage. Updated GUI and CLI processes refuse concurrent writes to the same board.

## 0.1.0-alpha.26 — 2026-11-17

- Fix the Linux CI and release builds failing to install NASM: there is no prebuilt NASM 2.16.03 for Linux, so Linux now builds it from source like macOS. This release includes the alpha.25 changes below, whose publication was blocked by that failure.
- Update rustix to 1.1.6 (RUSTSEC-2026-0486). The dependency check now records why the unmaintained-chrono advisory (RUSTSEC-2026-0543) is accepted: chrono comes only from the `trash` crate.

## 0.1.0-alpha.25 — 2026-11-17

- Use the new moth mark for window icons, the titlebar, Windows executables, the macOS app bundle and Dock, Linux launchers and README headers. Settings › Appearance › Application icon offers the engraved Photocraft-style alternative and remembers it across launches. The installed launcher/file icon remains the default mark; Wayland taskbar icons follow the launcher.
- Import static AVIF images through open, drop and paste, retain originals in boards and export them as `.avif`. Previews, full-resolution tiles and baked caches use the same bounded decoder. AVIF is limited to 32 Mi pixels and 128 MiB compressed input; animations are unsupported. Building now requires Rust 1.98, CMake and a C/C++ toolchain; x86 builds also use NASM 2.16.x. The AVIF codec is linked statically.

## 0.1.0-alpha.24 — 2026-11-10

- Fix macOS CI rejecting the group RGB golden test because Metal has no software adapter. Every desktop still checks RGB pixels; Linux CI additionally forces its installed software adapter. This release includes the alpha.23 changes below, whose publication was blocked by that test.

## 0.1.0-alpha.23 — 2026-11-10

- Nested group title chips avoid overlap when zoomed out, including the inline rename editor.
- New groups receive automatic colors. Group color menus show preset swatches and offer an RGB picker with numeric channels, Apply and Cancel; custom colors survive undo, saving and exports. Boards now save as schema 8; older boards still open, but earlier MothRef versions cannot open newly saved boards.
- Pack and fit respects the selection, including a single object or group members; without selection it uses the board. The camera fits after the layout is journaled.

- Full-resolution mode opens current-format boards faster on Linux filesystems supporting reflinks: a validated private journal snapshot avoids rewriting every original. Other filesystems, old or damaged boards, and other performance modes keep the existing copy path.
- Post-import arrangement stays available for retry when the storage queue is full, keeping its insertion undo group and previous layout notification intact.
- Adding a single image keeps the current zoom and pan: the automatic arrangement no longer focuses a one-image paste or drop.

## 0.1.0-alpha.22 — 2026-11-08

- Backup copies are now off by default, separately from autosave. Enable them for all boards in Settings › General or override a board through its library card's ⋯ › Keep backup copies. Missing boards with a saved copy show “Backup available” and “Open backup”; the latest copy opens as an unsaved board for Save As, leaving the copy and original untouched. Existing copies remain accessible when creation is disabled.
- Saving large boards syncs new originals with the checkpoint instead of flushing each image separately, copies only live originals and avoids redundant compaction of newly saved data and layouts.
- Manual saves show their current stage and image count above the bottom toolbar, followed by a visible success or error notice.
- Large groups and selections keep their dropped position while the journal catches up; their frame no longer flashes back at the old position after release or replays the move after acknowledgment.
- Moving a large selection or group no longer syncs the journal separately for every member: the whole command batch is synced once before acknowledgment, greatly reducing the pause after release.
- Large image imports no longer lose files when the journal queue fills: decoded and clipboard images stay in their bounded result queues until the journal can accept them.
- Adding images from Wayland drag and drop, the clipboard, Open files or the command line no longer waits an extra 300 ms before arranging them. Wayland signals the start and end of each file list, so a pause between paths cannot arrange an incomplete drop.
- The canvas resize cursor resets on pointer release instead of staying active while the resized image or group waits for its journal write.
- Fixed the remaining 1,024-file limits in Wayland drag and drop and clipboard file lists: both now accept up to 100,000 files, matching the import queue. Wayland URI transfers allow up to 64 MiB for large file lists.
- The library opens at once with any number of boards: what each card shows (item count, size, last change) is kept in the library file and only re-read when the board file changed, and previews load for the cards on screen. 1,000 boards appear in well under a second. The library now remembers up to 100,000 boards and 1,000 folders.
- Boards are saved as schema 7: every save ends with a small preview (item count and four thumbnails), so the library reads a card from the end of the file instead of the whole board. Older boards still open and get their preview on the next save; versions of MothRef before this one cannot open schema-7 boards.
- Up to 100,000 images can be added in one go (dropped, pasted from a folder or chosen in Open file); before, only the first 1,024 were added and the rest were refused with "Import queue is full". While several images are being added, a notice at the bottom counts them: "Adding images: 240 of 1365". The "Arrange the added images?" prompt now waits until every dropped image has arrived: it used to open at the first pause in a large drag and drop and arrange only the images that had loaded by then (for example 400 of 1,014), leaving the rest where they landed.
- Library folders: create folders in the library sidebar (＋ next to Folders), drag board cards onto them or use a card's ⋯ › Folders, and give each folder a color, shown as a dot on its boards. Folders only group boards: the files stay where they are on disk, a board can be in several folders, and deleting a folder keeps its boards. The folders that came from where files lived on disk are gone.
- The library now remembers every board you opened, not just the last twenty: All boards shows them all, Recent shows the recent list. A board whose file was moved or deleted is marked "File not found"; click it to find the file, and its pin, tags and folders follow. Pins and tags carry over on first start.
- Library: each board card shows its item count, file size and when the file was last changed ("2 h ago"), and a "Not saved" chip when a recovery journal from an earlier session holds changes. Boards can be sorted by last opened, last edited, name, item count or file size. The sidebar shows how many boards each entry, stack and tag holds.
- Library: a card's "⋯" button and right-click menu offer Open, Pin / Unpin, Edit tags, Show in folder (selects the file in Explorer, Finder or the Linux file manager, or opens its folder), Remove from library (the file stays) and Move to trash…, which asks first and moves the file to the system trash, where it can be restored; a board open in a tab has to be closed first.
- Export › Originals to a folder… takes the selection into account: with images selected only those are written (a selected group brings the images inside it), each as its own file; with nothing selected, every image on the board. Exported originals, in the folder and in a ZIP, are named after the images (`fox.jpg`) instead of their content hash; the extension follows the real format, names that repeat get " (2)", and characters no file system accepts become `_`.

## 0.1.0-alpha.21 — 2026-11-06

- Zooming into a very large WebP is several times faster and uses a fraction of the memory: WebP has to be decoded as a whole frame, and each batch of tiles on screen used to decode it again, up to four at once (about 1.3 GB for an 81-megapixel image). The frame is now decoded once, shared by the tile batches and the tile bake, and released once the image's tiles are baked.
- The color picker takes colors from the whole screen. On X11 and Windows press on the board and drag outside the window: Image pickers shows the color under the pointer, and releasing copies it. On Linux (including Wayland, through the desktop's own picker) and macOS, Image pickers › Pick a color from the screen… opens the system picker. The last screen color stays in the panel as a sample.
- Settings › Adding › Reduce very large images when adding: Never (the default), or to 4096 or 8192 px on the longer side. When on, an added file larger than that is stored on the board as a smaller copy under the file's name (a JPEG stays a JPEG); the file itself is never changed.
- Settings › For developers shows the recent log: the last 400 lines, a filter for warnings and errors, a Copy button for bug reports and where the full log files are.
- The Settings window has the dialog look of the rest of the app: its own title and close button instead of a gray title bar, and the sections as a plain list where only the chosen one is filled.
- The coordinate picker answers in labelled rows in the Image pickers panel: image, pixel, original size, file format and size, size on the board and selection size. It reads only the image header, so it answers at once even on a 100-megapixel image (it used to decode the whole image on every click).
- Settings › General › Open the last board on start (off by default) opens the most recent board instead of the library, unless files were given on the command line or a recovered board is waiting.
- Settings › Adding › Bring clicked images to the front (off by default): clicking an image, or a selection, raises it above the rest.
- Command line: `mothref board.moth a.png b.jpg` opens the board and adds the images to it once it has loaded (they used to be dropped while it loaded); further boards open in their own tabs.
- The “Save as .moth to continue” dialog after opening a .bee or .pur board matches the other dialogs: the source path in its own field, Save as .moth… as the filled button (Enter), Continue without saving beside it (Esc).
- Pasting when the clipboard holds nothing usable says so in a short notice above the bottom toolbar (it used to appear only in the status line's tooltip). Bottom notices no longer float too high after the “Added images” notice closes.
- Export is a dialog card in the app's style instead of a bare window: it lists what each export gives (the board or the selection as PNG, SVG or PDF, one original, all originals to a folder, originals as ZIP) and asks where to save in the system “Save as” dialog, so there is no path to type. Copy image and Open original stay in the image menus.
- Edit selection, Arrange options and Image pickers open as panels at the right edge, under the window bar, with a title and a close button; several open panels stack instead of overlapping. Edit selection puts position and size side by side and its Apply button is the filled one; the pickers show which one is active.
- Images up to 100 megapixels (for example 12,000 × 8,334) are added at full resolution and keep every pixel when zoomed in, instead of being refused above 32 megapixels. Originals up to 256 MiB are accepted (was 64 MiB), WebP up to 100 megapixels (was 2), and large WebP and progressive JPEG decodes share one memory budget so several at once cannot exhaust RAM.
- Open original in viewer no longer opens an empty window on the board: a short notice near the bottom toolbar says it is opening, then that the image opened or why it could not. On Linux, when `xdg-open` is missing, `gio open` and `kde-open` are tried before showing an error. The menu item has its own “open externally” icon.
- Keep summary buttons clickable when dragging the session window by its background.
- Restore saved drawing-session plans and the last session setup after restarting the app.
- Support moving and resizing the drawing session mini window with a stylus on Wayland, and dragging the session summary by its background or heading. Session summaries open full screen even after a mini session; closing them restores the original window.
- Fix drawing sessions requesting image detail with the board camera and cancelling their own image loads; use the session viewport and camera to preserve reference quality.

## 0.1.0-alpha.20 — 2026-11-05

- Palettes: Settings › Appearance › Palette picks the base colors of the interface, light and dark: Graphite (plain gray, the new default), Ink (cool blue-gray), Umber (warm brown-gray) or Sage (the former green-tinted look). The accent color (formerly “Selection color”), the canvas color and the grayscale tint get one-click color samples next to the color picker. Text on and in the accent now picks its shade by real contrast, so any accent stays readable.
- Saving a board for the first time (Ctrl/⌘+S, or Save when closing) opens the system “Save as” dialog with the board’s name filled in, instead of a field for typing a path. A board converted from .bee or .pur is offered the folder it came from.
- Resize the navigator by dragging the grip in its corner facing the board; the size is remembered.
- Resizing is easier to find: hovering an image shows its corner handles, the corner under the pointer grows and fills with the accent color and the cursor turns into a resize arrow, and an image can be resized by its corner without selecting it first.
- The dialog when closing an unsaved board is clearer: “Save changes to “board”?”, one line on what is lost, “Don’t save” on its own at the left, Cancel and Save at the right. Enter saves, Esc cancels.

## 0.1.0-alpha.19 — 2026-11-04

- Fix the empty board's Choose files and Paste buttons losing clicks to canvas selection, including on first launch on Windows.

## 0.1.0-alpha.18 — 2026-11-02

- Autosave: Settings › General › Save boards automatically (off, every 15 or 30 seconds, every 1, 2, 3 or 5 minutes; every minute by default). Boards with their own .moth file save themselves once they have been unsaved that long, background tabs too. Timed saves skip the backup copy, so backups still come from deliberate saves.
- Hold the canvas toolbar's + or − button to zoom repeatedly; release to stop.
- Open/Add images uses a parented file picker on a dedicated thread, avoiding Windows COM apartment conflicts and keeping the dialog above its owner.
- On first launch, interface scale follows the monitor resolution and system DPI (including QHD and 4K), and is saved. Adjust it in Settings › Appearance › Interface scale; existing preferences are preserved.

## 0.1.0-alpha.17 — 2026-10-30

- The zoom field in the bottom toolbar shows whole percents at a fixed width, so the toolbar no longer changes width while zooming.
- Fix scrolling the Layers drawer (or any panel over the board) zooming the board underneath.
- The grayscale view can be toned with a color: Settings › Appearance › Grayscale view tint (for example sepia or blue). Shadows stay dark and highlights light; the middle tones take the color.
- Fix locking or switching to grayscale on one window's board affecting another window until its board changed.
- Fix boards with groups opening as a partial "Untitled" board from the library.
- Fix a group backdrop that sometimes stayed too large after an image was dragged out of it.
- Fix the View window bar popping in place instead of sliding down from the top edge; it now slides in and out quickly.
- Fix the navigator ignoring its opacity since it shows thumbnails. Settings › Canvas › "Images in the navigator" switches between thumbnails and plain blocks.
- A calmer interface: the title bar is a quiet strip where the open board sits on a soft tab and other boards are plain text, with a dot for unsaved changes; icon buttons have no box until you point at them; the Layers drawer is a compact tree with fold arrows, group colors and type icons; selection bars show plain words; the arrange question after adding images is a small dialog with four picture choices, and Esc leaves the images as they are; the shortcut hint is a short-lived pill without buttons.
- The minimap shows real thumbnails of the board with the visible area framed. A custom selection color stays the accent while selected rows and buttons get a calm tone of it. Context menus list only what applies to the click, in compact rows. The added-images toast and the library follow the design: a recovery card in the corner instead of a blocking dialog, a search field with an icon, and counts like "1 board" in plain text.
- Select all (Ctrl/⌘+A) selects everything on the board, or inside the group you entered.
- Drawing sessions (gesture mode, F5 or View ▸ Drawing session): practice with timed images from the whole board, the selection or a group. Pick one time per image (30 s to 10 min) or a plan of stages such as 10 × 30 s then 5 × 2 min, and save plans for later. Images are shuffled each once, shown in board order or picked at random. A 3-2-1 countdown, a ring timer that turns pink in the last 5 seconds, a soft chime on every change, pause (Space), previous and next (arrow keys) and "+30 s" are there; the panel hides while you draw. Run it full screen or in a small window kept above your drawing app that takes the shape of each image. The summary lists what was shown and for how long; star images and repeat the same order, a new shuffle, only skipped or only starred images.
- Fix "Resize window to selection" leaving the board drawn at the old size on Wayland.
- Drawing sessions: type any time per image or per stage (minutes and seconds) besides the presets; saved plans get a name, and a right click deletes one.
- Group titles and colors show at once instead of after the change reaches the disk, and the title field opens immediately after Ctrl/⌘+G.
- Fix the window staying at the mini session size after a session, and the Layers drawer's close button doing nothing without a selection.
- Groups: select images and notes and press Ctrl/⌘+G to put them on a tinted backdrop that grows and shrinks with its content, then type a title (Enter keeps it, Esc leaves it untitled). Click a member or the title to select the whole group and drag to move it; double-click to step inside and work on single items. Drop an item onto a backdrop to add it, drag it out to take it out. Groups nest, have six backdrop colors, and Ctrl/⌘+Shift+G dissolves them. Images pasted or dropped onto a backdrop join that group. A Layers drawer on the right edge shows the board as a tree; drag a row onto a group to move it in, onto an item to place it above that item, or onto the "Layers" header to take it out to the board. Exports draw backdrops and group titles. Boards with groups are saved as `.moth` schema 6; older MothRef versions cannot open them.
- Glass background blurs what is behind the window on Windows 11 (acrylic) and KDE Plasma (Wayland and X11), in addition to macOS. Other systems keep the translucent tint.

- Move board tabs between windows: drag a tab out of the tab strip to open it in its own window, or use the tab menu (right click or long press) to move it to a new or another window, or to gather all tabs into one window. On Windows, macOS and X11 a tab can also be dropped onto another window's tab strip. Each window has its own tabs, view mode, pin and video memory share.
- Tabs: a "+" button for a new board (Ctrl/⌘+N), middle-click closes a tab, and boards never saved to a file are shown in italics.
- Over shows a one-time hint on how to leave it; Settings › Window and overlay can show it again.
- Pin the board above a chosen window on GNOME Wayland (with the MothRef window extension, which Settings offers to update) and on macOS, where the board follows the chosen application.

## 0.1.0-alpha.16 — 2026-10-29

- Control the board with a pen tablet or pen display. Pen side buttons work while hovering: the lower button pans, the upper one opens the context menu (swap them in Settings › Keys and mouse). Ctrl/⌘ + middle button or lower pen button and drag up or down zooms. A pen or finger tap no longer nudges images by a few pixels, and touches that start while a pen is near the screen are ignored (palm rejection).
- Windows: pens are no longer treated as fingers; hover, pressure and the barrel button now reach MothRef.

- Fix the board disappearing behind the chosen app when that app opens a popup, dialog or floating panel while pinned above it (KDE Plasma, X11, Windows). The app's own windows now count as the app, its active popup stays visible above the board, and only another application's window or dialog lowers the board.
- Fix pinning above a chosen window on X11 having no effect under window managers that ignore restack requests from inactive clients; MothRef now uses the EWMH above state through the window manager.

## 0.1.0-alpha.15 — 2026-10-28

- Restore keyboard access to Collect window controls when Tab is pressed.

- Rework the window chrome. View shows only images: a floating window bar slides in at the top edge (drag grip, board switcher, View, pin, overlay, window buttons) and folds rarer controls into "⋯" on narrow windows; the permanent corner button is gone, and touch uses "Window controls" in the context menu. In Collect, window controls fade in over the top bar without a separate toggle button, maximized windows show a restore icon, and tabs are chips with their close button inside.

- Keep MothRef above other windows on KDE Plasma and GNOME Wayland: above all windows, the Over overlay and floating views now stay on top. GNOME needs the MothRef window extension, which Settings › Window and overlay can install (log out and back in once).
- Pin the board above a chosen window on KDE Plasma Wayland.
- GNOME: keeping a maximized board on top restores it first, since GNOME does not keep maximized windows above others. Settings offers to update an outdated window extension.
- macOS: windows kept above all also appear on every desktop and next to full-screen apps.
- Windows: pinning above a chosen window also works when that window is itself always on top.
- Disable "always on bottom" on Wayland, where compositors cannot provide it.

## 0.1.0-alpha.14 — 2026-10-28

- Default View (Tab) window controls to the right edge; add a persistent switch in Settings › Window and overlay to place them on the left.

- Put New board, Open, Save, Library and Settings directly in the MothRef menu. Move Navigation and view into a compass menu on the bottom toolbar. Keep View window controls together, remove the Move window button, and expose both pin modes in View.
- Use Ctrl/Command+O for Settings, migrate the previous default shortcut pair, and keep Open available from the application menu. Preserve custom shortcut assignments.
- Restore multiple-selection frames in View (Tab) without revealing the editing toolbar.
- Add X11 pinning above a selected application window using native foreground events on a worker, with Escape cancellation and cleanup when the target closes.

- Fix View image/window opacity replacing the canvas background with black or transparent pixels when adjusting appearance and panning.

## 0.1.0-alpha.13 — 2026-10-27

- Add View › Window actions for always on bottom, locking window position, floating selected images, sizing the window to selected/all items, and opacity steps (Ctrl/⌘+Alt+Up/Down). Floating views share board textures and are limited to 32 windows.
- Add custom background, canvas and selection colors in Settings › Appearance, with individual reset controls.
- Add opt-in system shortcuts in Settings › Window: Ctrl+Alt+Shift+T for Over, C for click-through, and Up/Down for opacity. X11 waits for native events; Windows/macOS use native registrations. Wayland retains the Over controller. Click-through can turn off when the board is activated.

- Keep the compact titlebar drag target beside its controls instead of wrapping it onto another row.
- Release application pointer capture when the compositor takes over moving or resizing a window, so consecutive gestures work on the first attempt on Wayland.

- Fix a freeze when Tab switches to View or the compact window bar reveals under the pointer.

- Reveal the window bar at the top of Over as well as View; drag its corner handle or free area to move the board, and resize frameless windows by their edges and corners in every mode.
- Keep Over appearance controls and the exit button reachable at the default controller size; scroll controls in short windows.

## 0.1.0-alpha.12 — 2026-10-27

- Fix packing occasionally leaving rotated images unmoved when rounding exhausts the layout search; retain strict fit checks and original image sizes.

## 0.1.0-alpha.11 — 2026-10-26

- Unblock Windows CI by decoding recovery paths with fixed-size byte chunks. Check canonical save destinations in recovery tests, including symlink aliases, so macOS temporary-directory aliases do not fail a valid restore.

## 0.1.0-alpha.10 — 2026-10-26

- Switch Collect / View with Tab and Over with Ctrl/Command+T; narrow windows use View. View keeps a sliding window bar, board switcher and context-menu editing. Share image, board and window opacity plus solid/translucent/glass backgrounds between the View popover and Over controller. Remember presentation for the 64 most recently adjusted saved boards; use a translucent glass fallback where native blur is unavailable.

- Open BeeRef and PureRef boards as editable, unsaved conversions; offer Save As .moth or Continue without saving, explain retained content and conversion limitations, and preserve the original source. Restrict working-board saves to .moth and keep unsaved conversions recoverable.
- Admit board files independently of individual image limits: BeeRef/PureRef boards use a 4 GiB file limit and bounded metadata/payload streaming; MothRef boards use an 8 GiB desktop admission limit with existing record and checksum protections.

- Adjust minimap opacity and distance from the canvas center in Settings › Canvas; keep the selected corner or edge as the direction.

- Configure minimap visibility, maximum size and placement in any of nine positions in Settings › Canvas; preserve adaptive board proportions and viewport limits.

- Accept images dragged from local ZIP archives in Gwenview on Wayland; read selected entries in background workers through the normal image import and journal path.

- Choose continuous keyboard camera flight or stepped panning in Settings › Canvas; configure flight speed and step distance in screen pixels. Flight follows rebound keys, keeps diagonal speed constant, and stops during text entry or dialogs.
- Escape clears the canvas selection after active drags, menus and tool windows have been dismissed; also offer Deselect in the command palette.

- Add rebindable WASD canvas panning, blocked while typing; use trackpad scrolling to pan, Control-scroll and native pinch to zoom. Keep existing visible zoom and fit controls.
- Move the minimap to the bottom left and adapt its proportions to the board, bounded to 30% of the viewport and a compact maximum size.

- Choose smooth, sharp-pixel or automatic image sampling in Settings › Canvas, with per-image overrides in the selection/context menus and item editor. Automatic switches to sharp pixels at 200% of original pixel size.
- Auto-size notes to their text, or wrap at a manually resized width while preserving text size. The item editor controls wrapping and font size; grouped scaling scales text with its frame. Export preserves fixed note fonts and wraps text.
- Save sampling and note layout in schema 5; continue reading schemas 1–4 and upgrade older boards through atomic compaction. Older MothRef builds cannot open newly saved schema-5 boards.

- Open a selected original in the system image viewer from the context menu, export window or command palette. Viewer copies are bounded and never replace board originals.

- Remove the separate Hand/Pan canvas mode, its toolbar button and H binding. Keep Select active with Space-drag, middle-drag and two-contact touch panning.

- Fix Ctrl/Command, Shift and Alt pointer gestures being rejected after physical modifier key presses; keep modifiers separate from held-key gestures such as Space-drag.

- Add Ctrl/Command-click and rectangle selection toggling, plus additive Shift rectangles. Preserve selected-group dragging and list both gestures in the configurable shortcut cheat sheet.

- Add proportional corner resizing for single images and multi-selection, with an anchored opposite corner, live previews through journal acknowledgment, Escape cancellation and one undo step.
- Arrange completed image additions, fit after the journal acknowledges the layout, and show method switching plus Undo for the whole import. Keep the maintainer-selected default of asking above five images.
- Keep editor and export windows open after actions; show picker results and export progress, success and errors in their tool windows. Clarify export destinations and formats, and cancel an armed picker when its window closes.
- Prevent a resize-time GPU scissor validation crash by using the acquired surface texture dimensions. Stop old recovery offers appearing when undo empties an active board.
- Add transform/crop/duplicate/delete icons and dropdown indicators, skip unavailable commands during palette keyboard navigation, simplify empty-board wording and route Choose files… to image insertion. Omit zero note/image counts from the save chip.

- Keep Settings navigation and controls in separate vertical columns. Remove the decorative dark grid so the canvas follows the selected paper or Screen theme.

- Use the light paper theme by default, preserving saved theme choices. Bundle OFL-licensed Bricolage Grotesque Bold for the wordmark and headings, with Noto Sans fallback for translated text.

- Keep the selection frame and selection bar at the dropped position while the journal records a move; prevent a brief jump back to the old position.

- Keep the camera position and zoom unchanged after moving, arranging, aligning or resizing items, including undo and redo.
- Fix dragged images drifting away from the cursor when zooming or wheel-panning in the middle of a drag (or while smooth zoom is still settling): the drag is now anchored to the board, so only the board zooms around the cursor and the images stay where you grabbed them. Rubber-band selection keeps its starting corner the same way.
- Recolor the dark theme with the «Pixel» palette from docs/DESIGN.md: green-grey Screen background, Bone text, Sage accent, Wing for destructive actions. In the light «Album» theme, primary buttons now use dark Graphite text instead of near-white text on sage, idle buttons have an outline, and selected icons use Moss so they stay visible on paper.
- Put save state and separate, correctly inflected image/note counts in the window bar. Translate stored status messages when drawing, keep the selection badge on one line, stack shortcut feedback above the toolbar, and keep the selection bar inside the window.
- Give menus reserved icon columns, vector submenu arrows and named Align/Order groups. Move File and View actions to window-bar menus, keep one Settings gear, add an explicit Images… picker, and align palette rows with readable shortcut symbols.
- Center Settings with independent navigation/content scrolling and a fixed search field; clarify adding-image labels and move packing heuristics to For developers. Improve light-theme text/selection contrast and secondary buttons, and show one Open file… entry in the library.
- List recovery entries by title and modification time with Restore/Discard controls. Record the original save destination beside each journal and preserve it on restore; archive restored journal bytes and refuse to discard live journals or files outside the recovery folder. Legacy journals without destination metadata (or with damaged metadata) restore as unnamed boards and require Save As.

- Keep notes at the editor’s visible text size when created at any zoom, and preserve the text scale of existing notes when editing.

- Default to Select on new and reopened boards, and allow double-click focus with either navigation tool. Frame boards, selections and newly added images clear of the window bar and floating toolbars.

## 0.1.0-alpha.9 — 2026-10-24

- Keep wrapped toolbar buttons inside narrow viewports by measuring native button widgets directly. Verify fallback arrow rendering by comparing rasterized glyphs rather than egui's fallback-face detection.

- Replace Board tools with a floating bottom toolbar, a selection bar and grouped
  context menus. Arrangement, geometry editing, export and pickers have their own
  small windows; all editing commands also use the shared command palette.
- Open Settings with Ctrl/Command+comma or its visible button. Preferences are
  grouped and searchable from the palette, apply immediately and retain existing
  settings-file keys. Language moves to General; adapter, memory and journal
  diagnostics move to For developers.
- Add token-based paper light and existing dark themes, keep the selected theme
  across GPU recovery, and draw four handles around a combined multi-selection.
  Show a compact save-state chip, list every supported image format on empty
  boards, add missing-arrow font fallback, and order zoom controls as minus,
  percentage, plus.

## 0.1.0-alpha.8 — 2026-10-24

- Update the Windows clipboard dependency to 5.4.3, replacing the yanked 5.4.1 release.

- Skip zero-sized overlay-controller frames, refresh its surface after uncovering or display-scale changes, and retry after surface recovery. Disable click-through controls when the platform reports no support.

- Restore visible arrangement gutters when old settings contain a zero gap: use the default 24 units and require a positive gap for Grid, rows and columns. Optimal remains gapless.

- Grid now packs a compact mosaic with the same gutter on both axes, preserving image sizes and rotations. Short images no longer acquire oversized vertical padding from uniform cells. Horizontal and vertical layouts retain their row/column controls.

- Optimal arrangement now packs the selected images into a compact square without gaps, independently of the viewport or zoom, preserving sizes and proportions. Other layouts keep their configurable gap. Add distinct arrangement icons to the inspector, context menu, import prompt and default-method choices.

- Fix window-control reveal deadlocking egui and keep the canvas usable on narrow screens, including boards with several long tab titles.

- Reveal window controls on pointer approach, keyboard navigation or an explicit touch button; add rebindable pin, window-move and fullscreen actions. Windows can pin above a clicked target window, with cancellation and a visible active mode.
- Hide Windows GPU-probe console windows, retain rotating diagnostic logs without a terminal, and package macOS releases as Finder-launchable app bundles. Native launch and transition qualification remains pending.
- Redraw and reconfigure after uncovering the window or changing display scale; keep maximize/restore separate from borderless fullscreen.

- Arrangement controls offer exact row/column sliders: horizontal fills rows left-to-right and vertical fills columns top-to-bottom. Grid uses a compact mosaic with gutters. Sizes stay unchanged and each arrangement is one undo step.
- Shortcut feedback shows the action and current binding for 3.5 seconds, then fades; hover or keyboard focus holds it, pointer leave dismisses it, and Hold/Dismiss buttons support keyboard and touch. Disable it in Settings.
- Page Up/Page Down jump to the previous/next image; both bindings can be customized.
- Open the searchable, categorized shortcut cheat sheet with `/` or Help; it includes current custom bindings and pointer gestures.

- Reimplement rotation snapping and optimal arrangement independently: finite packing
  spaces, atomic rejection of out-of-range layouts, and overflow-safe angle rounding.

- Fix offset canvas selection and dragging when the interface scale differs from 100%.

- Load boards several times faster in the full-resolution mode: each image is decoded
  once (preview and all tiles from the same decode), coarser levels are built from the
  previous level instead of from the full image, opaque images use a faster BC7
  preset, and reopening uploads larger batches without rescanning video memory.

- New default performance mode "Everything at full resolution": when a board opens,
  every image is loaded into video memory at full resolution behind a progress bar,
  and zooming or panning never loads anything afterwards. If the board does not fit,
  MothRef says so and the rest loads while you zoom. Later openings read prepared data
  from the cache folder instead of decoding again.
- Detect the graphics card's memory and set the video-memory limit from it (80% of
  dedicated VRAM, half of RAM for integrated graphics) instead of the old 32–512 MiB
  cap; the detected card and limit are shown on start and in Settings, where the
  limit can be overridden.

- Bake large images into tile packs in the background the first time they are shown:
  one decode writes every detail tile, so later zooms read ready GPU tiles instead of
  re-decoding the original. While a tile loads, draw the nearest coarser tile instead
  of the blurry 256-pixel preview.
- Add a "Prepare zoom tiles" setting (English/Russian): for images on screen
  (default), for the whole board in the background, or off. Settings show how many
  images are still waiting.
- Use less RAM in the default "In memory" mode: 12.5% of available RAM (at most 1 GiB)
  instead of 25% (at most 4 GiB), 2× instead of 4× preview headroom, and a disk copy
  that serves evicted previews without decoding. The disk cache budget grows to 8 GiB.

- Build image mip levels with integer pixel averaging instead of a full-frame
  floating-point resize, reducing zoom-detail latency and temporary RAM use.
  Keep the highest-detail pixels unchanged.

- Show RAM cache usage and its budget, disk cache usage, and a background disk-cache
  clear action in Settings (English/Russian).
- Reduce zoom decoding work by sharing source reads and codec passes across up to
  eight neighboring tiles. Use scaled JPEG IDCT below 1:1, smaller accumulation
  buffers, and keep 256-pixel fallback previews from caching 1024-pixel pyramids.
  PNG/GIF/BMP previews at 1:1 copy pixels without allocating per-pixel area sums.
  A bounded eight-result queue lets a complete tile batch become ready between frames.

- Update rustls-webpki to 0.103.16 to fix TLS certificate advisory RUSTSEC-2026-0382.

- Prioritize image requests by visible area and distance to the viewport center,
  replace superseded preview work, and request the target detail during smooth zoom.
- Inspect large images beyond 2048 px through a fixed-size tile atlas. Only visible
  regions produce pixels; cached tiles reuse the existing RAM/disk budgets. Pan and
  zoom-out release unneeded tile residency, with previews filling missing regions.
  Fit detail to whole-page VRAM capacity and replace individual LRU layers without
  downgrading every neighboring image in the page.

- Release oversized image textures after zooming out by copying resident lower
  mips on the GPU, without decoding again; keep headroom for small zoom reversals.
  OpenGL uses RGBA textures because its compressed-texture copies are unsupported.

## 0.1.0-alpha.7 — 2026-10-20

- Add a performance mode to the image-cache settings, as in PureRef: In memory
  (default), In memory with low zoom quality, Cache on disk and No cache. In the
  caching modes an image is decoded once per zoom range and later zoom steps reuse
  the cached detail levels instead of decoding the original again.
- Keep in-memory detail levels within 25% of available RAM (at most 4 GiB) and the
  disk cache within 2 GiB of the OS cache folder, evicting least recently used entries.
- Fix images that never appeared on Apple silicon and Windows on Arm adapters that
  report BC texture support: BC7 is now chosen only where it can be encoded.

- Keep image residency when closing or reselecting the active board, avoiding a
  preview reload before the save/discard confirmation.
- Keep wheel and trackpad scrolling out of the canvas while board tools are open.

- Replace percentage-based image-cache preferences with one persistent 32–512 MiB
  maximum (96 MiB by default), retaining automatic eviction under memory pressure.

- Add persistent smooth/immediate zoom and 1–100% zoom-step preferences,
  shared with toolbar buttons and shortcuts; preserve pointer anchors and fractional
  trackpad input across display scales.
- Tap Space to fit the selection or, with no selection, the whole board. Space-drag
  pans without fitting on release; typing does not arm either binding.
- Pack mixed-size images into free space using their displayed rotated bounds,
  preserving sizes and aspect ratios, supporting zero gap and one-step undo.

## 0.1.0-alpha.6 — 2026-10-20

- Launch the Windows app without opening a console window.
- Fix the Windows CI unused-import error that blocked release binary publication.

## 0.1.0-alpha.5 — 2026-10-20

- Add persistent image-cache settings: available-RAM allowance (1–50%), automatic
  adapter limits or a manual 32–512 MiB ceiling, with immediate application and
  reset to defaults. Include English and Russian explanations of preview eviction.

- Grow the GPU image cache by actual texture-page bytes instead of image count,
  limiting it to one eighth of available RAM plus reclaimable image pages and
  the existing adapter ceilings. Sample RAM in the background during activity
  and evict LRU pages when memory becomes scarce.

- Specialize area-preview accumulation by pixel format and reuse already-sized
  decoded images, preserving alpha-weighted pixels, mip quality and decode budgets.

- Show journaled image batches while boards are still loading, overlapping preview
  decoding with storage. Keep editing/saving blocked until completion and preserve
  partial loads as unsaved boards on errors. Read healthy `.moth` files through
  their footer chain while retaining checksum verification and corruption recovery.

- Read image originals directly from recovery-journal ranges when opening boards,
  importing BeeRef/PureRef files and adding images. Avoid duplicate `.source`
  files and their rereads while retaining journal-before-acknowledgment durability.

- Add configurable exact keyboard and mouse chords, searchable binding settings, conflict previews, reset to defaults and optional BeeRef/PureRef-style navigation presets. Use Space to focus on tap or pan on drag; show current bindings in tooltips and menus.
- Add the searchable command palette through Ctrl/Command+K or the Commands menu, with arrow-key navigation, Enter to run and Escape to close. Canvas actions stay isolated from text editors and modals.

- Rotate and flip selected items around their shared center; expose group rotation, flip and deletion in Tools, show the selection count, and prevent empty-selection deletion or duplication. Batch edits retain one undo step.

## 0.1.0-alpha.4 — 2026-10-19

- Run portable GPU tests on the available adapter instead of requiring a software adapter that Metal does not provide; retain an explicit software-rendering check on Linux.

## 0.1.0-alpha.3 — 2026-10-19

- Sharpen newly loaded previews and higher-detail zoom images gradually over 180 ms using existing mip levels, with bounded transitions and instant updates under reduced motion.

- Double-click a selected image to fit the entire selection's width and height in the canvas; preserve the group instead of focusing only the clicked image. Restore the original wheel and toolbar zoom behavior.

- Adapt the GPU image-cache limit to image count, release pages when it shrinks, and show allocated/current-limit memory in the status bar; cap discrete GPUs at 512 MiB and shared/software adapters at 96 MiB.

- Keep budgeted low-resolution GPU fallbacks while zoom detail is replaced or evicted, avoiding blank image frames during rapid zoom; ignore late lower-quality decodes.

- Discard stale drag-animation copies when another command moves, edits or removes the real item, preventing non-interactive images at old coordinates.

- Add a persistent setting to hide item selection/hover outlines and selection handles.

- Add persistent drag-animation and fallback-opacity preferences: without drag motion, images become translucent only while following the pointer.

- Make selection and hover outlines follow image sway, lift, opacity and geometry transitions using the same animation frame as the image renderer.

- Keep dragged images and selection outlines at their released position until storage acknowledgement, without replaying the move animation.

- Add canvas cursors and mouse/pen hover outlines, animated toolbar/tab feedback and a subtle library-card lift.

- Animate item entry, removal and acknowledged arrangement/undo geometry changes using bounded presentation copies.

- Smooth discrete wheel zoom around the pointer and fit/focus transitions; keep continuous input direct and add touch-pan inertia.

- Add grab-point drag sway, a gentle lift and animated cancellation; add a localized reduced-motion preference.

- Preview the entire selection during dragging, including Alt-drag copies, without changing board data.

- Add view-only motion primitives with exact endpoints and reduced-motion support.

- Build interface languages from translation catalogs, with automatic menu registration,
  English fallback and validation; document how to add a language.

- Keep the canvas tool rail compact instead of letting its separator stretch a
  panel across the board; preserve wrapping controls in short windows.

- Add Alt-drag duplication, selection dragging, arrow-key nudges, alignment,
  distribution, stacking, layer controls and repeat-to-reverse arrangement.
- Add per-tab canvas locks, canvas grayscale, image-focus toggling and persistent
  theme, interface scale, undo-depth, wheel and arrangement preferences.
- Export boards/selections as bounded raster PDFs and unchanged originals as ZIP;
  add RGB/HSV color-copy choices and original-pixel coordinate information.
- Fix grouped undo/redo ordering for dependent commands, including arranging an
  insertion burst as one undo step.

- Add saved/journaled and recovery status, editable toolbar zoom, live selection
  measurements, shortcut tooltips, and wrapping controls for small screens.

- Speed up bulk image imports and board opening by syncing originals with their
  command/checkpoint in the recovery journal, and reusing foreign-import working
  copies. Recovery still rebuilds originals from the journal before use.

- Add Board tools with Apply-based frame scaling, arbitrary rotation, crop-content
  pan/zoom/rotation, flips, opacity and grayscale; edits are journaled and undoable.
  Arrange selections with a custom gap and source-filename ordering, or scale them
  together. Schema 4 preserves appearance and filenames while reading schemas 1–3.
- Export scenes, selections and cropped regions to PNG/SVG, copy images and sampled
  HEX colors, and export one or all original images without re-encoding. Exports
  never overwrite files. Scene/clipboard exports and sampling use up to 2048-pixel
  source previews; scene output is capped at 4096 pixels on its longest side.


- Accept `.pur` boards up to 4 GiB with separate payload and metadata budgets;
  legacy boards now stream originals instead of buffering the whole file.
  Import SQLite columns by name, fixing skipped images in PureRef 2.1.2 boards
  whose column order differs from 2.1.3. The 175-image FemaleFighterPosesPack
  board passes import, `.moth` reload and grouped undo/redo checks.

- Open PureRef `.pur` boards through file open, command-line arguments and drops.
  Import supported embedded images and plain notes on the storage worker with
  journal recovery and one-step undo. A local purcore safety fork bounds memory
  and nesting; captured 1.10/2.1 boards are tested. Unsupported items are reported
  as skipped; links, rich notes, drawings and some crops remain unsupported.

- Import BeeRef text notes alongside images, and add text notes to the board
  format (schema 3): notes are imported, saved, reopened, created (context menu or
  double-click empty canvas) and edited in place (double-click a note). Schema 1
  and 2 boards still open.
- Carry BeeRef item rotation, horizontal flip and scale through the import:
  rotated/flipped images render correctly, and notes keep their rotation and
  scale (flip is preserved in the file).

- Open images and boards through the native file picker instead of typing a
  path: the Open button (canvas, empty board and library) and Ctrl/Cmd+O now
  browse the OS file manager and add the selected files to the board.

- Choose the image texture format at runtime: BC7 on desktop adapters that
  support it, uncompressed RGBA8 otherwise (including the software adapter).
  Previews are encoded to BC7 on the decode pool, quartering texture memory for
  the same residency. ASTC for mobile is deferred to the mobile milestone; the
  `.moth` format stays GPU-format independent.

## 0.1.0-alpha.2 — 2026-10-17

- Keep Undo, Redo and Save visually steady while edits are acknowledged by the journal.

- Fix crossed selection outlines and remove the filled drag preview: both now use a simple theme-colored frame without diagonals or tinting.

- Group multi-item edits into a single undo step: arranging, normalizing, rotating,
  mirroring, resetting or deleting a selection, the transform hotkeys, a `.bee`
  import, and a drop/paste burst of many images now all undo (and redo) with one
  Ctrl+Z. The previous 32-item selection cap is removed.
- After one drop or paste adds more than five images, ask how to arrange them
  (horizontal, vertical, grid or optimal) and place the result under the cursor.
  The chosen arrangement is a separate undo step; the threshold is a constant until
  a settings store lands. Pasted and dropped images now both land at the cursor.
- Add interface localization: English and Russian, with the OS language detected on
  first launch and a language picker in the title bar. The choice persists in a
  plain-text settings file next to the recent-file catalog.
- Add item content transforms to the scene and board format (schema 2). An item now
  stores frame rotation, content flip, pan, zoom and content rotation as a reversible
  `SetTransform` command, and rotated items are indexed by their rotated bounds.
  Schema 1 boards and journals still open, with the identity transform.
- Render and edit item transforms: content is fitted into the frame without distortion and
  clipped to it, so `content_scale`, `content_offset` and `content_rotation` crop, pan and
  spin the source inside a frame, and a flipped item mirrors its source. Selection outlines
  the rotated frame, clicks hit the rotated rectangle, the context menu and the
  `R`/`Shift+R`/`Shift+H`/`Shift+V`/`Shift+0` keys rotate, mirror and reset the selection,
  and the minimap and drag ghost follow the rotated footprint.
- Reject cyclic or excessively deep BeeRef table trees instead of overflowing the importer stack.
- Bound JPEG preview memory independently of worker scheduling, fixing allocation-test failures on macOS.
- Fix first-time saving of library pins and tags on Windows when the metadata file does not yet exist.
- Import BeeRef `.bee` boards by reading their embedded SQLite database directly:
  images keep their layout and stacking order, every original is journaled before
  the import is acknowledged, and notes or transforms MothRef cannot yet store
  are reported as skipped.
- Implement the reference workspace: board library with previews, folder filters, search, persistent pins and tags; four independent board tabs; empty-board import prompt and save-on-close dialog.
- Add the floating tool rail, selection handles, minimap, image dragging, arrangement and size normalization, plus a dot-grid canvas.
- Expand the selection menu: normalize height, width, size and area, and arrange
  horizontal, vertical, grid and optimal (packed to the window width), all as
  reversible commands.
- Read image and file clipboard contents on Wayland sessions by enabling arboard's
  `wayland-data-control` backend, fixing pasting a copied PNG returning
  "no supported image" on KDE Wayland and other compositors.
- Add transparent overlay mode with master opacity, click-through and a separate control window; show platform availability for always-on-top.
- Fix idle redraw loops, fitting boards opened from the library, and saving to relative filenames; prevent two tabs from writing the same destination.

- Accept native Wayland file drops and tablet-tool input with pen identity, pressure, hover and contact cancellation; keep touch pan/pinch in the gesture layer.

- Paste a direct HTTP(S) image URL or the first HTML image; download on the clipboard worker with bounded size/time and preserve original bytes for recovery.

- Import static GIF and uncompressed/bitfield BMP previews by rows; add bounded static WebP imports (8 MiB input and RGBA frame limits), including lossless/lossy, transparency and EXIF orientation.

- Clipboard staging hashes PNG bytes during encoding and reuses that identity for previews, avoiding redundant pixel hashing and rereading the staged file.

- Speed up durable clipboard staging with larger PNG write chunks and lossless RGB
  storage for fully opaque images; preserve RGBA when any pixel is transparent.

- Render visible images in ordered batches beyond the old 10,000-item ceiling,
  with a separate bounded import backlog and explicit queue feedback.
- Index fractional z-order to avoid scanning the board on every image insertion.
- Accept large JPEGs when reduced decoding fits the memory budget, honor JPEG
  EXIF orientation, convert CMYK colors and avoid enlarging small previews.
- Average PNG and clipboard preview areas (including Adam7 and transparency)
  instead of sampling individual source pixels.
- Paste native clipboard file lists through the image import path and explain
  empty/unsupported clipboard contents in the UI.

- Keep canvas drags owned by their starting pointer, cancel selection/pan when
  pinching or losing focus, and ignore gesture starts over the toolbar.
- Normalize touch pressure to a finite 0–1 range and ignore duplicate contacts.

## 0.1.0-alpha.1 — 2026-10-16

- Add version-one `.moth` boards, append-only saves, atomic background compaction,
  synced command journals, rotating backups, startup recovery and recent files.
- Add Save/Open path controls, save-on-close and undo/redo (256 session commands),
  with visible toolbar controls and Ctrl/Cmd+S, Ctrl/Cmd+Z and Ctrl/Cmd+Y.
- Add local crash reports and native termination handling. Tagged releases build
  Windows, macOS (Intel/Apple Silicon) and Linux binary archives from M1 / 0.1.

- Store clipboard originals as lossless PNGs in application data, grouped by board,
  with an 8 GiB disk budget per board. Explicit discard cleans that board's files;
  crashes retain them for future recovery tooling.

- Add the M0 native canvas preview: image file drops, clipboard paste, pan/zoom,
  rubber-band selection, fit controls, adapter status and a custom egui theme.
- Add GPU fallback, bounded texture residency, background LOD decoding and a
  headless benchmark/validation harness.
- Preview detail is capped at 2048 pixels. Native Wayland file drops and
  the 50 ms end-to-end paste target remain open.
