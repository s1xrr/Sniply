use super::*;
use windows::{
    core::{Result as WinResult, HSTRING},
    Win32::{
        Foundation::HWND as Window,
        System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        UI::Shell::{
            FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName,
            FOS_DONTADDTORECENT, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST,
            FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
        },
    },
};

pub fn default_dir() -> PathBuf {
    unsafe {
        let mut p = null_mut();
        if SHGetKnownFolderPath(&FOLDERID_LocalAppData, 0, null_mut(), &mut p) < 0 {
            return std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .map(|p| p.join("Programs").join("Sniply"))
                .unwrap_or_default();
        }
        let mut len = 0;
        while *p.add(len) != 0 {
            len += 1
        }
        let dir = std::ffi::OsString::from_wide(std::slice::from_raw_parts(p, len));
        CoTaskMemFree(p.cast());
        PathBuf::from(dir).join("Programs").join("Sniply")
    }
}

pub fn registered(product: &str) -> Option<PathBuf> {
    let mut buffer = [0u16; 32768];
    let mut len = buffer.len() as u32;
    if unsafe {
        MsiGetProductInfoW(
            wide(product).as_ptr(),
            INSTALLPROPERTY_INSTALLLOCATION,
            buffer.as_mut_ptr(),
            &mut len,
        )
    } != 0
    {
        return None;
    }
    let path = PathBuf::from(std::ffi::OsString::from_wide(&buffer[..len as usize]));
    path.is_absolute().then(|| path.components().collect())
}
pub fn initial_dir() -> PathBuf {
    if let Some(dir) = registered(CODE.trim()) {
        return dir;
    }
    let mut id = [0u16; 39];
    let upgrade = wide(include_str!("upgrade.txt").trim());
    let mut i = 0;
    while unsafe { MsiEnumRelatedProductsW(upgrade.as_ptr(), 0, i, id.as_mut_ptr()) } == 0 {
        if let Some(dir) = registered(&String::from_utf16_lossy(&id[..38])) {
            return dir;
        }
        i += 1;
    }
    default_dir()
}
fn destination(parent: PathBuf) -> PathBuf {
    if parent
        .file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case("Sniply"))
    {
        parent
    } else {
        parent.join("Sniply")
    }
}

pub unsafe fn pick(h: HWND, current: &Path) -> WinResult<Option<PathBuf>> {
    let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
    dialog.SetOptions(
        dialog.GetOptions()?
            | FOS_PICKFOLDERS
            | FOS_FORCEFILESYSTEM
            | FOS_PATHMUSTEXIST
            | FOS_DONTADDTORECENT
            | FOS_NOCHANGEDIR,
    )?;
    dialog.SetTitle(&HSTRING::from(tr!(setup_choose)))?;
    dialog.SetOkButtonLabel(&HSTRING::from(tr!(apply)))?;
    if let Some(parent) = current.ancestors().skip(1).find(|p| p.is_dir()) {
        let folder: WinResult<IShellItem> =
            SHCreateItemFromParsingName(&HSTRING::from(parent), None);
        if let Ok(folder) = folder {
            let _ = dialog.SetFolder(&folder);
        }
    }
    if let Err(e) = dialog.Show(Some(Window(h))) {
        if e.code().0 as u32 == 0x800704c7 {
            return Ok(None);
        }
        return Err(e);
    }
    let raw = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
    let parent = PathBuf::from(std::ffi::OsString::from_wide(raw.as_wide()));
    CoTaskMemFree(raw.0.cast());
    Ok(Some(destination(parent)))
}

pub fn properties(
    repair: bool,
    shortcuts: Shortcuts,
    dir: &Path,
) -> Option<Vec<(&'static str, String)>> {
    // MSI rejects mixed separators even on paths accepted by Win32.
    let normalized: PathBuf = dir.components().collect();
    let path = normalized.to_str()?;
    if !dir.is_absolute() || path.contains(['"', '\r', '\n', '\0']) {
        return None;
    }
    let mut props = vec![
        ("REBOOT", "ReallySuppress".to_owned()),
        ("INSTALLDIR", path.to_owned()),
        ("ARPINSTALLLOCATION", path.to_owned()),
    ];
    if repair {
        props.push(("REINSTALL", "ALL".into()));
        // Refresh the executable even when only the artwork changed at this version.
        props.push(("REINSTALLMODE", "vemus".into()));
    } else {
        props.push((
            "ADDLOCAL",
            match (shortcuts.menu, shortcuts.desktop) {
                (false, false) => "Main",
                (false, true) => "Main,Desktop",
                (true, false) => "Main,StartMenu",
                (true, true) => "Main,Desktop,StartMenu",
            }
            .into(),
        ));
    }
    Some(props)
}
pub fn arguments(repair: bool, shortcuts: Shortcuts, dir: &Path) -> Option<String> {
    Some(
        properties(repair, shortcuts, dir)?
            .into_iter()
            .map(|(key, value)| format!("{key}=\"{value}\""))
            .collect::<Vec<_>>()
            .join(" "),
    )
}
#[test]
fn repair_refreshes_equal_version_files() {
    let dir = Path::new(r"D:\Sniply");
    let repair = arguments(true, Shortcuts::default(), dir).unwrap();
    assert!(repair.contains(r#"REINSTALLMODE="vemus""#));
    assert!(!arguments(false, Shortcuts::default(), dir)
        .unwrap()
        .contains("REINSTALLMODE"));
}

#[test]
fn destination_and_quoting() {
    let chosen = destination(PathBuf::from(r"D:\Мои приложения"));
    assert_eq!(chosen, Path::new(r"D:\Мои приложения\Sniply"));
    assert_eq!(destination(chosen.clone()), chosen);
    assert_eq!(destination(PathBuf::from("D:\\")), Path::new(r"D:\Sniply"));
    assert!(arguments(false, Shortcuts::default(), &chosen)
        .unwrap()
        .contains(r#"INSTALLDIR="D:\Мои приложения\Sniply""#));
    assert!(arguments(false, Shortcuts::default(), Path::new("relative")).is_none());
    assert!(arguments(false, Shortcuts::default(), Path::new("D:\\a\"b")).is_none());
}
