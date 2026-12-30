//! The Win32 message loop owns the view model. Synchronous paint requests
//! only read the last completed frame, including during native modal loops.
#![allow(unsafe_op_in_unsafe_fn)]
mod links;
mod model;
mod paint;
mod tool_labels;
mod view;
use cart::choose;
use model::{Action, App, BUILTIN_COUNT, Modal, Page};
use paint::*;
use std::{
    cell::Cell,
    mem::zeroed,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use view::Ui;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{
        DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
        LibraryLoader::GetModuleHandleW,
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        Ole::CF_UNICODETEXT,
    },
    UI::{
        Controls::{DRAWITEMSTRUCT, Dialogs::*, EM_SETMARGINS, EM_SETSEL},
        HiDpi::*,
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::*,
    },
};

const REFLOW: u32 = WM_APP + 1;
const EDITED: u32 = WM_APP + 2;
const CLICKED: u32 = WM_APP + 3;
const TASK_CLOSE: u32 = WM_APP + 4;
const FOLDER_READY: u32 = WM_APP + 5;
const FOLDER_RETRY: usize = 4;
const ANIMATION_TIMER: usize = 1;
const FEEDBACK_TIMER: usize = 2;
const WORK_TIMER: usize = 3;
const MIN_WIDTH: u32 = 600;
const MIN_HEIGHT: u32 = 455;

fn window_size_file() -> Option<std::path::PathBuf> {
    cart::gui_service::project::user_state_file("window-size.json")
}

fn initial_size(saved: Option<&str>, dpi: u32, work: RECT) -> (i32, i32) {
    let [width, height, from_dpi] = saved
        .and_then(|s| serde_json::from_str::<[u32; 3]>(s).ok())
        .filter(|values| values.iter().all(|&v| v > 0))
        .unwrap_or([900, 700, 96]);
    let fit = |pixels: u32, minimum: u32, available: i32| {
        let scaled = (pixels as f64 * dpi as f64 / from_dpi as f64).round() as i32;
        scaled.min(available).max((minimum * dpi / 96) as i32)
    };
    (
        fit(width, MIN_WIDTH, work.right - work.left),
        fit(height, MIN_HEIGHT, work.bottom - work.top),
    )
}

unsafe fn save_window_size(h: HWND, file: &std::path::Path) -> std::io::Result<()> {
    let mut placement: WINDOWPLACEMENT = zeroed();
    placement.length = size_of::<WINDOWPLACEMENT>() as u32;
    if GetWindowPlacement(h, &mut placement) == 0 {
        return Err(std::io::Error::last_os_error());
    }
    // Keep the restored size even when closing a maximized or minimized window.
    let rect = placement.rcNormalPosition;
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    let dpi = GetDpiForWindow(h);
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(file, format!("[{width},{height},{dpi}]"))
}

struct Surface {
    frame: Option<Image>,
    dc: HDC,
    bitmap: HBITMAP,
    bitmap_size: (i32, i32),
    width: i32,
    height: i32,
    dpi: u32,
    title: i32,
    modal: bool,
    update_banner: bool,
    global_work: bool,
    task_work: bool,
}
impl Surface {
    unsafe fn blit(&self, dc: HDC) {
        if !self.bitmap.is_null() {
            BitBlt(dc, 0, 0, self.width, self.height, self.dc, 0, 0, SRCCOPY);
        }
    }
    unsafe fn present(&mut self, frame: Image, dirty: Option<&RECT>) {
        use windows_sys::Win32::Graphics::GdiPlus::*;
        // WM_PAINT and owner-drawn children read only this completed front buffer.
        if self.bitmap_size == (self.width, self.height) && !self.bitmap.is_null() {
            let mut g = null_mut();
            if GdipCreateFromHDC(self.dc, &mut g) == 0 {
                let (x, y, w, h) = dirty.map_or((0, 0, self.width, self.height), |b| {
                    (b.left, b.top, b.right - b.left, b.bottom - b.top)
                });
                GdipSetPageUnit(g, UnitPixel);
                let result = GdipDrawImageRectRectI(
                    g,
                    frame.0.cast(),
                    x,
                    y,
                    w,
                    h,
                    x,
                    y,
                    w,
                    h,
                    UnitPixel,
                    null(),
                    0,
                    null_mut(),
                );
                GdipDeleteGraphics(g);
                if result == 0 {
                    self.frame = Some(frame);
                    return;
                }
            }
        }
        let mut bitmap = null_mut();
        if windows_sys::Win32::Graphics::GdiPlus::GdipCreateHBITMAPFromBitmap(
            frame.0,
            &mut bitmap,
            BG,
        ) == 0
        {
            SelectObject(self.dc, bitmap);
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            self.bitmap = bitmap;
            self.bitmap_size = (self.width, self.height);
        }
        self.frame = Some(frame);
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
        }
    }
}
fn coord(l: isize) -> (i32, i32) {
    ((l as u16 as i16) as i32, ((l >> 16) as u16 as i16) as i32)
}
fn copy_text(owner: HWND, text: &str) -> bool {
    let text = wide(text);
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, size_of_val(text.as_slice()));
        if memory.is_null() {
            return false;
        }
        let buffer = GlobalLock(memory).cast::<u16>();
        if buffer.is_null() {
            GlobalFree(memory);
            return false;
        }
        buffer.copy_from_nonoverlapping(text.as_ptr(), text.len());
        GlobalUnlock(memory);
        let copied = if OpenClipboard(owner) != 0 {
            let copied = EmptyClipboard() != 0
                && !SetClipboardData(u32::from(CF_UNICODETEXT), memory).is_null();
            CloseClipboard();
            copied
        } else {
            false
        };
        if !copied {
            GlobalFree(memory);
        }
        copied
    }
}
thread_local! {
    // Set only while Windows runs its own message loop to move or resize the window.
    static DRAGGED: Cell<bool> = const { Cell::new(false) };
    static WINDOW: Cell<*mut Window> = const { Cell::new(null_mut()) };
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    match m {
        WM_ENTERSIZEMOVE | WM_EXITSIZEMOVE => {
            DRAGGED.set(m == WM_ENTERSIZEMOVE);
            // Windows may have resized the window after its last size message.
            PostMessageW(h, REFLOW, 0, 0);
            return 0;
        }
        // That loop dispatches posted messages here instead of to the main loop, which
        // would lose them. The main loop is waiting in DispatchMessageW at this point,
        // so nothing else is using the window state.
        REFLOW | EDITED | CLICKED | TASK_CLOSE | FOLDER_READY | WM_TIMER if DRAGGED.get() => {
            let window = WINDOW.get();
            if !window.is_null() {
                DRAGGED.set(false);
                (*window).handle(&MSG {
                    hwnd: h,
                    message: m,
                    wParam: w,
                    lParam: l,
                    ..zeroed()
                });
                DRAGGED.set(true);
            }
            return 0;
        }
        _ => {}
    }
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Surface;
    let surf = p.as_ref();
    match m {
        WM_NCCALCSIZE => {
            if w != 0 && IsZoomed(h) != 0 {
                let rect = &mut *(l as *mut RECT);
                let monitor = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
                let mut info: MONITORINFO = zeroed();
                info.cbSize = size_of::<MONITORINFO>() as u32;
                if GetMonitorInfoW(monitor, &mut info) != 0 {
                    *rect = info.rcWork;
                }
            }
            0
        }
        WM_NCACTIVATE => 1,
        WM_NCPAINT => 0,
        0x00AE | 0x00AF => 0, // WM_NCUAHDRAWCAPTION / WM_NCUAHDRAWFRAME
        WM_NCHITTEST if surf.is_some() => {
            let s = surf.unwrap();
            let (x, y) = coord(l);
            let mut pt = POINT { x, y };
            ScreenToClient(h, &mut pt);
            let f = s.dpi as f32 / 96.;
            let (x, y) = (pt.x as f32 / f, pt.y as f32 / f);
            let width = s.width as f32 / f;
            let height = s.height as f32 / f;
            let edge = if IsZoomed(h) != 0 { 0. } else { 5. };
            let top = y < edge;
            let bottom = y > height - edge;
            let left = x < edge;
            let right = x > width - edge;
            (match (left, right, top, bottom) {
                (true, _, true, _) => HTTOPLEFT,
                (_, true, true, _) => HTTOPRIGHT,
                (true, _, _, true) => HTBOTTOMLEFT,
                (_, true, _, true) => HTBOTTOMRIGHT,
                (true, _, _, _) => HTLEFT,
                (_, true, _, _) => HTRIGHT,
                (_, _, true, _) => HTTOP,
                (_, _, _, true) => HTBOTTOM,
                _ if !s.modal
                    && y < s.title as f32
                    && x < width - 132.
                    && !(s.update_banner
                        && view::cart_update_banner(width, s.title as f32).contains(x, y)) =>
                {
                    HTCAPTION
                }
                _ => HTCLIENT,
            }) as isize
        }
        WM_GETMINMAXINFO => {
            let dpi = GetDpiForWindow(h).max(96);
            let p = &mut *(l as *mut MINMAXINFO);
            p.ptMinTrackSize = POINT {
                x: (MIN_WIDTH * dpi / 96) as i32,
                y: (MIN_HEIGHT * dpi / 96) as i32,
            };
            0
        }
        WM_DPICHANGED => {
            let r = &*(l as *const RECT);
            SetWindowPos(
                h,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            PostMessageW(h, REFLOW, w & 0xffff, 0);
            0
        }
        WM_SIZE => {
            PostMessageW(h, REFLOW, 0, 0);
            0
        }
        WM_ERASEBKGND => 1,
        WM_CTLCOLORBTN => GetStockObject(NULL_BRUSH) as isize,
        WM_PAINT => {
            let mut ps = zeroed();
            let dc = BeginPaint(h, &mut ps);
            if let Some(s) = surf {
                s.blit(dc);
            }
            EndPaint(h, &ps);
            0
        }
        WM_PRINT | WM_PRINTCLIENT => {
            if let Some(s) = surf {
                s.blit(w as HDC);
            }
            0
        }
        WM_COMMAND if (w >> 16) as u32 == EN_CHANGE => {
            PostMessageW(h, EDITED, 0, l);
            0
        }
        WM_COMMAND if matches!(w >> 16, 0 | 5) && l != 0 => {
            PostMessageW(h, CLICKED, w >> 16, l);
            0
        }
        WM_DRAWITEM if l != 0 => {
            let item = &*(l as *const DRAWITEMSTRUCT);
            if let Some(surface) = surf.filter(|s| !s.bitmap.is_null()) {
                let mut pos = POINT { x: 0, y: 0 };
                MapWindowPoints(item.hwndItem, h, &mut pos, 1);
                let rect = item.rcItem;
                BitBlt(
                    item.hDC,
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    surface.dc,
                    pos.x + rect.left,
                    pos.y + rect.top,
                    SRCCOPY,
                );
            }
            1
        }
        WM_CLOSE if surf.is_some_and(|s| s.task_work) => {
            PostMessageW(h, TASK_CLOSE, 0, 0);
            0
        }
        WM_CLOSE if surf.is_some_and(|s| s.global_work) => 0,
        WM_DESTROY => {
            if let Some(file) = window_size_file()
                && let Err(error) = save_window_size(h, &file)
            {
                eprintln!("Cannot save {}: {error}", file.display());
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

struct Transition {
    image: Image,
    from: Page,
    to: Page,
    time: Instant,
}

// Inspect the animation state before tick removes finished entries. A fading
// hover needs its final frame just as much as the newly hovered control.
fn hover_region(a: &App, dpi: u32, width: i32, height: i32) -> Option<RECT> {
    if a.modal.is_some()
        || a.hover
            .iter()
            .chain(a.hover_anim.keys())
            .any(|&id| matches!(id, Action::PathLink(_)) || a.tooltip_text(id).is_some())
        || a.active_edit.is_some()
        || a.pressed.is_some()
        || !a.press_anim.is_empty()
        || a.tab_t < 1.
        || a.tree_t < 1.
        || a.status_t < 1.
        || a.switches != a.settings.map(|on| if on { 1. } else { 0. })
    {
        return None;
    }
    let scale = dpi as f32 / 96.;
    let mut area = RECT {
        left: width,
        top: height,
        right: 0,
        bottom: 0,
    };
    for &(id, b) in &a.hits {
        let child_hovered =
            matches!((id,a.hover),(Action::Info(i,r),Some(Action::Global(j,s))) if (i,r)==(j,s));
        if !child_hovered && a.hover != Some(id) && !a.hover_anim.contains_key(&id) {
            continue;
        }
        // Include the floating card's shadow, stroke and antialiasing fringe.
        let b = b.inset(-12.);
        area.left = area.left.min((b.x * scale).floor() as i32).max(0);
        area.top = area.top.min((b.y * scale).floor() as i32).max(0);
        area.right = area
            .right
            .max(((b.x + b.w) * scale).ceil() as i32)
            .min(width);
        area.bottom = area
            .bottom
            .max(((b.y + b.h) * scale).ceil() as i32)
            .min(height);
    }
    (area.left < area.right && area.top < area.bottom).then_some(area)
}
#[test]
fn gui_hover_repaint_matches_full_frame_after_leaving_card() {
    use windows_sys::Win32::Graphics::GdiPlus::GdipBitmapGetPixel;
    let assets = Assets::new();
    let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
    let draw = |a: &mut App, frame: &Image, clip: Option<RECT>| {
        let d = Draw {
            g: frame.graphics_at(1.25),
            assets: &assets,
        };
        if let Some(b) = clip {
            d.g.clip(r(
                b.left as f32 / 1.25,
                b.top as f32 / 1.25,
                (b.right - b.left) as f32 / 1.25,
                (b.bottom - b.top) as f32 / 1.25,
            ));
        }
        a.hits.clear();
        let mut ui = Ui {
            a,
            d: &d,
            w: 900.,
            h: 590.4,
            clip: r(0., 0., 900., 590.4),
        };
        ui.shell();
        ui.page();
    };
    let partial = Image::blank(1125, 738);
    let full = Image::blank(1125, 738);
    app.hover_anim.insert(Action::Tool(0), 1.);
    draw(&mut app, &partial, None);
    app.hover = Some(Action::Pick);
    let region = hover_region(&app, 120, 1125, 738).unwrap();
    assert!(region.bottom < 738);
    app.tick(0.1);
    draw(&mut app, &partial, Some(region));
    draw(&mut app, &full, None);
    let pixel = |image: &Image, x, y| {
        let mut color = 0;
        unsafe {
            assert_eq!(GdipBitmapGetPixel(image.0, x, y, &mut color), 0);
        }
        color
    };
    for y in 0..738 {
        for x in 0..1125 {
            assert_eq!(
                pixel(&partial, x, y),
                pixel(&full, x, y),
                "pixel ({x}, {y})"
            );
        }
    }
}

struct Window {
    h: HWND,
    s: Box<Surface>,
    a: App,
    transition: Option<Transition>,
    backdrop: Option<Image>,
    overlay: Option<Image>,
    buttons: Vec<NativeButton>,
    editor: HWND,
    editing: Option<Action>,
    editor_bounds: [i32; 4],
    font: HFONT,
    last: Instant,
    armed: bool,
    scrollbar_grab: Option<ScrollbarGrab>,
    folder_click: Option<(Action, Instant)>,
    folder_anchor: Option<R>,
    wheel_delta: i32,
    assets: Assets,
}
#[derive(Clone, Copy)]
enum ScrollbarGrab {
    Page(f32),
    Overlay(f32),
}
// Keep a real Win32 BUTTON for each action. The parent paints their shared
// surface so moving cards, shadows and overlapping popovers composite together.
struct NativeButton {
    id: Action,
    h: HWND,
    bounds: [i32; 4],
    name: String,
}
impl Window {
    unsafe fn sync_buttons(&mut self) {
        let scale = self.s.dpi as f32 / 96.;
        let mut old = std::mem::take(&mut self.buttons);
        for &(id, b) in self.a.hits.iter().rev() {
            if self.buttons.iter().any(|v| v.id == id) || self.a.active_edit == Some(id) {
                continue;
            }
            let name = self.a.control_name(id);
            let bounds = [b.x, b.y, b.w, b.h].map(|v| (v * scale).round() as i32);
            let mut button = if let Some(j) = old.iter().position(|v| v.id == id) {
                old.swap_remove(j)
            } else {
                let h = CreateWindowExW(
                    WS_EX_TRANSPARENT,
                    wide("BUTTON").as_ptr(),
                    wide(&name).as_ptr(),
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | BS_OWNERDRAW as u32,
                    0,
                    0,
                    0,
                    0,
                    self.h,
                    null_mut(),
                    GetModuleHandleW(null()),
                    null(),
                );
                NativeButton {
                    id,
                    h,
                    bounds: [0; 4],
                    name: name.clone(),
                }
            };
            if bounds != button.bounds {
                MoveWindow(button.h, bounds[0], bounds[1], bounds[2], bounds[3], 0);
                button.bounds = bounds;
            }
            if button.name != name {
                SetWindowTextW(button.h, wide(&name).as_ptr());
                button.name = name;
            }
            self.buttons.push(button);
        }
        for button in old {
            DestroyWindow(button.h);
        }
        self.raise_editor();
    }
    unsafe fn raise_editor(&self) {
        if !self.editor.is_null() {
            SetWindowPos(
                self.editor,
                HWND_TOP,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }
    unsafe fn restore_focus(&self) {
        if self.editing.is_some() {
            if !self.editor.is_null() {
                SetFocus(self.editor);
            }
        } else {
            let target = self
                .buttons
                .iter()
                .find(|b| Some(b.id) == self.a.focus)
                .map_or(self.h, |b| b.h);
            SetFocus(target);
        }
    }
    unsafe fn size(&mut self, dpi: u32) {
        if IsIconic(self.h) != 0 {
            return;
        }
        let mut rect: RECT = zeroed();
        GetClientRect(self.h, &mut rect);
        let resized = self.s.width != rect.right || self.s.height != rect.bottom;
        self.s.width = rect.right.max(1);
        self.s.height = rect.bottom.max(1);
        let dpi = if dpi == 0 {
            GetDpiForWindow(self.h)
        } else {
            dpi
        };
        if dpi != self.s.dpi {
            self.read_edit();
            self.end_edit();
            self.s.dpi = dpi.max(96);
            DeleteObject(self.font);
            self.font = null_mut();
        }
        self.transition = None;
        self.backdrop = None;
        if resized {
            self.overlay = None;
            self.s.frame = None;
            let radius = (26 * self.s.dpi / 96) as i32;
            let region = if IsZoomed(self.h) != 0 {
                null_mut()
            } else {
                CreateRoundRectRgn(0, 0, self.s.width + 1, self.s.height + 1, radius, radius)
            };
            if SetWindowRgn(self.h, region, 1) == 0 && !region.is_null() {
                DeleteObject(region);
            }
        }
        let focused = !GetFocus().is_null();
        self.render();
        self.refresh_hover();
        if focused {
            self.restore_focus();
        }
    }
    fn arm(&mut self) {
        if !self.armed {
            unsafe {
                SetTimer(self.h, ANIMATION_TIMER, 16, None);
            }
            self.armed = true;
            self.last = Instant::now();
        }
    }
    unsafe fn schedule_feedback(&self) {
        if let Some(until) = self.a.feedback_deadline() {
            let millis = until.saturating_duration_since(Instant::now()).as_millis() as u32;
            SetTimer(self.h, FEEDBACK_TIMER, millis + 1, None);
        } else {
            KillTimer(self.h, FEEDBACK_TIMER);
        }
    }
    unsafe fn schedule_work(&self) {
        if self.a.work_pending() {
            SetTimer(self.h, WORK_TIMER, 75, None);
        } else {
            KillTimer(self.h, WORK_TIMER);
        }
    }
    unsafe fn render(&mut self) {
        self.render_region(None);
    }
    unsafe fn render_region(&mut self, dirty: Option<RECT>) {
        self.s.global_work = self.a.global_work
            || self.a.uninstall_working
            || self.a.projects.writing
            || self.a.settings_writing;
        self.s.task_work = self.a.task.is_some();
        self.s.update_banner = self.a.modal.is_none() && self.a.updates.notice.is_some();
        // Keep the confirmation frame during short operations. Do not delay
        // replacement prompts, cancellation, or the window-close decision.
        if self.s.frame.is_some()
            && self.a.modal == Some(Modal::InstallProgress)
            && !self.a.install_delay.elapsed()
            && self.a.task.as_ref().is_some_and(|task| {
                !task.close_offer && task.confirmation.is_none() && !task.cancelling
            })
        {
            self.a.hits.clear();
            self.end_edit();
            return;
        }
        let (pw, ph) = (self.s.width, self.s.height);
        let scale = self.s.dpi as f32 / 96.;
        let (w, h) = (pw as f32 / scale, ph as f32 / scale);
        let full = r(0., 0., w, h);
        let pixels = r(0., 0., pw as f32, ph as f32);
        let frame = self.s.frame.take().unwrap_or_else(|| Image::blank(pw, ph));
        let d = Draw {
            g: frame.graphics_at(scale),
            assets: &self.assets,
        };
        if let Some(b) = &dirty {
            d.g.clip(r(
                b.left as f32 / scale,
                b.top as f32 / scale,
                (b.right - b.left) as f32 / scale,
                (b.bottom - b.top) as f32 / scale,
            ));
        }
        self.a.hits.clear();
        self.a.edit = None;
        self.a.page_scrollbar = None;
        self.a.overlay_scrollbar = None;
        let modal = self.a.modal;
        let popup = matches!(
            modal,
            Some(Modal::Draft | Modal::Quick | Modal::Projects | Modal::Folder | Modal::Shortcuts)
        );
        let mut ui = Ui {
            a: &mut self.a,
            d: &d,
            w,
            h,
            clip: full,
        };
        let elapsed = self
            .transition
            .as_ref()
            .map(|tr| (tr.time.elapsed().as_secs_f32() / 0.255).min(1.))
            .unwrap_or(1.);
        let folder_scroll =
            dirty.is_some() && modal == Some(Modal::Folder) && self.folder_anchor.is_some();
        if folder_scroll {
            ui.a.hits
                .push((Action::Folder, self.folder_anchor.unwrap()));
        } else if modal.is_none() || self.backdrop.is_none() || popup {
            ui.shell();
            let area = ui.content();
            let saved = d.g.save();
            d.g.clip(area);
            let page_state = d.g.save();
            let eased = 1. - (1. - elapsed).powi(3);
            let slide = self.transition.as_ref().is_some_and(|tr| {
                matches!(
                    (tr.from, tr.to),
                    (Page::Home, Page::Detail) | (Page::Detail, Page::Home)
                )
            });
            if let Some(tr) = &self.transition {
                if elapsed < 1. {
                    let source = r(
                        area.x * scale,
                        area.y * scale,
                        area.w * scale,
                        area.h * scale,
                    );
                    let outgoing = if slide {
                        if tr.to == Page::Detail {
                            -area.w * 0.28
                        } else {
                            area.w
                        }
                    } else {
                        0.
                    };
                    d.g.image(&tr.image, area.shift(outgoing * eased, 0.), source);
                    d.box_(area, 0., with_alpha(BG, (120. * eased) as u8), 0);
                    if slide {
                        let dx = if tr.to == Page::Detail {
                            area.w
                        } else {
                            -area.w * 0.28
                        };
                        d.g.translate(dx * (1. - eased), 0.);
                    } else {
                        d.g.translate(0., 8. * (1. - eased));
                    }
                }
            }
            ui.page();
            if modal == Some(Modal::Folder) {
                self.folder_anchor = Some(area);
            }
            if elapsed < 1. && !slide {
                d.box_(area, 0., with_alpha(BG, ((1. - eased) * 220.) as u8), 0);
            }
            d.g.restore(page_state);
            // Returning reveals the inventory underneath the departing details.
            if elapsed < 1.
                && let Some(tr) = &self.transition
                && tr.from == Page::Detail
                && tr.to == Page::Home
            {
                let src = r(
                    area.x * scale,
                    area.y * scale,
                    area.w * scale,
                    area.h * scale,
                );
                d.g.image(&tr.image, area.shift(area.w * eased, 0.), src);
            }
            d.g.restore(saved);
        }
        if let Some(m) = modal {
            if !popup && self.backdrop.is_none() {
                // Downsample then interpolate for the native frosted overlay.
                drop(ui);
                drop(d);
                let bw = (pw / 6).max(1);
                let bh = (ph / 6).max(1);
                let blur = Image::blank(bw, bh);
                blur.graphics()
                    .image(&frame, r(0., 0., bw as f32, bh as f32), pixels);
                // Upsample the static backdrop once, including its translucent edges.
                let background = Image::blank(pw, ph);
                {
                    let g = background.graphics();
                    g.clear(BG);
                    g.image(&blur, pixels, r(0., 0., bw as f32, bh as f32));
                }
                self.backdrop = Some(background);
                self.s.frame = Some(frame);
                self.transition = None;
                self.render();
                return;
            }
            if let Some(blur) = &self.backdrop {
                d.g.image(blur, full, pixels);
            }
            let t = if ui.a.motion {
                1. - (1. - (ui.a.start.elapsed().as_secs_f32() / 0.225).min(1.)).powi(3)
            } else {
                1.
            };
            if t < 1. {
                let layer = self.overlay.get_or_insert_with(|| Image::blank(pw, ph));
                let overlay = Draw {
                    g: layer.graphics_at(scale),
                    assets: &self.assets,
                };
                overlay.g.clear(0);
                {
                    let mut animated = Ui {
                        a: ui.a,
                        d: &overlay,
                        w,
                        h,
                        clip: full,
                    };
                    if popup {
                        animated.popover(m, t);
                    } else {
                        animated.dialog(m, t);
                    }
                }
                drop(overlay);
                d.g.image_alpha(layer, full, pixels, t);
            } else {
                self.overlay = None;
                if popup {
                    ui.popover(m, t);
                } else {
                    ui.dialog(m, t);
                }
            }
            self.s.modal = true;
        } else {
            self.s.modal = false;
            self.overlay = None;
            self.backdrop = None;
        }
        ui.tooltip();
        self.s.title = ui.a.title_h as i32;
        drop(d);
        self.s.present(frame, dirty.as_ref());
        if dirty.is_none() || folder_scroll {
            self.sync_buttons();
        }
        if dirty.is_none() {
            self.sync_edit();
        }
        RedrawWindow(
            self.h,
            dirty.as_ref().map_or(null(), |b| b),
            null_mut(),
            RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW,
        );
        if elapsed >= 1. {
            self.transition = None;
        }
    }
    unsafe fn read_edit(&mut self) {
        if let Some(id) = self.editing {
            let mut buf = vec![0; GetWindowTextLengthW(self.editor) as usize + 1];
            let len = GetWindowTextW(self.editor, buf.as_mut_ptr(), buf.len() as i32);
            self.a
                .input(id, String::from_utf16_lossy(&buf[..len as usize]));
        }
    }
    unsafe fn end_edit(&mut self) {
        if !self.editor.is_null() {
            DestroyWindow(self.editor);
            self.editor = null_mut();
            self.editing = None;
            self.editor_bounds = [0; 4];
        }
    }
    unsafe fn sync_edit(&mut self) {
        let want = self.a.edit;
        if want.map(|v| v.0) != self.editing {
            self.end_edit();
        }
        let Some((id, b)) = want else { return };
        let f = self.s.dpi as f32 / 96.;
        let at = |n: f32| (n * f).round() as i32;
        let created = self.editor.is_null();
        if created {
            let multi = matches!(id, Action::Rules | Action::LaunchArguments);
            let style = if multi {
                ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN
            } else {
                ES_AUTOHSCROLL
            };
            self.editor = CreateWindowExW(
                0,
                wide("EDIT").as_ptr(),
                wide("").as_ptr(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_CLIPSIBLINGS
                    | style as u32
                    | if multi { WS_VSCROLL } else { 0 },
                0,
                0,
                0,
                0,
                self.h,
                100 as _,
                GetModuleHandleW(null()),
                null(),
            );
            self.editing = Some(id);
            if self.font.is_null() {
                self.font = CreateFontW(
                    -at(Text::BODY.size as f32),
                    0,
                    0,
                    0,
                    400,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    0,
                    0,
                    CLEARTYPE_QUALITY as u32,
                    0,
                    wide(FONT_FACE).as_ptr(),
                );
            }
            SendMessageW(self.editor, WM_SETFONT, self.font as usize, 1);
            if !multi {
                SendMessageW(
                    self.editor,
                    EM_SETMARGINS,
                    (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                    0,
                );
            }
        }
        // Borderless single-line EDIT starts at the top of its client rectangle.
        let mut height = at(b.h);
        if !matches!(id, Action::Rules | Action::LaunchArguments) {
            let dc = GetDC(self.editor);
            if !dc.is_null() {
                let old = SelectObject(dc, self.font);
                let mut metrics: TEXTMETRICW = zeroed();
                if GetTextMetricsW(dc, &mut metrics) != 0 {
                    height = metrics.tmHeight.min(height);
                }
                SelectObject(dc, old);
                ReleaseDC(self.editor, dc);
            }
        }
        let bounds = [at(b.x), at(b.y) + (at(b.h) - height) / 2, at(b.w), height];
        if created || bounds != self.editor_bounds {
            MoveWindow(self.editor, bounds[0], bounds[1], bounds[2], bounds[3], 1);
            self.editor_bounds = bounds;
        }
        if created {
            SetWindowTextW(self.editor, wide(self.a.value(id)).as_ptr());
            SendMessageW(self.editor, EM_SETSEL as u32, 0, -1);
            SetFocus(self.editor);
        }
        self.raise_editor();
    }
    unsafe fn activate_item(&mut self, id: Action, double_notify: bool) {
        if double_notify && !matches!(id, Action::FolderRow(_)) {
            return;
        }
        if matches!(id, Action::FolderRow(_)) && self.a.modal == Some(Modal::Folder) {
            let repeated = self
                .folder_click
                .is_some_and(|(last, at)| last == id && at.elapsed().as_millis() <= 500);
            let double = double_notify || repeated;
            self.folder_click = if double {
                None
            } else {
                Some((id, Instant::now()))
            };
            if double {
                self.activate(id);
                if self.a.modal == Some(Modal::Folder) {
                    self.activate(Action::Ok);
                }
            } else {
                self.activate(id);
            }
            return;
        }
        self.folder_click = None;
        self.activate(id);
    }
    unsafe fn activate(&mut self, id: Action) {
        if let Action::PathLink(path) = id
            && !self.a.can_open_path(path)
        {
            return;
        }
        if (self.a.projects.writing || self.a.projects.planning)
            && !matches!(id, Action::Min | Action::Max | Action::Close)
        {
            return;
        }
        self.a.links.clear();
        self.read_edit();
        if matches!(id, Action::Clear | Action::ClearFind) {
            self.end_edit();
        }
        if !matches!(
            id,
            Action::Search
                | Action::FindTool
                | Action::Rules
                | Action::Address
                | Action::LaunchName
                | Action::LaunchExe
                | Action::LaunchArguments
                | Action::Field(_)
                | Action::Hash
                | Action::Version
        ) {
            self.a.active_edit = None;
        }
        let old = self.a.page;
        let modal = self.a.modal;
        let official = self.a.official;
        self.a.focus = Some(id);
        match id {
            Action::Min => {
                ShowWindow(self.h, SW_MINIMIZE);
                return;
            }
            Action::Max => {
                ShowWindow(
                    self.h,
                    if IsZoomed(self.h) != 0 {
                        SW_RESTORE
                    } else {
                        SW_MAXIMIZE
                    },
                );
                return;
            }
            Action::Close => {
                PostMessageW(self.h, WM_CLOSE, 0, 0);
                return;
            }
            Action::PathLink(id) => {
                if let Err(reason) = links::reveal(self.a.links.value(id)) {
                    MessageBoxW(
                        self.h,
                        wide(reason).as_ptr(),
                        wide("Cart").as_ptr(),
                        MB_OK | MB_ICONINFORMATION,
                    );
                }
            }
            Action::CopyProjectDiagnostic => {
                if copy_text(self.h, &self.a.project_diagnostic()) {
                    self.a.error.clear();
                    self.a.show_inline(id, Duration::from_secs(2));
                } else {
                    self.a.clear_inline(id);
                    self.a.error = choose("Copy failed. Try again.", "复制失败，请重试").into();
                }
            }
            Action::Zip | Action::Manage(model::Manage::Upload) => {
                let mut filename = [0u16; 32768];
                let filter = wide(match id {
                    Action::Zip if self.a.tools[self.a.tool].id == "pnpm" => {
                        choose("pnpm package\0*.zip;*.exe\0", "pnpm 安装包\0*.zip;*.exe\0")
                    }
                    Action::Zip => choose("ZIP archive\0*.zip\0", "ZIP 压缩包\0*.zip\0"),
                    _ => choose("Tool icon\0*.png;*.ico\0", "工具图标\0*.png;*.ico\0"),
                });
                let mut choose: OPENFILENAMEW = zeroed();
                choose.lStructSize = size_of::<OPENFILENAMEW>() as u32;
                choose.hwndOwner = self.h;
                choose.lpstrFilter = filter.as_ptr();
                choose.lpstrFile = filename.as_mut_ptr();
                choose.nMaxFile = filename.len() as u32;
                choose.Flags = OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR;
                if GetOpenFileNameW(&mut choose) != 0 {
                    let end = filename
                        .iter()
                        .position(|v| *v == 0)
                        .unwrap_or(filename.len());
                    use std::os::windows::ffi::OsStringExt;
                    let path = std::ffi::OsString::from_wide(&filename[..end]).into();
                    self.a.error.clear();
                    match id {
                        Action::Zip => self.a.zip = path,
                        _ => self.a.upload_icon(path),
                    }
                }
            }
            _ => self.a.apply(id),
        }
        if old != self.a.page && self.a.motion && modal.is_none() {
            if let Some(image) = self.s.frame.take() {
                self.transition = Some(Transition {
                    image,
                    from: old,
                    to: self.a.page,
                    time: Instant::now(),
                });
            }
        }
        if modal != self.a.modal {
            self.a.hover = None;
            self.a.pressed = None;
            self.backdrop = None;
        }
        if old != self.a.page || modal != self.a.modal || official != self.a.official {
            self.wheel_delta = 0;
        }
        self.render();
        if self.a.modal.is_none() {
            self.refresh_hover();
        }
        self.restore_focus();
        self.arm();
        self.schedule_feedback();
        self.schedule_work();
    }
    // Hit-test the freshly rendered controls, even when Windows hasn't sent a mouse move.
    unsafe fn refresh_hover(&mut self) {
        if self.a.keyboard || self.scrollbar_grab.is_some() || self.a.links.dragging().is_some() {
            return;
        }
        let mut pt: POINT = zeroed();
        if GetCursorPos(&mut pt) == 0 {
            return;
        }
        let target = WindowFromPoint(pt);
        let inside = target == self.h || IsChild(self.h, target) != 0;
        let hit = if inside && ScreenToClient(self.h, &mut pt) != 0 {
            let scale = self.s.dpi as f32 / 96.;
            self.hit_at(pt.x as f32 / scale, pt.y as f32 / scale)
        } else {
            None
        };
        if inside {
            self.update_cursor(hit);
        }
        if self.a.hover != hit {
            self.a.hover = hit;
            self.arm();
        }
    }
    fn client_point(&self, l: isize) -> (f32, f32) {
        let (x, y) = coord(l);
        let f = self.s.dpi as f32 / 96.;
        (x as f32 / f, y as f32 / f)
    }
    fn hit(&self, l: isize) -> Option<Action> {
        let (x, y) = self.client_point(l);
        self.hit_at(x, y)
    }
    fn hit_at(&self, x: f32, y: f32) -> Option<Action> {
        self.a
            .hits
            .iter()
            .rev()
            .find(|(id, b)| {
                b.contains(x, y)
                    && match id {
                        Action::PathLink(id) => self.a.links.contains(*id, x, y),
                        _ => true,
                    }
            })
            .map(|(a, _)| *a)
    }
    unsafe fn update_cursor(&self, hit: Option<Action>) {
        let cursor = match hit {
            Some(Action::OpenCartRelease) => IDC_HAND,
            Some(Action::PathLink(id)) if !self.a.links.selecting() && self.a.can_open_path(id) => {
                IDC_HAND
            }
            Some(
                Action::PathLink(_)
                | Action::Search
                | Action::FindTool
                | Action::Address
                | Action::Version
                | Action::Field(_)
                | Action::Hash
                | Action::LaunchName
                | Action::LaunchExe
                | Action::LaunchArguments,
            ) => IDC_IBEAM,
            Some(Action::Rules) if self.a.modal == Some(Modal::Rules) => IDC_IBEAM,
            _ => IDC_ARROW,
        };
        SetCursor(LoadCursorW(null_mut(), cursor));
    }
    fn focused_version(&self) -> Option<usize> {
        if self.a.modal.is_none() && self.a.page == Page::Detail {
            self.a.focus.and_then(|action| self.a.row_index(action))
        } else {
            None
        }
    }
    unsafe fn scroll_page(&mut self, offset: usize) {
        if *self.a.page_offset() != offset {
            let focused = !GetFocus().is_null();
            *self.a.page_offset() = offset;
            self.render();
            self.refresh_hover();
            self.arm();
            if focused {
                self.restore_focus();
            }
        }
    }
    unsafe fn scroll_overlay(&mut self, offset: usize) {
        if self.a.overlay_scroll != offset {
            let focused = !GetFocus().is_null();
            self.a.overlay_scroll = offset;
            self.a.hover = None;
            if self.a.modal == Some(Modal::Folder)
                && self.folder_anchor.is_some()
                && self.s.frame.is_some()
                && self.transition.is_none()
                && self.overlay.is_none()
                && let Some(area) = self.a.projects.folder_area
            {
                // Clear row hover locally. Arming a new animation here would
                // immediately repaint the entire page on the next timer tick.
                self.a.hover_anim.retain(|action, _| {
                    !matches!(
                        action,
                        Action::FolderRow(_)
                            | Action::EnterFolder(_)
                            | Action::FolderToggle(_)
                            | Action::ScrollUp
                            | Action::ScrollDown
                    )
                });
                let scale = self.s.dpi as f32 / 96.;
                self.render_region(Some(RECT {
                    left: ((area.x + 2.) * scale).floor() as i32,
                    top: (area.y * scale).floor() as i32,
                    right: ((area.x + area.w - 2.) * scale).ceil() as i32,
                    bottom: ((area.y + area.h) * scale).ceil() as i32,
                }));
            } else {
                self.render();
                self.refresh_hover();
                self.arm();
            }
            if focused {
                self.restore_focus();
            }
        }
    }
    unsafe fn drag_scrollbar(&mut self, y: f32) {
        match self.scrollbar_grab {
            Some(ScrollbarGrab::Page(grab)) => {
                let offset = self
                    .a
                    .page_scrollbar
                    .as_ref()
                    .map(|bar| bar.offset_at(y, grab));
                if let Some(offset) = offset {
                    self.scroll_page(offset);
                }
            }
            Some(ScrollbarGrab::Overlay(grab)) => {
                let offset = self
                    .a
                    .overlay_scrollbar
                    .as_ref()
                    .map(|bar| bar.offset_at(y, grab));
                if let Some(offset) = offset {
                    self.scroll_overlay(offset);
                }
            }
            None => {}
        }
    }
    unsafe fn redraw_link(&mut self, id: model::PathId) {
        if self.a.modal.is_none()
            && self.transition.is_none()
            && self.editor.is_null()
            && self.s.frame.is_some()
            && let Some((_, b)) = self
                .a
                .hits
                .iter()
                .find(|(action, _)| *action == Action::PathLink(id))
        {
            let scale = self.s.dpi as f32 / 96.;
            let b = b.inset(-4.);
            self.render_region(Some(RECT {
                left: ((b.x * scale).floor() as i32).max(0),
                top: ((b.y * scale).floor() as i32).max(0),
                right: (((b.x + b.w) * scale).ceil() as i32).min(self.s.width),
                bottom: (((b.y + b.h) * scale).ceil() as i32).min(self.s.height),
            }));
        } else {
            self.render();
        }
    }
    unsafe fn handle(&mut self, msg: &MSG) -> bool {
        let source = msg.hwnd;
        let button = self.buttons.iter().any(|b| b.h == msg.hwnd);
        let mut routed = *msg;
        if button {
            if matches!(
                msg.message,
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK
            ) {
                let (x, y) = coord(msg.lParam);
                let mut p = POINT { x, y };
                MapWindowPoints(msg.hwnd, self.h, &mut p, 1);
                routed.lParam = ((p.y as isize) << 16) | (p.x as u16 as isize);
            }
            routed.hwnd = self.h;
        }
        let msg = &routed;
        let ours = msg.hwnd == self.h;
        let editor = msg.hwnd == self.editor && !self.editor.is_null();
        if !ours && !editor {
            return false;
        }
        match msg.message {
            WM_CLOSE | TASK_CLOSE if ours && self.a.ask_install_exit() => {
                self.render();
                self.restore_focus();
            }
            TASK_CLOSE if ours => {
                PostMessageW(self.h, WM_CLOSE, 0, 0);
            }
            CLICKED if ours => {
                if let Some(id) = self
                    .buttons
                    .iter()
                    .find(|b| b.h == msg.lParam as HWND)
                    .map(|b| b.id)
                {
                    self.activate_item(id, msg.wParam == 5);
                }
            }
            REFLOW if ours => self.size(msg.wParam as u32),
            EDITED if ours => {
                if msg.lParam as HWND == self.editor && !self.editor.is_null() {
                    self.read_edit();
                    self.render();
                }
            }
            WM_TIMER if ours && msg.wParam == ANIMATION_TIMER => {
                let now = Instant::now();
                let dt = (now - self.last).as_secs_f32();
                self.last = now;
                let modal = self.a.modal;
                let dirty = if self.transition.is_none() && self.s.frame.is_some() {
                    hover_region(&self.a, self.s.dpi, self.s.width, self.s.height)
                } else {
                    None
                };
                let active = self.a.tick(dt);
                self.render_region(dirty);
                if modal != self.a.modal {
                    self.wheel_delta = 0;
                    self.restore_focus();
                    self.schedule_feedback();
                }
                if !active && self.transition.is_none() {
                    KillTimer(self.h, ANIMATION_TIMER);
                    self.armed = false;
                }
            }
            WM_TIMER if ours && msg.wParam == FEEDBACK_TIMER => {
                if self.a.expire_feedback(Instant::now()) {
                    self.render();
                    self.refresh_hover();
                }
                self.schedule_feedback();
            }
            FOLDER_READY | WM_TIMER
                if ours && (msg.message == FOLDER_READY || msg.wParam == FOLDER_RETRY) =>
            {
                if GetCapture() == self.h
                    && (self.scrollbar_grab.is_some() || self.a.pressed.is_some())
                {
                    SetTimer(self.h, FOLDER_RETRY, 16, None);
                    return true;
                }
                KillTimer(self.h, FOLDER_RETRY);
                self.read_edit();
                let modal = self.a.modal;
                let address = self.a.address.clone();
                if self.a.receive_folders() {
                    if modal != self.a.modal {
                        self.backdrop = None;
                        self.folder_click = None;
                    }
                    if self.editing == Some(Action::Address) && self.a.address != address {
                        self.end_edit();
                    }
                    let focused = !GetFocus().is_null();
                    self.a.hover = None;
                    self.render();
                    self.refresh_hover();
                    if focused {
                        self.restore_focus();
                    }
                    self.schedule_work();
                    self.schedule_feedback();
                    self.arm();
                }
            }
            WM_TIMER if ours && msg.wParam == WORK_TIMER => {
                if GetCapture() == self.h
                    && (self.scrollbar_grab.is_some() || self.a.pressed.is_some())
                {
                    return true;
                }
                self.read_edit();
                let modal = self.a.modal;
                if self.a.receive_work() {
                    let focused = !GetFocus().is_null();
                    self.a.hover = None;
                    self.a.pressed = None;
                    if modal != self.a.modal {
                        self.backdrop = None;
                    }
                    self.render();
                    self.refresh_hover();
                    if focused {
                        self.restore_focus();
                    }
                    self.schedule_feedback();
                    self.arm();
                }
                if self.a.close_after_task {
                    PostMessageW(self.h, WM_CLOSE, 0, 0);
                }
                if !self.a.work_pending() {
                    KillTimer(self.h, WORK_TIMER);
                }
            }
            WM_MOUSEMOVE if ours => {
                let (x, y) = self.client_point(msg.lParam);
                if let Some(id) = self.a.links.dragging() {
                    if GetCapture() == self.h {
                        self.a.links.update(x, y);
                        self.update_cursor(Some(Action::PathLink(id)));
                        self.redraw_link(id);
                        return true;
                    }
                    self.a.links.clear();
                }
                if self.scrollbar_grab.is_some() {
                    if GetCapture() == self.h {
                        self.drag_scrollbar(y);
                        return true;
                    }
                    self.scrollbar_grab = None;
                }
                let hit = self.hit(msg.lParam);
                if self.a.keyboard && !editor && hit != self.a.hover {
                    self.a.keyboard = false;
                    self.render();
                }
                if hit != self.a.hover {
                    self.a.hover = hit;
                    self.arm();
                }
                self.update_cursor(hit);
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: source,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut track);
            }
            0x02A3 if ours => {
                self.a.hover = None;
                self.arm();
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if ours => {
                self.scrollbar_grab = None;
                let (x, y) = self.client_point(msg.lParam);
                let hit = self.hit(msg.lParam);
                // A fast click can arrive before the hover frame exposes the row's buttons.
                let hit = if matches!(hit, Some(Action::LaunchTarget(_))) {
                    self.a.keyboard = false;
                    self.a.hover = hit;
                    self.render();
                    self.hit(msg.lParam)
                } else {
                    hit
                };
                if let Some(Action::PathLink(id)) = hit {
                    self.read_edit();
                    self.a.active_edit = None;
                    self.a.keyboard = false;
                    self.a.focus = hit;
                    self.a.pressed = None;
                    self.a.links.begin(id, x, y);
                    self.render();
                    self.restore_focus();
                    SetCapture(self.h);
                    return true;
                }
                if let Some(Action::PathLink(id)) = self.a.focus {
                    self.a.links.clear();
                    self.redraw_link(id);
                }
                let grab_at = |bar: &model::Scrollbar| {
                    if bar.thumb.contains(x, y) {
                        y - bar.thumb.y
                    } else {
                        bar.thumb.h / 2.
                    }
                };
                let grab = self
                    .a
                    .page_scrollbar
                    .as_ref()
                    .filter(|bar| bar.track.contains(x, y))
                    .map(|bar| ScrollbarGrab::Page(grab_at(bar)))
                    .or_else(|| {
                        self.a
                            .overlay_scrollbar
                            .as_ref()
                            .filter(|bar| bar.track.contains(x, y))
                            .map(|bar| ScrollbarGrab::Overlay(grab_at(bar)))
                    });
                if let Some(grab) = grab {
                    self.scrollbar_grab = Some(grab);
                    self.a.pressed = None;
                    SetCapture(self.h);
                    self.drag_scrollbar(y);
                    return true;
                }
                let hide_ring = self.a.keyboard;
                self.a.keyboard = false;
                self.a.hover = hit;
                self.a.pressed = hit;
                self.a.focus = self.a.pressed;
                if hide_ring {
                    self.render();
                }
                SetCapture(self.h);
                self.arm();
            }
            WM_LBUTTONUP if ours => {
                if let Some(id) = self.a.links.dragging() {
                    let (x, y) = self.client_point(msg.lParam);
                    let captured = GetCapture() == self.h;
                    let open = self.a.links.finish(x, y);
                    if captured {
                        ReleaseCapture();
                    }
                    self.a.hover = self.hit(msg.lParam);
                    self.update_cursor(self.a.hover);
                    if captured
                        && open == Some(id)
                        && self.a.can_open_path(id)
                        && self.a.hover == Some(Action::PathLink(id))
                    {
                        self.activate(Action::PathLink(id));
                    } else {
                        self.render();
                    }
                    return true;
                }
                if self.scrollbar_grab.is_some() {
                    if GetCapture() == self.h {
                        self.drag_scrollbar(self.client_point(msg.lParam).1);
                        ReleaseCapture();
                    }
                    self.scrollbar_grab = None;
                    self.refresh_hover();
                    return true;
                }
                ReleaseCapture();
                let hit = self.hit(msg.lParam);
                let press = self.a.pressed.take();
                if let Some(id) = hit.filter(|v| Some(*v) == press) {
                    self.activate_item(id, false);
                } else {
                    self.folder_click = None;
                    self.arm();
                }
            }
            WM_MOUSEWHEEL => {
                const WHEEL_STEP: i32 = 120;
                self.wheel_delta += (msg.wParam >> 16) as i16 as i32;
                let steps = self.wheel_delta / WHEEL_STEP;
                self.wheel_delta %= WHEEL_STEP;
                if steps == 0 {
                    return true;
                }
                if self.a.keyboard {
                    self.a.keyboard = false;
                    self.render();
                    self.refresh_hover();
                }
                let mut pt = msg.pt;
                ScreenToClient(self.h, &mut pt);
                // Include the gutter and the blank part of the final line so
                // the user can scroll back without repositioning the pointer.
                let scale = self.s.dpi as f32 / 96.;
                let link = self
                    .a
                    .hits
                    .iter()
                    .rev()
                    .find_map(|(action, b)| match action {
                        Action::PathLink(id)
                            if b.contains(pt.x as f32 / scale, pt.y as f32 / scale) =>
                        {
                            Some(*id)
                        }
                        _ => None,
                    });
                if let Some(id) = link
                    && self.a.links.scroll(id, -steps as isize)
                {
                    self.redraw_link(id);
                } else if let Some(bar) = &self.a.page_scrollbar {
                    let max = bar.max_offset;
                    let step = if self.a.page == Page::Home { 83 } else { 1 };
                    let offset = self
                        .a
                        .page_offset()
                        .saturating_add_signed(-steps as isize * step);
                    self.scroll_page(offset.min(max));
                } else if self.a.modal.is_some() && self.a.overlay_max_scroll != 0 {
                    let offset = self
                        .a
                        .overlay_scroll
                        .saturating_add_signed(-steps as isize)
                        .min(self.a.overlay_max_scroll);
                    if self.a.modal == Some(Modal::Folder) {
                        self.scroll_overlay(offset);
                    } else {
                        self.a.overlay_scroll = offset;
                        self.render();
                        self.refresh_hover();
                    }
                }
            }
            WM_KEYDOWN => {
                let key = msg.wParam as u16;
                self.a.keyboard = true;
                if key == VK_K
                    && GetKeyState(VK_CONTROL as i32) < 0
                    && GetKeyState(VK_MENU as i32) >= 0
                    && self.a.modal.is_none()
                {
                    if self.editing != Some(Action::FindTool) {
                        self.activate(Action::FindTool);
                    }
                    if !self.editor.is_null() {
                        SendMessageW(self.editor, EM_SETSEL as u32, 0, -1);
                    }
                    return true;
                }
                if key == VK_DELETE
                    && self.a.modal == Some(Modal::Projects)
                    && let Some(Action::Choice(i)) = self.a.focus
                    && self.a.hits.iter().any(|(id, _)| *id == Action::Choice(i))
                {
                    if msg.lParam & (1 << 30) == 0 {
                        self.activate(Action::RemoveSavedProject(i));
                    }
                    return true;
                }
                if !editor
                    && let Some(Action::PathLink(id)) = self.a.focus
                    && self.a.hits.iter().any(|(a, _)| *a == Action::PathLink(id))
                {
                    if GetKeyState(VK_CONTROL as i32) < 0 {
                        if key == VK_A {
                            self.a.links.select_all(id);
                            self.redraw_link(id);
                            return true;
                        }
                        if key == VK_C {
                            if let Some(value) = self.a.links.selected(id)
                                && !copy_text(self.h, value)
                            {
                                MessageBoxW(
                                    self.h,
                                    wide(choose("Copy failed. Try again.", "复制失败，请重试"))
                                        .as_ptr(),
                                    wide("Cart").as_ptr(),
                                    MB_OK | MB_ICONWARNING,
                                );
                            }
                            return true;
                        }
                    }
                    if key == VK_ESCAPE && self.a.links.selected(id).is_some() {
                        self.a.links.clear();
                        self.redraw_link(id);
                        return true;
                    }
                    if matches!(key, VK_TAB | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) {
                        self.a.links.clear();
                    }
                }
                if key == VK_ESCAPE {
                    if self.a.global_work || self.a.uninstall_working || self.a.settings_writing {
                        return true;
                    }
                    if self.a.modal.is_some() {
                        self.activate(Action::Cancel)
                    } else if self.editing == Some(Action::FindTool)
                        && !self.a.tool_query.is_empty()
                    {
                        self.activate(Action::ClearFind)
                    } else if editor {
                        self.a.active_edit = None;
                        self.render();
                        SetFocus(self.h);
                    } else if self.a.page == Page::Detail {
                        self.activate(Action::Back)
                    }
                    return true;
                }
                if editor
                    && key != VK_TAB
                    && (key != VK_RETURN
                        || matches!(self.editing, Some(Action::Rules | Action::LaunchArguments)))
                {
                    return false;
                }
                if editor && key == VK_RETURN {
                    self.read_edit();
                    if self.editing == Some(Action::Address) {
                        self.activate(Action::Locate);
                        return true;
                    }
                    if self.editing == Some(Action::FindTool)
                        && !self.a.tool_query.trim().is_empty()
                        && let Some(&tool) = self.a.home_tools().first()
                    {
                        self.activate(Action::Tool(tool));
                        return true;
                    }
                    if matches!(
                        self.editing,
                        Some(Action::Field(_) | Action::LaunchExe | Action::LaunchName)
                    ) && self.a.hits.iter().any(|(id, _)| *id == Action::Ok)
                    {
                        self.activate(Action::Ok);
                        return true;
                    }
                    self.a.active_edit = None;
                    self.render();
                    SetFocus(self.h);
                    return true;
                }
                if self.a.modal == Some(Modal::Shortcuts)
                    && matches!(key, VK_UP | VK_DOWN | VK_HOME | VK_END)
                    && !self.a.shortcuts.working
                    && self.a.shortcuts.removing.is_none()
                {
                    let targets = self.a.shortcuts.targets(self.a.shortcuts.restoring);
                    let visible = targets.len().saturating_sub(self.a.overlay_max_scroll);
                    if visible > 0 {
                        let current = match self.a.focus {
                            Some(
                                Action::LaunchTarget(t)
                                | Action::LaunchEdit(t)
                                | Action::LaunchDetails(t)
                                | Action::LaunchRemove(t),
                            ) => targets.iter().position(|&v| v == t),
                            _ => None,
                        };
                        let last = targets.len() - 1;
                        let index = match (key, current) {
                            (VK_HOME, _) => 0,
                            (VK_END, _) | (VK_UP, None) => last,
                            (VK_UP, Some(i)) => i.saturating_sub(1),
                            (_, Some(i)) => (i + 1).min(last),
                            _ => 0,
                        };
                        self.a.overlay_scroll = self
                            .a
                            .overlay_scroll
                            .min(index)
                            .max((index + 1).saturating_sub(visible));
                        self.a.focus = Some(Action::LaunchTarget(targets[index]));
                        self.render();
                        self.restore_focus();
                        return true;
                    }
                }
                if matches!(
                    self.a.modal,
                    Some(Modal::Quick | Modal::Draft | Modal::Projects)
                ) && matches!(key, VK_UP | VK_DOWN | VK_HOME | VK_END)
                {
                    let visible = self
                        .a
                        .hits
                        .iter()
                        .filter(|(id, _)| matches!(id, Action::Choice(_)))
                        .count();
                    if visible > 0 {
                        let last = visible + self.a.overlay_max_scroll - 1;
                        let index = match (key, self.a.focus) {
                            (VK_HOME, _) => 0,
                            (VK_END, _) => last,
                            (VK_DOWN, Some(Action::Choice(i))) => (i + 1).min(last),
                            (VK_UP, Some(Action::Choice(i))) => i.saturating_sub(1).min(last),
                            (VK_UP, _) => last,
                            _ => 0,
                        };
                        self.a.overlay_scroll = self
                            .a
                            .overlay_scroll
                            .min(index)
                            .max((index + 1).saturating_sub(visible));
                        self.a.focus = Some(Action::Choice(index));
                        self.render();
                        self.restore_focus();
                        return true;
                    }
                }
                if !editor && self.a.modal.is_none() && self.a.page == Page::Detail {
                    if self.a.tools[self.a.tool].official()
                        && matches!(self.a.focus, Some(Action::Local | Action::Official))
                        && matches!(key, VK_LEFT | VK_RIGHT | VK_HOME | VK_END)
                    {
                        self.activate(if key == VK_HOME || key == VK_LEFT {
                            Action::Local
                        } else {
                            Action::Official
                        });
                        return true;
                    }
                    if let Some(i) = self.focused_version()
                        && matches!(key, VK_UP | VK_DOWN | VK_HOME | VK_END)
                    {
                        let len = self.a.versions().len();
                        if len > 0 {
                            let index = match key {
                                VK_HOME => 0,
                                VK_END => len - 1,
                                VK_UP => i.saturating_sub(1),
                                _ => i + 1,
                            }
                            .min(len - 1);
                            self.a.reveal_version(index);
                            self.a.focus = Some(self.a.row_action(index));
                            self.render();
                            self.restore_focus();
                        }
                        return true;
                    }
                }
                if !editor
                    && self.a.modal.is_none()
                    && self.a.page == Page::Project
                    && let Some(i) = (match self.a.focus {
                        Some(Action::ProjectTool(i)) => Some(i),
                        Some(Action::Draft) => Some(self.a.tool),
                        _ => None,
                    })
                    && matches!(key, VK_UP | VK_DOWN | VK_HOME | VK_END)
                {
                    let order = self.a.project_tools();
                    let slot = order.iter().position(|&tool| tool == i).unwrap_or(0);
                    let index = order[match key {
                        VK_HOME => 0,
                        VK_END => order.len() - 1,
                        VK_UP => slot.saturating_sub(1),
                        _ => (slot + 1).min(order.len() - 1),
                    }];
                    self.a.reveal_project_tool(index);
                    self.a.focus = Some(self.a.project_picker_action(index));
                    self.render();
                    self.restore_focus();
                    return true;
                }
                let picking_tool = self.a.modal == Some(Modal::Pick);
                let on_tools = self.a.modal.is_none() && self.a.page == Page::Home;
                if !editor
                    && (picking_tool || on_tools)
                    && let Some(Action::Tool(i)) = self.a.focus
                    && matches!(key, VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT | VK_HOME | VK_END)
                {
                    let order: Vec<_> = if picking_tool {
                        (0..BUILTIN_COUNT).collect()
                    } else {
                        self.a.home_tools()
                    };
                    if let Some(slot) = order.iter().position(|&tool| tool == i) {
                        let last = order.len() - 1;
                        let columns = if on_tools { self.a.home_columns } else { 2 };
                        let next = match key {
                            VK_UP => slot.saturating_sub(columns),
                            VK_DOWN => (slot + columns).min(last),
                            VK_LEFT => slot.saturating_sub(1),
                            VK_RIGHT => (slot + 1).min(last),
                            VK_HOME => 0,
                            _ => last,
                        };
                        let tool = order[next];
                        if on_tools {
                            self.a.reveal_home_tool(tool);
                        }
                        self.a.focus = Some(Action::Tool(tool));
                        self.render();
                        self.restore_focus();
                        return true;
                    }
                }
                if key == VK_TAB || matches!(key, VK_DOWN | VK_UP | VK_LEFT | VK_RIGHT) {
                    self.read_edit();
                    self.a.active_edit = None;
                    let mut ids = Vec::new();
                    for &(id, _) in &self.a.hits {
                        if !ids.contains(&id)
                            && !matches!(
                                id,
                                Action::Min
                                    | Action::Max
                                    | Action::Close
                                    | Action::RemoveSavedProject(_)
                            )
                        {
                            ids.push(id);
                        }
                    }
                    if !ids.is_empty() {
                        let backwards = (key == VK_TAB && GetKeyState(VK_SHIFT as i32) < 0)
                            || key == VK_LEFT
                            || key == VK_UP;
                        let index = ids.iter().position(|a| Some(*a) == self.a.focus);
                        let next = index.map_or(if backwards { ids.len() - 1 } else { 0 }, |i| {
                            (i as isize + if backwards { -1 } else { 1 })
                                .rem_euclid(ids.len() as isize) as usize
                        });
                        // Only visible cards are in the tab order, so step into the hidden ones.
                        let card = |id| match id {
                            Some(
                                Action::Tool(i)
                                | Action::Quick(i)
                                | Action::Manage(model::Manage::Menu(i)),
                            ) if on_tools => Some(i),
                            _ => None,
                        };
                        if key == VK_TAB
                            && let Some(i) = card(self.a.focus)
                            && card(Some(ids[next])).is_none()
                        {
                            let order = self.a.home_tools();
                            let slot = order.iter().position(|&tool| tool == i);
                            let hidden = slot
                                .and_then(|slot| {
                                    slot.checked_add_signed(if backwards { -1 } else { 1 })
                                })
                                .and_then(|slot| order.get(slot));
                            if let Some(&tool) = hidden {
                                self.a.focus = Some(Action::Tool(tool));
                                self.a.reveal_home_tool(tool);
                                self.render();
                                self.restore_focus();
                                return true;
                            }
                        }
                        if let Some(i) = card(Some(ids[next])) {
                            self.a.reveal_home_tool(i);
                        }
                        self.a.focus = Some(ids[next]);
                        if matches!(
                            ids[next],
                            Action::Search
                                | Action::FindTool
                                | Action::Address
                                | Action::Field(_)
                                | Action::Version
                                | Action::Hash
                                | Action::LaunchName
                                | Action::LaunchExe
                                | Action::LaunchArguments
                        ) || ids[next] == Action::Rules && self.a.modal == Some(Modal::Rules)
                        {
                            self.a.active_edit = self.a.focus;
                        }
                        self.render();
                        self.restore_focus();
                    }
                } else if key == VK_RETURN || key == VK_SPACE {
                    if let Some(index) = self.focused_version()
                        && index < self.a.versions().len()
                        && !self.a.hits.iter().any(|(id, _)| Some(*id) == self.a.focus)
                    {
                        self.a.reveal_version(index);
                        self.render();
                    }
                    if let Some(id) = self
                        .a
                        .focus
                        .filter(|id| self.a.hits.iter().any(|(a, _)| a == id))
                    {
                        self.activate(id);
                    }
                } else {
                    return false;
                }
            }
            _ => return false,
        }
        true
    }
}
pub fn run() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let assets = Assets::new();
        let name = wide("CartReviewWindow");
        let instance = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            hIcon: LoadIconW(instance, CART_ICON),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: name.as_ptr(),
            ..zeroed()
        };
        RegisterClassW(&wc);
        let dpi = GetDpiForSystem();
        let mut work: RECT = zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0);
        let saved = window_size_file().and_then(|file| std::fs::read_to_string(file).ok());
        let (width, height) = initial_size(saved.as_deref(), dpi, work);
        let h = CreateWindowExW(
            WS_EX_APPWINDOW,
            name.as_ptr(),
            wide("Cart").as_ptr(),
            WS_POPUP
                | WS_THICKFRAME
                | WS_MINIMIZEBOX
                | WS_MAXIMIZEBOX
                | WS_SYSMENU
                | WS_CLIPCHILDREN,
            work.left + (work.right - work.left - width).max(0) / 2,
            work.top + (work.bottom - work.top - height).max(0) / 2,
            width,
            height,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if h.is_null() {
            return;
        }
        let (directory, explicit) = model::startup_directory(std::env::args_os().skip(1));
        let mut a = App::new(cart::gui_service::install_root(), directory, explicit);
        let hwnd = h as usize;
        a.projects.folder_wake = Some(std::sync::Arc::new(move || {
            PostMessageW(hwnd as HWND, FOLDER_READY, 0, 0);
        }));
        a.start(explicit);
        let mut motion = 1i32;
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut motion as *mut i32).cast(),
            0,
        );
        a.motion = motion != 0;
        let mut win = Window {
            h,
            a,
            s: Box::new(Surface {
                frame: None,
                dc: CreateCompatibleDC(null_mut()),
                bitmap: null_mut(),
                bitmap_size: (0, 0),
                width: 1,
                height: 1,
                dpi,
                title: 51,
                modal: false,
                update_banner: false,
                global_work: false,
                task_work: false,
            }),
            transition: None,
            backdrop: None,
            overlay: None,
            buttons: Vec::new(),
            editor: null_mut(),
            editing: None,
            editor_bounds: [0; 4],
            font: null_mut(),
            last: Instant::now(),
            armed: false,
            scrollbar_grab: None,
            folder_click: None,
            folder_anchor: None,
            wheel_delta: 0,
            assets,
        };
        SetWindowLongPtrW(h, GWLP_USERDATA, &*win.s as *const Surface as isize);
        win.size(0);
        ShowWindow(h, SW_SHOW);
        win.schedule_work();
        let mut msg = zeroed();
        let window = &raw mut win;
        WINDOW.set(window);
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if !(*window).handle(&msg) {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        WINDOW.set(null_mut());
        if !win.font.is_null() {
            DeleteObject(win.font);
        }
    }
}

#[cfg(test)]
mod size_tests {
    use super::*;

    #[test]
    fn restores_resized_window_at_the_same_dpi() {
        let file = std::env::temp_dir().join(format!("cart-size-{}.json", std::process::id()));
        unsafe {
            let h = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                900,
                700,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(!h.is_null());
            let dpi = GetDpiForWindow(h);
            assert_ne!(
                SetWindowPos(h, null_mut(), 0, 0, 983, 731, SWP_NOACTIVATE | SWP_NOZORDER),
                0
            );
            let result = save_window_size(h, &file);
            DestroyWindow(h);
            result.unwrap();
            let saved = std::fs::read_to_string(&file).unwrap();
            std::fs::remove_file(file).unwrap();
            let work = RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            };
            assert_eq!(initial_size(Some(&saved), dpi, work), (983, 731));
        }
    }

    #[test]
    fn startup_scales_and_limits_saved_dimensions() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 960,
        };
        assert_eq!(initial_size(None, 96, work), (900, 700));
        assert_eq!(initial_size(Some("[1024,800,128]"), 96, work), (768, 600));
        assert_eq!(initial_size(Some("[1600,300,96]"), 96, work), (1280, 455));
        assert_eq!(initial_size(Some("[900,700,0]"), 96, work), (900, 700));
    }
}
