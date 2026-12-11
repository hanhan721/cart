use super::super::native::{DeleteObject, Handle, Rect, SelectObject};
use std::ffi::c_void;
use std::ptr::{copy_nonoverlapping, null_mut};

const TILE: i32 = 128;
const SIDE: i32 = TILE * 2;
// The four quadrants of the prototype's embedded sprite, premultiplied BGRA
// in top-down order so AlphaBlend can use the source transparency directly.
const ART: &[u8; (SIDE * SIDE * 4) as usize] = include_bytes!("tools.bgra");

#[repr(C)]
struct BitmapInfo {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    depth: u16,
    compression: u32,
    image_size: u32,
    x_pixels_per_meter: i32,
    y_pixels_per_meter: i32,
    colors_used: u32,
    important_colors: u32,
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateDIBSection(
        dc: Handle,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: Handle,
        offset: u32,
    ) -> Handle;
    fn CreateCompatibleDC(dc: Handle) -> Handle;
    fn DeleteDC(dc: Handle) -> i32;
}

#[repr(C)]
struct Blend {
    operation: u8,
    flags: u8,
    opacity: u8,
    alpha_format: u8,
}

#[link(name = "msimg32")]
unsafe extern "system" {
    fn AlphaBlend(
        dc: Handle,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        source: Handle,
        sx: i32,
        sy: i32,
        source_width: i32,
        source_height: i32,
        blend: Blend,
    ) -> i32;
}

struct Sprite(Handle);

impl Sprite {
    fn new() -> Self {
        let info = BitmapInfo {
            size: size_of::<BitmapInfo>() as u32,
            width: SIDE,
            height: -SIDE,
            planes: 1,
            depth: 32,
            compression: 0,
            image_size: ART.len() as u32,
            x_pixels_per_meter: 0,
            y_pixels_per_meter: 0,
            colors_used: 0,
            important_colors: 0,
        };
        let mut bits = null_mut();
        unsafe {
            let bitmap = CreateDIBSection(null_mut(), &info, 0, &mut bits, null_mut(), 0);
            if !bitmap.is_null() {
                copy_nonoverlapping(ART.as_ptr(), bits.cast(), ART.len());
            }
            Self(bitmap)
        }
    }
}

impl Drop for Sprite {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { DeleteObject(self.0) };
        }
    }
}

thread_local! { static SPRITE: Sprite = Sprite::new(); }

pub(super) fn draw(dc: Handle, area: Rect, key: &str) -> bool {
    let (sx, sy) = match key {
        "java" => (0, 0),
        "node" => (TILE, 0),
        "go" => (0, TILE),
        "python" => (TILE, TILE),
        _ => return false,
    };
    let width = area.right - area.left;
    let height = area.bottom - area.top;
    if width <= 0 || height <= 0 {
        return false;
    }
    SPRITE.with(|sprite| unsafe {
        if sprite.0.is_null() {
            return false;
        }
        let source = CreateCompatibleDC(dc);
        if source.is_null() {
            return false;
        }
        let previous = SelectObject(source, sprite.0);
        let drawn = AlphaBlend(
            dc,
            area.left,
            area.top,
            width,
            height,
            source,
            sx,
            sy,
            TILE,
            TILE,
            Blend {
                operation: 0,
                flags: 0,
                opacity: 255,
                alpha_format: 1,
            },
        ) != 0;
        SelectObject(source, previous);
        DeleteDC(source);
        drawn
    })
}
