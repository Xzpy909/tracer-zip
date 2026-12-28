//! Drives, places and changes on the disk.

use crate::theme::Icon;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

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

/// How much space there is where this folder is or will be.
pub fn space_for(folder: &Path) -> Option<u64> {
    folder.ancestors().find(|p| p.is_dir()).and_then(free_space)
}

/// The mark that Windows gives to downloads, if this is one.
pub fn download_mark(path: &Path) -> Option<Vec<u8>> {
    if !cfg!(windows) {
        return None;
    }
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    let mut mark = Vec::new();
    // Real ones are far shorter.
    let file = File::open(stream).ok()?;
    file.take(1 << 16).read_to_end(&mut mark).ok()?;
    Some(mark)
}

/// A text as older programs on this computer would store it, as far as they could.
#[cfg(windows)]
pub fn old_encodings(text: &str) -> Vec<Vec<u8>> {
    use std::ptr::null;
    use windows_sys::Win32::Globalization::{
        CP_ACP, CP_OEMCP, WC_NO_BEST_FIT_CHARS, WideCharToMultiByte,
    };
    let wide: Vec<u16> = text.encode_utf16().collect();
    let mut found = Vec::new();
    for page in [CP_OEMCP, CP_ACP] {
        // No encoding of Windows has more than four bytes for one of these.
        let mut bytes = vec![0; wide.len() * 4];
        let mut is_lossy = 0;
        #[allow(unsafe_code)]
        // SAFETY: both lengths are those of the buffers, and `is_lossy` outlives the call.
        let len = unsafe {
            WideCharToMultiByte(
                page,
                WC_NO_BEST_FIT_CHARS,
                wide.as_ptr(),
                wide.len() as i32,
                bytes.as_mut_ptr(),
                bytes.len() as i32,
                null(),
                &mut is_lossy,
            )
        };
        bytes.truncate(len.max(0) as usize);
        if is_lossy == 0 && !bytes.is_empty() && !found.contains(&bytes) {
            found.push(bytes);
        }
    }
    found
}

#[cfg(not(windows))]
pub fn old_encodings(_: &str) -> Vec<Vec<u8>> {
    Vec::new()
}

/// Copies a file into a folder, without replacing anything there. Returns where the copy is.
pub fn save_copy(file: &Path, folder: &Path) -> io::Result<PathBuf> {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let (stem, ending) = match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (&name[..], ""),
    };
    let mut from = File::open(file)?;
    let mut number = 1;
    loop {
        let note = match number {
            1 => "edited".into(),
            n => format!("edited {n}"),
        };
        let path = folder.join(format!("{stem} ({note}){ending}"));
        let mut to = match File::create_new(&path) {
            Ok(to) => to,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && number < 1000 => {
                number += 1;
                continue;
            }
            Err(e) => return Err(e),
        };
        let copied = io::copy(&mut from, &mut to).and_then(|_| to.sync_all());
        if let Err(e) = copied {
            drop(to);
            let _ = fs::remove_file(&path);
            return Err(e);
        }
        return Ok(path);
    }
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
