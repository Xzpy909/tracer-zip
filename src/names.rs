//! What archives are called. The menu for Windows uses this file too.

use std::path::{Path, PathBuf};

/// The endings of the archives that can be opened. The longer ones come first.
const ARCHIVES: [(&str, &str); 13] = [
    (".tar.gz", "tar.gz"),
    (".tar.xz", "tar.xz"),
    (".tgz", "tar.gz"),
    (".txz", "tar.xz"),
    (".taf", "TAF"),
    (".zip", "ZIP"),
    (".7z", "7z"),
    (".rar", "RAR"),
    (".tar", "tar"),
    (".gz", "gzip"),
    (".xz", "xz"),
    (".cbz", "ZIP"),
    (".cbr", "RAR"),
];

/// The ending of the name of an archive, and the name of the format.
pub fn archive_ending(name: &str) -> Option<(&'static str, &'static str)> {
    ARCHIVES.into_iter().find(|(ending, _)| {
        name.len()
            .checked_sub(ending.len())
            .and_then(|at| name.get(at..))
            .is_some_and(|e| e.eq_ignore_ascii_case(ending))
    })
}

pub fn is_archive_name(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| archive_ending(&n.to_string_lossy()).is_some())
}

/// The name of an archive without its ending, for the folder that it is extracted to.
pub fn stem(name: &str) -> &str {
    let stem = match archive_ending(name) {
        Some((ending, _)) => &name[..name.len() - ending.len()],
        None => name.rsplit_once('.').map_or(name, |(stem, _)| stem),
    };
    // Windows cannot have folders whose names end like this.
    let stem = stem.trim_end_matches(['.', ' ']);
    if stem.is_empty() { "archive" } else { stem }
}

/// A name for an archive with all of these.
pub fn name_for(sources: &[PathBuf]) -> String {
    let of = |path: &Path| path.file_name().map(|n| n.to_string_lossy().into_owned());
    let name = match sources {
        [one] => of(one).map(|name| {
            if one.is_dir() {
                name
            } else if is_archive_name(one) {
                stem(&name).to_owned()
            } else {
                Path::new(&name)
                    .file_stem()
                    .map_or(name.clone(), |s| s.to_string_lossy().into_owned())
            }
        }),
        _ => sources.first().and_then(|p| of(p.parent()?)),
    };
    name.unwrap_or_else(|| "Archive".into())
}

/// The names of these, as one short text.
pub fn short_list(paths: &[PathBuf]) -> String {
    let first = paths.first().and_then(|p| p.file_name());
    let first = first.unwrap_or_default().to_string_lossy();
    match paths.len() {
        0 | 1 => first.into_owned(),
        n => format!("{first} and {} more", n - 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_folders() {
        assert_eq!(stem("Whiplash.tar.xz"), "Whiplash");
        assert_eq!(stem("Calypso 1.2.7Z"), "Calypso 1.2");
        assert_eq!(stem("notes. .zip"), "notes");
        assert_eq!(stem(".zip"), "archive");
        assert_eq!(stem("Moonforge.pak"), "Moonforge");
        // The end of this is not at the start of a letter.
        assert_eq!(archive_ending("é7z"), None);
    }
}
