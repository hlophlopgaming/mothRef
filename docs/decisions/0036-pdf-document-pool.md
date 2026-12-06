# PDF document pool

## Context

Decision 0035 renders PDF pages in a memory-limited child process. The decode
path opened a fresh process, streamed the whole original into it and reparsed
it for every preview and every detail tile, so a screen of tiles paid the full
open cost 16 or more times. The worker also created a fresh Hayro `RenderCache`
per request, re-interpreting the page's fonts and embedded images for each
tile, and the page picker dropped every scrolled-away thumbnail, re-rendering
pages while scrolling back and forth.

## Decision

The canvas decode path keeps parsed documents alive in a per-board pool of at
most two entries, keyed by storage handle. Entries hold the existing process
permit for their whole lifetime, so the two-process budget from decision 0035
still applies app-wide, including the page picker. Opening a third document
first reclaims the least recently used idle entry, and a failed or cancelled
request drops its entry so the next request reopens a clean document. A
request-scoped cancellation flag, shared with the watcher thread, keeps a
cancelled or stuck render killable while a pooled document is idle or busy.

The worker keeps one page's render cache (fonts, embedded images) across the
consecutive tile requests of that page and replaces it on every page change,
bounding worker memory by one page. A page render that panics is retried once
with a fresh cache and then rejected, so one broken page neither kills the
worker nor poisons later requests. The picker keeps up to 96 thumbnails in
insertion order and evicts the least recently seen ones instead of only the
visible ones, so scrolling back shows already rendered thumbnails.

## Consequences

Zooming and panning over a PDF page cost rasterization only after the first
request opened the document. The price is up to two parsed documents resident
(about 100 MiB each for large files) plus one page of render cache per worker.
A cancelled request can kill the shared process while a wanted request waits
for the same document; that request reopens the document and retries once, so
transient cancellations never fail a wanted load. No `.moth` change: pages
remain rebuildable from the stored original, and the LOD disk cache still
serves previously rendered zoom levels without opening the PDF at all. Export
and other one-shot paths keep opening a document per use.
