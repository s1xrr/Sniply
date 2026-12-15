#![windows_subsystem = "windows"]
#[macro_use]
mod i18n;
mod association;
mod brand;
mod draw;
mod edit;
mod files;
mod icons;
mod keys;
mod model;
mod notice;
mod os;
mod pin;
#[cfg(test)]
mod preview;
mod screenclip;
mod startup;
mod transfer;
mod typeface;
mod ui;
mod video;
fn main() {
    if let Some(request) = screenclip::request(std::env::args_os().skip(1)) {
        unsafe { os::run(request) }
    }
}
