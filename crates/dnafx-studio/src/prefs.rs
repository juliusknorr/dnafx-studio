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

/// The entry of `all` whose name was saved; anything unknown is the default.
pub fn pick<T: Copy + Default>(all: &[T], name: impl Fn(T) -> &'static str, saved: &str) -> T {
    all.iter()
        .copied()
        .find(|&t| name(t) == saved.trim())
        .unwrap_or_default()
}

/// Light or dark UI; System follows macOS live.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];

    pub fn name(self) -> &'static str {
        match self {
            Appearance::System => "System",
            Appearance::Light => "Light",
            Appearance::Dark => "Dark",
        }
    }

    pub fn load() -> Self {
        pick(&Self::ALL, Self::name, &read("appearance"))
    }

    pub fn save(self) -> std::io::Result<()> {
        write("appearance", self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::{Appearance, pick};

    #[test]
    fn saved_names_load_back() {
        for a in Appearance::ALL {
            assert_eq!(pick(&Appearance::ALL, Appearance::name, a.name()), a);
        }
        assert_eq!(
            pick(&Appearance::ALL, Appearance::name, "Dark\n"),
            Appearance::Dark
        );
        assert_eq!(
            pick(&Appearance::ALL, Appearance::name, "junk"),
            Appearance::System
        );
    }
}
