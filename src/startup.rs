//! Explicit opt-in. Manage only Sniply's marked, per-user Startup shortcut.
use std::{
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows::{
    core::{Interface, HSTRING},
    Win32::{System::Com::*, UI::Shell::*},
};
const DESCRIPTION: &str = "Sniply · Запуск при входе";
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

unsafe fn shortcut(create: bool) -> Option<PathBuf> {
    let flags = if create {
        KF_FLAG_CREATE
    } else {
        KF_FLAG_DEFAULT
    };
    let p = SHGetKnownFolderPath(&FOLDERID_Startup, flags, None).ok()?;
    use std::os::windows::ffi::OsStringExt;
    let dir = std::ffi::OsString::from_wide(p.as_wide());
    CoTaskMemFree(Some(p.0.cast()));
    Some(PathBuf::from(dir).join("Sniply.lnk"))
}

unsafe fn update(path: &Path, exe: &Path, requested: Option<bool>) -> Option<bool> {
    let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
    let disk: IPersistFile = link.cast().ok()?;
    let file = HSTRING::from(path);
    let exists = path.try_exists().ok()?;
    let mut enabled = false;
    if exists {
        if !path.symlink_metadata().ok()?.is_file() {
            return None;
        }
        disk.Load(&file, STGM_READ).ok()?;
        let mut tag = [0u16; 256];
        link.GetDescription(&mut tag).ok()?;
        if String::from_utf16_lossy(&tag[..tag.iter().position(|&n| n == 0)?]) != DESCRIPTION {
            return None;
        }
        let mut dest = [0u16; 32768];
        link.GetPath(&mut dest, null_mut(), SLGP_RAWPATH.0 as u32)
            .ok()?;
        let value = String::from_utf16_lossy(&dest[..dest.iter().position(|&n| n == 0)?]);
        enabled = Path::new(&value) == exe;
    }
    match requested {
        None => Some(enabled),
        Some(false) => {
            if exists {
                std::fs::remove_file(path).ok()?
            }
            Some(false)
        }
        Some(true) => {
            if !enabled {
                link.SetPath(&HSTRING::from(exe)).ok()?;
                link.SetWorkingDirectory(&HSTRING::from(exe.parent()?))
                    .ok()?;
                link.SetArguments(&HSTRING::new()).ok()?;
                link.SetDescription(&HSTRING::from(DESCRIPTION)).ok()?;
                disk.Save(&file, true).ok()?;
            }
            Some(true)
        }
    }
}

pub fn setting(requested: Option<bool>) -> Option<bool> {
    if cfg!(test) {
        return Some(requested.unwrap_or(false));
    }
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
        let _apartment = Apartment;
        update(
            &shortcut(requested == Some(true))?,
            &std::env::current_exe().ok()?,
            requested,
        )
    }
}
#[test]
fn isolated_shortcut() {
    // Exercise the real .lnk implementation only in a private test directory.
    let dir = std::env::temp_dir().join(format!("startup-test-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("Проверка.lnk");
    let exe = std::env::current_exe().unwrap();
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        let _apartment = Apartment;
        assert_eq!(update(&path, &exe, None), Some(false));
        assert_eq!(update(&path, &exe, Some(true)), Some(true));
        assert_eq!(update(&path, &exe, None), Some(true));
        assert_eq!(update(&path, &exe, Some(false)), Some(false));
        assert!(!path.exists());
        std::fs::write(&path, b"foreign").unwrap();
        assert_eq!(update(&path, &exe, Some(true)), None);
        assert_eq!(update(&path, &exe, Some(false)), None);
        assert_eq!(std::fs::read(&path).unwrap(), b"foreign");
    }
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
