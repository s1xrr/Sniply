//! Windows may launch this program for any ms-screenclip URL. Only select a
//! tool. Never pass URI data to the shell, clipboard, file system or another process.
use crate::{draw::wide, model::Mode};
use std::ptr::null_mut;
use windows_sys::Win32::{
    System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ},
    UI::Shell::ASSOCSTR_FRIENDLYAPPNAME,
};

pub const PHOTO: usize = 1;
pub const VIDEO: usize = 2;
pub const TEXT: usize = 4;

fn parse(uri: &str) -> Option<usize> {
    if uri.len() > 4096 || uri.contains(['"', '\\', '#']) || uri.chars().any(char::is_control) {
        return None;
    }
    let lower = uri.to_ascii_lowercase();
    let rest = lower.strip_prefix("ms-screenclip:")?;
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let mut mode = match path.trim_matches('/') {
        "" => None,
        "capture/image" => Some(PHOTO),
        "capture/video" => Some(VIDEO),
        _ => return None,
    };
    for arg in query.split('&') {
        let (key, value) = arg.split_once('=').unwrap_or((arg, ""));
        match key {
            // A third-party caller expecting a response needs the full Windows API.
            "redirect-uri" | "redirecturi" | "callback" => return None,
            "type" | "mode" => {
                let requested = match value {
                    "recording" | "record" | "video" | "screenrecording" => VIDEO,
                    "image" | "screenshot" | "snipping" | "snip" | "capture" => PHOTO,
                    "textextractor" | "text" | "ocr" => TEXT,
                    _ => return None,
                };
                if mode.is_some_and(|m| m != requested) {
                    return None;
                }
                mode = Some(requested);
            }
            "source" if mode.is_none() => match value {
                "recordinghotkey" | "recordhotkey" | "videohotkey" => mode = Some(VIDEO),
                "textextractorhotkey" => mode = Some(TEXT),
                _ => {}
            },
            _ => {}
        }
    }
    Some(mode.unwrap_or(PHOTO))
}

// None rejects invalid activations before creating any windows. Zero is normal startup.
pub fn request(mut args: impl Iterator<Item = std::ffi::OsString>) -> Option<usize> {
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--screenclip")) {
        return Some(0);
    }
    let uri = args.next()?;
    if args.next().is_some() {
        return None;
    }
    parse(uri.to_str()?)
}

pub fn mode(id: usize) -> Option<Mode> {
    match id {
        PHOTO => Some(Mode::Photo),
        VIDEO => Some(Mode::Video),
        TEXT => Some(Mode::Ocr),
        _ => None,
    }
}

// Query only when opening Settings. The portable EXE never registers itself.
pub fn handler(system: bool) -> Option<String> {
    let mut bytes = 0;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(r"Software\RegisteredApplications").as_ptr(),
            wide("Sniply").as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            &mut bytes,
        )
    };
    if status != 0 {
        return None;
    }
    if system {
        Some("Sniply".to_owned())
    } else {
        Some(
            crate::association::query(ASSOCSTR_FRIENDLYAPPNAME)
                .unwrap_or_else(|| "Windows".to_owned()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn launch(args: &[&str]) -> Option<usize> {
        request(args.iter().map(std::ffi::OsString::from))
    }
    #[test]
    fn windows_activations() {
        assert_eq!(launch(&[]), Some(0));
        for (uri, id) in [
            ("ms-screenclip:", PHOTO),
            ("MS-SCREENCLIP://?source=HotKey", PHOTO),
            ("ms-screenclip:///?source=PrintScreen", PHOTO),
            ("ms-screenclip://capture/image?rectangle", PHOTO),
            ("ms-screenclip://capture/video?api-version=1.0", VIDEO),
            ("ms-screenclip://?source=HotKey&type=recording", VIDEO),
            (
                "ms-screenclip:///?source=TextExtractorHotKey&type=textExtractor",
                TEXT,
            ),
        ] {
            assert_eq!(launch(&["--screenclip", uri]), Some(id));
            assert!(mode(id).is_some());
        }
    }
    #[test]
    fn reject_invalid_or_noninteractive_requests() {
        for uri in [
            "ms-screensketch:",
            "https://capture/video",
            "ms-screenclip://discover",
            "ms-screenclip://capture/image?redirect-uri=other://return",
            "ms-screenclip://capture/video?type=image",
            "ms-screenclip:?type=unknown",
            "ms-screenclip://?source=\" --flag",
            "ms-screenclip:\n",
            &format!("ms-screenclip:?{}", "a".repeat(4096)),
        ] {
            assert_eq!(launch(&["--screenclip", uri]), None);
        }
        assert_eq!(launch(&["--screenclip"]), None);
        assert_eq!(launch(&["--screenclip", "ms-screenclip:", "--extra"]), None);
    }
}
