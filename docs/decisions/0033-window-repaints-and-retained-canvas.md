# 0033. Window repaints and retained canvas

## Context

An egui repaint woke every board window and its floating image windows. Even when
an interaction only changed a checklist marker, the active board rebuilt and drew
the image layer. Dragging a single image also redrew its neighbors across the viewport.

## Decision

Route input and egui repaint events to their owning window. A repaint request carries
an absolute deadline and the egui pass that requested it, so a newer pass can consume
an obsolete request. Worker completion still reaches the workspaces that drain it.

In full-resolution mode, retain the native image, backdrop and grid layer when the
camera is fixed. Keep it within the existing flattened-frame cap and spare video
memory. A local change repaints the union of its old and new footprints in stacking
order. The regular draw path handles broader changes, moving cameras and on-demand
texture residency. Texture changes invalidate the retained pixels.

## Consequences

The window still presents a complete frame. egui provides fresh controls and overlays
for it, while the image renderer can reuse pixels outside a local change. The retained
layer belongs to its window's GPU registry and is rebuilt on demand after recovery.
