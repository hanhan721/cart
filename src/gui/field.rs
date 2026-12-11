use super::native::*;
use std::io;
use std::ptr::null;

type Subclass = unsafe extern "system" fn(Handle, u32, usize, isize, usize, usize) -> isize;

#[repr(C)]
#[derive(Default)]
struct Paint {
    dc: Handle,
    erase: i32,
    area: Rect,
    restore: i32,
    update: i32,
    reserved: [u8; 32],
}

#[link(name = "comctl32")]
unsafe extern "system" {
    fn SetWindowSubclass(window: Handle, procedure: Subclass, id: usize, data: usize) -> i32;
    fn RemoveWindowSubclass(window: Handle, procedure: Subclass, id: usize) -> i32;
    fn DefSubclassProc(window: Handle, message: u32, word: usize, data: isize) -> isize;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn BeginPaint(window: Handle, paint: *mut Paint) -> Handle;
    fn EndPaint(window: Handle, paint: *const Paint) -> i32;
    fn GetWindowDC(window: Handle) -> Handle;
    fn ReleaseDC(window: Handle, dc: Handle) -> i32;
    fn RedrawWindow(window: Handle, area: *const Rect, region: Handle, flags: u32) -> i32;
}

pub fn edit(parent: Handle, id: u16) -> io::Result<Handle> {
    let window = control(
        parent,
        id,
        "EDIT",
        "",
        WS_TABSTOP | ES_AUTOHSCROLL | WS_BORDER,
        0,
    )?;
    unsafe { SetWindowSubclass(window, edit_proc, 1, 0) };
    Ok(window)
}

pub fn combo(parent: Handle, id: u16) -> io::Result<Handle> {
    let window = control(parent, id, "COMBOBOX", "", WS_TABSTOP | WS_VSCROLL | 3, 0)?;
    unsafe { SetWindowSubclass(window, combo_proc, 1, 0) };
    Ok(window)
}

unsafe extern "system" fn edit_proc(
    window: Handle,
    msg: u32,
    word: usize,
    data: isize,
    id: usize,
    _: usize,
) -> isize {
    unsafe {
        if msg == 0x0082 {
            // WM_NCDESTROY
            RemoveWindowSubclass(window, edit_proc, id);
        }
        let result = DefSubclassProc(window, msg, word, data);
        match msg {
            WM_SETFONT => {
                let padding = scale(GetDpiForWindow(window), 7) as isize;
                SendMessageW(window, 0x00d3, 3, padding | (padding << 16)); // EM_SETMARGINS
            }
            0x0007 | 0x0008 | 0x000a | 0x0128 => {
                // Focus, enable, and cue changes.
                RedrawWindow(window, null(), std::ptr::null_mut(), 0x0401);
            }
            0x0085 if !high_contrast() => {
                // WM_NCPAINT
                let dc = GetWindowDC(window);
                if !dc.is_null() {
                    let mut area = Rect::default();
                    GetWindowRect(window, &mut area);
                    area.right -= area.left;
                    area.bottom -= area.top;
                    area.left = 0;
                    area.top = 0;
                    let brush = CreateSolidBrush(field_border(window));
                    FrameRect(dc, &area, brush);
                    DeleteObject(brush);
                    ReleaseDC(window, dc);
                }
            }
            _ => {}
        }
        result
    }
}

unsafe extern "system" fn combo_proc(
    window: Handle,
    msg: u32,
    word: usize,
    data: isize,
    id: usize,
    _: usize,
) -> isize {
    unsafe {
        if msg == 0x0082 {
            RemoveWindowSubclass(window, combo_proc, id);
        }
        if matches!(msg, 0x000f | 0x0318) && !high_contrast() {
            // WM_PAINT, WM_PRINTCLIENT
            if msg == 0x000f {
                let mut paint = Paint::default();
                let dc = BeginPaint(window, &mut paint);
                draw_combo(window, dc);
                EndPaint(window, &paint);
            } else {
                draw_combo(window, word as Handle);
            }
            return 0;
        }
        let result = DefSubclassProc(window, msg, word, data);
        if msg == WM_SETFONT {
            SendMessageW(
                window,
                0x0153,
                usize::MAX,
                scale(GetDpiForWindow(window), 25) as isize,
            ); // CB_SETITEMHEIGHT
        }
        if matches!(msg, 0x0007 | 0x0008 | 0x000a | 0x0128 | 0x014e | WM_SETFONT) {
            InvalidateRect(window, null(), 0);
        }
        result
    }
}

fn field_border(window: Handle) -> u32 {
    if unsafe { GetFocus() } == window {
        color(135, 132, 123)
    } else {
        color(209, 207, 199)
    }
}

fn draw_combo(window: Handle, dc: Handle) {
    unsafe {
        if dc.is_null() {
            return;
        }
        let dpi = GetDpiForWindow(window);
        let mut area = Rect::default();
        GetClientRect(window, &mut area);
        let enabled = IsWindowEnabled(window) != 0;
        let base = CreateSolidBrush(color(252, 251, 248));
        FillRect(dc, &area, base);
        DeleteObject(base);
        let radius = scale(dpi, 8);
        rounded_fill(dc, area, field_border(window), radius);
        rounded_fill(
            dc,
            area.inset(1),
            if enabled {
                color(255, 255, 255)
            } else {
                color(238, 237, 233)
            },
            radius,
        );
        let font = SendMessageW(window, 0x0031, 0, 0) as Handle;
        let old = if font.is_null() {
            std::ptr::null_mut()
        } else {
            SelectObject(dc, font)
        };
        SetBkMode(dc, 1);
        SetTextColor(
            dc,
            if enabled {
                color(40, 40, 35)
            } else {
                color(104, 102, 95)
            },
        );
        let mut value = area.inset(scale(dpi, 7));
        value.right -= scale(dpi, 18);
        DrawTextW(dc, wide(text(window)).as_ptr(), -1, &mut value, 0x8824);
        let mut arrow = Rect {
            left: area.right - scale(dpi, 25),
            ..area
        };
        DrawTextW(dc, wide("⌄").as_ptr(), -1, &mut arrow, 0x0825);
        if !old.is_null() {
            SelectObject(dc, old);
        }
        if GetFocus() == window && SendMessageW(window, 0x0129, 0, 0) & 1 == 0 {
            focus_outline(dc, area, dpi, None);
        }
    }
}
