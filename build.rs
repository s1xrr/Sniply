use std::{env, path::PathBuf, process::Command};

fn main() {
    catalogs();
    println!("cargo:rerun-if-changed=icon.ico");
    println!("cargo:rerun-if-changed=Sniply.rc");
    println!("cargo:rerun-if-changed=LICENSE");
    println!("cargo:rerun-if-changed=fonts/OFL.txt");
    println!("cargo:rerun-if-env-changed=RC");
    let mut kits: Vec<_> = PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap_or_default())
        .join("Windows Kits/10/bin")
        .read_dir()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("x64/rc.exe"))
        .filter(|p| p.is_file())
        .collect();
    kits.sort();
    let rc = env::var_os("RC")
        .map(PathBuf::from)
        .or_else(|| kits.pop())
        .unwrap_or_else(|| "rc.exe".into());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("Sniply.res");
    // Both UI surfaces use the same artwork as the Windows shell.
    let ico = std::fs::read("icon.ico").unwrap();
    assert_eq!(&ico[..4], &[0, 0, 1, 0]);
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let item = ico[6..6 + count * 16]
        .as_chunks::<16>()
        .0
        .iter()
        .find(|e| e[..2] == [96, 96])
        .expect("icon.ico must contain a 96px PNG");
    let length = u32::from_le_bytes(item[8..12].try_into().unwrap()) as usize;
    let offset = u32::from_le_bytes(item[12..16].try_into().unwrap()) as usize;
    let png = &ico[offset..offset + length];
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    std::fs::write(out.with_file_name("mark.png"), png).unwrap();
    let status = Command::new(&rc)
        .args(["/nologo", "/fo"])
        .arg(&out)
        .arg("Sniply.rc")
        .status()
        .expect("Windows SDK rc.exe required");
    assert!(status.success());
    println!("cargo:rustc-link-arg-bin=Sniply={}", out.display());
    if env::var_os("CARGO_FEATURE_SETUP").is_some() {
        println!("cargo:rerun-if-changed=setup/app.manifest");
        println!("cargo:rerun-if-env-changed=SNIPLY_MSI_PATH");
        let payload = PathBuf::from(
            env::var_os("SNIPLY_MSI_PATH").expect("Use setup/build.ps1 to prepare the MSI first"),
        );
        println!("cargo:rerun-if-changed={}", payload.display());
        let resource = out.with_file_name("Setup.rc");
        let res = out.with_file_name("Setup.res");
        let text = std::fs::read_to_string("Sniply.rc")
            .unwrap()
            .replace("Sniply.exe", "SniplySetup.exe")
            .replace(
                "FileDescription\", \"Sniply",
                "FileDescription\", \"Sniply Setup",
            );
        std::fs::write(&resource, format!("1 24 \"setup/app.manifest\"\n{text}")).unwrap();
        assert!(Command::new(rc)
            .args(["/nologo", "/fo"])
            .arg(&res)
            .arg(resource)
            .status()
            .unwrap()
            .success());
        println!("cargo:rustc-link-arg-bin=SniplySetup={}", res.display());
    }
}

fn catalogs() {
    use std::{collections::BTreeMap, fmt::Write, fs};
    println!("cargo:rerun-if-changed=locales");
    let mut translations = BTreeMap::new();
    for entry in fs::read_dir("locales").unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|s| s.to_str()) != Some("txt") {
            continue;
        }
        let code = path.file_stem().unwrap().to_str().unwrap().to_owned();
        let (lang, region) = code
            .split_once('-')
            .map_or((code.as_str(), None), |(a, b)| (a, Some(b)));
        assert!(
            (2..=3).contains(&lang.len())
                && lang.bytes().all(|c| c.is_ascii_lowercase())
                && region.is_none_or(|r| r.len() == 2 && r.bytes().all(|c| c.is_ascii_uppercase())),
            "Invalid language code: {code}"
        );
        let mut map = BTreeMap::new();
        let data = fs::read_to_string(&path).unwrap();
        for (n, line) in data.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line
                .split_once('=')
                .unwrap_or_else(|| panic!("{code}:{} expected key=value", n + 1));
            assert!(!value.trim().is_empty(), "{code}: empty {key}");
            assert!(
                map.insert(key.to_owned(), value.to_owned()).is_none(),
                "{code}: duplicate {key}"
            );
        }
        translations.insert(code, map);
    }
    let base = &translations["en"];
    // Do not embed setup-only messages in the capture tool, even with --all-features.
    for binary in ["Sniply", "SniplySetup"] {
        let include = |key: &str| binary == "SniplySetup" || !key.starts_with("setup_");
        let mut out = String::from("pub struct Strings {pub code:&'static str,\n");
        for key in base.keys() {
            if !include(key) {
                continue;
            }
            writeln!(out, "pub {key}:&'static str,").unwrap();
        }
        out.push_str("}\npub static LANGUAGES:&[Strings]=&[\n");
        for (code, map) in &translations {
            for key in map.keys() {
                assert!(base.contains_key(key), "{code}: unknown {key}");
            }
            writeln!(out, "Strings{{code:{code:?},").unwrap();
            for (key, source) in base {
                let value = map
                    .get(key)
                    .unwrap_or_else(|| panic!("{code}: missing {key}"));
                assert_eq!(
                    source.matches("{value}").count(),
                    value.matches("{value}").count(),
                    "{code}: placeholder in {key}"
                );
                if include(key) {
                    writeln!(out, "{key}:{value:?},").unwrap();
                }
            }
            out.push_str("},\n");
        }
        out.push_str("];\n");
        fs::write(
            PathBuf::from(env::var_os("OUT_DIR").unwrap()).join(format!("{binary}-strings.rs")),
            out,
        )
        .unwrap();
    }
}
