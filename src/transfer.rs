use crate::draw::*;

use windows::{
    Graphics::Imaging::*, Media::Ocr::OcrEngine, Storage::Streams::DataWriter,
    Win32::System::WinRT::*,
};
use windows_sys::Win32::{
    Foundation::*,
    System::{DataExchange::*, Memory::*},
    UI::Controls::Dialogs::*,
};
pub fn ocr(img: &Image) -> Result<String, String> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|e| e.to_string())?;
    let res = recognize(img);
    unsafe {
        RoUninitialize();
    }
    res
}
fn recognize(img: &Image) -> Result<String, String> {
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| tr!(ocr_failed))?;
    let limit = OcrEngine::MaxImageDimension().unwrap_or(4096) as i32;
    let mut copy;
    let img = if img.w.max(img.h) > limit {
        let k = limit as f32 / img.w.max(img.h) as f32;
        copy = Image::new(
            ((img.w as f32 * k) as i32).max(1),
            ((img.h as f32 * k) as i32).max(1),
            0xffffffff,
        );
        let a = copy.area();
        copy.paint().image(img, a);
        &copy
    } else {
        img
    };
    let error = |e: windows::core::Error| tr!(ocr_error, format!("0x{:08X}", e.code().0));
    let w = DataWriter::new().map_err(error)?;
    w.WriteBytes(unsafe {
        std::slice::from_raw_parts(img.pixels.as_ptr().cast(), img.pixels.len() * 4)
    })
    .map_err(error)?;
    let sw = SoftwareBitmap::CreateCopyFromBuffer(
        &w.DetachBuffer().map_err(error)?,
        BitmapPixelFormat::Bgra8,
        img.w,
        img.h,
    )
    .map_err(error)?;
    let found = engine
        .RecognizeAsync(&sw)
        .map_err(error)?
        .join()
        .map_err(error)?;
    let lines = found.Lines().map_err(error)?;
    let mut result = vec![];
    for i in 0..lines.Size().map_err(error)? {
        result.push(
            lines
                .GetAt(i)
                .map_err(error)?
                .Text()
                .map_err(error)?
                .to_string(),
        )
    }
    if result.is_empty() {
        Err(tr!(no_text).into())
    } else {
        Ok(result.join("\r\n"))
    }
}
pub type Clip = Vec<(u32, Vec<u8>)>;
fn utf(s: &str) -> Vec<u8> {
    wide(s).into_iter().flat_map(u16::to_le_bytes).collect()
}
pub fn text(s: &str) -> Clip {
    vec![(13, utf(s))]
}
pub fn file(path: &str) -> Clip {
    let mut v = vec![0; 20];
    v[0] = 20;
    v[16] = 1;
    v.extend(utf(path));
    v.extend([0, 0]);
    vec![(15, v)]
}
pub fn image(img: &Image) -> Clip {
    let mut clip = vec![];
    #[cfg(test)]
    let png = 0xc001;
    #[cfg(not(test))]
    let png = unsafe { RegisterClipboardFormatW(wide("PNG").as_ptr()) };
    if png != 0 {
        if let Some(v) = img.encoded() {
            clip.push((png, v))
        }
    }
    let mut bytes = Vec::with_capacity(img.pixels.len() * 4 + 124);
    for n in [
        124u32,
        img.w as u32,
        (-img.h) as u32,
        0x200001,
        3,
        (img.pixels.len() * 4) as u32,
        0,
        0,
        0,
        0,
        0xff0000,
        0xff00,
        0xff,
        0xff000000,
        0x73524742,
    ] {
        bytes.extend(n.to_le_bytes())
    }
    bytes.resize(124, 0);
    bytes[108] = 4;
    for &p in &img.pixels {
        bytes.extend_from_slice(&p.to_le_bytes())
    }
    clip.push((17, bytes));
    clip
}
#[cfg(test)]
thread_local! {pub static COPIES:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}
#[cfg(test)]
pub fn mock_publish(clip: &Clip) -> bool {
    assert!(clip.iter().any(|(id, v)| *id == 17 && v.len() > 124));
    assert!(clip.iter().any(|(_, v)| v.starts_with(b"\x89PNG")));
    COPIES.set(COPIES.get() + 1);
    true
}
#[cfg_attr(test, allow(dead_code))]
pub fn publish(h: HWND, clip: &Clip) -> bool {
    unsafe {
        if OpenClipboard(h) == 0 {
            return false;
        }
        let mut ok = false;
        let mut cleared = false;
        for (format, bytes) in clip {
            let handle = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
            if handle.is_null() {
                continue;
            }
            let p = GlobalLock(handle);
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), p.cast(), bytes.len());
                GlobalUnlock(handle);
                if !cleared {
                    cleared = EmptyClipboard() != 0
                }
                if cleared && !SetClipboardData(*format, handle).is_null() {
                    ok = true;
                    continue;
                }
            }
            GlobalFree(handle);
        }
        CloseClipboard();
        ok
    }
}
pub fn save_as(owner: HWND, movie: bool) -> Option<String> {
    unsafe {
        let ext = wide(if movie { "mp4" } else { "png" });
        let filter = wide(if movie {
            "MP4\0*.mp4\0"
        } else {
            "PNG\0*.png\0"
        });
        let mut buf = [0u16; 2048];
        let name = wide(&crate::files::suggestion(movie));
        buf[..name.len()].copy_from_slice(&name);
        let mut dlg = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner,
            lpstrFilter: filter.as_ptr(),
            lpstrFile: buf.as_mut_ptr(),
            nMaxFile: 2048,
            lpstrDefExt: ext.as_ptr(),
            Flags: OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST,
            ..Default::default()
        };
        if GetSaveFileNameW(&mut dlg) == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(
            &buf[..buf.iter().position(|&n| n == 0)?],
        ))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dropfiles() {
        let v = file("C:\\тест.mp4");
        assert_eq!(&v[0].1[..4], &20u32.to_le_bytes());
        assert!(v[0].1.ends_with(&[0; 4]));
    }
    #[test]
    fn local_ocr() {
        start();
        let mut im = Image::new(520, 110, 0xffffffff);
        im.paint().mid(im_area(), "12345 67890", 60, 0xff121212);
        let s = ocr(&im);
        println!("OCR: {s:?}");
        if let Ok(v) = s {
            assert!(v.contains("12345"))
        }
    }
    fn im_area() -> R {
        r(0, 0, 520, 110)
    }
}
