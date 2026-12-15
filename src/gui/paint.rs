use std::{
    cell::RefCell,
    collections::HashMap,
    ptr::{null, null_mut},
};
use windows_sys::Win32::Graphics::GdiPlus::*;

#[path = "text.rs"]
mod text;

pub const FONT_FACE: &str = "Microsoft YaHei UI";
#[derive(Clone, Copy, Hash, Eq, PartialEq)]
pub struct Text {
    pub size: i32,
    bold: bool,
}
impl Text {
    const fn regular(size: i32) -> Self {
        Self { size, bold: false }
    }
    const fn strong(size: i32) -> Self {
        Self { size, bold: true }
    }
    pub const CAPTION: Self = Self::regular(12);
    pub const NOTE: Self = Self::regular(13);
    pub const BODY: Self = Self::regular(14);
    pub const NAV: Self = Self::regular(15);
    pub const ITEM: Self = Self::regular(16);
    pub const SECTION: Self = Self::strong(16);
    pub const VERSION: Self = Self::strong(18);
    pub const DIALOG: Self = Self::strong(20);
    pub const HEADLINE: Self = Self::strong(22);
    pub const TOOL: Self = Self::strong(24);
    pub const PAGE: Self = Self::strong(26);
}

pub const BG: u32 = 0xfffcfbf8;
pub const PAPER: u32 = 0xffffffff;
pub const SIDE: u32 = 0xfff2f0eb;
pub const SOFT: u32 = 0xfff5f3ef;
pub const LINE: u32 = 0xffe5e2dc;
pub const INK: u32 = 0xff282823;
pub const MUTED: u32 = 0xff68665f;
pub const RED: u32 = 0xffb6371e;
pub const PEACH: u32 = 0xfffbebe3;
pub const GREEN: u32 = 0xff326447;
pub const WASH: [u32; 4] = [0xfff9e8d9, 0xffe8eedf, 0xffe4eef1, 0xfff7efd9];
pub const TONE: [u32; 4] = [0xff4e3024, 0xff2c442e, 0xff254450, 0xff534424];
pub fn tool_wash(i: usize) -> u32 {
    WASH.get(i).copied().unwrap_or(SOFT)
}
pub fn tool_tone(i: usize) -> u32 {
    TONE.get(i).copied().unwrap_or(INK)
}
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    [0, 8, 16, 24].into_iter().fold(0, |v, s| {
        let x = ((a >> s) & 255) as f32;
        let y = ((b >> s) & 255) as f32;
        v | (((x + (y - x) * t.clamp(0., 1.)).round() as u32) << s)
    })
}
#[derive(Clone, Copy, Default, Debug)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub fn r(x: f32, y: f32, w: f32, h: f32) -> R {
    R { x, y, w, h }
}
impl R {
    pub fn inset(self, n: f32) -> R {
        r(
            self.x + n,
            self.y + n,
            (self.w - 2. * n).max(0.),
            (self.h - 2. * n).max(0.),
        )
    }
    pub fn shift(self, x: f32, y: f32) -> R {
        r(self.x + x, self.y + y, self.w, self.h)
    }
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    pub fn intersect(self, b: R) -> R {
        let x = self.x.max(b.x);
        let y = self.y.max(b.y);
        r(
            x,
            y,
            (self.x + self.w).min(b.x + b.w) - x,
            (self.y + self.h).min(b.y + b.h) - y,
        )
    }
    fn raw(self) -> RectF {
        RectF {
            X: self.x,
            Y: self.y,
            Width: self.w,
            Height: self.h,
        }
    }
}
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
pub struct Image(pub *mut GpBitmap);
impl Image {
    pub fn blank(w: i32, h: i32) -> Self {
        unsafe {
            let mut b = null_mut();
            GdipCreateBitmapFromScan0(w.max(1), h.max(1), 0, 0x26200a, null(), &mut b);
            Self(b)
        }
    }
    pub fn graphics(&self) -> Graphics {
        self.graphics_at(1.)
    }
    pub fn graphics_at(&self, dpi_scale: f32) -> Graphics {
        unsafe {
            let mut g = null_mut();
            GdipGetImageGraphicsContext(self.0.cast(), &mut g);
            let graphics = Graphics(g, dpi_scale);
            GdipSetPageUnit(g, UnitPixel);
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
            GdipSetTextRenderingHint(g, TextRenderingHintAntiAliasGridFit);
            if dpi_scale != 1. {
                graphics.scale(dpi_scale, dpi_scale);
            }
            graphics
        }
    }
}
impl Drop for Image {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_null() {
                GdipDisposeImage(self.0.cast());
            }
        }
    }
}
pub struct Graphics(pub *mut GpGraphics, f32);
impl Graphics {
    pub fn clear(&self, color: u32) {
        unsafe {
            GdipGraphicsClear(self.0, color);
        }
    }
    pub fn dpi_scale(&self) -> f32 {
        self.1
    }
    pub fn visible(&self, b: R) -> bool {
        unsafe {
            let mut visible = 0;
            GdipIsVisibleRect(self.0, b.x, b.y, b.w, b.h, &mut visible) != 0 || visible != 0
        }
    }
    pub fn image(&self, b: &Image, d: R, s: R) {
        self.image_alpha(b, d, s, 1.);
    }
    pub fn image_alpha(&self, b: &Image, d: R, s: R, opacity: f32) {
        unsafe {
            let mut attributes = null_mut();
            if opacity < 1. {
                let mut matrix = ColorMatrix { m: [0.; 25] };
                for k in [0, 6, 12, 24] {
                    matrix.m[k] = 1.;
                }
                matrix.m[18] = opacity.clamp(0., 1.);
                GdipCreateImageAttributes(&mut attributes);
                GdipSetImageAttributesColorMatrix(
                    attributes,
                    ColorAdjustTypeBitmap,
                    1,
                    &matrix,
                    null(),
                    ColorMatrixFlagsDefault,
                );
            }
            GdipDrawImageRectRect(
                self.0,
                b.0.cast(),
                d.x,
                d.y,
                d.w,
                d.h,
                s.x,
                s.y,
                s.w,
                s.h,
                UnitPixel,
                attributes,
                0,
                null_mut(),
            );
            if !attributes.is_null() {
                GdipDisposeImageAttributes(attributes);
            }
        }
    }
    pub fn scale(&self, x: f32, y: f32) {
        unsafe {
            GdipScaleWorldTransform(self.0, x, y, MatrixOrderPrepend);
        }
    }
    pub fn translate(&self, x: f32, y: f32) {
        unsafe {
            GdipTranslateWorldTransform(self.0, x, y, MatrixOrderPrepend);
        }
    }
    pub fn rotate(&self, a: f32) {
        unsafe {
            GdipRotateWorldTransform(self.0, a, MatrixOrderPrepend);
        }
    }
    pub fn clip(&self, b: R) {
        unsafe {
            GdipSetClipRect(self.0, b.x, b.y, b.w, b.h, CombineModeIntersect);
        }
    }
    pub fn save(&self) -> u32 {
        unsafe {
            let mut s = 0;
            GdipSaveGraphics(self.0, &mut s);
            s
        }
    }
    pub fn restore(&self, s: u32) {
        unsafe {
            GdipRestoreGraphics(self.0, s);
        }
    }
}
impl Drop for Graphics {
    fn drop(&mut self) {
        unsafe {
            GdipDeleteGraphics(self.0);
        }
    }
}
pub struct Assets {
    text: Option<RefCell<text::Renderer>>,
    family: *mut GpFontFamily,
    fonts: RefCell<HashMap<(i32, bool), *mut GpFont>>,
    mono_font: *mut GpFont,
    mono_format: *mut GpStringFormat,
    art: Image,
    token: usize,
}
impl Assets {
    pub fn new() -> Self {
        unsafe {
            let mut token = 0;
            let input = GdiplusStartupInput {
                GdiplusVersion: 1,
                DebugEventCallback: 0,
                SuppressBackgroundThread: 0,
                SuppressExternalCodecs: 0,
            };
            assert_eq!(GdiplusStartup(&mut token, &input, null_mut()), 0);
            let mut family = null_mut();
            GdipCreateFontFamilyFromName(wide(FONT_FACE).as_ptr(), null_mut(), &mut family);
            if family.is_null() {
                GdipGetGenericFontFamilySansSerif(&mut family);
            }
            let mut mono_family = null_mut();
            GdipCreateFontFamilyFromName(wide("Consolas").as_ptr(), null_mut(), &mut mono_family);
            if mono_family.is_null() {
                GdipGetGenericFontFamilyMonospace(&mut mono_family);
            }
            let mut mono_font = null_mut();
            GdipCreateFont(
                mono_family,
                13.,
                FontStyleRegular,
                UnitPixel,
                &mut mono_font,
            );
            GdipDeleteFontFamily(mono_family);
            let mut mono_format = null_mut();
            GdipCreateStringFormat(StringFormatFlagsLineLimit, 0, &mut mono_format);
            GdipSetStringFormatTrimming(mono_format, StringTrimmingEllipsisCharacter);
            let mut b = null_mut();
            let art = include_bytes!("tool-art.bgra");
            GdipCreateBitmapFromScan0(320, 320, 1280, 0x26200a, art.as_ptr(), &mut b);
            Self {
                text: text::Renderer::new().ok().map(RefCell::new),
                family,
                fonts: Default::default(),
                mono_font,
                mono_format,
                art: Image(b),
                token,
            }
        }
    }
}
impl Drop for Assets {
    fn drop(&mut self) {
        unsafe {
            drop(self.text.take());
            for (_, f) in self.fonts.get_mut().drain() {
                GdipDeleteFont(f);
            }
            GdipDeleteFontFamily(self.family);
            GdipDeleteFont(self.mono_font);
            GdipDeleteStringFormat(self.mono_format);
            GdipDisposeImage(self.art.0.cast());
            self.art.0 = null_mut();
            GdiplusShutdown(self.token);
        }
    }
}
pub struct Draw<'a> {
    pub g: Graphics,
    pub assets: &'a Assets,
}
impl Draw<'_> {
    pub fn box_(&self, b: R, rad: f32, color: u32, border: u32) {
        self.gradient(b, rad, color, color, border)
    }
    pub fn gradient(&self, b: R, rad: f32, a: u32, z: u32, border: u32) {
        if b.w <= 0. || b.h <= 0. || !self.g.visible(b.inset(-2.)) {
            return;
        }
        unsafe {
            let mut path = null_mut();
            GdipCreatePath(FillModeWinding, &mut path);
            let d = (rad * 2.).min(b.w).min(b.h);
            if d < 1. {
                GdipAddPathRectangle(path, b.x, b.y, b.w, b.h);
            } else {
                for (x, y, angle) in [
                    (b.x, b.y, 180.),
                    (b.x + b.w - d, b.y, 270.),
                    (b.x + b.w - d, b.y + b.h - d, 0.),
                    (b.x, b.y + b.h - d, 90.),
                ] {
                    GdipAddPathArc(path, x, y, d, d, angle, 90.);
                }
                GdipClosePathFigure(path);
            }
            let brush = if a == z {
                let mut v = null_mut();
                GdipCreateSolidFill(a, &mut v);
                v.cast()
            } else {
                let mut v = null_mut();
                GdipCreateLineBrushFromRect(
                    &b.raw(),
                    a,
                    z,
                    LinearGradientModeHorizontal,
                    WrapModeTileFlipXY,
                    &mut v,
                );
                v.cast()
            };
            GdipFillPath(self.g.0, brush, path);
            GdipDeleteBrush(brush);
            if border != 0 {
                let mut pen = null_mut();
                GdipCreatePen1(border, 1., UnitPixel, &mut pen);
                GdipDrawPath(self.g.0, pen, path);
                GdipDeletePen(pen);
            }
            GdipDeletePath(path);
        }
    }
    fn font(&self, size: i32, bold: bool) -> *mut GpFont {
        *self
            .assets
            .fonts
            .borrow_mut()
            .entry((size, bold))
            .or_insert_with(|| {
                let mut f = null_mut();
                unsafe {
                    GdipCreateFont(
                        self.assets.family,
                        size as f32,
                        bold as i32,
                        UnitPixel,
                        &mut f,
                    );
                }
                f
            })
    }
    /// Natural width of a single line, so layouts can size label columns from the text.
    pub fn text_width(&self, s: &str, style: Text) -> f32 {
        if let Some(renderer) = &self.assets.text
            && let Result::Ok(width) = renderer.borrow_mut().width(s, style)
        {
            return width;
        }
        let Text { size, bold } = style;
        unsafe {
            let mut fmt = null_mut();
            GdipCreateStringFormat(StringFormatFlagsNoWrap, 0, &mut fmt);
            let mut bounds = r(0., 0., 0., 0.).raw();
            GdipMeasureString(
                self.g.0,
                wide(s).as_ptr(),
                -1,
                self.font(size, bold),
                &r(0., 0., 4096., 4096.).raw(),
                fmt,
                &mut bounds,
                null_mut(),
                null_mut(),
            );
            GdipDeleteStringFormat(fmt);
            bounds.Width
        }
    }
    pub fn label(&self, b: R, s: &str, style: Text, c: u32, align: i32) {
        if s.is_empty() || b.w <= 0. || b.h <= 0. || !self.g.visible(b) {
            return;
        }
        if let Some(renderer) = &self.assets.text
            && renderer.borrow_mut().paint(&self.g, b, s, style, c, align)
        {
            return;
        }
        // Retain GDI+ if the native text renderer is unavailable.
        let Text { size, bold } = style;
        unsafe {
            let font = self.font(size, bold);
            let mut fmt = null_mut();
            GdipCreateStringFormat(StringFormatFlagsNoWrap, 0, &mut fmt);
            GdipSetStringFormatAlign(fmt, align);
            GdipSetStringFormatLineAlign(fmt, StringAlignmentCenter);
            GdipSetStringFormatTrimming(fmt, StringTrimmingEllipsisCharacter);
            let mut brush = null_mut();
            GdipCreateSolidFill(c, &mut brush);
            GdipDrawString(
                self.g.0,
                wide(s).as_ptr(),
                -1,
                font,
                &b.raw(),
                fmt,
                brush.cast(),
            );
            GdipDeleteBrush(brush.cast());
            GdipDeleteStringFormat(fmt);
        }
    }
    pub fn mono_height(&self, width: f32, s: &str) -> f32 {
        unsafe {
            let mut bounds = r(0., 0., 0., 0.).raw();
            GdipMeasureString(
                self.g.0,
                wide(s).as_ptr(),
                -1,
                self.assets.mono_font,
                &r(0., 0., width, 0.).raw(),
                self.assets.mono_format,
                &mut bounds,
                null_mut(),
                null_mut(),
            );
            bounds.Height.ceil() + 2.
        }
    }
    pub fn mono_char_width(&self) -> f32 {
        const SAMPLE: &str = "0000000000000000000000000000000000000000000000000000000000000000";
        unsafe {
            let mut bounds = r(0., 0., 0., 0.).raw();
            GdipMeasureString(
                self.g.0,
                wide(SAMPLE).as_ptr(),
                -1,
                self.assets.mono_font,
                &r(0., 0., 4096., 4096.).raw(),
                self.assets.mono_format,
                &mut bounds,
                null_mut(),
                null_mut(),
            );
            bounds.Width / SAMPLE.len() as f32
        }
    }
    /// Break a monospace value at path separators so version numbers stay intact.
    pub fn wrap_mono(&self, width: f32, s: &str) -> String {
        let advance = self.mono_char_width();
        if !(advance > 0.) {
            return s.to_owned();
        }
        let max = ((width / advance).floor() as usize).max(1);
        s.split('\n')
            .map(|line| wrap_line(line, max))
            .collect::<Vec<_>>()
            .join("\n")
    }
    pub fn mono_label(&self, b: R, s: &str) {
        unsafe {
            let mut brush = null_mut();
            GdipCreateSolidFill(INK, &mut brush);
            GdipDrawString(
                self.g.0,
                wide(s).as_ptr(),
                -1,
                self.assets.mono_font,
                &b.raw(),
                self.assets.mono_format,
                brush.cast(),
            );
            GdipDeleteBrush(brush.cast());
        }
    }
    pub fn art(&self, i: usize, b: R, angle: f32) {
        if i >= WASH.len() {
            self.icon("tools", b.inset(b.w * 0.27), MUTED);
            return;
        }
        let state = self.g.save();
        self.g.translate(b.x + b.w / 2., b.y + b.h / 2.);
        self.g.rotate(angle);
        self.g.image(
            &self.assets.art,
            r(-b.w / 2., -b.h / 2., b.w, b.h),
            r((i % 2) as f32 * 160., (i / 2) as f32 * 160., 160., 160.),
        );
        self.g.restore(state);
    }
    pub fn line(&self, x: f32, y: f32, a: f32, b: f32, c: u32, width: f32) {
        unsafe {
            let mut p = null_mut();
            GdipCreatePen1(c, width, UnitPixel, &mut p);
            GdipDrawLine(self.g.0, p, x, y, a, b);
            GdipDeletePen(p);
        }
    }
    // All icons use the same 20-unit grid as the navigation and action controls.
    pub fn icon(&self, name: &str, b: R, c: u32) {
        let s = self.g.save();
        self.g.translate(b.x, b.y);
        self.g.scale(b.w / 20., b.h / 20.);
        let stroke = |pts: &[(f32, f32)]| {
            for p in pts.windows(2) {
                self.line(p[0].0, p[0].1, p[1].0, p[1].1, c, 1.65);
            }
        };
        match name {
            "tools" => {
                for (x, y) in [(2., 2.), (11., 2.), (2., 11.), (11., 11.)] {
                    self.box_(r(x, y, 7., 7.), 2., c, 0)
                }
            }
            "folder" => {
                stroke(&[
                    (2., 6.),
                    (2., 4.),
                    (8., 4.),
                    (10., 6.),
                    (18., 6.),
                    (18., 16.),
                    (2., 16.),
                    (2., 6.),
                ]);
            }
            "settings" => {
                stroke(&[(2., 6.), (18., 6.)]);
                stroke(&[(2., 14.), (18., 14.)]);
                self.box_(r(5., 3., 5., 6.), 2., c, 0);
                self.box_(r(12., 11., 5., 6.), 2., c, 0)
            }
            "download" => {
                stroke(&[(10., 2.), (10., 12.)]);
                stroke(&[(6., 8.), (10., 12.), (14., 8.)]);
                stroke(&[(3., 12.), (3., 17.), (17., 17.), (17., 12.)]);
            }
            "back" => {
                stroke(&[(9., 4.), (3., 10.), (9., 16.)]);
                stroke(&[(3., 10.), (17., 10.)]);
            }
            "next" => stroke(&[(7., 4.), (13., 10.), (7., 16.)]),
            "down" => stroke(&[(4., 7.), (10., 13.), (16., 7.)]),
            "check" => stroke(&[(3., 10.), (8., 15.), (17., 5.)]),
            "close" => {
                stroke(&[(4., 4.), (16., 16.)]);
                stroke(&[(16., 4.), (4., 16.)]);
            }
            "plus" => {
                stroke(&[(10., 3.), (10., 17.)]);
                stroke(&[(3., 10.), (17., 10.)]);
            }
            "search" => {
                self.box_(r(2., 2., 11., 11.), 6., 0, c);
                stroke(&[(12., 12.), (17., 17.)]);
            }
            "refresh" => {
                unsafe {
                    let mut p = null_mut();
                    GdipCreatePen1(c, 1.8, UnitPixel, &mut p);
                    GdipDrawArc(self.g.0, p, 3., 3., 14., 14., 28., 287.);
                    GdipDeletePen(p);
                }
                stroke(&[(17., 3.), (17., 7.), (13., 7.)]);
            }
            "terminal" => {
                self.box_(r(1., 3., 18., 14.), 2., 0, c);
                stroke(&[(4., 7.), (7., 10.), (4., 13.)]);
                stroke(&[(9., 13.), (14., 13.)]);
            }
            "min" => stroke(&[(4., 10.), (16., 10.)]),
            "max" => self.box_(r(4., 4., 12., 12.), 1., 0, c),
            _ => {
                self.box_(r(3., 3., 14., 14.), 2., 0, c);
                stroke(&[(5., 7.), (15., 7.)]);
                if name == "log" {
                    stroke(&[(6., 11.), (13., 11.)]);
                }
            }
        }
        self.g.restore(s);
    }
}

/// Greedy wrap that prefers breaks after `\`, `/` and spaces, and only splits a
/// chunk mid-way when the chunk alone cannot fit on a line.
fn wrap_line(line: &str, max: usize) -> String {
    let mut chunks: Vec<String> = Vec::new();
    let mut chunk = String::new();
    for c in line.chars() {
        chunk.push(c);
        if matches!(c, '\\' | '/' | ' ') {
            chunks.push(std::mem::take(&mut chunk));
        }
    }
    if !chunk.is_empty() {
        chunks.push(chunk);
    }
    let mut out = String::new();
    let mut current = String::new();
    let mut len = 0usize;
    for chunk in chunks {
        let mut chars: Vec<char> = chunk.chars().collect();
        if len > 0 && len + chars.len() > max {
            out.push_str(&current);
            out.push('\n');
            current.clear();
            len = 0;
        }
        while chars.len() > max - len {
            let take = max - len;
            if take == 0 {
                out.push_str(&current);
                out.push('\n');
                current.clear();
                len = 0;
                continue;
            }
            current.extend(chars.drain(..take));
            out.push_str(&current);
            out.push('\n');
            current.clear();
            len = 0;
        }
        current.extend(chars.iter());
        len += chars.len();
    }
    out.push_str(&current);
    out
}
