//! Opt-in release benchmark. No live desktop, hotkeys, files from the user or system clipboard.
use super::*;
use std::io::Write;
use windows_sys::Win32::System::{ProcessStatus::*, Threading::*};

fn frame(n: usize) -> Image {
    let mut image = Image::new(1920, 1080, 0xff20222a);
    for (y, row) in image
        .pixels
        .as_chunks_mut::<1920>()
        .0
        .iter_mut()
        .enumerate()
    {
        row[..290].fill(0xff30323a);
        if y % 56 < 32 {
            row[20..250].fill(0xff454752);
        }
        if y < 88 {
            row[290..].fill(0xff262631);
        } else if y < 590 {
            for (x, p) in row[330..1880].iter_mut().enumerate() {
                *p = 0xff000000
                    | (((x + n) / 10 % 256) as u32) << 16
                    | ((y * 2 / 5) as u32) << 8
                    | ((x + y + n) / 12 % 256) as u32;
            }
        } else if (y % 36) < 12 {
            row[330..(750 + (y / 36 * 97 + n) % 1000)].fill(0xffd0d5e0);
        }
    }
    image
}
fn counters() -> String {
    unsafe {
        let process = GetCurrentProcess();
        let mut info = PROCESS_MEMORY_COUNTERS_EX2::default();
        let len = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        info.cb = len;
        if K32GetProcessMemoryInfo(process, (&raw mut info).cast(), len) == 0 {
            info.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            assert_ne!(
                K32GetProcessMemoryInfo(process, (&raw mut info).cast(), info.cb),
                0
            );
        }
        let mut handles = 0;
        assert_ne!(GetProcessHandleCount(process, &mut handles), 0);
        format!(
            "{},{},{},{},{},{},{}",
            info.WorkingSetSize,
            info.PrivateUsage,
            info.PrivateWorkingSetSize,
            info.PeakWorkingSetSize,
            handles,
            GetGuiResources(process, GR_GDIOBJECTS),
            GetGuiResources(process, GR_USEROBJECTS)
        )
    }
}
#[test]
#[ignore = "explicit 1000-frame stress run only"]
fn full_hd_1000() {
    crate::draw::start();
    let (send, recv) = channel();
    let mut app = App::new(null_mut(), null_mut(), send, recv);
    app.m.prefs.notifications = false;
    app.m.shape = Shape::All;
    let area = r(0, 0, 1920, 1080);
    let path = std::env::var_os("SNIPLY_STRESS_CSV")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("sniply-{}.csv", std::process::id())));
    println!("CSV {}", path.display());
    let mut log = std::fs::File::create_new(path).unwrap();
    writeln!(log,"shot,mode,overlay_us,select_edit_us,copy_us,total_us,png_bytes,working_bytes,private_commit_bytes,private_working_bytes,peak_working_bytes,handles,gdi,user").unwrap();
    writeln!(log, "0,start,0,0,0,0,0,{}", counters()).unwrap();
    let begin = Instant::now();
    for n in 1..=1000 {
        let editing = n % 2 == 0;
        app.m.prefs.editing = editing;
        let input = frame(n);
        let start = Instant::now();
        app.m.cap = Some(Capture::new(input, area, area, vec![]));
        drop(ui::render(&mut app.m, area.w, area.h));
        let overlay = start.elapsed().as_micros();
        let mut selected = overlay;
        unsafe {
            app.finish_region();
            if editing {
                app.m.doc_mut().unwrap().add(Mark {
                    tool: Tool::Arrow,
                    points: vec![(300, 700), (1450, 300)],
                    color: 0xffff9147,
                    size: 5,
                    text: String::new(),
                });
                drop(ui::render(&mut app.m, area.w, area.h));
                selected = start.elapsed().as_micros();
                app.action(Action::Copy);
            }
            assert!(app.worker);
            let result = app.recv.recv_timeout(Duration::from_secs(30)).unwrap();
            app.handle_result(result);
        }
        let total = start.elapsed().as_micros();
        assert_eq!(tr::COPIES.get(), n);
        assert!(app.m.cap.is_none() && !app.worker && app.pending.is_none() && app.next.is_none());
        let png = app.m.last_png.as_ref().unwrap();
        assert_eq!(&png[16..24], &[0, 0, 7, 128, 0, 0, 4, 56]);
        let mode = if editing { "arrow" } else { "quick" };
        let stats = counters();
        writeln!(
            log,
            "{n},{mode},{overlay},{},{},{total},{},{stats}",
            selected - overlay,
            total - selected,
            png.len()
        )
        .unwrap();
        if matches!(n, 1 | 10 | 50 | 100 | 200 | 500 | 1000) {
            println!("{n}: {:.2}s {stats}", begin.elapsed().as_secs_f64());
        }
    }
    println!("1000 completed in {:.3}s", begin.elapsed().as_secs_f64());
    thread::sleep(Duration::from_secs(30));
    let idle = counters();
    writeln!(
        log,
        "1000,idle30,0,0,0,0,{},{idle}",
        app.m.last_png.as_ref().unwrap().len()
    )
    .unwrap();
    println!("After 30s: {idle}");
}
