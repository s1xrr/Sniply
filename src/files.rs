//! Save suggestions and retention of disposable recording files only.
use std::{
    cell::RefCell,
    collections::HashSet,
    fs::{self, OpenOptions},
    io,
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    ptr::null_mut,
    time::{Duration, SystemTime},
};
use windows_sys::Win32::{
    Foundation::SYSTEMTIME,
    Storage::FileSystem::{
        FileDispositionInfo, SetFileInformationByHandle, DELETE, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_DISPOSITION_INFO, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    },
    System::{DataExchange::*, SystemInformation::GetLocalTime},
    UI::Shell::DragQueryFileW,
};

pub use crate::keys::RETENTION;
const TEMP_PREFIX: &str = "Sniply-Clip-";
fn folder() -> PathBuf {
    std::env::temp_dir().join("Sniply")
}
fn stamp(t: SYSTEMTIME) -> String {
    format!(
        "{:04}-{:02}-{:02}_{:02}-{:02}-{:02}-{:03}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    )
}
fn local_stamp() -> String {
    let mut time = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut time) };
    stamp(time)
}
#[derive(Default)]
struct Sequence {
    last: String,
    n: u32,
}
impl Sequence {
    fn next(&mut self, time: String, movie: bool) -> String {
        if self.last == time {
            self.n += 1
        } else {
            self.last = time;
            self.n = 0
        }
        let (kind, ext) = if movie {
            ("Video", "mp4")
        } else {
            ("Shot", "png")
        };
        let suffix = if self.n == 0 {
            String::new()
        } else {
            format!("-{}", self.n)
        };
        format!("Sniply-{kind}-{}{suffix}.{ext}", self.last)
    }
}
pub fn suggestion(movie: bool) -> String {
    thread_local! {static COUNTER:RefCell<Sequence>=RefCell::new(Sequence::default());}
    COUNTER.with(|c| c.borrow_mut().next(local_stamp(), movie))
}

fn regular(md: &fs::Metadata) -> bool {
    md.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
}
pub fn temporary() -> io::Result<String> {
    let dir = folder();
    fs::create_dir_all(&dir)?;
    if !regular(&fs::symlink_metadata(&dir)?) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let path = dir.join(format!("{TEMP_PREFIX}{}.mp4", local_stamp()));
    if path.try_exists()? {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    path.into_os_string()
        .into_string()
        .map_err(|_| io::ErrorKind::InvalidData.into())
}

// Only the new, reserved cache namespace is eligible. No legacy or exported names.
fn managed(name: &str) -> bool {
    let Some(body) = name
        .strip_prefix(TEMP_PREFIX)
        .and_then(|n| n.strip_suffix(".mp4"))
    else {
        return false;
    };
    let template = b"0000-00-00_00-00-00-000";
    body.len() == template.len()
        && body.bytes().zip(template).all(|(c, &p)| {
            if p == b'0' {
                c.is_ascii_digit()
            } else {
                c == p
            }
        })
}
pub fn reserved(path: &Path) -> bool {
    path.file_name()
        .and_then(|s| s.to_str())
        .is_some_and(managed)
        && path
            .parent()
            .and_then(|dir| dir.canonicalize().ok())
            .is_some_and(|p| folder().canonicalize().is_ok_and(|f| p == f))
}

// Read only file-drop names. Skip this pass if the clipboard is busy or changes.
fn clipboard_files() -> Option<(u32, HashSet<String>)> {
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return None;
        }
        struct Close;
        impl Drop for Close {
            fn drop(&mut self) {
                unsafe {
                    CloseClipboard();
                }
            }
        }
        let _close = Close;
        let mut protected = HashSet::new();
        const CF_HDROP: u32 = 15;
        if IsClipboardFormatAvailable(CF_HDROP) != 0 {
            let drop = GetClipboardData(CF_HDROP);
            if drop.is_null() {
                return None;
            }
            let count = DragQueryFileW(drop, u32::MAX, null_mut(), 0);
            if !(1..=4096).contains(&count) {
                return None;
            }
            for i in 0..count {
                let len = DragQueryFileW(drop, i, null_mut(), 0);
                if !(1..=32767).contains(&len) {
                    return None;
                }
                let mut buf = vec![0; len as usize + 1];
                if DragQueryFileW(drop, i, buf.as_mut_ptr(), len + 1) != len {
                    return None;
                }
                let path = String::from_utf16(&buf[..len as usize]).ok()?;
                protected.insert(Path::new(&path).file_name()?.to_str()?.to_ascii_lowercase());
            }
        }
        let seq = GetClipboardSequenceNumber();
        (seq != 0).then_some((seq, protected))
    }
}
fn expired(md: &fs::Metadata, now: SystemTime, age: Duration) -> bool {
    md.is_file()
        && regular(md)
        && !md.permissions().readonly()
        && md
            .modified()
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|dt| dt >= age)
}
fn clean(
    dir: &Path,
    hours: u8,
    now: SystemTime,
    active: Option<&str>,
    snapshot: impl FnOnce() -> Option<(u32, HashSet<String>)>,
    sequence: impl Fn() -> u32,
) {
    if hours == 0
        || !RETENTION.contains(&hours)
        || !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && regular(&m))
    {
        return;
    }
    let Ok(items) = fs::read_dir(dir) else { return };
    let age = Duration::from_secs(u64::from(hours) * 3600);
    let active = active.and_then(|s| Path::new(s).file_name()?.to_str());
    let mut candidates = items
        .flatten()
        .filter(|item| {
            let name = item.file_name();
            let Some(name) = name.to_str() else {
                return false;
            };
            managed(name)
                && Some(name) != active
                && item.metadata().is_ok_and(|md| expired(&md, now, age))
        })
        .peekable();
    if candidates.peek().is_none() {
        return;
    }
    let Some((seq, protected)) = snapshot() else {
        return;
    };
    for item in candidates {
        if protected.contains(&item.file_name().to_string_lossy().to_ascii_lowercase()) {
            continue;
        }
        // Open exclusively and validate the same object we delete. Busy files wait for the next pass.
        let Ok(file) = OpenOptions::new()
            .access_mode(DELETE | FILE_READ_ATTRIBUTES)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(item.path())
        else {
            continue;
        };
        if !file.metadata().is_ok_and(|m| expired(&m, now, age)) {
            continue;
        }
        if sequence() != seq {
            return;
        }
        let info = FILE_DISPOSITION_INFO { DeleteFile: true };
        unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileDispositionInfo,
                (&info as *const FILE_DISPOSITION_INFO).cast(),
                std::mem::size_of_val(&info) as u32,
            );
        }
    }
}
pub fn schedule(hours: u8, active: Option<String>) {
    if hours == 0 || cfg!(test) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("Sniply cache".into())
        .spawn(move || {
            clean(
                &folder(),
                hours,
                SystemTime::now(),
                active.as_deref(),
                clipboard_files,
                || unsafe { GetClipboardSequenceNumber() },
            );
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unique_names() {
        let t = SYSTEMTIME {
            wYear: 2026,
            wMonth: 12,
            wDay: 15,
            wHour: 8,
            wMinute: 4,
            wSecond: 3,
            wMilliseconds: 7,
            ..Default::default()
        };
        let mut seq = Sequence::default();
        assert_eq!(
            seq.next(stamp(t), false),
            "Sniply-Shot-2026-12-15_08-04-03-007.png"
        );
        assert_eq!(
            seq.next(stamp(t), false),
            "Sniply-Shot-2026-12-15_08-04-03-007-1.png"
        );
        let v = Sequence::default().next(stamp(t), true);
        assert_eq!(v, "Sniply-Video-2026-12-15_08-04-03-007.mp4");
        assert!(!managed(&v));
        assert!(managed(&format!("{TEMP_PREFIX}{}.mp4", stamp(t))));
        assert!(!managed("Sniply-179734127532974300.mp4"));
        assert!(!managed("Sniply-Clip-2026-12-15_08-04-03-007 (2).mp4"));
    }
    #[test]
    fn isolated_cleanup() {
        let dir = std::env::temp_dir().join(format!(
            "retention-test-{}-{}",
            std::process::id(),
            local_stamp()
        ));
        fs::create_dir(&dir).unwrap();
        let now = SystemTime::now();
        let create = |s: &str, hours: u64| {
            let p = dir.join(s);
            let f = fs::File::create_new(&p).unwrap();
            f.set_modified(now - Duration::from_secs(hours * 3600))
                .unwrap();
            p
        };
        let old = create("Sniply-Clip-2026-01-01_12-00-00-001.mp4", 25);
        let fresh = create("Sniply-Clip-2026-01-01_12-00-00-002.mp4", 23);
        let clip = create("Sniply-Clip-2026-01-01_12-00-00-003.mp4", 26);
        let active = create("Sniply-Clip-2026-01-01_12-00-00-004.mp4", 26);
        let locked = create("Sniply-Clip-2026-01-01_12-00-00-005.mp4", 30);
        let saved = create("Sniply-Video-2026-01-01_12-00-00-006.mp4", 30);
        let other = create("other.mp4", 35);
        let lock = fs::File::open(&locked).unwrap();
        let snapshot = || {
            Some((
                1,
                HashSet::from([clip
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .to_ascii_lowercase()]),
            ))
        };
        clean(&dir, 0, now, None, snapshot, || 1);
        clean(&dir, 24, now, None, || None, || 1);
        clean(&dir, 24, now, None, snapshot, || 2);
        clean(&dir, 168, now, None, snapshot, || 1);
        assert!(old.exists());
        clean(&dir, 24, now, active.to_str(), snapshot, || 1);
        assert!(!old.exists());
        drop(lock);
        for p in [fresh, clip, active, locked, saved, other] {
            assert!(p.exists());
            fs::remove_file(p).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
}
