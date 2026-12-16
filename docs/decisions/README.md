# Decision log

Every architectural or product decision gets a line here, newest first. Decisions with a full record link to it; the record (context, decision, consequences) lives next to this file as `NNNN-title.md`.

Moved from `ROADMAP.md` on 2026-10-26. Add new lines at the top of the table.

| Date | Decision |
| --- | --- |
| 2026-12-16 | Bring whole-board `.moth` thumbnails into M4 for Library, Windows Explorer first, KDE Dolphin and macOS Finder. Reuse the optional preview record. |
| 2026-12-16 | Move in-board search and templates from M5 and image comparison from M11 into M4 alongside the reference workflow improvements. Cross-board search stays in M5. |
| 2026-12-14 | [Interactive opening](0037-interactive-opening.md) allows Linux filesystem clones in viewport modes and cancels clean opens on close. |
| 2026-12-05 | [PDF document pool](0036-pdf-document-pool.md): keep at most two parsed documents resident per board, one page of render cache per worker and picker thumbnails in LRU order; the two-process budget of 0035 still applies. |
| 2026-12-05 | [PDF page references](0035-pdf-page-references.md) store one original in schema 16 and use bounded Hayro rendering in a child process. |
| 2026-12-04 | [Image composition guides](0034-image-composition-guides.md) share crop-relative geometry between the canvas and optional scene export. |
| 2026-12-04 | [Window repaints and retained canvas](0033-window-repaints-and-retained-canvas.md) keep local repaint requests in their window and reuse unchanged image-layer pixels. |
| 2026-11-27 | [Desktop updates](0032-desktop-updates.md) use GitHub Releases, a verified per-package handoff and the existing board recovery journals. |
| 2026-11-22 | [Board annotations](0031-board-annotations.md) use vector strokes and opt-in note formatting in schema 11 |
| 2026-11-22 | [AVIF decoder](0030-rav1d-avif-decoder.md) uses `avif-decode` 3 and a local manifest patch for `rav1d` |
| 2026-11-22 | [Automatic source groups](0029-automatic-source-groups.md): derive folders from existing image sources and persist automatic group identity in schema 10 |
| 2026-11-18 | [Color gamut cards](0028-color-gamut-cards.md): a pixel-free gamut item (coverage grid, main colors, view, order, weak image link) in schema 9; measured on the storage worker from a 128 px preview; windows, cells and shares views |
| 2026-11-18 | [Image sources](0027-image-sources.md): schema 9 keeps each image's file, ZIP entry or URL as opaque metadata for Open source and Arrange by file path; the storage worker checks and reveals it |
| 2026-11-17 | [Agent CLI](0026-agent-cli.md): move automation into M2; native clap subcommands and JSON-lines in the same GUI binary, shared writer locks and checked action coverage |
| 2026-11-10 | [Group colors and titles](0025-group-colors-and-titles.md): schema 8 stores exact RGB alongside theme presets; automatic colors, RGB picker and swatch previews; nested title chips avoid overlap; pack and fit respects selection |
| 2026-11-10 | [Reflink opening](0024-reflink-opening.md): full-resolution mode may create a validated independent private journal snapshot on Linux reflink filesystems, preserving original offsets and journal headroom; other modes and unsupported, old or damaged files keep ordinary copying |
| 2026-11-10 | [Image intake](0023-image-intake-bursts.md): private burst state and Workspace completion, undo-group and arrangement operations live together; the modal shares readiness and rejected layouts preserve their prompt for retry |
| 2026-11-10 | [Library albums (design agreed)](../plans/library-albums.md): album cards show preview stacks, names and board counts; each board has at most one album and moving it makes no copy, revisiting decision 0022; include board-on-board album creation on Library home; Select mode moves boards to the system trash with a count confirmation; deleting an album preserves its boards; legacy multiple memberships keep the first valid album after preserving the original library index for recovery |
| 2026-11-08 | Maintainer requests optional backup copies: off by default, independent of autosave; global General setting with per-board library overrides. Missing library cards offer the latest existing copy as an unsaved board; opening never overwrites the original or backup. Existing copies are retained when creation is disabled |
| 2026-11-08 | [Library folders](0022-library-folders.md): `library.json` remembers every board path with pins, tags and app folders; folders group paths and never move files; stacks from folders on disk are gone |
| 2026-10-30 | Drawing sessions play their cues without an audio library: WAV bytes synthesized in memory, played by `pw-play`/`paplay`/`aplay` on Linux, `PlaySoundW` on Windows and `NSSound` on macOS; no ALSA build dependency. The mini session window is the main window resized and pinned, not a second window |
| 2026-10-30 | [Groups](0021-groups.md): a group is an item with a derived frame; members point to it by parent id; `.moth` schema 6 |
| 2026-10-29 | [Several main windows](0020-several-main-windows.md): per-window panes swapped into `App`, shared device with per-window registries, tab moves queued after the frame |
| 2026-10-29 | Over grab handle dropped: the Over controller stays the way out of click-through |
| 2026-10-29 | Watch folder import dropped. The browser extension and web clipper leave M3 for M14 as a separate project after 1.0, built on the `moth-bridge` local drop API |
| 2026-10-28 | [Window stacking on Wayland](0019-wayland-window-stacking.md): KWin scripts and a bundled GNOME Shell extension keep MothRef above other windows on Plasma and GNOME; D-Bus through the `dbus` crate and system libdbus |
| 2026-10-26 | Timed drawing sessions (gesture mode) stay in M4 and ship with 0.7 beta as a key feature, not later in 1.1 |
| 2026-10-26 | Embedding vs linking image files and relinking missing files move from M2 to M5, next to Library health: it is a format change and does not block 0.3 |
| 2026-10-26 | Roadmap restructured: `ROADMAP.md` lists open work by release, finished work collapses per milestone; the feature matrix and parity/Milanote checklists move to [`docs/FEATURES.md`](../FEATURES.md); this decision log moves here. Three M3 follow-ups (editable imports, zoom memory measurements, `.moth` size examples) move to [`docs/DEFERRED.md`](../DEFERRED.md) without a timeline |
| 2026-10-24 | [UI surfaces from the action registry](0018-ui-surfaces-from-action-registry.md): buttons run registered actions, surfaces are action lists, settings are a schema-driven model, visual values come from light/dark theme tokens; Board tools window removed in M2.6 |
| 2026-10-22 | [Full-resolution mode](0017-full-resolution-mode.md): default mode preloads every image at full resolution into video memory behind a progress bar and never loads while zooming; video-memory limit detected from the adapter and shown to the user; AGENTS.md exception |
| 2026-10-21 | [Baked tile packs](0016-baked-tile-packs.md): one background decode per large image writes every detail tile; parent tiles stand in while loading; "Prepare zoom tiles" setting (on screen / whole board / off); RAM cache 12.5% ≤ 1 GiB written through to an 8 GiB disk cache |
| 2026-10-21 | [Viewport tiles and scheduling](0015-viewport-tiles-and-scheduling.md): bounded replaceable viewport queue; fixed-size visible detail tiles; native JPEG scanlines and Android NDK toolchain |
| 2026-10-21 | Post-1.0 release targets: 1.5 = composition overlays and ruler (M10), Obsidian interop (M12), capture integrations (M14); 2.0 = perspective and value tools (M10), Excalidraw / draw.io / UML-XML interop, Blender plugin, video-frame capture (M16); PDF import with a page picker (M15), release to be confirmed |
| 2026-10-20 | [Performance modes and LOD cache](0014-performance-modes-lod-cache.md): PureRef-style In memory (default) / low zoom quality / Cache on disk / No cache; decode once per zoom range from a budgeted RAM or disk cache; BC7 only where it can be encoded |
| 2026-10-19 | [RAM-aware texture budget](0013-ram-aware-texture-budget.md): replace per-image growth with actual texture bytes and available RAM; configurable RAM allowance/cache limits, adapter defaults and LRU eviction |
| 2026-10-19 | [Progressive durable loading](0012-progressive-board-loading.md): journaled loading batches overlap previews with storage; bounded footer-chain indexing accelerates healthy `.moth` reads while retaining scanner recovery |
| 2026-10-19 | [Journal original ranges](0011-journal-original-ranges.md): read originals through bounded read-only storage handles into the session journal; remove duplicate `.source` files without changing durable completion boundaries |
| 2026-10-19 | [Adaptive GPU cache budget](0009-adaptive-gpu-budget.md): maintainer requests count-based growth/shrink; 32–512 MiB discrete, 32–96 MiB shared/software, immediate eviction on shrink and zero allocation for an empty board |
| 2026-10-19 | [Parallel app responsibility split](0010-app-responsibility-split.md): retain upstream history and historical design notes while integrating the later tested intent/Workspace/Shell refactor and motion implementation |
| 2026-10-18 | [Runtime texture format](0006-runtime-texture-format.md): BC7 on desktop (target-gated `intel_tex_2`), RGBA8 fallback, ASTC deferred to M8; `.moth` stays GPU-format independent |
| 2026-10-18 | [M2 editing and export](0008-m2-editing-export.md): schema 4 appearance/source names, journaled inspector, bounded PNG/SVG export and unchanged original export |
| 2026-10-18 | [Local purcore import fork](0007-local-purcore-import.md): maintainer authorizes vendoring and local fixes; bounded path-free import, 1.10/2.1 baseline corpus; coverage limited to verified files, with additional qualification driven by available samples |
| 2026-10-17 | [Reference workspace](0004-reference-workspace.md): requested early UI slice uses four isolated sessions, a bounded catalog and a separate overlay controller; full M3/M5 remain open. |
| 2026-10-17 | [M2 content transforms and schema 2](0005-m2-content-transform.md): five-field per-item transform (rotation, flip, content offset/scale/rotation), frame-only indexed footprint, schema 2 records that keep reading schema 1 |
| 2026-10-17 | Post-1.0 milestone M13 (CLI and automation): headless subcommands built into the `mothref` binary with `clap`, `--json` output; reuses the single storage-worker write path; images may be fetched from URLs on explicit invocation |
| 2026-10-16 | Name: MothRef, file extension `.moth`, license GPL-3.0-or-later |
| 2026-10-16 | Stack: Rust, `wgpu`, `winit`, egui with a fully custom theme and animations |
| 2026-10-16 | Multiple boards: tabs in one window, tabs can be torn off into windows |
| 2026-10-16 | Stacks are folders on disk; smart collections are saved tag filters |
| 2026-10-16 | LOD tiles: per-board switch between "fast open" (in file) and "compact file" (external cache); compact by default |
| 2026-10-16 | No-GPU support: wgpu software adapter in M0; dedicated CPU renderer only if benchmarks demand it |
| 2026-10-16 | PureRef compatibility through `purcore` from LazyRef (MIT), pinned; fixes go upstream; clean-room only |
| 2026-10-16 | Collaboration via CRDT; the sync server is recorded but has no timeline, its license is decided later |
| 2026-10-16 | Distribute through every channel listed above |
| 2026-10-16 | Milanote: take the offline board features (cards, lines, columns, nested boards, labels, unsorted tray, presentation mode, web clipper); skip cloud-only ones (stock photos, maps, accounts, password boards) |
| 2026-10-16 | Android is a future target (no milestone yet). Portability rules are built in from M0: storage trait, input abstraction, surface-loss handling (M0); runtime texture format (M1); responsive layout (M2) |
| 2026-10-16 | [M0 preview budgets and durable clipboard staging](0001-m0-canvas-budgets.md): 96 MiB GPU cache, bounded decode work, checksummed RGBA scratch records; keep the 50 ms paste criterion open rather than bypass durability |
| 2026-10-16 | [M1 version-one records and recovery](0002-m1-durable-records.md): footer commits, journal-before-acknowledgment, atomic snapshots and compaction, bounded session history |
| 2026-10-16 | Maintainer accepts the measured 11–12 ms frame time (12 ms benchmark ceiling); revise the immediate 4K paste target to 250 ms. Historical measurements retain their original targets. The paste harness excludes OS clipboard transfer; native end-to-end qualification remains separate. |
| 2026-10-16 | Maintainer tightens the immediate 4K paste target to 150 ms; qualification remains open. |
| 2026-10-16 | Maintainer accepts approximately 200 ms durable 4K paste and closes TD-03; the 150 ms goal is withdrawn. Timing outliers and native qualification remain documented. |
| 2026-10-16 | [Bounded WebP previews](0003-bounded-webp-previews.md): maintainer permits full-frame static WebP with 8 MiB encoded/frame admission limits; internal codec allocations are separately qualified. GIF/BMP use row-based previews. |
| 2026-10-16 | Post-1.0 milestones M10 (artist tools), M11 (review and presentation), M12 (note-app interop through Markdown, JSON Canvas and URIs, not a single app's API); independent of M8/M9 |
