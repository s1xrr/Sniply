//! Only the three published packages with a broken AppSearch need this path.
//! Pass each old product its original INSTALLDIR, even when moving the new
//! version. Windows Installer owns removal, rollback and all cached packages.
use super::*;

const AFFECTED: [&str; 3] = [
    "{22FCA811-D265-4E41-A96D-B5046CC7FE16}", // 0.12.0
    "{23678D34-8E0D-43E5-9A87-7D7ADBB262D0}", // 0.12.1
    "{54413DA4-17F5-4A08-94ED-FE78BFDE6574}", // 0.13.0
];

fn maintenance_args(dir: &Path) -> Option<String> {
    let path = dir.to_str()?;
    if !dir.is_absolute()
        || !dir.file_name()?.eq_ignore_ascii_case("Sniply")
        || path.contains(['"', '\r', '\n', '\0'])
        || dir
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return None;
    }
    Some(format!(r#"INSTALLDIR="{path}" REBOOT=ReallySuppress"#))
}

struct Transaction {
    handle: u32,
    event: HANDLE,
    active: bool,
}
impl Transaction {
    fn begin() -> Result<Self, u32> {
        let mut handle = 0;
        let mut event = null_mut();
        let status = unsafe {
            MsiBeginTransactionW(wide("Sniply upgrade").as_ptr(), 0, &mut handle, &mut event)
        };
        if status != 0 {
            return Err(status);
        }
        Ok(Self {
            handle,
            event,
            active: true,
        })
    }

    fn finish(mut self, status: u32) -> u32 {
        let commit = matches!(status, 0 | 3010);
        let end = unsafe {
            MsiEndTransaction(if commit {
                MSITRANSACTIONSTATE_COMMIT
            } else {
                MSITRANSACTIONSTATE_ROLLBACK
            })
        };
        self.active = false;
        if end != 0 {
            end
        } else {
            status
        }
    }
}
impl Drop for Transaction {
    fn drop(&mut self) {
        unsafe {
            if self.active {
                MsiEndTransaction(MSITRANSACTIONSTATE_ROLLBACK);
            }
            MsiCloseHandle(self.handle);
            if !self.event.is_null() {
                CloseHandle(self.event);
            }
        }
    }
}

fn sequence(
    previous: &[(String, String)],
    mut remove: impl FnMut(&str, &str) -> u32,
    install: impl FnOnce() -> u32,
) -> u32 {
    let mut restart = false;
    for (product, args) in previous {
        match remove(product, args) {
            0 => {}
            3010 => restart = true,
            error => return error,
        }
    }
    match install() {
        0 if restart => 3010,
        result => result,
    }
}

pub fn upgrade(install: impl FnOnce() -> u32) -> u32 {
    let mut previous = Vec::new();
    for product in AFFECTED {
        if unsafe { MsiQueryProductStateW(wide(product).as_ptr()) } != INSTALLSTATE_DEFAULT {
            continue;
        }
        let Some(args) = location::registered(product)
            .as_deref()
            .and_then(maintenance_args)
        else {
            return 267;
        };
        previous.push((product.to_owned(), args));
    }
    if previous.is_empty() {
        return install();
    }
    let transaction = match Transaction::begin() {
        Ok(t) => t,
        Err(e) => return e,
    };
    let status = sequence(
        &previous,
        |product, args| unsafe {
            MsiConfigureProductExW(
                wide(product).as_ptr(),
                INSTALLLEVEL_DEFAULT,
                INSTALLSTATE_ABSENT,
                wide(args).as_ptr(),
            )
        },
        install,
    );
    transaction.finish(status)
}

#[test]
fn old_directory_and_upgrade_order() {
    let dir = Path::new(r"D:\Мои приложения\Sniply");
    let args = maintenance_args(dir).unwrap();
    assert_eq!(
        args,
        r#"INSTALLDIR="D:\Мои приложения\Sniply" REBOOT=ReallySuppress"#
    );
    for invalid in [
        r"D:\",
        r"Sniply",
        r"C:\other",
        r#"D:\a"b\Sniply"#,
        r"C:\a\..\Sniply",
    ] {
        assert!(maintenance_args(Path::new(invalid)).is_none());
    }
    assert!(!AFFECTED.contains(&CODE.trim()));
    let old = vec![(AFFECTED[0].to_owned(), args)];
    assert_eq!(sequence(&old, |_, _| 1603, || panic!("must abort")), 1603);
    assert_eq!(sequence(&old, |_, _| 0, || 1618), 1618);
    assert_eq!(sequence(&old, |_, _| 3010, || 0), 3010);
    assert_eq!(sequence(&[], |_, _| panic!("clean install"), || 0), 0);
}
