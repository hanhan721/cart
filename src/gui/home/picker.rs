use super::super::native::*;
use super::super::window::{button, enabled, label, tool_label};
use super::{draw_text, draw_tool_art, mix, paint_rect, tool_colors};
use crate::messages::choose;
use std::cell::Cell;
use std::io;
use std::ptr::{null, null_mut};

const CLASS: &str = "CartInstallPicker";
const CLOSE: u16 = 10;
const PREVIOUS: u16 = 11;
const NEXT: u16 = 12;
const PAGE_SIZE: usize = 4;
const WIDTH: i32 = 460;
const HEIGHT: i32 = 274;

struct Picker {
    window: Handle,
    title: Handle,
    cards: [Handle; PAGE_SIZE],
    close: Handle,
    previous: Handle,
    next: Handle,
    tools: Vec<(String, usize)>,
    page: Cell<usize>,
    dpi: Cell<u32>,
    heading: Cell<Handle>,
    font: Cell<Handle>,
    header_brush: Handle,
    done: Cell<bool>,
    selected: Cell<Option<usize>>,
    input: Interaction,
}

impl Picker {
    fn create(window: Handle, tools: Vec<(String, usize)>) -> io::Result<Self> {
        Ok(Self {
            window,
            title: label(
                window,
                choose("Choose a tool to install", "选择要安装的工具"),
            )?,
            cards: [
                button(window, 1, "")?,
                button(window, 2, "")?,
                button(window, 3, "")?,
                button(window, 4, "")?,
            ],
            close: button(window, CLOSE, choose("Close", "关闭"))?,
            previous: button(window, PREVIOUS, choose("Previous", "上一页"))?,
            next: button(window, NEXT, choose("Next", "下一页"))?,
            tools,
            page: Cell::new(0),
            dpi: Cell::new(96),
            heading: Cell::new(null_mut()),
            font: Cell::new(null_mut()),
            header_brush: unsafe { CreateSolidBrush(color(245, 240, 229)) },
            done: Cell::new(false),
            selected: Cell::new(None),
            input: Interaction::default(),
        })
    }

    fn set_dpi(&self, dpi: u32) {
        self.dpi.set(dpi);
        let heading = font(dpi, 23, 650);
        let caption = font(dpi, 14, 550);
        for control in [self.close, self.previous, self.next]
            .into_iter()
            .chain(self.cards)
        {
            set_font(control, caption);
        }
        set_font(self.title, heading);
        unsafe {
            DeleteObject(self.heading.replace(heading));
            DeleteObject(self.font.replace(caption));
        }
    }

    fn layout(&self) {
        let dpi = self.dpi.get();
        let (width, height) = client(self.window, dpi);
        let right_width = action_width(self.close, dpi, 56);
        place(self.title, dpi, 20, 24, width - right_width - 48, 34);
        place(
            self.close,
            dpi,
            width - right_width - 18,
            22,
            right_width,
            33,
        );
        let size = (width - 48) / 2;
        for (index, card) in self.cards.into_iter().enumerate() {
            place(
                card,
                dpi,
                18 + (size + 12) * (index as i32 % 2),
                85 + 71 * (index as i32 / 2),
                size,
                61,
            );
        }
        place(self.previous, dpi, 18, height - 43, 94, 31);
        place(self.next, dpi, width - 112, height - 43, 94, 31);
    }

    fn render(&self) {
        for (index, control) in self.cards.into_iter().enumerate() {
            let tool = self.tools.get(self.page.get() * PAGE_SIZE + index);
            if let Some((tool, count)) = tool {
                set_text(
                    control,
                    format!("{} · {}", tool_label(tool), installed(*count)),
                );
            }
            unsafe { ShowWindow(control, if tool.is_some() { 5 } else { 0 }) };
        }
        let paged = self.tools.len() > PAGE_SIZE;
        for handle in [self.previous, self.next] {
            unsafe { ShowWindow(handle, if paged { 5 } else { 0 }) };
        }
        enabled(self.previous, self.page.get() > 0);
        enabled(
            self.next,
            (self.page.get() + 1) * PAGE_SIZE < self.tools.len(),
        );
    }

    fn draw(&self, item: &DrawItem) {
        let dpi = self.dpi.get();
        let contrast = high_contrast();
        let Some(index) = (item.control_id as usize)
            .checked_sub(1)
            .filter(|index| *index < PAGE_SIZE)
        else {
            draw_button(
                item,
                self.font.get(),
                ButtonStyle::Secondary,
                contrast,
                dpi,
                &self.input,
            );
            return;
        };
        let Some((tool, count)) = self.tools.get(self.page.get() * PAGE_SIZE + index) else {
            return;
        };
        let sc = |n| scale(dpi, n);
        let (wash, ink) = tool_colors(tool);
        let hover = self.input.hovered(item.window) || item.state & 1 != 0;
        let (base, fill, ink) = if contrast {
            unsafe {
                (
                    GetSysColor(5),
                    GetSysColor(if hover { 13 } else { 5 }),
                    GetSysColor(if hover { 14 } else { 8 }),
                )
            }
        } else {
            (
                color(255, 255, 255),
                if hover { mix(wash, ink, 90) } else { wash },
                ink,
            )
        };
        paint_rect(item.dc, item.area, base);
        rounded_fill(item.dc, item.area, ink, sc(13));
        rounded_fill(item.dc, item.area.inset(sc(1)), fill, sc(13));
        let a = item.area;
        let size = sc(43);
        let icon_rect = Rect {
            left: a.left + sc(10),
            right: a.left + sc(10) + size,
            top: a.top + sc(9),
            bottom: a.top + sc(9) + size,
        };
        let has_art = !contrast && draw_tool_art(item.dc, icon_rect, tool);
        let text = Rect {
            left: if has_art {
                icon_rect.right + sc(5)
            } else {
                a.left + sc(14)
            },
            right: a.right - sc(27),
            top: a.top + sc(8),
            bottom: a.top + sc(32),
        };
        draw_text(item.dc, text, self.font.get(), ink, tool_label(tool), false);
        draw_text(
            item.dc,
            Rect {
                top: a.top + sc(30),
                bottom: a.bottom - sc(7),
                ..text
            },
            self.font.get(),
            ink,
            &installed(*count),
            false,
        );
        draw_text(
            item.dc,
            Rect {
                left: a.right - sc(25),
                ..a
            },
            self.font.get(),
            ink,
            "›",
            true,
        );
        if item.state & 0x10 != 0 && self.input.keyboard() {
            focus_outline(item.dc, a, dpi, Some(ink));
        }
    }
}

impl Drop for Picker {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.heading.get());
            DeleteObject(self.font.get());
            DeleteObject(self.header_brush);
        }
    }
}

fn installed(count: usize) -> String {
    if count == 0 {
        choose("Not installed", "尚未安装").to_owned()
    } else if crate::chinese() {
        format!("已安装 {count} 个版本")
    } else if count == 1 {
        "1 version installed".to_owned()
    } else {
        format!("{count} versions installed")
    }
}

pub(in crate::gui) fn register_picker() -> io::Result<()> {
    register(CLASS, 6usize as Handle, dispatch)
}

pub(super) fn choose_tool(
    owner: Handle,
    tools: Vec<(String, usize)>,
) -> io::Result<Option<String>> {
    if tools.is_empty() {
        return Ok(None);
    }
    let window = open_window(
        CLASS,
        choose("Choose a tool to install", "选择要安装的工具"),
        WS_POPUP | WS_CLIPCHILDREN,
        owner,
        WIDTH,
        HEIGHT,
    )?;
    let mut picker = match Picker::create(window, tools) {
        Ok(picker) => Box::new(picker),
        Err(error) => {
            unsafe { DestroyWindow(window) };
            return Err(error);
        }
    };
    let focus = unsafe { GetFocus() };
    unsafe {
        SetWindowLongPtrW(
            window,
            GWLP_USERDATA,
            (&mut *picker as *mut Picker) as isize,
        );
        let dpi = GetDpiForWindow(owner).max(96);
        let mut bounds = Rect::default();
        GetWindowRect(owner, &mut bounds);
        let width = scale(dpi, WIDTH);
        let height = scale(dpi, HEIGHT);
        SetWindowPos(
            window,
            null_mut(),
            (bounds.left + bounds.right - width) / 2,
            (bounds.top + bounds.bottom - height) / 2,
            width,
            height,
            0x14,
        );
        picker.set_dpi(GetDpiForWindow(window).max(96));
        picker.layout();
        picker.render();
        round_window(window, width, height, scale(dpi, 22));
        EnableWindow(owner, 0);
        ShowWindow(window, 5);
        SetFocus(picker.cards[0]);
    }

    let mut event = Message::default();
    let mut result = Ok(());
    while !picker.done.get() {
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
            picker.input.input(window, &event);
        }
        if ours && event.message == WM_KEYDOWN && event.wparam == 27 {
            picker.done.set(true);
        } else if ours
            && event.message == WM_KEYDOWN
            && event.wparam == 13
            && event.window != window
        {
            unsafe { SendMessageW(event.window, 0x00f5, 0, 0) };
        } else if !ours || unsafe { IsDialogMessageW(window, &mut event) } == 0 {
            unsafe {
                TranslateMessage(&event);
                DispatchMessageW(&event);
            }
        }
    }
    unsafe {
        EnableWindow(owner, 1);
        SetActiveWindow(owner);
        DestroyWindow(window);
        if !focus.is_null() && IsWindowVisible(focus) != 0 {
            SetFocus(focus);
        }
    }
    result.map(|()| {
        picker
            .selected
            .get()
            .map(|index| picker.tools[index].0.clone())
    })
}

unsafe extern "system" fn dispatch(
    window: Handle,
    msg: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    let picker = unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const Picker).as_ref() };
    if let Some(picker) = picker {
        match msg {
            WM_DRAWITEM => {
                picker.draw(unsafe { &*(lparam as *const DrawItem) });
                return 1;
            }
            WM_CTLCOLORSTATIC if !high_contrast() && !picker.header_brush.is_null() => {
                unsafe {
                    SetBkMode(wparam as Handle, 1);
                    SetTextColor(wparam as Handle, color(62, 53, 37));
                }
                return picker.header_brush as isize;
            }
            WM_ERASEBKGND => {
                let mut area = Rect::default();
                unsafe { GetClientRect(window, &mut area) };
                let dc = wparam as Handle;
                if high_contrast() {
                    unsafe { FillRect(dc, &area, GetSysColorBrush(5)) };
                } else {
                    paint_rect(dc, area, color(255, 255, 255));
                    paint_rect(
                        dc,
                        Rect {
                            bottom: scale(picker.dpi.get(), 70),
                            ..area
                        },
                        color(245, 240, 229),
                    );
                }
                return 1;
            }
            WM_SIZE => picker.layout(),
            WM_COMMAND if wparam >> 16 == 0 => {
                match wparam as u16 {
                    id @ 1..=4 => {
                        let index = picker.page.get() * PAGE_SIZE + usize::from(id - 1);
                        if index < picker.tools.len() {
                            picker.selected.set(Some(index));
                            picker.done.set(true);
                        }
                    }
                    CLOSE => picker.done.set(true),
                    PREVIOUS | NEXT => {
                        let max = picker.tools.len().div_ceil(PAGE_SIZE) - 1;
                        let page = picker.page.get();
                        picker.page.set(if wparam as u16 == PREVIOUS {
                            page.saturating_sub(1)
                        } else {
                            (page + 1).min(max)
                        });
                        picker.render();
                        unsafe { SetFocus(picker.cards[0]) };
                    }
                    _ => {}
                }
                unsafe { InvalidateRect(window, null(), 0) };
                return 0;
            }
            WM_CLOSE => {
                picker.done.set(true);
                return 0;
            }
            _ => {}
        }
    }
    unsafe { DefWindowProcW(window, msg, wparam, lparam) }
}
