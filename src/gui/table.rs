use super::native::*;
use std::cell::{Cell, RefCell};
use std::io;
use std::ptr::null_mut;

const LVM: u32 = 0x1000;
pub const DOUBLE_CLICK: i32 = -3;
pub const ITEM_CHANGED: i32 = -101;
pub const END_SCROLL: i32 = -181;

#[repr(C)]
struct CommonControls {
    size: u32,
    classes: u32,
}

#[repr(C)]
#[derive(Default)]
struct Column {
    mask: u32,
    format: i32,
    width: i32,
    text: *mut u16,
    text_max: i32,
    subitem: i32,
    image: i32,
    order: i32,
    min_width: i32,
    default_width: i32,
    ideal_width: i32,
}

#[repr(C)]
#[derive(Default)]
struct Item {
    mask: u32,
    index: i32,
    subitem: i32,
    state: u32,
    state_mask: u32,
    text: *mut u16,
    text_max: i32,
    image: i32,
    data: isize,
    indent: i32,
    group_id: i32,
    columns: u32,
    column_indexes: *mut u32,
    column_formats: *mut i32,
    group: i32,
}

#[repr(C)]
pub struct ItemNotice {
    pub header: Notification,
    pub item: i32,
    pub subitem: i32,
    pub new_state: u32,
    pub old_state: u32,
}

#[repr(C)]
struct HitTest {
    point: Point,
    flags: u32,
    item: i32,
    subitem: i32,
    group: i32,
}

#[link(name = "comctl32")]
unsafe extern "system" {
    fn InitCommonControlsEx(controls: *const CommonControls) -> i32;
    fn ImageList_Create(width: i32, height: i32, flags: u32, initial: i32, grow: i32) -> Handle;
    fn ImageList_Destroy(list: Handle) -> i32;
}

pub fn initialize() -> io::Result<()> {
    let controls = CommonControls {
        size: size_of::<CommonControls>() as u32,
        classes: 1,
    };
    if unsafe { InitCommonControlsEx(&controls) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub enum Tone {
    Neutral,
    Good,
    Warning,
}

type Row = ([String; 4], Tone);

pub struct Table {
    pub window: Handle,
    pub action: Handle,
    headings: [Handle; 4],
    row_height: Cell<Handle>,
    rows: RefCell<Vec<Row>>,
    column_widths: Cell<[i32; 4]>,
    action_width: Cell<i32>,
    hovered: Cell<Option<usize>>,
    project_list: bool,
    pub updating: Cell<bool>,
}

impl Table {
    pub fn new(
        parent: Handle,
        id: u16,
        headings: [&str; 4],
        action_id: u16,
        caption: &str,
    ) -> io::Result<Self> {
        // Report, show selection, single selection, and non-clickable headers.
        // Paint the row surface, while retaining the native items for selection and accessibility.
        let window = control(parent, id, "SysListView32", "", WS_TABSTOP | 0x0400_c44d, 0)?;
        // The table is the keyboard stop. Enter activates its selected row.
        let action = control(parent, action_id, "BUTTON", caption, BS_OWNERDRAW, 0)?;
        unsafe { ShowWindow(action, 0) };
        let [first, second, third, fourth] = headings;
        let headings_controls = [
            super::window::label(parent, first)?,
            super::window::label(parent, second)?,
            super::window::label(parent, third)?,
            super::window::label(parent, fourth)?,
        ];
        let table = Self {
            window,
            action,
            headings: headings_controls,
            row_height: Cell::new(null_mut()),
            rows: RefCell::new(Vec::new()),
            column_widths: Cell::new([0; 4]),
            action_width: Cell::new(0),
            hovered: Cell::new(None),
            project_list: false,
            updating: Cell::new(false),
        };
        table.send(54, 0, 0x0001_0020); // Full row selection and double buffering.
        for (index, heading) in headings.into_iter().chain([""]).enumerate() {
            let mut heading = wide(heading);
            let column = Column {
                mask: 6,
                width: 100,
                text: heading.as_mut_ptr(),
                ..Column::default()
            };
            table.send(97, index, &column as *const Column as isize);
        }
        Ok(table)
    }

    pub fn project_list(mut self) -> Self {
        self.project_list = true;
        for heading in self.headings {
            unsafe { ShowWindow(heading, 0) };
        }
        self
    }

    fn send(&self, offset: u32, wparam: usize, lparam: isize) -> isize {
        unsafe { SendMessageW(self.window, LVM + offset, wparam, lparam) }
    }

    pub fn controls(&self) -> impl Iterator<Item = Handle> {
        [self.window]
            .into_iter()
            .chain(self.headings.into_iter().filter(|_| !self.project_list))
    }

    pub fn set_fonts(&self, dpi: u32, font: Handle, heading: Handle) {
        set_font(self.window, font);
        set_font(self.action, font);
        for label in self.headings {
            set_font(label, heading);
        }
        let row_height = if self.project_list { 54 } else { 33 };
        let spacing = unsafe { ImageList_Create(1, scale(dpi, row_height), 0x20, 0, 1) };
        if !spacing.is_null() {
            self.send(3, 1, spacing as isize); // LVSIL_SMALL supplies the row height.
            let previous = self.row_height.replace(spacing);
            if !previous.is_null() {
                unsafe { ImageList_Destroy(previous) };
            }
        }
    }

    pub fn layout(&self, dpi: u32, area: (i32, i32, i32, i32), weights: [i32; 4]) {
        let (x, y, width, height) = area;
        if self.project_list {
            place(self.window, dpi, x, y, width, height);
            self.send(30, 0, scale(dpi, width.saturating_sub(18)) as isize);
            for index in 1..5 {
                self.send(30, index, 0);
            }
            return;
        }
        place(self.window, dpi, x, y + 29, width, height - 29);
        let actions = action_width(self.action, dpi, 74);
        self.action_width.set(scale(dpi, actions));
        let columns = (width - actions - 23).max(4);
        let mut left = x;
        let mut widths = [0; 4];
        for (index, weight) in weights.into_iter().enumerate() {
            let column = columns * weight / 100;
            widths[index] = scale(dpi, column);
            self.send(30, index, widths[index] as isize);
            place(self.headings[index], dpi, left + 6, y, column - 8, 25);
            left += column;
        }
        self.column_widths.set(widths);
        // One empty native column extends the selected row behind the action.
        self.send(30, 4, scale(dpi, actions + 3) as isize);
        self.sync_action();
    }

    pub fn replace(&self, rows: Vec<Row>, selection: Option<usize>) {
        let top = self.send(39, 0, 0);
        let keep_selection_visible = self
            .selected()
            .and_then(|index| self.visible_row(index))
            .is_some();
        self.hover(None);
        self.updating.set(true);
        let visible = unsafe { GetWindowLongPtrW(self.window, -16) } & WS_VISIBLE as isize != 0;
        if visible {
            unsafe { SendMessageW(self.window, 0x000b, 0, 0) }; // WM_SETREDRAW
        }
        self.send(9, 0, 0);
        for (index, (columns, _)) in rows.iter().enumerate() {
            for (subitem, text) in columns.into_iter().enumerate() {
                let mut text = wide(text);
                let item = Item {
                    mask: 1,
                    index: index as i32,
                    subitem: subitem as i32,
                    text: text.as_mut_ptr(),
                    ..Item::default()
                };
                self.send(
                    if subitem == 0 { 77 } else { 76 },
                    0,
                    &item as *const Item as isize,
                );
            }
        }
        self.rows.replace(rows);
        if let Some(index) = selection {
            let item = Item {
                state: 3,
                state_mask: 3,
                ..Item::default()
            };
            self.send(43, index, &item as *const Item as isize);
        }
        if top > 0
            && let Some(row) = self.row_bounds(0)
        {
            let pixels = top.saturating_mul((row.bottom - row.top) as isize);
            self.send(20, 0, pixels);
        }
        if let Some(index) = selection.filter(|_| keep_selection_visible) {
            self.send(19, index, 0);
        }
        if visible {
            unsafe { SendMessageW(self.window, 0x000b, 1, 0) };
        }
        self.updating.set(false);
        unsafe { InvalidateRect(self.window, std::ptr::null(), 1) };
        self.sync_action();
    }

    pub fn selected(&self) -> Option<usize> {
        usize::try_from(self.send(12, usize::MAX, 2)).ok()
    }

    pub fn top(&self) -> isize {
        self.send(39, 0, 0)
    }

    pub fn hit(&self, coordinates: isize) -> Option<usize> {
        let mut hit = HitTest {
            point: Point {
                x: coordinates as i16 as i32,
                y: (coordinates >> 16) as i16 as i32,
            },
            flags: 0,
            item: -1,
            subitem: 0,
            group: 0,
        };
        usize::try_from(self.send(57, 0, &mut hit as *mut HitTest as isize)).ok()
    }

    pub fn hover(&self, row: Option<usize>) {
        let previous = self.hovered.replace(row);
        if previous != row {
            for index in [previous, row].into_iter().flatten() {
                if let Some(bounds) = self.row_bounds(index) {
                    unsafe { InvalidateRect(self.window, &bounds, 0) };
                }
            }
        }
    }

    pub fn row_hovered(&self, index: usize) -> bool {
        self.hovered.get() == Some(index)
    }

    fn row_bounds(&self, index: usize) -> Option<Rect> {
        let mut bounds = Rect::default(); // LVIR_BOUNDS
        (self.send(14, index, &mut bounds as *mut Rect as isize) != 0).then_some(bounds)
    }

    fn visible_row(&self, index: usize) -> Option<Rect> {
        let row = self.row_bounds(index)?;
        let mut sheet = Rect::default();
        unsafe { GetClientRect(self.window, &mut sheet) };
        (row.top >= 0 && row.bottom <= sheet.bottom).then_some(row)
    }

    pub fn sync_action(&self) {
        if !self.project_list
            && unsafe { GetWindowLongPtrW(self.window, -16) } & WS_VISIBLE as isize != 0
            && let Some(row) = self.selected().and_then(|index| self.visible_row(index))
            && self.action_width.get() > 0
        {
            let mut origin = Point {
                x: row.left,
                y: row.top,
            };
            unsafe {
                MapWindowPoints(self.window, GetParent(self.window), &mut origin, 1);
                SetWindowPos(
                    self.action,
                    null_mut(),
                    origin.x + self.column_widths.get().into_iter().sum::<i32>(),
                    origin.y + 2,
                    self.action_width.get(),
                    row.bottom - row.top - 5,
                    0x0050, // SWP_NOACTIVATE | SWP_SHOWWINDOW
                );
            }
        } else {
            unsafe { ShowWindow(self.action, 0) };
        }
    }

    pub fn draw(
        &self,
        item: &DrawItem,
        font: Handle,
        contrast: bool,
        dpi: u32,
        input: &Interaction,
    ) {
        let rows = self.rows.borrow();
        let Some((columns, tone)) = rows.get(item.item_id as usize) else {
            return;
        };
        let selected = item.state & 1 != 0 || self.send(44, item.item_id as usize, 2) != 0;
        let (background, text) = if contrast {
            unsafe {
                (
                    GetSysColor(if selected {
                        13
                    } else if self.hovered.get() == Some(item.item_id as usize) {
                        15
                    } else {
                        5
                    }),
                    GetSysColor(if selected {
                        14
                    } else if self.hovered.get() == Some(item.item_id as usize) {
                        18
                    } else {
                        8
                    }),
                )
            }
        } else if selected {
            (color(230, 237, 255), color(25, 49, 110))
        } else if self.hovered.get() == Some(item.item_id as usize) {
            (color(237, 243, 253), color(32, 46, 64))
        } else if item.item_id % 2 == 0 {
            (color(247, 249, 252), color(32, 46, 64))
        } else {
            (color(255, 255, 255), color(32, 46, 64))
        };
        let status = match (contrast, tone) {
            (false, Tone::Good) => color(19, 105, 71),
            (false, Tone::Warning) => color(145, 62, 14),
            _ => text,
        };
        let padding = scale(dpi, 6);
        unsafe {
            let fill = CreateSolidBrush(background);
            let mut row_area = item.area;
            row_area.bottom -= 1;
            FillRect(item.dc, &row_area, fill);
            DeleteObject(fill);
            let old_font = SelectObject(item.dc, font);
            SetBkMode(item.dc, 1);
            let mut left = item.area.left;
            for (index, (value, width)) in columns.iter().zip(self.column_widths.get()).enumerate()
            {
                let mut area = Rect {
                    left: left + padding,
                    right: (left + width - padding).min(item.area.right),
                    ..item.area
                };
                SetTextColor(item.dc, if index == 3 { status } else { text });
                DrawTextW(item.dc, wide(value).as_ptr(), -1, &mut area, 0x8824);
                left += width;
            }
            SelectObject(item.dc, old_font);
            if item.state & 0x10 != 0 && GetFocus() == self.window && input.keyboard() {
                focus_outline(item.dc, row_area, dpi, contrast.then_some(text));
            }
        }
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        let list = self.row_height.get();
        if !list.is_null() {
            unsafe { ImageList_Destroy(list) };
        }
    }
}
