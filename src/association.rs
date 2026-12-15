//! Read the effective Windows association without modifying UserChoice.
use crate::draw::wide;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ},
    UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
};

pub fn query(field: ASSOCSTR) -> Option<String> {
    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    let result = unsafe {
        AssocQueryStringW(
            ASSOCF_IS_PROTOCOL | ASSOCF_NOFIXUPS,
            field,
            wide("ms-screenclip").as_ptr(),
            null(),
            buf.as_mut_ptr(),
            &mut len,
        )
    };
    if result != 0 || len < 2 {
        return None;
    }
    String::from_utf16(buf.get(..len as usize - 1)?).ok()
}

fn choice() -> Option<String> {
    let mut buf = [0u16; 256];
    let mut bytes = std::mem::size_of_val(&buf) as u32;
    let status = unsafe {
        RegGetValueW(HKEY_CURRENT_USER,
            wide(r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\ms-screenclip\UserChoice").as_ptr(),
            wide("ProgId").as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr().cast(), &mut bytes)
    };
    if status != 0 {
        return None;
    }
    String::from_utf16(&buf[..buf.iter().position(|&n| n == 0)?]).ok()
}

pub fn is_default() -> bool {
    query(ASSOCSTR_PROGID)
        .or_else(choice)
        .is_some_and(|s| s.eq_ignore_ascii_case("Sniply.ScreenClip"))
}

// Keep the choice in Windows Settings for both Setup and the capture panel.
pub fn open_defaults() -> bool {
    [
        "ms-settings:defaultapps?registeredAppUser=Sniply",
        "ms-settings:defaultapps",
    ]
    .iter()
    .any(|page| unsafe {
        ShellExecuteW(
            null_mut(),
            wide("open").as_ptr(),
            wide(page).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        ) as isize
            > 32
    })
}
