# 0037 Interactive opening

## Context

Closing an unedited board during loading entered a save dialog while storage
was still busy. Viewport modes also rewrote originals into the recovery journal
even where the filesystem could clone the board.

## Decision

Closing a clean saved board signals its storage worker to stop. The tab waits
for the terminal reply before discarding its journal. Editing, imports and
recovery retain their existing safeguards.

Amend [0024](0024-reflink-opening.md) to try a Linux copy-on-write clone for
interactive viewport opens. Keep validation and durability checks. Only
full-resolution mode may fall back to a whole-file copy.

## Consequences

A successful clone avoids rewriting originals. Validation can delay the first
preview. Cancellation is cooperative and waits for pending system calls.
