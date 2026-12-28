//! What the list shows, of a folder on the disk or in an archive.

use crate::archive::Archive;
use crate::format::compare;
use crate::paths::{Key, parts};
use crate::theme::Icon;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::Path;
use std::time::SystemTime;
use std::{fs, io};

#[derive(Clone, Debug)]
pub struct Row {
    pub key: Key,
    /// Folders on the disk have no size, because that would mean to look at everything in them.
    pub size: Option<u64>,
    pub packed: Option<u64>,
    pub modified: Option<SystemTime>,
    /// Where its data is in the data of the whole archive.
    pub span: (u64, u64),
}

impl Row {
    pub fn kind(&self) -> (Icon, String) {
        if self.key.is_dir {
            (Icon::Folder, "Folder".into())
        } else {
            kind_of(&self.key.name)
        }
    }

    pub fn is_archive(&self) -> bool {
        !self.key.is_dir && archive_ending(&self.key.name).is_some()
    }

    /// How much is left after packing, from 0 to 1.
    pub fn share(&self) -> Option<f64> {
        let (size, packed) = (self.size?, self.packed?);
        Some(if size == 0 {
            1.0
        } else {
            (packed as f64 / size as f64).min(1.0)
        })
    }
}

/// The columns of the list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Column {
    #[default]
    Name,
    Modified,
    Type,
    Size,
    Packed,
    Ratio,
}

/// Folders come first, whatever the order is.
pub fn compare_rows(a: &Row, b: &Row, column: Column, is_reversed: bool) -> Ordering {
    let names = compare(&a.key.name, &b.key.name);
    let order = match column {
        Column::Name => names,
        Column::Modified => a.modified.cmp(&b.modified),
        Column::Type => compare(&a.kind().1, &b.kind().1),
        Column::Size => a.size.cmp(&b.size),
        Column::Packed => a.packed.cmp(&b.packed),
        Column::Ratio => a.share().partial_cmp(&b.share()).unwrap_or(Ordering::Equal),
    };
    let order = if is_reversed { order.reverse() } else { order };
    (b.key.is_dir.cmp(&a.key.is_dir)).then(order).then(names)
}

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
fn archive_ending(name: &str) -> Option<(&'static str, &'static str)> {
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

fn kind_of(name: &str) -> (Icon, String) {
    if let Some((_, format)) = archive_ending(name) {
        return (Icon::Archive, format!("{format} archive"));
    }
    let ending = name.rsplit_once('.').map_or("", |(_, e)| e);
    let (icon, kind) = match &ending.to_ascii_lowercase()[..] {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "jxl" | "heic" | "bmp" | "tif"
        | "tiff" | "svg" | "dds" | "psd" | "ico" => (Icon::Picture, "Picture"),
        "mp3" | "flac" | "ogg" | "opus" | "wav" | "m4a" | "aac" | "wma" => (Icon::Sound, "Sound"),
        "mkv" | "mp4" | "webm" | "avi" | "mov" | "m4v" | "wmv" | "ts" => (Icon::Video, "Video"),
        "txt" | "md" | "json" | "toml" | "yaml" | "yml" | "xml" | "csv" | "log" | "ini" | "srt"
        | "ass" | "html" | "css" | "js" | "rs" | "py" | "c" | "h" | "cpp" | "wgsl" => {
            (Icon::Text, "Text")
        }
        "pdf" | "doc" | "docx" | "odt" | "xls" | "xlsx" | "ods" | "ppt" | "pptx" | "epub" => {
            (Icon::Text, "Document")
        }
        "exe" | "dll" | "msi" | "bat" | "cmd" | "ps1" | "sh" => (Icon::Program, "Program"),
        _ => (Icon::File, "File"),
    };
    (icon, kind.into())
}

/// Lists a folder on the disk.
pub fn of_folder(folder: &Path) -> io::Result<Vec<Row>> {
    let mut rows = Vec::new();
    for item in fs::read_dir(folder)? {
        // Something can disappear while this looks at it.
        let Ok(item) = item else { continue };
        let Ok(mut data) = item.metadata() else {
            continue;
        };
        if is_system(&data) {
            continue;
        }
        if data.is_symlink()
            && let Ok(target) = fs::metadata(item.path())
        {
            data = target;
        }
        rows.push(Row {
            key: Key {
                name: item.file_name().to_string_lossy().into_owned(),
                is_dir: data.is_dir(),
            },
            size: (!data.is_dir()).then_some(data.len()),
            packed: None,
            modified: data.modified().ok(),
            span: (0, 0),
        });
    }
    Ok(rows)
}

/// Whether Windows hides this even from people who want to see hidden files.
#[cfg(windows)]
fn is_system(data: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    /// FILE_ATTRIBUTE_HIDDEN and FILE_ATTRIBUTE_SYSTEM
    const BOTH: u32 = 0x2 | 0x4;
    data.file_attributes() & BOTH == BOTH
}

#[cfg(not(windows))]
fn is_system(_: &fs::Metadata) -> bool {
    false
}

/// Lists a folder in an archive. Its folders have the sizes of everything in them.
pub fn of_archive(archive: &Archive, folder: &[String]) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    // Those of folders and files, by their name.
    let mut found: [HashMap<String, usize>; 2] = Default::default();
    let has_packed = archive.format.has_packed_sizes();
    let mut start = 0;
    archive.each(|e| {
        let size = if e.is_dir { 0 } else { e.size.unwrap_or(0) };
        let at = start;
        start += size;
        let mut path = parts(e.path);
        if !folder.iter().all(|f| path.next() == Some(f)) {
            return;
        }
        let Some(name) = path.next() else { return };
        let is_dir = e.is_dir || path.next().is_some();
        let known = &mut found[is_dir as usize];
        let row = match known.get(name) {
            Some(i) => &mut rows[*i],
            None => {
                known.insert(name.to_owned(), rows.len());
                rows.push(Row {
                    key: Key {
                        name: name.to_owned(),
                        is_dir,
                    },
                    size: (is_dir || e.size.is_some()).then_some(0),
                    packed: has_packed.then_some(0),
                    modified: None,
                    span: (at, at),
                });
                rows.last_mut().expect("it was just added")
            }
        };
        row.size = row.size.map(|s| s + size);
        if !e.is_dir {
            row.packed = row.packed.map(|p| p + e.packed.unwrap_or(size));
        }
        row.modified = row.modified.max(e.modified);
        row.span.1 = start;
    });
    rows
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

    #[test]
    fn folders_come_first() {
        let row = |name: &str, is_dir, size| Row {
            key: Key {
                name: name.into(),
                is_dir,
            },
            size,
            packed: None,
            modified: None,
            span: (0, 0),
        };
        let mut rows = [
            row("a", false, Some(5)),
            row("z", true, None),
            row("b", false, Some(1)),
            row("y", true, None),
        ];
        let names = |rows: &[Row]| rows.iter().map(|r| r.key.name.clone()).collect::<String>();
        rows.sort_by(|a, b| compare_rows(a, b, Column::Size, false));
        assert_eq!(names(&rows), "yzba");
        rows.sort_by(|a, b| compare_rows(a, b, Column::Name, true));
        assert_eq!(names(&rows), "zyba");
    }
}
