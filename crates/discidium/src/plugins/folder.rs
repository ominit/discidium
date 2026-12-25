use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use discidium_plugin::Plugin;

const DEEPEST: usize = 8;
const MADE_BY_GLEAM: &str = "build";

pub type Stamp = BTreeMap<PathBuf, (Option<SystemTime>, u64)>;

pub enum Found {
    Same,
    Read(Arc<dyn Plugin>, Stamp),
    Broken(String),
}

pub struct FoundPlugin {
    pub id: String,
    pub found: Found,
}

pub fn id_of(folder: &str) -> String {
    format!("plugins/{folder}")
}

pub fn folder_of(id: &str) -> &str {
    id.strip_prefix("plugins/").unwrap_or(id)
}

pub type Open = Arc<dyn Fn(&Path) -> Result<Arc<dyn Plugin>, String> + Send + Sync>;

pub fn scan(folder: &Path, known: &BTreeMap<String, Stamp>, open: &Open) -> Vec<FoundPlugin> {
    let Ok(inside) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<FoundPlugin> = inside
        .filter_map(|item| {
            let path = item.ok()?.path();
            let name = path.file_name()?.to_str()?;
            if name.starts_with('.') || !path.is_dir() {
                return None;
            }
            let id = id_of(name);
            let mut stamp = Stamp::new();
            note(&path, DEEPEST, &mut stamp);
            let found = if known.get(&id) == Some(&stamp) {
                Found::Same
            } else {
                match open(&path) {
                    Ok(plugin) => Found::Read(plugin, stamp),
                    Err(problem) => Found::Broken(problem),
                }
            };
            Some(FoundPlugin { id, found })
        })
        .collect();
    found.sort_by(|a, b| a.id.cmp(&b.id));
    found
}

fn note(folder: &Path, deeper: usize, stamp: &mut Stamp) {
    let Ok(inside) = std::fs::read_dir(folder) else {
        return;
    };
    for path in inside.filter_map(|item| Some(item.ok()?.path())) {
        let ours = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| !name.starts_with('.') && name != MADE_BY_GLEAM);
        let Some(details) = path.metadata().ok().filter(|_| ours) else {
            continue;
        };
        if details.is_dir() {
            if deeper > 0 {
                note(&path, deeper - 1, stamp);
            }
        } else {
            stamp.insert(path, (details.modified().ok(), details.len()));
        }
    }
}
