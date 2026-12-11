use super::super::{field, native::*, window::button};
use crate::messages::choose;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::FileTypeExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

const CLASS: &str = "CartProjectPicker";
const ADDRESS: u16 = 601;
const GO: u16 = 602;
const LIST: u16 = 603;
const CONFIRM: u16 = 604;
const LB_ADDSTRING: u32 = 0x0180;
const LB_RESETCONTENT: u32 = 0x0184;
const LB_SETCURSEL: u32 = 0x0186;
const LB_GETCURSEL: u32 = 0x0188;
const LB_SETITEMHEIGHT: u32 = 0x01a0;
const POLL: usize = 1;

#[repr(C)]
struct MonitorInfo {
    size: u32,
    monitor: Rect,
    work: Rect,
    flags: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn MonitorFromWindow(window: Handle, flags: u32) -> Handle;
    fn GetMonitorInfoW(monitor: Handle, info: *mut MonitorInfo) -> i32;
    fn GetKeyState(key: i32) -> i16;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLogicalDrives() -> u32;
    fn CompareStringOrdinal(
        first: *const u16,
        first_len: i32,
        second: *const u16,
        second_len: i32,
        ignore_case: i32,
    ) -> i32;
}

#[derive(Default)]
pub(super) struct Locations {
    path: Option<PathBuf>,
    last: Option<PathBuf>,
    saved: Vec<PathBuf>,
}

fn encode(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().collect()
}

fn decode(value: &Value) -> Option<PathBuf> {
    let wide = value
        .as_array()?
        .iter()
        .map(|unit| u16::try_from(unit.as_u64()?).ok())
        .collect::<Option<Vec<_>>>()?;
    let path = PathBuf::from(OsString::from_wide(&wide));
    path.is_absolute().then_some(path)
}

fn same(first: &Path, second: &Path) -> bool {
    let mut second = second.components();
    let equal = first.components().all(|part| {
        let Some(other) = second.next() else {
            return false;
        };
        let left: Vec<_> = part.as_os_str().encode_wide().collect();
        let right: Vec<_> = other.as_os_str().encode_wide().collect();
        unsafe {
            CompareStringOrdinal(
                left.as_ptr(),
                left.len() as i32,
                right.as_ptr(),
                right.len() as i32,
                1,
            ) == 2
        }
    });
    equal && second.next().is_none()
}

impl Locations {
    pub(super) fn read() -> Self {
        let path = env::var_os("LOCALAPPDATA")
            .map(|base| PathBuf::from(base).join("Cart").join("projects.json"));
        let data = path
            .as_ref()
            .and_then(|path| fs::read(path).ok())
            .and_then(|data| serde_json::from_slice::<Value>(&data).ok())
            .unwrap_or(Value::Null);
        Self {
            path,
            last: decode(&data["last"]),
            saved: data["projects"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(decode)
                .collect(),
        }
    }

    fn write(&mut self) -> io::Result<()> {
        static TEMP: AtomicUsize = AtomicUsize::new(0);
        let Some(path) = self.path.as_ref() else {
            return Ok(());
        };
        let folder = path.parent().expect("locations file has a parent");
        fs::create_dir_all(folder)?;
        let _lock = crate::project_lock::acquire(path)
            .map_err(|error| io::Error::other(error.to_string()))?;
        for existing in Self::read().saved {
            if !self.saved.iter().any(|path| same(path, &existing)) {
                self.saved.push(existing);
            }
        }
        let suffix = TEMP.fetch_add(1, Ordering::Relaxed);
        let temp = path.with_extension(format!("{}.{}.tmp", std::process::id(), suffix));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        let data = json!({
            "last": self.last.as_deref().map(encode),
            "projects": self.saved.iter().map(|path| encode(path)).collect::<Vec<_>>()
        });
        let result = file.write_all(data.to_string().as_bytes());
        drop(file);
        let result = result.and_then(|()| fs::rename(&temp, path));
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }

    pub(super) fn choose(
        &mut self,
        owner: Handle,
        anchor: Handle,
        recent: bool,
    ) -> io::Result<Option<PathBuf>> {
        let home = env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from(r"C:\"));
        for existing in Self::read().saved {
            if !self.saved.iter().any(|path| same(path, &existing)) {
                self.saved.push(existing);
            }
        }
        let start = self.last.clone().unwrap_or(home);
        let data = popup(owner, anchor, start, recent.then_some(&self.saved))?;
        if !recent {
            if let Some(last) = data.last {
                self.last = Some(last);
            }
            if let Some(path) = data.opened.as_ref()
                && !self.saved.iter().any(|existing| same(existing, path))
            {
                self.saved.push(path.clone());
            }
            if self.last.is_some() {
                self.write()?;
            }
        }
        Ok(data.opened)
    }
}

pub(super) fn folder_name(path: &Path) -> &OsStr {
    path.file_name().unwrap_or(path.as_os_str())
}

pub(super) fn draw_folder(dc: Handle, x: i32, y: i32, dpi: u32, ink: u32) {
    let s = |n| scale(dpi, n);
    rounded_fill(
        dc,
        Rect {
            left: x,
            top: y,
            right: x + s(8),
            bottom: y + s(7),
        },
        ink,
        s(3),
    );
    rounded_fill(
        dc,
        Rect {
            left: x,
            top: y + s(3),
            right: x + s(15),
            bottom: y + s(12),
        },
        ink,
        s(3),
    );
}

pub(super) fn register() -> io::Result<()> {
    super::super::native::register(CLASS, 6usize as Handle, dispatch)
}

struct Picked {
    last: Option<PathBuf>,
    opened: Option<PathBuf>,
}

struct Row {
    path: PathBuf,
    level: usize,
    new_child: bool,
}

struct Request {
    path: PathBuf,
    expand: bool,
    add: bool,
}

struct Pending {
    request: Request,
    receiver: Receiver<io::Result<Vec<OsString>>>,
}

fn read_directory(path: &Path, expand: bool) -> io::Result<Vec<OsString>> {
    if !fs::metadata(path)?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            choose("Choose an existing folder.", "请选择存在的文件夹。"),
        ));
    }
    let mut names = Vec::new();
    if expand {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() || kind.is_symlink_dir() {
                names.push(entry.file_name());
            }
        }
        names.sort_by_cached_key(|name| name.to_string_lossy().to_lowercase());
    }
    Ok(names)
}

struct Picker {
    window: Handle,
    address: Handle,
    go: Handle,
    list: Handle,
    status: Handle,
    confirm: Handle,
    fonts: [Handle; 2],
    dpi: u32,
    open: Cell<bool>,
    setting_text: Cell<bool>,
    input: Interaction,
    recent: bool,
    current: RefCell<PathBuf>,
    last: RefCell<Option<PathBuf>>,
    opened: RefCell<Option<PathBuf>>,
    rows: RefCell<Vec<Row>>,
    children: RefCell<Vec<OsString>>,
    expanded: Cell<bool>,
    collapsing: Cell<bool>,
    pending: RefCell<Option<Pending>>,
    motion: Cell<Option<Instant>>,
    drives: Vec<PathBuf>,
}

impl Picker {
    fn status(&self, caption: impl AsRef<OsStr>) {
        set_text(self.status, caption);
    }

    fn enable_confirm(&self, enabled: bool) {
        unsafe { EnableWindow(self.confirm, i32::from(enabled)) };
    }

    fn address(&self, path: &Path) {
        self.setting_text.set(true);
        set_text(self.address, path.as_os_str());
        self.setting_text.set(false);
    }

    fn selected(&self) -> Option<PathBuf> {
        let index = unsafe { SendMessageW(self.list, LB_GETCURSEL, 0, 0) };
        self.rows
            .borrow()
            .get(index as usize)
            .map(|r| r.path.clone())
    }

    fn size(&self) {
        let (width, height) = client(self.window, self.dpi);
        let put = |window, x, y, w, h| place(window, self.dpi, x, y, w, h);
        if self.recent {
            put(self.list, 8, 8, width - 16, height - 16);
        } else {
            put(self.address, 12, 11, width - 99, 33);
            put(self.go, width - 80, 10, 68, 35);
            put(self.list, 12, 50, width - 24, height - 128);
            put(self.status, 15, height - 74, width - 30, 23);
            put(self.confirm, 12, height - 45, width - 24, 34);
        }
    }

    fn replace(&self, rows: Vec<Row>, selection: Option<&Path>) {
        let selected =
            selection.and_then(|selected| rows.iter().position(|row| same(&row.path, selected)));
        unsafe { SendMessageW(self.list, 0x000b, 0, 0) }; // WM_SETREDRAW
        // Defer native paint notifications until row data is installed.
        unsafe { SendMessageW(self.list, LB_RESETCONTENT, 0, 0) };
        for row in &rows {
            let label = if self.recent {
                wide(row.path.as_os_str())
            } else {
                wide(folder_name(&row.path))
            };
            unsafe { SendMessageW(self.list, LB_ADDSTRING, 0, label.as_ptr() as isize) };
        }
        self.rows.replace(rows);
        if let Some(selected) = selected {
            unsafe { SendMessageW(self.list, LB_SETCURSEL, selected, 0) };
        }
        unsafe {
            SendMessageW(self.list, 0x000b, 1, 0);
            InvalidateRect(self.list, null(), 1);
        }
    }

    fn render(&self, animate: bool) {
        let current = self.current.borrow();
        let parents: Vec<_> = current.ancestors().filter(|p| p.is_absolute()).collect();
        let top = parents.last().copied().unwrap_or(&current);
        let mut drives = self.drives.clone();
        if !drives.iter().any(|path| same(path, top)) {
            drives.push(top.to_owned());
        }
        let mut rows = Vec::new();
        for drive in drives {
            let active = same(&drive, top);
            rows.push(Row {
                path: drive,
                level: 0,
                new_child: false,
            });
            if !active {
                continue;
            }
            for (i, path) in parents.iter().rev().skip(1).enumerate() {
                rows.push(Row {
                    path: path.to_path_buf(),
                    level: i + 1,
                    new_child: false,
                });
            }
            for name in &*self.children.borrow() {
                rows.push(Row {
                    path: current.join(name),
                    level: parents.len(),
                    new_child: true,
                });
            }
        }
        if animate && animations_enabled() {
            self.motion.set(Some(Instant::now()));
        }
        self.replace(rows, Some(&current));
    }

    fn request(&self, request: Request) {
        static ACTIVE_READS: AtomicUsize = AtomicUsize::new(0);
        if ACTIVE_READS
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                (count < 4).then_some(count + 1)
            })
            .is_err()
        {
            self.status(choose(
                "Drives are still responding. Try again shortly.",
                "驱动器仍在读取，请稍后重试。",
            ));
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let path = request.path.clone();
        let expand = request.expand;
        let worker = std::thread::Builder::new().spawn(move || {
            let result = read_directory(&path, expand);
            let _ = sender.send(result);
            ACTIVE_READS.fetch_sub(1, Ordering::Relaxed);
        });
        if let Err(error) = worker {
            ACTIVE_READS.fetch_sub(1, Ordering::Relaxed);
            self.status(error.to_string());
            return;
        }
        self.pending.replace(Some(Pending { request, receiver }));
        self.enable_confirm(false);
        self.status(choose("Reading folder…", "正在读取目录…"));
        unsafe { SetTimer(self.window, POLL, 16, null_mut()) };
    }

    fn activate_row(&self) {
        let Some(path) = self.selected() else {
            return;
        };
        if self.recent {
            self.opened.replace(Some(path));
            self.open.set(false);
        } else if same(&path, &self.current.borrow()) && self.expanded.replace(false) {
            self.pending.replace(None);
            if animations_enabled() && !self.children.borrow().is_empty() {
                self.collapsing.set(true);
                self.motion.set(Some(Instant::now()));
                unsafe { SetTimer(self.window, POLL, 16, null_mut()) };
            } else {
                self.children.borrow_mut().clear();
                self.render(false);
            }
            self.status("");
            self.enable_confirm(
                self.last
                    .borrow()
                    .as_ref()
                    .is_some_and(|last| same(last, &path)),
            );
        } else {
            self.request(Request {
                path,
                expand: true,
                add: false,
            });
        }
    }

    fn locate(&self, add: bool) {
        let raw = text(self.address);
        let value = raw.to_string_lossy();
        let trimmed = value.trim().trim_matches('"');
        let path = if trimmed == value {
            PathBuf::from(raw)
        } else {
            PathBuf::from(trimmed)
        };
        if !path.is_absolute() {
            self.enable_confirm(false);
            self.status(choose(
                "Enter an absolute Windows folder path.",
                "请输入含盘符或共享位置的完整路径。",
            ));
            return;
        }
        match std::path::absolute(path) {
            Ok(path) => self.request(Request {
                path,
                expand: false,
                add,
            }),
            Err(error) => self.status(error.to_string()),
        }
    }

    fn tick(&self) {
        let ready = {
            let pending = self.pending.borrow();
            pending
                .as_ref()
                .and_then(|pending| match pending.receiver.try_recv() {
                    Ok(result) => Some(result),
                    Err(mpsc::TryRecvError::Empty) => None,
                    Err(mpsc::TryRecvError::Disconnected) => Some(Err(io::Error::other(choose(
                        "Folder read was interrupted.",
                        "目录读取已中断。",
                    )))),
                })
        };
        if let Some(result) = ready {
            let request = self.pending.take().expect("request exists").request;
            match result {
                Ok(children) => {
                    self.last.replace(Some(request.path.clone()));
                    if request.add {
                        self.opened.replace(Some(request.path));
                        self.open.set(false);
                    } else {
                        self.address(&request.path);
                        self.current.replace(request.path);
                        self.expanded.set(request.expand);
                        self.collapsing.set(false);
                        self.children.replace(children);
                        self.render(request.expand);
                        self.enable_confirm(true);
                        self.status("");
                    }
                }
                Err(error) => {
                    self.status(error.to_string());
                    // A pasted invalid path stays editable. A failed expansion leaves the previous location available.
                    self.enable_confirm(
                        self.last
                            .borrow()
                            .as_ref()
                            .is_some_and(|last| same(last, &PathBuf::from(text(self.address)))),
                    );
                }
            }
        }
        if let Some(start) = self.motion.get() {
            if start.elapsed().as_millis() >= 180 {
                self.motion.set(None);
                if self.collapsing.replace(false) {
                    self.children.borrow_mut().clear();
                    self.render(false);
                }
            }
            unsafe { InvalidateRect(self.list, null(), 0) };
        }
        if self.pending.borrow().is_none() && self.motion.get().is_none() {
            unsafe { KillTimer(self.window, POLL) };
        }
    }

    fn draw_row(&self, item: &DrawItem) {
        let rows = self.rows.borrow();
        let Some(row) = rows.get(item.item_id as usize) else {
            return;
        };
        let selected = item.state & 1 != 0;
        let system = high_contrast();
        let color_at = |normal, system_color| {
            if system {
                unsafe { GetSysColor(system_color) }
            } else {
                normal
            }
        };
        let (ink, surface, selected_fill) = (
            color_at(color(56, 48, 38), if selected { 14 } else { 8 }),
            color_at(color(255, 255, 255), 5),
            color_at(color(246, 234, 219), 13),
        );
        let dpi = |n| scale(self.dpi, n);
        let dc = item.dc;
        let animated = self.motion.get().filter(|_| row.new_child && !system);
        let progress = animated.map_or(1.0, |start| {
            (start.elapsed().as_secs_f32() / 0.18).clamp(0.0, 1.0)
        });
        let opacity = if row.new_child && self.collapsing.get() && !system {
            1.0 - progress
        } else {
            progress
        };
        let displacement = dpi((7.0 * (1.0 - opacity)) as i32);
        unsafe {
            let brush = CreateSolidBrush(surface);
            FillRect(dc, &item.area, brush);
            DeleteObject(brush);
            if selected {
                rounded_fill(dc, item.area.inset(dpi(1)), selected_fill, dpi(10));
            }
            let mut area = item.area;
            area.left += dpi(10 + 16 * row.level.min(8) as i32) - displacement;
            area.right -= dpi(9);
            SetBkMode(dc, 1);
            let mix = |shift| {
                let foreground = ((ink >> shift) & 255u32) as f32;
                let background = ((surface >> shift) & 255u32) as f32;
                (background + (foreground - background) * opacity) as u8
            };
            SetTextColor(dc, color(mix(0), mix(8), mix(16)));
            let old_font = SelectObject(dc, self.fonts[0]);
            if self.recent {
                draw_folder(
                    dc,
                    area.left,
                    area.top + dpi(14),
                    self.dpi,
                    if system { ink } else { color(161, 122, 66) },
                );
                area.left += dpi(23);
                if selected {
                    let mut check = Rect {
                        left: area.right - dpi(18),
                        ..area
                    };
                    DrawTextW(dc, wide("✓").as_ptr(), -1, &mut check, 0x0825);
                    area.right -= dpi(19);
                }
                let mut heading = area;
                heading.bottom = heading.top + dpi(24);
                DrawTextW(
                    dc,
                    wide(folder_name(&row.path)).as_ptr(),
                    -1,
                    &mut heading,
                    0x8824,
                );
                let mut subtitle = area;
                subtitle.top = heading.bottom;
                SelectObject(dc, self.fonts[1]);
                if !system {
                    SetTextColor(dc, color(111, 100, 83));
                }
                DrawTextW(
                    dc,
                    wide(row.path.as_os_str()).as_ptr(),
                    -1,
                    &mut subtitle,
                    0x8820,
                );
            } else {
                let mut mark = area;
                mark.right = mark.left + dpi(17);
                let current = same(&self.current.borrow(), &row.path);
                let is_parent = row.path != *self.current.borrow()
                    && self.current.borrow().starts_with(&row.path);
                let glyph = if is_parent || (current && self.expanded.get()) {
                    "⌄"
                } else {
                    "›"
                };
                DrawTextW(dc, wide(glyph).as_ptr(), -1, &mut mark, 0x0825);
                area.left += dpi(19);
                draw_folder(
                    dc,
                    area.left,
                    area.top + dpi(9),
                    self.dpi,
                    color(mix(0), mix(8), mix(16)),
                );
                area.left += dpi(22);
                DrawTextW(
                    dc,
                    wide(folder_name(&row.path)).as_ptr(),
                    -1,
                    &mut area,
                    0x8824,
                );
            }
            SelectObject(dc, old_font);
            if selected && self.input.keyboard() {
                focus_outline(dc, item.area, self.dpi, system.then(|| GetSysColor(14)));
            }
        }
    }
}

impl Drop for Picker {
    fn drop(&mut self) {
        for font in self.fonts {
            unsafe { DeleteObject(font) };
        }
    }
}

fn popup(
    owner: Handle,
    anchor: Handle,
    start: PathBuf,
    recent: Option<&[PathBuf]>,
) -> io::Result<Picked> {
    let window = open_window(
        CLASS,
        if recent.is_some() {
            choose("My projects", "我的项目")
        } else {
            choose("Project folders", "选择目录")
        },
        WS_POPUP | WS_BORDER | WS_CLIPCHILDREN,
        owner,
        335,
        320,
    )?;
    let create = || {
        let list = control(
            window,
            LIST,
            "LISTBOX",
            "",
            WS_TABSTOP | WS_VSCROLL | 0x0051,
            0,
        )?; // NOTIFY, OWNERDRAWFIXED, HASSTRINGS
        let status = super::super::window::label(window, "")?;
        let address = field::edit(window, ADDRESS)?;
        let go = button(window, GO, choose("Locate", "定位"))?;
        let confirm = button(
            window,
            CONFIRM,
            choose("Add to My Projects", "添加到我的项目"),
        )?;
        let dpi = unsafe { GetDpiForWindow(owner) }.max(96);
        let drives = if recent.is_none() {
            let mask = unsafe { GetLogicalDrives() };
            (b'A'..=b'Z')
                .filter(|letter| mask & (1 << (letter - b'A')) != 0)
                .map(|letter| PathBuf::from(format!("{}:\\", letter as char)))
                .collect()
        } else {
            Vec::new()
        };
        Ok::<_, io::Error>(Box::new(Picker {
            window,
            address,
            go,
            list,
            status,
            confirm,
            dpi,
            fonts: [font(dpi, 15, 500), font(dpi, 12, 400)],
            recent: recent.is_some(),
            input: Interaction::default(),
            open: Cell::new(true),
            setting_text: Cell::new(false),
            current: RefCell::new(start.clone()),
            last: RefCell::new(None),
            opened: RefCell::new(None),
            rows: RefCell::new(Vec::new()),
            children: RefCell::new(Vec::new()),
            expanded: Cell::new(false),
            collapsing: Cell::new(false),
            pending: RefCell::new(None),
            motion: Cell::new(None),
            drives,
        }))
    };
    let picker = match create() {
        Ok(picker) => picker,
        Err(error) => {
            unsafe { DestroyWindow(window) };
            return Err(error);
        }
    };
    let mut edge = Rect::default();
    let mut info = MonitorInfo {
        size: size_of::<MonitorInfo>() as u32,
        monitor: Rect::default(),
        work: work_area().0,
        flags: 0,
    };
    unsafe {
        GetWindowRect(anchor, &mut edge);
        GetMonitorInfoW(MonitorFromWindow(anchor, 2), &mut info);
    }
    let room = (info.work.bottom - info.work.top).max(1);
    let width = scale(picker.dpi, 355).min(info.work.right - info.work.left);
    let height = scale(
        picker.dpi,
        if let Some(saved) = recent {
            (saved.len().clamp(1, 5) as i32) * 46 + 20
        } else {
            333
        },
    )
    .min(room);
    let x = (edge.right - width).max(info.work.left);
    let y = if edge.bottom + height <= info.work.bottom {
        edge.bottom + 4
    } else {
        (edge.top - height - 4).max(info.work.top)
    };
    let previous = unsafe { GetFocus() };
    unsafe {
        SetWindowLongPtrW(window, GWLP_USERDATA, (&*picker as *const Picker) as isize);
        SetWindowPos(window, null_mut(), x, y, width, height, 0x0010);
        round_window(window, width, height, scale(picker.dpi, 15));
        for control in [
            picker.list,
            picker.status,
            picker.address,
            picker.go,
            picker.confirm,
        ] {
            set_font(control, picker.fonts[0]);
        }
        SendMessageW(
            picker.list,
            LB_SETITEMHEIGHT,
            0,
            scale(picker.dpi, if picker.recent { 46 } else { 30 }) as isize,
        );
    }
    if let Some(saved) = recent {
        for control in [picker.address, picker.go, picker.confirm, picker.status] {
            unsafe { ShowWindow(control, 0) };
        }
        picker.replace(
            saved
                .iter()
                .map(|path| Row {
                    path: path.clone(),
                    level: 0,
                    new_child: false,
                })
                .collect(),
            saved.first().map(PathBuf::as_path),
        );
        if saved.is_empty() {
            picker.status(choose(
                "Add a folder to see it here.",
                "添加目录后即可在这里切换项目。",
            ));
            unsafe {
                ShowWindow(picker.list, 0);
                ShowWindow(picker.status, 5);
            }
        }
    } else {
        picker.address(&start);
        picker.render(false);
        picker.request(Request {
            path: start,
            expand: false,
            add: false,
        });
    }
    picker.size();
    unsafe {
        ShowWindow(window, 5);
        SetFocus(if picker.recent {
            picker.list
        } else {
            picker.address
        });
        if !picker.recent {
            SendMessageW(picker.address, 0x00b1, 0, -1); // Select path for paste.
        }
    }
    let mut event = Message::default();
    let mut result = Ok(());
    let mut deferred = None;
    while picker.open.get() {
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
        if !ours && matches!(event.message, 0x0201 | 0x0204 | 0x00a1) {
            deferred = Some(event);
            break;
        }
        if ours {
            picker.input.input(window, &event);
            if event.message == WM_KEYDOWN {
                if event.wparam == 27 {
                    break;
                }
                if event.window == picker.address
                    && event.wparam == b'V' as usize
                    && unsafe { GetKeyState(0x11) } < 0
                {
                    unsafe { SendMessageW(picker.address, 0x0302, 0, 0) }; // WM_PASTE
                    picker.locate(false);
                    continue;
                }
                if event.window == picker.list && event.wparam == 37 && !picker.recent {
                    if let Some(path) = picker.selected() {
                        if same(&path, &picker.current.borrow()) && picker.expanded.get() {
                            picker.activate_row();
                        } else if let Some(parent) =
                            path.parent().filter(|parent| parent.is_absolute())
                        {
                            picker.request(Request {
                                path: parent.to_owned(),
                                expand: false,
                                add: false,
                            });
                        }
                    }
                    continue;
                }
                if event.wparam == 13 || (event.window == picker.list && event.wparam == 39) {
                    match event.window {
                        w if w == picker.address || w == picker.go => picker.locate(false),
                        w if w == picker.list => picker.activate_row(),
                        w if w == picker.confirm => picker.locate(true),
                        _ => {}
                    }
                    continue;
                }
            }
        }
        if !ours || unsafe { IsDialogMessageW(window, &mut event) } == 0 {
            unsafe {
                TranslateMessage(&event);
                DispatchMessageW(&event);
            }
        }
        if event.window == picker.list && event.message == 0x0202 && picker.open.get() {
            picker.activate_row();
        }
    }
    unsafe {
        KillTimer(window, POLL);
        SetWindowLongPtrW(window, GWLP_USERDATA, 0);
        DestroyWindow(window);
        if deferred.is_some() || GetFocus().is_null() {
            if !previous.is_null() && IsWindowVisible(previous) != 0 {
                SetFocus(previous);
            }
        }
        if let Some(event) = deferred {
            PostMessageW(event.window, event.message, event.wparam, event.lparam);
        }
    }
    result.map(|()| Picked {
        opened: picker.opened.take(),
        last: picker.last.take(),
    })
}

unsafe extern "system" fn dispatch(window: Handle, msg: u32, word: usize, data: isize) -> isize {
    let picker = unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const Picker).as_ref() };
    if let Some(picker) = picker {
        match msg {
            WM_CLOSE | 0x0006 if msg == WM_CLOSE || word as u16 == 0 => {
                // WM_ACTIVATE
                picker.open.set(false);
                return 0;
            }
            WM_DRAWITEM => {
                let item = unsafe { &*(data as *const DrawItem) };
                if item.control_id == LIST as u32 {
                    picker.draw_row(item);
                } else {
                    let style = if item.control_id == CONFIRM as u32 {
                        ButtonStyle::Primary
                    } else {
                        ButtonStyle::Secondary
                    };
                    draw_button(
                        item,
                        picker.fonts[0],
                        style,
                        high_contrast(),
                        picker.dpi,
                        &picker.input,
                    );
                }
                return 1;
            }
            WM_SIZE => picker.size(),
            WM_TIMER if word == POLL => picker.tick(),
            WM_COMMAND => match (word as u16, (word >> 16) as u16) {
                (GO, 0) => picker.locate(false),
                (CONFIRM, 0) => picker.locate(true),
                (ADDRESS, 0x0300) if !picker.setting_text.get() => {
                    picker.pending.replace(None);
                    picker.enable_confirm(!text(picker.address).is_empty());
                }
                _ => {}
            },
            _ => {}
        }
    }
    unsafe { DefWindowProcW(window, msg, word, data) }
}
