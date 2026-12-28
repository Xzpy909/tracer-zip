//! Drives, places and changes on the disk.

use crate::theme::Icon;
use std::path::{Path, PathBuf};
use std::{fs, io};

#[derive(Clone, Debug)]
pub struct Drive {
    pub name: String,
    pub path: PathBuf,
    pub free: Option<u64>,
}

/// All drives. This can take a while if one of them is in the network.
#[cfg(windows)]
pub fn drives() -> Vec<Drive> {
    #[allow(unsafe_code)]
    // SAFETY: This function has no conditions. It returns a bit for each letter.
    let letters = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
    (0..26u8)
        .filter(|i| letters >> i & 1 == 1)
        .map(|i| {
            let name = format!("{}:", (b'A' + i) as char);
            let path = PathBuf::from(format!("{name}\\"));
            Drive {
                free: free_space(&path),
                name,
                path,
            }
        })
        .collect()
}

#[cfg(not(windows))]
pub fn drives() -> Vec<Drive> {
    vec![Drive {
        name: "/".into(),
        path: "/".into(),
        free: free_space(Path::new("/")),
    }]
}

pub fn free_space(path: &Path) -> Option<u64> {
    fs4::available_space(path).ok()
}

/// The folders that people use most.
pub fn places() -> Vec<(Icon, &'static str, PathBuf)> {
    [
        (Icon::Desktop, "Desktop", dirs::desktop_dir()),
        (Icon::File, "Documents", dirs::document_dir()),
        (Icon::Downloads, "Downloads", dirs::download_dir()),
        (Icon::Picture, "Pictures", dirs::picture_dir()),
    ]
    .into_iter()
    .filter_map(|(icon, name, path)| Some((icon, name, path.filter(|p| p.is_dir())?)))
    .collect()
}

/// Gives something another name. Nothing is replaced.
pub fn rename(folder: &Path, old: &str, new: &str) -> io::Result<()> {
    let problem = |what: &str| Err(io::Error::new(io::ErrorKind::InvalidInput, what));
    if new.is_empty() || new == "." || new == ".." {
        return problem("This name is not possible.");
    }
    let forbidden = if cfg!(windows) { "\\/:*?\"<>|" } else { "/" };
    if new.contains(|c: char| forbidden.contains(c) || c.is_control()) {
        return problem(&format!("A name cannot have any of these: {forbidden}"));
    }
    let (from, to) = (folder.join(old), folder.join(new));
    // On Windows, a name that only differs in upper and lower case is the same file.
    let is_same = cfg!(windows) && old.to_lowercase() == new.to_lowercase();
    if !is_same && to.symlink_metadata().is_ok() {
        return problem("Something else has this name already.");
    }
    fs::rename(from, to)
}

/// Where deleted files go.
pub const BIN: &str = if cfg!(windows) {
    "Recycle Bin"
} else {
    "trash"
};

/// Moves files and folders to where they can be found again.
pub fn delete(paths: &[PathBuf]) -> Result<(), String> {
    trash::delete_all(paths).map_err(|e| {
        let about = format!("They could not be moved to the {BIN}.");
        match e {
            trash::Error::Os { description, .. } | trash::Error::Unknown { description } => {
                format!("{about} {description}")
            }
            _ => about,
        }
    })
}

/// The folders that lead to this one, with it as the last one.
pub fn crumbs(path: &Path) -> Vec<(String, PathBuf)> {
    let mut crumbs: Vec<_> = path
        .ancestors()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| {
            let name = match p.file_name() {
                Some(name) => name.to_string_lossy().into_owned(),
                None => {
                    let root = p.to_string_lossy();
                    match root.trim_end_matches('\\') {
                        "" => root.into_owned(),
                        name => name.to_owned(),
                    }
                }
            };
            (name, p.to_owned())
        })
        .collect();
    crumbs.reverse();
    crumbs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renaming_replaces_nothing() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a"), "1").unwrap();
        fs::write(dir.path().join("b"), "2").unwrap();
        for bad in ["b", "", "..", "x/y"] {
            assert!(rename(dir.path(), "a", bad).is_err(), "{bad}");
        }
        assert_eq!(fs::read(dir.path().join("b")).unwrap(), b"2");
        rename(dir.path(), "a", "c").unwrap();
        assert_eq!(fs::read(dir.path().join("c")).unwrap(), b"1");
        rename(dir.path(), "c", "C").unwrap();
    }

    #[test]
    fn paths_as_crumbs() {
        let (path, first) = if cfg!(windows) {
            ("D:\\Projects\\Moonforge", "D:")
        } else {
            ("/Projects/Moonforge", "/")
        };
        let crumbs = crumbs(Path::new(path));
        let names: Vec<_> = crumbs.iter().map(|(n, _)| &n[..]).collect();
        assert_eq!(names, [first, "Projects", "Moonforge"]);
        assert_eq!(crumbs[2].1, Path::new(path));
    }
}
