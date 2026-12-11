use super::core::{Catalog, RulesFile};
use super::native::*;
use super::text_panel;
use super::window::{
    CB_ADDSTRING, CB_GETCURSEL, CB_RESETCONTENT, CB_SETCURSEL, LB_ADDSTRING, LB_GETCURSEL,
    LB_RESETCONTENT, LB_SETCURSEL, add, button, enabled, label, reset, select, selected,
    tool_label,
};
use super::work::Operation;
use crate::downloads::{self, RemoteRelease};
use crate::messages::choose;
use crate::{Result, display_error};
use std::cell::{Cell, RefCell};
use std::io;
use std::ptr::null;

const TOOL: u16 = 201;
const LOCAL: u16 = 202;
const REMOTE: u16 = 203;
pub const LOOKUP: u16 = 204;
pub const INSTALL: u16 = 205;
const IMPORT: u16 = 206;
const SET_GLOBAL: u16 = 207;
const CLEAR_GLOBAL: u16 = 208;
const DOCTOR: u16 = 209;
const DETAILS: u16 = 210;
pub const INSTALLED: u16 = 211;
pub const OFFICIAL: u16 = 212;
const ADVANCED: u16 = 213;
const FILTER: u16 = 214;
pub const BACK: u16 = 215;
pub const AUTO_QUERY: u16 = 216;
const BANNER: u16 = 217;
const EXACT: u16 = 218;
const IMPORT_VERSION: u16 = 219;
const ROW_GLOBAL: u16 = 220;

type Subclass = unsafe extern "system" fn(Handle, u32, usize, isize, usize, usize) -> isize;

#[link(name = "comctl32")]
unsafe extern "system" {
    fn SetWindowSubclass(window: Handle, procedure: Subclass, id: usize, data: usize) -> i32;
    fn RemoveWindowSubclass(window: Handle, procedure: Subclass, id: usize) -> i32;
    fn DefSubclassProc(window: Handle, message: u32, word: usize, data: isize) -> isize;
}

unsafe extern "system" fn list_proc(
    window: Handle,
    message: u32,
    word: usize,
    data: isize,
    subclass: usize,
    kind: usize,
) -> isize {
    let action = unsafe {
        match message {
            0x0082 => {
                // WM_NCDESTROY
                RemoveWindowSubclass(window, list_proc, subclass);
                None
            }
            WM_KEYDOWN if word == 13 => {
                if data & 0x4000_0000 == 0 {
                    let id = match kind as u16 {
                        LOCAL => DETAILS,
                        FILTER => LOOKUP,
                        _ => INSTALL,
                    };
                    PostMessageW(GetParent(window), WM_COMMAND, usize::from(id), 0);
                }
                return 0;
            }
            0x0087 if word == 13 && data != 0 => {
                // WM_GETDLGCODE: accept Enter.
                return DefSubclassProc(window, message, word, data) | 4;
            }
            0x0202 if kind != usize::from(FILTER) => {
                // WM_LBUTTONUP
                let x = data as i16 as i32;
                let y = (data >> 16) as i16 as i32;
                let mut bounds = Rect::default();
                let dpi = GetDpiForWindow(window).max(96);
                let row = SendMessageW(window, LB_GETCURSEL, 0, 0);
                if row < 0
                    || SendMessageW(
                        window,
                        0x0198,
                        row as usize,
                        (&mut bounds as *mut Rect) as isize,
                    ) < 0
                    || y < bounds.top
                    || y >= bounds.bottom
                    || x < bounds.left
                    || x >= bounds.right
                {
                    None
                } else if kind == usize::from(LOCAL) {
                    let width = scale(dpi, 153);
                    Some(
                        if x >= bounds.right - width && x < bounds.right - scale(dpi, 41) {
                            ROW_GLOBAL
                        } else {
                            DETAILS
                        },
                    )
                } else {
                    (x >= bounds.right - scale(dpi, 128)).then_some(INSTALL)
                }
            }
            _ => None,
        }
    };
    let result = unsafe { DefSubclassProc(window, message, word, data) };
    if let Some(id) = action {
        unsafe { PostMessageW(GetParent(window), WM_COMMAND, usize::from(id), 0) };
    }
    result
}

pub enum Request {
    None,
    Work(Operation),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum QueryState {
    Idle,
    Loading,
    Complete,
    Failed,
}

pub struct Versions {
    owner: Handle,
    back: Handle,
    banner: Handle,
    tool: Handle,
    installed_tab: Handle,
    official_tab: Handle,
    local: Handle,
    local_empty: Handle,
    rule: Handle,
    remote: Handle,
    remote_hint: Handle,
    version_filter: Handle,
    exact: Handle,
    lookup: Handle,
    install: Handle,
    advanced: Handle,
    import: Handle,
    import_version: Handle,
    reinstall: Handle,
    sha_label: Handle,
    sha256: Handle,
    set_global: Handle,
    clear_global: Handle,
    doctor: Handle,
    details: Handle,
    catalog: RefCell<Option<Catalog>>,
    tool_names: RefCell<Vec<String>>,
    local_items: RefCell<Vec<String>>,
    official: RefCell<Vec<RemoteRelease>>,
    remote_items: RefCell<Vec<usize>>,
    query_scope: RefCell<Option<(String, bool)>>,
    global_caption: RefCell<String>,
    local_status: RefCell<Vec<(bool, bool)>>,
    banner_fonts: RefCell<BannerFonts>,
    log_text: RefCell<String>,
    busy: Cell<bool>,
    visible: Cell<bool>,
    official_tab_active: Cell<bool>,
    expanded: Cell<bool>,
    query: Cell<QueryState>,
}

#[derive(Default)]
struct BannerFonts {
    dpi: u32,
    fonts: Vec<(i32, i32, Handle)>,
}

impl Drop for BannerFonts {
    fn drop(&mut self) {
        for (_, _, handle) in self.fonts.drain(..) {
            unsafe { DeleteObject(handle) };
        }
    }
}

impl Versions {
    pub fn new(owner: Handle, parent: Handle) -> io::Result<Self> {
        let action = |id, caption| button(parent, id, caption);
        let caption = |text| label(parent, text);
        let check = |id, text| control(parent, id, "BUTTON", text, WS_TABSTOP | 3, 0);
        let edit = |id| super::field::edit(parent, id);
        let list = |id| {
            control(
                parent,
                id,
                "LISTBOX",
                "",
                WS_TABSTOP | WS_VSCROLL | 0x0151, // LBS_NOTIFY | OWNERDRAWFIXED | HASSTRINGS | NOINTEGRALHEIGHT
                0,
            )
        };
        let version_filter = edit(FILTER)?;
        unsafe {
            SendMessageW(
                version_filter,
                0x1501,
                0,
                wide(choose("Version or series", "版本或系列")).as_ptr() as isize,
            )
        };
        let local = list(LOCAL)?;
        let remote = list(REMOTE)?;
        for (window, id) in [(local, LOCAL), (remote, REMOTE), (version_filter, FILTER)] {
            unsafe { SetWindowSubclass(window, list_proc, 1, usize::from(id)) };
        }
        Ok(Self {
            owner,
            back: action(BACK, choose("‹  Local tools", "‹  本机工具"))?,
            banner: control(parent, BANNER, "STATIC", "", 13, 0)?, // SS_OWNERDRAW
            tool: super::field::combo(parent, TOOL)?,
            installed_tab: action(INSTALLED, choose("Installed", "已安装"))?,
            official_tab: action(OFFICIAL, choose("Official", "官方版本"))?,
            local,
            local_empty: caption("")?,
            rule: control(parent, 0, "STATIC", "", 0x10, 0)?, // SS_ETCHEDHORZ
            remote,
            remote_hint: caption("")?,
            version_filter,
            exact: check(EXACT, choose("Exact", "精确"))?,
            lookup: action(LOOKUP, choose("Find releases", "查询发行版"))?,
            install: action(INSTALL, choose("Install version", "安装版本"))?,
            advanced: action(ADVANCED, choose("+  Import ZIP", "+  导入 ZIP"))?,
            import: action(IMPORT, choose("Import ZIP…", "导入 ZIP…"))?,
            import_version: edit(IMPORT_VERSION)?,
            reinstall: check(0, choose("Reinstall", "重新安装"))?,
            sha_label: caption(choose("SHA-256 (optional)", "SHA-256（可选）"))?,
            sha256: edit(0)?,
            set_global: action(SET_GLOBAL, choose("Set as global", "设为全局"))?,
            clear_global: action(CLEAR_GLOBAL, choose("Clear global", "撤销全局"))?,
            doctor: action(DOCTOR, choose("Diagnose", "诊断"))?,
            details: action(DETAILS, choose("Details", "安装详情"))?,
            catalog: RefCell::new(None),
            tool_names: RefCell::new(Vec::new()),
            local_items: RefCell::new(Vec::new()),
            official: RefCell::new(Vec::new()),
            remote_items: RefCell::new(Vec::new()),
            query_scope: RefCell::new(None),
            global_caption: RefCell::new(String::new()),
            local_status: RefCell::new(Vec::new()),
            banner_fonts: RefCell::new(BannerFonts::default()),
            log_text: RefCell::new(String::new()),
            busy: Cell::new(false),
            visible: Cell::new(false),
            official_tab_active: Cell::new(false),
            expanded: Cell::new(false),
            query: Cell::new(QueryState::Idle),
        })
    }

    fn shared(&self) -> [Handle; 7] {
        [
            self.back,
            self.banner,
            self.tool,
            self.installed_tab,
            self.official_tab,
            self.advanced,
            self.rule,
        ]
    }

    fn installed(&self) -> [Handle; 6] {
        [
            self.local,
            self.local_empty,
            self.set_global,
            self.clear_global,
            self.details,
            self.doctor,
        ]
    }

    fn remote_controls(&self) -> [Handle; 6] {
        [
            self.version_filter,
            self.exact,
            self.lookup,
            self.remote_hint,
            self.remote,
            self.install,
        ]
    }

    fn advanced_controls(&self) -> [Handle; 5] {
        [
            self.reinstall,
            self.sha_label,
            self.sha256,
            self.import,
            self.import_version,
        ]
    }

    pub fn controls(&self) -> impl Iterator<Item = Handle> {
        self.shared()
            .into_iter()
            .chain(self.installed())
            .chain(self.remote_controls())
            .chain(self.advanced_controls())
    }

    pub fn official_tab(&self) -> bool {
        self.official_tab_active.get()
    }

    pub fn select_official(&self) {
        self.official_tab_active.set(true);
    }

    pub fn show(&self, visible: bool) {
        self.visible.set(visible);
        let official = self.official_tab();
        let local_empty = self.local_items.borrow().is_empty();
        let remote_empty = self.remote_items.borrow().is_empty();
        let selected = self.selected_tool().is_some();
        for window in self.controls() {
            let shown = visible
                && match window {
                    w if w == self.local_empty => !official && local_empty,
                    w if w == self.local => !official && !local_empty,
                    w if w == self.remote_hint => official && remote_empty,
                    w if w == self.remote => official && !remote_empty,
                    w if w == self.tool => !selected,
                    w if w == self.banner => selected,
                    w if self.installed().contains(&w) => !official,
                    w if self.remote_controls().contains(&w) => official,
                    w if self.advanced_controls().contains(&w) => official && self.expanded.get(),
                    _ => true,
                };
            unsafe { ShowWindow(window, if shown { 5 } else { 0 }) };
        }
        set_text(
            self.advanced,
            if self.expanded.get() {
                choose("Close ZIP import", "收起 ZIP 导入")
            } else {
                choose("+  Import ZIP", "+  导入 ZIP")
            },
        );
        for window in [self.installed_tab, self.official_tab] {
            unsafe { InvalidateRect(window, std::ptr::null(), 1) };
        }
    }

    pub fn layout(&self, width: i32, height: i32, dpi: u32, offset: i32) {
        let put = |window, x, y, w, h| place(window, dpi, x, y - offset, w, h);
        let left = if width < 590 { 14 } else { 22 };
        let right = width - left;
        let content = right - left;
        let back = action_width(self.back, dpi, 126);
        let advanced = action_width(self.advanced, dpi, 125);
        put(self.back, left, 12, back, 31);
        put(self.advanced, right - advanced, 12, advanced, 31);
        put(self.banner, left, 53, content, 92);
        put(self.tool, left, 80, content, 174);
        let installed_tab = action_width(self.installed_tab, dpi, 122);
        put(self.installed_tab, left, 155, installed_tab, 32);
        put(self.official_tab, left + installed_tab + 8, 155, 120, 32);
        put(self.rule, left, 190, content, 2);
        let actions_y = height - 47;
        put(self.local_empty, left + 3, 218, content, 28);
        put(self.local, left, 205, content, actions_y - 214);
        let mut x = right;
        for (button, minimum) in [
            (self.doctor, 86),
            (self.details, 90),
            (self.clear_global, 112),
            (self.set_global, 112),
        ] {
            let width = action_width(button, dpi, minimum);
            x -= width;
            put(button, x, actions_y, width, 33);
            x -= 7;
        }
        let lookup = action_width(self.lookup, dpi, 126);
        put(self.version_filter, left, 205, content - lookup - 94, 33);
        put(self.exact, right - lookup - 77, 208, 70, 26);
        put(self.lookup, right - lookup, 204, lookup, 34);
        put(self.remote_hint, left + 3, 251, content - 3, 50);
        let bottom = if self.expanded.get() {
            actions_y - 78
        } else {
            actions_y
        };
        put(self.remote, left, 250, content, bottom - 260);
        let install = action_width(self.install, dpi, 130);
        put(self.install, right - install, bottom, install, 34);
        let import = action_width(self.import, dpi, 114);
        put(self.reinstall, left, bottom + 44, 94, 24);
        put(self.sha_label, left + 106, bottom + 42, content - 110, 20);
        put(self.import_version, left, bottom + 68, 94, 30);
        put(
            self.sha256,
            left + 106,
            bottom + 68,
            content - import - 119,
            30,
        );
        put(self.import, right - import, bottom + 66, import, 34);
        for list in [self.local, self.remote] {
            let row_height = scale(dpi, 43).max(1);
            unsafe {
                if SendMessageW(list, 0x01a1, 0, 0) != row_height as isize {
                    SendMessageW(list, 0x01a0, 0, row_height as isize);
                }
            }
        }
    }

    pub fn button_style(&self, id: u16) -> Option<ButtonStyle> {
        match id {
            INSTALLED => Some(ButtonStyle::Tab(!self.official_tab())),
            OFFICIAL => Some(ButtonStyle::Tab(self.official_tab())),
            INSTALL => Some(ButtonStyle::Primary),
            ADVANCED => Some(ButtonStyle::Ghost),
            _ => None,
        }
    }

    pub fn draw(
        &self,
        item: &DrawItem,
        font: Handle,
        contrast: bool,
        dpi: u32,
        input: &Interaction,
    ) -> bool {
        match item.control_id as u16 {
            BANNER => self.draw_banner(item, dpi, contrast),
            LOCAL | REMOTE => self.draw_list(item, font, dpi, contrast, input),
            _ => return false,
        }
        true
    }

    fn draw_banner(&self, item: &DrawItem, dpi: u32, contrast: bool) {
        use super::home::{draw_tool_art, tool_colors};
        let Some(tool) = self.selected_tool() else {
            return;
        };
        let (fill, ink) = if contrast {
            unsafe { (GetSysColor(5), GetSysColor(8)) }
        } else {
            tool_colors(&tool)
        };
        unsafe {
            let base = if contrast {
                GetSysColorBrush(5)
            } else {
                CreateSolidBrush(color(252, 250, 246))
            };
            FillRect(item.dc, &item.area, base);
            if !contrast {
                DeleteObject(base);
            }
        }
        rounded_fill(item.dc, item.area.inset(1), fill, scale(dpi, 18));
        let art = scale(dpi, 75);
        let top = (item.area.bottom + item.area.top - art) / 2;
        let art_bounds = Rect {
            left: scale(dpi, 13),
            right: scale(dpi, 13) + art,
            top,
            bottom: top + art,
        };
        let icon_visible = !contrast && draw_tool_art(item.dc, art_bounds, &tool);
        let left = scale(dpi, if icon_visible { 98 } else { 19 });
        let right = item.area.right - scale(dpi, 173);
        let title_font = self.heading_font(dpi, 31, 680);
        let value_font = self.heading_font(dpi, 23, 630);
        let regular = self.heading_font(dpi, 13, 450);
        unsafe {
            let old_font = SelectObject(item.dc, title_font);
            SetBkMode(item.dc, 1);
            SetTextColor(item.dc, ink);
            draw_line(
                item.dc,
                tool_label(&tool),
                Rect {
                    left,
                    top: scale(dpi, 16),
                    right,
                    bottom: scale(dpi, 53),
                },
                false,
            );
            SelectObject(item.dc, regular);
            let source = match tool.as_str() {
                "java" => "Eclipse Temurin JDK",
                "node" | "nodejs" => "Node.js",
                "go" => "go.dev",
                "python" => "Python.org",
                _ => choose("Local installation", "本地安装"),
            };
            draw_line(
                item.dc,
                source,
                Rect {
                    left,
                    top: scale(dpi, 55),
                    right,
                    bottom: scale(dpi, 78),
                },
                false,
            );
            let summary_left = right + scale(dpi, 10);
            let summary_right = item.area.right - scale(dpi, 18);
            draw_line(
                item.dc,
                choose("User global version", "账户全局版本"),
                Rect {
                    left: summary_left,
                    top: scale(dpi, 19),
                    right: summary_right,
                    bottom: scale(dpi, 40),
                },
                true,
            );
            SelectObject(item.dc, value_font);
            draw_line(
                item.dc,
                &self.global_caption.borrow(),
                Rect {
                    left: summary_left,
                    top: scale(dpi, 41),
                    right: summary_right,
                    bottom: scale(dpi, 72),
                },
                true,
            );
            SelectObject(item.dc, old_font);
        }
    }

    fn heading_font(&self, dpi: u32, size: i32, weight: i32) -> Handle {
        let mut fonts = self.banner_fonts.borrow_mut();
        if fonts.dpi != dpi {
            *fonts = BannerFonts {
                dpi,
                fonts: Vec::new(),
            };
        }
        if let Some(&(_, _, handle)) = fonts
            .fonts
            .iter()
            .find(|(height, bold, _)| *height == size && *bold == weight)
        {
            return handle;
        }
        let handle = font(dpi, size, weight);
        fonts.fonts.push((size, weight, handle));
        handle
    }

    fn draw_list(
        &self,
        item: &DrawItem,
        regular: Handle,
        dpi: u32,
        contrast: bool,
        input: &Interaction,
    ) {
        let list = item.control_id as u16;
        let index = item.item_id as usize;
        let local = self.local_items.borrow();
        let official = self.official.borrow();
        let visible = self.remote_items.borrow();
        let (version, detail) = if list == LOCAL {
            (local.get(index).map(String::as_str), "")
        } else {
            let release = visible.get(index).and_then(|&index| official.get(index));
            (
                release.map(|entry| entry.version.as_str()),
                release.map_or("", |entry| entry.publisher),
            )
        };
        let Some(version) = version else { return };
        let (current, missing) = if list == LOCAL {
            self.local_status
                .borrow()
                .get(index)
                .copied()
                .unwrap_or_default()
        } else {
            (false, false)
        };
        let selected = item.state & 1 != 0;
        let (background, foreground) = if contrast {
            unsafe {
                (
                    GetSysColor(if selected { 13 } else { 5 }),
                    GetSysColor(if selected { 14 } else { 8 }),
                )
            }
        } else {
            let background = if selected {
                color(246, 235, 226)
            } else if current {
                color(242, 247, 241)
            } else {
                color(255, 255, 255)
            };
            (background, color(46, 43, 37))
        };
        unsafe {
            let fill = CreateSolidBrush(background);
            FillRect(item.dc, &item.area, fill);
            DeleteObject(fill);
            let mut line = item.area;
            line.top = line.bottom - 1;
            if !contrast {
                let divider = CreateSolidBrush(color(233, 230, 223));
                FillRect(item.dc, &line, divider);
                DeleteObject(divider);
            }
            let version_font = self.heading_font(dpi, 18, 620);
            let old_font = SelectObject(item.dc, version_font);
            SetBkMode(item.dc, 1);
            SetTextColor(item.dc, foreground);
            let left = item.area.left + scale(dpi, 14);
            let right = item.area.right;
            draw_line(
                item.dc,
                version,
                Rect {
                    left,
                    right: right - scale(dpi, 160),
                    ..item.area
                },
                false,
            );
            SelectObject(item.dc, regular);
            let mut action_end = right - scale(dpi, 12);
            if list == LOCAL {
                draw_line(
                    item.dc,
                    "›",
                    Rect {
                        left: right - scale(dpi, 33),
                        right: action_end,
                        ..item.area
                    },
                    true,
                );
                action_end -= scale(dpi, 31);
            }
            let (caption, actionable) =
                if list == REMOTE && local.iter().any(|value| value == version) {
                    (choose("Reinstall", "重新安装"), true)
                } else if list == REMOTE {
                    (choose("Install", "安装"), true)
                } else if current && !missing {
                    (choose("Active globally", "全局使用中"), false)
                } else if missing {
                    (choose("Executable missing", "程序缺失"), false)
                } else {
                    (choose("Set as global", "设为全局"), true)
                };
            let chip = Rect {
                top: item.area.top + scale(dpi, 7),
                bottom: item.area.bottom - scale(dpi, 7),
                left: action_end - scale(dpi, 100),
                right: action_end,
            };
            if actionable && !contrast {
                rounded_fill(
                    item.dc,
                    chip,
                    if list == REMOTE {
                        color(247, 230, 220)
                    } else {
                        color(245, 242, 236)
                    },
                    scale(dpi, 21),
                );
            }
            if !contrast {
                let ink = if list == REMOTE {
                    color(135, 55, 31)
                } else if current {
                    color(49, 99, 69)
                } else if missing {
                    color(143, 66, 22)
                } else {
                    foreground
                };
                SetTextColor(item.dc, ink);
            }
            let mut chip = chip;
            DrawTextW(item.dc, wide(caption).as_ptr(), -1, &mut chip, 0x8825);
            if list == REMOTE && item.area.right - item.area.left >= scale(dpi, 470) {
                SetTextColor(item.dc, foreground);
                draw_line(
                    item.dc,
                    detail,
                    Rect {
                        left: left + scale(dpi, 136),
                        right: action_end - scale(dpi, 102),
                        ..item.area
                    },
                    false,
                );
            }
            SelectObject(item.dc, old_font);
            if item.state & 0x10 != 0 && input.keyboard() {
                focus_outline(item.dc, item.area, dpi, contrast.then_some(foreground));
            }
        }
    }

    pub fn update_catalog(&self, catalog: Catalog) {
        let current = self.selected_tool();
        let local = self.selected_version();
        let names = catalog.tool_names();
        reset(self.tool, CB_RESETCONTENT);
        add(self.tool, CB_ADDSTRING, choose("Select a tool", "选择工具"));
        for name in &names {
            add(self.tool, CB_ADDSTRING, tool_label(name));
        }
        let index = current
            .as_ref()
            .and_then(|tool| names.iter().position(|name| name == tool));
        select(self.tool, CB_SETCURSEL, Some(index.map_or(0, |i| i + 1)));
        self.tool_names.replace(names);
        self.catalog.replace(Some(catalog));
        self.update_local(local.as_deref());
        if current != self.selected_tool() {
            self.reset_query();
        }
        self.show(self.visible.get());
    }

    pub fn set_back_to_project(&self, project: bool) {
        set_text(
            self.back,
            if project {
                choose("‹  Project", "‹  项目")
            } else {
                choose("‹  Local tools", "‹  本机工具")
            },
        );
    }

    pub fn focus_entry(&self) {
        unsafe { SetFocus(self.back) };
    }

    pub fn open(&self, tool: Option<&str>, version: Option<&str>) {
        let index = tool.and_then(|tool| {
            self.tool_names
                .borrow()
                .iter()
                .position(|name| name == tool)
        });
        let same = self.selected_tool().as_deref() == tool;
        select(self.tool, CB_SETCURSEL, Some(index.map_or(0, |i| i + 1)));
        if !same || version.is_some() || tool.is_none() {
            self.reset_query();
            self.update_local(None);
        }
        self.official_tab_active.set(
            version.is_some()
                || tool.is_none()
                || (tool.is_some_and(downloads::supports) && self.local_items.borrow().is_empty()),
        );
        if let Some(version) = version {
            set_text(self.version_filter, version);
            mark(self.exact, true);
        }
        self.update_buttons();
    }

    fn reset_query(&self) {
        set_text(self.version_filter, "");
        set_text(self.import_version, "");
        set_text(self.sha256, "");
        mark(self.exact, false);
        mark(self.reinstall, false);
        self.expanded.set(false);
        self.query.set(QueryState::Idle);
        self.query_scope.replace(None);
        self.render_remote(Vec::new());
    }
    pub fn selected_tool(&self) -> Option<String> {
        let index = selected(self.tool, CB_GETCURSEL)?;
        self.tool_names.borrow().get(index.checked_sub(1)?).cloned()
    }

    fn selected_version(&self) -> Option<String> {
        let index = selected(self.local, LB_GETCURSEL)?;
        self.local_items.borrow().get(index).cloned()
    }

    fn update_local(&self, preferred: Option<&str>) {
        let tool = self.selected_tool();
        let catalog = self.catalog.borrow();
        let local = match (catalog.as_ref(), tool.as_deref()) {
            (Some(catalog), Some(tool)) => catalog.local_versions(tool),
            _ => Vec::new(),
        };
        reset(self.local, LB_RESETCONTENT);
        let mut global = None;
        let mut status = Vec::with_capacity(local.len());
        if let (Some(catalog), Some(tool)) = (catalog.as_ref(), tool.as_deref()) {
            global = catalog.global_version(tool);
            for version in &local {
                let install = &catalog.installed[tool][version];
                let current = global.is_some_and(|(global, _)| global == version);
                let missing = !install.exe.is_file();
                let state = if missing {
                    choose(" · Executable missing", " · 缺少可执行程序")
                } else if current {
                    choose(" · Active globally", " · 全局使用中")
                } else {
                    ""
                };
                status.push((current, missing));
                add(self.local, LB_ADDSTRING, &format!("{version}{state}"));
            }
        }
        select(
            self.local,
            LB_SETCURSEL,
            preferred
                .and_then(|v| local.iter().position(|s| s == v))
                .or(Some(0)),
        );
        let global = match global {
            Some((version, true)) => version.to_owned(),
            Some((version, false)) => format!("{version} · {}", choose("Unavailable", "不可用")),
            None if catalog
                .as_ref()
                .is_some_and(|catalog| !catalog.globals_loaded) =>
            {
                choose("Unknown", "未知").to_owned()
            }
            None => choose("Not set", "未设置").to_owned(),
        };
        self.global_caption.replace(global);
        if let Some(tool) = tool.as_deref() {
            set_text(
                self.banner,
                format!(
                    "{} · {} {}",
                    tool_label(tool),
                    choose("User global", "账户全局"),
                    self.global_caption.borrow()
                ),
            );
        }
        unsafe { InvalidateRect(self.banner, null(), 1) };
        set_text(
            self.installed_tab,
            format!("{}  {}", choose("Installed", "已安装"), local.len()),
        );
        set_text(
            self.local_empty,
            if local.is_empty() {
                choose("No installed versions.", "本机尚无已安装版本。")
            } else {
                ""
            },
        );
        self.local_items.replace(local);
        self.local_status.replace(status);
        unsafe { InvalidateRect(self.local, null(), 1) };
        drop(catalog);
        self.update_buttons();
    }

    fn render_remote(&self, remote: Vec<RemoteRelease>) {
        self.official.replace(remote);
        self.filter_remote();
    }

    fn filter_remote(&self) {
        let filter = text(self.version_filter);
        let filter = filter.to_string_lossy();
        let filter = filter.trim();
        let exact = checked(self.exact);
        let previous = self.remote_version();
        let releases = self.official.borrow();
        let visible: Vec<_> = releases
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                filter.is_empty()
                    || item.version == filter
                    || (!exact && item.version.starts_with(filter))
            })
            .map(|(index, _)| index)
            .collect();
        let selection = previous.as_ref().and_then(|value| {
            visible
                .iter()
                .position(|&index| releases[index].version == *value)
        });
        let visible_count = visible.len();
        self.remote_items.replace(visible.clone());
        reset(self.remote, LB_RESETCONTENT);
        for index in visible {
            let item = &releases[index];
            add(
                self.remote,
                LB_ADDSTRING,
                &format!(
                    "{}   ·   {}   ·   {}",
                    item.version, item.publisher, item.release
                ),
            );
        }
        select(
            self.remote,
            LB_SETCURSEL,
            selection.or((visible_count != 0).then_some(0)),
        );
        drop(releases);
        self.update_buttons();
    }

    fn remote_version(&self) -> Option<String> {
        let index = selected(self.remote, LB_GETCURSEL)?;
        let index = *self.remote_items.borrow().get(index)?;
        self.official
            .borrow()
            .get(index)
            .map(|item| item.version.clone())
    }

    pub fn busy(&self, busy: bool) {
        self.busy.set(busy);
        self.update_buttons();
    }

    fn update_buttons(&self) {
        let tool = self.selected_tool();
        let local = self.selected_version();
        let catalog = self.catalog.borrow();
        let have_root = catalog
            .as_ref()
            .is_some_and(|catalog| catalog.root.is_some());
        let has_global = catalog.as_ref().is_some_and(|catalog| {
            tool.as_ref()
                .is_some_and(|tool| catalog.globals.contains_key(tool))
        });
        let usable = catalog
            .as_ref()
            .zip(tool.as_ref())
            .zip(local.as_ref())
            .and_then(|((catalog, tool), version)| catalog.installed.get(tool)?.get(version))
            .is_some_and(|install| install.exe.is_file());
        let official = tool.as_deref().is_some_and(downloads::supports);
        let idle = !self.busy.get();
        let installable = idle
            && official
            && have_root
            && (self.remote_version().is_some()
                || !text(self.version_filter)
                    .to_string_lossy()
                    .trim()
                    .is_empty());
        for window in [self.tool, self.local] {
            enabled(window, idle);
        }
        for window in [self.remote, self.version_filter, self.exact, self.lookup] {
            enabled(window, idle && official);
        }
        enabled(self.advanced, idle && official && have_root);
        enabled(self.install, installable);
        enabled(
            self.import,
            idle && official && have_root && !text(self.import_version).is_empty(),
        );
        for window in [self.sha256, self.reinstall] {
            enabled(window, idle && official && have_root);
        }
        enabled(self.details, local.is_some() || has_global);
        enabled(self.doctor, idle && local.is_some());
        let is_global = tool
            .as_ref()
            .zip(local.as_ref())
            .is_some_and(|(tool, version)| {
                catalog
                    .as_ref()
                    .and_then(|catalog| catalog.global_version(tool))
                    .is_some_and(|(value, _)| value == version)
            });
        enabled(self.set_global, idle && usable && !is_global);
        enabled(self.clear_global, idle && has_global && have_root);
        set_text(
            self.remote_hint,
            if tool.is_none() {
                choose(
                    "Select a tool to browse official versions.",
                    "选择工具后即可查询官方版本。",
                )
            } else if !official {
                choose(
                    "This custom tool uses a local installation.",
                    "此自定义工具使用本地安装。",
                )
            } else {
                match self.query.get() {
                    QueryState::Idle => choose(
                        "Search all releases or enter a version to narrow the results.",
                        "可直接查询全部发行版，也可输入版本缩小结果范围。",
                    ),
                    QueryState::Loading => {
                        choose("Searching for official releases…", "正在查询官方版本…")
                    }
                    QueryState::Complete
                        if self.query_scope.borrow().as_ref().is_some_and(
                            |(scope, scope_exact)| {
                                !scope.is_empty()
                                    && (std::ffi::OsStr::new(scope) != text(self.version_filter)
                                        || *scope_exact != checked(self.exact))
                            },
                        ) =>
                    {
                        choose(
                            "Search again to load versions outside these results.",
                            "查询发行版可加载当前结果之外的版本。",
                        )
                    }
                    QueryState::Complete => {
                        choose("No matching official versions.", "未找到匹配的官方版本。")
                    }
                    QueryState::Failed => choose(
                        "Could not load official versions. Try again or open the operation log.",
                        "未能加载官方版本。请重试，或查看操作日志。",
                    ),
                }
            },
        );
    }

    pub fn finish_query(
        &self,
        tool: &str,
        filter: &str,
        exact: bool,
        releases: Vec<RemoteRelease>,
    ) {
        if self.selected_tool().as_deref() == Some(tool)
            && text(self.version_filter) == filter
            && checked(self.exact) == exact
        {
            self.query.set(QueryState::Complete);
            self.query_scope.replace(Some((filter.to_owned(), exact)));
            self.render_remote(releases);
            self.show(self.visible.get());
        }
    }

    pub fn begin_query(&self) {
        self.query.set(QueryState::Loading);
        self.render_remote(Vec::new());
        self.show(self.visible.get());
    }

    pub fn fail_query(&self) {
        if self.query.get() == QueryState::Loading {
            self.query.set(QueryState::Failed);
            self.update_buttons();
        }
    }

    pub fn append_log(&self, value: &str) {
        let mut log = self.log_text.borrow_mut();
        if !log.is_empty() {
            log.push_str("\r\n");
        }
        log.push_str(&value.replace("\r\n", "\n").replace('\n', "\r\n"));
    }

    pub fn clear_log(&self) {
        self.log_text.borrow_mut().clear();
    }

    pub fn show_log(&self) -> Result<()> {
        let contents = self.log_text.borrow().clone();
        let contents = if contents.is_empty() {
            choose("No operations recorded yet.", "本次会话暂无操作记录。")
        } else {
            &contents
        };
        text_panel::show(
            self.owner,
            choose("Cart — Operation log", "Cart — 操作日志"),
            contents,
            false,
        )?;
        Ok(())
    }
    pub fn command(&self, id: u16, notification: u16) -> Result<Request> {
        if matches!(id, FILTER | IMPORT_VERSION) && notification == 0x0300 {
            // EN_CHANGE
            if id == FILTER {
                self.filter_remote();
                self.show(self.visible.get());
            } else {
                self.update_buttons();
            }
            return Ok(Request::None);
        }
        if notification == 1 {
            match id {
                TOOL => {
                    self.reset_query();
                    self.update_local(None);
                    self.show(true);
                    return self.command(AUTO_QUERY, 0);
                }
                LOCAL | REMOTE => self.update_buttons(),
                _ => {}
            }
            return Ok(Request::None);
        }
        if notification != 0 {
            return Ok(Request::None);
        }
        if id == ROW_GLOBAL {
            return if unsafe { IsWindowEnabled(self.set_global) } != 0 {
                self.command(SET_GLOBAL, 0)
            } else {
                self.command(DETAILS, 0)
            };
        }
        if matches!(id, INSTALLED | OFFICIAL | ADVANCED | EXACT) {
            let selecting_official = id == OFFICIAL && !self.official_tab();
            match id {
                INSTALLED => self.official_tab_active.set(false),
                OFFICIAL => self.official_tab_active.set(true),
                EXACT => self.filter_remote(),
                ADVANCED => {
                    self.expanded.set(!self.expanded.get());
                    if self.expanded.get() {
                        self.select_official();
                        if text(self.import_version).is_empty() {
                            set_text(
                                self.import_version,
                                self.selected_version()
                                    .or_else(|| self.remote_version())
                                    .unwrap_or_default(),
                            );
                        }
                    }
                }
                _ => unreachable!(),
            }
            self.show(true);
            if id == ADVANCED && self.expanded.get() {
                unsafe { SetFocus(self.import_version) };
            }
            if selecting_official {
                return self.command(AUTO_QUERY, 0);
            }
            return Ok(Request::None);
        }
        if id == DETAILS {
            self.show_details()?;
            return Ok(Request::None);
        }
        if self.busy.get() {
            return Ok(Request::None);
        }
        let operation = match id {
            LOOKUP | AUTO_QUERY => {
                if id == AUTO_QUERY
                    && (!self.official_tab() || self.query.get() != QueryState::Idle)
                {
                    return Ok(Request::None);
                }
                let Some(tool) = self
                    .selected_tool()
                    .filter(|tool| downloads::supports(tool))
                else {
                    return Ok(Request::None);
                };
                Operation::Remote {
                    tool,
                    filter: text(self.version_filter).to_string_lossy().into_owned(),
                    exact: checked(self.exact),
                }
            }
            INSTALL | IMPORT => {
                let Some(tool) = self.selected_tool() else {
                    return Ok(Request::None);
                };
                let selected = (id == INSTALL).then(|| self.remote_version()).flatten();
                let exact = selected.is_some() || checked(self.exact);
                let version = selected.map_or_else(
                    || {
                        text(if id == IMPORT {
                            self.import_version
                        } else {
                            self.version_filter
                        })
                    },
                    std::ffi::OsString::from,
                );
                let version = version.to_string_lossy().trim().to_owned();
                if version.is_empty() {
                    return Err(choose(
                        "Enter a version or choose one from the list.",
                        "请输入版本，或从列表中选择版本。",
                    )
                    .into());
                }
                let reinstall = checked(self.reinstall);
                if id == INSTALL {
                    let already_installed = self.local_items.borrow().contains(&version);
                    let caption = if already_installed {
                        choose("Reinstall", "重新安装")
                    } else {
                        choose("Install", "安装")
                    };
                    let title = format!("{caption} {} {version}", tool_label(&tool));
                    let mut description = choose(
                        "Cart will download the official Windows ZIP, verify it, and install this version.",
                        "Cart 将下载官方 Windows ZIP，校验后安装此版本。",
                    ).to_owned();
                    if exact
                        && let Some(root) = self
                            .catalog
                            .borrow()
                            .as_ref()
                            .and_then(|catalog| catalog.root.clone())
                    {
                        description.push_str(&format!(
                            "\r\n\r\n{}\r\n{}",
                            choose("Installation directory", "安装目录"),
                            root.join(&tool).join(&version).display()
                        ));
                    }
                    if !text_panel::confirm(self.owner, &title, &description, caption, false)? {
                        return Ok(Request::None);
                    }
                    Operation::Install {
                        tool,
                        version,
                        exact,
                        reinstall: already_installed,
                    }
                } else {
                    let filter = (choose("ZIP archives", "ZIP 压缩包"), "*.zip");
                    let Some(archive) = choose_file(
                        self.owner,
                        choose("Choose a tool ZIP", "选择工具 ZIP"),
                        Some(filter),
                    )?
                    else {
                        return Ok(Request::None);
                    };
                    let sha256 = text(self.sha256).to_string_lossy().into_owned();
                    Operation::Import {
                        tool,
                        version,
                        archive,
                        sha256,
                        reinstall,
                    }
                }
            }
            SET_GLOBAL | DOCTOR => {
                let (Some(tool), Some(version)) = (self.selected_tool(), self.selected_version())
                else {
                    return Ok(Request::None);
                };
                if id == SET_GLOBAL {
                    let current = self.global_caption.borrow();
                    if current.as_str() == version {
                        return Ok(Request::None);
                    }
                    let title = choose("Switch global version", "切换全局版本");
                    let description = format!(
                        "{}\r\n{}   →   {version}\r\n\r\n{}",
                        tool_label(&tool),
                        current,
                        choose(
                            "New terminals and IDEs will use this version.",
                            "新打开的终端和 IDE 会使用这个版本。"
                        ),
                    );
                    drop(current);
                    if !text_panel::confirm(
                        self.owner,
                        title,
                        &description,
                        choose("Set as global", "设为全局"),
                        false,
                    )? {
                        return Ok(Request::None);
                    }
                    Operation::SetGlobal { tool, version }
                } else {
                    Operation::Diagnose { tool, version }
                }
            }
            CLEAR_GLOBAL => {
                let Some(tool) = self.selected_tool() else {
                    return Ok(Request::None);
                };
                let title = choose("Clear user global version", "撤销账户全局版本");
                let description = format!(
                    "{}   {}\r\n\r\n{}",
                    tool_label(&tool),
                    self.global_caption.borrow(),
                    choose(
                        "New terminals and IDEs will no longer use this selection.",
                        "新打开的终端和 IDE 将使用更新后的环境。"
                    ),
                );
                if !text_panel::confirm(
                    self.owner,
                    title,
                    &description,
                    choose("Clear", "撤销"),
                    true,
                )? {
                    return Ok(Request::None);
                }
                Operation::ClearGlobal(tool)
            }
            _ => return Ok(Request::None),
        };
        Ok(Request::Work(operation))
    }

    pub fn edit_rules(&self) -> Result<bool> {
        let file = RulesFile::read()?;
        let title = format!("Cart — {}", file.path.display());
        let mut draft = file.editable_text();
        while let Some(edited) = text_panel::show(self.owner, &title, &draft, true)? {
            if edited == file.editable_text() {
                return Ok(false);
            }
            match file.save(&edited) {
                Ok(()) => {
                    self.append_log(choose(
                        "tools.toml saved. Use Refresh shims to synchronize the launchers.",
                        "tools.toml 已保存。请用“刷新工具启动器”同步启动器。",
                    ));
                    return Ok(true);
                }
                Err(error) => message(
                    self.owner,
                    choose("Unable to save tools.toml", "未能保存 tools.toml"),
                    &display_error(error.as_ref()),
                    0x0010,
                ),
            };
            draft = edited;
        }
        Ok(false)
    }

    fn show_details(&self) -> Result<()> {
        let Some(tool) = self.selected_tool() else {
            return Ok(());
        };
        let version = self.selected_version();
        let mut details = String::new();
        if let Some(catalog) = self.catalog.borrow().as_ref() {
            if let Some(version) = version.as_ref().filter(|version| {
                catalog
                    .installed
                    .get(&tool)
                    .is_some_and(|entries| entries.contains_key(*version))
            }) {
                let entry = &catalog.installed[&tool][version];
                details.push_str(&format!(
                    "{tool}@{version}\r\n\r\n{}\r\n{}\r\n{}\r\n{}\r\n",
                    choose("Installation directory", "安装目录"),
                    entry.home.display(),
                    choose("Executable", "可执行程序"),
                    entry.exe.display()
                ));
                for variable in &entry.home_env {
                    details.push_str(&format!("{variable}={}\r\n", entry.home.display()));
                }
            }
            if let Some(global) = catalog.globals.get(&tool) {
                details.push_str(&format!(
                    "\r\n{}\r\n{global}\r\n",
                    choose("User global executable directory", "用户全局可执行程序目录")
                ));
            }
        }
        text_panel::show(
            self.owner,
            choose("Cart — Installation details", "Cart — 安装详情"),
            &details,
            false,
        )?;
        Ok(())
    }
}

fn draw_line(dc: Handle, value: &str, mut area: Rect, right: bool) {
    unsafe {
        DrawTextW(
            dc,
            wide(value).as_ptr(),
            -1,
            &mut area,
            0x8824 | if right { 2 } else { 0 },
        )
    };
}

fn mark(window: Handle, checked: bool) {
    unsafe { SendMessageW(window, 0x00f1, usize::from(checked), 0) }; // BM_SETCHECK
}

fn checked(window: Handle) -> bool {
    (unsafe { SendMessageW(window, 0x00f0, 0, 0) }) == 1 // BM_GETCHECK
}
