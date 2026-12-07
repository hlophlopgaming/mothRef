# MothRef Web preview

Open a local `.moth` board in a browser. The preview uses the same Rust reader as
the desktop app, compiled to WebAssembly and run in a Web Worker. The board and
its embedded originals stay in the browser.

The viewer supports images the browser can decode, basic note layout, groups,
annotations, and color swatches. PDF pages show placeholders. This preview is
read-only and uses bounded image thumbnails. It accepts files up to 128 MiB
and boards with up to 5,000 items.

## Build and serve

From the repository root, install the WebAssembly target and a
`wasm-bindgen-cli` matching the `wasm-bindgen` version in `Cargo.lock`.
Then build and serve the generated static files.

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked wasm-bindgen-cli --version 0.2.130
bash crates/moth-web/build.sh
python3 -m http.server 3000 --bind 0.0.0.0 --directory dist/moth-web
```

Open the served page and choose **Example board**, or open a local board.
Drag the canvas to pan. Use the wheel or zoom controls to zoom, and
**Fit board** to reset the view. With the canvas focused, arrow keys pan,
plus and minus zoom, and zero fits the board.
