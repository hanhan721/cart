use cart::{choose, format_message};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
};

#[derive(PartialEq)]
enum EntryKind {
    Directory,
    Executable,
}

pub(super) struct Entry {
    path: PathBuf,
    key: String,
    has_children: bool,
    kind: EntryKind,
}

impl Entry {
    fn new(path: PathBuf) -> Self {
        Self::with_children(path, true)
    }

    fn with_children(path: PathBuf, has_children: bool) -> Self {
        Self {
            key: folder_key(&path),
            path,
            has_children,
            kind: EntryKind::Directory,
        }
    }
}

// Only directories the user has opened need branch state. Siblings share
// one contiguous ID range, so a large reply can be installed in one move.
struct Branch {
    parent: Option<String>,
    deferred: Option<PathBuf>,
    open: bool,
    touched: u64,
    children: Result<usize, FolderPlaceholder>,
}

struct Span {
    start: usize,
    first_id: usize,
    depth: usize,
    placeholder: Option<FolderPlaceholder>,
}

#[derive(Clone, Debug)]
pub enum FolderPlaceholder {
    Loading,
    Error(String),
}

#[derive(Clone)]
pub struct VisibleFolder {
    pub id: usize,
    pub selected: bool,
    pub path: PathBuf,
    pub depth: usize,
    pub expanded: bool,
    pub has_children: bool,
    pub placeholder: Option<FolderPlaceholder>,
}

#[derive(Default)]
pub struct FolderTree {
    blocks: BTreeMap<usize, Vec<Entry>>,
    branches: HashMap<String, Branch>,
    revealed_children: HashMap<String, Vec<PathBuf>>,
    next_id: usize,
    clock: u64,
    spans: Vec<Span>,
    pub len: usize,
    pub selected: Option<PathBuf>,
    selected_key: String,
    selected_row: Option<usize>,
    pub pending: usize,
    pub reveal_selected: bool,
}

pub fn folder_key(path: &Path) -> String {
    let mut text = path.to_string_lossy().replace('/', "\\");
    while text.len() > 3 && text.ends_with('\\') {
        text.pop();
    }
    if text.len() == 2 && text.ends_with(':') {
        text.push('\\');
    }
    text.to_lowercase()
}

pub fn clean_path(path: &Path) -> PathBuf {
    let mut text = path.to_string_lossy().replace('/', "\\");
    while text.len() > 3 && text.ends_with('\\') {
        text.pop();
    }
    PathBuf::from(text)
}

pub fn drive_roots() -> Vec<PathBuf> {
    #[cfg(windows)]
    let mask = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
    #[cfg(not(windows))]
    let mask = 0u32;
    let mut roots: Vec<PathBuf> = (0..26)
        .filter(|bit| mask & (1 << bit) != 0)
        .map(|bit| PathBuf::from(format!("{}:\\", (b'A' + bit as u8) as char)))
        .collect();
    if roots.is_empty()
        && let Some(drive) = std::env::var_os("SystemDrive")
        && !drive.is_empty()
    {
        roots.push(PathBuf::from(format!(
            "{}\\",
            drive.to_string_lossy().trim_end_matches('\\')
        )));
    }
    if roots.is_empty() {
        roots.push(PathBuf::from("C:\\"));
    }
    roots
}

pub(super) fn home_directory() -> Option<PathBuf> {
    ["USERPROFILE", "HOME"]
        .into_iter()
        .filter_map(|name| std::env::var_os(name))
        .map(PathBuf::from)
        .find_map(|path| accessible_directory(&path))
}

pub fn accessible_directory(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() || !path.is_dir() || fs::read_dir(path).is_err() {
        return None;
    }
    Some(clean_path(path))
}

pub(super) fn read_entries(
    path: &Path,
    executables: bool,
    cancelled: impl Fn() -> bool,
) -> Result<Vec<Entry>, String> {
    let read_error =
        |error| format_message!("Cannot read folder · {error}", "无法读取目录 · {error}");
    let entries = fs::read_dir(path).map_err(read_error)?;
    let mut children = Vec::new();
    for entry in entries {
        if cancelled() {
            return Err(choose("Cancelled", "已取消").into());
        }
        let entry = entry.map_err(read_error)?;
        let Some(kind) = visible_entry(&entry, executables).map_err(read_error)? else {
            continue;
        };
        let path = entry.path();
        let has_children =
            kind == EntryKind::Directory && contains_entry(&path, executables, &cancelled);
        children.push(Entry {
            kind,
            ..Entry::with_children(path, has_children)
        });
    }
    children.sort_unstable_by(|a, b| a.key.cmp(&b.key));
    Ok(children)
}

fn visible_entry(entry: &fs::DirEntry, executables: bool) -> std::io::Result<Option<EntryKind>> {
    let ty = entry.file_type()?;
    let kind = if ty.is_dir() || (ty.is_symlink() && entry.path().is_dir()) {
        EntryKind::Directory
    } else if executables
        && entry
            .path()
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        && (ty.is_file() || entry.path().is_file())
    {
        EntryKind::Executable
    } else {
        return Ok(None);
    };
    if entry.file_name().to_string_lossy().starts_with('.') {
        return Ok(None);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
        const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
        if let Ok(metadata) = entry.metadata()
            && metadata.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0
        {
            return Ok(None);
        }
    }
    Ok(Some(kind))
}

fn contains_entry(path: &Path, executables: bool, cancelled: &impl Fn() -> bool) -> bool {
    let Ok(entries) = fs::read_dir(path) else {
        return false;
    };
    for entry in entries {
        if cancelled() {
            return false;
        }
        let Ok(entry) = entry else {
            continue;
        };
        if let Ok(Some(_)) = visible_entry(&entry, executables) {
            return true;
        }
    }
    false
}

impl FolderTree {
    pub fn reset(&mut self, roots: Vec<PathBuf>) {
        *self = Self::default();
        // Reserve the low IDs for drive letters and additional UNC roots.
        self.next_id = 1 << 20;
        self.blocks
            .insert(0, roots.into_iter().map(Entry::new).collect());
        self.rebuild();
    }

    pub fn select(&mut self, path: PathBuf, reveal: bool) {
        self.selected_key = folder_key(&path);
        self.selected = Some(path);
        self.reveal_selected = reveal;
    }

    pub fn clear_selection(&mut self) {
        self.selected = None;
        self.selected_key.clear();
        self.selected_row = None;
        self.reveal_selected = false;
    }

    #[cfg(test)]
    pub fn is_selected(&self, path: &Path) -> bool {
        self.selected_key == folder_key(path)
    }

    fn expand(&mut self, path: &Path) -> bool {
        self.clock += 1;
        let key = folder_key(path);
        if let Some(branch) = self.branches.get_mut(&key) {
            branch.open = true;
            branch.touched = self.clock;
            if !matches!(branch.children, Err(FolderPlaceholder::Error(_))) {
                return false;
            }
        }
        self.branches.insert(
            key,
            Branch {
                parent: path.parent().map(folder_key),
                deferred: None,
                open: true,
                touched: self.clock,
                children: Err(FolderPlaceholder::Loading),
            },
        );
        self.pending += 1;
        true
    }

    pub fn expand_chain(&mut self, path: &Path) -> Vec<PathBuf> {
        let mut chain: Vec<_> = path.ancestors().map(clean_path).collect();
        chain.reverse();
        if let Some(root) = chain.first() {
            let roots = self.blocks.entry(0).or_default();
            let key = folder_key(root);
            if !roots.iter().any(|entry| entry.key == key) {
                roots.push(Entry::new(root.clone()));
            }
        }
        for pair in chain.windows(2) {
            let parent_key = folder_key(&pair[0]);
            let child_key = folder_key(&pair[1]);
            let extra = self.revealed_children.entry(parent_key).or_default();
            if !extra.iter().any(|path| folder_key(path) == child_key) {
                extra.push(pair[1].clone());
            }
        }
        for pair in chain.windows(2) {
            self.ensure_revealed_entry(&pair[0], &pair[1]);
        }
        chain.into_iter().filter(|part| self.expand(part)).collect()
    }

    fn ensure_revealed_entry(&mut self, parent: &Path, child: &Path) {
        let parent_key = folder_key(parent);
        let Some(base) = self
            .branches
            .get(&parent_key)
            .and_then(|branch| branch.children.as_ref().ok().copied())
        else {
            return;
        };
        let child_key = folder_key(child);
        let added = if let Some(entries) = self.blocks.get_mut(&base) {
            if entries.iter().any(|entry| entry.key == child_key) {
                false
            } else {
                entries.push(Entry::new(child.to_owned()));
                entries.sort_unstable_by(|a, b| a.key.cmp(&b.key));
                true
            }
        } else {
            false
        };
        if added {
            self.mark_has_children(parent);
        }
    }

    fn mark_has_children(&mut self, path: &Path) {
        let Some(parent) = path.parent() else {
            return;
        };
        let parent_key = folder_key(parent);
        let Some(base) = self
            .branches
            .get(&parent_key)
            .and_then(|branch| branch.children.as_ref().ok().copied())
        else {
            return;
        };
        let key = folder_key(path);
        if let Some(entries) = self.blocks.get_mut(&base)
            && let Some(entry) = entries.iter_mut().find(|entry| entry.key == key)
        {
            entry.has_children = true;
        }
    }

    fn merge_revealed(&self, parent_key: &str, entries: &mut Vec<Entry>) -> bool {
        let Some(extra) = self.revealed_children.get(parent_key) else {
            return false;
        };
        let mut added = false;
        for child in extra {
            let key = folder_key(child);
            if entries.iter().all(|entry| entry.key != key) {
                entries.push(Entry::new(child.clone()));
                added = true;
            }
        }
        if added {
            entries.sort_unstable_by(|a, b| a.key.cmp(&b.key));
        }
        added
    }

    pub fn toggle(&mut self, path: &Path) -> Option<PathBuf> {
        let load = if let Some(branch) = self.branches.get_mut(&folder_key(path))
            && branch.open
        {
            branch.open = false;
            None
        } else {
            self.expand(path).then(|| path.to_owned())
        };
        self.rebuild();
        load
    }

    // Leave requests that don't fit the bounded worker queue on their branch.
    // Each completion releases capacity without making the UI wait for a slot.
    pub(super) fn defer(&mut self, path: PathBuf) {
        if let Some(branch) = self.branches.get_mut(&folder_key(&path)) {
            branch.deferred = Some(path);
        }
    }

    pub(super) fn resume(&mut self, mut submit: impl FnMut(PathBuf) -> Result<(), PathBuf>) {
        for branch in self.branches.values_mut() {
            if let Some(path) = branch.deferred.take()
                && let Err(path) = submit(path)
            {
                branch.deferred = Some(path);
                break;
            }
        }
    }

    pub(super) fn finish_load(&mut self, path: &Path, result: Result<Vec<Entry>, String>) {
        let key = folder_key(path);
        if !self
            .branches
            .get(&key)
            .is_some_and(|branch| matches!(branch.children, Err(FolderPlaceholder::Loading)))
        {
            return;
        }
        self.pending -= 1;
        let children = match result {
            Ok(mut entries) => {
                let added = self.merge_revealed(&key, &mut entries);
                let id = self.next_id;
                self.next_id += entries.len().max(1);
                self.blocks.insert(id, entries);
                if added {
                    self.mark_has_children(path);
                }
                Ok(id)
            }
            Err(error) => Err(FolderPlaceholder::Error(error)),
        };
        if let Some(branch) = self.branches.get_mut(&key) {
            branch.children = children;
        }
    }

    // Index runs of consecutive siblings. An unopened sibling, regardless of
    // its position in a 100k-entry directory, needs no individual UI node.
    pub fn rebuild(&mut self) {
        self.trim_cache(16_384, 256);
        self.spans.clear();
        self.len = 0;
        self.selected_row = None;
        let mut open: HashMap<Option<&str>, Vec<&str>> = HashMap::new();
        for (key, branch) in &self.branches {
            if branch.open {
                open.entry(branch.parent.as_deref()).or_default().push(key);
            }
        }
        let mut index = RowIndex {
            blocks: &self.blocks,
            branches: &self.branches,
            open,
            spans: &mut self.spans,
            len: 0,
        };
        if self.blocks.contains_key(&0) {
            index.append(0, None, 0);
        }
        self.len = index.len;
        if let Some(path) = &self.selected {
            let base = match path.parent() {
                Some(parent) => self
                    .branches
                    .get(&folder_key(parent))
                    .and_then(|b| b.children.as_ref().ok().copied()),
                None => Some(0),
            };
            if let Some(base) = base
                && let Some(block) = self.blocks.get(&base)
                && let Some(offset) = find_entry(block, base, &self.selected_key)
            {
                let id = base + offset;
                for (i, span) in self.spans.iter().enumerate() {
                    let end = self.spans.get(i + 1).map_or(self.len, |next| next.start);
                    if span.placeholder.is_none()
                        && id >= span.first_id
                        && id - span.first_id < end - span.start
                    {
                        self.selected_row = Some(span.start + (id - span.first_id));
                        break;
                    }
                }
            }
        }
    }

    // Soft limits: never evict a visible branch or an in-flight request.
    fn trim_cache(&mut self, max_entries: usize, max_branches: usize) {
        let mut count: usize = self.blocks.values().map(Vec::len).sum();
        if count <= max_entries && self.branches.len() <= max_branches {
            return;
        }
        let mut closed: Vec<_> = self
            .branches
            .iter()
            .filter(|(_, b)| !b.open)
            .map(|(k, b)| (b.touched, k.clone()))
            .collect();
        closed.sort_unstable();
        for (_, key) in closed {
            let prefix = if key.ends_with('\\') {
                key.clone()
            } else {
                format!("{key}\\")
            };
            let under = |s: &str| s == key || s.starts_with(&prefix);
            if self
                .branches
                .iter()
                .any(|(k, b)| under(k) && matches!(b.children, Err(FolderPlaceholder::Loading)))
            {
                continue;
            }
            self.branches.retain(|k, b| {
                if !under(k) {
                    return true;
                }
                if let Ok(base) = b.children
                    && let Some(entries) = self.blocks.remove(&base)
                {
                    count -= entries.len();
                }
                false
            });
            if count <= max_entries && self.branches.len() <= max_branches {
                break;
            }
        }
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selected_row
    }

    // Reuse the tree's stable entry IDs when browsing just one directory.
    pub fn children(&self) -> Result<(usize, usize), FolderPlaceholder> {
        let base = if self.selected.is_none() {
            0
        } else {
            self.branches
                .get(&self.selected_key)
                .ok_or(FolderPlaceholder::Loading)?
                .children
                .clone()?
        };
        Ok((base, self.blocks.get(&base).map_or(0, Vec::len)))
    }

    fn entry(&self, id: usize) -> Option<&Entry> {
        let (base, entries) = self.blocks.range(..=id).next_back()?;
        entries.get(id - base)
    }

    pub fn path(&self, id: usize) -> Option<PathBuf> {
        Some(self.entry(id)?.path.clone())
    }

    pub fn is_executable(&self, id: usize) -> bool {
        self.entry(id)
            .is_some_and(|entry| entry.kind == EntryKind::Executable)
    }

    pub fn row(&self, index: usize) -> Option<VisibleFolder> {
        if index >= self.len {
            return None;
        }
        let span = &self.spans[self.spans.partition_point(|s| s.start <= index) - 1];
        let id = span.first_id + (index - span.start);
        let entry = self.entry(id)?;
        let branch = self.branches.get(&entry.key);
        let has_children = entry.has_children
            && !branch
                .is_some_and(|b| matches!(b.children, Ok(base) if self.blocks[&base].is_empty()));
        Some(VisibleFolder {
            id,
            selected: self.selected_key == entry.key,
            path: entry.path.clone(),
            depth: span.depth,
            expanded: branch.is_some_and(|b| b.open),
            has_children,
            placeholder: span.placeholder.clone(),
        })
    }

    #[cfg(test)]
    pub fn rows(&self) -> impl Iterator<Item = VisibleFolder> + '_ {
        (0..self.len).filter_map(|i| self.row(i))
    }
}

fn find_entry(entries: &[Entry], base: usize, key: &str) -> Option<usize> {
    if base == 0 {
        entries.iter().position(|e| e.key == key)
    } else {
        entries.binary_search_by(|e| e.key.as_str().cmp(key)).ok()
    }
}

struct RowIndex<'a> {
    blocks: &'a BTreeMap<usize, Vec<Entry>>,
    branches: &'a HashMap<String, Branch>,
    open: HashMap<Option<&'a str>, Vec<&'a str>>,
    spans: &'a mut Vec<Span>,
    len: usize,
}

impl RowIndex<'_> {
    fn append(&mut self, base: usize, parent: Option<&str>, depth: usize) {
        let entries = &self.blocks[&base];
        let mut offsets: Vec<_> = self
            .open
            .get(&parent)
            .into_iter()
            .flatten()
            .filter_map(|key| find_entry(entries, base, key))
            .collect();
        offsets.sort_unstable();
        let mut first = 0;
        for offset in offsets {
            self.spans.push(Span {
                start: self.len,
                first_id: base + first,
                depth,
                placeholder: None,
            });
            self.len += offset + 1 - first;
            first = offset + 1;
            let key = &entries[offset].key;
            match &self.branches[key].children {
                Ok(child) => self.append(*child, Some(key), depth + 1),
                Err(state) => {
                    self.spans.push(Span {
                        start: self.len,
                        first_id: base + offset,
                        depth: depth + 1,
                        placeholder: Some(state.clone()),
                    });
                    self.len += 1;
                }
            }
        }
        if first < entries.len() {
            self.spans.push(Span {
                start: self.len,
                first_id: base + first,
                depth,
                placeholder: None,
            });
            self.len += entries.len() - first;
        }
    }
}

#[cfg(test)]
impl FolderTree {
    fn complete(&mut self, path: &Path, result: Result<Vec<PathBuf>, String>) {
        self.finish_load(
            path,
            result.map(|items| items.into_iter().map(Entry::new).collect()),
        );
        self.rebuild();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gui_folder_scan_marks_only_nonempty_directories_expandable() {
        let root = std::env::temp_dir().join(format!("cart-folder-probe-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("empty")).unwrap();
        fs::create_dir_all(root.join("parent").join("child")).unwrap();
        fs::create_dir_all(root.join(".dot-hidden")).unwrap();
        fs::create_dir_all(root.join("hidden-only").join(".secret")).unwrap();
        let attributed = root.join("attributed-hidden");
        fs::create_dir_all(&attributed).unwrap();
        #[cfg(windows)]
        {
            let status = std::process::Command::new("attrib")
                .arg("+h")
                .arg(&attributed)
                .status()
                .unwrap();
            assert!(status.success());
        }
        fs::write(root.join("file.txt"), b"x").unwrap();
        fs::write(root.join("empty").join("app.exe"), []).unwrap();
        fs::write(root.join("app.exe"), []).unwrap();

        let entries = read_entries(&root, false, || false).unwrap();
        let flag = |name: &str| {
            entries
                .iter()
                .find(|entry| entry.path == root.join(name))
                .map(|entry| entry.has_children)
                .unwrap()
        };
        assert!(!flag("empty"));
        assert!(!entries.iter().any(|entry| entry.path.ends_with("app.exe")));
        assert!(flag("parent"));
        assert!(!flag("hidden-only"));
        assert!(!entries.iter().any(|entry| entry.path.ends_with("file.txt")));
        assert!(
            !entries
                .iter()
                .any(|entry| entry.path.ends_with(".dot-hidden"))
        );
        #[cfg(windows)]
        assert!(!entries.iter().any(|entry| entry.path == attributed));
        #[cfg(windows)]
        let _ = std::process::Command::new("attrib")
            .arg("-h")
            .arg(&attributed)
            .status();
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn gui_folder_reveals_hidden_path_only_when_targeted() {
        let root = PathBuf::from(r"C:\");
        let visible = PathBuf::from(r"C:\visible");
        let hidden = PathBuf::from(r"C:\.hidden");
        let child = PathBuf::from(r"C:\.hidden\child");
        let mut tree = FolderTree::default();
        tree.reset(vec![root.clone()]);
        let loads = tree.expand_chain(&hidden);
        assert_eq!(loads, vec![root.clone(), hidden.clone()]);
        tree.select(hidden.clone(), true);
        tree.complete(&root, Ok(vec![visible.clone()]));
        assert!(!tree.rows().any(|row| row.path == child));
        assert!(
            tree.rows()
                .any(|row| row.path == hidden && row.selected && row.has_children)
        );
        tree.complete(&hidden, Ok(vec![child.clone()]));
        let paths: Vec<_> = tree
            .rows()
            .filter(|row| row.placeholder.is_none())
            .map(|row| row.path)
            .collect();
        assert_eq!(paths, vec![root, hidden, child, visible]);
    }

    #[test]
    fn gui_folder_deep_restore_resumes_after_queue_saturation() {
        let mut tree = FolderTree::default();
        let root = PathBuf::from(r"D:\");
        tree.reset(vec![root.clone()]);
        let target = (0..150).fold(root, |path, _| path.join("x"));
        tree.select(target.clone(), true);
        let chain = tree.expand_chain(&target);
        for path in &chain[128..] {
            tree.defer(path.clone());
        }
        let mut ready = chain[..128].to_vec();
        while let Some(path) = ready.pop() {
            let children = if path == target {
                Vec::new()
            } else {
                vec![Entry::new(path.join("x"))]
            };
            tree.finish_load(&path, Ok(children));
            tree.resume(|path| {
                if ready.len() >= 128 {
                    return Err(path);
                }
                ready.push(path);
                Ok(())
            });
        }
        tree.rebuild();
        assert_eq!(tree.pending, 0);
        assert_eq!(tree.selected_index(), Some(150));
        assert_eq!(tree.row(150).unwrap().path, target);
    }

    #[test]
    fn gui_folder_large_directory_keeps_ids_when_earlier_branches_change() {
        let root = PathBuf::from(r"D:\");
        let first = root.join("00000");
        let last = root.join("19999");
        let mut tree = FolderTree::default();
        tree.reset(vec![root.clone()]);
        tree.select(last.clone(), true);
        tree.expand_chain(&last);
        tree.finish_load(&last, Ok(Vec::new()));
        tree.complete(
            &root,
            Ok((0..20_000).map(|i| root.join(format!("{i:05}"))).collect()),
        );
        assert_eq!(tree.selected_index(), Some(20_000));
        let id = tree.row(20_000).unwrap().id;
        tree.toggle(&first);
        tree.complete(&first, Ok(vec![first.join("a"), first.join("b")]));
        assert_eq!(tree.selected_index(), Some(20_002));
        assert_eq!(tree.row(20_002).unwrap().id, id);
        assert_eq!(tree.path(id), Some(last));
        tree.toggle(&first);
        assert_eq!(tree.selected_index(), Some(20_000));
        assert_eq!(tree.toggle(&first), Some(first.clone()));
        tree.complete(&first, Ok(vec![first.join("new")]));
        assert_eq!(tree.row(2).unwrap().path, first.join("new"));
    }

    #[test]
    fn gui_folder_tree_expands_lazily_and_keeps_previous_branches() {
        let root = PathBuf::from(r"C:\");
        let users = PathBuf::from(r"C:\Users");
        let administrator = PathBuf::from(r"C:\Users\Administrator");
        let public = PathBuf::from(r"C:\Users\Public");
        let windows = PathBuf::from(r"C:\Windows");
        let system32 = PathBuf::from(r"C:\Windows\System32");
        let desktop = PathBuf::from(r"C:\Users\Administrator\Desktop");
        let documents = PathBuf::from(r"C:\Users\Administrator\Documents");

        let mut tree = FolderTree::default();
        tree.reset(vec![root.clone()]);
        let loads = tree.expand_chain(&administrator);
        assert_eq!(
            loads,
            vec![root.clone(), users.clone(), administrator.clone()]
        );
        tree.select(administrator.clone(), true);

        tree.complete(&root, Ok(vec![users.clone(), windows.clone()]));
        tree.complete(&users, Ok(vec![administrator.clone(), public.clone()]));
        tree.complete(&administrator, Ok(vec![desktop.clone(), documents.clone()]));
        let visible: Vec<_> = tree
            .rows()
            .filter(|row| row.placeholder.is_none())
            .map(|row| row.path.clone())
            .collect();
        assert_eq!(
            visible,
            vec![
                root.clone(),
                users.clone(),
                administrator.clone(),
                desktop.clone(),
                documents.clone(),
                public.clone(),
                windows.clone()
            ]
        );
        assert!(tree.is_selected(&administrator));
        assert_eq!(tree.selected_index(), Some(2));

        let windows_load = tree.toggle(&windows);
        assert_eq!(windows_load, Some(windows.clone()));
        assert!(tree.rows().any(|row| row.path == windows));
        tree.complete(&windows, Ok(vec![system32.clone()]));
        assert!(tree.rows().any(|row| row.path == windows && row.expanded));
        assert!(tree.rows().any(|row| row.path == system32));
        assert!(tree.rows().any(|row| row.path == desktop));
        assert_eq!(
            tree.path(tree.rows().find(|row| row.path == windows).unwrap().id),
            Some(windows.clone())
        );

        let users_index = tree.rows().find(|row| row.path == users).unwrap().id;
        assert_eq!(tree.path(users_index), Some(users.clone()));
        assert_eq!(tree.toggle(&users), None);
        assert!(!tree.rows().any(|row| row.path == desktop));
        assert!(tree.rows().any(|row| row.path == system32));
        assert_eq!(tree.toggle(&users), None);
        assert!(tree.rows().any(|row| row.path == desktop));
        assert!(tree.rows().any(|row| row.path == public));
    }
}
