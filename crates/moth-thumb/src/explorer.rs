// SPDX-License-Identifier: GPL-3.0-or-later
//! Apartment-threaded Explorer provider. The isolated host supplies a read-only stream.
use std::{
    cell::OnceCell,
    ffi::c_void,
    io::{self, Read, Seek, SeekFrom},
    ptr,
    sync::atomic::{AtomicUsize, Ordering},
};
use windows::Win32::{
    Foundation::{
        CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, E_UNEXPECTED, S_FALSE,
        S_OK,
    },
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, HBITMAP,
    },
    System::Com::{
        IClassFactory, IClassFactory_Impl, IStream, STREAM_SEEK_CUR, STREAM_SEEK_END,
        STREAM_SEEK_SET,
    },
    UI::Shell::{
        IThumbnailProvider, IThumbnailProvider_Impl,
        PropertiesSystem::{IInitializeWithStream, IInitializeWithStream_Impl},
        WTS_ALPHATYPE, WTSAT_ARGB,
    },
};
use windows_core::{BOOL, GUID, HRESULT, IUnknown, Interface, Ref, Result, implement};

const CLSID: GUID = GUID::from_u128(0x61ad8998_7675_4133_b24d_ea0ca2b06747);
static LIVE: AtomicUsize = AtomicUsize::new(0);
struct Lifetime;
impl Lifetime {
    fn new() -> Self {
        LIVE.fetch_add(1, Ordering::SeqCst);
        Self
    }
}
impl Drop for Lifetime {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

struct Stream<'a>(&'a IStream);
impl Read for Stream<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut read = 0;
        let len = buf.len().min(u32::MAX as usize) as u32;
        // SAFETY: the live apartment stream receives only the writable slice and its length.
        unsafe { self.0.Read(buf.as_mut_ptr().cast(), len, Some(&mut read)) }
            .ok()
            .map_err(io::Error::other)?;
        if read > len {
            return Err(io::Error::other("invalid stream length"));
        }
        Ok(read as usize)
    }
}
impl Seek for Stream<'_> {
    fn seek(&mut self, offset: SeekFrom) -> io::Result<u64> {
        let (delta, origin) = match offset {
            SeekFrom::Start(n) => (i64::try_from(n).map_err(io::Error::other)?, STREAM_SEEK_SET),
            SeekFrom::Current(n) => (n, STREAM_SEEK_CUR),
            SeekFrom::End(n) => (n, STREAM_SEEK_END),
        };
        let mut position = 0;
        // SAFETY: the stream stays on this thread and position is a live output slot.
        unsafe { self.0.Seek(delta, origin, Some(&mut position)) }.map_err(io::Error::other)?;
        Ok(position)
    }
}

#[implement(IThumbnailProvider, IInitializeWithStream)]
struct Provider {
    stream: OnceCell<IStream>,
    _live: Lifetime,
}
impl IInitializeWithStream_Impl for Provider_Impl {
    fn Initialize(&self, stream: Ref<'_, IStream>, _: u32) -> Result<()> {
        self.stream
            .set(stream.ok()?.clone())
            .map_err(|_| E_UNEXPECTED.into())
    }
}
impl IThumbnailProvider_Impl for Provider_Impl {
    fn GetThumbnail(&self, side: u32, out: *mut HBITMAP, alpha: *mut WTS_ALPHATYPE) -> Result<()> {
        if out.is_null() || alpha.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: COM supplies writable outputs, checked above.
        unsafe {
            out.write(HBITMAP::default());
            alpha.write(WTS_ALPHATYPE::default());
        }
        let stream = self.stream.get().ok_or(E_UNEXPECTED)?;
        let mut image = super::thumbnail(&mut Stream(stream), side).ok_or(E_FAIL)?;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: image.width() as i32,
                biHeight: -(image.height() as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        for pixel in image.pixels_mut() {
            pixel.0.swap(0, 2);
            let alpha = u16::from(pixel[3]);
            for channel in &mut pixel.0[..3] {
                *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
            }
        }
        let mut bits = ptr::null_mut();
        // SAFETY: top-down 32-bit DIB has exactly width*height*4 writable bytes.
        // Explorer takes ownership of the returned bitmap.
        unsafe {
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            ptr::copy_nonoverlapping(image.as_ptr(), bits.cast(), image.len());
            out.write(bitmap);
            alpha.write(WTSAT_ARGB);
        }
        Ok(())
    }
}
#[implement(IClassFactory)]
struct Factory {
    _live: Lifetime,
}
impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<'_, IUnknown>,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> Result<()> {
        if iid.is_null() || out.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: COM supplies a writable pointer slot on entry.
        unsafe { out.write(ptr::null_mut()) }
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let object: IThumbnailProvider = Provider {
            stream: OnceCell::new(),
            _live: Lifetime::new(),
        }
        .into();
        // SAFETY: forward the validated COM interface request, retaining the object for this call.
        unsafe { object.query(iid, out) }.ok()
    }
    fn LockServer(&self, lock: BOOL) -> Result<()> {
        if lock.as_bool() {
            LIVE.fetch_add(1, Ordering::SeqCst);
        } else {
            LIVE.fetch_sub(1, Ordering::SeqCst);
        }
        Ok(())
    }
}
#[unsafe(no_mangle)]
unsafe extern "system" fn DllGetClassObject(
    class: *const GUID,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if class.is_null() || iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    // SAFETY: Windows passes live GUIDs and a writable interface output slot.
    unsafe {
        out.write(ptr::null_mut());
        if *class != CLSID {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let factory: IClassFactory = Factory {
            _live: Lifetime::new(),
        }
        .into();
        factory.query(iid, out)
    }
}
#[unsafe(no_mangle)]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    if LIVE.load(Ordering::SeqCst) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}
