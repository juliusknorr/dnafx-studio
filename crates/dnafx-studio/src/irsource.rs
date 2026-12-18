//! Finding IRs to try: recommended free packs, and the WAVs inside packs on disk.

use std::path::{Path, PathBuf};

pub struct Pack {
    pub name: &'static str,
    pub cabs: &'static str,
    pub url: &'static str,
    pub note: &'static str,
}

/// TONE3000's community IR library, and its cabinet IRs.
pub const TONE3000_IRS: &str = "https://www.tone3000.com/categories/format/ir";
pub const TONE3000_CABS: &str = "https://www.tone3000.com/search?gear=cab&format=ir";

/// Free cab IRs whose pages offered a download when checked (2026-12).
pub const RECOMMENDED: &[Pack] = &[
    Pack {
        name: "Origin Effects IR Cab Library",
        cabs: "11 classics: Fender, Marshall, Vox AC30, Bogner, Magnatone",
        url: "https://origineffects.com/product/ir-cab-library/",
        note: "Direct download after accepting the licence",
    },
    Pack {
        name: "Kalthallen Cabs Free",
        cabs: "4x12 cabinets, many mics",
        url: "https://shop.kalthallen.de/?page_id=423",
        note: "Direct download",
    },
    Pack {
        name: "Redwirez Marshall 1960A",
        cabs: "Marshall 4x12 Greenback, 4 mics",
        url: "https://redwirez.com/pages/the-marshall-1960a-ir-pack",
        note: "Download link by email",
    },
    Pack {
        name: "God's Cab",
        cabs: "Mesa 4x12 V30, 700+ mic positions",
        url: "https://line6podhditalia.gumroad.com/l/gods-cab-impulse-response-pack",
        note: "Free on a third-party Gumroad page",
    },
];

fn has_ext(p: &Path, ext: &str) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

fn is_archive(p: &Path) -> bool {
    ["zip", "rar", "7z"].iter().any(|e| has_ext(p, e))
}

/// The WAV files an entry holds: itself, the files in a folder, or the contents of an
/// archive (zip, rar, 7z), unpacked into `cache` with the system's `tar`.
pub fn wavs_in(entry: &Path, cache: &Path) -> Result<Vec<PathBuf>, String> {
    files_in(entry, cache, "wav")
}

/// Like [`wavs_in`], for files ending in `ext`.
pub fn files_in(entry: &Path, cache: &Path, ext: &str) -> Result<Vec<PathBuf>, String> {
    if is_archive(entry) {
        let stem = entry.file_stem().unwrap_or_default();
        let dest = cache.join(stem);
        std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
        let status = std::process::Command::new("/usr/bin/tar")
            .arg("-xf")
            .arg(entry)
            .arg("-C")
            .arg(&dest)
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("could not unpack {}", entry.display()));
        }
        return Ok(files_in_dir(&dest, ext));
    }
    if entry.is_dir() {
        return Ok(files_in_dir(entry, ext));
    }
    Ok(has_ext(entry, ext)
        .then(|| entry.to_path_buf())
        .into_iter()
        .collect())
}

fn files_in_dir(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0)];
    while let Some((d, depth)) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in read.flatten() {
            let p = e.path();
            let hidden = p
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.') || n == "__MACOSX");
            if hidden {
                continue;
            }
            if p.is_dir() && depth < 6 {
                stack.push((p, depth + 1));
            } else if has_ext(&p, ext) {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Short label for a WAV in a pack: its name plus the folder it sits in.
pub fn label(path: &Path) -> String {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    match path.parent().and_then(|p| p.file_name()) {
        Some(dir) => format!("{name} · {}", dir.to_string_lossy()),
        None => name.into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{files_in, label, wavs_in};

    #[test]
    fn finds_wavs_in_files_folders_and_zips() {
        let root = std::env::temp_dir().join(format!("dnafx-irsource-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (downloads, cache, pack) = (root.join("dl"), root.join("cache"), root.join("pack"));
        std::fs::create_dir_all(pack.join("Mesa 4x12/.hidden")).unwrap();
        std::fs::create_dir_all(&downloads).unwrap();
        std::fs::write(pack.join("Mesa 4x12/SM57.wav"), b"x").unwrap();
        std::fs::write(pack.join("Mesa 4x12/.hidden/x.wav"), b"x").unwrap();
        std::fs::write(pack.join("Mesa 4x12/readme.txt"), b"x").unwrap();
        std::fs::write(pack.join("Mesa 4x12/JCM800.nam"), b"x").unwrap();
        let zip = downloads.join("pack.zip");
        let ok = std::process::Command::new("/usr/bin/ditto")
            .args(["-c", "-k"])
            .arg(&pack)
            .arg(&zip)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        std::fs::write(downloads.join("single.wav"), b"x").unwrap();

        let wavs = wavs_in(&zip, &cache).unwrap();
        assert_eq!(wavs.len(), 1, "{wavs:?}");
        assert_eq!(label(&wavs[0]), "SM57 · Mesa 4x12");
        assert_eq!(
            wavs_in(&downloads.join("single.wav"), &cache)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(wavs_in(&pack, &cache).unwrap().len(), 1);
        let nams = files_in(&pack, &cache, "nam").unwrap();
        assert_eq!(nams.len(), 1, "{nams:?}");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
