use super::core::Catalog;
use super::home::{self, Home};
use super::native::*;
use super::project_page::{self, ProjectPage};
use super::settings_core::Action;
use super::settings_page::{self, Settings};
use super::table::{self, ItemNotice};
use super::versions::{self, Request, Versions};
use super::work::{Operation, Update, replacement_prompt};
use crate::downloads::{Confirmation, Event};
use crate::messages::choose;
use crate::{Result, display_error};
use std::cell::{Cell, RefCell};
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;
use std::ptr::{null, null_mut};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

const CLASS: &str = "CartDesktop";
const CONTENT_FRAME: &str = "CartContentFrame";
const VIEWPORT: &str = "CartContent";
const FADE: &str = "CartPageFade";
const NAV_HOME: u16 = 101;
const NAV_PROJECT: u16 = 102;
const NAV_SETTINGS: u16 = 103;
const LOG: u16 = 104;
const WORK_TIMER: usize = 1;
const FADE_TIMER: usize = 2;
const FADE_DURATION: Duration = Duration::from_millis(210);

pub(super) const LB_ADDSTRING: u32 = 0x0180;
pub(super) const LB_RESETCONTENT: u32 = 0x0184;
pub(super) const LB_SETCURSEL: u32 = 0x0186;
pub(super) const LB_GETCURSEL: u32 = 0x0188;
pub(super) const CB_ADDSTRING: u32 = 0x0143;
pub(super) const CB_GETCURSEL: u32 = 0x0147;
pub(super) const CB_RESETCONTENT: u32 = 0x014b;
pub(super) const CB_SETCURSEL: u32 = 0x014e;

pub(super) fn label(parent: Handle, text: &str) -> io::Result<Handle> {
    control(parent, 0, "STATIC", text, 0, 0)
}

pub(super) fn button(parent: Handle, id: u16, text: &str) -> io::Result<Handle> {
    control(parent, id, "BUTTON", text, WS_TABSTOP | BS_OWNERDRAW, 0)
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Home,
    Project,
    Versions,
    Settings,
}

struct Fonts {
    regular: Handle,
    heading: Handle,
    title: Handle,
    brand: Handle,
}

impl Fonts {
    fn new(dpi: u32) -> Self {
        Self {
            regular: font(dpi, 15, 400),
            heading: font(dpi, 16, 600),
            title: font(dpi, 29, 600),
            brand: font(dpi, 22, 700),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for font in [self.regular, self.heading, self.title, self.brand] {
            unsafe { DeleteObject(font) };
        }
    }
}

struct Surfaces {
    shell: Handle,
    content: Handle,
    panel: Handle,
}

impl Surfaces {
    fn new() -> Self {
        unsafe {
            Self {
                shell: CreateSolidBrush(color(242, 240, 235)),
                content: CreateSolidBrush(color(252, 251, 248)),
                panel: CreateSolidBrush(color(255, 255, 255)),
            }
        }
    }
}

impl Drop for Surfaces {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.shell);
            DeleteObject(self.content);
            DeleteObject(self.panel);
        }
    }
}

struct App {
    window: Handle,
    content_frame: Handle,
    viewport: Handle,
    brand: Handle,
    navigation: [Handle; 3],
    title: Handle,
    status_text: Handle,
    log: Handle,
    home: Home,
    project: ProjectPage,
    versions: Versions,
    settings: Settings,
    page: Cell<Page>,
    versions_parent: Cell<Page>,
    worker: RefCell<Option<Receiver<Update>>>,
    dpi: Cell<u32>,
    fonts: RefCell<Fonts>,
    surfaces: Surfaces,
    contrast: Cell<bool>,
    failed: Cell<bool>,
    scroll: Cell<i32>,
    scroll_limit: Cell<i32>,
    page_offsets: Cell<[i32; 4]>,
    input: Interaction,
    fade: Handle,
    fade_started: Cell<Option<Instant>>,
    slide: Cell<i32>,
}

impl App {
    fn new(window: Handle) -> io::Result<Self> {
        let brand = label(window, "Cart")?;
        let navigation = [
            button(window, NAV_HOME, choose("Local tools", "本机工具"))?,
            button(window, NAV_PROJECT, choose("Project", "项目"))?,
            button(window, NAV_SETTINGS, choose("Settings", "设置"))?,
        ];
        // The viewport keeps scrolled controls out of the navigation and footer.
        let content_frame = control(window, 0, CONTENT_FRAME, "", WS_CLIPCHILDREN, 0x10000)?;
        let viewport = control(
            content_frame,
            0,
            VIEWPORT,
            "",
            WS_VSCROLL | WS_CLIPCHILDREN,
            0x10000,
        )?;
        let dpi = unsafe { GetDpiForWindow(window) }.max(96);
        Ok(Self {
            window,
            content_frame,
            viewport,
            brand,
            navigation,
            title: label(viewport, "")?,
            status_text: control(window, 0, "STATIC", "", 0x4000, 0)?, // SS_ENDELLIPSIS
            log: button(window, LOG, choose("Operation log", "操作日志"))?,
            home: Home::new(viewport)?,
            project: ProjectPage::new(viewport)?,
            versions: Versions::new(window, viewport)?,
            settings: Settings::new(viewport)?,
            page: Cell::new(Page::Home),
            versions_parent: Cell::new(Page::Home),
            worker: RefCell::new(None),
            dpi: Cell::new(dpi),
            fonts: RefCell::new(Fonts::new(dpi)),
            surfaces: Surfaces::new(),
            contrast: Cell::new(high_contrast()),
            failed: Cell::new(false),
            scroll: Cell::new(0),
            scroll_limit: Cell::new(0),
            page_offsets: Cell::new([0; 4]),
            input: Interaction::default(),
            fade: fade_window(FADE, window),
            fade_started: Cell::new(None),
            slide: Cell::new(0),
        })
    }

    fn set_dpi(&self, dpi: u32) {
        self.dpi.set(dpi);
        let fonts = Fonts::new(dpi);
        for window in [self.status_text]
            .into_iter()
            .chain(self.navigation)
            .chain([self.log])
            .chain(self.home.controls())
            .chain(self.project.controls())
            .chain(self.versions.controls())
            .chain(self.settings.controls())
        {
            set_font(window, fonts.regular);
        }
        set_font(self.brand, fonts.brand);
        set_font(self.title, fonts.title);
        self.settings.set_fonts(fonts.heading);
        self.project
            .table
            .set_fonts(dpi, fonts.regular, fonts.heading);
        self.fonts.replace(fonts);
    }

    fn layout(&self) {
        let dpi = self.dpi.get();
        let (width, height) = client(self.window, dpi);
        let wide_layout = width >= 790;
        let (x, y) = if wide_layout { (160, 45) } else { (0, 86) };
        let put = |window, x, y, w, h| place(window, dpi, x, y, w, h);
        put(self.brand, 48, 11, 100, 28);
        for (index, window) in self.navigation.into_iter().enumerate() {
            let index = index as i32;
            if wide_layout {
                put(window, 10, 62 + index * 52, 140, 46);
            } else {
                put(window, 10 + index * 116, 48, 109, 34);
            }
        }
        let log = action_width(self.log, dpi, 123);
        put(self.log, width - log - 8, height - 27, log, 25);
        put(self.status_text, 22, height - 24, width - log - 36, 24);
        put(self.content_frame, x, y, width - x, height - y - 30);
        put(self.viewport, 0, 0, width - x, height - y - 30);
        let (available_width, available_height) = client(self.viewport, dpi);
        let content_height = self.content_height(available_height);
        let limit = (content_height - available_height).max(0);
        self.scroll_limit.set(limit);
        let offset = self.scroll.get().clamp(0, limit);
        self.scroll.set(offset);
        let info = ScrollInfo {
            size: size_of::<ScrollInfo>() as u32,
            mask: 7, // SIF_RANGE | SIF_PAGE | SIF_POS
            max: content_height.saturating_sub(1),
            page: available_height.max(1) as u32,
            pos: offset,
            ..ScrollInfo::default()
        };
        unsafe { SetScrollInfo(self.viewport, 1, &info, 1) };
        let (content_width, _) = client(self.viewport, dpi);
        self.layout_content(
            if content_width > 0 {
                content_width
            } else {
                available_width
            },
            content_height,
        );
    }

    fn content_height(&self, available_height: i32) -> i32 {
        available_height.max(match self.page.get() {
            Page::Home => self.home.height(available_height),
            Page::Project if self.project.directory().is_none() => 215,
            Page::Project => 455,
            Page::Versions => 483,
            Page::Settings => 453,
        })
    }

    fn layout_content(&self, width: i32, height: i32) {
        let offset = self.scroll.get();
        let dpi = self.dpi.get();
        place(
            self.title,
            dpi,
            24,
            18 - offset,
            width
                - if self.page.get() == Page::Home {
                    260
                } else {
                    195
                },
            42,
        );
        match self.page.get() {
            Page::Home => self.home.layout(width, height, dpi, offset),
            Page::Project => self.project.layout(width, height, dpi, offset),
            Page::Versions => self.versions.layout(width, height, dpi, offset),
            Page::Settings => self.settings.layout(width, dpi, offset),
        }
    }

    fn scroll_to(&self, position: i32) {
        let position = position.clamp(0, self.scroll_limit.get());
        if self.scroll.replace(position) == position {
            return;
        }
        let info = ScrollInfo {
            size: size_of::<ScrollInfo>() as u32,
            mask: 4,
            pos: position,
            ..ScrollInfo::default()
        };
        unsafe { SetScrollInfo(self.viewport, 1, &info, 1) };
        let (width, height) = client(self.viewport, self.dpi.get());
        self.layout_content(width, self.content_height(height));
        unsafe { InvalidateRect(self.viewport, null(), 1) };
    }

    fn scroll_command(&self, code: u16) {
        let current = self.scroll.get();
        let (_, page) = client(self.viewport, self.dpi.get());
        let new_position = match code {
            0 => current - 30,
            1 => current + 30,
            2 => current - page,
            3 => current + page,
            4 | 5 => {
                let mut info = ScrollInfo {
                    size: size_of::<ScrollInfo>() as u32,
                    mask: 0x10,
                    ..ScrollInfo::default()
                };
                unsafe { GetScrollInfo(self.viewport, 1, &mut info) };
                info.track
            }
            6 => 0,
            7 => self.scroll_limit.get(),
            _ => return,
        };
        self.scroll_to(new_position);
    }

    fn reveal_focus(&self) {
        let focus = unsafe { GetFocus() };
        if focus.is_null()
            || unsafe { GetParent(focus) } != self.viewport
            || self.scroll_limit.get() == 0
        {
            return;
        }
        let mut bounds = Rect::default();
        unsafe {
            GetWindowRect(focus, &mut bounds);
            MapWindowPoints(
                null_mut(),
                self.viewport,
                (&mut bounds as *mut Rect).cast(),
                2,
            );
        }
        let dpi = self.dpi.get() as i32;
        let top = bounds.top * 96 / dpi;
        let bottom = bounds.bottom * 96 / dpi;
        let (_, height) = client(self.viewport, self.dpi.get());
        if top < 0 || bottom - top > height {
            self.scroll_to(self.scroll.get() + top - 10);
        } else if bottom > height {
            self.scroll_to(self.scroll.get() + bottom - height + 10);
        }
    }

    fn show(&self, page: Page) {
        let previous = self.page.replace(page);
        if previous != page {
            let mut offsets = self.page_offsets.get();
            offsets[previous as usize] = self.scroll.get();
            self.page_offsets.set(offsets);
            self.scroll.set(offsets[page as usize]);
            self.input.clear_hover();
            self.project.table.hover(None);
        }
        set_text(
            self.title,
            match page {
                Page::Home => choose("Local tools", "本机工具"),
                Page::Project => choose("Project", "项目"),
                Page::Versions => "",
                Page::Settings => choose("Settings", "设置"),
            },
        );
        unsafe { ShowWindow(self.title, if page == Page::Versions { 0 } else { 5 }) };
        self.home.show(page == Page::Home);
        self.settings.show(page == Page::Settings);
        self.project.show(page == Page::Project);
        self.versions.show(page == Page::Versions);
        self.layout();
        for nav in self.navigation {
            unsafe { InvalidateRect(nav, null(), 1) };
        }
        unsafe { InvalidateRect(self.viewport, null(), 1) };
        if previous != page {
            self.start_fade(match (previous, page) {
                (_, Page::Versions) => 28,
                (Page::Versions, _) => -20,
                _ => 0,
            });
        }
        if page == Page::Settings {
            self.load_settings();
        }
    }

    fn start_fade(&self, slide: i32) {
        self.stop_fade();
        if self.fade.is_null()
            || self.contrast.get()
            || !animations_enabled()
            || unsafe { IsWindowVisible(self.window) } == 0
        {
            return;
        }
        let mut bounds = Rect::default();
        unsafe {
            GetClientRect(self.viewport, &mut bounds);
            MapWindowPoints(
                self.viewport,
                null_mut(),
                (&mut bounds as *mut Rect).cast(),
                2,
            );
            if SetLayeredWindowAttributes(self.fade, 0, 90, 2) == 0
                || SetTimer(self.window, FADE_TIMER, 15, null_mut()) == 0
            {
                return;
            }
            self.fade_started.set(Some(Instant::now()));
            self.slide.set(slide);
            self.move_content(slide);
            if SetWindowPos(
                self.fade,
                null_mut(),
                bounds.left,
                bounds.top,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                0x0250, // SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW
            ) == 0
            {
                self.stop_fade();
            }
        }
    }

    fn stop_fade(&self) {
        if self.fade_started.replace(None).is_some() {
            unsafe {
                KillTimer(self.window, FADE_TIMER);
                ShowWindow(self.fade, 0);
            }
            if self.slide.replace(0) != 0 {
                self.move_content(0);
            }
        }
    }

    fn move_content(&self, offset: i32) {
        unsafe {
            SetWindowPos(
                self.viewport,
                null_mut(),
                scale(self.dpi.get(), offset),
                0,
                0,
                0,
                0x0015, // SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE
            );
        }
    }

    fn tick_fade(&self) {
        if let Some(start) = self.fade_started.get() {
            let remaining = FADE_DURATION.saturating_sub(start.elapsed());
            let alpha = (90 * remaining.as_millis() / FADE_DURATION.as_millis()) as u8;
            if alpha == 0 || unsafe { SetLayeredWindowAttributes(self.fade, 0, alpha, 2) } == 0 {
                self.stop_fade();
            } else if self.slide.get() != 0 {
                let progress = remaining.as_secs_f64() / FADE_DURATION.as_secs_f64();
                self.move_content((f64::from(self.slide.get()) * progress.powi(3)).round() as i32);
            }
        }
    }

    fn open_versions(&self, tool: Option<&str>, version: Option<&str>) {
        self.open_versions_tab(tool, version, false);
    }

    fn open_versions_tab(&self, tool: Option<&str>, version: Option<&str>, official: bool) {
        self.versions_parent.set(self.page.get());
        self.versions
            .set_back_to_project(self.page.get() == Page::Project);
        self.versions.open(tool, version);
        if official {
            self.versions.select_official();
        }
        let mut offsets = self.page_offsets.get();
        offsets[Page::Versions as usize] = 0;
        self.page_offsets.set(offsets);
        self.show(Page::Versions);
        unsafe { PostMessageW(self.window, WM_COMMAND, versions::AUTO_QUERY.into(), 0) };
        if self.input.keyboard() {
            self.versions.focus_entry();
        } else {
            unsafe { SetFocus(self.viewport) };
        }
    }

    fn activate_control(&self, message: &Message) -> bool {
        let window = message.window;
        if window == self.project.table.window {
            if message.lparam & 0x4000_0000 == 0
                && let Err(error) = self.project.show_details(self.window)
            {
                self.report(error.as_ref());
            }
        } else if unsafe { GetWindowLongPtrW(window, -16) } as u32 & 0xf == BS_OWNERDRAW {
            if message.lparam & 0x4000_0000 == 0 && unsafe { IsWindowEnabled(window) } != 0 {
                unsafe { SendMessageW(window, 0x00f5, 0, 0) }; // BM_CLICK
            }
        } else {
            return false;
        }
        true
    }

    fn status(&self, text: &str, failed: bool) {
        self.failed.set(failed);
        set_text(self.status_text, text);
        unsafe { InvalidateRect(self.status_text, null(), 1) };
    }

    fn report(&self, error: &(dyn std::error::Error + 'static)) {
        let detail = display_error(error);
        self.versions.append_log(&detail);
        self.status(detail.lines().next().unwrap_or(&detail), true);
    }

    fn reload_catalog(&self, show_status: bool) {
        let catalog = Catalog::read();
        let error = catalog.error.clone();
        self.settings
            .set_tool_root(catalog.root.as_deref().is_some_and(|path| path.is_dir()));
        self.home.render(&catalog);
        self.versions.update_catalog(catalog);
        self.layout();
        if let Some(error) = error {
            if show_status {
                self.report(&io::Error::other(error));
            } else {
                self.versions.append_log(&error);
            }
        } else if show_status {
            self.status(
                choose("Local tools are up to date.", "本机工具清单已刷新。"),
                false,
            );
        }
    }

    fn load_project(&self, path: PathBuf) -> bool {
        let loaded = match self.project.load(path) {
            Ok(()) => true,
            Err(error) => {
                self.report(error.as_ref());
                false
            }
        };
        self.layout();
        loaded
    }

    fn reload_project(&self) {
        if let Some(path) = self.project.directory() {
            self.load_project(path);
        }
    }

    fn load_settings(&self) {
        if !self.settings.loaded()
            && self.worker.borrow().is_none()
            && let Err(error) = self.start_work(Operation::Settings(Action::Read))
        {
            self.report(error.as_ref());
        }
    }
    fn start_work(&self, operation: Operation) -> Result<()> {
        if self.worker.borrow().is_some() {
            return Ok(());
        }
        if unsafe { SetTimer(self.window, WORK_TIMER, 100, null_mut()) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        let querying = matches!(operation, Operation::Remote { .. });
        let receiver = match operation.spawn() {
            Ok(receiver) => receiver,
            Err(error) => {
                unsafe { KillTimer(self.window, WORK_TIMER) };
                return Err(error.into());
            }
        };
        self.worker.replace(Some(receiver));
        self.versions.clear_log();
        self.versions.busy(true);
        if querying {
            self.versions.begin_query();
        }
        self.settings.busy(true);
        self.home.busy(true);
        self.project.busy(true);
        self.status(choose("Working…", "正在处理…"), false);
        Ok(())
    }

    fn work_done(&self) {
        self.worker.replace(None);
        unsafe { KillTimer(self.window, WORK_TIMER) };
        self.versions.busy(false);
        self.settings.busy(false);
        self.home.busy(false);
        self.project.busy(false);
    }

    fn poll_work(&self) {
        // Bound each dispatch so pending pointer and paint messages can run promptly.
        for _ in 0..32 {
            let message = {
                let worker = self.worker.borrow();
                let Some(receiver) = worker.as_ref() else {
                    return;
                };
                receiver.try_recv()
            };
            match message {
                Ok(Update::Event(Event::Stage(stage))) => {
                    self.status(&stage, false);
                    self.versions.append_log(&stage);
                }
                Ok(Update::Event(Event::Bytes { done, total })) => {
                    let mib = 1024.0 * 1024.0;
                    let done = done as f64 / mib;
                    let value = match total {
                        Some(total) => format!("{done:.1} / {:.1} MiB", total as f64 / mib),
                        None => format!("{done:.1} MiB"),
                    };
                    self.status(
                        &format!("{} {value}", choose("Downloading…", "正在下载…")),
                        false,
                    );
                }
                Ok(Update::Event(Event::Detail(text) | Event::Warning(text))) => {
                    self.versions.append_log(&text);
                }
                Ok(Update::Confirm(request, answer)) => {
                    let prompt = match request {
                        Confirmation::Replace(path) => replacement_prompt(&path),
                        Confirmation::CachedRelease { version, minutes } => {
                            if crate::chinese() {
                                format!(
                                    "无法刷新官方版本列表。是否安装 {minutes} 分钟前缓存的 {version}？"
                                )
                            } else {
                                format!(
                                    "The official releases could not be refreshed. Install {version}, cached {minutes} minutes ago?"
                                )
                            }
                        }
                    };
                    let approved = super::text_panel::confirm(
                        self.window,
                        choose("Confirm installation", "确认安装"),
                        &prompt,
                        choose("Continue", "继续"),
                        false,
                    )
                    .unwrap_or_else(|error| {
                        self.report(&error);
                        false
                    });
                    let _ = answer.send(approved);
                }
                Ok(Update::Done {
                    result,
                    reload,
                    settings,
                }) => {
                    self.work_done();
                    if let Some(settings) = settings {
                        self.settings.render(settings);
                    }
                    if reload {
                        self.reload_catalog(false);
                        self.reload_project();
                    }
                    match result {
                        Ok(completion) => {
                            if let Some(remote) = completion.remote {
                                self.versions.finish_query(
                                    &remote.tool,
                                    &remote.filter,
                                    remote.exact,
                                    remote.releases,
                                );
                            }
                            self.versions.append_log(&completion.summary);
                            self.status(&completion.summary, false);
                        }
                        Err(error) => {
                            self.versions.fail_query();
                            self.report(&std::io::Error::other(error));
                        }
                    }
                    if self.page.get() == Page::Settings {
                        self.load_settings();
                    }
                    return;
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.work_done();
                    self.versions.fail_query();
                    let error = choose(
                        "The operation stopped unexpectedly. Try again.",
                        "操作意外中断，请重试。",
                    );
                    self.versions.append_log(error);
                    self.status(error, true);
                    return;
                }
            }
        }
    }

    fn command(&self, id: u16, notification: u16) -> Result<()> {
        if self.page.get() == Page::Versions && (200..300).contains(&id) && id != versions::BACK {
            match self.versions.command(id, notification)? {
                Request::None => {}
                Request::Work(operation) => self.start_work(operation)?,
            }
            if notification == 0 {
                self.layout();
            }
            return Ok(());
        }
        if id == project_page::VERSION && notification == 1 && self.page.get() == Page::Project {
            self.project.update_actions();
            return Ok(());
        }
        if notification != 0 {
            return Ok(());
        }
        if self.page.get() == Page::Home
            && let Some(tool) = self.home.tool_for_command(id)
        {
            self.home.select_card(id);
            self.open_versions(Some(&tool), None);
            return Ok(());
        }
        match id {
            NAV_HOME => self.show(Page::Home),
            NAV_PROJECT => self.show(Page::Project),
            NAV_SETTINGS => self.show(Page::Settings),
            LOG => self.versions.show_log()?,
            home::INSTALL => {
                if let Some(tool) = self.home.choose_install(self.window)? {
                    self.open_versions_tab(Some(&tool), None, true);
                }
            }
            home::REFRESH => self.reload_catalog(true),
            versions::BACK => {
                let page = self.versions_parent.get();
                self.show(page);
                let table = if page == Page::Project {
                    self.project.table.window
                } else {
                    self.home.last_card()
                };
                let target = if !table.is_null() && unsafe { IsWindowVisible(table) } != 0 {
                    table
                } else {
                    self.navigation[usize::from(page == Page::Project)]
                };
                unsafe {
                    SetFocus(if self.input.keyboard() {
                        target
                    } else {
                        self.viewport
                    })
                };
            }
            project_page::OPEN | project_page::RECENT => {
                let folder = if id == project_page::OPEN {
                    self.project.choose_directory(self.window)?
                } else {
                    self.project.choose_recent(self.window)?
                };
                if let Some(folder) = folder
                    && self.load_project(folder)
                {
                    self.status(choose("Project loaded.", "项目已加载。"), false);
                }
            }
            project_page::REFRESH => {
                if let Some(path) = self.project.directory()
                    && self.load_project(path)
                {
                    self.status(choose("Project refreshed.", "项目已刷新。"), false);
                }
            }
            project_page::COMPLETE => {
                if self.project.can_complete()
                    && let Some(path) = self.project.directory()
                {
                    unsafe { SetFocus(self.project.table.window) };
                    self.start_work(Operation::InstallProject(path))?;
                }
            }
            project_page::INSTALL => {
                if let Some((tool, version)) = self.project.install_request() {
                    self.open_versions(Some(&tool), Some(&version));
                }
            }
            project_page::SAVE | project_page::REMOVE => {
                let result = self.project.save(id == project_page::REMOVE);
                if result.is_err() {
                    self.project.set_notice(choose(
                        "Could not save the change. See operation log.",
                        "未能保存更改。可查看操作日志。",
                    ));
                }
                if let Some(summary) = result? {
                    self.versions.append_log(&summary);
                    if let Some(path) = self.project.directory()
                        && self.load_project(path)
                    {
                        self.project.set_notice(&summary);
                        self.status(&summary, false);
                    }
                }
            }
            project_page::DETAILS if self.page.get() == Page::Project => {
                self.project.show_details(self.window)?
            }
            settings_page::RULES => {
                if self.worker.borrow().is_none() && self.versions.edit_rules()? {
                    self.reload_catalog(false);
                    self.reload_project();
                    self.status(
                        choose(
                            "Tool rules saved. Refresh shims to apply changes.",
                            "工具规则已保存。刷新工具启动器以应用变更。",
                        ),
                        false,
                    );
                }
            }
            settings_page::SHIMS => self.start_work(Operation::RefreshShims)?,
            _ if self.page.get() == Page::Settings => {
                if let Some(action) = self.settings.command(id) {
                    self.start_work(Operation::Settings(action))?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn button_style(&self, id: u16) -> ButtonStyle {
        let page = self.page.get();
        if let Some(style) = self.versions.button_style(id) {
            return style;
        }
        match id {
            NAV_HOME => {
                ButtonStyle::Navigation(matches!(page, Page::Home | Page::Versions), NavIcon::Tools)
            }
            NAV_PROJECT => ButtonStyle::Navigation(page == Page::Project, NavIcon::Folder),
            NAV_SETTINGS => ButtonStyle::Navigation(page == Page::Settings, NavIcon::Settings),
            versions::INSTALLED => ButtonStyle::Tab(!self.versions.official_tab()),
            versions::OFFICIAL => ButtonStyle::Tab(self.versions.official_tab()),
            project_page::DETAILS => ButtonStyle::RowAction,
            settings_page::AUTO | settings_page::CACHE => {
                ButtonStyle::Switch(self.settings.switch_on(id))
            }
            LOG | home::REFRESH | versions::BACK | settings_page::REFRESH => ButtonStyle::Ghost,
            home::INSTALL | project_page::OPEN | project_page::SAVE | versions::INSTALL => {
                ButtonStyle::Primary
            }
            _ => ButtonStyle::Secondary,
        }
    }

    fn paint_settings(&self, dc: Handle) {
        let dpi = self.dpi.get();
        let offset = self.scroll.get();
        let (width, _) = client(self.viewport, dpi);
        for (start, end) in [(61, 242), (250, 445)] {
            let area = Rect {
                left: scale(dpi, 22),
                top: scale(dpi, start - offset),
                right: scale(dpi, width - 22),
                bottom: scale(dpi, end - offset),
            };
            rounded_fill(dc, area, color(229, 226, 220), scale(dpi, 17));
            rounded_fill(dc, area.inset(1), color(255, 255, 255), scale(dpi, 16));
        }
    }

    fn paint_shell(&self, dc: Handle) {
        paint_background(self.window, dc, self.brush(false));
        if self.contrast.get() {
            return;
        }
        let dpi = self.dpi.get();
        let (width, height) = client(self.window, dpi);
        let s = |value| scale(dpi, value);
        let line = unsafe { CreateSolidBrush(color(229, 226, 220)) };
        for (top, bottom) in [(0, 44), (height - 30, height)] {
            let area = Rect {
                left: 0,
                top: s(top),
                right: s(width),
                bottom: s(bottom),
            };
            unsafe {
                FillRect(dc, &area, self.surfaces.content);
            }
            let rule = Rect {
                top: s(if top == 0 { bottom } else { top }),
                bottom: s(if top == 0 { bottom } else { top }) + 1,
                ..area
            };
            unsafe {
                FillRect(dc, &rule, line);
            }
        }
        unsafe {
            DeleteObject(line);
        }
        let brand = Rect {
            left: s(14),
            top: s(10),
            right: s(40),
            bottom: s(35),
        };
        rounded_fill(dc, brand, color(194, 65, 36), s(9));
        rounded_fill(dc, brand.inset(s(6)), color(255, 255, 255), s(4));
        rounded_fill(dc, brand.inset(s(8)), color(194, 65, 36), s(3));
        let dot = Rect {
            left: s(11),
            top: s(height - 17),
            right: s(17),
            bottom: s(height - 11),
        };
        rounded_fill(dc, dot, color(67, 132, 102), s(6));
    }

    fn brush(&self, content: bool) -> Handle {
        if self.contrast.get() {
            unsafe { GetSysColorBrush(5) }
        } else if content {
            self.surfaces.content
        } else {
            self.surfaces.shell
        }
    }
}
pub(super) fn tool_label(name: &str) -> &str {
    match name {
        "java" => "Java",
        "node" => "Node.js",
        "python" => "Python",
        "go" => "Go",
        _ => name,
    }
}

pub(super) fn reset(window: Handle, message: u32) {
    unsafe { SendMessageW(window, message, 0, 0) };
}

pub(super) fn add(window: Handle, message: u32, value: &str) {
    unsafe { SendMessageW(window, message, 0, wide(value).as_ptr() as isize) };
}

pub(super) fn select(window: Handle, message: u32, index: Option<usize>) {
    unsafe { SendMessageW(window, message, index.unwrap_or(usize::MAX), 0) };
}

pub(super) fn selected(window: Handle, message: u32) -> Option<usize> {
    let index = unsafe { SendMessageW(window, message, 0, 0) };
    usize::try_from(index).ok()
}

pub(super) fn enabled(window: Handle, enabled: bool) {
    unsafe { EnableWindow(window, i32::from(enabled)) };
}

unsafe extern "system" fn frame_dispatch(
    window: Handle,
    msg: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    if msg == WM_ERASEBKGND {
        let owner = unsafe { GetParent(window) };
        if let Some(app) =
            unsafe { (GetWindowLongPtrW(owner, GWLP_USERDATA) as *const App).as_ref() }
        {
            paint_background(window, wparam as Handle, app.brush(true));
            return 1;
        }
    }
    unsafe { DefWindowProcW(window, msg, wparam, lparam) }
}

unsafe extern "system" fn viewport_dispatch(
    window: Handle,
    msg: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    unsafe {
        let parent = GetParent(GetParent(window));
        match msg {
            WM_COMMAND | WM_NOTIFY | WM_DRAWITEM | WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC
            | WM_VSCROLL | WM_MOUSEWHEEL => SendMessageW(parent, msg, wparam, lparam),
            WM_ERASEBKGND => {
                let app = (GetWindowLongPtrW(parent, GWLP_USERDATA) as *const App).as_ref();
                if let Some(app) = app {
                    paint_background(window, wparam as Handle, app.brush(true));
                    if app.page.get() == Page::Settings && !app.contrast.get() {
                        app.paint_settings(wparam as Handle);
                    }
                    return 1;
                }
                DefWindowProcW(window, msg, wparam, lparam)
            }
            _ => DefWindowProcW(window, msg, wparam, lparam),
        }
    }
}

fn paint_background(window: Handle, dc: Handle, brush: Handle) {
    let mut area = Rect::default();
    unsafe {
        GetClientRect(window, &mut area);
        FillRect(dc, &area, brush);
    }
}

unsafe extern "system" fn dispatch(
    window: Handle,
    msg: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    let app = unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const App).as_ref() };
    if let Some(app) = app {
        match msg {
            WM_SIZE => {
                app.stop_fade();
                app.layout();
            }
            WM_MOVE => app.stop_fade(),
            WM_GETMINMAXINFO => {
                let limits = unsafe { &mut *(lparam as *mut MinMaxInfo) };
                let (work, _) = work_area();
                limits.min_track_size = Point {
                    x: scale(app.dpi.get(), 575).min(work.right - work.left),
                    y: scale(app.dpi.get(), 410).min(work.bottom - work.top),
                };
            }
            WM_DPICHANGED => {
                app.set_dpi((wparam as u16) as u32);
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
                    );
                }
                app.layout();
            }
            WM_ERASEBKGND => {
                app.paint_shell(wparam as Handle);
                return 1;
            }
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
                app.stop_fade();
                app.contrast.set(high_contrast());
                for control in [
                    window,
                    app.viewport,
                    app.brand,
                    app.title,
                    app.status_text,
                    app.log,
                ]
                .into_iter()
                .chain(app.navigation)
                .chain([app.project.table.action])
                .chain(app.home.controls())
                .chain(app.project.controls())
                .chain(app.versions.controls())
                .chain(app.settings.controls())
                {
                    unsafe { InvalidateRect(control, null(), 1) };
                }
            }
            WM_CTLCOLOREDIT => unsafe {
                let dc = wparam as Handle;
                SetTextColor(
                    dc,
                    if app.contrast.get() {
                        GetSysColor(8)
                    } else {
                        color(40, 40, 35)
                    },
                );
                SetBkColor(
                    dc,
                    if app.contrast.get() {
                        GetSysColor(5)
                    } else {
                        color(255, 255, 255)
                    },
                );
                return app.brush(true) as isize;
            },
            WM_CTLCOLORSTATIC => {
                let control = lparam as Handle;
                let foreground = if app.contrast.get() {
                    unsafe { GetSysColor(8) }
                } else if control == app.status_text && app.failed.get() {
                    color(157, 45, 31)
                } else if control == app.status_text {
                    color(104, 102, 95)
                } else {
                    color(40, 40, 35)
                };
                unsafe {
                    SetTextColor(wparam as Handle, foreground);
                    SetBkMode(wparam as Handle, 1);
                    return if control == app.brand || control == app.status_text {
                        app.brush(true)
                    } else if app.page.get() == Page::Settings
                        && app.settings.controls().any(|item| item == control)
                        && !app.contrast.get()
                    {
                        app.surfaces.panel
                    } else {
                        app.brush(GetParent(control) == app.viewport)
                    } as isize;
                }
            }
            WM_DRAWITEM => {
                let item = unsafe { &*(lparam as *const DrawItem) };
                if app
                    .home
                    .draw(item, app.contrast.get(), app.dpi.get(), &app.input)
                    || app
                        .project
                        .draw(item, app.dpi.get(), app.contrast.get(), &app.input)
                    || app.versions.draw(
                        item,
                        app.fonts.borrow().regular,
                        app.contrast.get(),
                        app.dpi.get(),
                        &app.input,
                    )
                {
                    return 1;
                }
                if item.control_id == project_page::TABLE as u32 {
                    let table = &app.project.table;
                    table.draw(
                        item,
                        app.fonts.borrow().regular,
                        app.contrast.get(),
                        app.dpi.get(),
                        &app.input,
                    );
                    return 1;
                }
                draw_button(
                    item,
                    app.fonts.borrow().regular,
                    app.button_style(item.control_id as u16),
                    app.contrast.get(),
                    app.dpi.get(),
                    &app.input,
                );
                return 1;
            }
            WM_NOTIFY => {
                let notice = unsafe { &*(lparam as *const Notification) };
                match (notice.id as u16, notice.code) {
                    (project_page::TABLE, table::DOUBLE_CLICK)
                        if app.page.get() == Page::Project =>
                    {
                        let item = unsafe { &*(lparam as *const ItemNotice) };
                        if item.item >= 0 {
                            unsafe {
                                PostMessageW(window, WM_COMMAND, project_page::DETAILS as usize, 0)
                            };
                        }
                    }
                    (project_page::TABLE, table::END_SCROLL) => app.project.table.sync_action(),
                    (project_page::TABLE, table::ITEM_CHANGED)
                        if !app.project.table.updating.get() =>
                    {
                        let change = unsafe { &*(lparam as *const ItemNotice) };
                        if (change.new_state ^ change.old_state) & 2 != 0 {
                            app.project.update_selection();
                            app.project.table.sync_action();
                        }
                    }
                    _ => {}
                }
            }
            WM_COMMAND => {
                if let Err(error) = app.command(wparam as u16, (wparam >> 16) as u16) {
                    app.report(error.as_ref());
                }
                return 0;
            }
            WM_VSCROLL if lparam == 0 => {
                app.scroll_command(wparam as u16);
                return 0;
            }
            WM_MOUSEWHEEL if app.scroll_limit.get() > 0 => {
                let delta = (wparam >> 16) as i16 as i32;
                app.scroll_to(app.scroll.get() - 48 * delta / 120);
                return 0;
            }
            WM_TIMER if wparam == WORK_TIMER => {
                app.poll_work();
                return 0;
            }
            WM_TIMER if wparam == FADE_TIMER => {
                app.tick_fade();
                return 0;
            }
            WM_CLOSE if app.worker.borrow().is_some() => {
                app.status(
                    choose(
                        "An operation is running. Close Cart after it finishes.",
                        "操作正在进行，完成后可关闭 Cart。",
                    ),
                    false,
                );
                return 0;
            }
            WM_DESTROY => {
                app.stop_fade();
                unsafe { PostQuitMessage(0) };
                return 0;
            }
            _ => {}
        }
    }
    unsafe { DefWindowProcW(window, msg, wparam, lparam) }
}

pub fn run() -> ExitCode {
    match run_window() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            message(null_mut(), "Cart", &display_error(error.as_ref()), 0x0010);
            ExitCode::FAILURE
        }
    }
}

fn run_window() -> Result<()> {
    prepare();
    let _com = Com::initialize()?;
    table::initialize()?;
    home::register_picker()?;
    project_page::register_picker()?;
    // COLOR_WINDOW + 1 lets Windows supply a brush during initial creation.
    register(CLASS, 6usize as Handle, dispatch)?;
    register(CONTENT_FRAME, 6usize as Handle, frame_dispatch)?;
    register(VIEWPORT, 6usize as Handle, viewport_dispatch)?;
    register(FADE, 6usize as Handle, DefWindowProcW)?;
    super::text_panel::register_panel()?;
    let window = open_window(
        CLASS,
        "Cart",
        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        null_mut(),
        900,
        590,
    )?;
    let mut app = match App::new(window) {
        Ok(app) => Box::new(app),
        Err(error) => {
            unsafe { DestroyWindow(window) };
            return Err(error.into());
        }
    };
    unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, (&mut *app as *mut App) as isize) };
    app.set_dpi(app.dpi.get());
    app.show(Page::Home);
    app.reload_catalog(true);
    if let Some(directory) = std::env::args_os().nth(1) {
        app.show(Page::Project);
        match std::path::absolute(PathBuf::from(directory)) {
            Ok(path) => {
                app.load_project(path);
            }
            Err(error) => app.report(&error),
        }
    }
    unsafe {
        ShowWindow(window, 5);
        SendMessageW(window, 0x0127, 0x10001, 0); // Hide native keyboard cues until keyboard use.
        UpdateWindow(window);
        SetFocus(app.navigation[if app.page.get() == Page::Home { 0 } else { 1 }]);
    }
    let mut event = Message::default();
    loop {
        match unsafe { GetMessageW(&mut event, null_mut(), 0, 0) } {
            -1 => {
                let error = io::Error::last_os_error();
                unsafe { DestroyWindow(window) };
                return Err(error.into());
            }
            0 => break,
            _ => {
                let ours = event.window == window || unsafe { IsChild(window, event.window) } != 0;
                if ours {
                    app.input.input(window, &event);
                    if matches!(event.message, WM_MOUSEMOVE | WM_MOUSELEAVE) {
                        {
                            let table = &app.project.table;
                            if event.message == WM_MOUSEMOVE {
                                if event.window == table.window {
                                    table.hover(table.hit(event.lparam));
                                } else if event.window != table.action {
                                    table.hover(None);
                                }
                            } else if event.window == table.window {
                                table.hover(None);
                            }
                        }
                    }
                }
                let keyboard = ours && event.message == WM_KEYDOWN;
                let table = [&app.project.table]
                    .into_iter()
                    .find(|table| table.window == event.window);
                let wheel = table
                    .filter(|_| event.message == WM_MOUSEWHEEL)
                    .map(|table| {
                        (
                            table,
                            table.top(),
                            app.scroll.get(),
                            (event.wparam >> 16) as i16 as i32,
                        )
                    });
                let scroll = table.is_some()
                    && matches!(event.message, WM_VSCROLL | WM_MOUSEWHEEL | WM_KEYDOWN);
                if keyboard && event.wparam == 13 && app.activate_control(&event) {
                    continue;
                }
                if !ours || unsafe { IsDialogMessageW(window, &mut event) } == 0 {
                    unsafe {
                        TranslateMessage(&event);
                        DispatchMessageW(&event);
                    }
                }
                if let Some((table, before, viewport, delta)) = wheel {
                    table.hover(None);
                    if before == table.top() && viewport == app.scroll.get() {
                        app.scroll_to(viewport - 48 * delta / 120);
                    }
                }
                if scroll && let Some(table) = table {
                    table.sync_action();
                }
                if keyboard {
                    app.reveal_focus();
                }
            }
        }
    }
    Ok(())
}
