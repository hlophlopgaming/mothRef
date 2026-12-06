# 0034 — Image composition guides

## Context

Artists need to trace composition or judge a crop without baking lines into their
reference image. Guides need to move with the image and preserve its stacking
order. Export should include them when requested.

## Decision

Store the selected presets, visibility and shared line style in the image transform. The scene
computes bounded, crop-normalized segments from those parameters. The canvas
batches each image's guide quads after its texture, before the next image. Scene
export uses the same segments and draws them as SVG paths, which the PNG and PDF
exporters rasterize through the existing pipeline.

The image selection bar and context menu expose toggle, cycle and configuration
actions. Each thumbnail immediately toggles its preset and the chooser stays open. Shortcuts are rebindable in Settings › Shortcuts. The export dialog
includes a checkbox for guides. CLI edits and exports use the same scene state.

## Consequences

Guides persist through schema 15, journal recovery, duplicate and undo. Hiding
a guide keeps its selected presets and style. Older boards open with hidden guides. Grid
counts and spiral tessellation are bounded for predictable rendering cost.
