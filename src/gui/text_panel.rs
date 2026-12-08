use super::native::*;
use crate::messages::choose;
use std::cell::Cell;
use std::io;
use std::ptr::null_mut;

const CLASS: &str = "CartTextPanel";
const PRIMARY: u16 = 1;
const SECONDARY: u16 = 2;

struct Panel {
    window: Handle,
    edit: Handle,
    primary: Handle,
    secondary: Handle,
    dpi: Cell<u32>,
    font: Cell<Handle>,
    open: Cell<bool>,
    accepted: Cell<bool>,
    editable: bool,
    input: Interaction,
}

impl Panel {
    fn layout(&self) {
        let dpi = self.dpi.get();
        let (width, height) = client(self.window, dpi);
        place(self.edit, dpi, 14, 14, width - 28, height - 66);
        place(self.primary, dpi, width - 234, height - 42, 104, 28);
        place(self.secondary, dpi, width - 120, height - 42, 104, 28);
    }

    fn set_dpi(&self, dpi: u32) {
        self.dpi.set(dpi);
        let current = font(dpi, 15, 400);
        for window in [self.edit, self.primary, self.secondary] {
            set_font(window, current);
        }
        unsafe { DeleteObject(self.font.replace(current)) };
    }
}

pub fn register_panel() -> io::Result<()> {
    register(CLASS, 6usize as Handle, dispatch)
}

pub fn show(
    owner: Handle,
    title: &str,
    contents: &str,
    editable: bool,
) -> io::Result<Option<String>> {
    let style = WS_OVERLAPPEDWINDOW | WS_POPUP | WS_CLIPCHILDREN;
    let window = open_window(CLASS, title, style, owner, 710, 510)?;
    let mut panel = match create(window, contents, editable) {
        Ok(panel) => Box::new(panel),
        Err(error) => {
            unsafe { DestroyWindow(window) };
            return Err(error);
        }
    };
    let previous_focus = unsafe { GetFocus() };
    unsafe {
        SetWindowLongPtrW(window, GWLP_USERDATA, (&mut *panel as *mut Panel) as isize);
        EnableWindow(owner, 0);
        panel.set_dpi(GetDpiForWindow(window).max(96));
        panel.layout();
        ShowWindow(window, 5);
        SendMessageW(window, 0x0127, 0x10001, 0);
        SetFocus(panel.edit);
    }
    let mut event = Message::default();
    let mut result = Ok(());
    while panel.open.get() {
        let state = unsafe { GetMessageW(&mut event, null_mut(), 0, 0) };
        if state <= 0 {
            if state == 0 {
                unsafe { PostQuitMessage(event.wparam as i32) };
            } else {
                result = Err(io::Error::last_os_error());
            }
            break;
        }
        let ours = event.window == window || unsafe { IsChild(window, event.window) } != 0;
        if ours {
            panel.input.input(window, &event);
        }
        if ours && event.message == WM_KEYDOWN && event.wparam == 27 {
            panel.open.set(false);
        } else if ours
            && event.message == WM_KEYDOWN
            && event.wparam == 13
            && [panel.primary, panel.secondary].contains(&event.window)
        {
            unsafe { SendMessageW(event.window, 0x00f5, 0, 0) };
        } else if !ours || unsafe { IsDialogMessageW(window, &mut event) } == 0 {
            unsafe {
                TranslateMessage(&event);
                DispatchMessageW(&event);
            }
        }
    }
    let contents = panel
        .accepted
        .get()
        .then(|| text(panel.edit).to_string_lossy().into_owned());
    unsafe {
        EnableWindow(owner, 1);
        SetActiveWindow(owner);
        DestroyWindow(window);
        if !previous_focus.is_null() && IsWindowVisible(previous_focus) != 0 {
            SetFocus(previous_focus);
        }
        DeleteObject(panel.font.get());
    }
    result.map(|()| contents)
}

fn create(window: Handle, contents: &str, editable: bool) -> io::Result<Panel> {
    let style = WS_TABSTOP
        | WS_VSCROLL
        | ES_MULTILINE
        | ES_AUTOVSCROLL
        | if editable { 0 } else { ES_READONLY };
    let edit = control(window, 3, "EDIT", "", style, WS_EX_CLIENTEDGE)?;
    unsafe { SendMessageW(edit, 0x00c5, 0x7fff_fffe, 0) }; // EM_SETLIMITTEXT
    set_text(edit, contents);
    let primary_caption = if editable {
        choose("Save", "保存")
    } else {
        choose("Copy all", "全部复制")
    };
    let secondary_caption = if editable {
        choose("Cancel", "取消")
    } else {
        choose("Close", "关闭")
    };
    let primary = super::window::button(window, PRIMARY, primary_caption)?;
    let secondary = super::window::button(window, SECONDARY, secondary_caption)?;
    Ok(Panel {
        window,
        edit,
        primary,
        secondary,
        dpi: Cell::new(96),
        font: Cell::new(null_mut()),
        open: Cell::new(true),
        accepted: Cell::new(false),
        editable,
        input: Interaction::default(),
    })
}

unsafe extern "system" fn dispatch(
    window: Handle,
    msg: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    let panel = unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const Panel).as_ref() };
    if let Some(panel) = panel {
        match msg {
            WM_DRAWITEM => {
                let item = unsafe { &*(lparam as *const DrawItem) };
                let primary = item.control_id == PRIMARY as u32 && panel.editable;
                draw_button(
                    item,
                    panel.font.get(),
                    if primary {
                        ButtonStyle::Primary
                    } else {
                        ButtonStyle::Secondary
                    },
                    high_contrast(),
                    panel.dpi.get(),
                    &panel.input,
                );
                return 1;
            }
            WM_CLOSE => {
                panel.open.set(false);
                return 0;
            }
            WM_SIZE => panel.layout(),
            WM_GETMINMAXINFO => {
                let limits = unsafe { &mut *(lparam as *mut MinMaxInfo) };
                limits.min_track_size = Point {
                    x: scale(panel.dpi.get(), 380),
                    y: scale(panel.dpi.get(), 230),
                };
            }
            WM_DPICHANGED => {
                panel.set_dpi((wparam as u16) as u32);
                let rect = unsafe { &*(lparam as *const Rect) };
                unsafe {
                    SetWindowPos(
                        window,
                        null_mut(),
                        rect.left,
                        rect.top,
                        rect.right - rect.left,
                        rect.bottom - rect.top,
                        0x0014,
                    )
                };
                panel.layout();
            }
            WM_COMMAND if (wparam >> 16) as u16 == 0 => match wparam as u16 {
                PRIMARY if panel.editable => {
                    panel.accepted.set(true);
                    panel.open.set(false);
                }
                PRIMARY => unsafe {
                    SendMessageW(panel.edit, 0x00b1, 0, -1); // EM_SETSEL
                    SendMessageW(panel.edit, 0x0301, 0, 0); // WM_COPY
                    SetFocus(panel.edit);
                },
                SECONDARY => panel.open.set(false),
                _ => {}
            },
            _ => {}
        }
    }
    unsafe { DefWindowProcW(window, msg, wparam, lparam) }
}
