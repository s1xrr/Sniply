# <img src="docs/icon.png" width="40" height="40" alt=""> Sniply

[Русский](README.ru.md) · [Translations](TRANSLATING.md) · [GPLv3](LICENSE)

Created by **[s1xrr](https://github.com/s1xrr)** · [Official repository](https://github.com/s1xrr/Sniply) · Version **1.0.0**

Sniply is a screenshot and screen recording tool for Windows 11 x64, written in Rust. Press **Win + Shift + S** when Sniply is your default capture app, or **Ctrl + Shift + 1** on a fresh install. Use the pencil button to choose between copying immediately and editing first.

![Editing a screenshot in place](docs/capture.png)

## Install or run portable

- **Installer** — [Download Sniply-1.0.0-Setup.exe](https://github.com/s1xrr/Sniply/releases/download/v1.0.0/Sniply-1.0.0-Setup.exe) and run it. Setup uses your Windows display language. Select the globe to choose one of 23 languages.
- **Location** — the default is `%LOCALAPPDATA%\Programs\Sniply`. Choose **Change** to select a writable parent folder. Selecting `D:\Apps` installs the app to `D:\Apps\Sniply`. A directory already named Sniply is used directly. A repair keeps the installed location.
- **Shortcuts** — the Start menu shortcut defaults to on and the desktop shortcut defaults to off. Choose either, both or neither. Select **Install**. After installation, you can open the installation folder or launch Sniply.
- **Portable** — [Download Sniply-1.0.0.exe](https://github.com/s1xrr/Sniply/releases/download/v1.0.0/Sniply-1.0.0.exe) and run it from a writable folder.
- **Moving from portable** — place the installer beside your `Sniply.settings` and enable **Import portable settings**. The option appears only when the file is readable and the destination has no settings. The original stays in place. If you enabled startup for a portable copy, turn it off there and enable it in the installed copy if desired.
- **Removal** — quit the app, disable startup first if enabled, and use Windows Settings → Apps → Installed apps → Sniply. Personal settings and saved captures are kept.

![Sniply Setup](docs/setup-en.png)

## Quick start

1. Launch Sniply from a shortcut or open the EXE directly. The app waits in the background without a tray icon or a permanent window.
2. Open the capture panel. Open the gear menu to change the language, turn off notifications, customize shortcuts or enable startup at sign-in.
3. Drag to capture. With editing enabled, annotate the selection and press **Enter** to copy it, **Ctrl + S** to save a PNG or click the **pin** to keep it visible. Cancelling the selection discards unfinished edits.
4. To quit, open the gear menu and choose **Quit Sniply**. If a shortcut is busy, launch the same EXE again to open the panel.

| Default shortcut | Action |
| --- | --- |
| Win + Shift + S or Ctrl + Shift + 1 | Screenshot and settings |
| Ctrl + Shift + 2 | Select a video region, cancel the countdown or stop recording |
| Ctrl + Shift + 3 | Pick a color. Left-click copies HEX and right-click copies RGB |
| Ctrl + Shift + 4 | Extract text from a region using Windows OCR |

## Keyboard shortcuts

Open **Settings → Shortcuts**, click a field and press the entire combination. Use A–Z or 0–9 with Ctrl, Alt or Win, or press F1–F11. Valid combinations are saved immediately. Esc cancels input. Click × or press Backspace or Delete while recording a shortcut to clear it. The circular arrow resets that action. If you clear every shortcut, open the running EXE again to access settings.

![Keyboard shortcuts](docs/keys.png)

## Choose Sniply for Windows screen capture (experimental)

Setup registers Sniply as an available `ms-screenclip` handler for the current user. The portable EXE alone does not register it. The choice stays with you.

**Make Sniply the default** is checked initially. After successful installation, Setup opens Windows Settings unless Sniply is already the default. Choose **MS-SCREENCLIP → Sniply → Set default** to confirm. Clear the checkbox to skip opening Settings and leave your current choice alone. To reopen Settings from the completion screen, click **MS-SCREENCLIP → Sniply**.

You can change your choice later in Sniply.

1. Press **Settings → Default capture app**. The capture overlay closes and Windows Settings opens. If needed, search for Sniply under **Apps → Default apps**.
2. Select **MS-SCREENCLIP → Sniply → Set default**. Leave **MS-SCREENSKETCH** unchanged.
3. Test **Win + Shift + S**. You can also press **Win + R** and enter `ms-screenclip://?source=HotKey` to test the association independently. Some Windows builds handle shortcuts separately. When Sniply handles **MS-SCREENCLIP**, it releases the automatic **Ctrl + Shift + 1** shortcut. The screenshot field lets you add an optional shortcut. When you switch back to Snipping Tool, the automatic shortcut returns unless cleared or reassigned.

Sniply accepts interactive image, video and text requests. Video opens the selection tool and waits for Start. Windows can launch a brief second process to pass the requested tool to the existing instance. Active selections and recordings are preserved. Sniply does not implement Windows discovery or return captures to other apps via callback URLs. If you rely on those integrations, keep Snipping Tool as the default. To switch back, choose Snipping Tool for **MS-SCREENCLIP** before uninstalling. Setup removes Sniply’s registration on uninstall.

## Language and notifications

Open **Settings → Language** to switch between [23 interface languages](locales) without restarting. **System default** follows the Windows display language and falls back to English. Sniply supports both Simplified and Traditional Chinese. Portuguese defaults to Brazilian Portuguese. System dialogs and OCR language support depend on Windows.

Turn off **Notifications** to hide startup, copy and save popups. Clipboard actions still work. You can save the latest screenshot or available video in the current session from Settings. Capture guidance, recording controls and inline errors remain visible.

![Settings with notifications off](docs/settings.png)

## Editing

Edit directly on the selected region. The screenshot notification offers **Save** for ten seconds. You can also save the most recent PNG from Settings.

On multiple displays, the capture toolbar opens on the monitor under the pointer. The editing controls and menus stay on the display where the selection starts. You can drag across the boundary to capture both displays in one image. If space is limited below the toolbar, the palette opens above it.

Choose a capture shape such as a rectangle, circle, freeform outline, window or monitor. PNG export preserves transparency outside the shape. Use the color button or right-click a drawing tool to adjust color, transparency and stroke width. Custom colors accept RGB sliders or six HEX digits.

Press **M** or hold **Ctrl** and click a mark. Drag it to move it, drag either end of an arrow to change its direction and length, or resize a shape using its handles. **Delete** removes the selection. **Ctrl + Z** and **Ctrl + Y** undo and redo changes. PNG export flattens the annotations.

## Pinned screenshots

Enable the pencil, select a region and click the pin beside Save. The annotated image stays above normal windows without a frame. You can keep multiple images open. Click a pin to focus it before using the keyboard.

| Action | Control |
| --- | --- |
| Move | Drag with the left mouse button |
| Zoom around the pointer | Mouse wheel |
| Adjust opacity from 10% to 100% | Ctrl + mouse wheel |
| Copy or save at original resolution | Ctrl + C or Ctrl + S |
| Close one pin | Double-click or press Esc |

Pinning keeps the flattened image in memory. It leaves the clipboard unchanged. Zoom and opacity affect the preview only. Save any pins you need before closing them or quitting Sniply.

## Recording and local files

- Choose **15, 24, 30 or 60 FPS** in Settings or use the FPS button beside **Record** after selecting a region. The default is 30 FPS. Sniply remembers the selection. Actual frame rates can be lower under load.
- Select an area of at least 64 × 64 pixels and press **Record**. You can disable the three-second countdown or set it to two or five seconds. Microphone and system audio default to off. Sniply remembers both switches between launches. Recording begins only after the countdown.
- Sniply uses Media Foundation to create H.264 MP4 files and places a file reference on the clipboard. Paste into an app that accepts files. Use **Save last video** for a permanent copy.
- Temporary videos are stored under `%TEMP%\Sniply`. By default, Sniply checks at startup and hourly for temporary `Sniply-Clip-…mp4` recordings older than 24 hours. You can choose one hour, seven days or turn cleanup off. The check skips busy files, the current session's active video and files in the current clipboard. Clipboard history does not protect a recording. Cleanup permanently deletes expired temporary files.
- Sniply saves your preferences in `Sniply.settings` beside the executable. Keep the folder writable. Enabling **Start with Windows** creates a per-user shortcut to that EXE. If you move or rename it, enable startup for the new copy.
- Capture, editing and OCR run locally. Windows clipboard history and sync may apply according to your system settings.

## Build and test

Use Windows x64, Rust with the MSVC toolchain, Visual Studio C++ Build Tools and a Windows SDK with `rc.exe`. Set the `RC` environment variable if the resource compiler is outside its usual location.

```powershell
cargo build --locked --release
cargo test --locked --release
cargo clippy --locked --release --all-targets -- -D warnings
```

The executable is `target/release/Sniply.exe` unless you override `CARGO_TARGET_DIR`. Tests use synthetic images, a mock clipboard and an isolated shortcut directory. Test the actual hotkeys, audio and multi-monitor capture on your target system before distributing a build.

## Build the installer

From the repository root in PowerShell on Windows, run `./setup/build.ps1 -Verify`. Add `-Offline` if Cargo dependencies are cached. This builds the app and its per-user MSI, verifies the embedded cabinet, checks MSI costing and shortcut selection without installing, then builds `target/release/SniplySetup.exe`. It uses Windows Installer Automation, makecab and expand. For a new release, bump the version in Cargo and the RC file and assign a new MSI ProductCode in `setup/product.txt`. Keep the UpgradeCode stable.

## Optional stress test

```powershell
cargo test --locked --release --features stress os::stress::full_hd_1000 -- --ignored --exact --nocapture --test-threads=1
```

This test alternates 500 quick copies with 500 annotated copies of synthetic 1920 × 1080 frames. It measures overlay preparation, selection, editing, PNG and DIBV5 encoding and delivery to a mock clipboard. It excludes input generation, desktop capture and the Windows clipboard. The CSV includes per-frame durations in microseconds, process counters in bytes and a final sample after 30 seconds idle. The test prints its output path under `%TEMP%`. Set `SNIPLY_STRESS_CSV` to choose a new file.

## License

Copyright © 2026 [s1xrr](https://github.com/s1xrr) and Sniply contributors.

Sniply is free software under the [GNU General Public License, version 3 only](LICENSE). You can use, modify and redistribute it, including commercially. When sharing copies, keep the copyright and license notices and include the license. If you distribute a modified version, identify your changes and their dates and license the covered work under GPLv3. If you share binaries, make the corresponding source available to recipients as described in section 6.

Please label unofficial builds clearly and link back to [the original project](https://github.com/s1xrr/Sniply).

The bundled Inter fonts are distributed under the [SIL Open Font License 1.1](fonts/OFL.txt).
