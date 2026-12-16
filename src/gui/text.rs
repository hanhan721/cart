//! DirectWrite labels composited into the existing GDI+ frame at physical resolution.
use super::{FONT_FACE, Graphics, Image, R, Text, wide};
use std::{
    collections::HashMap,
    ptr::{null, null_mut},
};
use windows::{
    Win32::{
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Imaging::*,
        },
        System::Com::*,
    },
    core::{PCWSTR, Result, w},
};
use windows_sys::Win32::Graphics::GdiPlus::{
    CoordinateSpaceDevice, CoordinateSpaceWorld, GdipCreateBitmapFromScan0, GdipDrawImageRectI,
    GdipResetWorldTransform, GdipTransformPoints, PointF,
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct Key {
    text: String,
    style: Text,
    color: u32,
    width: i32,
    height: i32,
    scale: u32,
    align: i32,
}

struct Label {
    last_use: u64,
    image: Image,
    // GDI+ borrows this memory until the image above is disposed.
    pixels: Vec<u8>,
}

pub(super) struct Renderer {
    write: IDWriteFactory2,
    params: IDWriteRenderingParams2,
    draw: ID2D1Factory,
    imaging: IWICImagingFactory,
    formats: HashMap<Text, IDWriteTextFormat>,
    labels: HashMap<Key, Label>,
    clock: u64,
    bytes: usize,
    _apartment: Apartment,
}

impl Renderer {
    pub fn new() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let apartment = Apartment;
            let write: IDWriteFactory2 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let params = write.CreateCustomRenderingParams(
                2.2,
                0.,
                0.5,
                0.,
                DWRITE_PIXEL_GEOMETRY_FLAT,
                DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
                DWRITE_GRID_FIT_MODE_DISABLED,
            )?;
            Ok(Self {
                write,
                params,
                draw: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                imaging: CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?,
                formats: HashMap::new(),
                labels: HashMap::new(),
                clock: 0,
                bytes: 0,
                _apartment: apartment,
            })
        }
    }

    fn layout(
        &mut self,
        text: &str,
        style: Text,
        width: f32,
        height: f32,
    ) -> Result<IDWriteTextLayout> {
        unsafe {
            if let std::collections::hash_map::Entry::Vacant(entry) = self.formats.entry(style) {
                let format = self.write.CreateTextFormat(
                    PCWSTR(wide(FONT_FACE).as_ptr()),
                    None,
                    if style.weight >= 700 {
                        DWRITE_FONT_WEIGHT_BOLD
                    } else if style.weight >= 600 {
                        DWRITE_FONT_WEIGHT_SEMI_BOLD
                    } else {
                        DWRITE_FONT_WEIGHT_NORMAL
                    },
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    style.size as f32,
                    w!("zh-CN"),
                )?;
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                let dots = self.write.CreateEllipsisTrimmingSign(&format)?;
                format.SetTrimming(
                    &DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        ..Default::default()
                    },
                    &dots,
                )?;
                entry.insert(format);
            }
            let utf16: Vec<_> = text.encode_utf16().collect();
            self.write
                .CreateTextLayout(&utf16, &self.formats[&style], width, height)
        }
    }

    pub fn width(&mut self, text: &str, style: Text) -> Result<f32> {
        let layout = self.layout(text, style, 65536., 256.)?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        unsafe {
            layout.GetMetrics(&mut metrics)?;
        }
        Ok(metrics.widthIncludingTrailingWhitespace)
    }

    // DirectWrite reports UTF-16 lengths. Keep byte offsets into the original
    // path so that neither surrogate pairs nor visual wraps leak into copies.
    pub fn clusters(&mut self, text: &str, style: Text) -> Result<Vec<(usize, f32)>> {
        let layout = self.layout(text, style, 1_000_000., 256.)?;
        let mut metrics = vec![DWRITE_CLUSTER_METRICS::default(); text.encode_utf16().count()];
        let mut count = 0;
        unsafe {
            layout.GetClusterMetrics(Some(&mut metrics), &mut count)?;
        }
        let mut chars = text.char_indices();
        let mut result = Vec::with_capacity(count as usize);
        for cluster in metrics.into_iter().take(count as usize) {
            let mut remaining = cluster.length as usize;
            let mut end = 0;
            while remaining > 0 {
                let Some((offset, ch)) = chars.next() else {
                    break;
                };
                end = offset + ch.len_utf8();
                remaining = remaining.saturating_sub(ch.len_utf16());
            }
            result.push((end, cluster.width));
        }
        Ok(result)
    }

    fn rasterize(&mut self, key: &Key, scale: f32) -> Result<Label> {
        let (w, h) = (key.width as u32, key.height as u32);
        let layout = self.layout(&key.text, key.style, w as f32 / scale, h as f32 / scale)?;
        unsafe {
            layout.SetTextAlignment(match key.align {
                1 => DWRITE_TEXT_ALIGNMENT_CENTER,
                2 => DWRITE_TEXT_ALIGNMENT_TRAILING,
                _ => DWRITE_TEXT_ALIGNMENT_LEADING,
            })?;
            let bitmap = self.imaging.CreateBitmap(
                w,
                h,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?;
            let target = self.draw.CreateWicBitmapRenderTarget(
                &bitmap,
                &D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96. * scale,
                    dpiY: 96. * scale,
                    ..Default::default()
                },
            )?;
            let channel = |shift: u32| ((key.color >> shift) & 255) as f32 / 255.;
            let brush = target.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: channel(16),
                    g: channel(8),
                    b: channel(0),
                    a: channel(24),
                },
                None,
            )?;
            // Subpixel color fringes would survive transparent overlays and fades.
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            target.SetTextRenderingParams(&self.params);
            target.BeginDraw();
            target.Clear(None);
            target.DrawTextLayout(
                Default::default(),
                &layout,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
            target.EndDraw(None, None)?;
            let mut pixels = vec![0; (w * h * 4) as usize];
            bitmap.CopyPixels(null(), w * 4, &mut pixels)?;
            let mut raw = null_mut();
            const PARGB32: i32 = 0x000e200b;
            if GdipCreateBitmapFromScan0(
                key.width,
                key.height,
                key.width * 4,
                PARGB32,
                pixels.as_ptr(),
                &mut raw,
            ) != 0
            {
                return Err(windows::core::Error::from(
                    windows::Win32::Foundation::E_FAIL,
                ));
            }
            Ok(Label {
                last_use: self.clock,
                image: Image(raw),
                pixels,
            })
        }
    }

    pub fn paint(
        &mut self,
        g: &Graphics,
        b: R,
        text: &str,
        style: Text,
        color: u32,
        align: i32,
    ) -> bool {
        // Cache at monitor DPI. Dialog zoom changes only the destination rectangle.
        let scale = g.dpi_scale();
        let mut points = [
            PointF { X: b.x, Y: b.y },
            PointF {
                X: b.x + b.w,
                Y: b.y + b.h,
            },
        ];
        unsafe {
            if GdipTransformPoints(
                g.0,
                CoordinateSpaceDevice,
                CoordinateSpaceWorld,
                points.as_mut_ptr(),
                2,
            ) != 0
            {
                return false;
            }
        }
        let (width, height) = ((b.w * scale).round() as i32, (b.h * scale).round() as i32);
        if width <= 0 || height <= 0 || i64::from(width) * i64::from(height) > 2_000_000 {
            return false;
        }
        let key = Key {
            text: text.into(),
            style,
            color,
            width,
            height,
            scale: scale.to_bits(),
            align,
        };
        self.clock += 1;
        let label = if let Some(label) = self.labels.get_mut(&key) {
            label.last_use = self.clock;
            label
        } else {
            let Ok(label) = self.rasterize(&key, scale) else {
                return false;
            };
            // At most 512 entries. Only scan on eviction, never on a cache hit.
            while self.bytes + label.pixels.len() > 16 * 1024 * 1024 || self.labels.len() >= 512 {
                let Some((oldest, _)) = self.labels.iter().min_by_key(|(_, value)| value.last_use)
                else {
                    return false;
                };
                let oldest = oldest.clone();
                self.bytes -= self.labels.remove(&oldest).unwrap().pixels.len();
            }
            self.bytes += label.pixels.len();
            self.labels.entry(key).or_insert(label)
        };
        let state = g.save();
        let status = unsafe {
            GdipResetWorldTransform(g.0);
            GdipDrawImageRectI(
                g.0,
                label.image.0.cast(),
                points[0].X.round() as i32,
                points[0].Y.round() as i32,
                (points[1].X - points[0].X).round() as i32,
                (points[1].Y - points[0].Y).round() as i32,
            )
        };
        g.restore(state);
        status == 0
    }
}

#[test]
fn gui_zoom_reuses_the_label_at_each_monitor_dpi() {
    use super::{Assets, INK, r};
    let assets = Assets::new();
    let layer = Image::blank(200, 60);
    let mut renderer = assets.text.as_ref().unwrap().borrow_mut();
    for (index, dpi) in [1., 1.25, 1.5].into_iter().enumerate() {
        for zoom in [0.97, 0.985, 1.] {
            let g = layer.graphics_at(dpi);
            g.scale(zoom, zoom);
            assert!(renderer.paint(&g, r(0., 0., 100., 32.), "确认安装", Text::BODY, INK, 1));
            assert_eq!(renderer.labels.len(), index + 1);
        }
    }
}

#[test]
fn gui_chinese_label_respects_scaled_clip_on_transparent_layer() {
    use super::{Assets, INK, r};
    use windows_sys::Win32::Graphics::GdiPlus::GdipBitmapGetPixel;

    let assets = Assets::new();
    let layer = Image::blank(120, 48);
    {
        let g = layer.graphics_at(1.5);
        g.translate(8., 0.);
        g.clip(r(0., 0., 28., 32.));
        let mut renderer = assets.text.as_ref().unwrap().borrow_mut();
        assert!(renderer.paint(&g, r(0., 0., 64., 32.), "安装版本", Text::BODY, INK, 0));
    }
    let mut visible = 0;
    for y in 0..48 {
        for x in 0..120 {
            let mut pixel = 0;
            unsafe {
                assert_eq!(GdipBitmapGetPixel(layer.0, x, y, &mut pixel), 0);
            }
            if pixel >> 24 != 0 {
                assert!((12..54).contains(&x));
                visible += 1;
            }
        }
    }
    assert!(visible > 0);
}
