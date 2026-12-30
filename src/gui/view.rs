use super::model::Manage as Cmd;
use super::{model::*, paint::*};
use Action::*;
use cart::{choose, format_message};
#[path = "custom_view.rs"]
mod custom_view;
#[path = "icons.rs"]
mod icons;
#[path = "project_launch_view.rs"]
mod project_launch_view;

fn builtin_support_notice(tools: &str) -> String {
    let version = cart::CART_VERSION;
    format_message!(
        "Cart {version} now supports {tools}",
        "Cart {version} 现已支持 {tools}"
    )
}

/// Narrower windows reduce the sidebar to icons.
const WIDE: f32 = 790.;
/// Title, status line and page actions share this height on the main pages.
const PAGE_HEAD: f32 = 62.;

pub(super) fn cart_update_banner(width: f32, title: f32) -> R {
    r(width - 460., (title - 30.) / 2., 320., 30.)
}

fn local_cache_time(seconds: u64) -> Option<String> {
    use windows_sys::Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
    };
    // FILETIME counts 100 ns intervals since 1601-01-01 UTC.
    let ticks = seconds
        .checked_add(11_644_473_600)?
        .checked_mul(10_000_000)?;
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc: SYSTEMTIME = unsafe { std::mem::zeroed() };
    let mut local = utc;
    unsafe {
        if FileTimeToSystemTime(&file, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0
        {
            return None;
        }
    }
    Some(format!(
        "{:02}/{:02}/{:02} {:02}:{:02}",
        local.wYear % 100,
        local.wMonth,
        local.wDay,
        local.wHour,
        local.wMinute
    ))
}

fn project_status_color(status: VersionStatus) -> u32 {
    match status {
        VersionStatus::Installed => SUCCESS,
        VersionStatus::Invalid | VersionStatus::Broken => DANGER,
        VersionStatus::Missing | VersionStatus::NoOfficial => WARNING,
        _ => MUTED,
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Button {
    Quiet,
    Primary,
    Danger,
    Secondary,
    Accent,
    Soft,
    Disabled,
}
pub struct Ui<'a, 'b> {
    pub a: &'a mut App,
    pub d: &'a Draw<'b>,
    pub w: f32,
    pub h: f32,
    pub clip: R,
}
impl Ui<'_, '_> {
    fn hit(&mut self, id: Action, b: R) {
        let b = b.intersect(self.clip);
        if b.w > 0. && b.h > 0. {
            self.a.hits.push((id, b));
        }
    }
    fn hover(&self, id: Action) -> f32 {
        *self.a.hover_anim.get(&id).unwrap_or(&0.)
    }
    fn press(&self, id: Action) -> f32 {
        *self.a.press_anim.get(&id).unwrap_or(&0.)
    }
    fn ring(&self, id: Action, b: R, rad: f32) {
        if self.a.keyboard && self.a.focus == Some(id) {
            self.d.box_(b.inset(2.), rad, 0, PRIMARY);
        }
    }
    fn shadow(&self, b: R, rad: f32, level: f32) {
        for i in (1..=4).rev() {
            let v = i as f32 * level;
            self.d.box_(
                b.inset(-v * 0.6).shift(0., v * 0.75),
                rad + v * 0.6,
                with_alpha(INK, 3),
                0,
            );
        }
    }
    fn button(&mut self, id: Action, b: R, s: &str, icon: &str, kind: Button) {
        if kind != Button::Disabled {
            self.hit(id, b);
        }
        self.draw_button(id, b, s, icon, kind);
    }
    fn draw_button(&self, id: Action, b: R, s: &str, icon: &str, kind: Button) {
        let disabled = kind == Button::Disabled;
        if !self.d.g.visible(b.inset(-2.)) {
            return;
        }
        let h = if disabled { 0. } else { self.hover(id) };
        let p = if disabled { 0. } else { self.press(id) };
        let (bg, ink, border) = match kind {
            Button::Primary => (mix(PRIMARY, PRIMARY_HOVER, h), PAPER, 0),
            Button::Danger => (mix(DANGER, 0xffb91c1c, h), PAPER, 0),
            Button::Secondary => (mix(PAPER, SOFT, h), INK, LINE),
            Button::Accent => (mix(PRIMARY_SOFT, PRIMARY_TINT, h), PRIMARY, 0),
            Button::Soft => (mix(SOFT, LINE, h), INK, 0),
            Button::Disabled => (SOFT, DISABLED, 0),
            Button::Quiet => (mix(with_alpha(HOVER, 0), HOVER, h), MUTED, 0),
        };
        let radius = if b.h <= 32. { 8. } else { 10. };
        self.d.box_(
            b,
            radius,
            mix(
                bg,
                match kind {
                    Button::Primary => PRIMARY_PRESSED,
                    Button::Danger => 0xff991b1b,
                    _ => LINE,
                },
                p,
            ),
            border,
        );
        if icon.is_empty() {
            self.d.label(b, s, Text::BODY, ink, 1)
        } else {
            let size = 16.;
            let group = if s.is_empty() {
                size
            } else {
                (size + 6. + self.d.text_width(s, Text::BODY).ceil()).min(b.w - 8.)
            };
            let x = b.x + (b.w - group) / 2.;
            let y = b.y + (b.h - size) / 2.;
            let saved = self.d.g.save();
            self.d.g.translate(x + 8., y + 8.);
            if icon == "refresh" {
                self.d.g.rotate(35. * h);
            }
            self.d.icon(
                icon,
                r(
                    -8. + if icon == "back" { -2. * h } else { 0. },
                    -8. + if icon == "download" { 2. * h } else { 0. },
                    size,
                    size,
                ),
                ink,
            );
            self.d.g.restore(saved);
            if !s.is_empty() {
                self.d.label(
                    r(x + 22., b.y, b.x + b.w - x - 25., b.h),
                    s,
                    Text::BODY,
                    ink,
                    0,
                );
            }
        }
        if !disabled {
            self.ring(id, b, radius);
        }
    }
    fn path_link(&mut self, id: PathId, b: R, value: &str) {
        if value.is_empty() || b.h <= 0. || b.w <= 0. {
            return;
        }
        let action = PathLink(id);
        self.hit(action, b);
        let clickable = self.a.can_open_path(id);
        self.a.links.draw(
            self.d,
            id,
            b,
            value,
            clickable,
            self.a.hover == Some(action),
        );
        self.ring(action, b.inset(-3.), 4.);
    }
    fn global_badge(&mut self, tool: Option<usize>, area: R, color: u32) {
        let id = GlobalHelp(tool);
        let label = VersionSource::Global.label();
        let width = self.d.text_width(label, Text::NOTE).ceil();
        let b = r(area.x, area.y + (area.h - 22.) / 2., width + 21., 22.);
        self.hit(id, b);
        self.d.label(b, label, Text::NOTE, color, 0);
        self.d.icon(
            "info",
            r(b.x + width + 5., b.y + 3., 16., 16.),
            mix(MUTED, PRIMARY, self.hover(id)),
        );
        self.ring(id, b.inset(-3.), 6.);
    }
    pub fn tooltip(&self) {
        let target = if self.a.keyboard {
            self.a.focus
        } else {
            self.a.hover
        };
        if let Some(action) = target
            && let Some(text) = self.a.tooltip_text(action)
            && let Some(&(_, anchor)) = self.a.hits.iter().find(|(id, _)| *id == action)
        {
            let width = self.d.text_width(&text, Text::BODY).ceil() + 28.;
            let panel = self.tooltip_panel(anchor, width.min(self.w - 32.), 38.);
            self.d.label(panel, &text, Text::BODY, INK, 1);
            return;
        }
        let Some(PathLink(id)) = self.a.hover else {
            return;
        };
        if self.a.links.dragging().is_some() || !self.a.hits.iter().any(|(a, _)| *a == PathLink(id))
        {
            return;
        }
        let Some((anchor, value)) = self.a.links.tooltip(id) else {
            return;
        };
        let width = (self.w - 32.).min(560.);
        let height = (self.d.mono_height(width - 24., value) + 16.).min(self.h - 20.);
        let panel = self.tooltip_panel(anchor, width, height);
        self.d.mono_label(
            r(panel.x + 12., panel.y + 8., width - 24., height - 16.),
            value,
        );
    }
    fn tooltip_panel(&self, anchor: R, width: f32, height: f32) -> R {
        let x = anchor.x.clamp(8., self.w - width - 8.);
        let y = if anchor.y > height + 12. {
            anchor.y - height - 5.
        } else {
            (anchor.y + anchor.h + 5.).min(self.h - height - 8.)
        };
        let panel = r(x, y, width, height);
        self.shadow(panel, 10., 1.);
        self.d.box_(panel, 10., PAPER, BORDER);
        panel
    }
    fn value_height(&mut self, id: PathId, width: f32, value: &str) -> f32 {
        31. + self.a.links.height(self.d, id, width - 20., value)
    }
    fn value_header(&self, b: R, label: &str) {
        self.d.box_(b, 10., SOFT, 0);
        self.d.label(
            r(b.x + 10., b.y + 3., b.w - 20., 23.),
            label,
            Text::NOTE,
            MUTED,
            0,
        );
    }
    fn value_block(&mut self, id: PathId, b: R, label: &str, value: &str) {
        self.value_header(b, label);
        self.path_link(id, r(b.x + 10., b.y + 27., b.w - 20., b.h - 31.), value);
    }
    fn field(&mut self, id: Action, b: R, placeholder: &str) {
        self.hit(id, b);
        self.d.box_(
            b,
            10.,
            PAPER,
            if self.a.active_edit == Some(id) {
                PRIMARY
            } else {
                BORDER
            },
        );
        let left = if matches!(id, Search | FindTool) {
            self.d
                .icon("search", r(b.x + 10., b.y + 8., 17., 17.), MUTED);
            33.
        } else {
            9.
        };
        let inner = r(b.x + left, b.y + 3., b.w - left - 7., b.h - 6.);
        if self.a.active_edit == Some(id) {
            self.a.edit = Some((id, inner));
        } else {
            let text = self.a.value(id);
            self.d.label(
                inner,
                if text.is_empty() { placeholder } else { text },
                Text::BODY,
                if text.is_empty() { MUTED } else { INK },
                0,
            );
        }
        self.ring(id, b, 10.);
    }
    pub fn shell(&mut self) {
        let (w, h) = (self.w, self.h);
        let rail = w < WIDE;
        let title = 36.;
        self.a.title_h = title;
        self.a.rail = rail;
        self.d.box_(r(0., 0., w, h), 0., BG, 0);
        self.d.box_(r(0., 0., self.side(), h), 0., SIDE, 0);
        if let Some(logo) = &self.d.assets.logo {
            self.d.g.image(
                logo,
                r(if rail { 14. } else { 21. }, 28., 30., 30.),
                r(0., 0., 96., 96.),
            );
        }
        if !rail {
            self.d
                .label(r(60., 25., 85., 36.), "Cart", Text::HEADLINE, INK, 0);
        }
        if self.a.modal.is_none()
            && let Some(release) = &self.a.updates.notice
        {
            let b = cart_update_banner(w, title);
            self.button(
                OpenCartRelease,
                r(b.x, b.y, 185., b.h),
                &release.notice(),
                "next",
                Button::Accent,
            );
            self.button(
                SkipCartRelease,
                r(b.x + 190., b.y, 100., b.h),
                choose("Skip version", "跳过版本"),
                "",
                if self.a.updates.saving || self.a.updates.manual {
                    Button::Disabled
                } else {
                    Button::Quiet
                },
            );
            self.button(
                DismissCartRelease,
                r(b.x + 292., b.y, 28., b.h),
                "",
                "close",
                if self.a.updates.saving {
                    Button::Disabled
                } else {
                    Button::Quiet
                },
            );
        }
        for (i, (id, icon)) in [(Min, "min"), (Max, "max"), (Close, "close")]
            .into_iter()
            .enumerate()
        {
            let b = r(w - 132. + i as f32 * 44., 0., 44., title);
            self.hit(id, b);
            self.d.box_(
                b,
                0.,
                mix(
                    BG,
                    if id == Close { 0xffc42b1c } else { LINE },
                    self.hover(id),
                ),
                0,
            );
            self.d.icon(
                icon,
                r(b.x + 15., b.y + (title - 14.) / 2., 14., 14.),
                if id == Close {
                    mix(MUTED, PAPER, self.hover(id))
                } else {
                    MUTED
                },
            );
        }
        for (i, (id, s, ic)) in [
            (Home, choose("Tools", "工具"), "tools"),
            (Project, choose("Project", "项目"), "folder"),
            (Log, choose("Activity", "操作记录"), "log"),
            (Settings, choose("Settings", "设置"), "settings"),
        ]
        .into_iter()
        .enumerate()
        {
            let y = if i < 2 {
                (if rail { 76. } else { 93. }) + 48. * i as f32
            } else {
                h - 111. + 48. * (i - 2) as f32
            };
            let b = r(
                8. + if rail { 0. } else { 4. },
                y,
                self.side() - if rail { 16. } else { 24. },
                43.,
            );
            let active = match self.a.page {
                Page::Home => id == Home,
                Page::Project => id == Project,
                Page::Settings => id == Settings,
                Page::Detail => {
                    id == if self.a.detail_from_project {
                        Project
                    } else {
                        Home
                    }
                }
            };
            self.hit(id, b);
            let hov = self.hover(id).max(self.press(id));
            self.d.box_(
                b,
                10.,
                if active {
                    PRIMARY_SELECTED
                } else {
                    mix(SIDE, HOVER, hov)
                },
                0,
            );
            self.d.icon(
                ic,
                r(
                    b.x + if rail { (b.w - 18.) / 2. } else { 13. },
                    b.y + (b.h - 18.) / 2.,
                    18.,
                    18.,
                ),
                if active { PRIMARY } else { MUTED },
            );
            if !rail {
                self.d.label(
                    r(b.x + 42., b.y, b.w - 43., b.h),
                    s,
                    Text::NAV,
                    if active { PRIMARY } else { MUTED },
                    0,
                );
            }
            self.ring(id, b, 9.);
        }
    }
    fn feedback(&mut self, b: R) {
        let project_notice = (self.a.page == Page::Project)
            .then(|| self.a.projects.notice.as_ref())
            .flatten();
        let project_error = (self.a.page == Page::Project)
            .then(|| {
                project_notice
                    .filter(|(_, failed)| *failed)
                    .map(|(message, _)| message.as_str())
                    .or(self.a.projects.error())
                    .or(self.a.inventory_error.as_deref())
                    .or(self.a.globals_error.as_deref())
            })
            .flatten();

        let status = project_error
            .or_else(|| project_notice.map(|(message, _)| message.as_str()))
            .unwrap_or(&self.a.status);
        if status.is_empty() {
            return;
        }
        if self.a.page == Page::Detail {
            return; // The detail header has a dedicated status slot above the list.
        }
        let error = project_error.is_some();
        let undo = self.a.can_restore_default();
        let extra = if error || undo { 62. } else { 0. };
        let width = (self.d.text_width(status, Text::BODY).ceil() + 36. + extra).min(b.w - 24.);
        let panel = r(
            b.x + (b.w - width) / 2.,
            b.y + b.h - 51. + (1. - self.a.status_t) * 5.,
            width,
            40.,
        );
        self.shadow(panel, 12., 1.);
        self.d.box_(
            panel,
            12.,
            if error || project_notice.is_none() && self.a.status_failed {
                0xff8f312b
            } else {
                0xff1c392e
            },
            0,
        );
        self.d.label(
            r(panel.x + 16., panel.y, width - 32. - extra, panel.h),
            status,
            Text::BODY,
            PAPER,
            0,
        );
        if error || undo {
            self.button(
                if error {
                    ProjectDiagnostic
                } else {
                    RestoreDefault
                },
                r(panel.x + width - 62., panel.y + 5., 55., 30.),
                if error {
                    choose("Details", "详情")
                } else {
                    choose("Undo", "撤销")
                },
                "",
                Button::Accent,
            );
        }
    }
    pub fn content(&self) -> R {
        r(self.side(), 36., self.w - self.side(), self.h - 36.)
    }
    fn side(&self) -> f32 {
        if self.w < WIDE { 58. } else { 148. }
    }
    /// A 6 px bar centered in `track`; `visible` and `total` share one unit.
    fn page_scrollbar(
        &mut self,
        track: R,
        visible: f32,
        total: f32,
        offset: usize,
        max_offset: usize,
    ) {
        if max_offset == 0 {
            return;
        }
        let height = (track.h * visible / total).max(16.);
        let y = track.y + (track.h - height) * offset as f32 / max_offset as f32;
        let thumb = r(track.x, y, track.w, height);
        let x = track.x + (track.w - 6.) / 2.;
        self.d.box_(r(x, track.y, 6., track.h), 3., LINE, 0);
        self.d.box_(r(x, y, 6., height), 3., SCROLL_THUMB, 0);
        if self.a.modal.is_none() {
            self.a.page_scrollbar = Some(Scrollbar {
                track,
                thumb,
                max_offset,
            });
        }
    }
    pub fn page(&mut self) {
        let b = self.content();
        self.clip = b;
        let saved = self.d.g.save();
        self.d.g.clip(b);
        self.d.box_(b, 0., BG, 0);
        let pad = if self.w <= 660. { 12. } else { 28. };
        let area = r(
            b.x + pad,
            b.y + 9.,
            b.w - 2. * pad,
            b.h - if b.h < 430. { 18. } else { 33. },
        );
        match self.a.page {
            Page::Home => self.home(area),
            Page::Detail => self.detail(area),
            Page::Project => self.project(area),
            Page::Settings => self.settings(area),
        }
        if self.a.modal.is_none() {
            self.feedback(b);
        }
        self.d.g.restore(saved);
    }
    fn home(&mut self, b: R) {
        let filter = self.a.tool_filter;
        let custom = filter == ToolFilter::Custom;
        let searching = !self.a.tool_query.trim().is_empty();
        let order = self.a.home_tools();
        let loading = self.a.local_loading && self.a.local_delay.elapsed();
        self.home_header(b, custom, loading);
        self.home_filters(r(b.x, b.y + PAGE_HEAD, b.w, 32.));

        let top = b.y + PAGE_HEAD + 38.;
        let view = r(b.x - 10., top, b.w + 20., self.h - top);
        if order.is_empty() && !loading {
            self.home_empty(r(b.x, top + 4., b.w, 200.), searching);
            return;
        }
        let gap = 14.;
        let narrow = self.w < WIDE;
        // Two columns are the norm. Very wide windows add more so cards do not stretch.
        let columns = ((b.w + gap) / (400. + gap)).floor().max(2.) as usize;
        let cw = (b.w + gap) / columns as f32 - gap;
        // Adding a tool is the last card while the whole list is on display.
        let add = filter == ToolFilter::All && !searching;
        let rows = (order.len() + usize::from(add)).div_ceil(columns);
        let total = (rows * HOME_ROW) as f32 + 8.;
        let max = (total - view.h).max(0.).ceil() as usize;
        self.a.home_columns = columns;
        self.a.home_view = view.h as usize;
        self.a.home_scroll = self.a.home_scroll.min(max);
        let slot_area = |slot: usize, scroll: usize| {
            r(
                b.x + (slot % columns) as f32 * (cw + gap),
                top + 4. + (slot / columns * HOME_ROW) as f32 - scroll as f32,
                cw,
                HOME_ROW as f32 - gap,
            )
        };
        let clip = std::mem::replace(&mut self.clip, view);
        let saved = self.d.g.save();
        self.d.g.clip(view);
        for (slot, &i) in order.iter().enumerate() {
            let area = slot_area(slot, self.a.home_scroll);
            if area.y < view.y + view.h && area.y + area.h > view.y {
                self.tool_card(i, area, loading);
            }
        }
        if add {
            let area = slot_area(order.len(), self.a.home_scroll);
            let id = Manage(Cmd::New);
            self.hit(id, area);
            let hover = self.hover(id);
            self.d.box_(
                area,
                19.,
                mix(BG, PRIMARY_SOFT, hover),
                mix(BORDER, PRIMARY_SELECTED, hover),
            );
            let label = choose("Add custom tool", "添加自定义工具");
            let width = self.d.text_width(label, Text::BODY).ceil();
            let x = area.x + (area.w - width - 24.) / 2.;
            let ink = mix(MUTED, PRIMARY, hover);
            self.d
                .icon("plus", r(x, area.y + area.h / 2. - 8., 16., 16.), ink);
            self.d.label(
                r(x + 24., area.y, width + 3., area.h),
                label,
                Text::BODY,
                ink,
                0,
            );
            self.ring(id, area, 19.);
        }
        self.d.g.restore(saved);
        self.clip = clip;
        self.page_scrollbar(
            r(
                b.x + b.w + if narrow { 0. } else { 9. },
                top + 4.,
                12.,
                view.h - 12.,
            ),
            view.h,
            total,
            self.a.home_scroll,
            max,
        );
    }
    fn home_header(&mut self, b: R, custom: bool, loading: bool) {
        let migration = if custom {
            String::new()
        } else {
            (0..BUILTIN_COUNT)
                .filter(|&i| self.a.legacy_builtin(i))
                .map(|i| self.a.tools[i].official_name())
                .collect::<Vec<_>>()
                .join(choose(", ", "、"))
        };
        self.d.label(
            r(b.x, b.y, b.w - 210., 34.),
            choose("Tools", "工具"),
            Text::PAGE,
            INK,
            0,
        );
        let installed = (0..self.a.tools.len())
            .filter(|&i| self.a.has_installed_versions(i))
            .count();
        let errors = self.a.custom.catalog.errors.len();
        if errors > 0 || self.a.rules_changed {
            self.button(
                if errors > 0 {
                    Manage(Cmd::Problems)
                } else {
                    Shims
                },
                r(b.x, b.y + 33., 228., 26.),
                &if errors > 0 {
                    format_message!(
                        "Rule errors: {errors} · Details",
                        "{errors} 项配置异常 · 查看详情"
                    )
                } else {
                    choose("Launchers out of sync · Retry", "启动器未同步 · 重试").into()
                },
                "",
                Button::Accent,
            );
        } else {
            let status = if loading {
                choose("Loading local tools…", "正在读取本机工具…").into()
            } else if self.a.global_work && self.a.global_delay.elapsed() {
                choose("Updating global default…", "正在更新全局版本…").into()
            } else if self.a.local_loading && installed == 0 {
                String::new()
            } else if let Some(error) = &self.a.inventory_error {
                error.clone()
            } else if !migration.is_empty() {
                builtin_support_notice(&migration)
            } else if installed == 0 {
                choose("No tools installed", "本机尚未安装工具").into()
            } else {
                let total = (0..self.a.tools.len())
                    .map(|i| {
                        self.a.local[i]
                            .iter()
                            .filter(|v| self.a.is_installed(i, v))
                            .count()
                    })
                    .sum::<usize>();
                format_message!(
                    "Installed tools: {installed} · Versions: {total}",
                    "已安装 {installed} 款工具，共 {total} 个版本"
                )
            };
            self.d.label(
                r(b.x, b.y + 34., b.w - 210., 22.),
                &status,
                Text::NOTE,
                MUTED,
                0,
            );
        }
        let right = b.x + b.w;
        if custom {
            self.button(
                Manage(Cmd::More),
                r(right - 154., b.y + 5., 36., 36.),
                "⋯",
                "",
                Button::Quiet,
            );
        }
        self.button(
            Refresh,
            r(right - if custom { 194. } else { 154. }, b.y + 5., 36., 36.),
            "",
            "refresh",
            if self.a.local_loading || self.a.global_work {
                Button::Disabled
            } else {
                Button::Quiet
            },
        );
        self.button(
            if custom { Manage(Cmd::New) } else { Pick },
            r(right - 110., b.y + 5., 110., 36.),
            if custom {
                choose("Add tool", "添加工具")
            } else {
                choose("Install", "安装版本")
            },
            "plus",
            Button::Primary,
        );
    }
    fn home_filters(&mut self, b: R) {
        let count = self.a.tools.len();
        let mut x = b.x;
        for (filter, name, count) in [
            (ToolFilter::All, choose("All", "全部"), count),
            (
                ToolFilter::Builtin,
                choose("Built-in", "内置"),
                BUILTIN_COUNT,
            ),
            (
                ToolFilter::Custom,
                choose("Custom", "自定义"),
                count - BUILTIN_COUNT,
            ),
        ] {
            let id = Filter(filter);
            let selected = self.a.tool_filter == filter;
            let label = format!("{name} {count}");
            let style = if selected {
                Text::BODY_MEDIUM
            } else {
                Text::BODY
            };
            // Reserve the bold width so the row does not shift between filters.
            let width = self.d.text_width(&label, Text::BODY_MEDIUM).ceil() + 24.;
            let tab = r(x, b.y + 1., width, 30.);
            self.hit(id, tab);
            self.d.box_(
                tab,
                8.,
                if selected {
                    PRIMARY_SELECTED
                } else {
                    mix(BG, HOVER, self.hover(id))
                },
                0,
            );
            self.d.label(
                tab,
                &label,
                style,
                if selected { PRIMARY } else { MUTED },
                1,
            );
            self.ring(id, tab, 8.);
            x += width + 4.;
        }
        let width = 216f32.min(b.x + b.w - x - 8.);
        let field = r(b.x + b.w - width, b.y, width, 32.);
        self.field(FindTool, field, choose("Tool or version", "搜索工具或版本"));
        if self.a.active_edit != Some(FindTool) && self.a.tool_query.is_empty() {
            self.d.label(
                r(field.x + field.w - 54., field.y, 46., field.h),
                "Ctrl K",
                Text::NOTE,
                DISABLED,
                2,
            );
        }
    }
    fn home_empty(&mut self, panel: R, searching: bool) {
        self.d.box_(panel, 18., PAPER, LINE);
        let (message, action, label, icon) = if searching {
            (
                choose(
                    "No matching tools or installed versions",
                    "没有找到匹配的工具或已安装版本",
                ),
                ClearFind,
                choose("Clear search", "清除搜索"),
                "",
            )
        } else {
            (
                choose(
                    "Add a tool to import versions from a local folder.",
                    "添加工具后，可从本地目录导入版本。",
                ),
                Manage(Cmd::New),
                choose("Add tool", "添加工具"),
                "plus",
            )
        };
        self.d.label(
            r(panel.x, panel.y + panel.h / 2. - 40., panel.w, 32.),
            message,
            Text::NAV,
            MUTED,
            1,
        );
        self.button(
            action,
            r(
                panel.x + panel.w / 2. - 60.,
                panel.y + panel.h / 2. + 6.,
                120.,
                36.,
            ),
            label,
            icon,
            Button::Accent,
        );
    }
    fn tool_card(&mut self, i: usize, origin: R, loading: bool) {
        let id = Tool(i);
        let official = self.a.tools[i].official();
        let small = origin.w < 290.;
        self.hit(id, origin);
        let hover = self.hover(id);
        let a = origin.shift(0., -2. * hover).inset(self.press(id) * 1.5);
        let rad = 19.;
        self.shadow(a, rad, 0.34 + hover * 0.65);
        let tint = [
            0xfffce7d6, 0xffe5efd7, 0xffe0eff7, 0xfffff1cc, 0xfff9e1eb, 0xffd9edeb, 0xfffbefd5,
            0xfff6e6db,
        ]
        .get(i)
        .copied()
        .unwrap_or(PRIMARY_SOFT);
        self.d.tinted_panel(
            a,
            rad,
            mix(LINE, PRIMARY_SELECTED, hover),
            r(a.x + a.w * 0.32, a.y - a.h * 0.21, a.w, a.h * 1.4),
            tint,
        );
        // Custom cards leave the top right corner to their menu.
        let art = if small || !official { 100. } else { 128. };
        self.tool_art(
            i,
            r(
                a.x + a.w - art - if small { 6. } else { 12. },
                a.y + (a.h - art) / 2. - hover * 2. + if official { 0. } else { 14. },
                art,
                art,
            ),
            3. * hover,
        );
        let tx = a.x + if small { 15. } else { 20. };
        let tw = a.x + a.w - art - tx - if small { 8. } else { 16. };
        self.d.label(
            r(tx, a.y + 14., if official { tw } else { a.w - 74. }, 26.),
            &self.a.tools[i].name,
            Text::VERSION,
            INK,
            0,
        );
        let count = self.a.local[i]
            .iter()
            .filter(|v| self.a.is_installed(i, v))
            .count();
        let broken = self.a.local[i].len() - count;
        let global = self.a.global_label(i);
        let current = self.a.is_current(i, &global);
        let empty = self.a.local[i].is_empty()
            && self.a.global(i).is_none()
            && self.a.globals_error.is_none();
        let ready = !loading && self.a.inventory_error.is_none();
        let (vy, vh) = (a.y + 43., 40.);
        if ready && empty && official && !self.a.local_loading {
            let label = format_message!("Install {}", "安装 {}", self.a.tools[i].name);
            let width = self.d.text_width(&label, Text::BODY).ceil() + 44.;
            self.draw_button(
                id,
                r(tx, vy + 4., width.min(tw + 6.), 31.),
                &label,
                "plus",
                Button::Accent,
            );
        } else {
            let label = if !ready {
                if self.a.local_loading {
                    choose("Loading…", "正在读取…")
                } else {
                    choose("Read failed", "读取失败")
                }
            } else if empty && self.a.local_loading {
                ""
            } else if empty {
                choose("Not installed", "尚未安装")
            } else if self.a.global(i).is_none() && self.a.globals_error.is_none() && count > 0 {
                choose("Set default", "选择默认版本")
            } else {
                &global
            };
            let can_switch = ready && count > 0;
            let available = tw - if can_switch { 22. } else { 0. };
            let fits = |font| self.d.text_width(label, font) <= available;
            let font = if current && !small && fits(Text::NUMBER) {
                Text::NUMBER
            } else if current && fits(Text::HEADLINE) {
                Text::HEADLINE
            } else if small || !fits(Text::ITEM) {
                Text::BODY
            } else {
                Text::ITEM
            };
            let width = self.d.text_width(label, font).ceil().min(available);
            if can_switch {
                let pick = r(tx - 6., vy, width + 34., vh);
                self.hit(Quick(i), pick);
                self.d.box_(
                    pick,
                    9.,
                    with_alpha(PRIMARY, (25. * self.hover(Quick(i))) as u8),
                    0,
                );
                self.d.icon(
                    "down",
                    r(tx + width + 5., vy + vh / 2. - 8., 16., 16.),
                    MUTED,
                );
                self.ring(Quick(i), pick, 9.);
            }
            self.d.label(
                r(tx, vy, width + 2., vh),
                label,
                font,
                if can_switch && !current { PRIMARY } else { INK },
                0,
            );
        }
        if !(empty && self.a.local_loading) {
            let found = self.a.found_versions(i);
            let foot = if ready && !found.is_empty() {
                let all = found.join(choose(", ", "、"));
                let all = format_message!("Found {all}", "匹配 {all}");
                if found.len() == 1 || self.d.text_width(&all, Text::BODY) <= tw - 14. {
                    all
                } else {
                    let first = &found[0];
                    format!("{first} +{}", found.len() - 1)
                }
            } else if broken > 0 {
                format_message!(
                    "{count} installed · {broken} broken",
                    "{count} 个已安装 · {broken} 个失效"
                )
            } else if !ready {
                choose("View details", "查看详情").into()
            } else if empty && official {
                choose("Browse releases", "浏览可用版本").into()
            } else {
                format_message!("{count} installed", "已安装 {count} 个版本")
            };
            let fy = a.y + a.h - 38.;
            let fw = self.d.text_width(&foot, Text::BODY).ceil().min(tw - 14.);
            self.d
                .label(r(tx, fy, fw + 3., 25.), &foot, Text::BODY, MUTED, 0);
            self.d
                .icon("next", r(tx + fw + 6., fy + 6., 13., 13.), MUTED);
        }
        if !official {
            self.button(
                Manage(Cmd::Menu(i)),
                r(a.x + a.w - 42., a.y + 5., 34., 28.),
                "⋯",
                "",
                Button::Quiet,
            );
        }
        self.ring(id, a, rad);
    }
    fn detail(&mut self, b: R) {
        let i = self.a.tool;
        let legacy = self.a.legacy_builtin(i);
        let custom_rule = self.a.has_legacy_rule(i);
        let built_in = self.a.tools[i].official();
        let compact = b.h < 390.;
        let bar = if compact { 28. } else { 31. };
        self.button(
            Back,
            r(b.x - 4., b.y, 90., bar),
            if self.a.detail_from_project {
                choose("Project", "项目")
            } else {
                choose("Tools", "工具")
            },
            "back",
            Button::Quiet,
        );
        if built_in {
            self.button(
                Import,
                r(b.x + b.w - 103., b.y, 103., bar),
                choose("Import package", "导入安装包"),
                "plus",
                Button::Quiet,
            );
        }
        if !built_in || custom_rule {
            let offset = if custom_rule { 111. } else { 0. };
            self.button(
                Manage(Cmd::Edit),
                r(b.x + b.w - 203. - offset, b.y, 91., bar),
                choose("Edit tool", "编辑工具"),
                "",
                Button::Quiet,
            );
            self.button(
                Manage(Cmd::Import),
                r(b.x + b.w - 108. - offset, b.y, 108., bar),
                if custom_rule {
                    choose("Import folder", "导入目录")
                } else {
                    choose("Import", "导入版本")
                },
                "plus",
                Button::Primary,
            );
        }
        if self.a.global(i).is_some() && !self.a.local[i].iter().any(|v| self.a.is_current(i, v)) {
            self.button(
                UndoGlobal,
                r(
                    b.x + b.w
                        - if custom_rule {
                            421.
                        } else if built_in {
                            277.
                        } else {
                            310.
                        },
                    b.y,
                    100.,
                    bar,
                ),
                choose("Clear default", "撤销全局"),
                "",
                Button::Quiet,
            );
        }
        let hh = if compact { 58. } else { 75. };
        let hero = r(b.x, b.y + bar + 5., b.w, hh);
        let sz = hh * 0.85;
        self.tool_art(i, r(hero.x + 10., hero.y + (hh - sz) / 2., sz, sz), 0.);
        self.d.label(
            r(
                hero.x + sz + 23.,
                hero.y + hh * 0.12,
                b.w - sz - 210.,
                hh * 0.46,
            ),
            if self.a.official {
                self.a.tools[i].official_name()
            } else {
                &self.a.tools[i].name
            },
            if compact { Text::HEADLINE } else { Text::TOOL },
            INK,
            0,
        );
        let updating = self.a.global_work && self.a.global_delay.elapsed();
        let show_status = !self.a.status.is_empty();
        let undo = show_status && self.a.can_restore_default();
        let subtitle = r(
            hero.x + sz + 23.,
            hero.y + hh * 0.54,
            b.w - sz - 205.,
            hh * 0.33,
        );
        self.d.label(
            r(
                subtitle.x,
                subtitle.y,
                subtitle.w - if undo { 62. } else { 0. },
                subtitle.h,
            ),
            if updating {
                choose("Updating global default…", "正在更新全局版本…")
            } else if show_status {
                &self.a.status
            } else if custom_rule && !self.a.official {
                choose("Custom rule in use", "正在使用自定义规则")
            } else {
                self.a.tools[i].source()
            },
            Text::NOTE,
            if !show_status {
                TOOL_NOTE
            } else if self.a.status_failed {
                DANGER
            } else {
                SUCCESS
            },
            0,
        );
        if undo {
            self.button(
                RestoreDefault,
                r(subtitle.x + subtitle.w - 56., subtitle.y - 3., 56., 26.),
                choose("Undo", "撤销"),
                "",
                Button::Accent,
            );
        }
        let gx = hero.x + hero.w - 153.;
        self.d
            .line(gx, hero.y + hh * 0.2, gx, hero.y + hh * 0.8, BORDER, 1.);
        self.global_badge(
            None,
            r(gx + 16., hero.y + hh * 0.12, 133., hh * 0.33),
            TOOL_NOTE,
        );
        let gv = self.a.global_label(i);
        let gv_current = self.a.is_current(i, &gv);
        let gv_placeholder = !gv_current && !gv.chars().any(|c| c.is_ascii_digit());
        self.d.label(
            r(gx + 16., hero.y + hh * 0.4, 133., hh * 0.5),
            &gv,
            if gv_current {
                Text::HEADLINE
            } else if gv_placeholder {
                Text::BODY
            } else {
                Text::ITEM
            },
            if gv_placeholder { TOOL_NOTE } else { INK },
            0,
        );
        let mut tabs = hero.y + hh + 5.;
        if legacy {
            self.d.label(
                r(b.x, tabs, b.w, 25.),
                &builtin_support_notice(self.a.tools[i].official_name()),
                Text::NOTE,
                PRIMARY,
                0,
            );
            tabs += 28.;
        }
        let th = if compact { 32. } else { 39. };
        self.d.box_(
            r(
                b.x,
                tabs,
                if self.a.tools[i].official() {
                    211.
                } else {
                    101.
                },
                th,
            ),
            11.,
            SOFT,
            0,
        );
        for (id, x, s) in [
            (Local, b.x, VersionStatus::Installed.label()),
            (Official, b.x + 110., choose("Releases", "版本库")),
        ] {
            if id == Official && !self.a.tools[i].official() {
                continue;
            }
            let t = r(x, tabs, 101., th);
            self.hit(id, t);
            let selected = self.a.official == (id == Official);
            self.d.box_(
                t.inset(3.),
                8.,
                if selected {
                    PAPER
                } else {
                    mix(SOFT, HOVER, self.hover(id))
                },
                0,
            );
            self.d.label(
                if id == Local { r(x, tabs, 66., th) } else { t },
                s,
                Text::NAV,
                if selected { INK } else { MUTED },
                1,
            );
            if id == Local {
                let badge = r(x + 68., tabs + (th - 20.) / 2., 25., 20.);
                self.d
                    .box_(badge, 7., if selected { PRIMARY_SOFT } else { SOFT }, 0);
                self.d.label(
                    badge,
                    &self.a.local[i]
                        .iter()
                        .filter(|v| self.a.is_installed(i, v))
                        .count()
                        .to_string(),
                    Text::NOTE,
                    if selected { PRIMARY } else { MUTED },
                    1,
                );
            }

            self.ring(id, t, 8.);
        }
        let mut y = tabs + th + 9.;
        let v = self.a.versions();
        let mut empty_message = choose("This tool is not installed", "本机尚未安装此工具");
        let mut clear_search = false;
        if self.a.official {
            let catalog = self
                .a
                .catalog()
                .expect("only built-in tools have an official tab");
            let work = catalog.work;
            let can_refresh = self.a.root.is_ok() && work.is_none();
            let refresh_label = if work == Some(CatalogWork::Refresh) && catalog.delay.elapsed() {
                choose("Refreshing…", "正在刷新…")
            } else {
                choose("Refresh", "刷新版本库")
            };
            let mut cache_status = match catalog.data.oldest_fetched_at {
                Some(seconds) => match local_cache_time(seconds) {
                    Some(time) => format_message!("Updated {time}", "更新于 {time}"),
                    None => choose("Cache time unavailable", "缓存时间不可用").into(),
                },
                _ if self.a.root.is_err() => {
                    choose("Install root unavailable", "安装根目录不可用").into()
                }
                _ if work.is_some() && !catalog.delay.elapsed() => String::new(),
                _ if work == Some(CatalogWork::Read) => {
                    choose("Reading cache…", "正在读取缓存…").into()
                }
                _ if catalog.data.read_errors.is_empty() => {
                    choose("No cached releases", "无官方版本缓存").into()
                }
                _ => choose("Cannot read release cache", "无法读取版本缓存").into(),
            };
            let mut failed = !catalog.data.read_errors.is_empty();
            if catalog.data.cached_sections > 0 && failed {
                cache_status.push_str(choose(" · Incomplete cache", " · 部分缓存读取失败"));
            }
            if work != Some(CatalogWork::Refresh)
                && let Some(status) = &catalog.refresh_error
            {
                cache_status = format!("{status} · {cache_status}");
                failed = true;
            }
            empty_message = if self.a.root.is_err() {
                choose("Set CART_INSTALL_ROOT first", "请先配置 CART_INSTALL_ROOT")
            } else if !catalog.data.packages.is_empty() {
                clear_search = true;
                choose("No matching versions", "没有找到匹配的版本")
            } else if catalog.data.cached_sections > 0 {
                choose(
                    "No cached Windows x64 releases",
                    "缓存中没有 Windows x64 版本",
                )
            } else if work.is_some() && !catalog.delay.elapsed() {
                ""
            } else if work == Some(CatalogWork::Refresh) {
                choose("Fetching official releases…", "正在获取官方版本…")
            } else if work == Some(CatalogWork::Read) {
                choose("Reading cached releases…", "正在读取官方版本缓存…")
            } else if !catalog.data.read_errors.is_empty() {
                choose(
                    "Cannot read release cache. Refresh to try again.",
                    "版本缓存无法读取，可刷新重试",
                )
            } else {
                choose(
                    "Refresh to get official releases",
                    "暂无缓存，可刷新获取官方版本",
                )
            };
            self.button(
                RefreshOfficial,
                r(b.x + b.w - 128., tabs + 1., 128., th - 3.),
                refresh_label,
                "refresh",
                if can_refresh {
                    Button::Secondary
                } else {
                    Button::Disabled
                },
            );
            self.d.label(
                r(b.x + 220., tabs, b.w - 360., th),
                &cache_status,
                Text::NOTE,
                if failed { DANGER } else { MUTED },
                2,
            );
            self.field(
                Search,
                r(b.x, y, b.w - 348., 32.),
                choose("Version or series", "搜索版本号或系列"),
            );
            self.switch(
                Exact,
                r(b.x + b.w - 336., y, 112., 32.),
                choose("Exact", "精确匹配"),
                self.a.exact,
            );
            self.d.label(
                r(b.x + b.w - 204., y, 204., 32.),
                &format_message!(
                    "Versions: {} · Windows x64",
                    "{} 个版本 · Windows x64",
                    v.len()
                ),
                Text::NOTE,
                MUTED,
                2,
            );
            y += 44.;
        } else if self.a.inventory_error.is_some() {
            empty_message = choose(
                "Cannot read local tools. Refresh on the Tools page.",
                "无法读取本机清单，请返回首页刷新",
            );
        } else if self.a.local_loading {
            empty_message = if self.a.local_delay.elapsed() {
                choose("Loading local tools…", "正在读取本机工具…")
            } else {
                ""
            };
        }
        let rh = if compact {
            42.
        } else if self.a.official {
            51.
        } else {
            56.
        };
        let area = r(b.x, y, b.w, b.y + b.h - y);
        let vis = ((area.h - 2.) / rh).floor().max(1.) as usize;
        let rows = v.len().min(vis);
        let panel = r(
            b.x,
            y,
            b.w,
            if rows == 0 {
                82.
            } else {
                rows as f32 * rh + 2.
            },
        );
        self.d.box_(panel, 15., PAPER, LINE);
        let max_offset = v.len().saturating_sub(vis);
        self.a.version_rows = vis;
        self.a.scroll = self.a.scroll.min(max_offset);
        let gutter = if max_offset > 0 { 20. } else { 0. };
        let s = self.d.g.save();
        self.d.g.clip(area);
        if v.is_empty() {
            self.d
                .label(r(b.x, y + 3., b.w, 32.), empty_message, Text::NAV, INK, 1);
            if clear_search || (!self.a.official && !self.a.local_loading) {
                self.button(
                    if clear_search {
                        Clear
                    } else if self.a.tools[i].official() {
                        Official
                    } else {
                        Manage(Cmd::Import)
                    },
                    r(b.x + b.w / 2. - 54., y + 40., 108., 31.),
                    if clear_search {
                        choose("Clear filters", "清除筛选")
                    } else if !self.a.tools[i].official() {
                        choose("Import version", "导入版本")
                    } else {
                        choose("Browse releases", "浏览官方版本")
                    },
                    "",
                    Button::Secondary,
                );
            }
        }
        for (k, ver) in v.iter().enumerate().skip(self.a.scroll).take(rows) {
            let yy = y + 1. + (k - self.a.scroll) as f32 * rh;
            let row = r(b.x + 2., yy, b.w - 4. - gutter, rh);
            let installed = self.a.is_installed(i, ver);
            let recent = installed && self.a.just_installed(i, ver);
            let current = self.a.is_current(i, ver);
            let id = self.a.row_action(k);
            self.hit(id, row);
            let global = self.a.global_action(k);
            let focused =
                self.a.keyboard && (self.a.focus == Some(id) || self.a.focus == Some(global));
            let opacity = if focused { 1. } else { self.hover(id) };
            let fill = if recent {
                0xffdef7e7
            } else if current {
                0xfff0fdf4
            } else {
                mix(PAPER, PRIMARY_SOFT, opacity)
            };
            if recent || current || opacity > 0. {
                self.d.box_(row.inset(1.), 10., fill, 0);
            }
            if k > self.a.scroll {
                self.d
                    .line(b.x + 1., yy, b.x + b.w - 1. - gutter, yy, LINE, 1.);
            }
            if current {
                self.d.icon(
                    "check",
                    r(b.x + 16., yy + (rh - 16.) / 2., 16., 16.),
                    SUCCESS,
                );
            }
            self.d
                .label(r(b.x + 40., yy, 150., rh), ver, Text::VERSION, INK, 0);
            let right = b.x + b.w - 12. - gutter;
            if current {
                self.global_badge(Some(i), r(b.x + 196., yy, 100., rh), SUCCESS);
            }
            let recorded = self.a.installation(i, ver).is_some();
            if !current && (recent || self.a.official && recorded || !self.a.official && !installed)
            {
                self.d.label(
                    r(b.x + 196., yy, 148., rh),
                    if recent {
                        choose("✓ Just installed", "✓ 本次已安装")
                    } else if installed {
                        choose("● Installed", "● 已安装")
                    } else {
                        choose("Missing executable", "缺少可执行文件")
                    },
                    Text::NOTE,
                    if installed { SUCCESS } else { DANGER },
                    0,
                );
            }
            if self.a.official {
                let replace = recorded;
                let button = r(right - 96., yy + (rh - 31.) / 2., 96., 31.);
                if opacity > 0. {
                    self.draw_button(
                        id,
                        button,
                        if replace {
                            choose("Reinstall", "重新安装")
                        } else {
                            choose("Install", "安装")
                        },
                        if replace { "" } else { "download" },
                        if replace {
                            Button::Quiet
                        } else {
                            Button::Accent
                        },
                    );
                    self.fade_action(button, fill, opacity);
                }
            } else {
                let button = r(right - 157., yy + (rh - 30.) / 2., 108., 30.);
                let actionable = installed && !self.a.local_loading;
                if actionable {
                    self.hit(global, button);
                }
                if actionable && opacity > 0. {
                    self.draw_button(
                        global,
                        button,
                        if current {
                            choose("Clear default", "撤销全局")
                        } else {
                            choose("Set default", "设为默认")
                        },
                        "",
                        Button::Accent,
                    );
                    self.fade_action(button, fill, opacity);
                }
                // The row itself opens the details; the chevron only signals that.
                self.d.icon(
                    "next",
                    r(right - 16., yy + (rh - 14.) / 2., 14., 14.),
                    mix(MUTED, INK, self.hover(id)),
                );
            }
            self.ring(id, row, 10.);
        }
        self.d.g.restore(s);
        if self.a.tab_t < 1. {
            self.d.box_(
                r(b.x, tabs + th + 3., b.w, b.y + b.h - tabs - th - 3.),
                0.,
                with_alpha(BG, ((1. - self.a.tab_t) * 210.) as u8),
                0,
            );
        }
        self.page_scrollbar(
            r(panel.x + panel.w - 20., panel.y + 7., 18., panel.h - 14.),
            vis as f32,
            v.len() as f32,
            self.a.scroll,
            max_offset,
        );
    }

    fn fade_action(&self, b: R, fill: u32, opacity: f32) {
        if opacity < 1. {
            self.d.box_(
                b.inset(-1.),
                0.,
                with_alpha(fill, ((1. - opacity) * 255.) as u8),
                0,
            );
        }
    }
    fn overlay_arrows(&mut self, b: R) {
        let x = b.x + b.w - 20.;
        self.button(ScrollUp, r(x, b.y + 4., 17., 20.), "⌃", "", Button::Soft);
        self.button(
            ScrollDown,
            r(x, b.y + b.h - 24., 17., 20.),
            "⌄",
            "",
            Button::Soft,
        );
    }
    fn popover_scrollbar(&mut self, b: R, rows: usize, arrows: bool) {
        let max_offset = self.a.overlay_max_scroll;
        if max_offset == 0 {
            return;
        }
        let pad = if arrows { 28. } else { 4. };
        let track = r(b.x + b.w - 20., b.y + pad, 17., (b.h - 2. * pad).max(16.));
        let view = rows as f32 / (rows + max_offset) as f32;
        let height = (track.h * view).clamp(16., track.h);
        let top = (track.h - height) * self.a.overlay_scroll as f32 / max_offset as f32;
        let thumb = r(track.x, track.y + top, track.w, height);
        self.d
            .box_(r(track.x + 7., track.y, 3., track.h), 1.5, LINE, 0);
        self.d
            .box_(r(thumb.x + 7., thumb.y, 3., thumb.h), 1.5, SCROLL_THUMB, 0);
        self.a.overlay_scrollbar = Some(Scrollbar {
            track,
            thumb,
            max_offset,
        });
    }
    fn switch(&mut self, id: Action, b: R, s: &str, on: bool) {
        self.hit(id, b);
        let t = if on { 1. } else { 0. };
        let sw = r(b.x + b.w - 34., b.y + (b.h - 20.) / 2., 34., 20.);
        self.d.box_(sw.inset(-2. * self.hover(id)), 12., SOFT, 0);
        self.d.box_(sw, 10., mix(SWITCH_OFF, PRIMARY, t), 0);
        self.d.box_(
            r(sw.x + 3. + 14. * t, sw.y + 3., 14., 14.).inset(self.press(id)),
            7.,
            PAPER,
            0,
        );
        self.d.label(
            r(b.x, b.y, b.w - 42., b.h),
            s,
            Text::NOTE,
            if on { INK } else { MUTED },
            2,
        );
        self.ring(id, b, 10.);
    }
    fn check(&mut self, id: Action, b: R, s: &str, on: bool) {
        self.hit(id, b);
        let box_ = r(b.x, b.y + (b.h - 16.) / 2., 16., 16.);
        self.d.box_(
            box_,
            4.,
            if on { PRIMARY } else { PAPER },
            if on { PRIMARY } else { SCROLL_THUMB },
        );
        if on {
            self.d.icon("check", box_.inset(2.), PAPER);
        }
        self.d
            .label(r(b.x + 22., b.y, b.w - 22., b.h), s, Text::NOTE, MUTED, 0);
        self.ring(id, b, 5.);
    }
    fn project(&mut self, b: R) {
        let directory = self.a.projects.directory.as_ref().ok();
        let name = directory.map_or_else(
            || choose("Choose project folder", "选择项目目录").into(),
            |path| {
                path.file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
                    .into_owned()
            },
        );
        let path = directory
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
        let launch = self.project_shortcut_buttons(b.x + b.w, b.y + 22.);
        let refresh = r(launch.x - 44., b.y + 4., 36., 36.);
        self.button(Refresh, refresh, "", "refresh", Button::Quiet);
        let title = r(
            b.x - 5.,
            b.y,
            (self.d.text_width(&name, Text::PAGE).ceil() + 38.).min(refresh.x - b.x - 3.),
            34.,
        );
        self.project_picker(Projects, title, &name, Text::PAGE, INK);

        let count = self.a.project_issues();
        let busy = self.a.projects.busy() || self.a.local_loading;
        let unavailable = !self.a.projects.current_available() || self.a.inventory_error.is_some();
        let inherited = self.a.tools.iter().enumerate().any(|(i, _)| {
            let v = self.a.resolution(i);
            v.source != VersionSource::Current
                && !matches!(
                    v.status,
                    VersionStatus::Installed | VersionStatus::None | VersionStatus::Unavailable
                )
        });
        let partial = self.a.projects.error().is_some() || self.a.globals_error.is_some();
        let show_busy = self.a.projects.busy() && self.a.project_delay.elapsed()
            || self.a.local_loading && self.a.local_delay.elapsed();
        // Problems get a banner. Everything else is a short note next to the path.
        let problem = if count > 0 {
            Some(format_message!(
                "Versions needing attention: {count}",
                "当前目录有 {count} 个版本需要处理"
            ))
        } else if inherited {
            Some(
                choose(
                    "Check parent folders and global defaults",
                    "请查看上级目录或全局默认版本的状态",
                )
                .into(),
            )
        } else if unavailable && !busy {
            Some(
                choose(
                    "Cannot check installed versions for this folder",
                    "无法读取当前目录的安装状态",
                )
                .into(),
            )
        } else if partial && !busy {
            Some(
                choose(
                    "Some version sources are unavailable",
                    "部分版本来源无法读取",
                )
                .into(),
            )
        } else {
            None
        };
        let ready = problem.is_none() && !busy;
        let unset = (0..self.a.tools.len()).all(|i| self.a.resolution(i).version.is_none());
        let note = if show_busy {
            if self.a.projects.writing {
                choose("Saving version…", "正在保存版本…")
            } else if self.a.projects.planning {
                choose("Checking requirements…", "正在检查安装要求…")
            } else {
                choose("Loading project…", "正在读取项目…")
            }
        } else if !ready {
            ""
        } else if unset {
            choose(
                "Choose a version to configure this folder",
                "选择版本即可为当前目录配置工具",
            )
        } else {
            choose("Versions ready", "版本就绪")
        };
        let ready = ready && !unset && !show_busy;
        let note_w = if note.is_empty() {
            0.
        } else {
            self.d.text_width(note, Text::NOTE).ceil() + if ready { 14. } else { 2. }
        };
        // Path fields wrap 10 px before their edge.
        let path_w = (self.d.text_width(&path, Text::NOTE).ceil() + 14.)
            .min(b.w - note_w - if note.is_empty() { 0. } else { 14. });
        self.path_link(PathId::Project, r(b.x, b.y + 37., path_w, 19.), &path);
        if !note.is_empty() {
            let mut x = b.x + if path.is_empty() { 0. } else { path_w + 14. };
            if ready {
                self.d.box_(r(x, b.y + 43., 7., 7.), 3.5, SUCCESS, 0);
                x += 13.;
            }
            self.d.label(
                r(x, b.y + 35., note_w + 2., 22.),
                note,
                Text::NOTE,
                if ready { SUCCESS } else { MUTED },
                0,
            );
        }

        let mut top = b.y + PAGE_HEAD + 4.;
        if let Some(message) = problem {
            let bar = r(b.x, top, b.w, 54.);
            self.d.box_(bar, 14., 0xfffff1dc, 0);
            let issues = self
                .a
                .tools
                .iter()
                .enumerate()
                .filter_map(|(i, tool)| {
                    let v = self.a.resolution(i);
                    (v.source == VersionSource::Current
                        && !matches!(
                            v.status,
                            VersionStatus::Installed | VersionStatus::Unavailable
                        ))
                    .then(|| {
                        format!(
                            "{} {}",
                            tool.name,
                            v.version.unwrap_or(choose("Unspecified", "未指定"))
                        )
                    })
                })
                .collect::<Vec<_>>()
                .join(choose(", ", "、"));
            let width = b.w - 32. - if count > 0 { 122. } else { 0. };
            self.d.label(
                r(
                    bar.x + 16.,
                    bar.y + if issues.is_empty() { 0. } else { 5. },
                    width,
                    if issues.is_empty() { bar.h } else { 23. },
                ),
                &message,
                Text::BODY_MEDIUM,
                0xff754d20,
                0,
            );
            self.d.label(
                r(bar.x + 16., bar.y + 27., width, 22.),
                &issues,
                Text::NOTE,
                MUTED,
                0,
            );
            if count > 0 && !unavailable {
                self.button(
                    InstallProjectAll,
                    r(bar.x + bar.w - 122., bar.y + 10., 112., 34.),
                    choose("Install all", "一键安装"),
                    "",
                    if self.a.project_can_install() {
                        Button::Primary
                    } else {
                        Button::Disabled
                    },
                );
            }
            top += bar.h + 10.;
        }
        self.project_tools(r(b.x, top, b.w, b.y + b.h - top));
    }

    fn project_picker(&mut self, id: Action, b: R, label: &str, font: Text, ink: u32) {
        let title = id == Projects;
        self.hit(id, b);
        let open = matches!(
            (id, self.a.modal),
            (Draft, Some(Modal::Draft)) | (Projects, Some(Modal::Projects))
        );
        let hover = if open { 1. } else { self.hover(id) };
        let border = if open && !title { PRIMARY } else { 0 };
        self.d.box_(
            b,
            7.,
            mix(if title { BG } else { SOFT }, HOVER, hover),
            border,
        );
        let pad = if title { 5. } else { 10. };
        self.d
            .label(r(b.x + pad, b.y, b.w - pad - 30., b.h), label, font, ink, 0);
        let saved = self.d.g.save();
        self.d.g.translate(b.x + b.w - 15., b.y + b.h / 2.);
        if open {
            self.d
                .g
                .rotate(180. * (self.a.start.elapsed().as_secs_f32() / 0.225).min(1.));
        }
        self.d.icon("down", r(-8., -8., 16., 16.), MUTED);
        self.d.g.restore(saved);
        self.ring(id, b, 7.);
    }

    fn project_tools(&mut self, b: R) {
        const HEAD: f32 = 33.;
        const ROW: f32 = 52.;
        let order = self.a.project_tools();
        let rows = (((b.h - HEAD - 34.) / ROW).floor().max(1.) as usize).min(order.len());
        self.a.projects.visible_rows = rows;
        let max_offset = order.len() - rows;
        self.a.projects.row_offset = self.a.projects.row_offset.min(max_offset);
        let height = HEAD + ROW * rows as f32 + 4.;
        self.d.box_(r(b.x, b.y, b.w, height), 16., PAPER, LINE);
        let left = b.x + 16.;
        let right = b.x + b.w - 16. - if max_offset > 0 { 12. } else { 0. };
        // Keep the version next to its tool; the source column absorbs extra width.
        let picker_x = left + (right - left - 356.).clamp(110., 200.);
        let source_x = picker_x + 158.;
        let end_w = 104.;
        for (x, w, title, align) in [
            (left, 100., choose("Tool", "工具"), 0),
            (picker_x, 142., choose("Version", "版本"), 0),
            (source_x, 89., choose("Source", "来源"), 0),
            (right - end_w, end_w, choose("Status", "状态"), 2),
        ] {
            self.d.label(
                r(x, b.y + 1., w, HEAD - 1.),
                title,
                Text::NOTE,
                MUTED,
                align,
            );
        }
        for (slot, &i) in order
            .iter()
            .skip(self.a.projects.row_offset)
            .take(rows)
            .enumerate()
        {
            let y = b.y + HEAD + ROW * slot as f32;
            self.d.line(left, y, right, y, LINE, 1.);
            let cy = y + ROW / 2.;
            let result = self.a.resolution(i);
            let status = result.status;
            let source = result.source;
            let unset = source == VersionSource::None;
            let was_installed = result.version.is_some_and(|v| self.a.just_installed(i, v));
            let version = result
                .version
                .unwrap_or(choose("Unspecified", "未指定"))
                .to_owned();
            self.tool_art(i, r(left, cy - 19., 38., 38.), 0.);
            self.d.label(
                r(left + 49., y, picker_x - left - 56., ROW),
                &self.a.tools[i].name,
                if unset { Text::ITEM } else { Text::SECTION },
                if unset { MUTED } else { INK },
                0,
            );
            self.project_picker(
                self.a.project_picker_action(i),
                r(picker_x, cy - 17., 142., 34.),
                &version,
                Text::BODY,
                if unset { MUTED } else { INK },
            );
            self.d.label(
                r(source_x, y, right - end_w - source_x - 4., ROW),
                source.label(),
                Text::NOTE,
                MUTED,
                0,
            );
            let end = r(right - end_w, cy - 16., end_w, 32.);
            let local_fix = (!self.a.tools[i].official() || self.a.has_legacy_rule(i))
                && matches!(status, VersionStatus::NoOfficial | VersionStatus::Broken);
            let repair = status == VersionStatus::Broken
                && matches!(source, VersionSource::Current | VersionSource::Parent);
            if (local_fix || repair || status == VersionStatus::Missing)
                && self.a.project_can_install()
            {
                let label = if local_fix {
                    if self
                        .a
                        .custom
                        .catalog
                        .rules
                        .contains_key(&self.a.tools[i].id)
                    {
                        choose("Import", "导入版本")
                    } else {
                        choose("Add tool", "添加工具")
                    }
                } else if source == VersionSource::Parent {
                    choose("Go to parent", "前往上级")
                } else if repair {
                    choose("Reinstall", "重新安装")
                } else {
                    choose("Install", "安装")
                };
                let width = (self.d.text_width(label, Text::BODY).ceil() + 26.).min(end_w);
                self.button(
                    ProjectFix(i),
                    r(right - width, end.y, width, end.h),
                    label,
                    "",
                    Button::Accent,
                );
            } else {
                let saved = self.a.just_saved() && i == self.a.tool;
                let label = if saved {
                    choose("Saved", "已保存")
                } else if was_installed {
                    choose("Just installed", "刚安装")
                } else if status == VersionStatus::None {
                    "—"
                } else {
                    status.label()
                };
                if status == VersionStatus::Installed {
                    let width = self.d.text_width(label, Text::NOTE).ceil();
                    self.d
                        .box_(r(right - width - 13., cy - 3., 6., 6.), 3., SUCCESS, 0);
                }
                self.d
                    .label(end, label, Text::NOTE, project_status_color(status), 2);
            }
        }
        self.page_scrollbar(
            r(b.x + b.w - 19., b.y + HEAD + 4., 14., height - HEAD - 14.),
            rows as f32,
            order.len() as f32,
            self.a.projects.row_offset,
            max_offset,
        );
        self.d.label(
            r(b.x + 2., b.y + height + 4., b.w - 4., 26.),
            choose(
                "Version changes here apply only to this folder.",
                "在此选择版本只会修改当前目录的配置。",
            ),
            Text::NOTE,
            MUTED,
            0,
        );
    }
    fn language_picker(&mut self, b: R) {
        self.d.box_(b, 16., PAPER, LINE);
        let width = 108.;
        let x = b.x + b.w - 16. - 2. * width - 6.;
        self.setting_text(
            b.x,
            b.y,
            x - b.x - 8.,
            b.h,
            choose("Language", "语言"),
            choose(
                "Applies to Cart and new terminals.",
                "应用于 Cart 和新打开的终端。",
            ),
            "language",
        );
        for (index, language) in [Language::English, Language::SimplifiedChinese]
            .into_iter()
            .enumerate()
        {
            let selected = language == Language::current();
            let kind = if selected {
                Button::Accent
            } else if self.a.settings_writing {
                Button::Disabled
            } else {
                Button::Secondary
            };
            self.button(
                SetLanguage(language),
                r(
                    x + index as f32 * (width + 6.),
                    b.y + (b.h - 34.) / 2.,
                    width,
                    34.,
                ),
                language.name(),
                if selected { "check" } else { "" },
                kind,
            );
        }
    }
    fn settings(&mut self, b: R) {
        let tight = b.h < 500.;
        let hdr = if tight { 42. } else { 58. };
        self.d.label(
            r(b.x, b.y, 180., hdr),
            choose("Settings", "设置"),
            Text::PAGE,
            INK,
            0,
        );
        let status = self
            .a
            .settings_status
            .as_ref()
            .and_then(|status| status.as_ref().ok());
        let busy = self.a.settings_work;
        let show_busy = busy && self.a.settings_delay.elapsed();
        let has_cli = status.is_some_and(|state| state.cli);
        let has_directory = status.is_some();
        let directory = status
            .map(|state| state.directory.display().to_string())
            .unwrap_or_else(|| {
                self.a
                    .settings_status
                    .as_ref()
                    .and_then(|status| status.as_ref().err())
                    .cloned()
                    .unwrap_or_else(|| {
                        if show_busy {
                            choose("Loading…", "正在读取…").into()
                        } else {
                            String::new()
                        }
                    })
            });
        for (index, (action, name, icon, enabled)) in [
            (
                SettingsDetails,
                choose("Details", "查看详情"),
                "",
                status.is_some(),
            ),
            (
                Diagnose,
                choose("Diagnose", "项目诊断"),
                "",
                has_cli && self.a.root.is_ok(),
            ),
            (
                Refresh,
                if show_busy {
                    choose("Working…", "处理中…")
                } else {
                    choose("Refresh", "刷新状态")
                },
                "refresh",
                true,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            self.button(
                action,
                r(
                    b.x + b.w - 304. + index as f32 * 103.,
                    b.y + (hdr - 36.) / 2.,
                    98.,
                    36.,
                ),
                name,
                icon,
                if busy || !enabled {
                    Button::Disabled
                } else {
                    Button::Quiet
                },
            );
        }
        let mut y = b.y + hdr + 3.;
        let language_h = if tight { 46. } else { 66. };
        self.language_picker(r(b.x, y, b.w, language_h));
        y += language_h + 8.;
        let rh = if tight { 40. } else { 61. };
        self.d.box_(r(b.x, y, b.w, 32. + 2. * rh), 16., PAPER, LINE);
        let terminal = choose("Terminal integration", "终端集成");
        let terminal_w = self.d.text_width(terminal, Text::NOTE).ceil();
        self.d.label(
            r(b.x + 15., y + 3., terminal_w, 27.),
            terminal,
            Text::NOTE,
            MUTED,
            0,
        );
        let shared_error = self
            .a
            .settings_status
            .as_ref()
            .and_then(|s| s.as_ref().ok())
            .filter(|state| {
                !state.profile.editable
                    && !state.background.editable
                    && !state.profile.detail.is_empty()
                    && state.profile.detail == state.background.detail
            });
        if let Some(state) = shared_error {
            self.d.label(
                r(b.x + 27. + terminal_w, y + 3., b.w - 43. - terminal_w, 27.),
                &state.profile.detail,
                Text::NOTE,
                WARNING,
                0,
            );
        }
        let shared_error = shared_error.is_some();
        y += 31.;
        for (i, ic) in ["terminal", "refresh"].into_iter().enumerate() {
            if i == 1 {
                self.d.line(b.x + 1., y, b.x + b.w - 1., y, LINE, 1.);
            }
            let setting = self.a.setting(i);
            let editable = setting.is_some_and(|setting| setting.editable);
            let loading = setting.is_none() && busy;
            let availability = if editable || loading && !show_busy {
                ""
            } else if loading {
                choose("Loading", "读取中")
            } else {
                choose("Unavailable", "不可用")
            };
            let availability_w = self.d.text_width(availability, Text::NOTE).ceil();
            self.setting_text(
                b.x,
                y,
                b.w - 80. - availability_w,
                rh,
                setting_name(i),
                if shared_error {
                    ""
                } else if editable && self.a.showing_inline(Toggle(i)) {
                    if i == 0 {
                        choose(
                            "Reopen PowerShell to apply changes.",
                            "重新打开 PowerShell 后生效。",
                        )
                    } else {
                        choose(
                            "Reopen PowerShell sessions using Cart.",
                            "请重新打开已激活 Cart 的 PowerShell。",
                        )
                    }
                } else {
                    setting.map_or(
                        if show_busy {
                            choose("Loading…", "正在读取…")
                        } else if busy {
                            ""
                        } else {
                            choose("Cannot read settings", "无法读取设置")
                        },
                        |setting| setting.detail.as_str(),
                    )
                },
                ic,
            );
            let sw = r(b.x + b.w - 60., y + (rh - 26.) / 2., 44., 26.);
            if editable && !busy {
                self.hit(Toggle(i), sw.inset(-4.));
            }
            let val = self.a.switches[i];
            self.d
                .box_(sw.inset(-2. * self.hover(Toggle(i))), 16., SOFT, 0);
            self.d.box_(sw, 13., mix(SWITCH_OFF, PRIMARY, val), 0);
            self.d.box_(
                r(sw.x + 4. + 18. * val, sw.y + 4., 18., 18.).inset(self.press(Toggle(i))),
                9.,
                PAPER,
                0,
            );
            self.ring(Toggle(i), sw.inset(-4.), 15.);
            if !availability.is_empty() {
                self.d.label(
                    r(sw.x - 10. - availability_w, y, availability_w, rh),
                    availability,
                    Text::NOTE,
                    MUTED,
                    2,
                );
            }
            y += rh;
        }
        y += 8.;
        let updates_h = if tight { 45. } else { 58. };
        self.cart_update_settings(r(b.x, y, b.w, updates_h));
        y += updates_h + 8.;
        let title_h = if tight { 24. } else { 28. };
        let gap = if tight { 4. } else { 6. };
        let row_h = if tight { 20. } else { 22. };
        let path_h = title_h + gap + 2. * row_h + 8.;
        self.d.box_(r(b.x, y, b.w, path_h), 16., PAPER, LINE);
        self.setting_icon(b.x, y, path_h - 8., "folder");
        self.d.label(
            r(b.x + 63., y, b.w - 79., title_h),
            choose("Install locations", "安装位置"),
            Text::ITEM,
            INK,
            0,
        );
        let root = self
            .a
            .root
            .as_ref()
            .map(|p| p.display().to_string())
            .map_err(Clone::clone);
        let first_row = y + title_h + gap;
        let program = choose("Program folder", "程序目录");
        let tools = choose("Tools folder", "工具目录");
        let label_w = self
            .d
            .text_width(program, Text::NOTE)
            .max(self.d.text_width(tools, Text::NOTE))
            .ceil()
            + 12.;
        for (id, title, value, valid, top) in [
            (
                PathId::Program,
                program,
                directory,
                has_directory,
                first_row,
            ),
            (
                PathId::Root,
                tools,
                root.clone().unwrap_or_else(|e| e),
                root.is_ok(),
                first_row + row_h,
            ),
        ] {
            self.d.label(
                r(b.x + 63., top, label_w, row_h),
                title,
                Text::NOTE,
                MUTED,
                0,
            );
            let area = r(b.x + 63. + label_w, top, b.w - 79. - label_w, row_h);
            if valid {
                self.path_link(id, area, &value);
            } else {
                self.d.label(area, &value, Text::NOTE, MUTED, 0);
            }
        }
    }
    fn cart_update_settings(&mut self, b: R) {
        let automatic = self.a.updates.automatic.as_ref();
        let checking = self.a.updates.checking;
        let status = if let Some(Err(error)) = automatic {
            error.clone()
        } else if self.a.updates.current {
            choose("Up to date", "已是最新版").into()
        } else {
            String::new()
        };
        let version = cart::CART_VERSION;
        self.d.box_(b, 16., PAPER, LINE);
        self.setting_text(
            b.x,
            b.y,
            b.w - 275.,
            b.h,
            &format!("Cart {version}"),
            &status,
            "refresh",
        );
        let y = b.y + (b.h - 32.) / 2.;
        let enabled = matches!(automatic, Some(Result::Ok(true)));
        self.button(
            ToggleCartUpdates,
            r(b.x + b.w - 263., y, 132., 32.),
            if enabled {
                choose("Auto-check on", "自动检查已开启")
            } else {
                choose("Auto-check off", "自动检查已关闭")
            },
            "",
            if self.a.updates.saving || !matches!(automatic, Some(Result::Ok(_))) {
                Button::Disabled
            } else if enabled {
                Button::Accent
            } else {
                Button::Secondary
            },
        );
        self.button(
            CheckCartUpdates,
            r(b.x + b.w - 123., y, 107., 32.),
            if checking {
                choose("Checking…", "正在检查…")
            } else {
                choose("Check now", "立即检查")
            },
            "",
            if checking {
                Button::Disabled
            } else {
                Button::Secondary
            },
        );
    }
    fn setting_icon(&self, x: f32, y: f32, h: f32, ic: &str) {
        let box_ = r(x + 15., y + (h - 36.) / 2., 36., 36.);
        self.d.box_(box_, 12., SOFT, 0);
        self.d.icon(ic, box_.inset(8.), MUTED);
    }
    fn setting_text(&self, x: f32, y: f32, w: f32, h: f32, s: &str, desc: &str, ic: &str) {
        self.setting_icon(x, y, h, ic);
        if desc.is_empty() {
            self.d
                .label(r(x + 63., y, w - 66., h), s, Text::ITEM, INK, 0);
            return;
        }
        self.d
            .label(r(x + 63., y + 1., w - 66., h * 0.55), s, Text::ITEM, INK, 0);
        self.d.label(
            r(x + 63., y + h * 0.53, w - 66., h * 0.42),
            desc,
            Text::NOTE,
            MUTED,
            0,
        );
    }
    fn directory_list(&mut self, area: R, rows: usize, rh: f32) {
        let (base, total) = match self.a.projects.tree.children() {
            Result::Ok((base, total)) if total > 0 => (base, total),
            result => {
                self.a.overlay_max_scroll = 0;
                let (message, ink) = match result {
                    Err(FolderPlaceholder::Loading) if !self.a.folder_delay.elapsed() => return,
                    Err(FolderPlaceholder::Loading) => {
                        (choose("Loading…", "正在读取…").into(), MUTED)
                    }
                    Err(FolderPlaceholder::Error(error)) => (
                        format_message!("Cannot read folder: {error}", "无法读取：{error}"),
                        DANGER,
                    ),
                    _ if self.a.projects.picking_executable => (
                        choose("No subfolders or .exe files.", "没有子目录或 .exe 文件。").into(),
                        MUTED,
                    ),
                    _ => (
                        choose(
                            "No subfolders. You can select this folder.",
                            "没有下一级目录，可直接选择当前目录。",
                        )
                        .into(),
                        MUTED,
                    ),
                };
                self.d.label(area.inset(16.), &message, Text::NOTE, ink, 1);
                return;
            }
        };
        self.a.overlay_max_scroll = total.saturating_sub(rows);
        self.a.overlay_scroll = self.a.overlay_scroll.min(self.a.overlay_max_scroll);
        let width = area.w - if total > rows { 40. } else { 24. };
        for slot in 0..rows.min(total) {
            let id = base + self.a.overlay_scroll + slot;
            let Some(path) = self.a.projects.tree.path(id) else {
                continue;
            };
            let name = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy();
            let row = r(area.x + 12., area.y + slot as f32 * rh, width, rh - 2.);
            let file = self.a.projects.tree.is_executable(id);
            let selected = file && self.a.address_path() == path;
            let current = file && self.a.shortcuts.executable_path() == Some(path.as_path());
            let action = if file { FolderRow(id) } else { EnterFolder(id) };
            self.hit(action, row);
            self.d.box_(
                row,
                9.,
                if selected {
                    PRIMARY_SELECTED
                } else {
                    mix(PAPER, PRIMARY_SOFT, self.hover(action))
                },
                0,
            );
            let y = row.y + row.h / 2.;
            self.d.icon(
                if file { "terminal" } else { "folder" },
                r(row.x + 10., y - 9., 18., 18.),
                PRIMARY,
            );
            self.d.label(
                r(
                    row.x + 40.,
                    row.y,
                    row.w - if current { 148. } else { 80. },
                    row.h,
                ),
                &name,
                Text::BODY,
                INK,
                0,
            );
            if current {
                self.d.label(
                    r(row.x + row.w - 104., row.y, 72., row.h),
                    choose("Current", "当前配置"),
                    Text::NOTE,
                    PRIMARY,
                    2,
                );
            }
            if !file || selected {
                self.d.icon(
                    if file { "check" } else { "next" },
                    r(row.x + row.w - 26., y - 7., 14., 14.),
                    MUTED,
                );
            }
            self.ring(action, row, 9.);
        }
        self.popover_scrollbar(area, rows, false);
    }
    pub fn popover(&mut self, m: Modal, t: f32) {
        let anchor = match m {
            Modal::Quick => Quick(self.a.tool),
            Modal::Draft => Draft,
            Modal::Projects => Projects,
            Modal::Shortcuts => LaunchPicker,
            _ => Folder,
        };
        let Some(b) = self
            .a
            .hits
            .iter()
            .find(|(id, _)| *id == anchor)
            .map(|v| v.1)
            .or_else(|| (m == Modal::Folder).then_some(self.clip))
        else {
            self.a.dismiss();
            return;
        };
        if m == Modal::Shortcuts {
            self.shortcut_menu(b, t);
            return;
        }
        let folder = m == Modal::Folder;
        let executable = self.a.projects.picking_executable;
        let direct_path = executable && self.a.shortcuts.direct_path;
        let items: Vec<String> = match m {
            Modal::Draft | Modal::Quick => self.a.project_choices(),
            Modal::Projects => self
                .a
                .projects
                .saved
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            Modal::Folder => Vec::new(),
            _ => Vec::new(),
        };
        let tool = self.a.tool;
        let draft = m == Modal::Draft;
        let quick = m == Modal::Quick;
        let location = if draft {
            self.a.resolution(tool).location.map(|s| s.into_owned())
        } else {
            None
        };
        let removable = draft && self.a.own_project_entry().is_some();
        let inherited = draft && self.a.resolution(tool).source == VersionSource::Parent;
        let pin = draft && !removable && self.a.can_save_project();
        let tree = self.a.projects.tree_view;
        let rh = if folder {
            if tree { 32. } else { 42. }
        } else if m == Modal::Projects {
            48.
        } else {
            37.
        };
        let head = if folder {
            124.
        } else if location.is_some() {
            62.
        } else {
            36.
        };
        let foot = if folder {
            68.
        } else if m == Modal::Projects {
            if self.a.error.is_empty() { 48. } else { 76. }
        } else {
            8. + 37.
                * (usize::from(self.a.tools[tool].official())
                    + usize::from(removable || inherited)
                    + usize::from(pin)) as f32
        };
        let width = if folder {
            560f32.min(self.w - 20.)
        } else if draft || m == Modal::Projects {
            300.
        } else {
            235.
        };
        let rows = if folder {
            ((self.h - head - foot - 44.) / rh).floor().clamp(4., 9.) as usize
        } else {
            let space = (b.y.max(self.h - b.y - b.h) - head - foot - 14.).max(rh);
            let limit = if m == Modal::Projects { 4 } else { 6 };
            items
                .len()
                .clamp(1, ((space / rh).floor() as usize).clamp(1, limit))
        };
        let height = head + rh * rows as f32 + foot;
        let anchor_x = if folder { (self.w - width) / 2. } else { b.x };
        let x = anchor_x.clamp(8., (self.w - width - 8.).max(8.));
        let y = if folder {
            (self.h - height) / 2.
        } else if b.y + b.h + height + 6. <= self.h - 8. {
            b.y + b.h + 6.
        } else {
            (b.y - height - 6.).max(8.)
        };
        let panel = r(
            x,
            y + (1. - t) * if y < b.y { 5. } else { -5. },
            width,
            height,
        );
        self.a.hits.clear();
        self.a.edit = None;
        self.clip = r(0., 0., self.w, self.h);
        // Only clicks outside the panel dismiss it, including during the opening animation.
        let right = panel.x + panel.w;
        let bottom = panel.y + panel.h;
        for outside in [
            r(0., 0., self.w, panel.y),
            r(0., bottom, self.w, self.h - bottom),
            r(0., panel.y, panel.x, panel.h),
            r(right, panel.y, self.w - right, panel.h),
        ] {
            self.hit(Cancel, outside);
        }
        if folder {
            self.d
                .box_(self.clip, 0., with_alpha(INK, (65. * t) as u8), 0);
        }
        self.shadow(panel, 16., 2.);
        self.d.box_(panel, 16., PAPER, LINE);
        let yy = panel.y + head;
        if folder {
            self.d.label(
                r(x + 19., panel.y + 10., width - 160., 30.),
                if direct_path {
                    self.a.shortcuts.name(self.a.shortcuts.selected)
                } else if executable {
                    choose("Choose executable", "选择可执行文件")
                } else {
                    choose("Choose project folder", "选择项目目录")
                },
                Text::DIALOG,
                INK,
                0,
            );
            self.button(
                Cancel,
                r(x + width - 47., panel.y + 9., 32., 32.),
                "",
                "close",
                Button::Quiet,
            );
            self.field(
                Address,
                r(x + 15., panel.y + 47., width - 103., 35.),
                if executable {
                    choose(
                        "Enter a folder or .exe path",
                        "输入或粘贴目录或 .exe 文件路径",
                    )
                } else {
                    choose("Enter or paste a folder path", "输入或粘贴目录路径")
                },
            );
            self.button(
                Locate,
                r(x + width - 80., panel.y + 47., 66., 35.),
                choose("Go", "定位"),
                "",
                Button::Accent,
            );
            self.button(
                FolderView,
                r(x + width - 139., panel.y + 9., 88., 31.),
                if tree {
                    choose("List", "列表视图")
                } else {
                    choose("Tree", "目录树")
                },
                "",
                Button::Quiet,
            );
            let mut left = x + 14.;
            if !tree {
                self.button(
                    Drives,
                    r(left, panel.y + 87., 67., 30.),
                    choose("This PC", "此电脑"),
                    "",
                    Button::Quiet,
                );
                if self.a.projects.tree.selected.is_some() {
                    self.d
                        .icon("next", r(left + 67., panel.y + 96., 13., 13.), MUTED);
                }
                left += 83.;
            }
            if let Some(path) = self.a.projects.tree.selected.clone() {
                for (depth, p) in path
                    .ancestors()
                    .take(4)
                    .enumerate()
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                {
                    let label = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy();
                    let w = (self.d.text_width(&label, Text::BODY) + 18.).clamp(44., 98.);
                    self.button(
                        Ancestor(depth),
                        r(left, panel.y + 87., w, 30.),
                        &label,
                        "",
                        Button::Quiet,
                    );
                    left += w;
                    if depth > 0 {
                        self.d.icon("next", r(left, panel.y + 96., 13., 13.), MUTED);
                        left += 16.;
                    }
                }
            }
        } else {
            let title = if quick {
                format_message!(
                    "Change {} default",
                    "切换 {} 默认版本",
                    self.a.tools[tool].name
                )
            } else if draft {
                format_message!(
                    "{} · This folder",
                    "{} · 当前目录版本",
                    self.a.tools[tool].name
                )
            } else {
                choose("My projects", "我的项目").into()
            };
            self.d.label(
                r(x + 14., panel.y + 6., width - 26., 26.),
                &title,
                Text::NOTE,
                MUTED,
                0,
            );
            if let Some(path) = location {
                self.path_link(
                    PathId::Source,
                    r(x + 14., panel.y + 32., width - 28., 24.),
                    &path,
                );
            }
        }
        if (draft || quick) && items.is_empty() {
            self.d.label(
                r(x + 8., yy, width - 16., rh),
                choose("No local versions available", "暂无可用的本机版本"),
                Text::NOTE,
                MUTED,
                1,
            );
        }
        let mut action_y = yy + rows as f32 * rh;
        if pin {
            self.button(
                Save,
                r(x + 7., action_y, width - 14., 35.),
                choose("Pin to this folder", "固定到当前目录"),
                "",
                Button::Quiet,
            );
            action_y += 37.;
        }
        if removable || inherited {
            self.button(
                if removable { Remove } else { ProjectSource },
                r(x + 7., action_y, width - 14., 35.),
                if removable {
                    choose("Remove override", "取消当前目录设置")
                } else {
                    choose("Open parent", "打开上级目录")
                },
                "",
                Button::Quiet,
            );
            action_y += 37.;
        }
        if !folder && m != Modal::Projects && self.a.tools[tool].official() {
            self.button(
                ProjectOfficial,
                r(x + 7., action_y, width - 14., 35.),
                choose("Install another version", "安装其他版本"),
                "plus",
                Button::Accent,
            );
        }
        if m == Modal::Projects {
            self.button(
                Folder,
                r(x + 7., action_y + 3., width - 14., 35.),
                choose("Add project", "添加项目"),
                "plus",
                Button::Accent,
            );
        }
        if items.is_empty() && m == Modal::Projects {
            self.d.label(
                r(x + 8., yy, width - 16., rh),
                choose("No saved projects", "还没有添加项目"),
                Text::NOTE,
                MUTED,
                1,
            );
        }
        if folder {
            let area = r(x, yy, width, rows as f32 * rh);
            self.a.projects.folder_area = Some(area);
            if tree {
                self.directory_tree(area, rows, rh);
            } else {
                self.directory_list(area, rows, rh);
            }
            let bottom = panel.y + height - 52.;
            let reset = direct_path
                && !self.a.shortcuts.selected.is_custom()
                && self.a.shortcuts.manual(self.a.shortcuts.selected)
                && self.a.error.is_empty()
                && !self.a.projects.navigating();
            let hint = if self.a.projects.navigating() && self.a.folder_delay.elapsed() {
                choose("Checking path…", "正在检查路径…")
            } else if !self.a.error.is_empty() {
                &self.a.error
            } else if reset {
                ""
            } else if direct_path
                && self.a.shortcuts.selected
                    == cart::gui_service::project_launch::Target::ClaudeDesktop
            {
                choose(
                    "Choose Claude Code (claude.exe).",
                    "请选择 Claude Code 启动器（claude.exe）。",
                )
            } else if direct_path {
                choose(
                    "Select an .exe to save this shortcut.",
                    "选择 .exe 文件后直接保存配置。",
                )
            } else if executable {
                choose(
                    "Select an .exe file or double-click to confirm.",
                    "选择 .exe 文件，双击可直接确认。",
                )
            } else if tree {
                choose(
                    "Click to select, double-click to confirm",
                    "单击选中，双击确认，点击箭头展开目录",
                )
            } else if self.a.address.is_empty() {
                choose(
                    "Choose a drive or paste a folder path",
                    "选择磁盘或粘贴目录路径",
                )
            } else {
                &self.a.address
            };
            self.d.label(
                r(x + 18., bottom, width - 220., 36.),
                hint,
                Text::NOTE,
                if self.a.error.is_empty() {
                    MUTED
                } else {
                    DANGER
                },
                0,
            );
            if reset {
                self.button(
                    LaunchReset,
                    r(x + 15., bottom, 150., 36.),
                    choose("Use detection", "恢复自动检测"),
                    "refresh",
                    Button::Quiet,
                );
            }
            self.button(
                Cancel,
                r(x + width - 198., bottom, 66., 36.),
                choose("Cancel", "取消"),
                "",
                Button::Quiet,
            );
            let directory = executable
                && self.a.projects.tree.selected.as_deref() == Some(self.a.address_path());
            self.button(
                Ok,
                r(x + width - 126., bottom, 110., 36.),
                if !executable {
                    choose("Select folder", "选择此目录")
                } else if directory && tree {
                    choose("Open folder", "打开目录")
                } else if direct_path {
                    choose("Save", "选择并保存")
                } else {
                    choose("Select file", "选择文件")
                },
                "",
                if self.a.projects.navigating()
                    || self.a.address.trim().is_empty()
                    || (directory && !tree)
                {
                    Button::Disabled
                } else {
                    Button::Primary
                },
            );
            return;
        }
        self.version_options(m, items, r(x, yy, width, rows as f32 * rh), rows, rh, panel);
    }
    fn directory_tree(&mut self, area: R, rows: usize, rh: f32) {
        let (x, yy, width) = (area.x, area.y, area.w);
        let total = self.a.projects.tree.len;
        let max_scroll = total.saturating_sub(rows);
        self.a.overlay_max_scroll = max_scroll;
        self.a.overlay_scroll = self.a.overlay_scroll.min(max_scroll);
        if self.a.projects.tree.reveal_selected {
            if let Some(index) = self.a.projects.tree.selected_index() {
                let start = self.a.overlay_scroll;
                if index < start || index >= start + rows {
                    self.a.overlay_scroll = index.saturating_sub(rows / 3).min(max_scroll);
                }
                self.a.projects.tree.reveal_selected = false;
            } else if self.a.projects.tree.pending == 0 {
                self.a.projects.tree.reveal_selected = false;
            }
        }
        let row_w = width
            - if self.a.overlay_max_scroll > 0 {
                29.
            } else {
                10.
            };
        for slot in 0..rows {
            let index = self.a.overlay_scroll + slot;
            let Some(entry) = self.a.projects.tree.row(index) else {
                break;
            };
            let row = r(x + 5., yy + slot as f32 * rh, row_w, rh - 1.);
            if let Some(placeholder) = &entry.placeholder {
                let tx = row.x + 26. + entry.depth as f32 * 16.;
                let (label, ink) = match placeholder {
                    FolderPlaceholder::Loading if !self.a.folder_delay.elapsed() => continue,
                    FolderPlaceholder::Loading => {
                        (choose("Loading…", "正在读取…").to_owned(), MUTED)
                    }
                    FolderPlaceholder::Error(error) => (
                        format_message!("Cannot read folder: {error}", "无法读取：{error}"),
                        DANGER,
                    ),
                };
                self.d.label(
                    r(tx, row.y, row.x + row.w - tx - 8., row.h),
                    &label,
                    Text::NOTE,
                    ink,
                    0,
                );
                continue;
            }
            let file = self.a.projects.tree.is_executable(entry.id);
            let on = if self.a.projects.picking_executable {
                self.a.address_path() == entry.path
            } else {
                entry.selected
            };
            let row_id = FolderRow(entry.id);
            let toggle_id = FolderToggle(entry.id);
            self.hit(row_id, row);
            let indent = 2. + entry.depth as f32 * 16.;
            let toggle = r(row.x + indent, row.y, 22., row.h);
            if entry.has_children {
                self.hit(toggle_id, toggle);
            }
            let hover = self.hover(row_id).max(self.hover(toggle_id));
            self.d.box_(
                row,
                7.,
                if on {
                    PRIMARY_SELECTED
                } else {
                    mix(PAPER, SOFT, hover)
                },
                0,
            );
            if entry.has_children {
                self.d.icon(
                    if entry.expanded { "down" } else { "next" },
                    r(toggle.x + 4., row.y + (row.h - 14.) / 2., 14., 14.),
                    if on {
                        PRIMARY
                    } else {
                        mix(MUTED, INK, self.hover(toggle_id))
                    },
                );
            }
            let label = if entry.depth == 0 {
                entry.path.to_string_lossy().into_owned()
            } else {
                entry
                    .path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| entry.path.to_string_lossy().into_owned())
            };
            self.d.icon(
                if file { "terminal" } else { "folder" },
                r(toggle.x + 24., row.y + 7., 17., 17.),
                PRIMARY,
            );
            let tx = toggle.x + 48.;
            self.d.label(
                r(tx, row.y, row.x + row.w - tx - 8., row.h),
                &label,
                Text::BODY,
                INK,
                0,
            );
            self.ring(row_id, row, 7.);
        }
        if self.a.overlay_max_scroll > 0 {
            let area = r(x, yy, width, rows as f32 * rh);
            self.overlay_arrows(area);
            self.popover_scrollbar(area, rows, true);
        }
    }
    fn version_options(
        &mut self,
        m: Modal,
        items: Vec<String>,
        area: R,
        rows: usize,
        rh: f32,
        panel: R,
    ) {
        let (x, yy, width, height) = (area.x, area.y, area.w, panel.h);
        let tool = self.a.tool;
        let version = matches!(m, Modal::Draft | Modal::Quick);
        self.a.overlay_max_scroll = items.len().saturating_sub(rows);
        self.a.overlay_scroll = self.a.overlay_scroll.min(self.a.overlay_max_scroll);
        for (idx, s) in items
            .iter()
            .enumerate()
            .skip(self.a.overlay_scroll)
            .take(rows)
        {
            let id = Choice(idx);
            let remove = RemoveSavedProject(idx);
            let show_remove =
                m == Modal::Projects && matches!(self.a.hover, Some(a) if a == id || a == remove);
            let row = r(
                x + 5.,
                yy + (idx - self.a.overlay_scroll) as f32 * rh,
                width
                    - if self.a.overlay_max_scroll > 0 {
                        29.
                    } else {
                        10.
                    },
                rh - 1.,
            );
            let on = match m {
                Modal::Quick => self.a.is_current(tool, s),
                Modal::Draft => *s == self.a.draft,
                Modal::Projects => {
                    self.a.projects.saved.get(idx) == self.a.projects.directory.as_ref().ok()
                }
                _ => false,
            };
            self.hit(id, row);
            self.d.box_(
                row,
                8.,
                if on {
                    PRIMARY_SOFT
                } else {
                    mix(PAPER, SOFT, self.hover(id).max(self.hover(remove)))
                },
                0,
            );
            let label = if m == Modal::Projects {
                std::path::Path::new(s)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(s)
            } else {
                s
            };
            if !version {
                self.d.icon(
                    "folder",
                    r(row.x + 7., row.y + (rh - 17.) / 2., 17., 17.),
                    if on { PRIMARY } else { MUTED },
                );
            }
            let tx = row.x + if version { 14. } else { 32. };
            let check_right = row.x + row.w - if show_remove { 48. } else { 0. };
            let project_text_width = check_right - tx - if on { 25. } else { 10. };
            let source = on && m == Modal::Draft;
            if source {
                let label = self.a.resolution(self.a.tool).source.label();
                self.d.label(
                    r(row.x + row.w - 110., row.y, 77., rh),
                    label,
                    Text::NOTE,
                    PRIMARY,
                    2,
                );
            }
            self.d.label(
                r(
                    tx,
                    row.y,
                    if m == Modal::Projects {
                        project_text_width
                    } else if source {
                        row.w - 130.
                    } else {
                        row.w - 48.
                    },
                    if m == Modal::Projects { 26. } else { rh },
                ),
                label,
                if on { Text::BODY_MEDIUM } else { Text::BODY },
                INK,
                0,
            );
            if m == Modal::Projects {
                self.d.label(
                    r(tx, row.y + 23., project_text_width, 21.),
                    s,
                    Text::NOTE,
                    MUTED,
                    0,
                );
            }
            if on {
                self.d.icon(
                    "check",
                    r(check_right - 23., row.y + (rh - 15.) / 2., 15., 15.),
                    PRIMARY,
                );
            }
            self.ring(id, row, 8.);
            if show_remove {
                self.button(
                    remove,
                    r(row.x + row.w - 52., row.y + (rh - 30.) / 2., 48., 30.),
                    choose("Remove", "移除"),
                    "",
                    Button::Quiet,
                );
            }
        }
        if self.a.overlay_max_scroll > 0 {
            let area = r(x, yy, width, rows as f32 * rh);
            if m == Modal::Projects {
                self.overlay_arrows(area);
            }
            self.popover_scrollbar(area, rows, m == Modal::Projects);
        }
        if m == Modal::Projects && !self.a.error.is_empty() {
            self.d.label(
                r(x + 8., panel.y + height - 27., width - 16., 24.),
                &self.a.error,
                Text::NOTE,
                DANGER,
                0,
            );
        }
    }
    pub fn dialog(&mut self, m: Modal, t: f32) {
        self.a.hits.clear();
        self.a.edit = None;
        self.clip = r(0., 0., self.w, self.h);
        self.d
            .box_(self.clip, 0., with_alpha(INK, (64. * t) as u8), 0);
        let i = self.a.tool;
        let tool = if m == Modal::Install {
            self.a.tools[i].official_name().to_owned()
        } else {
            self.a.tools[i].name.clone()
        };
        let v = self.a.selected.clone();
        let reinstall = self.a.installation(i, &v).is_some();
        let verb = if reinstall {
            choose("Reinstall", "重新安装")
        } else {
            choose("Install", "安装")
        };
        let w = 460f32.min(self.w - 28.);
        let cw = w - 42.;
        let head = 78.;
        let body_top = head + 13.;
        const FOOTER_GAP: f32 = 24.;
        const FOOTER: f32 = 50. + FOOTER_GAP;
        let path = self.a.install_path();
        let package = if path.is_some() && self.a.expanded {
            self.a.selected_package.as_ref().map(|pkg| {
                [
                    (
                        PathId::Package,
                        choose("File name", "文件名"),
                        Some(pkg.filename().to_owned()),
                    ),
                    (
                        PathId::Digest,
                        pkg.checksum_label(),
                        pkg.checksum().map(str::to_owned),
                    ),
                ]
            })
        } else {
            None
        };
        let mut install_height = body_top + 37. + 30. + FOOTER;
        // Leave room for at least one line of the target path and the footer.
        let package = package.map(|fields| {
            let max_height = ((self.h - 18. - install_height - 51.) / 2. - 6.).max(51.);
            fields.map(|(id, label, value)| {
                let height = value
                    .as_deref()
                    .map_or(51., |text| self.value_height(id, cw, text).min(max_height));
                install_height += height + 6.;
                (id, label, value, height)
            })
        });
        let path_height = if m == Modal::Install
            && let Some(path) = &path
        {
            // Keep the disclosure and footer in view as the path wraps.
            self.value_height(PathId::Target, cw, path)
                .min((self.h - 18. - install_height).max(51.))
        } else {
            0.
        };
        let mut variables = String::new();
        let (title, sub, height, accent): (String, &str, f32, bool) = match m {
            Modal::Manage(dialog) => self.manage_header(dialog),
            Modal::Pick => (
                choose("Choose a tool to install", "选择要安装的工具").into(),
                "",
                body_top + BUILTIN_COUNT.div_ceil(2) as f32 * 78. + 13.,
                false,
            ),
            Modal::Install => (
                format!("{verb} {tool} {v}"),
                if self
                    .a
                    .selected_package
                    .as_ref()
                    .is_some_and(|package| package.format_label() == "EXE")
                {
                    "Windows x64 · EXE"
                } else {
                    "Windows x64 · ZIP"
                },
                install_height + path_height,
                true,
            ),
            Modal::InstallProgress => {
                let task = self.a.task.as_ref().expect("active install task");
                let title = if task.close_offer {
                    choose("Quit Cart", "退出 Cart").into()
                } else {
                    match &task.confirmation {
                        Some(InstallConfirmation::Files(_)) => {
                            choose("Replace existing installation?", "确认覆盖已有安装").into()
                        }
                        Some(InstallConfirmation::Builtin(_)) => {
                            choose("Use the built-in tool?", "确认改用内置工具").into()
                        }
                        None => task.title.clone(),
                    }
                };
                (title, &task.target, 330., true)
            }
            Modal::InstallError => (
                choose("Installation failed", "安装任务失败").into(),
                "",
                330.,
                true,
            ),
            Modal::Info => {
                let height =
                    self.a
                        .selected_installation
                        .clone()
                        .as_ref()
                        .map_or(220., |install| {
                            let home = install.home.to_string_lossy();
                            let exe = install.exe.to_string_lossy();
                            body_top
                                + self.value_height(PathId::Home, cw, &home)
                                + 6.
                                + self.value_height(PathId::Exe, cw, &exe)
                                + FOOTER
                        });
                (
                    format_message!("{tool} {v} installation details", "{tool} {v} 安装详情"),
                    choose("Local installation", "本机安装记录"),
                    height,
                    true,
                )
            }
            Modal::Uninstall => (
                format_message!("Uninstall {tool} {v}", "卸载 {tool} {v}"),
                choose("Remove this installed version", "删除本机安装的这个版本"),
                350.,
                true,
            ),
            Modal::SetGlobal { .. } => {
                if let Some(preview) = &self.a.env_preview
                    && !preview.warnings.is_empty()
                {
                    variables.push_str(choose(
                        "Cart will overwrite existing values and try to restore them on undo.\n",
                        "已有变量将被覆盖，撤销时尝试恢复原值。\n",
                    ));
                    variables.push_str(&preview.warnings.join("\n"));
                    variables.push('\n');
                }
                variables.push_str(choose("Path (tool folder first)", "Path（工具目录置顶）"));
                if let Some(install) = &self.a.selected_installation {
                    for name in &install.home_env {
                        variables.push_str(choose(", ", "、"));
                        variables.push_str(name);
                    }
                }
                let height = self
                    .value_height(PathId::Environment, cw, &variables)
                    .min(111.);
                (
                    choose("Set global default", "设置全局默认版本").into(),
                    &tool,
                    body_top + 84. + height + FOOTER,
                    true,
                )
            }
            Modal::UndoGlobal => (
                choose("Clear global default", "撤销全局默认版本").into(),
                &tool,
                218.,
                true,
            ),
            Modal::Import => (
                format_message!("Import {tool} package", "导入 {tool} 安装包"),
                choose("Import from a local archive", "从本机压缩包导入工具"),
                365. + FOOTER_GAP,
                true,
            ),
            Modal::Log => (
                choose("Activity", "操作记录").into(),
                choose("This session", "本次会话"),
                335.,
                false,
            ),
            Modal::Rules => (
                choose("Edit tools.toml", "编辑 tools.toml").into(),
                choose("Rules are checked before saving", "保存前验证工具规则"),
                343.,
                false,
            ),
            Modal::SettingsReport => (self.a.settings_report_title.clone(), "", 385., false),
            Modal::Folder => (
                choose("Choose folder", "选择目录").into(),
                choose(
                    "Enter a Windows path or browse folders",
                    "输入 Windows 路径或浏览目录",
                ),
                369.,
                false,
            ),
            Modal::Projects => (
                choose("My projects", "我的项目").into(),
                choose("Saved folders", "已添加的目录"),
                298.,
                false,
            ),
            Modal::Shortcuts => unreachable!("rendered by popover"),
            Modal::ShortcutSettings => (
                choose("Configure executable", "配置可执行文件").into(),
                self.a.shortcuts.edit_target.map_or_else(
                    || choose("Add custom app", "添加自定义应用"),
                    |target| self.a.shortcuts.name(target),
                ),
                425.,
                false,
            ),
            Modal::Draft | Modal::Quick => (
                choose("Use a local version", "改用本机版本").into(),
                &tool,
                300.,
                true,
            ),
            Modal::Remove => (
                choose("Remove folder override", "撤销当前目录覆盖").into(),
                &tool,
                215.,
                true,
            ),
            Modal::ProjectInstall => (
                choose("Confirm project installation", "确认项目安装").into(),
                choose(
                    "This folder · Exact versions · Windows x64",
                    "当前目录 · 精确版本 · Windows x64",
                ),
                375.,
                false,
            ),
            Modal::ProjectDiagnostic => (
                choose("Project details", "项目操作详情").into(),
                "",
                315.,
                false,
            ),
        };
        let inline_error =
            !self.a.error.is_empty() && !matches!(m, Modal::InstallError | Modal::Rules);
        let h = (height + if inline_error { 26. } else { 0. }).min(self.h - 18.);
        let b = r((self.w - w) / 2., (self.h - h) / 2., w, h);
        let state = self.d.g.save();
        let zoom = 0.97 + 0.03 * t;
        self.d
            .g
            .translate(self.w / 2., self.h / 2. + 10. * (1. - t));
        self.d.g.scale(zoom, zoom);
        self.d.g.translate(-self.w / 2., -self.h / 2.);
        self.shadow(b, 22., 3.);
        self.d.box_(b, 22., PAPER, BORDER);
        let saved = self.d.g.save();
        self.d.g.clip(r(b.x, b.y, b.w, head));
        if accent {
            self.d
                .tool_panel(b.inset(1.), 21., 0, r(b.x - 97., b.y - 60., 280., 200.));
        } else {
            self.d.box_(b.inset(1.), 21., SOFT, 0);
        }
        self.d.g.restore(saved);
        let mark = r(b.x + 19., b.y + 15., 47., 47.);
        self.d.box_(mark, 14., 0xcfffffff, 0);
        if accent {
            self.tool_art(i, mark.inset(2.), 0.);
        } else {
            self.d.icon(
                match m {
                    Modal::Pick => "download",
                    Modal::Projects | Modal::Folder => "folder",
                    Modal::ShortcutSettings => "settings",
                    _ => "log",
                },
                mark.inset(12.),
                MUTED,
            );
        }
        let tx = b.x + 79.;
        self.d.label(
            r(
                tx,
                b.y + if sub.is_empty() { 16. } else { 9. },
                w - 132.,
                if sub.is_empty() { 46. } else { 37. },
            ),
            &title,
            Text::DIALOG,
            INK,
            0,
        );
        self.d
            .label(r(tx, b.y + 44., w - 126., 25.), sub, Text::NOTE, MUTED, 0);
        if !self.a.global_work
            && !self.a.projects.writing
            && self
                .a
                .task
                .as_ref()
                .is_none_or(|task| task.close_offer || (!task.committing() && !task.cancelling))
        {
            self.button(
                Cancel,
                r(b.x + w - 41., b.y + 12., 28., 28.),
                "",
                "close",
                Button::Secondary,
            );
        }
        let x = b.x + 21.;
        let y = b.y + body_top;
        let content_bottom = b.y + h - FOOTER - if inline_error { 26. } else { 0. };
        let mut ok = "";
        let mut cancel = choose("Cancel", "取消");
        match m {
            Modal::Manage(dialog) => {
                ok = self.manage_body(dialog, r(x, y, cw, content_bottom - y));
            }
            Modal::Pick => {
                let width = (cw - 10.) / 2.;
                for k in 0..BUILTIN_COUNT {
                    let id = Tool(k);
                    let row = r(
                        x + (k % 2) as f32 * (width + 10.),
                        y + (k / 2) as f32 * 78.,
                        width,
                        68.,
                    );
                    self.hit(id, row);
                    self.d.tool_panel(
                        row.inset(self.press(id)),
                        14.,
                        mix(LINE, PRIMARY, self.hover(id)),
                        r(row.x - 51., row.y - 26., 160., 120.),
                    );
                    self.tool_art(k, r(row.x + 7., row.y + 12., 43., 43.), 0.);
                    self.d.label(
                        r(row.x + 55., row.y + 7., row.w - 78., 29.),
                        self.a.tools[k].official_name(),
                        Text::SECTION,
                        INK,
                        0,
                    );
                    self.d.label(
                        r(row.x + 55., row.y + 35., row.w - 75., 21.),
                        &format_message!(
                            "{} installed",
                            "已安装 {} 个版本",
                            self.a.local[k]
                                .iter()
                                .filter(|v| self.a.is_installed(k, v))
                                .count()
                        ),
                        Text::NOTE,
                        TOOL_NOTE,
                        0,
                    );
                    self.d
                        .icon("next", r(row.x + row.w - 23., row.y + 26., 15., 15.), MUTED);
                    self.ring(id, row, 14.);
                }
            }
            Modal::Install => {
                let mut yy = y;
                if let Some(path) = &path {
                    self.value_block(
                        PathId::Target,
                        r(x, y, cw, path_height),
                        choose("Install path", "安装路径"),
                        path,
                    );
                    self.button(
                        Expand,
                        r(x, y + path_height + 4., 250., 29.),
                        if self.a.expanded {
                            choose("Hide package and checksum", "收起安装包及校验值")
                        } else {
                            choose("Show package and checksum", "查看安装包及校验值")
                        },
                        if self.a.expanded { "down" } else { "next" },
                        Button::Quiet,
                    );
                    yy += path_height + 37.;
                }
                if let Some(fields) = package {
                    for (id, label, value, height) in fields {
                        let area = r(x, yy, cw, height);
                        if let Some(value) = value {
                            self.value_block(id, area, label, &value);
                        } else {
                            self.value_header(area, label);
                            self.d.label(
                                r(x + 10., yy + 27., cw - 20., 20.),
                                choose("Available after confirmation", "待获取 · 确认后查询"),
                                Text::NOTE,
                                MUTED,
                                0,
                            );
                        }
                        yy += height + 6.;
                    }
                }
                if self.a.error.is_empty() {
                    self.d.label(
                        r(x, yy, cw, 24.),
                        if self.a.root.is_err() {
                            choose("Tools folder unavailable.", "工具安装目录不可用。")
                        } else if self.a.legacy_builtin(i) {
                            choose(
                                "Cart will ask before replacing your custom rule.",
                                "安装前会请你确认覆盖自定义规则。",
                            )
                        } else if reinstall {
                            choose(
                                "Cart will ask before replacing files.",
                                "安装前会再次确认覆盖。",
                            )
                        } else {
                            choose(
                                "Cart will verify the package before installing.",
                                "确认后校验安装包并安装。",
                            )
                        },
                        Text::NOTE,
                        MUTED,
                        0,
                    );
                }
                ok = if reinstall {
                    choose("Reinstall", "确认重新安装")
                } else {
                    choose("Install", "确认安装")
                };
            }
            Modal::InstallProgress => {
                let task = self.a.task.as_ref().expect("active install task");
                if task.close_offer {
                    self.d.label(
                        r(x, y, cw, 40.),
                        choose(
                            "Installation in progress. Continue or cancel and quit.",
                            "安装任务正在运行。可以继续任务，或取消任务后退出。",
                        ),
                        Text::BODY,
                        INK,
                        0,
                    );
                    ok = choose("Cancel and quit", "取消任务并退出");
                    cancel = choose("Continue", "继续任务");
                } else if let Some(InstallConfirmation::Builtin(message)) = &task.confirmation {
                    let message = message.clone();
                    self.scroll_text(r(x, y, cw, content_bottom - y), &message);
                    ok = choose("Replace and install", "覆盖配置并安装");
                } else if let Some(InstallConfirmation::Files(path)) = &task.confirmation {
                    let path = path.clone();
                    let area = r(
                        x,
                        y + 32.,
                        cw,
                        (content_bottom - y - 32.).min(self.value_height(
                            PathId::Target,
                            cw,
                            &path,
                        )),
                    );
                    self.d.label(
                        r(x, y, cw, 26.),
                        choose(
                            "This version exists. Continuing will replace this folder.",
                            "同版本已存在。继续将替换以下目录。",
                        ),
                        Text::BODY,
                        INK,
                        0,
                    );
                    self.value_block(
                        PathId::Target,
                        area,
                        choose("Install path", "安装路径"),
                        &path,
                    );
                    ok = choose("Replace", "覆盖安装");
                } else {
                    self.a.overlay_max_scroll = 0;
                    self.d.label(
                        r(x, y + 12., cw, 31.),
                        task.phase_label(),
                        Text::ITEM,
                        INK,
                        0,
                    );
                    if let Some((done, total)) = task.bytes {
                        let mib = |bytes| bytes as f64 / (1024. * 1024.);
                        let label = if let Some(total) = total {
                            let fraction = (done as f64 / total.max(1) as f64).clamp(0., 1.) as f32;
                            let bar = r(x, y + 55., cw, 8.);
                            self.d.box_(bar, 4., SOFT, 0);
                            self.d
                                .box_(r(x, bar.y, cw * fraction, bar.h), 4., SUCCESS, 0);
                            format!("{:.1} / {:.1} MiB", mib(done), mib(total))
                        } else {
                            format!("{:.1} MiB", mib(done))
                        };
                        self.d
                            .label(r(x, y + 69., cw, 25.), &label, Text::NOTE, MUTED, 0);
                    }
                    cancel = if task.committing() || task.cancelling {
                        ""
                    } else {
                        choose("Cancel task", "取消任务")
                    };
                }
            }
            Modal::InstallError => {
                let error = self.a.error.clone();
                self.scroll_text(r(x, y, cw, content_bottom - y), &error);
                cancel = choose("Close", "关闭");
            }
            Modal::ProjectInstall => {
                let Some(plan) = self.a.projects.plan.as_ref() else {
                    return;
                };
                let path = plan.file.to_string_lossy().into_owned();
                let mut text = String::new();
                for entry in &plan.entries {
                    let version = entry
                        .version
                        .as_deref()
                        .unwrap_or(VersionStatus::Invalid.label());
                    text.push_str(&format!("{}  {version}\n", entry.tool));
                    if let Some(package) = &entry.package {
                        text.push_str(package.filename());
                    } else if let Some(issue) = &entry.issue {
                        text.push_str(issue);
                    }
                    text.push_str("\n\n");
                }
                if plan
                    .automatic()
                    .next()
                    .is_some_and(|entry| entry.package.is_some())
                {
                    ok = choose("Install", "确认安装");
                } else {
                    cancel = choose("Close", "关闭");
                }
                self.d.label(
                    r(x, y, cw, 25.),
                    choose(
                        "Built-in tools install in order. Import custom tools manually.",
                        "按顺序安装内置工具，自定义工具需手动导入。",
                    ),
                    Text::NOTE,
                    MUTED,
                    0,
                );
                self.path_link(PathId::Plan, r(x, y + 27., cw, 22.), &path);
                self.scroll_text(r(x, y + 53., cw, content_bottom - y - 53.), &text);
            }
            Modal::ProjectDiagnostic => {
                let text = self.a.project_diagnostic();
                self.scroll_text(r(x, y, cw, content_bottom - y), &text);
                self.button(
                    CopyProjectDiagnostic,
                    r(x, b.y + h - 50., 100., 36.),
                    if self.a.showing_inline(CopyProjectDiagnostic) {
                        choose("✓ Copied", "✓ 已复制")
                    } else {
                        choose("Copy details", "复制详情")
                    },
                    "",
                    Button::Quiet,
                );
                cancel = choose("Close", "关闭");
            }
            Modal::Info => {
                if let Some(install) = &self.a.selected_installation {
                    let home = install.home.to_string_lossy().into_owned();
                    let exe = install.exe.to_string_lossy().into_owned();
                    let executable_exists = install.executable_exists;
                    let budget = ((h - body_top - FOOTER - 6.) / 2.).max(31.);
                    let first = self.value_height(PathId::Home, cw, &home).min(budget);
                    let second = self.value_height(PathId::Exe, cw, &exe).min(budget);
                    self.value_block(
                        PathId::Home,
                        r(x, y, cw, first),
                        choose("Install folder", "安装目录"),
                        &home,
                    );
                    self.value_block(
                        PathId::Exe,
                        r(x, y + first + 6., cw, second),
                        if executable_exists {
                            choose("Executable", "可执行文件")
                        } else {
                            choose("Missing executable", "缺少可执行文件")
                        },
                        &exe,
                    );
                }
                cancel = choose("Close", "关闭");
            }
            Modal::Uninstall
                if self
                    .a
                    .uninstall_preview
                    .as_ref()
                    .is_some_and(|preview| preview.cleanup_only) =>
            {
                self.scroll_text(
                    r(x, y, cw, content_bottom - y),
                    choose(
                        "This version has already been removed. Retry deleting the remaining files.",
                        "该版本已卸载。可以重试清理残留文件。",
                    ),
                );
                ok = choose("Retry cleanup", "重试清理");
                cancel = choose("Close", "关闭");
            }
            Modal::Uninstall => {
                if let Some(preview) = self.a.uninstall_preview.clone() {
                    let mut text = String::new();
                    text.push_str(&format_message!(
                        "Install folder: {}\n",
                        "安装目录：{}\n",
                        preview.home.display()
                    ));
                    text.push_str(&format_message!(
                        "Size: {}\n",
                        "占用空间：{}\n",
                        preview.size_label()
                    ));
                    if preview.global_default {
                        text.push_str(choose(
                            "\nThis version is the global default. Clear the global default or switch to another version before uninstalling.\n",
                            "\n该版本是全局默认版本。请先撤销全局默认或切换到其他版本，再卸载。\n",
                        ));
                    } else {
                        text.push_str(choose(
                            "\nCart will remove only this version folder. Project files are not changed.\n",
                            "\nCart 只会删除这个版本目录，不会修改项目配置文件。\n",
                        ));
                    }
                    if !preview.references.is_empty() {
                        text.push_str(&format_message!(
                            "\nReferenced by {} project(s):\n",
                            "\n被 {} 个项目引用：\n",
                            preview.references.len()
                        ));
                        for path in &preview.references {
                            text.push_str(&format!("  {}\n", path.display()));
                        }
                        text.push_str(choose(
                            "Uninstalling will leave these projects pointing to a missing version.\n",
                            "卸载后这些项目的配置将指向缺失的版本。\n",
                        ));
                    } else if preview.reference_errors.is_empty() && preview.unreadable.is_empty() {
                        text.push_str(choose(
                            "\nNo known project references.\n",
                            "\n暂无已知项目引用。\n",
                        ));
                    }
                    if !preview.unreadable.is_empty() {
                        text.push_str(&format_message!(
                            "\nCould not verify {} project(s):\n",
                            "\n无法确认 {} 个项目是否引用该版本：\n",
                            preview.unreadable.len()
                        ));
                        for path in &preview.unreadable {
                            text.push_str(&format!("  {}\n", path.display()));
                        }
                    }
                    if !preview.reference_errors.is_empty() {
                        text.push_str(choose(
                            "\nProject reference check is incomplete:\n",
                            "\n项目引用检查未完成：\n",
                        ));
                        for error in &preview.reference_errors {
                            text.push_str(&format!("  {error}\n"));
                        }
                    }
                    self.scroll_text(r(x, y, cw, content_bottom - y), &text);
                    if !preview.global_default {
                        ok = choose("Uninstall", "确认卸载");
                    }
                } else if self.a.uninstall_loading && self.a.uninstall_delay.elapsed() {
                    self.d.label(
                        r(x, y, cw, 30.),
                        choose(
                            "Checking version and project references…",
                            "正在检查版本和项目引用…",
                        ),
                        Text::BODY,
                        MUTED,
                        0,
                    );
                } else if self.a.error.is_empty() {
                    self.d.label(
                        r(x, y, cw, 30.),
                        choose("Reading local installation…", "正在读取本机安装…"),
                        Text::BODY,
                        MUTED,
                        0,
                    );
                }
                cancel = choose("Close", "关闭");
            }
            Modal::SetGlobal { .. } => {
                let current = self.a.global_label(i);
                let cell = (cw - 36.) / 2.;
                for (left, label, version, bg, ink) in [
                    (
                        x,
                        choose("Current version", "当前版本"),
                        &current,
                        SOFT,
                        INK,
                    ),
                    (
                        x + cell + 36.,
                        choose("New default", "设为默认"),
                        &v,
                        PRIMARY_SOFT,
                        PRIMARY,
                    ),
                ] {
                    self.d.box_(r(left, y, cell, 72.), 10., bg, 0);
                    self.d.label(
                        r(left + 14., y + 7., cell - 28., 22.),
                        label,
                        Text::NOTE,
                        MUTED,
                        0,
                    );
                    self.d.label(
                        r(left + 14., y + 30., cell - 28., 32.),
                        version,
                        Text::VERSION,
                        ink,
                        0,
                    );
                }
                self.d
                    .icon("next", r(x + cell + 10., y + 28., 16., 16.), MUTED);
                self.value_block(
                    PathId::Environment,
                    r(x, y + 84., cw, content_bottom - y - 84.),
                    choose(
                        "Cart will update your user environment variables",
                        "将更新当前账户的环境变量",
                    ),
                    &variables,
                );
                ok = choose("Set default", "确认设置");
            }
            Modal::UndoGlobal | Modal::Remove => {
                self.d.label(
                    r(x, y, cw, 45.),
                    if m == Modal::Remove {
                        choose(
                            "This folder will inherit the parent or global default.",
                            "取消当前目录设置后，将使用上级目录或全局默认版本。",
                        )
                    } else {
                        choose(
                            "Restore variables and Path. Keep manual edits and tools.",
                            "恢复由 Cart 管理的环境变量和 Path，保留手动更改及工具文件。",
                        )
                    },
                    Text::BODY,
                    INK,
                    0,
                );
                ok = choose("Remove", "确认撤销");
            }
            Modal::Import => {
                self.button(
                    Zip,
                    r(x, y, cw, 32.),
                    if self.a.zip.as_os_str().is_empty() {
                        choose("Choose package…", "选择安装包…")
                    } else {
                        choose("Change package…", "重新选择安装包…")
                    },
                    "folder",
                    Button::Secondary,
                );
                let zip = self.a.zip.to_string_lossy().into_owned();
                self.path_link(PathId::Zip, r(x, y + 35., cw, 21.), &zip);
                let label_w = self
                    .d
                    .text_width(choose("Checksum (optional)", "校验值（可选）"), Text::NOTE)
                    .max(
                        self.d
                            .text_width(choose("Exact version", "精确版本"), Text::NOTE),
                    )
                    .ceil()
                    + 16.;
                self.d.label(
                    r(x, y + 60., label_w - 10., 32.),
                    choose("Exact version", "精确版本"),
                    Text::NOTE,
                    MUTED,
                    0,
                );
                self.field(
                    Version,
                    r(x + label_w, y + 60., cw - label_w, 32.),
                    choose("e.g. 25.0.1", "例如 25.0.1"),
                );
                self.d.label(
                    r(x, y + 100., label_w - 10., 32.),
                    choose("Checksum (optional)", "校验值（可选）"),
                    Text::NOTE,
                    MUTED,
                    0,
                );
                self.field(
                    Hash,
                    r(x + label_w, y + 100., cw - label_w, 32.),
                    choose("SHA-256 or SHA-512", "SHA-256 或 SHA-512"),
                );
                self.check(
                    Overwrite,
                    r(x, y + 143., cw, 31.),
                    choose("Reinstall if already installed", "同版本已安装时重新安装"),
                    self.a.overwrite,
                );
                if let Err(error) = &self.a.root {
                    self.d
                        .label(r(x, y + 178., cw, 26.), error, Text::NOTE, DANGER, 0);
                }
                ok = choose("Import", "导入");
            }
            Modal::Rules => {
                let error = self.a.error.clone();
                let error_top = content_bottom - 52.;
                if let Some(file) = &self.a.rules {
                    let path = file.path.display().to_string();
                    let prefix = if file.exists() {
                        ""
                    } else {
                        choose("No rules file yet · ", "尚无规则文件 · ")
                    };
                    let offset = self.d.text_width(prefix, Text::NOTE).ceil();
                    self.d
                        .label(r(x, y, offset, 24.), prefix, Text::NOTE, MUTED, 0);
                    self.path_link(PathId::Rules, r(x + offset, y, cw - offset, 24.), &path);
                    self.field(
                        Rules,
                        r(
                            x,
                            y + 27.,
                            cw,
                            if error.is_empty() {
                                content_bottom
                            } else {
                                error_top - 7.
                            } - (y + 27.),
                        ),
                        choose(
                            "Built-in rules are active. Add custom rules here.",
                            "使用内置规则。可添加自定义工具规则。",
                        ),
                    );
                    ok = choose("Check and save", "验证并保存");
                } else if self.a.settings_work && self.a.settings_delay.elapsed() {
                    self.d.label(
                        r(x, y, cw, 27.),
                        if self.a.settings_writing {
                            choose("Saving…", "正在保存…")
                        } else {
                            choose("Loading rules…", "正在读取规则…")
                        },
                        Text::BODY,
                        MUTED,
                        0,
                    );
                }
                if !error.is_empty() {
                    let top = if self.a.rules.is_some() { error_top } else { y };
                    self.scroll_text(r(x, top, cw, content_bottom - top), &error);
                }
            }
            Modal::SettingsReport => {
                let text = if self.a.settings_work && !self.a.settings_delay.elapsed() {
                    String::new()
                } else {
                    self.a.settings_report.join("\n\n")
                };
                self.scroll_text(r(x, y, cw, content_bottom - y), &text);
                cancel = choose("Close", "关闭");
            }
            Modal::ShortcutSettings => {
                self.project_shortcut_settings(r(x, y, cw, content_bottom - y));
                ok = choose("Save", "保存");
                cancel = choose("Back", "返回");
            }
            Modal::Folder | Modal::Projects | Modal::Draft | Modal::Quick | Modal::Shortcuts => {
                unreachable!("rendered by popover")
            }
            Modal::Log => {
                let yy = y;
                let items: Vec<String> = self.a.logs.iter().rev().cloned().collect();
                let rh = 32.;
                let area = r(x, yy, cw, content_bottom - yy);
                let vis = (area.h / rh).floor().max(1.) as usize;
                self.a.overlay_max_scroll = items.len().saturating_sub(vis);
                self.a.overlay_scroll = self.a.overlay_scroll.min(self.a.overlay_max_scroll);
                self.d.box_(area, 12., SOFT, 0);
                if items.is_empty() {
                    self.d.label(
                        area,
                        choose("No activity yet", "暂无操作记录"),
                        Text::BODY,
                        MUTED,
                        1,
                    );
                }
                for (j, item) in items
                    .iter()
                    .enumerate()
                    .skip(self.a.overlay_scroll)
                    .take(vis)
                {
                    let yy = yy + (j - self.a.overlay_scroll) as f32 * rh;
                    let row = r(
                        x + 4.,
                        yy + 1.,
                        cw - if self.a.overlay_max_scroll > 0 {
                            26.
                        } else {
                            8.
                        },
                        rh - 2.,
                    );

                    self.d.label(
                        r(row.x + 29., yy, row.w - 35., rh),
                        item,
                        Text::NOTE,
                        INK,
                        0,
                    );
                }
                if self.a.overlay_max_scroll > 0 {
                    self.overlay_arrows(area);
                }
                cancel = choose("Close", "关闭");
            }
        }
        if m != Modal::Pick {
            let right = b.x + w - 21.;
            let by = b.y + h - 50.;
            if !ok.is_empty() || !cancel.is_empty() {
                let divider = by - FOOTER_GAP / 2.;
                self.d.line(x, divider, right, divider, LINE, 1.);
            }
            if !ok.is_empty() {
                let pending = self.a.global_work
                    || self.a.uninstall_loading
                    || self.a.uninstall_working
                    || self.a.projects.writing
                    || self.a.local_loading
                        && matches!(
                            m,
                            Modal::SetGlobal { .. }
                                | Modal::UndoGlobal
                                | Modal::Install
                                | Modal::Import
                                | Modal::Uninstall
                        );
                let disabled = pending
                    || matches!(m, Modal::Install | Modal::Import) && self.a.root.is_err()
                    || m == Modal::ShortcutSettings && self.a.shortcuts.working;
                self.button(
                    Ok,
                    r(right - 128., by, 128., 36.),
                    if self.a.global_work && self.a.global_delay.elapsed()
                        || self.a.projects.writing && self.a.project_delay.elapsed()
                        || self.a.settings_writing && self.a.settings_delay.elapsed()
                        || self.a.uninstall_working && self.a.uninstall_delay.elapsed()
                    {
                        if self.a.uninstall_working && self.a.uninstall_delay.elapsed() {
                            choose("Removing…", "正在卸载…")
                        } else {
                            choose("Updating…", "正在更新…")
                        }
                    } else {
                        ok
                    },
                    "",
                    if disabled {
                        Button::Disabled
                    } else if matches!(
                        m,
                        Modal::Remove
                            | Modal::UndoGlobal
                            | Modal::Uninstall
                            | Modal::InstallProgress
                            | Modal::Manage(Dialog::Remove)
                    ) || m == Modal::Import && self.a.overwrite
                    {
                        Button::Danger
                    } else {
                        Button::Primary
                    },
                );
                let cancel_width = if m == Modal::InstallProgress {
                    105.
                } else {
                    76.
                };
                self.button(
                    Cancel,
                    r(right - 136. - cancel_width, by, cancel_width, 36.),
                    cancel,
                    "",
                    if self.a.global_work
                        || self.a.uninstall_working
                        || self.a.projects.writing
                        || self.a.settings_writing
                    {
                        Button::Disabled
                    } else {
                        Button::Secondary
                    },
                );
            } else if !cancel.is_empty() {
                if m == Modal::Info {
                    let current = self.a.is_current(i, &v);
                    if current {
                        self.button(
                            UndoGlobal,
                            r(right - 331., by, 105., 36.),
                            choose("Clear default", "撤销全局"),
                            "",
                            Button::Accent,
                        );
                    }
                    if self.a.selected_installation.is_some() {
                        self.button(
                            Uninstall,
                            r(right - 218., by, 105., 36.),
                            choose("Uninstall", "卸载版本"),
                            "",
                            Button::Secondary,
                        );
                    }
                }
                self.button(
                    Cancel,
                    r(right - 105., by, 105., 36.),
                    cancel,
                    "",
                    Button::Secondary,
                );
            }
            if inline_error {
                self.d.label(
                    r(x, content_bottom + 4., cw, 22.),
                    &self.a.error,
                    Text::NOTE,
                    DANGER,
                    0,
                );
            }
        }
        self.d.g.restore(state);
    }
    fn scroll_text(&mut self, area: R, value: &str) {
        const STEP: f32 = 24.;
        if self.d.mono_height(area.w, value) <= area.h {
            self.a.overlay_max_scroll = 0;
            self.a.overlay_scroll = 0;
            self.d.mono_label(area, value);
            return;
        }
        let text = r(area.x, area.y, area.w - 23., area.h);
        let height = self.d.mono_height(text.w, value);
        let extra = (height - text.h).max(0.);
        self.a.overlay_max_scroll = (extra / STEP).ceil() as usize;
        self.a.overlay_scroll = self.a.overlay_scroll.min(self.a.overlay_max_scroll);
        let offset = (self.a.overlay_scroll as f32 * STEP).min(extra);
        let clip = self.d.g.save();
        self.d.g.clip(text);
        self.d
            .mono_label(r(text.x, text.y - offset, text.w, height), value);
        self.d.g.restore(clip);
        self.overlay_arrows(area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_language_and_tool_path_fit_the_minimum_window() {
        let assets = Assets::new();
        let frame = Image::blank(600, 455);
        let draw = Draw {
            g: frame.graphics(),
            assets: &assets,
        };
        let mut app = App::new(Result::Ok(r"D:\Tools".into()), Err("fixture".into()), false);
        app.page = Page::Settings;
        app.updates.automatic = Some(Result::Ok(true));
        let mut ui = Ui {
            a: &mut app,
            d: &draw,
            w: 600.,
            h: 455.,
            clip: r(0., 0., 600., 455.),
        };
        ui.page();
        let bounds = |action| ui.a.hits.iter().find(|(id, _)| *id == action).unwrap().1;
        let en = bounds(SetLanguage(Language::English));
        let zh = bounds(SetLanguage(Language::SimplifiedChinese));
        assert!(en.x + en.w <= zh.x);
        for (language, area) in [(Language::English, en), (Language::SimplifiedChinese, zh)] {
            assert!(area.w >= draw.text_width(language.name(), Text::BODY) + 30.);
        }
        let path = bounds(PathLink(PathId::Root));
        assert!(path.h >= Text::NOTE.size as f32 && path.y + path.h < ui.h);
        let toggle = bounds(ToggleCartUpdates);
        let check = bounds(CheckCartUpdates);
        assert!(toggle.x + toggle.w <= check.x);
        assert!(check.y + check.h < path.y);
    }

    #[test]
    fn legacy_builtin_details_offer_package_and_folder_import() {
        let assets = Assets::new();
        let frame = Image::blank(600, 455);
        let draw = Draw {
            g: frame.graphics(),
            assets: &assets,
        };
        let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
        let maven = app
            .tools
            .iter()
            .position(|tool| tool.id == "maven")
            .unwrap();
        app.custom.catalog.legacy_builtins.insert("maven".into());
        app.custom
            .catalog
            .rules
            .insert("maven".into(), Default::default());
        for official in [false, true] {
            app.detail(maven, official);
            app.hits.clear();
            let mut ui = Ui {
                a: &mut app,
                d: &draw,
                w: 600.,
                h: 455.,
                clip: r(0., 0., 600., 455.),
            };
            ui.page();
            let bounds = |action| ui.a.hits.iter().find(|(id, _)| *id == action).unwrap().1;
            let edit = bounds(Manage(Cmd::Edit));
            let folder = bounds(Manage(Cmd::Import));
            let package = bounds(Import);
            assert!(edit.x + edit.w <= folder.x);
            assert!(folder.x + folder.w <= package.x);
        }
        app.apply(Import);
        assert!(app.modal == Some(Modal::Import));
    }

    #[test]
    fn custom_navigation_and_form_fit_minimum_window_at_common_scales() {
        let assets = Assets::new();
        for (width, height, scale) in [(600., 455., 1.), (600., 455., 1.5), (960., 650., 1.25)] {
            let frame = Image::blank((width * scale) as i32, (height * scale) as i32);
            let draw = Draw {
                g: frame.graphics_at(scale),
                assets: &assets,
            };
            let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
            let mut ui = Ui {
                a: &mut app,
                d: &draw,
                w: width,
                h: height,
                clip: r(0., 0., width, height),
            };
            ui.shell();
            ui.page();
            let nav: Vec<_> =
                ui.a.hits
                    .iter()
                    .filter(|(id, _)| matches!(id, Home | Project | Log | Settings))
                    .collect();
            assert_eq!(nav.len(), 4);
            for pair in nav.windows(2) {
                let overlap = pair[0].1.intersect(pair[1].1);
                assert!(overlap.h <= 0. || overlap.w <= 0.);
            }
            let search = ui.a.hits.iter().find(|(id, _)| *id == FindTool).unwrap().1;
            let last = Filter(ToolFilter::Custom);
            let last = ui.a.hits.iter().find(|(id, _)| *id == last).unwrap().1;
            assert!(last.x + last.w < search.x);
            assert_eq!(ui.a.home_columns, 2);
            // Every card is reachable by scrolling, and none leaves the list area.
            let mut seen = std::collections::BTreeSet::new();
            for i in ui.a.home_tools() {
                ui.a.reveal_home_tool(i);
                ui.a.hits.clear();
                ui.page();
                let card = ui.a.hits.iter().find(|(id, _)| *id == Tool(i)).unwrap().1;
                assert!(card.y > search.y + search.h && card.y + card.h <= height);
                assert_eq!(card.h, HOME_ROW as f32 - 14.);
                seen.insert(ui.a.tools[i].id.clone());
            }
            assert_eq!(seen.len(), BUILTIN_COUNT);
            assert!(ui.a.page_scrollbar.is_some());
            ui.a.open(Modal::Pick);
            ui.dialog(Modal::Pick, 1.);
            let cards: Vec<_> =
                ui.a.hits
                    .iter()
                    .filter_map(|(id, b)| matches!(id, Tool(_)).then_some(*b))
                    .collect();
            assert_eq!(cards.len(), 8);
            assert!(cards.iter().all(|b| b.y >= 0. && b.y + b.h <= height));
            ui.a.dismiss();
            ui.a.apply(Filter(ToolFilter::Custom));
            ui.a.hits.clear();
            ui.page();
            assert!(ui.a.hits.iter().any(|(id, _)| *id == Manage(Cmd::New)));
            for dialog in [
                Dialog::Basic,
                Dialog::Advanced,
                Dialog::Icons,
                Dialog::Import,
            ] {
                ui.a.open(Modal::Manage(dialog));
                ui.dialog(Modal::Manage(dialog), 1.);
                assert!(ui.a.hits.iter().all(|(_, b)| b.x >= 0.
                    && b.y >= 0.
                    && b.x + b.w <= width
                    && b.y + b.h <= height));
                assert!(ui.a.hits.iter().any(|(a, _)| *a == Cancel));
            }
        }
    }

    #[test]
    fn saved_project_rows_reveal_removal_on_hover_and_select_by_path() {
        let assets = Assets::new();
        let frame = Image::blank(600, 455);
        let draw = Draw {
            g: frame.graphics(),
            assets: &assets,
        };
        let rows = ["D:\\work\\one".to_owned(), "D:\\work\\two".to_owned()];
        let mut app = App::new(
            Err("fixture".into()),
            Result::Ok(rows[0].as_str().into()),
            true,
        );
        app.projects.saved = rows.iter().map(std::path::PathBuf::from).collect();
        let draw_row_actions = |app: &mut App, hover| {
            app.hits.clear();
            app.hover = hover;
            let mut ui = Ui {
                a: app,
                d: &draw,
                w: 600.,
                h: 455.,
                clip: r(0., 0., 600., 455.),
            };
            let area = r(0., 0., 300., 96.);
            ui.version_options(Modal::Projects, rows.to_vec(), area, 2, 48., area);
        };
        let hit = |app: &App, x, y| {
            app.hits
                .iter()
                .rev()
                .find(|(_, bounds)| bounds.contains(x, y))
                .map(|(action, _)| *action)
        };
        draw_row_actions(&mut app, None);
        assert_eq!(hit(&app, 45., 33.), Some(Choice(0)));
        assert_eq!(hit(&app, 275., 24.), Some(Choice(0)));
        draw_row_actions(&mut app, Some(Choice(0)));
        assert_eq!(hit(&app, 275., 24.), Some(RemoveSavedProject(0)));
        assert_eq!(hit(&app, 275., 72.), Some(Choice(1)));
        draw_row_actions(&mut app, Some(RemoveSavedProject(0)));
        assert_eq!(hit(&app, 275., 24.), Some(RemoveSavedProject(0)));
        draw_row_actions(&mut app, None);
        assert_eq!(hit(&app, 275., 24.), Some(Choice(0)));
    }

    #[test]
    fn global_confirmation_shows_custom_variables_and_keeps_long_lists_readable() {
        let assets = Assets::new();
        let frame = Image::blank(600, 455);
        let draw = Draw {
            g: frame.graphics(),
            assets: &assets,
        };
        let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
        let names: Vec<_> = (1..=24).map(|i| format!("CUSTOM_TOOL_{i}_HOME")).collect();
        app.selected_installation = Some(cart::gui_service::LocalInstallation {
            home: "D:\\tools\\custom".into(),
            exe: "D:\\tools\\custom\\tool.exe".into(),
            executable_exists: true,
            home_env: names.clone(),
        });
        let mut ui = Ui {
            a: &mut app,
            d: &draw,
            w: 600.,
            h: 455.,
            clip: r(0., 0., 600., 455.),
        };
        ui.dialog(Modal::SetGlobal { allow_undo: true }, 1.);
        let id = PathId::Environment;
        assert!(ui.a.links.scroll(id, 100));
        ui.a.links.select_all(id);
        let text = ui.a.links.selected(id).unwrap();
        assert!(text.contains("Path"));
        assert!(text.ends_with(&names.join(choose(", ", "、"))));
    }

    #[test]
    fn gui_wrapped_digest_selects_as_one_continuous_value() {
        let assets = Assets::new();
        let frame = Image::blank(600, 455);
        let draw = Draw {
            g: frame.graphics(),
            assets: &assets,
        };
        let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
        let mut ui = Ui {
            a: &mut app,
            d: &draw,
            w: 600.,
            h: 455.,
            clip: r(0., 0., 600., 455.),
        };
        let id = PathId::Digest;
        let digest = "0123456789abcdef".repeat(4);
        let height = ui.value_height(id, 418., &digest);
        assert!(height > 51.);
        ui.value_block(id, r(0., 0., 418., height), "SHA-256", &digest);
        ui.a.links.begin(id, 10., 37.);
        ui.a.links.update(407., height - 10.);
        ui.a.links.finish(407., height - 10.);
        assert_eq!(ui.a.links.selected(id), Some(digest.as_str()));
        assert!(!ui.a.can_open_path(id));
    }

    #[test]
    fn gui_uninstall_confirmation_blocks_global_default() {
        let assets = Assets::new();
        let frame = Image::blank(600, 455);
        let draw = Draw {
            g: frame.graphics(),
            assets: &assets,
        };
        let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
        app.selected = "21.0.2".into();
        app.uninstall_preview = Some(cart::gui_service::UninstallPreview {
            tool: "java".into(),
            version: "21.0.2".into(),
            home: r"D:\Tools\java\21.0.2".into(),
            bytes: 1024 * 1024,
            global_default: false,
            references: vec![r"D:\work\demo\cart.toml".into()],
            unreadable: vec![],
            reference_errors: vec![],
            cleanup_only: false,
        });
        app.open(Modal::Uninstall);
        let mut ui = Ui {
            a: &mut app,
            d: &draw,
            w: 600.,
            h: 455.,
            clip: r(0., 0., 600., 455.),
        };
        ui.dialog(Modal::Uninstall, 1.);
        assert!(ui.a.hits.iter().any(|(id, _)| *id == Ok));
        assert!(ui.a.hits.iter().any(|(id, _)| *id == Cancel));

        ui.a.hits.clear();
        ui.a.uninstall_preview.as_mut().unwrap().global_default = true;
        ui.dialog(Modal::Uninstall, 1.);
        assert!(ui.a.hits.iter().all(|(id, _)| *id != Ok));
        assert!(ui.a.hits.iter().any(|(id, _)| *id == Cancel));
    }

    #[test]
    fn gui_install_long_confirmation_path_scrolls_and_copies_original_text() {
        let mut app = App::new(Err("fixture".into()), Err("fixture".into()), false);
        let assets = Assets::new();
        let frame = Image::blank(600, 455);
        let draw = Draw {
            g: frame.graphics(),
            assets: &assets,
        };
        let mut ui = Ui {
            a: &mut app,
            d: &draw,
            w: 600.,
            h: 455.,
            clip: r(0., 0., 600., 455.),
        };
        let value = format!("D:\\{}node\\22.15.0", "long-tool-folder\\".repeat(36));
        let field = r(92., 128., 416., 80.);
        ui.value_block(PathId::Target, field, "安装路径", &value);
        let id = PathId::Target;
        assert!(ui.a.links.scroll(id, 100));
        ui.a.hits.clear();
        ui.value_block(PathId::Target, field, "安装路径", &value);
        assert!(ui.a.hits.iter().any(|(action, _)| *action == PathLink(id)));
        ui.a.links.select_all(id);
        assert_eq!(ui.a.links.selected(id), Some(value.as_str()));
    }
}
