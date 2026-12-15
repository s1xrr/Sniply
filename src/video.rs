use crate::{draw::*, edit::*};
use std::{
    collections::VecDeque,
    ptr::null_mut,
    sync::{
        atomic::{AtomicU8, Ordering},
        Arc,
    },
    thread::sleep,
    time::{Duration, Instant},
};
use windows::{
    core::{Result as Win, PCWSTR},
    Win32::{
        Media::{Audio::*, MediaFoundation::*},
        System::Com::*,
    },
};
pub const RUN: u8 = 0;
pub const PAUSE: u8 = 1;
pub const STOP: u8 = 2;
use crate::keys::Audio;
pub struct PendingVideo {
    pub path: String,
    pub selection: Selection,
    pub origin: P,
    pub sound: Audio,
    pub fps: u8,
    pub deadline: Instant,
}
pub struct Recording {
    pub pending: Option<PendingVideo>,
    pub control: Arc<AtomicU8>,
    pub started: Instant,
    pub paused: Option<Instant>,
    pub stopping: bool,
}
impl Recording {
    pub fn waiting(
        path: String,
        selection: Selection,
        origin: P,
        sound: Audio,
        delay: u8,
        fps: u8,
    ) -> Self {
        let now = Instant::now();
        Self {
            pending: Some(PendingVideo {
                path,
                selection,
                origin,
                sound,
                fps,
                deadline: now + Duration::from_secs(delay.into()),
            }),
            started: now,
            paused: None,
            stopping: false,
            control: Arc::new(AtomicU8::new(RUN)),
        }
    }
    pub fn remaining(&self, now: Instant) -> Option<u64> {
        let dt = self
            .pending
            .as_ref()?
            .deadline
            .saturating_duration_since(now);
        Some(dt.as_secs() + u64::from(dt.subsec_nanos() != 0))
    }
    pub fn begin(&mut self, now: Instant) -> Option<PendingVideo> {
        if self.remaining(now) != Some(0) {
            return None;
        }
        self.started = now;
        self.pending.take()
    }
}
#[test]
fn countdown_starts_once() {
    for d in crate::keys::DELAYS {
        let mut r = Recording::waiting(
            String::new(),
            Selection::default(),
            (0, 0),
            Audio::default(),
            d,
            60,
        );
        let start = r.started;
        for n in 0..d as u64 {
            let time = start + Duration::from_millis(n * 1000 + 999);
            assert_eq!(r.remaining(time), Some(d as u64 - n));
            assert!(r.begin(time).is_none());
        }
        let now = start + Duration::from_secs(d.into());
        assert_eq!(r.begin(now).unwrap().fps, 60);
        assert_eq!(now, r.started);
        assert!(r.begin(now).is_none());
    }
}
struct Track {
    client: IAudioClient,
    cap: IAudioCaptureClient,
    queue: VecDeque<i16>,
}
impl Track {
    unsafe fn start(loopback: bool) -> Win<Self> {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let dev =
            en.GetDefaultAudioEndpoint(if loopback { eRender } else { eCapture }, eConsole)?;
        let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
        let fmt = WAVEFORMATEX {
            wFormatTag: 1,
            nChannels: 2,
            nSamplesPerSec: SAMPLE_RATE as u32,
            nAvgBytesPerSec: SAMPLE_RATE as u32 * 4,
            nBlockAlign: 4,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY
            | if loopback {
                AUDCLNT_STREAMFLAGS_LOOPBACK
            } else {
                0
            };
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &fmt, None)?;
        let cap = client.GetService()?;
        client.Start()?;
        Ok(Self {
            client,
            cap,
            queue: VecDeque::new(),
        })
    }
    unsafe fn read(&mut self) -> Win<()> {
        while self.cap.GetNextPacketSize()? > 0 {
            let mut p = null_mut();
            let mut n = 0;
            let mut f = 0;
            self.cap.GetBuffer(&mut p, &mut n, &mut f, None, None)?;
            let len = n as usize * 2;
            if f & 2 == 0 && !p.is_null() {
                self.queue
                    .extend(std::slice::from_raw_parts(p.cast::<i16>(), len))
            } else {
                self.queue.resize(self.queue.len() + len, 0)
            }
            self.cap.ReleaseBuffer(n)?;
        }
        Ok(())
    }
}
impl Drop for Track {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}
const HNS: i64 = 10_000_000;
const SAMPLE_RATE: i64 = 48_000;
unsafe fn stream(writer: &IMFSinkWriter, w: i32, h: i32, fps: u8) -> Win<u32> {
    let video = w > 0;
    let mut id = 0;
    for output in [true, false] {
        let ty = MFCreateMediaType()?;
        if video {
            ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            ty.SetGUID(
                &MF_MT_SUBTYPE,
                if output {
                    &MFVideoFormat_H264
                } else {
                    &MFVideoFormat_NV12
                },
            )?;
            ty.SetUINT64(&MF_MT_FRAME_SIZE, ((w as u64) << 32) | h as u64)?;
            ty.SetUINT64(&MF_MT_FRAME_RATE, (u64::from(fps) << 32) | 1)?;
            ty.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, 1 << 32 | 1)?;
            ty.SetUINT32(&MF_MT_INTERLACE_MODE, 2)?;
            if output {
                ty.SetUINT32(
                    &MF_MT_AVG_BITRATE,
                    ((w as u64 * h as u64 * 4 * u64::from(fps)) / 30).clamp(800000, 24_000_000)
                        as u32,
                )?;
            } else {
                ty.SetUINT32(&MF_MT_DEFAULT_STRIDE, w as u32)?;
            }
        } else {
            ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            ty.SetGUID(
                &MF_MT_SUBTYPE,
                if output {
                    &MFAudioFormat_AAC
                } else {
                    &MFAudioFormat_PCM
                },
            )?;
            ty.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            ty.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, SAMPLE_RATE as u32)?;
            ty.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
            ty.SetUINT32(
                &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
                if output {
                    16000
                } else {
                    SAMPLE_RATE as u32 * 4
                },
            )?;
            if !output {
                ty.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
            }
        }
        if output {
            id = writer.AddStream(&ty)?
        } else {
            writer.SetInputMediaType(id, &ty, None)?
        }
    }
    Ok(id)
}
unsafe fn sample(wr: &IMFSinkWriter, id: u32, data: &[u8], start: i64, end: i64) -> Win<()> {
    let b = MFCreateMemoryBuffer(data.len() as u32)?;
    let mut p = null_mut();
    b.Lock(&mut p, None, None)?;
    std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
    b.Unlock()?;
    b.SetCurrentLength(data.len() as u32)?;
    let s = MFCreateSample()?;
    s.AddBuffer(&b)?;
    s.SetSampleTime(start)?;
    s.SetSampleDuration(end - start)?;
    wr.WriteSample(id, &s)
}
// NV12, limited range BT.601. The encoder receives scanlines in display order.
fn convert(px: &[u32], w: usize, h: usize, out: &mut [u8]) {
    for y in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            let i = y * w + x;
            let mut rr = 0;
            let mut gg = 0;
            let mut bb = 0;
            for j in [i, i + 1, i + w, i + w + 1] {
                let p = px[j];
                let r = ((p >> 16) & 255) as i32;
                let g = ((p >> 8) & 255) as i32;
                let b = (p & 255) as i32;
                out[j] = (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16) as u8;
                rr += r;
                gg += g;
                bb += b;
            }
            let u = w * h + y / 2 * w + x;
            out[u] = (((-38 * rr - 74 * gg + 112 * bb + 512) >> 10) + 128) as u8;
            out[u + 1] = (((112 * rr - 94 * gg - 18 * bb + 512) >> 10) + 128) as u8;
        }
    }
}
pub fn record(
    path: &str,
    mut sel: Selection,
    origin: P,
    audio: Audio,
    fps: u8,
    flag: Arc<AtomicU8>,
    demo: bool,
) -> Result<(), String> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|e| e.to_string())?;
        let res = MFStartup(MF_VERSION, MFSTARTUP_FULL)
            .map_err(|e| e.to_string())
            .and_then(|_| {
                sel.area.w &= !1;
                sel.area.h &= !1;
                let result = encode(path, sel, origin, audio, fps, flag, demo);
                let _ = MFShutdown();
                result
            });
        CoUninitialize();
        res
    }
}
unsafe fn encode(
    path: &str,
    sel: Selection,
    origin: P,
    audio: Audio,
    fps: u8,
    flag: Arc<AtomicU8>,
    demo: bool,
) -> Result<(), String> {
    let a = sel.area.offset(origin.0, origin.1);
    let (w, h) = (a.w, a.h);
    if w < 64 || h < 64 {
        return Err(tr!(min_size).into());
    }
    let mask = sel.alpha();
    let mut grab = if demo {
        None
    } else {
        Some(Grab::new(a).ok_or(tr!(capture_unavailable))?)
    };
    let mut mock = if demo {
        vec![0xff328dde; (w * h) as usize]
    } else {
        vec![]
    };
    let err = |e: windows::core::Error| tr!(mp4_error, format!("0x{:08X}", e.code().0));
    let wr = MFCreateSinkWriterFromURL(PCWSTR(wide(path).as_ptr()), None, None).map_err(err)?;
    let v = stream(&wr, w, h, fps).map_err(err)?;
    let sound = audio.mic || audio.system;
    let input = if sound {
        stream(&wr, 0, 0, fps).map_err(err)?
    } else {
        0
    };
    wr.BeginWriting().map_err(err)?;
    let mut tracks = vec![];
    if !demo {
        for on in [true, false] {
            if if on { audio.system } else { audio.mic } {
                tracks.push(Track::start(on).map_err(|_| {
                    if on {
                        tr!(no_audio)
                    } else {
                        tr!(no_mic)
                    }
                })?);
            }
        }
    }
    let start = Instant::now();
    let fps = i64::from(fps);
    let mut offset = Duration::ZERO;
    let mut last = -1i64;
    let mut pcm = 0i64;
    let mut yuv = vec![0; (w * h * 3 / 2) as usize];
    loop {
        let state = flag.load(Ordering::Acquire);
        if last >= 0 && (state == STOP || (demo && last + 1 >= fps)) {
            break;
        }
        if state == PAUSE {
            let t = Instant::now();
            while flag.load(Ordering::Acquire) == PAUSE {
                for tr in &mut tracks {
                    tr.read().map_err(err)?;
                    tr.queue.clear()
                }
                sleep(Duration::from_millis(25))
            }
            offset += t.elapsed();
            continue;
        }
        let time = start.elapsed().saturating_sub(offset);
        let tick = if demo {
            last + 1
        } else {
            (time.as_nanos() * fps as u128 / 1_000_000_000) as i64
        };
        if tick <= last {
            sleep(Duration::from_millis(2));
            continue;
        }
        let pixels = if let Some(g) = grab.as_mut() {
            g.read(true).ok_or(tr!(frame_failed))?
        } else {
            for row in mock.chunks_exact_mut(w as usize).take(h as usize / 3) {
                row.fill(0xffff8446);
                row[(tick as usize * 5) % w as usize] = 0xff000000
            }
            &mut mock[..]
        };
        apply_alpha(pixels, &mask, true);
        convert(pixels, w as usize, h as usize, &mut yuv);
        let end = (tick + 1) * HNS / fps;
        sample(&wr, v, &yuv, tick * HNS / fps, end).map_err(err)?;
        if sound {
            // Only request elapsed audio. The next frame's samples are not yet available.
            write_audio(&wr, input, &mut tracks, &mut pcm, tick * SAMPLE_RATE / fps)
                .map_err(err)?;
        }
        last = tick;
    }
    if sound {
        write_audio(
            &wr,
            input,
            &mut tracks,
            &mut pcm,
            (last + 1) * SAMPLE_RATE / fps,
        )
        .map_err(err)?;
    }
    drop(tracks);
    wr.Finalize().map_err(err)
}

unsafe fn write_audio(
    wr: &IMFSinkWriter,
    input: u32,
    tracks: &mut [Track],
    pcm: &mut i64,
    wanted: i64,
) -> Win<()> {
    for tr in &mut *tracks {
        tr.read()?;
    }
    while *pcm < wanted {
        let count = (wanted - *pcm).min(SAMPLE_RATE / 50);
        let mut buf = Vec::with_capacity(count as usize * 4);
        for _ in 0..count * 2 {
            let mixed: i32 = tracks
                .iter_mut()
                .map(|t| t.queue.pop_front().unwrap_or_default() as i32)
                .sum();
            buf.extend_from_slice(&(mixed.clamp(-32768, 32767) as i16).to_le_bytes())
        }
        sample(
            wr,
            input,
            &buf,
            *pcm * HNS / SAMPLE_RATE,
            (*pcm + count) * HNS / SAMPLE_RATE,
        )?;
        *pcm += count;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nv12() {
        let mut yuv = [0; 6];
        convert(
            &[0xffffffff, 0xffffffff, 0xff000000, 0xff000000],
            2,
            2,
            &mut yuv,
        );
        assert_eq!(yuv, [235, 235, 16, 16, 128, 128]);
    }
    #[test]
    fn mp4() {
        for fps in crate::keys::FRAME_RATES {
            let path =
                std::env::temp_dir().join(format!("sniply-test-{}-{fps}.mp4", std::process::id()));
            let sel = Selection {
                area: r(0, 0, 640, 360),
                ..Default::default()
            };
            record(
                path.to_str().unwrap(),
                sel,
                (0, 0),
                Audio {
                    system: true,
                    mic: false,
                },
                fps,
                Arc::new(AtomicU8::new(RUN)),
                true,
            )
            .unwrap();
            let v = std::fs::read(&path).unwrap();
            std::fs::remove_file(path).unwrap();
            assert!(
                v.windows(4).any(|s| s == b"moov")
                    && v.windows(4).any(|s| s == b"avc1")
                    && v.windows(4).any(|s| s == b"mp4a")
            );
            // Inspect MP4 track timescales and sample tables, independent of encoder settings.
            let moov = boxes(&v, b"moov")[0];
            let mut counts = [0; 2];
            for track in boxes(moov, b"trak") {
                let media = boxes(track, b"mdia")[0];
                let kind = &boxes(media, b"hdlr")[0][8..12];
                let header = boxes(media, b"mdhd")[0];
                let scale = number(header, if header[0] == 1 { 20 } else { 12 });
                let table = boxes(boxes(media, b"minf")[0], b"stbl")[0];
                let timing = boxes(table, b"stts")[0];
                let mut duration = 0;
                let mut samples = 0;
                let (entries, remainder) = timing[8..].as_chunks::<8>();
                assert!(remainder.is_empty());
                for entry in entries {
                    samples += number(entry, 0);
                    duration += number(entry, 0) * number(entry, 4);
                }
                match kind {
                    b"vide" => {
                        counts[0] += 1;
                        assert_eq!(samples, u32::from(fps));
                        assert!(
                            duration.abs_diff(scale) <= 1,
                            "{fps} FPS video {duration}/{scale}"
                        );
                    }
                    b"soun" => {
                        counts[1] += 1;
                        // Allow for AAC encoder priming and final packet padding.
                        assert!(
                            duration.abs_diff(scale) <= scale / 16,
                            "{fps} FPS audio {duration}/{scale}"
                        );
                    }
                    _ => {}
                }
            }
            assert_eq!(counts, [1, 1]);
        }
    }
    fn number(data: &[u8], i: usize) -> u32 {
        u32::from_be_bytes(data[i..i + 4].try_into().unwrap())
    }
    fn boxes<'a>(mut data: &'a [u8], name: &[u8; 4]) -> Vec<&'a [u8]> {
        let mut result = Vec::new();
        while data.len() >= 8 {
            let size = number(data, 0) as usize;
            assert!((8..=data.len()).contains(&size));
            if &data[4..8] == name {
                result.push(&data[8..size]);
            }
            data = &data[size..];
        }
        result
    }
}
