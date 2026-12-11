use super::native::*;
use crate::messages::choose;
use std::cell::Cell;
use std::io;
use std::ptr::null_mut;

const CLASS: &str = "CartTextPanel";
const PRIMARY: u16 = 1;
const SECONDARY: u16 = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Read,
    Edit,
    Confirm { destructive: bool },
}

struct Panel {
    window: Handle,
    heading: Handle,
    edit: Handle,
    primary: Handle,
    secondary: Handle,
    dpi: Cell<u32>,
    font: Cell<Handle>,
    heading_font: Cell<Handle>,
    heading_brush: Handle,
    open: Cell<bool>,
    accepted: Cell<bool>,
    mode: Mode,
    input: Interaction,
}

impl Panel {
    fn layout(&self) {
        let dpi = self.dpi.get();
        let (width, height) = client(self.window, dpi);
        place(self.heading, dpi, 0, 0, width, 62);
        place(self.edit, dpi, 19, 76, width - 38, height - 133);
        let primary = action_width(self.primary, dpi, 96);
        let secondary = action_width(self.secondary, dpi, 82);
        place(
            self.primary,
            dpi,
            width - 19 - primary,
            height - 46,
            primary,
            33,
        );
        place(
            self.secondary,
            dpi,
            width - 27 - primary - secondary,
            height - 46,
            secondary,
            33,
        );
    }

    fn set_dpi(&self, dpi: u32) {
        self.dpi.set(dpi);
        let current = font(dpi, 15, 400);
        for window in [self.edit, self.primary, self.secondary] {
            set_font(window, current);
        }
        let heading = font(dpi, 22, 640);
        set_font(self.heading, heading);
        unsafe {
            DeleteObject(self.font.replace(current));
            DeleteObject(self.heading_font.replace(heading));
        }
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
    show_panel(
        owner,
        title,
        contents,
        if editable { Mode::Edit } else { Mode::Read },
        None,
    )
}

pub fn confirm(
    owner: Handle,
    title: &str,
    description: &str,
    caption: &str,
    destructive: bool,
) -> io::Result<bool> {
    Ok(show_panel(
        owner,
        title,
        description,
        Mode::Confirm { destructive },
        Some(caption),
    )?
    .is_some())
}

fn show_panel(
    owner: Handle,
    title: &str,
    contents: &str,
    mode: Mode,
    caption: Option<&str>,
) -> io::Result<Option<String>> {
    let confirming = matches!(mode, Mode::Confirm { .. });
    let style = WS_POPUP
        | WS_CLIPCHILDREN
        | if confirming {
            0x00c8_0000
        } else {
            WS_OVERLAPPEDWINDOW
        };
    let (width, height) = match mode {
        Mode::Confirm { .. } => (470, 290),
        Mode::Read => (560, 365),
        Mode::Edit => (710, 510),
    };
    let window = open_window(CLASS, title, style, owner, width, height)?;
    let mut panel = match create(window, title, contents, mode, caption) {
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
        SetFocus(if mode == Mode::Edit {
            panel.edit
        } else {
            panel.secondary
        });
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
        DeleteObject(panel.heading_font.get());
        DeleteObject(panel.heading_brush);
    }
    result.map(|()| contents)
}

fn create(
    window: Handle,
    title: &str,
    contents: &str,
    mode: Mode,
    caption: Option<&str>,
) -> io::Result<Panel> {
    let title = title.strip_prefix("Cart — ").unwrap_or(title);
    let heading = control(window, 0, "STATIC", &format!("   {title}"), 0x4201, 0)?;
    let style = WS_TABSTOP
        | WS_VSCROLL
        | ES_MULTILINE
        | ES_AUTOVSCROLL
        | if mode == Mode::Edit { 0 } else { ES_READONLY };
    let edit = control(
        window,
        3,
        "EDIT",
        "",
        style,
        if mode == Mode::Edit {
            WS_EX_CLIENTEDGE
        } else {
            0
        },
    )?;
    unsafe { SendMessageW(edit, 0x00c5, 0x7fff_fffe, 0) }; // EM_SETLIMITTEXT
    set_text(edit, contents);
    let primary_caption = if let Some(caption) = caption {
        caption
    } else if mode == Mode::Edit {
        choose("Save", "保存")
    } else {
        choose("Copy all", "全部复制")
    };
    let secondary_caption = if mode == Mode::Read {
        choose("Close", "关闭")
    } else {
        choose("Cancel", "取消")
    };
    let primary = super::window::button(window, PRIMARY, primary_caption)?;
    let secondary = super::window::button(window, SECONDARY, secondary_caption)?;
    Ok(Panel {
        window,
        heading,
        edit,
        primary,
        secondary,
        dpi: Cell::new(96),
        font: Cell::new(null_mut()),
        heading_font: Cell::new(null_mut()),
        heading_brush: unsafe {
            CreateSolidBrush(if matches!(mode, Mode::Confirm { destructive: true }) {
                color(248, 229, 229)
            } else {
                color(246, 234, 219)
            })
        },
        open: Cell::new(true),
        accepted: Cell::new(false),
        mode,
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
                let primary = item.control_id == PRIMARY as u32 && panel.mode != Mode::Read;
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
            WM_CTLCOLORSTATIC if lparam as Handle == panel.heading && !high_contrast() => {
                unsafe {
                    SetTextColor(wparam as Handle, color(74, 49, 39));
                    SetBkMode(wparam as Handle, 1);
                }
                return panel.heading_brush as isize;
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
                PRIMARY if panel.mode != Mode::Read => {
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
