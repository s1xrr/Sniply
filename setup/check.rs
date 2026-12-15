//! Offline checks only. Costing resolves paths and feature states without executing the installation sequence.
use super::*;
struct Owned(u32);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            MsiCloseHandle(self.0);
        }
    }
}

unsafe fn check_association(pkg: u32, db: u32, dir: &Path) {
    let mut view = Owned(0);
    let query = wide("SELECT `Root`,`Key`,`Name`,`Value`,`Component_` FROM `Registry`");
    assert_eq!(MsiDatabaseOpenViewW(db, query.as_ptr(), &mut view.0), 0);
    assert_eq!(MsiViewExecute(view.0, 0), 0);
    let mut rows = std::collections::BTreeMap::new();
    loop {
        let mut row = Owned(0);
        let status = MsiViewFetch(view.0, &mut row.0);
        if status == 259 {
            break;
        } // ERROR_NO_MORE_ITEMS
        assert_eq!(status, 0);
        let read = |col| {
            let mut s = [0u16; 1024];
            let mut n = s.len() as u32;
            assert_eq!(MsiRecordGetStringW(row.0, col, s.as_mut_ptr(), &mut n), 0);
            String::from_utf16(&s[..n as usize]).unwrap()
        };
        assert_eq!(MsiRecordGetInteger(row.0, 1), 1); // HKCU only
        let key = read(2);
        if key == r"Software\Sniply\Installer" {
            continue;
        }
        assert!(
            key == r"Software\RegisteredApplications"
                || key.starts_with(r"Software\Sniply\Capabilities")
                || key.starts_with(r"Software\Classes\Sniply.ScreenClip")
        );
        assert_eq!(read(5), "Main");
        let rec = Owned(MsiCreateRecord(0));
        assert_eq!(MsiRecordSetStringW(rec.0, 0, wide(&read(4)).as_ptr()), 0);
        let mut out = vec![0u16; 32768];
        let mut n = out.len() as u32;
        assert_eq!(MsiFormatRecordW(pkg, rec.0, out.as_mut_ptr(), &mut n), 0);
        rows.insert(
            format!("{key}|{}", read(3)),
            String::from_utf16(&out[..n as usize]).unwrap(),
        );
    }
    assert_eq!(rows.len(), 11);
    assert_eq!(
        rows[r"Software\RegisteredApplications|Sniply"],
        r"Software\Sniply\Capabilities"
    );
    assert_eq!(
        rows[r"Software\Sniply\Capabilities\URLAssociations|ms-screenclip"],
        "Sniply.ScreenClip"
    );
    assert_eq!(rows[r"Software\Classes\Sniply.ScreenClip|URL Protocol"], "");
    assert_eq!(
        rows[r"Software\Classes\Sniply.ScreenClip\shell\open\command|"],
        format!(
            r#""{}" --screenclip "%1""#,
            dir.join("Sniply.exe").display()
        )
    );
}

unsafe fn inspect(msi: &Path, shortcuts: Shortcuts, dir_expected: &Path) {
    println!("Resolving {dir_expected:?}");
    let mut pkg = Owned(0);
    let path: Vec<_> = msi.as_os_str().encode_wide().chain([0]).collect();
    assert_eq!(
        MsiOpenPackageExW(
            path.as_ptr(),
            MSIOPENPACKAGEFLAGS_IGNOREMACHINESTATE as u32,
            &mut pkg.0
        ),
        0
    );
    for (key, value) in location::properties(false, shortcuts, dir_expected).unwrap() {
        assert_eq!(
            MsiSetPropertyW(pkg.0, wide(key).as_ptr(), wide(&value).as_ptr()),
            0
        );
    }
    for action in ["CostInitialize", "FileCost", "CostFinalize"] {
        assert_eq!(MsiDoActionW(pkg.0, wide(action).as_ptr()), 0, "{action}");
    }
    for (name, selected) in [
        ("Main", true),
        ("Desktop", shortcuts.desktop),
        ("StartMenu", shortcuts.menu),
    ] {
        let (mut installed, mut target) = (0, 0);
        assert_eq!(
            MsiGetFeatureStateW(pkg.0, wide(name).as_ptr(), &mut installed, &mut target),
            0
        );
        assert_eq!(
            target == INSTALLSTATE_LOCAL,
            selected,
            "{name} action {target}"
        );
    }
    let mut dest = [0u16; 32768];
    let mut len = dest.len() as u32;
    assert_eq!(
        MsiGetTargetPathW(
            pkg.0,
            wide("INSTALLDIR").as_ptr(),
            dest.as_mut_ptr(),
            &mut len
        ),
        0
    );
    let dir = PathBuf::from(std::ffi::OsString::from_wide(&dest[..len as usize]));
    assert_eq!(dir, dir_expected);
    println!("{shortcuts:?}, destination {}", dir.display());
    let db = Owned(MsiGetActiveDatabase(pkg.0));
    check_association(pkg.0, db.0, dir_expected);
    let mut view = Owned(0);
    let mut row = Owned(0);
    let query = wide("SELECT `Data` FROM `_Streams` WHERE `Name`='payload.cab'");
    assert_eq!(MsiDatabaseOpenViewW(db.0, query.as_ptr(), &mut view.0), 0);
    assert_eq!(MsiViewExecute(view.0, 0), 0);
    assert_eq!(MsiViewFetch(view.0, &mut row.0), 0);
    let mut cab = vec![];
    loop {
        let mut buf = [0u8; 16384];
        let mut n = buf.len() as u32;
        assert_eq!(MsiRecordReadStream(row.0, 1, buf.as_mut_ptr(), &mut n), 0);
        if n == 0 {
            break;
        }
        cab.extend_from_slice(&buf[..n as usize]);
    }
    let expected = Path::new(env!("SNIPLY_MSI_PATH")).with_file_name("payload.cab");
    assert!(cab == fs::read(expected).unwrap());
    println!("Embedded cabinet: {} bytes, exact match", cab.len());
}
unsafe fn maintenance_lookup(msi: &Path) {
    // Run only the read-only AppSearch action. Never execute the install sequence.
    let mut pkg = Owned(0);
    let path: Vec<_> = msi.as_os_str().encode_wide().chain([0]).collect();
    assert_eq!(
        MsiOpenPackageExW(
            path.as_ptr(),
            MSIOPENPACKAGEFLAGS_IGNOREMACHINESTATE as u32,
            &mut pkg.0
        ),
        0
    );
    for (key, value) in [("Installed", "1"), ("REMOVE", "ALL"), ("INSTALLDIR", "")] {
        assert_eq!(
            MsiSetPropertyW(pkg.0, wide(key).as_ptr(), wide(value).as_ptr()),
            0
        );
    }
    let condition = wide("Installed AND NOT INSTALLDIR");
    assert_eq!(
        MsiEvaluateConditionW(pkg.0, condition.as_ptr()),
        MSICONDITION_TRUE
    );
    assert_eq!(
        MsiDoActionW(pkg.0, wide("AppSearch").as_ptr()),
        0,
        "uninstall directory search"
    );
    assert_eq!(
        MsiSetPropertyW(
            pkg.0,
            wide("INSTALLDIR").as_ptr(),
            wide(r"D:\Мои программы\Sniply").as_ptr()
        ),
        0
    );
    assert_eq!(
        MsiEvaluateConditionW(pkg.0, condition.as_ptr()),
        MSICONDITION_FALSE
    );
}

#[test]
fn offline_cost_and_payload() {
    unsafe {
        let old = MsiSetInternalUI(INSTALLUILEVEL_NONE, null_mut());
        assert_eq!(
            stage_package(|p| {
                maintenance_lookup(p);
                0
            }),
            0
        );
        let custom = std::env::temp_dir()
            .join("Мои программы 2026")
            .join("Sniply");
        for (menu, desktop, dir) in [
            (true, false, location::default_dir()),
            (true, true, custom.clone()),
            (false, true, custom.clone()),
            (false, false, custom),
        ] {
            assert_eq!(
                stage_package(|p| {
                    inspect(p, Shortcuts { menu, desktop }, &dir);
                    0
                }),
                0
            );
        }
        MsiSetInternalUI(old, null_mut());
    }
}
#[test]
fn default_app_checkbox_and_settings_link() {
    use Button::*;
    for (repair, can_import, rows) in [
        (false, false, vec![Folder, StartMenu, Desktop, DefaultApp]),
        (
            false,
            true,
            vec![Folder, StartMenu, Desktop, Import, DefaultApp],
        ),
        (true, true, vec![Folder, DefaultApp]),
    ] {
        let mut v = View {
            repair,
            can_import,
            request_default: true,
            ..Default::default()
        };
        for button in rows {
            if repair && button == Folder {
                continue;
            }
            let a = v.rect(button);
            for x in [a.x + 5, a.x + 119, 419] {
                for y in [a.y + 1, a.y + a.h / 2, a.end().1 - 1] {
                    assert_eq!(v.hit((x, y)), Some(button));
                }
            }
            assert!(a.end().1 < v.rect(Primary).y);
        }
        assert!(!v.default_action());
        assert!(!v.request_default);
        assert!(v.shortcuts.menu && !v.shortcuts.desktop && !v.import);
        v.stage = Stage::Done;
        assert!(!v.pending_choice());
        assert!(!v.choices().contains(&DefaultApp));
        v.stage = Stage::Error(32);
        assert!(!v.default_action());
        assert!(v.request_default);
        for stage in [
            Stage::Ready,
            Stage::Busy,
            Stage::Error(1603),
            Stage::Restart,
        ] {
            v.stage = stage;
            assert!(!v.pending_choice());
        }
        v.stage = Stage::Done;
        assert!(v.pending_choice());
        assert_eq!(v.hit((419, 394)), Some(DefaultApp));
        assert!(v.default_action());
        v.focus = Some(DefaultApp);
        v.update_default(true);
        assert!(!v.pending_choice());
        assert_eq!(v.focus, None);
        assert!(!v.choices().contains(&DefaultApp));
        assert_eq!(v.hit((419, 394)), None);
    }
}
#[test]
fn language_picker_and_controls() {
    start();
    let mut ui = View {
        can_import: true,
        dir: PathBuf::from(r"D:\Мои программы\Sniply"),
        ..Default::default()
    };
    let art = panorama(1.);
    for (index, lang) in i18n::LANGUAGES.iter().enumerate() {
        ui.stage = Stage::Ready;
        ui.languages = true;
        let i = index + 1;
        assert_eq!(
            ui.hit((40 + 222 * (i % 2) as i32, 80 + 35 * (i / 2) as i32)),
            Some(Button::Locale(i))
        );
        assert!(!ui.choices().contains(&Button::Primary));
        ui.choose(i);
        assert_eq!(i18n::strings().native_name, lang.native_name);
        assert_eq!(ui.hit((389, 282)), Some(Button::Folder));
        for stage in [Stage::Ready, Stage::Done, Stage::Error(32), Stage::Busy] {
            ui.stage = stage;
            let img = ui.render(1., &art);
            assert_eq!(img.area(), r(0, 0, WIDTH, HEIGHT));
            assert_eq!(ui.choices().contains(&Button::Open), stage == Stage::Done);
            if stage == Stage::Ready && ["pl", "zh-TW", "de", "bn", "ja"].contains(&lang.code) {
                assert!(img.png(
                    std::env::temp_dir()
                        .join(format!("setup-{}.png", lang.code))
                        .to_str()
                        .unwrap()
                ));
            }
        }
    }
    ui.choose(0);
    assert_eq!(i18n::strings().native_name, i18n::system_name());
    ui.stage = Stage::Ready;
    ui.repair = true;
    assert!(!ui.choices().contains(&Button::Folder));
    assert!(!ui.choices().contains(&Button::StartMenu));
}
#[test]
fn setup_labels_fit_without_losing_letters() {
    start();
    let mut failures = Vec::new();
    for lang in i18n::LANGUAGES {
        i18n::select(lang.code);
        let t = i18n::strings();
        for (text, width, height, em, bold) in [
            (t.setup_default, 206, 32, 14, false),
            (t.setup_confirm, 432, 25, 14, false),
            (t.setup_already, 432, 25, 14, false),
            ("Win + Shift + S", 109, 32, 13, false),
            (t.setup_success, 432, 36, 24, true),
            (t.setup_imported, 432, 25, 14, false),
            (t.folder, 164, 38, 14, true),
            (t.close, 100, 38, 14, true),
            (t.cancel, 100, 38, 14, true),
            (t.setup_launch, 148, 38, 14, true),
            (t.setup_install, 148, 38, 14, true),
            (t.setup_retry, 148, 38, 14, true),
            (t.photo, 152, 48, 15, false),
            (t.video, 152, 48, 15, false),
            (t.native_name, 122, 30, 13, false),
            ("Ctrl + Shift + 2", 208, 48, 14, false),
        ] {
            for k in [1.0f32, 1.25, 1.5, 2.] {
                let h = (height as f32 * k).round() as i32;
                let w = (width as f32 * k).round() as i32;
                let measure = |mw| {
                    crate::typeface::label(r(0, 0, mw, h), text, em as f32 * k, 0xffffffff, 1, bold)
                        .unwrap()
                };
                let (full, _) = measure(1600);
                let (limited, a) = measure(w);
                if limited.pixels != full.pixels
                    || a.y < 0
                    || a.end().1 > h
                    || a.x < 0
                    || a.end().0 > w
                {
                    failures.push(format!(
                        "{} {text:?} at {k}x, need {}px in {w}x{h}, got {a:?}",
                        lang.code, full.w
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
