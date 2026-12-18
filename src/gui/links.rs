//! Selectable read-only values. Only filesystem paths can open in Explorer.
use super::paint::{Draw, INK, LINK, PRIMARY, PRIMARY_TINT, R, Text, r, wide, with_alpha};
use cart::choose;
use std::{collections::HashMap, ops::Range, path::Path, process::Command};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PathId {
    Home,
    Exe,
    Target,
    Package,
    Digest,
    Environment,
    Project,
    Source,
    Program,
    Root,
    Zip,
    Rules,
    Plan,
}

pub(super) const LINE_HEIGHT: f32 = 20.;

struct Line {
    // (UTF-8 byte offset, horizontal caret position in logical pixels)
    stops: Vec<(usize, f32)>,
}
impl Line {
    fn width(&self) -> f32 {
        self.stops.last().unwrap().1
    }
    fn nearest(&self, x: f32) -> usize {
        self.stops
            .windows(2)
            .find(|pair| x < (pair[0].1 + pair[1].1) * 0.5)
            .map_or_else(|| self.stops.last().unwrap().0, |pair| pair[0].0)
    }
    fn x(&self, offset: usize) -> f32 {
        self.stops
            .iter()
            .find(|stop| stop.0 >= offset)
            .map_or_else(|| self.width(), |stop| stop.1)
    }
}

struct Field {
    value: String,
    bounds: R,
    lines: Vec<Line>,
    abbreviated: Option<String>,
    first: usize,
}
impl Field {
    fn new(d: &Draw, value: &str, width: f32) -> Self {
        let mut line = Line {
            stops: vec![(0, 0.)],
        };
        let mut lines = vec![];
        for (end, advance) in d.path_clusters(value) {
            if line.stops.len() > 1 && line.width() + advance > width - 10. {
                let start = line.stops.last().unwrap().0;
                lines.push(line);
                line = Line {
                    stops: vec![(start, 0.)],
                };
            }
            line.stops.push((end, line.width() + advance));
        }
        lines.push(line);
        Self {
            value: value.into(),
            bounds: r(0., 0., width, 0.),
            lines,
            abbreviated: None,
            first: 0,
        }
    }
    // Keep caret offsets in the original string. Dragging across the ellipsis
    // selects the entire omitted section, including Unicode path components.
    fn abbreviate(&mut self, d: &Draw) {
        if self.lines.len() < 2 {
            return;
        }
        let dots = d.text_width("…", Text::NOTE);
        let budget = (self.bounds.w - dots - 5.).max(0.);
        let mut stops = vec![(0, 0.)];
        let mut prefix = 0.;
        let clusters = d.path_clusters(&self.value);
        for &(end, width) in &clusters {
            if prefix + width > budget * 0.35 {
                break;
            }
            prefix += width;
            stops.push((end, prefix));
        }
        let left = stops.last().unwrap().0;
        let mut right = self.value.len();
        let mut suffix = 0.;
        for (index, &(_, width)) in clusters.iter().enumerate().rev() {
            if prefix + suffix + width > budget || index == 0 || clusters[index - 1].0 <= left {
                break;
            }
            suffix += width;
            right = clusters[index - 1].0;
        }
        let mut x = prefix + dots;
        stops.push((right, x));
        for (end, width) in clusters.into_iter().filter(|(end, _)| *end > right) {
            x += width;
            stops.push((end, x));
        }
        self.abbreviated = Some(format!("{}…{}", &self.value[..left], &self.value[right..]));
        self.lines = vec![Line { stops }];
    }
    fn rows(&self) -> usize {
        ((self.bounds.h / LINE_HEIGHT).floor() as usize).max(1)
    }
    fn max_scroll(&self) -> usize {
        self.lines.len().saturating_sub(self.rows())
    }
    fn line_height(&self) -> f32 {
        LINE_HEIGHT.min(self.bounds.h)
    }
    fn top(&self) -> f32 {
        self.bounds.y + (self.bounds.h - self.rows() as f32 * self.line_height()) * 0.5
    }
    fn line(&self, y: f32) -> &Line {
        let i = (((y - self.top()) / self.line_height()) as usize).min(self.rows() - 1);
        &self.lines[(self.first + i).min(self.lines.len() - 1)]
    }
    fn offset(&self, x: f32, y: f32) -> usize {
        self.line(y).nearest(x - self.bounds.x)
    }
    fn scroll(&mut self, rows: isize) {
        self.first = self
            .first
            .saturating_add_signed(rows)
            .min(self.max_scroll());
    }
}

struct Drag {
    id: PathId,
    anchor: usize,
    start: (f32, f32),
    moved: bool,
    cancel_click: bool,
}

#[derive(Default)]
pub struct Links {
    fields: HashMap<PathId, Field>,
    selection: Option<(PathId, Range<usize>)>,
    drag: Option<Drag>,
}
impl Links {
    fn prepare(&mut self, d: &Draw, id: PathId, width: f32, value: &str) -> &mut Field {
        if self
            .fields
            .get(&id)
            .is_none_or(|f| f.value != value || f.bounds.w != width)
        {
            if self.fields.get(&id).is_some_and(|f| f.value != value)
                && (self.selection.as_ref().is_some_and(|s| s.0 == id)
                    || self.dragging() == Some(id))
            {
                self.clear();
            }
            let mut field = Field::new(d, value, width);
            if matches!(id, PathId::Project | PathId::Source) {
                field.abbreviate(d);
            }
            self.fields.insert(id, field);
        }
        self.fields.get_mut(&id).unwrap()
    }
    pub fn height(&mut self, d: &Draw, id: PathId, width: f32, value: &str) -> f32 {
        self.prepare(d, id, width, value).lines.len() as f32 * LINE_HEIGHT
    }
    pub fn draw(&mut self, d: &Draw, id: PathId, b: R, value: &str, clickable: bool, hover: bool) {
        let field = self.prepare(d, id, b.w, value);
        field.bounds = b;
        field.scroll(0);
        let field = &self.fields[&id];
        if field.max_scroll() > 0 {
            let height = (b.h * field.rows() as f32 / field.lines.len() as f32).max(5.);
            let top = b.y + (b.h - height) * field.first as f32 / field.max_scroll() as f32;
            d.box_(
                r(b.x + b.w - 4., b.y, 3., b.h),
                1.5,
                with_alpha(PRIMARY, 24),
                0,
            );
            d.box_(
                r(b.x + b.w - 4., top, 3., height),
                1.5,
                with_alpha(PRIMARY, 152),
                0,
            );
        }
        let selected = self.selection.as_ref().filter(|s| s.0 == id);
        for (row, line) in field
            .lines
            .iter()
            .skip(field.first)
            .take(field.rows())
            .enumerate()
        {
            let h = field.line_height();
            let y = field.top() + row as f32 * h;
            let area = r(b.x, y, b.w, h);
            if !d.g.visible(area) {
                continue;
            }
            if let Some((_, range)) = selected {
                let x = line.x(range.start);
                let width = line.x(range.end) - x;
                if width > 0. {
                    d.box_(r(b.x + x, y, width, h), 2., PRIMARY_TINT, 0);
                }
            }
            let start = line.stops[0].0;
            let end = line.stops.last().unwrap().0;
            d.label(
                area,
                field.abbreviated.as_deref().unwrap_or(&value[start..end]),
                Text::NOTE,
                if clickable { LINK } else { INK },
                0,
            );
            if clickable && hover {
                d.line(b.x, y + h - 2., b.x + line.width(), y + h - 2., LINK, 1.);
            }
        }
    }
    pub fn tooltip(&self, id: PathId) -> Option<(R, &str)> {
        let field = self.fields.get(&id)?;
        field.abbreviated.as_ref()?;
        Some((field.bounds, &field.value))
    }
    pub fn contains(&self, id: PathId, x: f32, y: f32) -> bool {
        self.fields.get(&id).is_some_and(|f| {
            f.bounds.contains(x, y)
                && x <= f.bounds.x + f.line(y).width() + 1.
                && y >= f.top()
                && y < f.top() + f.line_height() * f.rows().min(f.lines.len() - f.first) as f32
        })
    }
    pub fn value(&self, id: PathId) -> &str {
        &self.fields[&id].value
    }
    pub fn clear(&mut self) {
        self.selection = None;
        self.drag = None;
    }
    pub fn selected(&self, id: PathId) -> Option<&str> {
        let (_, range) = self.selection.as_ref().filter(|s| s.0 == id)?;
        self.value(id).get(range.clone())
    }
    pub fn select_all(&mut self, id: PathId) {
        self.selection = Some((id, 0..self.value(id).len()));
    }
    pub fn dragging(&self) -> Option<PathId> {
        self.drag.as_ref().map(|d| d.id)
    }
    pub fn selecting(&self) -> bool {
        self.drag.as_ref().is_some_and(|drag| drag.moved)
    }
    pub fn begin(&mut self, id: PathId, x: f32, y: f32) {
        self.drag = Some(Drag {
            id,
            anchor: self.fields[&id].offset(x, y),
            start: (x, y),
            moved: false,
            cancel_click: self.selection.take().is_some(),
        });
    }
    pub fn update(&mut self, x: f32, y: f32) {
        self.extend_selection(x, y, true);
    }
    fn extend_selection(&mut self, x: f32, y: f32, autoscroll: bool) {
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        drag.moved |= (x - drag.start.0).abs().max((y - drag.start.1).abs()) >= 3.;
        if !drag.moved {
            return;
        }
        let f = self.fields.get_mut(&drag.id).unwrap();
        if autoscroll && y < f.bounds.y {
            f.scroll(-1)
        } else if autoscroll && y >= f.bounds.y + f.bounds.h {
            f.scroll(1)
        }
        let end = f.offset(x, y);
        self.selection =
            (end != drag.anchor).then(|| (drag.id, drag.anchor.min(end)..drag.anchor.max(end)));
    }
    pub fn finish(&mut self, x: f32, y: f32) -> Option<PathId> {
        self.extend_selection(x, y, false);
        let drag = self.drag.take()?;
        (!drag.moved && !drag.cancel_click && self.contains(drag.id, x, y)).then_some(drag.id)
    }
    pub fn scroll(&mut self, id: PathId, steps: isize) -> bool {
        let Some(f) = self.fields.get_mut(&id) else {
            return false;
        };
        if f.max_scroll() == 0 {
            return false;
        }
        f.scroll(steps);
        true
    }
}

// Only the shell's file manager is launched, never the target executable.
pub fn reveal(value: &str) -> Result<(), &'static str> {
    let path = Path::new(value);
    if !path.is_absolute() {
        return Err(choose("An absolute path is required", "无法打开非绝对路径"));
    }
    let meta = path.metadata().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            choose("Path does not exist", "路径不存在")
        } else {
            choose("Cannot access path", "无法访问路径")
        }
    })?;
    if meta.is_dir() {
        let windows = std::env::var_os("SystemRoot")
            .ok_or(choose("Cannot find File Explorer", "无法定位资源管理器"))?;
        return Command::new(Path::new(&windows).join("explorer.exe"))
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|_| choose("Cannot open File Explorer", "无法打开资源管理器"));
    }

    // An absolute file PIDL with zero children asks Explorer to select the
    // item in its parent. No filename is parsed as a command or opened.
    use windows_sys::Win32::UI::Shell::{ILFree, SHOpenFolderAndSelectItems, SHParseDisplayName};
    unsafe {
        let mut pidl = std::ptr::null_mut();
        if SHParseDisplayName(
            wide(value).as_ptr(),
            std::ptr::null_mut(),
            &mut pidl,
            0,
            std::ptr::null_mut(),
        ) < 0
            || pidl.is_null()
        {
            return Err(choose("Cannot locate file", "无法定位文件"));
        }
        let status = SHOpenFolderAndSelectItems(pidl, 0, std::ptr::null(), 0);
        ILFree(pidl);
        if status < 0 {
            return Err(choose(
                "Cannot show file in File Explorer",
                "无法在资源管理器中定位文件",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::paint::{Assets, Image};
    use super::*;

    #[test]
    fn gui_project_path_keeps_original_when_selecting_across_ellipsis() {
        let assets = Assets::new();
        let frame = Image::blank(260, 80);
        let d = Draw {
            g: frame.graphics(),
            assets: &assets,
        };
        let mut links = Links::default();
        let id = PathId::Source;
        let value = r"D:\开发工具\🧰\applications\workspace\storefront\cart.toml";
        links.draw(&d, id, r(0., 0., 230., 24.), value, true, true);
        assert_eq!(links.tooltip(id).unwrap().1, value);
        let abbreviated = links.fields[&id].abbreviated.as_deref().unwrap();
        assert!(abbreviated.starts_with("D:") && abbreviated.ends_with("cart.toml"));
        links.begin(id, 0., 10.);
        links.finish(230., 10.);
        assert_eq!(links.selected(id), Some(value));
    }

    #[test]
    fn gui_drag_across_wrapped_path_copies_original_and_consumes_next_click() {
        let assets = Assets::new();
        let frame = Image::blank(200, 160);
        let d = Draw {
            g: frame.graphics(),
            assets: &assets,
        };
        let mut links = Links::default();
        let id = PathId::Exe;
        let value = r"D:\开发工具\🧰\Java 21\bin\java.exe";
        links.draw(&d, id, r(0., 0., 100., 160.), value, true, true);
        let last = (links.fields[&id].lines.len() as f32 - 0.5) * LINE_HEIGHT;
        assert!(last > LINE_HEIGHT);
        links.begin(id, 100., last);
        links.update(0., 10.);
        assert_eq!(links.finish(0., 10.), None);
        assert_eq!(links.selected(id), Some(value));
        links.begin(id, 8., 10.);
        assert_eq!(links.finish(8., 10.), None);
        assert_eq!(links.selected(id), None);
        links.begin(id, 8., 10.);
        assert_eq!(links.finish(8., 10.), Some(id));
    }

    #[test]
    fn gui_two_line_path_field_only_scrolls_past_two_lines() {
        let assets = Assets::new();
        let frame = Image::blank(200, 80);
        let d = Draw {
            g: frame.graphics(),
            assets: &assets,
        };
        let mut links = Links::default();
        let id = PathId::Target;
        links.draw(&d, id, r(0., 0., 160., 40.), r"D:\项目\cart", true, false);
        assert_eq!(links.fields[&id].rows(), 2);
        assert_eq!(links.fields[&id].max_scroll(), 0);
        assert!(!links.scroll(id, 1));
        let long = format!("D:\\{}", "long-folder\\".repeat(30));
        links.draw(&d, id, r(0., 0., 160., 40.), &long, true, false);
        assert!(links.fields[&id].lines.len() > 2);
        assert_eq!(
            links.fields[&id].max_scroll(),
            links.fields[&id].lines.len() - 2
        );
        assert!(links.scroll(id, 1));
        assert_eq!(links.fields[&id].first, 1);
    }

    #[test]
    fn gui_drag_back_to_start_is_not_a_click() {
        let assets = Assets::new();
        let frame = Image::blank(200, 40);
        let d = Draw {
            g: frame.graphics(),
            assets: &assets,
        };
        let mut links = Links::default();
        let id = PathId::Home;
        links.draw(&d, id, r(0., 0., 200., 20.), r"D:\开发工具", true, false);
        links.begin(id, 3., 10.);
        links.update(50., 10.);
        assert_eq!(links.finish(3., 10.), None);
    }
}
