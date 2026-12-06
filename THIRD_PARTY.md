# Third-party assets

- `crates/moth-ui/fonts/Hack-Regular.ttf`: Copyright 2018 Source Foundry Authors;
  Bitstream Vera Sans Mono Copyright 2003 Bitstream Inc.; DejaVu contributions
  in the public domain. MIT and Bitstream Vera licenses, reproduced in
  `crates/moth-ui/fonts/LICENSE-Hack.txt`.
  Copied unchanged from egui `epaint_default_fonts` 0.36.2,
  commit `49682f8baa058bf49e011035cfbd6e825f88a5ef`,
  https://github.com/emilk/egui/tree/49682f8baa058bf49e011035cfbd6e825f88a5ef/crates/epaint_default_fonts/fonts.

- `crates/moth-ui/fonts/NotoSans-Regular.ttf`: Noto Sans, Copyright 2022 The Noto Project Authors;
  copied unchanged from the Arch Linux `noto-fonts` package (font version 2.015). SIL Open Font License 1.1,
  reproduced in `crates/moth-ui/fonts/LICENSE-Noto.txt`.

- `crates/moth-ui/fonts/NotoSans-Bold.ttf`, `NotoSans-Italic.ttf`,
  `NotoSans-BoldItalic.ttf`: static instances of Noto Sans (font version 2.015),
  Copyright 2022 The Noto Project Authors; copied unchanged from the
  `notofonts/notofonts.github.io` repository (`fonts/NotoSans/hinted/ttf/`). SIL
  Open Font License 1.1, reproduced in `crates/moth-ui/fonts/LICENSE-Noto.txt`.

- `crates/moth-ui/fonts/BricolageGrotesque-Bold.ttf`: Copyright 2022 The
  Bricolage Grotesque Project Authors (https://github.com/ateliertriay/bricolage).
  SIL Open Font License 1.1, reproduced in `crates/moth-ui/fonts/LICENSE-Bricolage.txt`.
  Static instance generated using FontTools 4.67.0 (`wght=700 wdth=100 opsz=48`)
  from Google Fonts `ofl/bricolagegrotesque/BricolageGrotesque[opsz,wdth,wght].ttf`,
  revision `e7db6ca603fd4862010383ff17ffd6cc4ffac1c0`.

Rust dependencies and their license expressions are recorded in `Cargo.lock`
and checked with `cargo deny check`.

## Format references

- `.bee` (BeeRef native format): the on-disk layout in `crates/moth-import` was
  learned from BeeRef's `beeref/fileio` (GPL-3.0-or-later, rbreu/beeref). No
  BeeRef source code is copied; the reader is an independent implementation of
  the documented SQLite layout.
- SQLite file format: `third_party/purcore/src/sqlite.rs` implements a read-only
  subset of the public SQLite 3 file format specification,
  https://www.sqlite.org/fileformat.html (public domain).

- `third_party/purcore`: local fork of LazyRef's `purcore`, copyright (c) 2026
  achrllrogia45, MIT; source commit
  `e59ff1fb63a7ad3b4c6d52b0ab2de540e957b654`,
  https://github.com/achrllrogia45/LazyRef. Original notice retained in
  `third_party/purcore/LICENSE`. MothRef's SQLite reader and integration changes
  are GPL-3.0-or-later. See the fork README for modifications and budgets.
- `corpus/pur/v1.10-redbar.pur` and `v2.1-redbar.pur`: captured synthetic
  red-rectangle boards copied unchanged from LazyRef's MIT-licensed test corpus
  at the same revision (`legacy/S1_redbar.pur` and `S1_redbar-new.pur`).
  Attribution and license are retained in `third_party/purcore/LICENSE`.

## Native JPEG tile decoding

- `mozjpeg` 0.10.13 and `mozjpeg-sys` 2.2.3 provide bounded scanline output for
  native JPEG detail tiles. Licenses: IJG (wrapper), IJG AND Zlib AND BSD-3-Clause
  (native library); upstream notices are shipped with the Cargo packages.
  This software is based in part on the work of the Independent JPEG Group.
  Sources: https://github.com/ImageOptim/mozjpeg-rust and
  https://github.com/kornelski/mozjpeg-sys. No upstream code is copied into this repo.

## Artwork

- `docs/assets/icon/mothref-icon-engraved.svg` (and its PNG exports): the moth
  engraving is "Moth 5" by Firkin, uploaded to Openclipart on 2017-01-06,
  https://openclipart.org/detail/270205/moth-5. Openclipart artwork is released
  into the public domain. Recoloured, filled and placed on a tile for MothRef.

## AVIF decoding

- `avif-decode` (BSD-3-Clause), `avif-parse` (MPL-2.0), `rav1d` (BSD-2-Clause),
  and `yuv` (BSD-3-Clause) provide statically linked AVIF/AV1 decoding.
  `third_party/rav1d` contains code from revision `782dab2135ea64a057c097088a13eb8ed3cc3320`,
  Copyright 2018–2019 VideoLAN and dav1d authors and Copyright 2023–2024 VideoLAN,
  dav1d authors and Internet Security Research Group. See
  [provenance](third_party/rav1d/MOTHREF.md). Binary packages include the upstream
  terms as `LICENSE-rav1d.txt`.

## PDF rendering

- Hayro provides PDF parsing and rendering under Apache-2.0 OR MIT.
  Source: https://github.com/LaurenzV/hayro.
- Its `embed-fonts` feature includes the original PDFium standard-font
  substitutes from `hayro-font`. Original code copyright 2014 Foxit Software
  Inc. The PDFium font license follows.

```text
Copyright 2014 PDFium Authors. All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

   * Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.
   * Redistributions in binary form must reproduce the above
copyright notice, this list of conditions and the following disclaimer
in the documentation and/or other materials provided with the
distribution.
   * Neither the name of Google Inc. nor the names of its
contributors may be used to endorse or promote products derived from
this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```
