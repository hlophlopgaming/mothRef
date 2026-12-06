# PDF page references

## Context

Artists need to place selected pages from artwork books and model sheets on the
canvas. Persisting a bitmap for each page makes documents grow and loses detail
when zooming. A PDF interpreter can allocate while inflating streams before the
output dimensions are known.

## Decision

Use Hayro in the native executable's private child process. The process has an
OS memory limit, and its parent supervises bounded requests, deadlines and
cancellation on background threads. At most two PDF processes run per app
process. The page picker keeps a single parsed document open and requests only
visible thumbnails.

Schema 16 stores the original PDF once by hash. Each page item stores that hash
and a page index. A separate cache key per page prevents different pages in one
file from overwriting each other's textures. Pages use the existing preview,
tile, arrange and export paths. PDF tiles use a virtual full-resolution size
bounded by the image tile system's maximum dimension.

The storage worker writes a PDF page batch with a single commit footer.
Validating the original and the insert batch precedes acknowledgement. The
existing grouped undo history handles the resulting inserts.

## Consequences

The native CLI and canvas share the page selection parser and original-backed
page insertion. Rasterized pixels can be rebuilt after opening a board without
access to the source file. Each renderer restart can reopen the original
through board storage.

The picker is the first UI surface. The insert action and file drop open it,
and a batch of files uses the same dialog for each source. There are no new
settings. Opening password-protected PDFs with a password, a document card with
page navigation, and extraction of embedded raster images are outside this
implementation.
