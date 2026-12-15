use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
include!(concat!(
    env!("OUT_DIR"),
    "/",
    env!("CARGO_BIN_NAME"),
    "-strings.rs"
));
pub const AUTO: &str = "auto";

pub fn locale(code: &str) -> Option<&'static str> {
    if code == AUTO {
        return Some(AUTO);
    }
    LANGUAGES.iter().find(|l| l.code == code).map(|l| l.code)
}
fn index(tag: &str) -> usize {
    let tag = tag.replace('_', "-").to_ascii_lowercase();
    let lookup = |code: &str| {
        LANGUAGES
            .iter()
            .position(|l| l.code.eq_ignore_ascii_case(code))
    };
    let mut parts = tag.split('-');
    let language = parts.next().unwrap_or("");
    let fallback = match language {
        "zh" => match parts.next() {
            Some("hant" | "tw" | "hk" | "mo") => "zh-TW",
            _ => "zh-CN",
        },
        "pt" => "pt-BR",
        _ => "en",
    };
    lookup(&tag)
        .or_else(|| lookup(language))
        .or_else(|| lookup(fallback))
        .unwrap_or_else(|| lookup("en").unwrap())
}
fn system() -> String {
    let mut name = [0u16; 85];
    let len = unsafe {
        LCIDToLocaleName(
            GetUserDefaultUILanguage() as u32,
            name.as_mut_ptr(),
            name.len() as i32,
            0,
        )
    };
    if len > 1 {
        String::from_utf16_lossy(&name[..len as usize - 1])
    } else {
        "en".into()
    }
}

// Worker threads that produce OCR and video errors use the same catalog as the UI.
#[cfg(not(test))]
static CURRENT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(test)]
thread_local! {static CURRENT:std::cell::Cell<usize>=std::cell::Cell::new(index("ru"));}
pub fn system_name() -> &'static str {
    LANGUAGES[index(&system())].native_name
}
pub fn select(code: &str) {
    let i = if code == AUTO {
        index(&system())
    } else {
        index(code)
    };
    #[cfg(not(test))]
    CURRENT.store(i, std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    CURRENT.set(i);
}
pub fn strings() -> &'static Strings {
    #[cfg(not(test))]
    let i = CURRENT.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    let i = CURRENT.get();
    &LANGUAGES[i]
}
macro_rules! tr {
    ($key:ident) => {
        $crate::i18n::strings().$key
    };
    ($key:ident,$arg:expr) => {
        $crate::i18n::strings()
            .$key
            .replace("{value}", &($arg).to_string())
    };
}

#[test]
fn language_matching() {
    assert_eq!(LANGUAGES[index("pl-PL")].code, "pl");
    assert_eq!(LANGUAGES[index("de-AT")].code, "de");
    for (tag, code) in [
        ("zh-HK", "zh-TW"),
        ("zh_TW", "zh-TW"),
        ("zh-Hant-HK", "zh-TW"),
        ("zh-MO", "zh-TW"),
        ("zh-SG", "zh-CN"),
        ("zh-CN", "zh-CN"),
        ("zh-Hans", "zh-CN"),
        ("pt-PT", "pt-BR"),
        ("pt-BR", "pt-BR"),
    ] {
        assert_eq!(LANGUAGES[index(tag)].code, code);
    }
    assert_eq!(LANGUAGES[index("xx")].code, "en");
    for l in LANGUAGES {
        select(l.code);
        assert_eq!(tr!(native_name), l.native_name);
        assert!(tr!(launch, 42).contains("42"));
    }
    select("ru");
}
