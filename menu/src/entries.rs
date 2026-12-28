//! What is in the menu.

use crate::names::{is_archive_name, name_for, stem};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    /// The text, and the command for the program. Without a command, it only opens the file.
    Item(String, &'static str),
    Menu(&'static str, Vec<Entry>),
    Line,
}

/// How many letters of a name are shown.
const LONGEST: usize = 28;

pub fn entries(paths: &[PathBuf]) -> Vec<Entry> {
    let item = |text: &str, command| Entry::Item(text.into(), command);
    // Windows shows what comes after a tab in a column of its own.
    let named =
        |text: &str, name: &str, command| Entry::Item(format!("{text}\t{}", shown(name)), command);
    let checksums = Entry::Menu(
        "Checksums",
        vec![
            item("CRC-32", "--crc32"),
            item("CRC-64", "--crc64"),
            item("SHA-256", "--sha256"),
            item("BLAKE2sp", "--blake2sp"),
            Entry::Line,
            item("All", "--checksums"),
        ],
    );
    let are_archives = paths.iter().all(|p| is_archive_name(p) && !p.is_dir());
    if !are_archives {
        let name = name_for(paths);
        return vec![
            item("Add to archive…", "--add"),
            Entry::Line,
            named("Add to TAF", &format!("{name}.taf"), "--add-to-taf"),
            named("Add to ZIP", &format!("{name}.zip"), "--add-to-zip"),
            Entry::Line,
            checksums,
        ];
    }
    let mut entries = Vec::new();
    let folder = "--extract-to-folder";
    let folder = if let [path] = paths {
        entries.extend([item("Open archive", ""), Entry::Line]);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        named("Extract to folder", stem(&name), folder)
    } else {
        item("Extract each to its own folder", folder)
    };
    entries.extend([
        item("Extract here", "--extract-here"),
        folder,
        item("Extract to…", "--extract-to"),
        Entry::Line,
        item("Test", "--test"),
        checksums,
        Entry::Line,
        item("Add to archive…", "--add"),
    ]);
    entries
}

/// A name as it can be in a menu. The middle of long names is left out.
fn shown(name: &str) -> String {
    let letters: Vec<_> = name.chars().collect();
    let short: String = if letters.len() > LONGEST {
        let end = (LONGEST - 1) / 2;
        let start = letters[..LONGEST - 1 - end].iter();
        let end = letters[letters.len() - end..].iter();
        start.chain(&['…']).chain(end).collect()
    } else {
        name.into()
    };
    // Windows underlines the letter after a single one.
    short.replace('&', "&&").replace('\t', " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(paths: &[&str]) -> Vec<String> {
        let paths: Vec<_> = paths.iter().map(PathBuf::from).collect();
        let entries = entries(&paths).into_iter();
        let texts = entries.filter_map(|e| match e {
            Entry::Item(text, _) => Some(text),
            Entry::Menu(text, _) => Some(text.into()),
            Entry::Line => None,
        });
        texts.collect()
    }

    #[test]
    fn files_can_be_added() {
        assert_eq!(
            texts(&["/Trailers/Moonforge & more.mkv"]),
            [
                "Add to archive…",
                "Add to TAF\tMoonforge && more.taf",
                "Add to ZIP\tMoonforge && more.zip",
                "Checksums"
            ]
        );
        // Several files get the name of their folder.
        let several = texts(&["/Trailers/Moonforge.mkv", "/Trailers/Backup.zip"]);
        assert_eq!(several[2], "Add to ZIP\tTrailers.zip");
    }

    #[test]
    fn archives_can_be_extracted() {
        let one = texts(&["/Backup.tar.gz"]);
        assert_eq!(one[0], "Open archive");
        assert_eq!(one[2], "Extract to folder\tBackup");
        let two = texts(&["/Backup.taf", "/Calypso.7z"]);
        assert_eq!(two[..2], ["Extract here", "Extract each to its own folder"]);
    }

    #[test]
    fn long_names_are_cut() {
        let name = shown("Moonforge - gameplay trailer, the harbor at night.taf");
        assert_eq!(name, "Moonforge - ga… at night.taf");
        assert_eq!(name.chars().count(), LONGEST);
    }
}
