//! Small settings, one plain text file each next to the setlist.

use std::path::PathBuf;

fn path(key: &str) -> PathBuf {
    crate::setlist::Setlist::path().with_file_name(key)
}

pub fn read(key: &str) -> String {
    std::fs::read_to_string(path(key)).unwrap_or_default()
}

pub fn write(key: &str, value: &str) -> std::io::Result<()> {
    let path = path(key);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, value)
}
