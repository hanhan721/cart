use std::cell::Cell;
use std::ffi::{OsStr, OsString, c_void};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::ptr::{null, null_mut};

pub type Handle = *mut c_void;
pub type WindowProc = unsafe extern "system" fn(Handle, u32, usize, isize) -> isize;

pub const WS_VISIBLE: u32 = 0x1000_0000;
pub const WS_CHILD: u32 = 0x4000_0000;
pub const WS_OVERLAPPEDWINDOW: u32 = 0x00cf_0000;
pub const WS_POPUP: u32 = 0x8000_0000;
pub const WS_CLIPCHILDREN: u32 = 0x0200_0000;
pub const WS_TABSTOP: u32 = 0x0001_0000;
pub const WS_VSCROLL: u32 = 0x0020_0000;
pub const WS_BORDER: u32 = 0x0080_0000;
pub const WS_EX_CLIENTEDGE: u32 = 0x0200;
pub const WM_DESTROY: u32 = 0x0002;
pub const WM_MOVE: u32 = 0x0003;
pub const WM_SIZE: u32 = 0x0005;
pub const WM_CLOSE: u32 = 0x0010;
pub const WM_GETMINMAXINFO: u32 = 0x0024;
pub const WM_DRAWITEM: u32 = 0x002b;
pub const WM_SETFONT: u32 = 0x0030;
pub const WM_COMMAND: u32 = 0x0111;
pub const WM_TIMER: u32 = 0x0113;
pub const WM_CTLCOLORSTATIC: u32 = 0x0138;
pub const WM_CTLCOLOREDIT: u32 = 0x0133;
pub const WM_ERASEBKGND: u32 = 0x0014;
pub const WM_NOTIFY: u32 = 0x004e;
pub const WM_VSCROLL: u32 = 0x0115;
pub const WM_MOUSEWHEEL: u32 = 0x020a;
pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_MOUSELEAVE: u32 = 0x02a3;
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_SETTINGCHANGE: u32 = 0x001a;
pub const WM_SYSCOLORCHANGE: u32 = 0x0015;
pub const WM_DPICHANGED: u32 = 0x02e0;
pub const GWLP_USERDATA: i32 = -21;
pub const BS_OWNERDRAW: u32 = 0x000b;
pub const ES_AUTOHSCROLL: u32 = 0x0080;
pub const ES_AUTOVSCROLL: u32 = 0x0040;
pub const ES_MULTILINE: u32 = 0x0004;
pub const ES_READONLY: u32 = 0x0800;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn inset(self, inset: i32) -> Self {
        Self {
            left: self.left + inset,
            top: self.top + inset,
            right: self.right - inset,
            bottom: self.bottom - inset,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Default)]
pub struct Message {
    pub window: Handle,
    pub message: u32,
    pub wparam: usize,
    pub lparam: isize,
    pub time: u32,
    pub point: Point,
    pub private: u32,
}

#[repr(C)]
pub struct MinMaxInfo {
    pub reserved: Point,
    pub max_size: Point,
    pub max_position: Point,
    pub min_track_size: Point,
    pub max_track_size: Point,
}

#[repr(C)]
pub struct DrawItem {
    pub control_type: u32,
    pub control_id: u32,
    pub item_id: u32,
    pub action: u32,
    pub state: u32,
    pub window: Handle,
    pub dc: Handle,
    pub area: Rect,
    pub item_data: usize,
}

#[repr(C)]
pub struct Notification {
    pub window: Handle,
    pub id: usize,
    pub code: i32,
}

#[repr(C)]
#[derive(Default)]
pub struct ScrollInfo {
    pub size: u32,
    pub mask: u32,
    pub min: i32,
    pub max: i32,
    pub page: u32,
    pub pos: i32,
    pub track: i32,
}

#[repr(C)]
struct HighContrast {
    size: u32,
    flags: u32,
    scheme: Handle,
}

#[repr(C)]
struct MouseTracking {
    size: u32,
    flags: u32,
    window: Handle,
    hover_time: u32,
}

#[repr(C)]
struct WindowClass {
    style: u32,
    procedure: WindowProc,
    class_extra: i32,
    window_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu: *const u16,
    class_name: *const u16,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassW(class: *const WindowClass) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        param: Handle,
    ) -> Handle;
    pub fn DefWindowProcW(window: Handle, message: u32, wparam: usize, lparam: isize) -> isize;
    pub fn DestroyWindow(window: Handle) -> i32;
    pub fn ShowWindow(window: Handle, command: i32) -> i32;
    pub fn UpdateWindow(window: Handle) -> i32;
    pub fn EnableWindow(window: Handle, enable: i32) -> i32;
    pub fn SetTimer(window: Handle, id: usize, milliseconds: u32, callback: Handle) -> usize;
    pub fn KillTimer(window: Handle, id: usize) -> i32;
    pub fn InvalidateRect(window: Handle, rect: *const Rect, erase: i32) -> i32;
    pub fn GetMessageW(message: *mut Message, window: Handle, first: u32, last: u32) -> i32;
    pub fn TranslateMessage(message: *const Message) -> i32;
    pub fn DispatchMessageW(message: *const Message) -> isize;
    pub fn PostQuitMessage(exit: i32);
    pub fn SendMessageW(window: Handle, message: u32, wparam: usize, lparam: isize) -> isize;
    pub fn PostMessageW(window: Handle, message: u32, wparam: usize, lparam: isize) -> i32;
    pub fn IsDialogMessageW(window: Handle, message: *mut Message) -> i32;
    pub fn GetWindowLongPtrW(window: Handle, index: i32) -> isize;
    pub fn SetWindowLongPtrW(window: Handle, index: i32, value: isize) -> isize;
    fn SetWindowTextW(window: Handle, text: *const u16) -> i32;
    fn GetWindowTextW(window: Handle, text: *mut u16, length: i32) -> i32;
    fn GetWindowTextLengthW(window: Handle) -> i32;
    fn MessageBoxW(window: Handle, message: *const u16, title: *const u16, style: u32) -> i32;
    fn MoveWindow(window: Handle, x: i32, y: i32, w: i32, h: i32, repaint: i32) -> i32;
    pub fn GetClientRect(window: Handle, area: *mut Rect) -> i32;
    pub fn GetWindowRect(window: Handle, area: *mut Rect) -> i32;
    pub fn GetParent(window: Handle) -> Handle;
    pub fn GetFocus() -> Handle;
    pub fn IsWindowVisible(window: Handle) -> i32;
    pub fn IsWindowEnabled(window: Handle) -> i32;
    pub fn IsChild(parent: Handle, window: Handle) -> i32;
    pub fn MapWindowPoints(from: Handle, to: Handle, points: *mut Point, count: u32) -> i32;
    pub fn SetScrollInfo(window: Handle, bar: i32, info: *const ScrollInfo, redraw: i32) -> i32;
    pub fn GetScrollInfo(window: Handle, bar: i32, info: *mut ScrollInfo) -> i32;
    pub fn GetSysColor(index: i32) -> u32;
    pub fn GetSysColorBrush(index: i32) -> Handle;
    fn SystemParametersInfoW(action: u32, value: u32, param: *mut c_void, flags: u32) -> i32;
    fn TrackMouseEvent(tracking: *mut MouseTracking) -> i32;
    pub fn SetLayeredWindowAttributes(window: Handle, key: u32, alpha: u8, flags: u32) -> i32;
    fn GetDpiForSystem() -> u32;
    pub fn GetDpiForWindow(window: Handle) -> u32;
    fn SetProcessDpiAwarenessContext(context: Handle) -> i32;
    pub fn SetWindowPos(
        window: Handle,
        after: Handle,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        flags: u32,
    ) -> i32;
    pub fn SetFocus(window: Handle) -> Handle;
    pub fn SetActiveWindow(window: Handle) -> Handle;
    fn SetWindowRgn(window: Handle, region: Handle, redraw: i32) -> i32;
    fn LoadCursorW(instance: Handle, name: *const u16) -> Handle;
    fn LoadIconW(instance: Handle, name: *const u16) -> Handle;
    pub fn FillRect(dc: Handle, rect: *const Rect, brush: Handle) -> i32;
    pub fn FrameRect(dc: Handle, rect: *const Rect, brush: Handle) -> i32;
    fn GetDC(window: Handle) -> Handle;
    fn ReleaseDC(window: Handle, dc: Handle) -> i32;
    pub fn DrawTextW(
        dc: Handle,
        text: *const u16,
        length: i32,
        rect: *mut Rect,
        format: u32,
    ) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    pub fn CreateSolidBrush(color: u32) -> Handle;
    pub fn DeleteObject(object: Handle) -> i32;
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike: u32,
        charset: u32,
        precision: u32,
        clip: u32,
        quality: u32,
        pitch: u32,
        face: *const u16,
    ) -> Handle;
    pub fn SetBkMode(dc: Handle, mode: i32) -> i32;
    pub fn SetTextColor(dc: Handle, color: u32) -> u32;
    pub fn SetBkColor(dc: Handle, color: u32) -> u32;
    pub fn SelectObject(dc: Handle, object: Handle) -> Handle;
    fn GetStockObject(index: i32) -> Handle;
    fn CreatePen(style: i32, width: i32, color: u32) -> Handle;
    fn RoundRect(dc: Handle, left: i32, top: i32, right: i32, bottom: i32, w: i32, h: i32) -> i32;
    fn CreateRoundRectRgn(left: i32, top: i32, right: i32, bottom: i32, w: i32, h: i32) -> Handle;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
}

pub fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

pub fn prepare() {
    // Per-monitor V2 on the Windows 10/11 x64 desktop.
    unsafe { SetProcessDpiAwarenessContext(-4isize as Handle) };
}

pub fn register(name: &str, background: Handle, procedure: WindowProc) -> io::Result<()> {
    let name = wide(name);
    let class = WindowClass {
        style: 0x0003, // CS_HREDRAW | CS_VREDRAW
        procedure,
        class_extra: 0,
        window_extra: 0,
        instance: unsafe { GetModuleHandleW(null()) },
        icon: unsafe { LoadIconW(null_mut(), 32512usize as *const u16) },
        cursor: unsafe { LoadCursorW(null_mut(), 32512usize as *const u16) },
        background,
        menu: null(),
        class_name: name.as_ptr(),
    };
    if unsafe { RegisterClassW(&class) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn scale(dpi: u32, logical: i32) -> i32 {
    (logical * dpi as i32 + 48) / 96
}

pub fn client(window: Handle, dpi: u32) -> (i32, i32) {
    let mut area = Rect::default();
    unsafe { GetClientRect(window, &mut area) };
    (area.right * 96 / dpi as i32, area.bottom * 96 / dpi as i32)
}

pub fn work_area() -> (Rect, u32) {
    let mut area = Rect::default();
    unsafe { SystemParametersInfoW(0x0030, 0, (&mut area as *mut Rect).cast(), 0) };
    (area, unsafe { GetDpiForSystem() }.max(96))
}

pub fn open_window(
    class: &str,
    title: &str,
    style: u32,
    owner: Handle,
    width: i32,
    height: i32,
) -> io::Result<Handle> {
    let (area, dpi) = work_area();
    let width = scale(dpi, width).min(area.right - area.left - 24);
    let height = scale(dpi, height).min(area.bottom - area.top - 24);
    let left = (area.right + area.left - width) / 2;
    let top = (area.bottom + area.top - height) / 2;
    let window = unsafe {
        CreateWindowExW(
            0,
            wide(class).as_ptr(),
            wide(title).as_ptr(),
            style,
            left,
            top,
            width,
            height,
            owner,
            null_mut(),
            GetModuleHandleW(null()),
            null_mut(),
        )
    };
    if window.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(window)
    }
}

pub fn control(
    parent: Handle,
    id: u16,
    class: &str,
    caption: &str,
    style: u32,
    ex_style: u32,
) -> io::Result<Handle> {
    let handle = unsafe {
        CreateWindowExW(
            ex_style,
            wide(class).as_ptr(),
            wide(caption).as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            0,
            0,
            1,
            1,
            parent,
            id as usize as Handle,
            GetModuleHandleW(null()),
            null_mut(),
        )
    };
    if handle.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(handle)
    }
}

pub fn place(window: Handle, dpi: u32, x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        MoveWindow(
            window,
            scale(dpi, x),
            scale(dpi, y),
            scale(dpi, w.max(1)),
            scale(dpi, h.max(1)),
            1,
        )
    };
}

pub fn set_text(window: Handle, text: impl AsRef<OsStr>) {
    unsafe { SetWindowTextW(window, wide(text).as_ptr()) };
}

pub fn text(window: Handle) -> OsString {
    let size = unsafe { GetWindowTextLengthW(window) } + 1;
    let mut buffer = vec![0; size as usize];
    let received = unsafe { GetWindowTextW(window, buffer.as_mut_ptr(), size) };
    OsString::from_wide(&buffer[..received as usize])
}

pub fn message(window: Handle, title: &str, text: &str, style: u32) -> i32 {
    unsafe { MessageBoxW(window, wide(text).as_ptr(), wide(title).as_ptr(), style) }
}

pub fn font(dpi: u32, size: i32, weight: i32) -> Handle {
    unsafe {
        CreateFontW(
            -scale(dpi, size),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide("Segoe UI").as_ptr(),
        )
    }
}

pub fn set_font(window: Handle, font: Handle) {
    unsafe { SendMessageW(window, WM_SETFONT, font as usize, 1) };
}

pub const fn color(red: u8, green: u8, blue: u8) -> u32 {
    red as u32 | (green as u32) << 8 | (blue as u32) << 16
}

pub fn high_contrast() -> bool {
    let mut state = HighContrast {
        size: size_of::<HighContrast>() as u32,
        flags: 0,
        scheme: null_mut(),
    };
    unsafe {
        SystemParametersInfoW(
            0x0042,
            state.size,
            (&mut state as *mut HighContrast).cast(),
            0,
        )
    };
    state.flags & 1 != 0
}

pub fn animations_enabled() -> bool {
    let mut enabled = 0i32;
    let read = unsafe { SystemParametersInfoW(0x1042, 0, (&mut enabled as *mut i32).cast(), 0) };
    read != 0 && enabled != 0
}

pub fn fade_window(class: &str, owner: Handle) -> Handle {
    unsafe {
        CreateWindowExW(
            0x0808_00a0, // No activation, layered, tool window, click-through.
            wide(class).as_ptr(),
            wide("").as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            owner,
            null_mut(),
            GetModuleHandleW(null()),
            null_mut(),
        )
    }
}

#[derive(Default)]
pub struct Interaction {
    hovered: Cell<Handle>,
    keyboard: Cell<bool>,
}

impl Interaction {
    pub fn keyboard(&self) -> bool {
        self.keyboard.get()
    }

    pub fn hovered(&self, window: Handle) -> bool {
        self.hovered.get() == window
    }

    pub fn clear_hover(&self) {
        let window = self.hovered.replace(null_mut());
        if !window.is_null() {
            unsafe { InvalidateRect(window, null(), 0) };
        }
    }

    pub fn input(&self, owner: Handle, event: &Message) {
        if matches!(
            event.message,
            WM_KEYDOWN | 0x0104 | 0x0201 | 0x0203 | 0x0204 | 0x0207 | 0x00a1
        ) {
            let keyboard = matches!(event.message, WM_KEYDOWN | 0x0104);
            if self.keyboard.replace(keyboard) != keyboard {
                unsafe {
                    // WM_CHANGEUISTATE updates focus cues on native child controls too.
                    SendMessageW(owner, 0x0127, if keyboard { 0x10002 } else { 0x10001 }, 0);
                    let focus = GetFocus();
                    if !focus.is_null() {
                        InvalidateRect(focus, null(), 0);
                    }
                }
            }
        }
        if event.message == WM_MOUSEMOVE && self.hovered.get() != event.window {
            self.clear_hover();
            let mut tracking = MouseTracking {
                size: size_of::<MouseTracking>() as u32,
                flags: 2, // TME_LEAVE
                window: event.window,
                hover_time: 0,
            };
            if unsafe { TrackMouseEvent(&mut tracking) } != 0 {
                self.hovered.set(event.window);
                unsafe { InvalidateRect(event.window, null(), 0) };
            }
        } else if event.message == WM_MOUSELEAVE && self.hovered(event.window) {
            self.clear_hover();
        }
    }
}

pub fn action_width(window: Handle, dpi: u32, minimum: i32) -> i32 {
    let caption = wide(text(window));
    unsafe {
        let dc = GetDC(window);
        if dc.is_null() {
            return minimum;
        }
        let font = SendMessageW(window, 0x0031, 0, 0) as Handle; // WM_GETFONT
        let previous = if font.is_null() {
            null_mut()
        } else {
            SelectObject(dc, font)
        };
        let mut bounds = Rect::default();
        DrawTextW(dc, caption.as_ptr(), -1, &mut bounds, 0x0c20); // measure one line
        if !previous.is_null() {
            SelectObject(dc, previous);
        }
        ReleaseDC(window, dc);
        minimum.max((bounds.right * 96 + dpi as i32 - 1) / dpi as i32 + 24)
    }
}

pub fn rounded_fill(dc: Handle, area: Rect, fill: u32, radius: i32) {
    unsafe {
        let brush = CreateSolidBrush(fill);
        let old_pen = SelectObject(dc, GetStockObject(8)); // NULL_PEN
        let old_brush = SelectObject(dc, brush);
        RoundRect(
            dc,
            area.left,
            area.top,
            area.right,
            area.bottom,
            radius,
            radius,
        );
        SelectObject(dc, old_brush);
        SelectObject(dc, old_pen);
        DeleteObject(brush);
    }
}

pub fn round_window(window: Handle, width: i32, height: i32, radius: i32) {
    if high_contrast() {
        return;
    }
    unsafe {
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, radius, radius);
        if !region.is_null() && SetWindowRgn(window, region, 1) == 0 {
            DeleteObject(region);
        }
    }
}

pub fn focus_outline(dc: Handle, area: Rect, dpi: u32, system_ink: Option<u32>) {
    unsafe {
        let foreground = system_ink.unwrap_or(color(101, 100, 94));
        let pen = CreatePen(0, scale(dpi, 2), foreground);
        let old_pen = SelectObject(dc, pen);
        let old_brush = SelectObject(dc, GetStockObject(5)); // NULL_BRUSH
        let radius = scale(dpi, 8);
        let area = area.inset(scale(dpi, 2));
        RoundRect(
            dc,
            area.left,
            area.top,
            area.right,
            area.bottom,
            radius,
            radius,
        );
        SelectObject(dc, old_brush);
        SelectObject(dc, old_pen);
        DeleteObject(pen);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NavIcon {
    Tools,
    Folder,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonStyle {
    Primary,
    Secondary,
    Navigation(bool, NavIcon),
    Tab(bool),
    RowAction,
    Ghost,
    Switch(bool),
}

pub fn draw_button(
    item: &DrawItem,
    font: Handle,
    style: ButtonStyle,
    contrast: bool,
    dpi: u32,
    input: &Interaction,
) {
    const ODS_SELECTED: u32 = 0x0001;
    const ODS_DISABLED: u32 = 0x0004;
    const ODS_FOCUS: u32 = 0x0010;
    let disabled = item.state & ODS_DISABLED != 0;
    let pressed = item.state & ODS_SELECTED != 0;
    let hovered = input.hovered(item.window);
    let primary = style == ButtonStyle::Primary;
    let active = matches!(
        style,
        ButtonStyle::Navigation(true, _) | ButtonStyle::Tab(true)
    );
    let navigation = matches!(style, ButtonStyle::Navigation(..));
    let tab = matches!(style, ButtonStyle::Tab(_));
    let surface = if navigation {
        color(242, 240, 235)
    } else {
        color(252, 251, 248)
    };
    if let ButtonStyle::Switch(on) = style {
        let (canvas, track, thumb) = if contrast {
            unsafe {
                (
                    GetSysColor(5),
                    GetSysColor(if on && !disabled { 13 } else { 17 }),
                    GetSysColor(if on && !disabled { 14 } else { 5 }),
                )
            }
        } else {
            (
                color(255, 255, 255),
                if disabled {
                    color(202, 198, 189)
                } else if on {
                    color(182, 55, 30)
                } else {
                    color(147, 143, 132)
                },
                color(255, 255, 255),
            )
        };
        unsafe {
            let brush = CreateSolidBrush(canvas);
            FillRect(item.dc, &item.area, brush);
            DeleteObject(brush);
        }
        let center_x = (item.area.left + item.area.right) / 2;
        let center_y = (item.area.top + item.area.bottom) / 2;
        let track_rect = Rect {
            left: center_x - scale(dpi, 22),
            right: center_x + scale(dpi, 22),
            top: center_y - scale(dpi, 13),
            bottom: center_y + scale(dpi, 13),
        };
        rounded_fill(item.dc, track_rect, track, scale(dpi, 26));
        let x = center_x + scale(dpi, if on { 9 } else { -9 });
        let radius = scale(dpi, if pressed { 8 } else { 9 });
        rounded_fill(
            item.dc,
            Rect {
                left: x - radius,
                right: x + radius,
                top: center_y - radius,
                bottom: center_y + radius,
            },
            thumb,
            radius * 2,
        );
        if item.state & ODS_FOCUS != 0 && input.keyboard() {
            focus_outline(
                item.dc,
                item.area,
                dpi,
                contrast.then_some(unsafe { GetSysColor(8) }),
            );
        }
        return;
    }
    let (background, foreground, border, surface) = if contrast {
        let highlight = !disabled
            && (primary || active || pressed || hovered || style == ButtonStyle::RowAction);
        unsafe {
            (
                GetSysColor(if highlight { 13 } else { 5 }),
                GetSysColor(if disabled {
                    17
                } else if highlight {
                    14
                } else {
                    8
                }),
                GetSysColor(8),
                GetSysColor(5),
            )
        }
    } else if disabled {
        (
            color(238, 237, 233),
            color(117, 115, 108),
            color(238, 237, 233),
            surface,
        )
    } else if primary {
        let orange = if pressed {
            color(126, 40, 25)
        } else if hovered {
            color(148, 45, 27)
        } else {
            color(182, 55, 30)
        };
        (orange, color(255, 255, 255), orange, surface)
    } else if tab && !pressed {
        (
            if hovered {
                color(244, 241, 236)
            } else {
                surface
            },
            color(40, 40, 35),
            surface,
            surface,
        )
    } else if matches!(style, ButtonStyle::Navigation(true, _)) {
        (
            color(255, 255, 255),
            color(40, 40, 35),
            color(228, 224, 216),
            surface,
        )
    } else if active || pressed || style == ButtonStyle::RowAction {
        let fill = if pressed {
            color(240, 219, 207)
        } else if hovered {
            color(248, 228, 217)
        } else {
            color(251, 235, 227)
        };
        (fill, color(148, 45, 27), fill, surface)
    } else {
        (
            if hovered {
                color(236, 232, 225)
            } else {
                if navigation || style == ButtonStyle::Ghost {
                    surface
                } else {
                    color(255, 255, 255)
                }
            },
            color(70, 69, 63),
            if navigation || style == ButtonStyle::Ghost {
                surface
            } else {
                color(209, 207, 199)
            },
            surface,
        )
    };
    unsafe {
        let base = CreateSolidBrush(surface);
        let fill = CreateSolidBrush(background);
        let stroke = CreateSolidBrush(border);
        FillRect(item.dc, &item.area, base);
        if contrast {
            FillRect(item.dc, &item.area, fill);
            FrameRect(item.dc, &item.area, stroke);
        } else {
            let corner = scale(
                dpi,
                if primary || navigation || style == ButtonStyle::RowAction {
                    22
                } else {
                    12
                },
            );
            rounded_fill(item.dc, item.area, border, corner);
            rounded_fill(item.dc, item.area.inset(1), background, corner);
        }
        DeleteObject(base);
        DeleteObject(fill);
        DeleteObject(stroke);
        let old = SelectObject(item.dc, font);
        SetTextColor(item.dc, foreground);
        SetBkMode(item.dc, 1);
        let mut area = item.area;
        let padding = scale(dpi, 6);
        area.left += padding;
        area.right -= padding;
        if let ButtonStyle::Navigation(current, symbol) = style {
            let start = item.area.left + scale(dpi, 14);
            let center = (item.area.top + item.area.bottom) / 2;
            let ink = if current && !contrast {
                color(182, 55, 30)
            } else {
                foreground
            };
            draw_nav_icon(item.dc, start, center, dpi, ink, symbol);
            area.left = start + scale(dpi, 24);
        }
        if style == ButtonStyle::Tab(true) && !contrast {
            let underline = Rect {
                left: item.area.left + scale(dpi, 5),
                right: item.area.right - scale(dpi, 5),
                bottom: item.area.bottom,
                top: item.area.bottom - scale(dpi, 3),
            };
            rounded_fill(item.dc, underline, color(182, 55, 30), scale(dpi, 3));
        }
        DrawTextW(
            item.dc,
            wide(text(item.window)).as_ptr(),
            -1,
            &mut area,
            if navigation { 0x8824 } else { 0x8825 },
        );
        SelectObject(item.dc, old);
        if item.state & ODS_FOCUS != 0 && !disabled && input.keyboard() {
            focus_outline(
                item.dc,
                item.area,
                dpi,
                (contrast || primary).then_some(foreground),
            );
        }
    }
}

fn draw_nav_icon(dc: Handle, x: i32, y: i32, dpi: u32, ink: u32, icon: NavIcon) {
    let fill = |left, top, right, bottom, radius| {
        rounded_fill(
            dc,
            Rect {
                left: x + scale(dpi, left),
                right: x + scale(dpi, right),
                top: y + scale(dpi, top),
                bottom: y + scale(dpi, bottom),
            },
            ink,
            scale(dpi, radius),
        );
    };
    match icon {
        NavIcon::Tools => {
            for dx in [0, 8] {
                for dy in [-7, 1] {
                    fill(dx, dy, dx + 6, dy + 6, 3);
                }
            }
        }
        NavIcon::Folder => {
            fill(1, -6, 7, -1, 2);
            fill(0, -4, 15, 6, 4);
        }
        NavIcon::Settings => {
            fill(0, -5, 15, -3, 2);
            fill(0, 3, 15, 5, 2);
            fill(3, -7, 8, -1, 4);
            fill(8, 1, 13, 7, 4);
        }
    }
}

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

#[repr(C)]
struct ComObject {
    vtable: *const (),
}

#[repr(C)]
struct OpenDialogVtable {
    query: usize,
    add_ref: usize,
    release: Release,
    show: unsafe extern "system" fn(*mut ComObject, Handle) -> i32,
    set_types: unsafe extern "system" fn(*mut ComObject, u32, *const FilterSpec) -> i32,
    through_unadvise: [usize; 4],
    set_options: unsafe extern "system" fn(*mut ComObject, u32) -> i32,
    get_options: unsafe extern "system" fn(*mut ComObject, *mut u32) -> i32,
    through_get_file_name: [usize; 6],
    set_title: unsafe extern "system" fn(*mut ComObject, *const u16) -> i32,
    set_ok_label: usize,
    set_file_label: usize,
    get_result: unsafe extern "system" fn(*mut ComObject, *mut *mut ComObject) -> i32,
}

#[repr(C)]
struct ShellItemVtable {
    query: usize,
    add_ref: usize,
    release: Release,
    bind_to_handler: usize,
    get_parent: usize,
    get_display_name: unsafe extern "system" fn(*mut ComObject, u32, *mut *mut u16) -> i32,
}

#[repr(C)]
struct FilterSpec {
    description: *const u16,
    pattern: *const u16,
}

#[repr(C)]
struct ShellLinkVtable {
    query: unsafe extern "system" fn(*mut ComObject, *const Guid, *mut *mut ComObject) -> i32,
    add_ref: usize,
    release: Release,
    through_set_description: [usize; 5],
    get_working_dir: usize,
    set_working_dir: unsafe extern "system" fn(*mut ComObject, *const u16) -> i32,
    get_arguments: unsafe extern "system" fn(*mut ComObject, *mut u16, i32) -> i32,
    set_arguments: unsafe extern "system" fn(*mut ComObject, *const u16) -> i32,
    through_resolve: [usize; 8],
    set_path: unsafe extern "system" fn(*mut ComObject, *const u16) -> i32,
}

#[repr(C)]
struct PersistFileVtable {
    query: usize,
    add_ref: usize,
    release: Release,
    get_class_id: usize,
    is_dirty: usize,
    load: unsafe extern "system" fn(*mut ComObject, *const u16, u32) -> i32,
    save: unsafe extern "system" fn(*mut ComObject, *const u16, i32) -> i32,
}

type Release = unsafe extern "system" fn(*mut ComObject) -> u32;

struct ComPtr(*mut ComObject, Release);

impl Drop for ComPtr {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) };
    }
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: Handle, flags: u32) -> i32;
    fn CoUninitialize();
    fn CoCreateInstance(
        class: *const Guid,
        outer: Handle,
        context: u32,
        interface: *const Guid,
        object: *mut *mut ComObject,
    ) -> i32;
    fn CoTaskMemFree(memory: Handle);
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetKnownFolderPath(
        folder: *const Guid,
        flags: u32,
        token: Handle,
        path: *mut *mut u16,
    ) -> i32;
}

pub struct Com;

impl Com {
    pub fn initialize() -> io::Result<Self> {
        hresult(unsafe { CoInitializeEx(null_mut(), 2 | 4) })?;
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn hresult(status: i32) -> io::Result<()> {
    if status < 0 {
        Err(io::Error::from_raw_os_error(status))
    } else {
        Ok(())
    }
}

unsafe fn from_wide(value: *const u16) -> OsString {
    let mut length = 0;
    unsafe {
        while *value.add(length) != 0 {
            length += 1;
        }
        OsString::from_wide(std::slice::from_raw_parts(value, length))
    }
}

pub fn choose_file(
    window: Handle,
    title: &str,
    filter: Option<(&str, &str)>,
) -> io::Result<Option<PathBuf>> {
    const FILE_OPEN_DIALOG: Guid = Guid(
        0xdc1c5a9c,
        0xe88a,
        0x4dde,
        [0xa5, 0xa1, 0x60, 0xf8, 0x2a, 0x20, 0xae, 0xf7],
    );
    const IFILE_OPEN_DIALOG: Guid = Guid(
        0xd57c7288,
        0xd4ad,
        0x4768,
        [0xbe, 0x02, 0x9d, 0x96, 0x95, 0x32, 0xd9, 0x60],
    );
    const FOS_NOCHANGEDIR: u32 = 0x0008;
    const FOS_PICKFOLDERS: u32 = 0x0020;
    const FOS_FORCEFILESYSTEM: u32 = 0x0040;
    const SIGDN_FILESYSPATH: u32 = 0x8005_8000;
    const CANCELLED: i32 = 0x8007_04c7u32 as i32;
    unsafe {
        let mut dialog = null_mut();
        hresult(CoCreateInstance(
            &FILE_OPEN_DIALOG,
            null_mut(),
            1,
            &IFILE_OPEN_DIALOG,
            &mut dialog,
        ))?;
        let methods = &*(*dialog).vtable.cast::<OpenDialogVtable>();
        let _dialog = ComPtr(dialog, methods.release);
        let mut options = 0;
        hresult((methods.get_options)(dialog, &mut options))?;
        options |= FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR;
        if filter.is_none() {
            options |= FOS_PICKFOLDERS;
        }
        hresult((methods.set_options)(dialog, options))?;
        if let Some((description, pattern)) = filter {
            let description = wide(description);
            let pattern = wide(pattern);
            let spec = FilterSpec {
                description: description.as_ptr(),
                pattern: pattern.as_ptr(),
            };
            hresult((methods.set_types)(dialog, 1, &spec))?;
        }
        hresult((methods.set_title)(dialog, wide(title).as_ptr()))?;
        match (methods.show)(dialog, window) {
            CANCELLED => return Ok(None),
            status => hresult(status)?,
        }
        let mut item = null_mut();
        hresult((methods.get_result)(dialog, &mut item))?;
        let methods = &*(*item).vtable.cast::<ShellItemVtable>();
        let _item = ComPtr(item, methods.release);
        let mut path = null_mut();
        hresult((methods.get_display_name)(
            item,
            SIGDN_FILESYSPATH,
            &mut path,
        ))?;
        let result = PathBuf::from(from_wide(path));
        CoTaskMemFree(path.cast());
        Ok(Some(result))
    }
}

pub fn programs_folder() -> io::Result<PathBuf> {
    const PROGRAMS: Guid = Guid(
        0xa77f5d77,
        0x2e2b,
        0x44c3,
        [0xa6, 0xa2, 0xab, 0xa6, 0x01, 0x05, 0x4a, 0x51],
    );
    let mut path = null_mut();
    unsafe {
        hresult(SHGetKnownFolderPath(&PROGRAMS, 0, null_mut(), &mut path))?;
        let result = PathBuf::from(from_wide(path));
        CoTaskMemFree(path.cast());
        Ok(result)
    }
}

struct ShellLink {
    link: ComPtr,
    file: ComPtr,
}

impl ShellLink {
    fn create() -> io::Result<Self> {
        const SHELL_LINK: Guid = Guid(0x00021401, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
        const ISHELL_LINK_W: Guid = Guid(0x000214f9, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
        const IPERSIST_FILE: Guid = Guid(0x0000010b, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
        unsafe {
            let mut link = null_mut();
            hresult(CoCreateInstance(
                &SHELL_LINK,
                null_mut(),
                1,
                &ISHELL_LINK_W,
                &mut link,
            ))?;
            let methods = &*(*link).vtable.cast::<ShellLinkVtable>();
            let link = ComPtr(link, methods.release);
            let mut file = null_mut();
            hresult((methods.query)(link.0, &IPERSIST_FILE, &mut file))?;
            let methods = &*(*file).vtable.cast::<PersistFileVtable>();
            Ok(Self {
                link,
                file: ComPtr(file, methods.release),
            })
        }
    }

    fn link_methods(&self) -> &ShellLinkVtable {
        unsafe { &*(*self.link.0).vtable.cast() }
    }

    fn file_methods(&self) -> &PersistFileVtable {
        unsafe { &*(*self.file.0).vtable.cast() }
    }
}

pub fn shortcut_arguments(path: &std::path::Path) -> io::Result<OsString> {
    let shell = ShellLink::create()?;
    unsafe {
        hresult((shell.file_methods().load)(
            shell.file.0,
            wide(path).as_ptr(),
            0,
        ))?;
        let mut args = vec![0u16; 32768];
        hresult((shell.link_methods().get_arguments)(
            shell.link.0,
            args.as_mut_ptr(),
            args.len() as i32,
        ))?;
        Ok(from_wide(args.as_ptr()))
    }
}

pub fn save_shortcut(
    path: &std::path::Path,
    executable: &std::path::Path,
    args: &str,
) -> io::Result<()> {
    let shell = ShellLink::create()?;
    unsafe {
        let methods = shell.link_methods();
        hresult((methods.set_path)(shell.link.0, wide(executable).as_ptr()))?;
        hresult((methods.set_arguments)(shell.link.0, wide(args).as_ptr()))?;
        if let Some(home) = std::env::var_os("USERPROFILE") {
            hresult((methods.set_working_dir)(shell.link.0, wide(home).as_ptr()))?;
        }
        hresult((shell.file_methods().save)(
            shell.file.0,
            wide(path).as_ptr(),
            0,
        ))
    }
}
