#![windows_subsystem = "windows"]
// Share the app's DPI-aware drawing, vector icons and embedded Inter fonts.
#[path = "../src/association.rs"]
mod association;
#[path = "../src/brand.rs"]
mod brand;
#[cfg(test)]
mod check;
#[allow(dead_code)]
#[path = "../src/draw.rs"]
mod draw;
#[macro_use]
#[allow(dead_code)]
#[path = "../src/i18n.rs"]
mod i18n;
#[allow(dead_code)]
#[path = "../src/keys.rs"]
mod keys;
use keys::Preferences;
#[path = "../src/icons.rs"]
mod icons;
mod legacy;
mod location;
#[path = "../src/typeface.rs"]
mod typeface;
mod view;

use draw::*;
use std::{
    cell::RefCell,
    fs,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::null_mut,
};
use view::*;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{
        ApplicationInstallationAndServicing::*, Com::*, LibraryLoader::GetModuleHandleW,
        Threading::CreateMutexW,
    },
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};
const MSI: &[u8] = include_bytes!(env!("SNIPLY_MSI_PATH"));
const CODE: &str = include_str!("product.txt");
const COMPLETE: u32 = WM_APP + 1;
const CLOSE: u32 = WM_APP + 2;
const RESCALE: u32 = WM_APP + 3;
const REFRESH_DEFAULT: u32 = WM_APP + 4;
thread_local! {static SCREEN:RefCell<Option<Image>>=const{RefCell::new(None)};}

fn read_preferences(path: &Path) -> Option<Preferences> {
    let metadata = path.symlink_metadata().ok()?;
    if !metadata.is_file() || metadata.len() > 8192 {
        return None;
    }
    Preferences::parse(&fs::read_to_string(path).ok()?)
}
fn portable_preferences(dir: &Path) -> Option<PathBuf> {
    let source = std::env::current_exe()
        .ok()?
        .with_file_name("Sniply.settings");
    if dir.join("Sniply.settings").try_exists().ok()? {
        return None;
    }
    read_preferences(&source)?;
    Some(source)
}
fn import_preferences(source: &Path, target: &Path) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind, Write};
    let prefs = read_preferences(source).ok_or_else(|| Error::from(ErrorKind::InvalidData))?;
    let mut out = fs::File::create_new(target)?;
    if let Err(e) = out
        .write_all(prefs.encode().as_bytes())
        .and_then(|_| out.sync_all())
    {
        drop(out);
        let _ = fs::remove_file(target);
        return Err(e);
    }
    Ok(())
}
fn stage_package(run: impl FnOnce(&Path) -> u32) -> u32 {
    let mut id = windows_sys::core::GUID::default();
    if unsafe { CoCreateGuid(&mut id) } < 0 {
        return 1603;
    }
    let dir = std::env::temp_dir().join(format!(
        "Sniply-{:08x}{:04x}{:04x}-{:016x}",
        id.data1,
        id.data2,
        id.data3,
        u64::from_be_bytes(id.data4)
    ));
    if fs::create_dir(&dir).is_err() {
        return 1632;
    }
    let msi = dir.join("Sniply.msi");
    let status = if fs::write(&msi, MSI).is_ok() {
        let path: Vec<_> = msi.as_os_str().encode_wide().chain([0]).collect();
        let valid = unsafe { MsiVerifyPackageW(path.as_ptr()) };
        if valid == 0 {
            run(&msi)
        } else {
            valid
        }
    } else {
        1632
    };
    let _ = fs::remove_file(msi);
    let _ = fs::remove_dir(dir);
    status
}
fn install(repair: bool, shortcuts: Shortcuts, dir: &Path) -> u32 {
    let Some(args) = location::arguments(repair, shortcuts, dir) else {
        return 267;
    };
    unsafe {
        // Hold the same single-instance lock as the application until MSI returns.
        let guard = CreateMutexW(null_mut(), 0, wide("Local\\Sniply.010.Single").as_ptr());
        if guard.is_null() {
            return 5;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(guard);
            return 32;
        }
        let old = MsiSetInternalUI(INSTALLUILEVEL_NONE, null_mut());
        let status = stage_package(|p| {
            let path: Vec<_> = p.as_os_str().encode_wide().chain([0]).collect();
            let install_package = || MsiInstallProductW(path.as_ptr(), wide(&args).as_ptr());
            if repair {
                install_package()
            } else {
                legacy::upgrade(install_package)
            }
        });
        MsiSetInternalUI(old, null_mut());
        CloseHandle(guard);
        status
    }
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(h, &mut ps);
            SCREEN.with_borrow(|slot| {
                if let Some(img) = slot {
                    img.blit(h)
                }
            });
            EndPaint(h, &ps);
        }
        WM_CLOSE => {
            PostMessageW(h, CLOSE, 0, 0);
        }
        WM_ACTIVATE if w as u16 != WA_INACTIVE as u16 => {
            PostMessageW(h, REFRESH_DEFAULT, 0, 0);
            return DefWindowProcW(h, msg, w, l);
        }
        WM_DPICHANGED => {
            let rect = &*(l as *const RECT);
            let scale = (w & 65535) as f32 / 96.;
            SetWindowPos(
                h,
                null_mut(),
                rect.left,
                rect.top,
                (WIDTH as f32 * scale).round() as i32,
                (HEIGHT as f32 * scale).round() as i32,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            PostMessageW(h, RESCALE, 0, 0);
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, msg, w, l),
    }
    0
}

unsafe fn run() {
    let module = GetModuleHandleW(null_mut());
    let name = wide("Sniply.Setup.UI");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        lpszClassName: name.as_ptr(),
        hInstance: module,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hIcon: LoadIconW(module, 1usize as _),
        ..Default::default()
    };
    if RegisterClassW(&wc) == 0 {
        return;
    }
    let mut at = POINT::default();
    GetCursorPos(&mut at);
    let mon = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    GetMonitorInfoW(mon, &mut info);
    let area = info.rcWork;
    let h = CreateWindowExW(
        WS_EX_APPWINDOW,
        name.as_ptr(),
        wide(tr!(setup_title)).as_ptr(),
        WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX,
        area.left,
        area.top,
        WIDTH,
        HEIGHT,
        null_mut(),
        null_mut(),
        module,
        null_mut(),
    );
    if h.is_null() {
        return;
    }
    let mut k = GetDpiForWindow(h) as f32 / 96.;
    let mut art = panorama(k);
    let dir = location::initial_dir();
    let mut view = View {
        can_import: portable_preferences(&dir).is_some(),
        request_default: true,
        is_default: association::is_default(),
        dir,
        repair: MsiQueryProductStateW(wide(CODE.trim()).as_ptr()) == INSTALLSTATE_DEFAULT,
        ..Default::default()
    };
    if view.repair {
        view.shortcuts.menu =
            MsiQueryFeatureStateW(wide(CODE.trim()).as_ptr(), wide("StartMenu").as_ptr())
                == INSTALLSTATE_LOCAL;
    }
    let initial = view.render(k, &art);
    SetWindowPos(
        h,
        null_mut(),
        (area.left + area.right - initial.w) / 2,
        (area.top + area.bottom - initial.h) / 2,
        initial.w,
        initial.h,
        SWP_NOZORDER,
    );
    DwmSetWindowAttribute(h, 33, (&2i32 as *const i32).cast(), 4);
    SCREEN.set(Some(initial));
    ShowWindow(h, SW_SHOW);
    UpdateWindow(h);
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        if msg.hwnd != h {
            DispatchMessageW(&msg);
            continue;
        }
        let mut command = None;
        let mut open_defaults = false;
        let x = (msg.lParam as i16) as i32;
        let y = ((msg.lParam >> 16) as i16) as i32;
        let hit = view.hit(((x as f32 / k).floor() as i32, (y as f32 / k).floor() as i32));
        match msg.message {
            REFRESH_DEFAULT => {
                if view.stage == Stage::Busy {
                    continue;
                }
                view.update_default(association::is_default());
            }
            RESCALE => {
                k = GetDpiForWindow(h) as f32 / 96.;
                art = panorama(k)
            }
            WM_TIMER if msg.wParam == 1 && view.stage == Stage::Busy => {
                view.tick = (view.tick + 1) % 64;
            }
            COMPLETE if view.stage == Stage::Busy => {
                KillTimer(h, 1);
                view.stage = match msg.wParam as u32 {
                    0 => Stage::Done,
                    3010 => Stage::Restart,
                    e => Stage::Error(e),
                };
                if matches!(view.stage, Stage::Done | Stage::Restart) {
                    if let Some(actual) = location::registered(CODE.trim()) {
                        view.dir = actual;
                    }
                    let target = view.dir.join("Sniply.settings");
                    if view.import {
                        view.import_failed = !portable_preferences(&view.dir)
                            .is_some_and(|src| import_preferences(&src, &target).is_ok());
                    }
                    view.keys = read_preferences(&target).unwrap_or_default().keys;
                    view.update_default(association::is_default());
                    open_defaults = view.pending_choice();
                }
                view.focus = None;
            }
            CLOSE => command = Some(Button::Close),
            WM_MOUSEMOVE => {
                SetCursor(LoadCursorW(
                    null_mut(),
                    if hit.is_some() { IDC_HAND } else { IDC_ARROW },
                ));
                if view.hot == hit {
                    continue;
                }
                view.hot = hit;
                let mut track = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: h,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut track);
            }
            0x02a3 => view.hot = None, // WM_MOUSELEAVE
            WM_LBUTTONDOWN => {
                view.focus = None;
                if hit.is_none() && (y as f32) < 48. * k {
                    SendMessageW(h, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
                    continue;
                }
                if hit.is_some() {
                    SetCapture(h);
                }
                view.pressed = hit;
            }
            WM_LBUTTONUP => {
                if view.pressed.take() == hit {
                    command = hit
                }
                if GetCapture() == h {
                    ReleaseCapture();
                }
            }
            WM_KEYDOWN if msg.lParam & (1 << 30) == 0 => match msg.wParam as u16 {
                VK_ESCAPE if view.languages => command = Some(Button::Language),
                VK_ESCAPE => command = Some(Button::Close),
                VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT if view.languages => {
                    let index = match view.focus {
                        Some(Button::Locale(i)) => i,
                        _ => view.selected,
                    };
                    let delta = match msg.wParam as u16 {
                        VK_UP => -2,
                        VK_DOWN => 2,
                        VK_LEFT => -1,
                        _ => 1,
                    };
                    view.focus = Some(Button::Locale(
                        (index as i32 + delta).rem_euclid(i18n::LANGUAGES.len() as i32 + 1)
                            as usize,
                    ));
                }
                VK_TAB => view.tab(GetKeyState(VK_SHIFT as i32) < 0),
                VK_RETURN | VK_SPACE => command = view.focus.or(Some(Button::Primary)),
                _ => continue,
            },
            _ => {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
                continue;
            }
        }
        if let Some(b) = command.filter(|b| view.choices().contains(b)) {
            match b {
                Button::Language => {
                    view.languages ^= true;
                    view.focus = view.languages.then_some(Button::Locale(view.selected));
                    view.hot = None;
                }
                Button::Locale(i) => {
                    view.choose(i);
                    SetWindowTextW(h, wide(tr!(setup_title)).as_ptr());
                }
                Button::Folder => {
                    match location::pick(h, &view.dir) {
                        Ok(Some(dir)) => {
                            view.dir = dir;
                            view.can_import = portable_preferences(&view.dir).is_some();
                            view.import &= view.can_import;
                            view.stage = Stage::Ready;
                        }
                        Ok(None) => {}
                        Err(_) => view.stage = Stage::Error(267),
                    }
                    view.hot = None;
                }
                Button::Close | Button::Cancel => break,
                Button::StartMenu => view.shortcuts.menu ^= true,
                Button::Desktop => view.shortcuts.desktop ^= true,
                Button::Open => {
                    let path: Vec<_> = view.dir.as_os_str().encode_wide().chain([0]).collect();
                    if !view.dir.is_dir()
                        || ShellExecuteW(
                            h,
                            wide("open").as_ptr(),
                            path.as_ptr(),
                            null_mut(),
                            null_mut(),
                            SW_SHOWNORMAL,
                        ) as usize
                            <= 32
                    {
                        MessageBoxW(
                            h,
                            path.as_ptr(),
                            wide(tr!(folder)).as_ptr(),
                            MB_OK | MB_ICONINFORMATION,
                        );
                    }
                }
                Button::Import => view.import ^= true,
                Button::DefaultApp => open_defaults = view.default_action(),
                Button::Primary => match view.stage {
                    Stage::Done => {
                        if std::process::Command::new(view.dir.join("Sniply.exe"))
                            .current_dir(&view.dir)
                            .spawn()
                            .is_ok()
                        {
                            break;
                        }
                        MessageBoxW(
                            h,
                            wide(&view.dir.join("Sniply.exe").display().to_string()).as_ptr(),
                            wide("Sniply").as_ptr(),
                            MB_OK | MB_ICONINFORMATION,
                        );
                    }
                    Stage::Restart => break,
                    _ => {
                        view.stage = Stage::Busy;
                        SetTimer(h, 1, 36, None);
                        view.hot = None;
                        view.focus = None;
                        let hwnd = h as usize;
                        let dir = view.dir.clone();
                        let (repair, shortcuts) = (view.repair, view.shortcuts);
                        std::thread::spawn(move || {
                            let result =
                                std::panic::catch_unwind(|| install(repair, shortcuts, &dir))
                                    .unwrap_or(1603);
                            PostMessageW(hwnd as HWND, COMPLETE, result as usize, 0);
                        });
                    }
                },
            }
        }
        SCREEN.set(Some(view.render(k, &art)));
        InvalidateRect(h, null_mut(), 0);
        if open_defaults {
            // Present the completed installation before switching to Windows.
            UpdateWindow(h);
            view.defaults_failed = !association::open_defaults();
            if view.defaults_failed {
                SCREEN.set(Some(view.render(k, &art)));
                InvalidateRect(h, null_mut(), 0);
            }
        }
    }
    DestroyWindow(h);
}
fn main() {
    start();
    i18n::select(i18n::AUTO);
    unsafe {
        let hr = CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32);
        run();
        if hr >= 0 {
            CoUninitialize();
        }
    }
}

#[test]
fn verify_payload_without_installing() {
    assert_eq!(
        stage_package(|msi| {
            assert_eq!(fs::read(msi).unwrap(), MSI);
            0
        }),
        0
    );
    let p = location::default_dir();
    assert!(location::arguments(false, Shortcuts::default(), &p)
        .unwrap()
        .contains("Main,StartMenu"));
    assert!(location::arguments(
        false,
        Shortcuts {
            menu: false,
            desktop: false
        },
        &p
    )
    .unwrap()
    .contains("ADDLOCAL=\"Main\""));
    assert!(location::arguments(true, Shortcuts::default(), &p)
        .unwrap()
        .contains("REINSTALL=\"ALL\""));
}

#[test]
fn setup_preview() {
    start();
    let mut v = View {
        dir: PathBuf::from(r"C:\Users\Alex\AppData\Local\Programs\Sniply"),
        keys: keys::DEFAULTS,
        ..Default::default()
    };
    assert_eq!(v.hit((413, 326)), Some(Button::StartMenu));
    assert_eq!(v.hit((413, 365)), Some(Button::Desktop));
    assert_eq!(v.hit((413, 403)), Some(Button::DefaultApp));
    assert_eq!(v.hit((413, 300)), Some(Button::Folder));
    v.tab(false);
    assert_eq!(v.focus, Some(Button::Language));
    v.focus = None;
    for (name, stage, k) in [
        ("setup", Stage::Ready, 1.),
        ("setup-languages", Stage::Ready, 1.),
        ("setup-import", Stage::Ready, 1.),
        ("setup-done", Stage::Done, 1.),
        ("setup-choice", Stage::Done, 1.),
        ("setup-selected", Stage::Done, 1.),
        ("setup-off", Stage::Ready, 1.),
        ("setup-imported", Stage::Done, 1.),
        ("setup-imported-125", Stage::Done, 1.25),
        ("setup-imported-150", Stage::Done, 1.5),
        ("setup-imported-200", Stage::Done, 2.),
        ("setup-busy", Stage::Busy, 1.),
        ("setup-error", Stage::Error(32), 1.),
        ("setup-en", Stage::Ready, 1.25),
    ] {
        i18n::select(if name == "setup-en" { "en" } else { "ru" });
        v.can_import = name == "setup-import" || name == "setup-error";
        v.languages = name == "setup-languages";
        if name == "setup-import" {
            v.dir = PathBuf::from(r"D:\Apps\Sniply");
        }
        v.stage = stage;
        v.request_default = matches!(
            name,
            "setup"
                | "setup-import"
                | "setup-choice"
                | "setup-selected"
                | "setup-en"
                | "setup-busy"
                | "setup-error"
        );
        v.is_default = name == "setup-selected";
        v.import = name.starts_with("setup-imported");
        v.shortcuts.desktop = name == "setup-en";
        let img = v.render(k, &panorama(k));
        if stage == Stage::Busy {
            assert!(v.choices().is_empty())
        }
        assert!(img.png(
            std::env::temp_dir()
                .join(format!("{name}.png"))
                .to_str()
                .unwrap()
        ));
    }
}

#[test]
fn import_is_optional_and_never_replaces_existing_settings() {
    let dir = std::env::temp_dir().join(format!("sniply-import-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let source = dir.join("original.settings");
    let target = dir.join("Sniply.settings");
    let v = View {
        can_import: true,
        ..Default::default()
    };
    assert!(!v.import && !v.shortcuts.desktop && v.shortcuts.menu);
    assert_eq!(v.hit((419, 315)), Some(Button::StartMenu));
    assert_eq!(v.hit((419, 347)), Some(Button::Desktop));
    assert_eq!(v.hit((419, 379)), Some(Button::Import));
    assert_eq!(v.hit((419, 411)), Some(Button::DefaultApp));
    fs::write(&source, "invalid").unwrap();
    assert!(import_preferences(&source, &target).is_err());
    assert!(!target.exists());
    let p = Preferences {
        editing: false,
        notifications: false,
        fps: 60,
        ..Default::default()
    };
    fs::write(&source, p.encode()).unwrap();
    import_preferences(&source, &target).unwrap();
    fs::write(&source, Preferences::default().encode()).unwrap();
    assert!(import_preferences(&source, &target).is_err());
    assert_eq!(read_preferences(&target), Some(p));
    fs::remove_dir_all(dir).unwrap();
}
