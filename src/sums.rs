//! Checksums of files, and the window that shows them.

use crate::app;
use crate::archive::{Error, Progress, Result};
use crate::jobs::in_background;
use crate::names::short_list;
use extract_tracer::Stop;
use iced::keyboard::{self, key::Named};
use iced::{Size, Task, clipboard, window};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

pub const SIZE: Size = Size::new(620.0, 340.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Crc32,
    /// The one of the xz format.
    Crc64,
    Sha256,
    Blake2sp,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Crc32, Kind::Crc64, Kind::Sha256, Kind::Blake2sp];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Crc32 => "CRC-32",
            Kind::Crc64 => "CRC-64",
            Kind::Sha256 => "SHA-256",
            Kind::Blake2sp => "BLAKE2sp",
        }
    }
}

/// A checksum that is not finished.
enum Sum {
    Crc32(crc32fast::Hasher),
    Crc64(crc64fast::Digest),
    Sha256(aws_lc_rs::digest::Context),
    Blake2sp(Box<blake2s_simd::blake2sp::State>),
}

impl Sum {
    fn new(kind: Kind) -> Self {
        match kind {
            Kind::Crc32 => Sum::Crc32(crc32fast::Hasher::new()),
            Kind::Crc64 => Sum::Crc64(crc64fast::Digest::new()),
            Kind::Sha256 => {
                let sha256 = &aws_lc_rs::digest::SHA256;
                Sum::Sha256(aws_lc_rs::digest::Context::new(sha256))
            }
            Kind::Blake2sp => Sum::Blake2sp(Box::new(blake2s_simd::blake2sp::State::new())),
        }
    }

    fn add(&mut self, data: &[u8]) {
        match self {
            Sum::Crc32(sum) => sum.update(data),
            Sum::Crc64(sum) => sum.write(data),
            Sum::Sha256(sum) => sum.update(data),
            Sum::Blake2sp(sum) => {
                sum.update(data);
            }
        }
    }

    fn finish(self) -> String {
        match self {
            Sum::Crc32(sum) => format!("{:08X}", sum.finalize()),
            Sum::Crc64(sum) => format!("{:016X}", sum.sum64()),
            Sum::Sha256(sum) => {
                let mut text = String::new();
                for byte in sum.finish().as_ref() {
                    let _ = write!(text, "{byte:02x}");
                }
                text
            }
            Sum::Blake2sp(sum) => sum.finalize().to_hex().to_string(),
        }
    }
}

/// The checksums of a file, in the order of the kinds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summed {
    /// The name of the file, with the folders that were not selected themselves left out.
    pub name: String,
    pub sums: std::result::Result<Vec<String>, String>,
}

/// Finds all files in these. Links in folders are left out.
fn find(path: &Path, name: String, files: &mut Vec<(PathBuf, String)>, failed: &mut Vec<Summed>) {
    if !path.is_dir() {
        files.push((path.to_owned(), name));
        return;
    }
    let mut entries: Vec<_> = match fs::read_dir(path) {
        Ok(entries) => entries.flatten().collect(),
        Err(e) => {
            let sums = Err(e.to_string());
            failed.push(Summed { name, sums });
            return;
        }
    };
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        if entry.file_type().is_ok_and(|t| !t.is_symlink()) {
            let name = format!("{name}/{}", entry.file_name().to_string_lossy());
            find(&entry.path(), name, files, failed);
        }
    }
}

fn sum(path: &Path, kinds: &[Kind], stop: &Stop, progress: &Progress) -> Result<Vec<String>> {
    let mut file = File::open(path)?;
    let mut sums: Vec<_> = kinds.iter().map(|k| Sum::new(*k)).collect();
    let mut buffer = vec![0; 1 << 18];
    loop {
        if stop.is_stopped() {
            return Err(Error::other("stopped"));
        }
        let n = match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        };
        for sum in &mut sums {
            sum.add(&buffer[..n]);
        }
        progress.done.fetch_add(n as u64, Ordering::Relaxed);
    }
    Ok(sums.into_iter().map(Sum::finish).collect())
}

pub fn sum_all(
    paths: &[PathBuf],
    kinds: &[Kind],
    stop: &Stop,
    progress: &Progress,
) -> Result<Vec<Summed>> {
    let (mut files, mut all) = (Vec::new(), Vec::new());
    for path in paths {
        let name = path.file_name().unwrap_or(path.as_os_str());
        find(
            path,
            name.to_string_lossy().into_owned(),
            &mut files,
            &mut all,
        );
    }
    let sizes = files
        .iter()
        .map(|(p, _)| p.metadata().map_or(0, |m| m.len()));
    progress.total.store(sizes.sum(), Ordering::Relaxed);
    for (path, name) in files {
        let sums = sum(&path, kinds, stop, progress).map_err(|e| e.to_string());
        if stop.is_stopped() {
            break;
        }
        all.push(Summed { name, sums });
    }
    Ok(all)
}

#[derive(Clone, Debug)]
pub enum Message {
    Done(Result<Vec<Summed>>),
    Copy(String),
    CopyAll,
    Drag,
    Close,
}

pub struct Sums {
    pub id: window::Id,
    pub kinds: Vec<Kind>,
    paths: Vec<PathBuf>,
    stop: Stop,
    pub progress: Arc<Progress>,
    pub result: Option<Result<Vec<Summed>>>,
    /// What was copied last.
    pub copied: Option<String>,
}

impl Sums {
    pub fn new(id: window::Id, kinds: Vec<Kind>, paths: Vec<PathBuf>) -> (Self, Task<Message>) {
        let (stop, progress) = (Stop::default(), Arc::<Progress>::default());
        let sums = Sums {
            id,
            kinds: kinds.clone(),
            paths: paths.clone(),
            stop: stop.clone(),
            progress: progress.clone(),
            result: None,
            copied: None,
        };
        let work = move || sum_all(&paths, &kinds, &stop, &progress);
        (sums, in_background(work, Message::Done))
    }

    pub fn title(&self) -> String {
        format!("Checksums {}", self.about())
    }

    pub fn about(&self) -> String {
        short_list(&self.paths)
    }

    pub fn is_busy(&self) -> bool {
        self.result.is_none()
    }

    pub fn event(&mut self, message: app::Message) -> Task<Message> {
        match message {
            app::Message::Close => self.update(Message::Close),
            app::Message::Key(keyboard::Key::Named(Named::Escape), ..) => {
                self.update(Message::Close)
            }
            _ => Task::none(),
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Done(result) => self.result = Some(result),
            Message::Copy(text) => {
                self.copied = Some(text.clone());
                return clipboard::write(text);
            }
            Message::CopyAll => {
                let text = self.text();
                return self.update(Message::Copy(text));
            }
            Message::Drag => return window::drag(self.id),
            Message::Close => {
                self.stop.stop();
                return window::close(self.id);
            }
        }
        Task::none()
    }

    /// All checksums. The lines are those of tools such as sha256sum.
    pub fn text(&self) -> String {
        let mut text = String::new();
        let Some(Ok(files)) = &self.result else {
            return text;
        };
        for (i, kind) in self.kinds.iter().enumerate() {
            if self.kinds.len() > 1 {
                let _ = writeln!(text, "{}", kind.name());
            }
            for file in files {
                if let Ok(sums) = &file.sums {
                    let _ = writeln!(text, "{}  {}", sums[i], file.name);
                }
            }
        }
        text
    }
}
