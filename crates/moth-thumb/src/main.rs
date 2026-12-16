// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! Freedesktop thumbnailer: local input, output PNG and requested size.
fn main() -> std::io::Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [input, output, size] = args.as_slice() else {
        return Err(std::io::Error::other("usage: moth-thumb INPUT OUTPUT SIZE"));
    };
    let size = size
        .to_str()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| std::io::Error::other("invalid size"))?;
    let mut file = std::fs::File::open(input)?;
    let image = moth_thumb::thumbnail(&mut file, size)
        .ok_or_else(|| std::io::Error::other("no whole-board preview"))?;
    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(output)?;
    if out.metadata()?.len() != 0 {
        return Err(std::io::Error::other("output is not empty"));
    }
    image
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(std::io::Error::other)
}
