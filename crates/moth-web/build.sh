#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail

cd "$(dirname "$0")/../.."
cargo build --locked --release -p moth-web --target wasm32-unknown-unknown
target_dir=${CARGO_TARGET_DIR:-target}
dist=dist/moth-web
mkdir -p "$dist/pkg"
wasm-bindgen --target web --out-dir "$dist/pkg" \
    "$target_dir/wasm32-unknown-unknown/release/moth_web.wasm"
cp crates/moth-web/web/* "$dist/"
cp corpus/moth/v17.moth "$dist/example.moth"
