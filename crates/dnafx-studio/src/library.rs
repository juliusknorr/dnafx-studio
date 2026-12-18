//! Preset library: the .phb files in a folder on disk.

use crate::setlist::{config_dir, home};
use dnafx::preset::Preset;
use std::path::{Path, PathBuf};

pub struct Item {
    pub path: PathBuf,
    /// File name without extension.
    pub name: String,
    pub preset: Preset,
}

fn dir_file() -> PathBuf {
    config_dir().join("library-dir")
}

/// The chosen library folder, or the backups folder by default.
pub fn dir() -> PathBuf {
    std::fs::read_to_string(dir_file())
        .ok()
        .map(|s| PathBuf::from(s.trim()))
        .unwrap_or_else(|| home().join("Documents/dnafx-backups"))
}

pub fn set_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(config_dir())?;
    std::fs::write(dir_file(), dir.to_string_lossy().as_bytes())
}

/// Every readable .phb file under `dir` (four levels deep), sorted by path.
// ponytail: scans and parses on the UI thread; a few hundred small files take milliseconds.
pub fn scan(dir: &Path) -> Vec<Item> {
    let mut items = Vec::new();
    walk(dir, 4, &mut items);
    items.sort_by(|a, b| a.path.cmp(&b.path));
    items
}

fn walk(dir: &Path, depth: usize, items: &mut Vec<Item>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|e| e.path()) {
        if path.is_dir() {
            if depth > 0 {
                walk(&path, depth - 1, items);
            }
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("phb"))
            && let Some(preset) = std::fs::read_to_string(&path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .and_then(|json| Preset::from_phb(&json, &Preset::empty(0)).ok())
        {
            let name = path
                .file_stem()
                .map_or(String::new(), |s| s.to_string_lossy().into_owned());
            items.push(Item { path, name, preset });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_finds_valid_phb_files_in_subfolders() {
        let dir = std::env::temp_dir().join(format!("dnafx-library-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let mut p = Preset::empty(0);
        p.name = "Lead".into();
        std::fs::write(dir.join("sub/b lead.phb"), p.to_phb().to_string()).unwrap();
        std::fs::write(dir.join("a broken.phb"), "{").unwrap();
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        let items = scan(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "b lead");
        assert_eq!(items[0].preset.name.trim(), "Lead");
    }
}
