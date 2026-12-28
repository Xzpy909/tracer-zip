//! What the program is started for. The menu of Windows starts it with these commands.

use crate::app::{Small, To};
use crate::pack::Format;
use crate::sums::Kind;
use std::ffi::OsString;
use std::io::Read;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Shows a folder or an archive in the file manager.
    Browse(Option<PathBuf>),
    /// The installer has started the program after an update.
    AfterUpdate,
    /// Asks how to make an archive of these.
    Add(Vec<PathBuf>),
    /// Makes an archive of these without questions.
    Pack(Format, Vec<PathBuf>),
    Small(Small, Vec<PathBuf>),
    Sums(Vec<Kind>, Vec<PathBuf>),
}

impl Command {
    /// Reads the arguments, which are a command and then paths. With `--from-stdin`, the paths come
    /// from the standard input, because Windows limits the length of the arguments.
    pub fn read(arguments: impl IntoIterator<Item = OsString>, input: impl Read) -> Self {
        let mut arguments = arguments.into_iter().peekable();
        let Some(first) = arguments.next() else {
            return Command::Browse(None);
        };
        let make: fn(Vec<PathBuf>) -> Command = match first.to_str() {
            Some("--after-update") => return Command::AfterUpdate,
            Some("--add") => Command::Add,
            Some("--add-to-taf") => |p| Command::Pack(Format::Taf, p),
            Some("--add-to-zip") => |p| Command::Pack(Format::Zip, p),
            Some("--extract-here") => |p| Command::Small(Small::Extract(To::Here), p),
            Some("--extract-to-folder") => |p| Command::Small(Small::Extract(To::Folder), p),
            Some("--extract-to") => |p| Command::Small(Small::Extract(To::Chosen), p),
            Some("--test") => |p| Command::Small(Small::Test, p),
            Some("--crc32") => |p| Command::Sums(vec![Kind::Crc32], p),
            Some("--crc64") => |p| Command::Sums(vec![Kind::Crc64], p),
            Some("--sha256") => |p| Command::Sums(vec![Kind::Sha256], p),
            Some("--blake2sp") => |p| Command::Sums(vec![Kind::Blake2sp], p),
            Some("--checksums") => |p| Command::Sums(Kind::ALL.to_vec(), p),
            _ => return Command::Browse(Some(first.into())),
        };
        let paths = if arguments.next_if(|a| a == "--from-stdin").is_some() {
            paths_from(input)
        } else {
            arguments.collect()
        };
        let paths = paths.into_iter().map(PathBuf::from);
        let paths: Vec<_> = paths.filter_map(|p| std::path::absolute(p).ok()).collect();
        if paths.is_empty() {
            return Command::Browse(None);
        }
        make(paths)
    }
}

/// Reads paths in UTF-16, with a zero after each of them. This is how Windows has them.
fn paths_from(mut input: impl Read) -> Vec<OsString> {
    let mut data = Vec::new();
    if input.read_to_end(&mut data).is_err() {
        return Vec::new();
    }
    let units: Vec<_> = data
        .as_chunks()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    let paths = units.split(|u| *u == 0).filter(|p| !p.is_empty());
    paths.map(from_wide).collect()
}

#[cfg(windows)]
fn from_wide(text: &[u16]) -> OsString {
    use std::os::windows::ffi::OsStringExt;
    OsString::from_wide(text)
}

#[cfg(not(windows))]
fn from_wide(text: &[u16]) -> OsString {
    String::from_utf16_lossy(text).into()
}
