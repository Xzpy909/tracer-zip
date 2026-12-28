//! What archives are called. The menu for Windows uses this file too.

use std::path::{Path, PathBuf};

/// The endings of the archives that can be opened. The longer ones come first.
const ARCHIVES: [(&str, &str); 20] = [
    (".tar.gz", "tar.gz"),
    (".tar.xz", "tar.xz"),
    (".tar.bz2", "tar.bz2"),
    (".tar.zst", "tar.zst"),
    (".tgz", "tar.gz"),
    (".txz", "tar.xz"),
    (".tbz2", "tar.bz2"),
    (".tbz", "tar.bz2"),
    (".tzst", "tar.zst"),
    (".taf", "TAF"),
    (".zip", "ZIP"),
    (".7z", "7z"),
    (".rar", "RAR"),
    (".tar", "tar"),
    (".gz", "gzip"),
    (".xz", "xz"),
    (".bz2", "bzip2"),
    (".zst", "zstd"),
    (".cbz", "ZIP"),
    (".cbr", "RAR"),
];

/// The ending of the name of an archive, and the name of the format.
fn archive_ending(name: &str) -> Option<(&'static str, &'static str)> {
    ARCHIVES.into_iter().find(|(ending, _)| {
        name.len()
            .checked_sub(ending.len())
            .and_then(|at| name.get(at..))
            .is_some_and(|e| e.eq_ignore_ascii_case(ending))
    })
}

/// The name of an archive without its ending, and the name of the format. This also knows the parts of
/// archives that are split, such as `Whiplash.7z.001`, `Whiplash.part1.rar` and `Whiplash.z01`.
fn archive_name(name: &str) -> Option<(&str, &'static str)> {
    if let Some((ending, format)) = archive_ending(name) {
        let start = &name[..name.len() - ending.len()];
        let part = start.trim_end_matches(|c: char| c.is_ascii_digit());
        let whole = part
            .len()
            .checked_sub(5)
            .filter(|_| format == "RAR" && part.len() < start.len())
            .filter(|at| {
                part.get(*at..)
                    .is_some_and(|p| p.eq_ignore_ascii_case(".part"))
            });
        return Some((whole.map_or(start, |at| &start[..at]), format));
    }
    let (start, ending) = name.rsplit_once('.')?;
    let is_number = |s: &str| s.len() >= 2 && s.bytes().all(|b| b.is_ascii_digit());
    if is_number(ending) && ending.len() >= 3 {
        let (ending, format) = archive_ending(start)?;
        return Some((&start[..start.len() - ending.len()], format));
    }
    let format = match ending.chars().next()?.to_ascii_lowercase() {
        'z' => "ZIP",
        'r' => "RAR",
        _ => return None,
    };
    is_number(&ending[1..]).then_some((start, format))
}

/// The name of the format, if this is the name of an archive.
pub fn archive_format(name: &str) -> Option<&'static str> {
    archive_name(name).map(|(_, format)| format)
}

pub fn is_archive_name(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| archive_format(&n.to_string_lossy()).is_some())
}

/// The name of an archive without its ending, for the folder that it is extracted to.
pub fn stem(name: &str) -> &str {
    let stem = match archive_name(name) {
        Some((stem, _)) => stem,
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
        for name in ["7z.001", "zip.012", "part2.rar", "PART10.RAR", "z01", "r00"] {
            let name = format!("Whiplash.{name}");
            assert_eq!(stem(&name), "Whiplash");
            assert!(is_archive_name(Path::new(&name)), "{name}");
        }
        for name in ["Whiplash.001", "Whiplash.z", "Whiplash.r1", "Whiplash.é01"] {
            assert!(!is_archive_name(Path::new(name)), "{name}");
        }
        assert_eq!(stem("Whiplash part2.rar"), "Whiplash part2");
        // The end of this is not at the start of a letter.
        assert_eq!(archive_ending("é7z"), None);
    }
}
