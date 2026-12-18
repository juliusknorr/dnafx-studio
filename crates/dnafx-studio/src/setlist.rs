//! A gig setlist: an ordered list of preset slots, saved as JSON.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// Where the app keeps its own files.
pub fn config_dir() -> PathBuf {
    home().join("Library/Application Support/dnafx-studio")
}

#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
pub struct Setlist {
    pub slots: Vec<u8>,
}

impl Setlist {
    /// Slot `delta` steps from `current`; from outside the list, forward starts at the top.
    pub fn step(&self, current: u8, delta: isize) -> Option<u8> {
        let last = self.slots.len().checked_sub(1)?;
        let i = match self.slots.iter().position(|&s| s == current) {
            Some(i) => i.saturating_add_signed(delta).min(last),
            None if delta > 0 => 0,
            None => last,
        };
        Some(self.slots[i])
    }

    // ponytail: one setlist in a fixed file, add named setlists when someone needs a second one.
    pub fn path() -> PathBuf {
        config_dir().join("setlist.json")
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_within_the_list_and_stops_at_the_ends() {
        let s = Setlist {
            slots: vec![160, 3, 151],
        };
        assert_eq!(s.step(160, 1), Some(3));
        assert_eq!(s.step(151, 1), Some(151));
        assert_eq!(s.step(160, -1), Some(160));
        assert_eq!(s.step(42, 1), Some(160));
        assert_eq!(s.step(42, -1), Some(151));
        assert_eq!(Setlist::default().step(1, 1), None);
    }
}
