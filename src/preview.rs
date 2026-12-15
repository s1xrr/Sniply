use crate::{draw::*, edit::*, model::*, ui::*};
fn scene(w: i32, h: i32) -> Image {
    let mut image = Image::new(w, h, 0);
    let mut seed = 17u32;
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / w as f32;
            let v = y as f32 / h as f32;
            let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
            let d = ((u - 0.64).powi(2) * 2.56 + (v - 0.46).powi(2)).sqrt();
            let t = (v + 0.29 - d * 0.56).clamp(0., 1.);
            let mut rgb = [
                mix(61., 255., t * 1.41),
                mix(85., 172., t),
                mix(151., 115., t),
            ];
            if d < 0.069 {
                rgb = [255., 241., 189.]
            }
            for (i, b) in [0.51, 0.57, 0.64, 0.72, 0.87, 0.96, 1.08]
                .into_iter()
                .enumerate()
            {
                let j = i as f32;
                let mut height = b - (u - 0.51).abs() * 0.43;
                let mut a = 0.058;
                for k in 0..8 {
                    let m = (u + 0.4 * j) * 11. * 2.06f32.powi(k);
                    height += a * (m.sin() + 0.63 * (m * 1.48 + 0.3 * j).cos());
                    a *= 0.48;
                }
                if v > height {
                    let x = (v - height) * 50.;
                    rgb = [
                        (170. - j * 35.).max(17.) + x,
                        112. - j * 14. + x,
                        143. - j * 16. + x,
                    ];
                }
            }
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let grain = ((seed >> 24) as f32 - 127.) * 0.024;
            let ch = |z: f32| (z + grain).clamp(0., 255.) as u32;
            image.pixels[(y * w + x) as usize] =
                0xff000000 | ch(rgb[0]) << 16 | ch(rgb[1]) << 8 | ch(rgb[2])
        }
    }
    image
}
#[test]
#[ignore]
fn preview() {
    start();
    let mut m = Model::new();
    let save = |name: &str, img: Image| {
        assert!(img.png(
            &std::env::temp_dir()
                .join(format!("{name}.png"))
                .to_string_lossy()
        ))
    };
    let n = crate::notice::Notice::new(crate::notice::Kind::Shot, tr!(shot_copied).into());
    save("notice", n.render());
    save(
        "launch",
        crate::notice::Notice::new(crate::notice::Kind::Info, tr!(launch, "Ctrl + Shift + 1"))
            .render(),
    );
    save(
        "movie-notice",
        crate::notice::Notice::new(crate::notice::Kind::Movie, tr!(video_copied).into()).render(),
    );
    let a = r(0, 0, 1240, 760);
    let im = scene(a.w, a.h);
    let mut cap = Capture::new(im, a, a, vec![]);
    let sel = Selection {
        area: r(244, 173, 768, 438),
        shape: Shape::Round,
        radius: 26,
        points: vec![],
    };
    let mut d = Doc::new(&cap.screen, sel.clone());
    d.add(Mark {
        tool: Tool::Arrow,
        points: vec![(332, 76), (458, 144)],
        color: 0xfffff7dd,
        size: 5,
        text: String::new(),
    });
    d.add(Mark {
        tool: Tool::Oval,
        points: vec![(481, 112), (617, 247)],
        color: 0xfffff7dd,
        size: 4,
        text: String::new(),
    });
    m.tool = Tool::Arrow;
    m.cap = Some(cap);
    m.shape = Shape::Rect;
    for (name, k) in [("panel100", 1.), ("panel125", 1.25), ("panel150", 1.5)] {
        m.scale = k;
        let w = (544. * k) as i32;
        let h = (156. * k) as i32;
        save(
            name,
            render(&mut m, a.w, a.h).crop(r((a.w - w) / 2, 0, w, h)),
        );
    }
    m.scale = 1.;
    m.shape = Shape::Rect;
    m.prefs.editing = false;
    save("quick", render(&mut m, a.w, a.h).crop(r(348, 0, 544, 156)));
    let anchor = |m: &Model, menu: Menu| {
        let a = m
            .buttons
            .iter()
            .find(|b| b.1 == Action::Menu(menu))
            .unwrap()
            .0;
        (a.x, a.end().1 + 9)
    };
    m.last_png = d.base.encoded();
    m.capture_handler = Some("Ножницы".to_owned());
    m.menu = Menu::Settings;
    m.menu_at = anchor(&m, Menu::Settings);
    save(
        "settings",
        render(&mut m, a.w, a.h).crop(r(348, 0, 544, 552)),
    );
    m.prefs.notifications = false;
    m.prefs.language = "ru";
    m.menu = Menu::Languages;
    save(
        "languages",
        render(&mut m, a.w, a.h).crop(r(348, 0, 544, 552)),
    );
    for lang in crate::i18n::LANGUAGES {
        crate::i18n::select(lang.code);
        m.prefs.language = lang.code;
        m.capture_handler = Some("Sniply".to_owned());
        m.system_photo = true;
        m.menu = Menu::Settings;
        save(
            &format!("settings-{}", lang.code),
            render(&mut m, a.w, a.h).crop(r(348, 0, 544, 552)),
        );
        m.menu = Menu::Hotkeys;
        m.key_index = None;
        save(
            &format!("keys-{}", lang.code),
            render(&mut m, a.w, a.h).crop(r(348, 0, 544, 432)),
        );
    }
    crate::i18n::select("ru");
    m.prefs.language = "ru";
    m.prefs.notifications = true;
    m.menu = Menu::Hotkeys;
    m.key_index = Some(0);
    save(
        "hotkeys",
        render(&mut m, a.w, a.h).crop(r(348, 0, 544, 432)),
    );
    m.prefs.editing = true;
    m.menu = Menu::Shapes;
    m.menu_at = anchor(&m, Menu::Shapes);
    save("forms", render(&mut m, a.w, a.h).crop(r(348, 0, 544, 552)));
    m.shape = Shape::Round;
    m.menu = Menu::Closed;
    cap = m.cap.take().unwrap();
    cap.doc = Some(d);
    cap.region = Some(sel);
    m.cap = Some(cap);
    save("capture", render(&mut m, a.w, a.h));
    let thumb = m.buttons.iter().find(|b| b.1 == Action::Pin).unwrap().0;
    m.cursor = (thumb.x + 12, thumb.y + 12);
    m.hovered = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
    save(
        "pin-bar",
        render(&mut m, a.w, a.h).crop(r(262, 585, 732, 144)),
    );
    m.hovered = None;
    m.cursor = (-1, -1);
    // Simulate a second monitor immediately below the selection toolbar.
    let split = 710;
    m.cap.as_mut().unwrap().monitor = r(0, 0, a.w, split);
    m.menu_at = anchor(&m, Menu::Palette);
    m.menu = Menu::Palette;
    let stacked = render(&mut m, a.w, a.h);
    assert_eq!(
        &stacked.pixels[(split * a.w) as usize..],
        &m.cap.as_ref().unwrap().dim.pixels[(split * a.w) as usize..]
    );
    save("stacked", stacked.crop(r(244 - 40, 126, 848, 634)));
    m.cap.as_mut().unwrap().monitor = a;
    m.menu = Menu::Closed;
    m.mode = Mode::Video;
    save("video", render(&mut m, a.w, a.h));
    m.menu_at = anchor(&m, Menu::FrameRates);
    m.menu = Menu::FrameRates;
    m.prefs.fps = 60;
    let (x, y) = m.menu_at;
    save(
        "fps",
        render(&mut m, a.w, a.h).crop(r(x - 205, y - 113, 544, 188)),
    );
    m.menu = Menu::Closed;
    m.mode = Mode::Photo;
    m.tool = Tool::Pointer;
    m.doc_mut().unwrap().selected = Some(0);
    save("resize", render(&mut m, a.w, a.h));
    assert!(m.buttons.iter().any(|b| b.1 == Action::Pin));
    crate::i18n::select("en");
    save("capture-en", render(&mut m, a.w, a.h));
    crate::i18n::select("ru");
    m.menu_at = anchor(&m, Menu::Palette);
    m.menu = Menu::Palette;
    m.choose_tool(Tool::Marker);
    m.color = COLORS[7];
    save("palette", render(&mut m, a.w, a.h));
    m.menu = Menu::Custom;
    m.custom = 0xffff803e;
    save("custom", render(&mut m, a.w, a.h));
    m.cap = None;
    m.menu = Menu::Closed;
    save("logo", crate::brand::mark(96));
    m.scale = 1.;
    m.recording = Some(crate::video::Recording::waiting(
        String::new(),
        Selection::default(),
        (0, 0),
        m.prefs.audio,
        3,
        m.prefs.fps,
    ));
    save("countdown", render(&mut m, 286, 54))
}

#[test]
fn default_capture_labels_fit() {
    for lang in crate::i18n::LANGUAGES {
        let name = lang.default_capture;
        assert!(!name.contains("locales/"));
        for k in [1.0, 1.25, 1.5, 2.0] {
            let (_, rect) =
                crate::typeface::label(r(0, 0, 1200, 64), name, 14. * k, 0xffffffff, 0, true)
                    .unwrap();
            assert!(
                rect.end().0 <= (205. * k) as i32,
                "{name} at {k}x needs {}px",
                rect.end().0
            );
        }
    }
}
#[test]
fn controls_stay_on_capture_monitor() {
    start();
    let all = r(0, 0, 1800, 1460);
    for (display, dpi) in [
        (r(0, 0, 1000, 720), 1.0),
        (r(17, 721, 1000, 739), 1.25),
        (r(0, 29, 800, 1024), 1.5),
        (r(801, 5, 999, 1200), 1.25),
        (r(1200, 0, 600, 1000), 2.0),
    ] {
        let mut m = Model::new();
        m.scale = dpi;
        m.capture_handler = Some("Sniply".to_owned());
        m.system_photo = true;
        m.cap = Some(Capture::new(
            Image::new(all.w, all.h, 0xff224466),
            all.offset(-801, -721),
            display,
            vec![],
        ));
        let check = |m: &mut Model| {
            let _ = render(m, all.w, all.h);
            assert!(!m.buttons.is_empty());
            for &(a, action, _) in &m.buttons {
                let pt = |p: i32| (p as f32 * m.scale).round() as i32;
                let rect = r(
                    pt(a.x),
                    pt(a.y),
                    pt(a.end().0) - pt(a.x),
                    pt(a.end().1) - pt(a.y),
                );
                assert_eq!(rect.intersect(display), rect, "{display:?} at {dpi}");
                if action == Action::Pin {
                    assert!(m.mode == Mode::Photo && m.cap.as_ref().unwrap().region.is_some());
                }
            }
        };
        let anchor = |m: &Model, menu| {
            let a = m
                .buttons
                .iter()
                .find(|b| b.1 == Action::Menu(menu))
                .unwrap()
                .0;
            (a.x, a.end().1 + 9)
        };
        check(&mut m);
        for menu in [Menu::Settings, Menu::Languages, Menu::Hotkeys, Menu::Shapes] {
            m.menu_at = anchor(
                &m,
                if menu == Menu::Shapes {
                    menu
                } else {
                    Menu::Settings
                },
            );
            m.menu = menu;
            check(&mut m);
        }
        for area in [
            r(display.x + 2, display.y + 4, 110, 120),
            r(display.end().0 - 130, display.end().1 - 230, 128, 140),
            all,
        ] {
            m.cap.as_mut().unwrap().region = Some(Selection {
                area,
                ..Default::default()
            });
            for (mode, menu) in [
                (Mode::Photo, Menu::Palette),
                (Mode::Video, Menu::FrameRates),
            ] {
                m.mode = mode;
                m.menu = Menu::Closed;
                check(&mut m);
                m.menu_at = anchor(&m, menu);
                m.menu = menu;
                check(&mut m);
                if menu == Menu::Palette {
                    m.menu = Menu::Custom;
                    check(&mut m);
                }
            }
        }
    }
}
