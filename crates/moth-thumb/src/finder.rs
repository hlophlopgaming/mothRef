// SPDX-License-Identifier: GPL-3.0-or-later
use std::{
    ffi::{CStr, OsStr, c_char},
    fs::File,
    io::Cursor,
    os::unix::ffi::OsStrExt,
    slice,
};

#[unsafe(no_mangle)]
unsafe extern "C" fn moth_thumbnail(path: *const c_char, buffer: *mut u8, len: usize) -> usize {
    if path.is_null() || buffer.is_null() {
        return 0;
    }
    // SAFETY: the extension keeps the terminated file path and exclusive output buffer alive.
    let (path, bytes) = unsafe { (CStr::from_ptr(path), slice::from_raw_parts_mut(buffer, len)) };
    let Ok(mut file) = File::open(OsStr::from_bytes(path.to_bytes())) else {
        return 0;
    };
    let Some(image) = super::thumbnail(&mut file, 256) else {
        return 0;
    };
    let mut output = Cursor::new(bytes);
    if image
        .write_to(&mut output, image::ImageFormat::Png)
        .is_err()
    {
        return 0;
    }
    output.position() as usize
}
