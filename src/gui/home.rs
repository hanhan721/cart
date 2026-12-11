mod art;
mod picker;

use super::core::{Catalog, ToolStatus};
use super::native::*;
use super::window::{button, enabled, tool_label};
use crate::messages::choose;
use std::cell::{Cell, RefCell};
use std::io;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

pub const INSTALL: u16 = 402;
pub const REFRESH: u16 = 403;
pub(super) use picker::register_picker;
const FIRST_CARD: u16 = 1000;
const CARD_GAP: i32 = 14;
const CARD_HEIGHT: i32 = 171;
const COMPACT_HEIGHT: i32 = 118;
const TOP: i32 = 93;
const COMPACT_TOP: i32 = 64;
const HOVER_TIMER: usize = 7;
const HOVER_DURATION: Duration = Duration::from_millis(150);

#[derive(Clone, Copy)]
struct Hover {
    from: f32,
    to: f32,
    start: Instant,
}

impl Hover {
    fn progress(self, now: Instant) -> f32 {
        (now.duration_since(self.start).as_secs_f32() / HOVER_DURATION.as_secs_f32()).min(1.0)
    }

    fn value(self, progress: f32) -> f32 {
        self.from + (self.to - self.from) * (1.0 - (1.0 - progress).powi(3))
    }
}

unsafe extern "system" fn repaint_hover(window: Handle, _: u32, timer: usize, _: u32) {
    unsafe {
        KillTimer(window, timer);
        InvalidateRect(window, null(), 0);
    }
}

struct Card {
    window: Handle,
    key: String,
    global: String,
    status: ToolStatus,
    has_global: bool,
    count: usize,
    hover: Cell<Hover>,
}

struct CardFonts {
    dpi: u32,
    name: Handle,
    version: Handle,
    compact_name: Handle,
    caption: Handle,
}

impl CardFonts {
    fn new(dpi: u32) -> Self {
        Self {
            dpi,
            name: font(dpi, 26, 680),
            version: font(dpi, 22, 650),
            compact_name: font(dpi, 20, 650),
            caption: font(dpi, 13, 400),
        }
    }
}

impl Drop for CardFonts {
    fn drop(&mut self) {
        for handle in [self.name, self.version, self.compact_name, self.caption] {
            unsafe { DeleteObject(handle) };
        }
    }
}

pub struct Home {
    parent: Handle,
    install: Handle,
    refresh: Handle,
    summary: Handle,
    cards: RefCell<Vec<Card>>,
    last: RefCell<Option<String>>,
    fonts: RefCell<CardFonts>,
    visible: Cell<bool>,
}

impl Home {
    pub fn new(parent: Handle) -> io::Result<Self> {
        Ok(Self {
            parent,
            install: button(parent, INSTALL, choose("Install a version", "安装版本"))?,
            refresh: button(parent, REFRESH, choose("Refresh", "刷新"))?,
            summary: control(parent, 0, "STATIC", "", 0x4000, 0)?,
            cards: RefCell::new(Vec::new()),
            last: RefCell::new(None),
            fonts: RefCell::new(CardFonts::new(96)),
            visible: Cell::new(true),
        })
    }

    pub fn controls(&self) -> impl Iterator<Item = Handle> {
        let mut controls = vec![self.install, self.refresh, self.summary];
        controls.extend(self.cards.borrow().iter().map(|card| card.window));
        controls.into_iter()
    }

    pub fn show(&self, visible: bool) {
        self.visible.set(visible);
        for control in self.controls() {
            unsafe { ShowWindow(control, if visible { 5 } else { 0 }) };
        }
    }

    pub fn height(&self, available_height: i32) -> i32 {
        let rows = self.cards.borrow().len().div_ceil(2) as i32;
        let (top, card, gap) = dimensions(available_height, rows);
        available_height.max(top + rows * card + (rows - 1).max(0) * gap + 5)
    }

    pub fn layout(&self, width: i32, height: i32, dpi: u32, offset: i32) {
        if self.fonts.borrow().dpi != dpi {
            self.fonts.replace(CardFonts::new(dpi));
        }
        let (_, available_height) = client(self.parent, dpi);
        let cards = self.cards.borrow();
        let (top, card_height, gap) =
            dimensions(available_height.min(height), cards.len().div_ceil(2) as i32);
        let short = available_height < 290;
        let compact = top <= COMPACT_TOP;
        let pad = if width < 620 { 13 } else { 22 };
        let right = width - pad;
        let install = action_width(self.install, dpi, 104);
        let refresh = 35;
        let actions_y = if short { 14 } else { 22 };
        place(
            self.install,
            dpi,
            right - install,
            actions_y - offset,
            install,
            37,
        );
        place(
            self.refresh,
            dpi,
            right - install - refresh - 8,
            actions_y - offset,
            refresh,
            37,
        );
        let summary_y = if compact { 46 } else { 60 };
        place(
            self.summary,
            dpi,
            pad,
            if short { -35 } else { summary_y - offset },
            width - 2 * pad - 160 * i32::from(compact),
            if compact { 17 } else { 22 },
        );
        let card_width = (width - 2 * pad - gap) / 2;
        for (index, card) in cards.iter().enumerate() {
            let x = pad + (index as i32 % 2) * (card_width + gap);
            let y = top + (index as i32 / 2) * (card_height + gap) - offset;
            place(card.window, dpi, x, y, card_width, card_height);
        }
    }

    pub fn tool_for_command(&self, id: u16) -> Option<String> {
        self.cards
            .borrow()
            .get(usize::from(id.checked_sub(FIRST_CARD)?))
            .map(|card| card.key.clone())
    }

    pub fn select_card(&self, id: u16) {
        *self.last.borrow_mut() = self.tool_for_command(id);
    }

    pub fn last_card(&self) -> Handle {
        let cards = self.cards.borrow();
        let last = self.last.borrow();
        cards
            .iter()
            .find(|card| last.as_deref() == Some(card.key.as_str()))
            .map_or(self.install, |card| card.window)
    }

    pub fn choose_install(&self, owner: Handle) -> io::Result<Option<String>> {
        let tools = self
            .cards
            .borrow()
            .iter()
            .map(|card| (card.key.clone(), card.count))
            .collect();
        let selected = picker::choose_tool(owner, tools)?;
        if selected.is_some() {
            self.last.replace(None);
        }
        Ok(selected)
    }

    pub fn render(&self, catalog: &Catalog) {
        let mut tools = catalog.tool_names();
        tools.sort_by_key(|key| match key.as_str() {
            "java" => 0,
            "node" => 1,
            "go" => 2,
            "python" => 3,
            _ => 4,
        });

        // Create the controls before replacing the old data. Windows may repaint
        // synchronously as a control changes visibility or caption.
        let previous = std::mem::take(&mut *self.cards.borrow_mut());
        let mut handles: Vec<_> = previous.into_iter().map(|card| card.window).collect();
        let mut error = None;
        while handles.len() < tools.len() {
            let Some(id) = u16::try_from(handles.len())
                .ok()
                .and_then(|n| FIRST_CARD.checked_add(n))
            else {
                break;
            };
            match button(self.parent, id, "") {
                Ok(window) => handles.push(window),
                Err(cause) => {
                    error = Some(cause.to_string());
                    break;
                }
            }
        }
        while handles.len() > tools.len() {
            if let Some(window) = handles.pop() {
                unsafe { DestroyWindow(window) };
            }
        }
        let cards: Vec<_> = tools
            .into_iter()
            .zip(handles)
            .map(|(key, window)| {
                let global = catalog.global_version(&key);
                let status = catalog.status(&key, global.map(|(_, available)| available));
                let count = catalog.local_versions(&key).len();
                let version = match global {
                    Some((version, _)) => version,
                    None if !catalog.globals_loaded => choose("Unknown", "未知"),
                    None if status == ToolStatus::NotInstalled => {
                        choose("Not installed", "尚未安装")
                    }
                    None => choose("No global version", "未设全局版本"),
                };
                Card {
                    window,
                    global: version.to_owned(),
                    status,
                    has_global: global.is_some(),
                    count,
                    key,
                    hover: Cell::new(Hover {
                        from: 0.0,
                        to: 0.0,
                        start: Instant::now(),
                    }),
                }
            })
            .collect();
        let installed = cards.iter().filter(|card| card.count != 0).count();
        let summary = error
            .or_else(|| {
                catalog
                    .error
                    .as_ref()
                    .and_then(|error| error.lines().next().map(str::to_owned))
            })
            .unwrap_or_else(|| {
                let remaining = cards.len() - installed;
                if crate::chinese() {
                    format!("{installed} 个已安装 · {remaining} 个未安装")
                } else {
                    format!("{installed} installed · {remaining} not installed")
                }
            });
        let captions: Vec<_> = cards
            .iter()
            .map(|card| {
                let global = if card.has_global {
                    choose("Global version", "全局版本")
                } else {
                    ""
                };
                (
                    card.window,
                    format!(
                        "{}，{global} {}，{}",
                        tool_label(&card.key),
                        card.global,
                        card.footer()
                    ),
                )
            })
            .collect();
        self.cards.replace(cards);
        set_text(self.summary, summary);
        for (window, caption) in captions {
            set_text(window, caption);
            unsafe { ShowWindow(window, if self.visible.get() { 5 } else { 0 }) };
        }
    }

    pub fn busy(&self, busy: bool) {
        enabled(self.refresh, !busy);
    }

    pub fn draw(&self, item: &DrawItem, contrast: bool, dpi: u32, input: &Interaction) -> bool {
        if item.control_id == u32::from(REFRESH) {
            let hovered = input.hovered(item.window);
            let pressed = item.state & 1 != 0;
            let disabled = item.state & 4 != 0;
            let active = !disabled && (hovered || pressed);
            let (canvas, fill, ink) = if contrast {
                unsafe {
                    (
                        GetSysColor(5),
                        GetSysColor(if active { 13 } else { 5 }),
                        GetSysColor(if disabled {
                            17
                        } else if active {
                            14
                        } else {
                            8
                        }),
                    )
                }
            } else {
                (
                    color(252, 251, 248),
                    if active {
                        color(236, 231, 223)
                    } else {
                        color(245, 243, 239)
                    },
                    if disabled {
                        color(147, 139, 130)
                    } else {
                        color(70, 69, 63)
                    },
                )
            };
            paint_rect(item.dc, item.area, canvas);
            rounded_fill(item.dc, item.area, fill, scale(dpi, 34));
            draw_text(
                item.dc,
                item.area,
                self.fonts.borrow().compact_name,
                ink,
                "⟳",
                true,
            );
            if item.state & 0x10 != 0 && input.keyboard() {
                focus_outline(item.dc, item.area, dpi, Some(ink));
            }
            return true;
        }
        let Ok(id) = u16::try_from(item.control_id) else {
            return false;
        };
        let Some(index) = id.checked_sub(FIRST_CARD) else {
            return false;
        };
        let cards = self.cards.borrow();
        let Some(card) = cards
            .get(usize::from(index))
            .filter(|card| card.window == item.window)
        else {
            return false;
        };
        let fonts = self.fonts.borrow();
        card.draw(item, dpi, contrast, input, &fonts);
        true
    }
}

fn dimensions(available_height: i32, rows: i32) -> (i32, i32, i32) {
    if available_height < 290 {
        (54, 92, 7)
    } else if available_height < TOP + rows.min(2) * (CARD_HEIGHT + CARD_GAP) {
        (COMPACT_TOP, COMPACT_HEIGHT, 10)
    } else {
        (TOP, CARD_HEIGHT, CARD_GAP)
    }
}

pub(super) fn draw_tool_art(dc: Handle, area: Rect, tool: &str) -> bool {
    art::draw(dc, area, tool)
}

pub(super) fn tool_colors(tool: &str) -> (u32, u32) {
    match tool {
        "java" => (color(249, 232, 217), color(78, 48, 36)),
        "node" => (color(232, 238, 223), color(44, 68, 46)),
        "go" => (color(228, 238, 241), color(37, 68, 80)),
        "python" => (color(247, 239, 217), color(83, 68, 36)),
        _ => (color(239, 234, 226), color(70, 63, 53)),
    }
}

fn source(name: &str) -> &str {
    match name {
        "java" => "Eclipse Temurin JDK",
        "node" => choose("Official Node.js releases", "Node.js 官方发行版"),
        "go" => choose("Official Go toolchain", "Go 官方工具链"),
        "python" => "Python.org · CPython",
        _ => choose("Custom tool", "自定义工具"),
    }
}

impl Card {
    fn hover_activity(&self, item: &DrawItem, hovered: bool, animate: bool) -> f32 {
        let target = if hovered { 1.0 } else { 0.0 };
        let now = Instant::now();
        if !animate {
            self.hover.set(Hover {
                from: target,
                to: target,
                start: now,
            });
            return target;
        }
        let mut current = self.hover.get();
        if current.to != target {
            current = Hover {
                from: current.value(current.progress(now)),
                to: target,
                start: now,
            };
            self.hover.set(current);
        }
        let progress = current.progress(now);
        if progress < 1.0 && current.from != current.to {
            unsafe { SetTimer(item.window, HOVER_TIMER, 16, repaint_hover as Handle) };
        }
        current.value(progress)
    }

    fn footer(&self) -> String {
        match self.status {
            ToolStatus::Damaged => choose("Installation issue", "安装异常").to_owned(),
            ToolStatus::Unknown => {
                choose("Local inventory unavailable", "本机清单不可用").to_owned()
            }
            _ if self.count == 0 => {
                choose("Browse available versions", "查看可安装版本").to_owned()
            }
            _ if crate::chinese() => format!("已安装 {} 个版本", self.count),
            _ if self.count == 1 => "1 version installed".to_owned(),
            _ => format!("{} versions installed", self.count),
        }
    }

    fn draw(
        &self,
        item: &DrawItem,
        dpi: u32,
        contrast: bool,
        input: &Interaction,
        fonts: &CardFonts,
    ) {
        let sc = |n| scale(dpi, n);
        let hovered = input.hovered(item.window);
        let pressed = item.state & 1 != 0;
        let hover =
            self.hover_activity(item, hovered && !pressed, !contrast && animations_enabled());
        let tint = (hover * 100.0).round() as u32;
        let (wash, ink) = tool_colors(&self.key);
        let (canvas, border, wash, footer, ink, arrow, arrow_ink) = if contrast {
            let (background, text, active, active_text) = unsafe {
                (
                    GetSysColor(5),
                    GetSysColor(8),
                    GetSysColor(13),
                    GetSysColor(14),
                )
            };
            let (wash, ink) = if hovered || pressed {
                (active, active_text)
            } else {
                (background, text)
            };
            (background, text, wash, wash, ink, wash, ink)
        } else {
            let background = color(252, 251, 248);
            let border = if pressed {
                ink
            } else {
                mix(wash, ink, 88 - tint * 30 / 100)
            };
            let wash = if pressed { mix(wash, ink, 88) } else { wash };
            let (arrow, arrow_ink) = if pressed {
                (ink, color(255, 255, 255))
            } else {
                (mix(ink, wash, tint), mix(color(255, 255, 255), ink, tint))
            };
            (
                background,
                border,
                wash,
                mix(color(255, 255, 255), wash, 82),
                ink,
                arrow,
                arrow_ink,
            )
        };
        paint_rect(item.dc, item.area, canvas);
        let outer = item.area.inset(if pressed { sc(2) } else { 0 });
        let radius = sc(if outer.bottom - outer.top < sc(145) {
            24
        } else {
            33
        });
        rounded_fill(item.dc, outer, border, radius);
        let card = outer.inset(sc(1));
        let width = card.right - card.left;
        let height = card.bottom - card.top;
        let compact = height < sc(145);
        let short = height < sc(100);
        let footer_h = sc(if short {
            25
        } else if compact {
            30
        } else {
            40
        });
        let footer_top = card.bottom - footer_h;
        rounded_fill(item.dc, card, footer, radius);
        rounded_fill(
            item.dc,
            Rect {
                bottom: footer_top,
                ..card
            },
            wash,
            radius,
        );
        paint_rect(
            item.dc,
            Rect {
                top: footer_top - radius / 2 - sc(1),
                bottom: footer_top,
                ..card
            },
            wash,
        );
        paint_rect(
            item.dc,
            Rect {
                top: footer_top,
                bottom: footer_top + sc(1),
                ..card
            },
            border,
        );
        let art_size = (width * 34 / 100).min(height - footer_h - sc(9));
        let art_left = card.right - art_size - sc(8);
        let art_top =
            card.top + (height - footer_h - art_size) / 2 - (sc(3) as f32 * hover).round() as i32;
        let art = Rect {
            left: art_left,
            top: art_top,
            right: art_left + art_size,
            bottom: art_top + art_size,
        };
        if !contrast {
            draw_tool_art(item.dc, art, &self.key);
        }
        let x = card.left + sc(if compact { 13 } else { 17 });
        let right = if contrast {
            card.right - sc(13)
        } else {
            art_left - sc(3)
        };
        let area = |y, h| Rect {
            left: x,
            right,
            top: card.top + sc(y),
            bottom: card.top + sc(y + h),
        };
        let large = if compact {
            fonts.compact_name
        } else {
            fonts.name
        };
        draw_text(
            item.dc,
            area(
                if short {
                    4
                } else if compact {
                    9
                } else {
                    16
                },
                33,
            ),
            large,
            ink,
            tool_label(&self.key),
            false,
        );
        if !compact {
            draw_text(
                item.dc,
                area(50, 25),
                fonts.caption,
                ink,
                source(&self.key),
                false,
            );
        }
        let global_y = if short {
            33
        } else if compact {
            43
        } else {
            80
        };
        draw_text(
            item.dc,
            area(global_y, 25),
            if self.has_global && !compact {
                fonts.version
            } else if self.has_global {
                fonts.compact_name
            } else {
                fonts.caption
            },
            ink,
            &self.global,
            false,
        );
        if self.has_global && !compact {
            let hint = if self.status == ToolStatus::GlobalUnavailable {
                choose("Global version unavailable", "全局版本不可用")
            } else {
                choose("Account global version", "账户全局版本")
            };
            draw_text(
                item.dc,
                area(global_y + 25, 20),
                fonts.caption,
                ink,
                hint,
                false,
            );
        }
        let arrow_size = sc(if compact { 21 } else { 27 });
        let arrow_left = card.right - arrow_size - sc(11);
        let arrow_top = footer_top + (footer_h - arrow_size) / 2;
        let arrow_area = Rect {
            left: arrow_left,
            top: arrow_top,
            right: arrow_left + arrow_size,
            bottom: arrow_top + arrow_size,
        };
        rounded_fill(item.dc, arrow_area, arrow, arrow_size);
        draw_text(item.dc, arrow_area, fonts.caption, arrow_ink, "→", true);
        draw_text(
            item.dc,
            Rect {
                left: x,
                top: footer_top + 1,
                right: arrow_left - sc(4),
                bottom: card.bottom,
            },
            fonts.caption,
            ink,
            &self.footer(),
            false,
        );
        if input.keyboard() && item.state & 0x10 != 0 {
            focus_outline(item.dc, card, dpi, Some(ink));
        }
    }
}

fn mix(first: u32, second: u32, weight: u32) -> u32 {
    [0, 8, 16].into_iter().fold(0, |result, shift| {
        let a = (first >> shift) & 255;
        let b = (second >> shift) & 255;
        result | ((a * weight + b * (100 - weight)) / 100) << shift
    })
}

fn paint_rect(dc: Handle, area: Rect, fill: u32) {
    unsafe {
        let brush = CreateSolidBrush(fill);
        FillRect(dc, &area, brush);
        DeleteObject(brush);
    }
}

fn draw_text(dc: Handle, mut area: Rect, font: Handle, ink: u32, value: &str, center: bool) {
    let style = 0x8824 | u32::from(center); // no prefix, end ellipsis, single line, vertical center
    unsafe {
        let previous = if font.is_null() {
            null_mut()
        } else {
            SelectObject(dc, font)
        };
        SetBkMode(dc, 1);
        SetTextColor(dc, ink);
        DrawTextW(dc, wide(value).as_ptr(), -1, &mut area, style);
        if !previous.is_null() {
            SelectObject(dc, previous);
        }
    }
}
