//! Single-line DirectWrite layout at the destination DPI. Both font files are
//! private to this process. No font installation or desktop device context.
use crate::draw::{r, Image, R};
use std::{cell::RefCell, ffi::c_void};
use windows::Win32::Graphics::DirectWrite::*;
use windows_core::{
    implement, ComObject, IUnknown, IUnknownImpl, Interface, Ref, Result, BOOL, HSTRING, PCWSTR,
};

const MEDIUM: &[u8] = include_bytes!("../fonts/Inter-Medium.ttf");
const SEMIBOLD: &[u8] = include_bytes!("../fonts/Inter-SemiBold.ttf");

struct Face {
    collection: IDWriteFontCollection,
    name: HSTRING,
    cap_ratio: f32,
}
struct Fonts {
    faces: [Face; 2],
    loader: IDWriteInMemoryFontFileLoader,
    factory: IDWriteFactory5,
}
struct Mask {
    bounds: R,
    alpha: Vec<u8>,
}

// Let DirectWrite shape text first. Each callback supplies an already positioned
// run, including the correct glyph offsets for accents and fallback fonts.
#[implement(IDWriteTextRenderer)]
struct Ink {
    factory: IDWriteFactory5,
    masks: RefCell<Vec<Mask>>,
}
impl IDWritePixelSnapping_Impl for Ink_Impl {
    fn IsPixelSnappingDisabled(&self, _: *const c_void) -> Result<BOOL> {
        Ok(false.into())
    }
    fn GetCurrentTransform(&self, _: *const c_void, transform: *mut DWRITE_MATRIX) -> Result<()> {
        unsafe {
            *transform = DWRITE_MATRIX {
                m11: 1.,
                m22: 1.,
                ..Default::default()
            };
        }
        Ok(())
    }
    fn GetPixelsPerDip(&self, _: *const c_void) -> Result<f32> {
        Ok(1.)
    }
}
impl IDWriteTextRenderer_Impl for Ink_Impl {
    fn DrawGlyphRun(
        &self,
        _: *const c_void,
        x: f32,
        y: f32,
        mode: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        _: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        unsafe {
            let analysis = self.factory.CreateGlyphRunAnalysis(
                run,
                None,
                if (*run).fontEmSize >= 20. {
                    DWRITE_RENDERING_MODE1_NATURAL_SYMMETRIC
                } else {
                    DWRITE_RENDERING_MODE1_NATURAL
                },
                mode,
                DWRITE_GRID_FIT_MODE_ENABLED,
                DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                x,
                y.round(),
            )?;
            // DirectWrite uses its one-byte texture for grayscale coverage.
            let ty = DWRITE_TEXTURE_ALIASED_1x1;
            let b = analysis.GetAlphaTextureBounds(ty)?;
            let bounds = r(b.left, b.top, b.right - b.left, b.bottom - b.top);
            if bounds.w <= 0 || bounds.h <= 0 {
                return Ok(());
            }
            if bounds.w > 16384 || bounds.h > 1024 {
                return Err(windows::Win32::Foundation::E_INVALIDARG.into());
            }
            let mut alpha = vec![0; (bounds.w * bounds.h) as usize];
            analysis.CreateAlphaTexture(ty, &b, &mut alpha)?;
            self.masks.borrow_mut().push(Mask { bounds, alpha });
        }
        Ok(())
    }
    fn DrawUnderline(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_UNDERLINE,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Ok(())
    }
    fn DrawStrikethrough(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_STRIKETHROUGH,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Ok(())
    }
    fn DrawInlineObject(
        &self,
        ctx: *const c_void,
        x: f32,
        y: f32,
        obj: Ref<IDWriteInlineObject>,
        side: BOOL,
        rtl: BOOL,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        // Delegate the trimming sign so DirectWrite never cuts a glyph in half.
        unsafe {
            obj.ok()?.Draw(
                Some(ctx),
                &self.to_interface::<IDWriteTextRenderer>(),
                x,
                y,
                side.as_bool(),
                rtl.as_bool(),
                None,
            )
        }
    }
}

impl Fonts {
    unsafe fn new() -> Result<Self> {
        let factory: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED)?;
        let loader = factory.CreateInMemoryFontFileLoader()?;
        factory.RegisterFontFileLoader(&loader)?;
        let face = |buf: &'static [u8]| -> Result<Face> {
            let file = loader.CreateInMemoryFontFileReference(
                &factory,
                buf.as_ptr().cast(),
                buf.len() as u32,
                None,
            )?;
            let builder = factory.CreateFontSetBuilder()?;
            builder.AddFontFile(&file)?;
            let collection: IDWriteFontCollection = factory
                .CreateFontCollectionFromFontSet(&builder.CreateFontSet()?)?
                .cast()?;
            let family = collection.GetFontFamily(0)?;
            let names = family.GetFamilyNames()?;
            let mut name = vec![0; names.GetStringLength(0)? as usize + 1];
            names.GetString(0, &mut name)?;
            name.pop();
            let mut metrics = DWRITE_FONT_METRICS::default();
            family.GetFont(0)?.GetMetrics(&mut metrics);
            Ok(Face {
                collection,
                name: HSTRING::from_wide(&name),
                cap_ratio: metrics.capHeight as f32 / metrics.designUnitsPerEm as f32,
            })
        };
        let faces = match (face(MEDIUM), face(SEMIBOLD)) {
            (Ok(a), Ok(b)) => [a, b],
            (Err(e), _) | (_, Err(e)) => {
                let _ = factory.UnregisterFontFileLoader(&loader);
                return Err(e);
            }
        };
        Ok(Self {
            faces,
            loader,
            factory,
        })
    }

    unsafe fn raster(
        &self,
        s: &str,
        em: f32,
        bold: bool,
        max: i32,
        color: u32,
    ) -> Option<(Image, i32, i32, i32)> {
        let face = &self.faces[bold as usize];
        let locale = HSTRING::from(crate::i18n::strings().code);
        let format = self
            .factory
            .CreateTextFormat(
                PCWSTR(face.name.as_ptr()),
                &face.collection,
                if bold {
                    DWRITE_FONT_WEIGHT_SEMI_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_MEDIUM
                },
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                em,
                &locale,
            )
            .ok()?;
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP).ok()?;
        let text: Vec<u16> = s.encode_utf16().collect();
        let layout = self
            .factory
            .CreateTextLayout(&text, &format, max as f32, em * 3.)
            .ok()?;
        let span = DWRITE_TEXT_RANGE {
            startPosition: 0,
            length: text.len() as u32,
        };
        let native: IDWriteTextLayout1 = layout.cast().ok()?;
        native.SetPairKerning(true, span).ok()?;
        // A little tracking keeps adjacent stems distinct in compact labels.
        if em <= 18.
            && s.chars().all(
                |c| matches!(c as u32,32..=0x024f|0x0400..=0x052f|0x1e00..=0x1eff|0x2000..=0x206f),
            )
        {
            native.SetCharacterSpacing(0., em * 0.009, 0., span).ok()?;
        }
        let mut tm = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&mut tm).ok()?;
        if tm.width > max as f32 {
            let sign = self.factory.CreateEllipsisTrimmingSign(&format).ok()?;
            layout
                .SetTrimming(
                    &DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        ..Default::default()
                    },
                    &sign,
                )
                .ok()?;
            layout.GetMetrics(&mut tm).ok()?;
        }
        let mut lines = [DWRITE_LINE_METRICS::default()];
        let mut count = 0;
        layout.GetLineMetrics(Some(&mut lines), &mut count).ok()?;
        let renderer = ComObject::new(Ink {
            factory: self.factory.clone(),
            masks: RefCell::new(Vec::new()),
        });
        let origin = (face.cap_ratio * em * 0.5).round() - lines[0].baseline;
        layout
            .Draw(
                None,
                &renderer.to_interface::<IDWriteTextRenderer>(),
                0.,
                origin,
            )
            .ok()?;
        let masks = renderer.get().masks.borrow();
        let left = masks.iter().map(|m| m.bounds.x).min()?;
        let top = masks.iter().map(|m| m.bounds.y).min()?;
        let w = masks.iter().map(|m| m.bounds.end().0).max()? - left;
        let h = masks.iter().map(|m| m.bounds.end().1).max()? - top;
        if w > 16384 || h > 1024 {
            return None;
        }
        let mut image = Image::new(w, h, 0);
        for m in masks.iter() {
            let b = m.bounds;
            for (row, line) in m.alpha.chunks_exact(b.w as usize).enumerate() {
                let start = ((b.y - top + row as i32) * w + b.x - left) as usize;
                for (p, &a) in image.pixels[start..].iter_mut().zip(line) {
                    // Keep thin details solid while retaining antialiasing at both edges.
                    let a = u32::from(a);
                    let a = if em <= 19. {
                        a + (a * (255 - a) + 2048) / 4096
                    } else {
                        a
                    };
                    let a = (a * (color >> 24) + 127) / 255;
                    if a == 0 {
                        continue;
                    }
                    let chan = |shift: u32| (((color >> shift & 255) * a + 127) / 255) << shift;
                    if a > (*p >> 24) {
                        *p = (a << 24) | chan(16) | chan(8) | chan(0)
                    }
                }
            }
        }
        Some((image, tm.width.round() as i32, left, top))
    }
}
impl Drop for Fonts {
    fn drop(&mut self) {
        unsafe {
            let _ = self.factory.UnregisterFontFileLoader(&self.loader);
        }
    }
}

thread_local! {static FONTS:Option<Fonts>=unsafe{Fonts::new().ok()};}

pub fn label(
    rect: R,
    s: &str,
    size: f32,
    color: u32,
    align: i32,
    bold: bool,
) -> Option<(Image, R)> {
    if s.trim().is_empty() || rect.w < 3 || !(1.0..=256.).contains(&size) {
        return None;
    }
    FONTS.with(|f| unsafe {
        let (img, width, dx, dy) = f.as_ref()?.raster(s, size, bold, rect.w - 2, color)?;
        let x = rect.x
            + match align {
                1 => (rect.w - width) / 2,
                2 => rect.w - width - 1,
                _ => 1,
            };
        let area = r(x + dx, rect.y + rect.h / 2 + dy, img.w, img.h);
        Some((img, area))
    })
}

#[test]
fn inter_cyrillic() {
    for k in [1., 1.25, 1.5, 2.] {
        for b in [true, false] {
            let (im, area) = label(
                r(0, 0, (185. * k) as i32, (40. * k) as i32),
                "Произвольная форма",
                15. * k,
                0xffffffff,
                0,
                b,
            )
            .expect("Inter and DirectWrite");
            println!("Inter {k}x bold={b}: {area:?}");
            assert!(im.pixels.iter().any(|&p| p >> 24 > 235));
            assert!(im.w > (135. * k) as i32 && area.y >= 0 && area.end().1 <= (40. * k) as i32);
        }
    }
}
#[test]
fn text_mask_is_drawn_at_native_resolution() {
    crate::draw::start();
    for k in [1.0f32, 1.25, 1.5, 2.] {
        let text = "Настройки перенесены.";
        let mut canvas = Image::new(720, 100, 0);
        let a = r(10, 4, 300, 40);
        let scaled = |n: i32| (n as f32 * k).round() as i32;
        let rect = r(
            scaled(a.x),
            scaled(a.y),
            scaled(a.x + a.w) - scaled(a.x),
            scaled(a.y + a.h) - scaled(a.y),
        );
        let (reference, area) = label(rect, text, 14. * k, 0xffffffff, 0, false).unwrap();
        {
            let paint = canvas.paint();
            paint.transform(0, 0, k);
            paint.text(a, text, 14, 0xffffffff);
        }
        let drawn = canvas.crop(area);
        assert_eq!(drawn.area(), reference.area());
        assert!(
            drawn
                .pixels
                .iter()
                .zip(&reference.pixels)
                .all(|(&x, &y)| (x >> 24).abs_diff(y >> 24) <= 1),
            "blurred at {k}x"
        );
    }
}
#[test]
fn trimming_respects_clusters() {
    let (_, a) = label(
        r(0, 0, 80, 40),
        "Съёмка экрана и видео",
        15.,
        0xffffffff,
        0,
        false,
    )
    .unwrap();
    assert!(a.end().0 <= 80);
    let (a, _) = label(
        r(0, 0, 300, 40),
        "Настрои\u{306}ки",
        16.,
        0xffffffff,
        0,
        false,
    )
    .unwrap();
    let (b, _) = label(r(0, 0, 300, 40), "Настройки", 16., 0xffffffff, 0, false).unwrap();
    assert!(a.w.abs_diff(b.w) <= 1);
}
