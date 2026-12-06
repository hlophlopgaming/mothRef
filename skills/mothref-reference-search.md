---
name: mothref-reference-search
description: Search for broad, varied visual references and collect them into MothRef boards through browser or web-search tools, with query expansion, source fallback, deduplication, timeout recovery, and clear reporting when access is limited.
---

# Search references for MothRef

Use this skill when the user asks MothRef to find, gather, collect, or build a reference board from a visual topic. The goal is a varied set of usable images, not a short list from one website.

## Start with the target

1. Read the requested topic, quantity, time period, geography, style, and subject details.
2. If no quantity is given, target 100 distinct images for a broad topic and 50 for a narrow topic.
3. Treat the target as an operational requirement. Do not silently replace it with a smaller curated set such as 10, 12, or 15 images.
4. Collect the first 10 candidates before spending substantial time on taxonomy, historical interpretation, board styling, or detailed captions. Classification can be refined after the candidate queue is growing.
5. If the target is ambiguous, ask one concise question only when the ambiguity changes the search materially. Otherwise search broadly and state the assumption.
6. Tell the user briefly that access can vary by source. Continue searching after blocked pages, CAPTCHA, rate limits, empty results, or timeouts.

Do not claim that an image is freely licensed unless the source states that clearly. Unless the user requests a license filter, include relevant copyrighted images and mark their license as unknown or restricted when it is not stated. Preserve source-page URLs for attribution and later review.

## Expand a broad query

Build a query set before collecting. Use at least three query families for a broad topic:

- Core terms in the user's language.
- English terms used by museums, archives, and specialist catalogs.
- Historical, regional, material, object-type, or visual-detail terms.

For example, for German swords search combinations such as `German sword`, `deutsches Schwert`, `German longsword`, `Langschwert`, `Zweihänder`, `German sword hilt`, `medieval German sword`, `German sword museum`, and relevant period terms. Add queries for full objects, details, makers, archaeological finds, illustrations, and archival photographs.

Aim for at least three independent source domains. Prefer museum collections, libraries, archives, university collections, Wikimedia Commons, specialist catalogs, and reputable image indexes. Do not let Wikipedia become the only source when the topic has museum or archive material.

For a target of 100 images, prepare at least 200 candidate records before deduplication when access allows. Use source quotas so one domain cannot consume the whole result set. A practical starting point is 10–25 successful imports per source or source family, with no more than 40% of the final board from one domain. For a target of 50, prepare at least 100 candidates.

Run independent searches in parallel when the available tools support it. Use separate search passes for museums, archives, general image search, specialist catalogs, historical terms, and visual-detail terms. Do not wait for one slow source before starting the other passes.

## Choose the available access route

Use the first available route that can return actual image candidates:

1. Built-in image search or web search with image results.
2. An installed browser skill or browser CLI for public collection pages and image galleries.
3. User-provided URLs and local files.

Do not require an API key. Do not repeatedly reload a source that presents CAPTCHA, a bot challenge, or a persistent timeout. One later retry is enough. Move to another domain and query family immediately. Respect `Retry-After` for HTTP 429 responses.

When a page is accessible but its HTML is heavy, prefer its search endpoint, collection filters, pagination, thumbnail grid, or individual object pages. Do not wait for a complete site crawl before importing candidates.

## Collect and validate candidates

For each candidate, retain:

- Direct image URL when available.
- Source-page URL.
- Title, creator, date, place, or object identifier when available.
- License or rights statement when available.
- The query and source domain that produced it.

Keep a live candidate queue with statuses `candidate`, `imported`, `duplicate`, `irrelevant`, `blocked`, `timeout`, and `download_failed`. A failed candidate must be replaced from the queue. Do not end the task merely because the first result page is exhausted.

Reject candidates that are broken, unrelated, tiny thumbnails, tracking URLs without an image, or exact duplicates. Treat the same object from different views as distinct when the view adds useful information. Prefer a mixture of full views, details, reverse sides, construction, material, context, and historical depictions.

Use a lightweight deduplication pass before importing. Compare canonicalized URLs, source-page and object identifiers, image dimensions, and perceptual similarity when the tool supports it. Keep a candidate queue so a failed download does not stop the collection.

## Import into MothRef

Use the existing MothRef commands from the MothRef board skill. For direct remote images, import one candidate at a time with:

```sh
mothref add BOARD.moth --url IMAGE_URL
```

Check the command result and continue after an individual failure. Do not mark a candidate as collected until the import succeeds. After the target is reached, arrange the board:

```sh
mothref arrange BOARD.moth --mode grid --gap 24
```

If a source-page URL cannot be stored in the image item's source field, add a note or metadata sidecar with the source-page URL and rights information. Keep notes concise so the board remains usable.

## Completion and reporting

Stop when the requested target is reached, or when two successive rounds using fresh queries and different domains produce no new successful imports. Report:

- Number requested and number imported.
- Source domains represented.
- Number skipped as duplicates or irrelevant.
- Number that failed because of timeout, CAPTCHA, rate limit, or inaccessible image.
- Any license or attribution uncertainty.

If fewer images were imported than requested, continue until the stopping rule is met before reporting a shortfall. Provide the remaining source-page links only when they are useful for manual recovery.

Save progress after each successful group of imports, preferably every 10 images. If a browser or source operation fails, preserve the board already built and continue with the next source. Do not spend most of the run on a single historical claim or one inaccessible collection.

## MothRef operational rules

Read the MothRef board's existing items before choosing a placement or claiming a duplicate. Preserve existing positions and groups. Use `info` and `arrange` through the MothRef skill. Do not overwrite an existing board unless the user explicitly asks for a replacement. When a batch operation would make one failure abort the rest, use sequential imports and save successful progress.

When importing several folders or source groups, avoid relying on one `--group-origin` call for a mixed multi-folder import unless `info` confirms every member's parent. Prefer separate imports or explicit grouping by the IDs returned from `info`, then verify group membership before arranging. A layout failure must not trigger a new search pass or discard already imported references.
