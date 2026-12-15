use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

struct FolderNode {
    path: PathBuf,
    children: Vec<PathBuf>,
    loaded: bool,
    loading: bool,
    error: Option<String>,
}

impl FolderNode {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            children: Vec::new(),
            loaded: false,
            loading: false,
            error: None,
        }
    }

    fn needs_load(&self) -> bool {
        !self.loading && (!self.loaded || self.error.is_some())
    }
}

#[derive(Clone, Debug)]
pub enum FolderPlaceholder {
    Loading,
    Error(String),
}

#[derive(Clone)]
pub struct VisibleFolder {
    pub path: PathBuf,
    pub depth: usize,
    pub expanded: bool,
    pub has_children: bool,
    pub placeholder: Option<FolderPlaceholder>,
}

#[derive(Default)]
pub struct FolderTree {
    roots: Vec<PathBuf>,
    nodes: BTreeMap<String, FolderNode>,
    expanded: BTreeSet<String>,
    pub selected: Option<PathBuf>,
    pub generation: u64,
    pub pending: usize,
    pub visible: Vec<VisibleFolder>,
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

pub fn home_directory() -> Option<PathBuf> {
    ["USERPROFILE", "HOME"]
        .into_iter()
        .filter_map(|name| std::env::var_os(name))
        .map(PathBuf::from)
        .map(|path| clean_path(&path))
        .find(|path| path.is_absolute() && path.is_dir())
}

pub fn accessible_directory(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() || !path.is_dir() || fs::read_dir(path).is_err() {
        return None;
    }
    Some(clean_path(path))
}

pub fn read_directories(path: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = fs::read_dir(path).map_err(|error| format!("无法读取目录 · {error}"))?;
    let mut children = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("无法读取目录 · {error}"))?;
        let kind = entry
            .file_type()
            .map_err(|error| format!("无法读取目录 · {error}"))?;
        if kind.is_dir() || (kind.is_symlink() && entry.path().is_dir()) {
            children.push(entry.path());
        }
    }
    children.sort_by_cached_key(|path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    });
    Ok(children)
}

impl FolderTree {
    fn ensure_node(&mut self, path: &Path) -> String {
        let key = folder_key(path);
        self.nodes
            .entry(key.clone())
            .or_insert_with(|| FolderNode::new(clean_path(path)));
        key
    }

    fn mark_loading(&mut self, key: &str) -> bool {
        let Some(node) = self.nodes.get_mut(key) else {
            return false;
        };
        if !node.needs_load() {
            return false;
        }
        node.loading = true;
        node.error = None;
        node.loaded = false;
        node.children.clear();
        self.pending += 1;
        true
    }

    pub fn reset(&mut self, roots: Vec<PathBuf>) {
        self.generation += 1;
        self.roots = roots;
        self.nodes.clear();
        self.expanded.clear();
        self.selected = None;
        self.pending = 0;
        self.reveal_selected = false;
        self.visible.clear();
        for root in self.roots.clone() {
            self.nodes.insert(folder_key(&root), FolderNode::new(root));
        }
        self.rebuild();
    }

    pub fn cancel(&mut self) {
        self.generation += 1;
        self.pending = 0;
    }

    pub fn expand_chain(&mut self, path: &Path) -> Vec<PathBuf> {
        let Some(root) = path.ancestors().last().map(clean_path) else {
            return Vec::new();
        };
        if !self
            .roots
            .iter()
            .any(|known| folder_key(known) == folder_key(&root))
        {
            self.roots.push(root.clone());
            self.roots.sort_by_cached_key(|path| folder_key(path));
            self.ensure_node(&root);
        }
        let chain: Vec<PathBuf> = path
            .ancestors()
            .map(clean_path)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let mut loads = Vec::new();
        for part in chain {
            let key = self.ensure_node(&part);
            self.expanded.insert(key.clone());
            if self.mark_loading(&key) {
                loads.push(part);
            }
        }
        self.rebuild();
        loads
    }

    pub fn toggle(&mut self, path: &Path) -> Option<PathBuf> {
        let key = self.ensure_node(path);
        if self.expanded.remove(&key) {
            self.rebuild();
            return None;
        }
        self.expanded.insert(key.clone());
        let load = self.mark_loading(&key).then(|| clean_path(path));
        self.rebuild();
        load
    }

    pub fn finish_load(&mut self, path: &Path, result: Result<Vec<PathBuf>, String>) {
        let key = folder_key(path);
        let Some(node) = self.nodes.get(&key) else {
            return;
        };
        if !node.loading {
            return;
        }
        self.pending = self.pending.saturating_sub(1);
        match result {
            Ok(children) => {
                let children: Vec<PathBuf> = children
                    .into_iter()
                    .map(|child| clean_path(&child))
                    .collect();
                for child in &children {
                    let child_key = folder_key(child);
                    if let Some(node) = self.nodes.get_mut(&child_key) {
                        node.path.clone_from(child);
                    } else {
                        self.nodes.insert(child_key, FolderNode::new(child.clone()));
                    }
                }
                if let Some(node) = self.nodes.get_mut(&key) {
                    node.loading = false;
                    node.loaded = true;
                    node.error = None;
                    node.children = children;
                }
            }
            Err(error) => {
                if let Some(node) = self.nodes.get_mut(&key) {
                    node.loading = false;
                    node.loaded = true;
                    node.error = Some(error);
                    node.children.clear();
                }
            }
        }
        self.rebuild();
    }

    fn push_visible(&self, path: &Path, depth: usize, rows: &mut Vec<VisibleFolder>) {
        let key = folder_key(path);
        let Some(node) = self.nodes.get(&key) else {
            return;
        };
        let expanded = self.expanded.contains(&key);
        let has_children =
            node.loading || !node.loaded || node.error.is_some() || !node.children.is_empty();
        rows.push(VisibleFolder {
            path: node.path.clone(),
            depth,
            expanded,
            has_children,
            placeholder: None,
        });
        if !expanded {
            return;
        }
        if node.loading || !node.loaded && node.error.is_none() {
            rows.push(VisibleFolder {
                path: node.path.clone(),
                depth: depth + 1,
                expanded: false,
                has_children: false,
                placeholder: Some(FolderPlaceholder::Loading),
            });
            return;
        }
        if let Some(error) = &node.error {
            rows.push(VisibleFolder {
                path: node.path.clone(),
                depth: depth + 1,
                expanded: false,
                has_children: false,
                placeholder: Some(FolderPlaceholder::Error(error.clone())),
            });
            return;
        }
        for child in &node.children {
            self.push_visible(child, depth + 1, rows);
        }
    }

    pub fn rebuild(&mut self) {
        let mut rows = Vec::new();
        for root in &self.roots {
            self.push_visible(root, 0, &mut rows);
        }
        self.visible = rows;
    }

    pub fn selectable_row(&self, index: usize) -> Option<PathBuf> {
        self.visible
            .get(index)
            .filter(|row| row.placeholder.is_none())
            .map(|row| row.path.clone())
    }

    pub fn toggle_target(&self, index: usize) -> Option<PathBuf> {
        self.visible
            .get(index)
            .filter(|row| row.placeholder.is_none() && row.has_children)
            .map(|row| row.path.clone())
    }

    pub fn is_selected(&self, path: &Path) -> bool {
        self.selected
            .as_deref()
            .is_some_and(|selected| folder_key(selected) == folder_key(path))
    }

    pub fn selected_index(&self) -> Option<usize> {
        let selected = self.selected.as_deref()?;
        let key = folder_key(selected);
        self.visible
            .iter()
            .position(|row| row.placeholder.is_none() && folder_key(&row.path) == key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        tree.selected = Some(administrator.clone());

        tree.finish_load(&root, Ok(vec![users.clone(), windows.clone()]));
        tree.finish_load(&users, Ok(vec![administrator.clone(), public.clone()]));
        tree.finish_load(&administrator, Ok(vec![desktop.clone(), documents.clone()]));
        let visible: Vec<_> = tree
            .visible
            .iter()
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
        assert!(tree.visible.iter().any(|row| row.path == windows));
        tree.finish_load(&windows, Ok(vec![system32.clone()]));
        assert!(
            tree.visible
                .iter()
                .any(|row| row.path == windows && row.expanded)
        );
        assert!(tree.visible.iter().any(|row| row.path == system32));
        assert!(tree.visible.iter().any(|row| row.path == desktop));
        assert_eq!(
            tree.toggle_target(
                tree.visible
                    .iter()
                    .position(|row| row.path == windows)
                    .unwrap()
            ),
            Some(windows.clone())
        );

        let users_index = tree
            .visible
            .iter()
            .position(|row| row.path == users)
            .unwrap();
        assert_eq!(tree.toggle_target(users_index), Some(users.clone()));
        assert_eq!(tree.toggle(&users), None);
        assert!(!tree.visible.iter().any(|row| row.path == desktop));
        assert!(tree.visible.iter().any(|row| row.path == system32));
        assert_eq!(tree.toggle(&users), None);
        assert!(tree.visible.iter().any(|row| row.path == desktop));
        assert!(tree.visible.iter().any(|row| row.path == public));
    }
}
