use std::{
    fs,
    io::{self, Write},
    path::Path,
};
use windows_sys::Win32::{Foundation::HWND, UI::Input::KeyboardAndMouse::*};

pub const DELAYS: [u8; 4] = [0, 2, 3, 5];
pub const RETENTION: [u8; 4] = [0, 1, 24, 168];
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Audio {
    pub system: bool,
    pub mic: bool,
}
pub const FRAME_RATES: [u8; 4] = [15, 24, 30, 60];
const DEFAULT_FPS: u8 = 30;
pub const MODS: [(u32, &str); 4] = [
    (MOD_WIN, "Win"),
    (MOD_CONTROL, "Ctrl"),
    (MOD_ALT, "Alt"),
    (MOD_SHIFT, "Shift"),
];
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Chord(pub u32, pub u32);
pub const SYSTEM_SNIP: Chord = Chord(MOD_WIN | MOD_SHIFT, 0x53);
const MODIFIERS: u32 = MOD_CONTROL | MOD_SHIFT;
pub const DEFAULTS: [Chord; 4] = [
    Chord(MODIFIERS, 49),
    Chord(MODIFIERS, 50),
    Chord(MODIFIERS, 51),
    Chord(MODIFIERS, 52),
];
impl Chord {
    pub const OFF: Self = Self(0, 0);
    pub fn accepts(vk: u32) -> bool {
        matches!(vk,48..=57|65..=90|112..=122)
    }
    pub fn valid(self) -> bool {
        self.0 & !15 == 0
            && Self::accepts(self.1)
            && (self.1 >= 112 || self.0 & (MOD_WIN | MOD_CONTROL | MOD_ALT) != 0)
    }
    pub fn label(self) -> String {
        if self == Self::OFF {
            return tr!(no_shortcut).into();
        }
        let mut keys = String::new();
        for (m, name) in MODS {
            if self.0 & m != 0 {
                keys.push_str(name);
                keys.push_str(" + ")
            }
        }
        if self.1 >= 112 {
            keys.push_str(&format!("F{}", self.1 - 111))
        } else {
            keys.push(self.1 as u8 as char)
        }
        keys
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Preferences {
    pub keys: [Chord; 4],
    pub manual_photo: bool,
    pub delay: u8,
    pub fps: u8,
    pub keep_hours: u8,
    pub editing: bool,
    pub audio: Audio,
    pub notifications: bool,
    pub language: &'static str,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            keys: DEFAULTS,
            manual_photo: false,
            delay: 3,
            fps: DEFAULT_FPS,
            keep_hours: 24,
            editing: true,
            audio: Default::default(),
            notifications: true,
            language: crate::i18n::AUTO,
        }
    }
}
impl Preferences {
    // Keep auto mode in the file. Windows' current association is session state.
    pub fn binding(&self, i: usize, system: bool) -> Chord {
        if i == 0 && system && !self.manual_photo && self.keys[0] == DEFAULTS[0] {
            Chord::OFF
        } else {
            self.keys[i]
        }
    }
    pub fn primary(&self, system: bool) -> Chord {
        if system {
            SYSTEM_SNIP
        } else {
            self.keys[0]
        }
    }
    pub fn changed(
        &self,
        i: usize,
        key: Chord,
        reset: bool,
        system: bool,
    ) -> Result<Self, &'static str> {
        let mut next = self.clone();
        let key = if reset && i == 0 && system && self.keys[1..].contains(&DEFAULTS[0]) {
            Chord::OFF
        } else {
            key
        };
        if i == 0 {
            next.manual_photo = !reset && key == DEFAULTS[0];
        }
        // A dormant automatic binding may be reused by another action.
        if i != 0 && key == DEFAULTS[0] && self.binding(0, system) == Chord::OFF {
            next.keys[0] = Chord::OFF;
        }
        next.check(i, key)?;
        next.keys[i] = key;
        Ok(next)
    }
    pub fn check(&self, i: usize, k: Chord) -> Result<(), &'static str> {
        if k == Chord::OFF {
            return Ok(());
        }
        if k == SYSTEM_SNIP {
            return Err(tr!(reserved));
        }
        if !k.valid() {
            return Err(tr!(needs_mod));
        }
        if self
            .keys
            .iter()
            .enumerate()
            .any(|(j, &other)| i != j && other == k)
        {
            return Err(tr!(key_in_use));
        }
        Ok(())
    }
    pub(crate) fn encode(&self) -> String {
        let mut s = format!("delay={}\n", self.delay);
        for k in self.keys {
            s.push_str(&format!("key={} {}\n", k.0, k.1));
        }
        s.push_str(&format!("keep_hours={}\n", self.keep_hours));
        s.push_str(&format!(
            "notifications={}\nlanguage={}\nfps={}\n",
            self.notifications, self.language, self.fps
        ));
        s.push_str(&format!(
            "editing={}\nsystem_audio={}\nmicrophone={}\n",
            self.editing, self.audio.system, self.audio.mic
        ));
        if self.manual_photo {
            s.push_str("manual_photo=true\n");
        }
        s
    }
    pub(crate) fn parse(s: &str) -> Option<Self> {
        let mut lines = s.lines();
        let delay = lines.next()?.strip_prefix("delay=")?.parse().ok()?;
        if !DELAYS.contains(&delay) {
            return None;
        }
        let mut keys = DEFAULTS;
        for key in &mut keys {
            let (m, k) = lines.next()?.strip_prefix("key=")?.split_once(' ')?;
            *key = Chord(m.parse().ok()?, k.parse().ok()?);
        }
        // Retire the old screenshot shortcut even with a reused settings file.
        if keys[0] == SYSTEM_SNIP {
            if let Some(i) = keys.iter().position(|k| *k == DEFAULTS[0]) {
                keys[i] = DEFAULTS[1..].iter().copied().find(|k| !keys.contains(k))?;
            }
            keys[0] = DEFAULTS[0];
        }
        // 0.4.0 had no retention line.
        let keep_hours = match lines.next() {
            None => 24,
            Some(line) => line.strip_prefix("keep_hours=")?.parse().ok()?,
        };
        if !RETENTION.contains(&keep_hours) {
            return None;
        }
        let mut notifications = true;
        let mut fps = DEFAULT_FPS;
        let mut language = crate::i18n::AUTO;
        let mut editing = true;
        let mut manual_photo = false;
        let mut audio = Audio::default();
        for line in lines {
            if line == "manual_photo=true" {
                manual_photo = keys[0] == DEFAULTS[0];
            }
            if let Some(v) = line.strip_prefix("editing=") {
                editing = v.parse().unwrap_or(true);
            }
            if let Some(v) = line.strip_prefix("system_audio=") {
                audio.system = v == "true";
            }
            if let Some(v) = line.strip_prefix("microphone=") {
                audio.mic = v == "true";
            }
            if let Some(value) = line.strip_prefix("fps=") {
                fps = value
                    .parse()
                    .ok()
                    .filter(|n| FRAME_RATES.contains(n))
                    .unwrap_or(DEFAULT_FPS);
            }
            if let Some(value) = line.strip_prefix("notifications=") {
                notifications = value.parse().unwrap_or(true)
            }
            if let Some(value) = line.strip_prefix("language=") {
                language = crate::i18n::locale(value).unwrap_or(crate::i18n::AUTO)
            }
        }
        let prefs = Self {
            manual_photo,
            editing,
            audio,
            fps,
            notifications,
            language,
            keys,
            delay,
            keep_hours,
        };
        for (i, k) in keys.into_iter().enumerate() {
            prefs.check(i, k).ok()?
        }
        Some(prefs)
    }
    pub fn load() -> Self {
        std::env::current_exe()
            .map(|exe| Self::load_from(&exe))
            .unwrap_or_default()
    }

    fn load_from(exe: &Path) -> Self {
        let path = exe.with_file_name("Sniply.settings");
        let (mut prefs, legacy) = match fs::read_to_string(&path) {
            Ok(raw) => {
                let Some(prefs) = Self::parse(&raw) else {
                    return Self::default();
                };
                if raw.lines().any(|s| s.starts_with("editing=")) {
                    return prefs;
                }
                (prefs, path.clone())
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let specific = exe.with_extension("settings");
                let mut versions = Vec::new();
                if let Some(dir) = exe.parent().and_then(|p| fs::read_dir(p).ok()) {
                    for entry in dir.flatten() {
                        // Older releases sometimes wrote only the pencil switch.
                        let mut file = entry.path();
                        if file.extension().is_some_and(|ext| ext == "editing") {
                            file.set_extension("settings");
                        }
                        if let Some(version) = legacy_version(&file) {
                            versions.push((version, file));
                        }
                    }
                }
                versions.sort_unstable_by_key(|v| std::cmp::Reverse(v.0));
                versions.dedup();
                std::iter::once(specific)
                    .chain(versions.into_iter().map(|(_, p)| p))
                    .find_map(|file| {
                        let prefs = match fs::read_to_string(&file) {
                            Ok(raw) => Self::parse(&raw)?,
                            Err(e)
                                if e.kind() == io::ErrorKind::NotFound
                                    && file.with_extension("editing").is_file() =>
                            {
                                Self::default()
                            }
                            Err(_) => return None,
                        };
                        Some((prefs, file))
                    })
                    .unwrap_or_else(|| (Self::default(), exe.to_owned()))
            }
            Err(_) => return Self::default(),
        };
        if let Ok(value) = fs::read_to_string(legacy.with_extension("editing")) {
            prefs.editing = value.trim() != "off";
        }
        // Never remove old versioned files. A read-only folder still works in memory.
        let _ = prefs.write_to(&path);
        prefs
    }
    fn write_to(&self, path: &Path) -> io::Result<()> {
        let tmp = path.with_extension(format!("settings.{}.tmp", std::process::id()));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        let result = (|| {
            file.write_all(self.encode().as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
    pub fn save(&self) -> bool {
        cfg!(test)
            || std::env::current_exe().is_ok_and(|exe| {
                self.write_to(&exe.with_file_name("Sniply.settings"))
                    .is_ok()
            })
    }
}
fn legacy_version(path: &Path) -> Option<[u32; 3]> {
    let mut parts = path
        .file_name()?
        .to_str()?
        .strip_prefix("Sniply-")?
        .strip_suffix(".settings")?
        .split('.');
    let result = [
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ];
    parts.next().is_none().then_some(result)
}

#[derive(Default)]
pub struct Bindings {
    pub ids: [i32; 4],
}
impl Bindings {
    pub unsafe fn bind(&mut self, hwnd: HWND, i: usize, k: Chord) -> bool {
        let old = self.ids[i];
        if k == Chord::OFF {
            if old != 0 && !cfg!(test) && UnregisterHotKey(hwnd, old) == 0 {
                return false;
            }
            self.ids[i] = 0;
            return true;
        }
        if k == SYSTEM_SNIP || !k.valid() {
            return false;
        }
        // Acquire the replacement before releasing the old shortcut.
        let first = i as i32 + 1;
        let id = if old == first { first + 4 } else { first };
        if !cfg!(test) && RegisterHotKey(hwnd, id, k.0 | MOD_NOREPEAT, k.1) == 0 {
            return false;
        }
        if old != 0 && !cfg!(test) && UnregisterHotKey(hwnd, old) == 0 {
            UnregisterHotKey(hwnd, id);
            return false;
        }
        self.ids[i] = id;
        true
    }
    pub unsafe fn release(&mut self, hwnd: HWND) {
        for id in self.ids {
            if id != 0 && !cfg!(test) {
                UnregisterHotKey(hwnd, id);
            }
        }
        self.ids = [0; 4];
    }
}
#[test]
fn primary_follows_windows_without_registering_it() {
    let prefs = Preferences::default();
    assert_eq!(prefs.binding(0, false), DEFAULTS[0]);
    assert_eq!(prefs.binding(0, true), Chord::OFF);
    assert_eq!(prefs.primary(true), SYSTEM_SNIP);
    for (i, key) in DEFAULTS.into_iter().enumerate().skip(1) {
        assert_eq!(prefs.binding(i, true), key);
    }
    let reassign = prefs.changed(1, DEFAULTS[0], false, true).unwrap();
    let saved = Preferences::parse(&reassign.encode()).unwrap();
    assert_eq!(saved.binding(1, true), DEFAULTS[0]);
    assert_eq!(saved.binding(0, false), Chord::OFF);
    assert_eq!(
        saved
            .changed(0, DEFAULTS[0], true, true)
            .unwrap()
            .binding(0, true),
        Chord::OFF
    );
    let explicit = prefs.changed(0, DEFAULTS[0], false, true).unwrap();
    let restored = Preferences::parse(&explicit.encode()).unwrap();
    assert_eq!(restored.binding(0, true), DEFAULTS[0]);
    let auto = restored.changed(0, DEFAULTS[0], true, true).unwrap();
    assert_eq!(auto.binding(0, true), Chord::OFF);
    assert_eq!(auto.binding(0, false), DEFAULTS[0]);
}
#[test]
fn clearing_survives_restart_and_custom_bindings_stay_custom() {
    let mut prefs = Preferences::default();
    for i in 0..4 {
        prefs = prefs.changed(i, Chord::OFF, false, false).unwrap();
    }
    let restored = Preferences::parse(&prefs.encode()).unwrap();
    assert_eq!(restored.keys, [Chord::OFF; 4]);
    assert_eq!(restored.primary(false), Chord::OFF);
    assert_eq!(restored.primary(true), SYSTEM_SNIP);
    let custom = Chord(MOD_CONTROL | MOD_ALT, 0x52);
    let edited = restored.changed(0, custom, false, true).unwrap();
    assert_eq!(edited.binding(0, true), custom);
    assert_eq!(edited.binding(0, false), custom);
    assert!(edited.changed(3, custom, false, true).is_err());
    assert!(edited.changed(0, SYSTEM_SNIP, false, true).is_err());
}
#[test]
fn old_photo_binding_returns_to_ctrl_shift_1() {
    let mut previous = Preferences {
        delay: 5,
        keep_hours: 168,
        ..Preferences::default()
    };
    previous.keys[0] = SYSTEM_SNIP;
    previous.keys[2] = Chord(0, 118);
    let restored = Preferences::parse(&previous.encode()).unwrap();
    assert_eq!(restored.keys[0], DEFAULTS[0]);
    assert!(restored.check(0, SYSTEM_SNIP).is_err());
    assert_eq!(restored.keys[2], previous.keys[2]);
    assert_eq!((restored.delay, restored.keep_hours), (5, 168));
    previous.keys[1] = DEFAULTS[0];
    let migrated = Preferences::parse(&previous.encode()).unwrap();
    assert_eq!(migrated.keys[0], DEFAULTS[0]);
    assert_eq!(migrated.keys[1], DEFAULTS[1]);
}
#[test]
fn shortcuts_roundtrip() {
    let mut p = Preferences::default();
    assert_eq!(p.keys[0].label(), "Ctrl + Shift + 1");
    assert_eq!(p.keys[1].label(), "Ctrl + Shift + 2");
    assert!(p.check(0, p.keys[2]).is_err());
    assert!(p.check(0, Chord(0, 65)).is_err());
    assert!(p.check(0, Chord(MOD_SHIFT, 67)).is_err());
    assert!(p.check(0, Chord(6, 123)).is_err());
    p.keys[0] = Chord(0, 119);
    assert_eq!(p.keys[0].label(), "F8");
    for d in DELAYS {
        p.delay = d;
        assert_eq!(Preferences::parse(&p.encode()), Some(p.clone()))
    }
    let old = p.encode().split("keep_hours=").next().unwrap().to_owned();
    assert_eq!(Preferences::parse(&old), Some(p.clone()));
    for h in RETENTION {
        p.keep_hours = h;
        assert_eq!(Preferences::parse(&p.encode()), Some(p.clone()));
    }
    assert!(Preferences::parse("delay=9").is_none());
    p.keys[1] = p.keys[0];
    assert!(Preferences::parse(&p.encode()).is_none());
}
#[test]
fn frame_rate_preferences() {
    let mut prefs = Preferences {
        notifications: false,
        language: "fr",
        ..Preferences::default()
    };
    let old = prefs.encode().split("fps=").next().unwrap().to_string();
    for suffix in ["", "fps=0", "fps=61", "fps=abc"] {
        assert_eq!(
            Preferences::parse(&format!("{old}{suffix}")),
            Some(prefs.clone())
        );
    }
    for fps in FRAME_RATES {
        prefs.fps = fps;
        assert_eq!(Preferences::parse(&prefs.encode()), Some(prefs.clone()));
    }
}
#[test]
fn language_and_silence_persist() {
    let mut prefs = Preferences {
        notifications: false,
        delay: 5,
        keep_hours: 168,
        ..Preferences::default()
    };
    for catalog in crate::i18n::LANGUAGES {
        prefs.language = catalog.code;
        assert_eq!(Preferences::parse(&prefs.encode()), Some(prefs.clone()));
    }
    let old = prefs
        .encode()
        .split("notifications=")
        .next()
        .unwrap()
        .to_string();
    let p = Preferences::parse(&old).unwrap();
    assert!(p.notifications);
    assert_eq!(p.language, crate::i18n::AUTO);
    assert_eq!((p.keep_hours, p.delay), (168, 5));
    let p = Preferences::parse(&(old + "notifications=false\nlanguage=xx\n")).unwrap();
    assert!(!p.notifications);
    assert_eq!(p.language, crate::i18n::AUTO);
}

#[test]
fn portable_upgrade_and_relaunch() {
    let dir = std::env::temp_dir().join(format!(
        "sniply-migration-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let stable = dir.join("Sniply.settings");
    let old = dir.join("Sniply-0.9.0.settings");
    let pencil = old.with_extension("editing");
    fs::write(&pencil, "off").unwrap();
    assert!(!Preferences::load_from(&dir.join("Sniply-0.10.0.exe")).editing);
    fs::remove_file(&stable).unwrap();
    let raw="delay=3\nkey=6 49\nkey=6 50\nkey=6 51\nkey=6 52\nkeep_hours=24\nnotifications=false\nlanguage=auto\nfps=30\n";
    fs::write(&old, raw).unwrap();
    fs::write(&pencil, "off\r\n").unwrap();
    fs::write(
        dir.join("Sniply-0.8.1.settings"),
        Preferences::default().encode(),
    )
    .unwrap();
    fs::write(dir.join("Sniply-0.9.1.settings"), "corrupt").unwrap();
    let mut prefs = Preferences::load_from(&dir.join("Sniply-0.10.0.exe"));
    let expected = Preferences {
        editing: false,
        notifications: false,
        ..Default::default()
    };
    assert_eq!(prefs, expected);
    assert_eq!(fs::read_to_string(&stable).unwrap(), prefs.encode());
    assert_eq!(fs::read_to_string(&old).unwrap(), raw);
    assert_eq!(fs::read_to_string(&pencil).unwrap(), "off\r\n");
    prefs.editing = true;
    prefs.audio.system = true;
    prefs.audio.mic = true;
    prefs.fps = 60;
    prefs.keys[2] = Chord(0, 118);
    prefs.write_to(&stable).unwrap();
    assert_eq!(Preferences::load_from(&dir.join("Sniply-1.0.0.exe")), prefs);
    assert!(!dir.join("Sniply-1.0.0.editing").exists());
    // Old builds named simply Sniply.exe used this same settings path.
    fs::write(&stable, raw).unwrap();
    fs::write(stable.with_extension("editing"), "off").unwrap();
    assert_eq!(Preferences::load_from(&dir.join("Sniply.exe")), expected);
    fs::write(stable.with_extension("editing"), "on").unwrap();
    assert_eq!(Preferences::load_from(&dir.join("Sniply.exe")), expected);
    fs::remove_dir_all(dir).unwrap();
}
