//! One interface for the archives of both libraries.

use crate::disk;
use crate::paths::{Part, parts};
use archive_tracer as common;
use chrono::{DateTime, Local, TimeZone, Utc};
use extract_tracer::{
    Details, Existing, ExtractHandler, ExtractOptions, Extractor, Item, Kind, Stop,
};
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

pub type Result<T> = std::result::Result<T, Error>;

/// The longest target of a link that is read from the data of an entry.
const MAX_TARGET: u64 = 1 << 16;

/// How many times smaller than its files an archive may be. LZMA can reach about 7000.
const MAX_RATIO: u64 = 10_000;

/// A password as someone typed it, for all formats.
#[derive(Clone, Debug)]
pub struct Password {
    pub taf: taf_tracer::Password,
    common: common::Password,
}

impl From<&str> for Password {
    fn from(text: &str) -> Self {
        let mut common = common::Password::new(text);
        if !text.is_ascii() {
            for bytes in disk::old_encodings(text) {
                common = common.or_zip_bytes(bytes);
            }
        }
        Password {
            taf: text.into(),
            common,
        }
    }
}

/// What can go wrong with an archive or a folder. It can be cloned, so that it fits in a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The file is not an archive.
    NotAnArchive,
    PasswordNeeded,
    WrongPassword,
    /// Not every format says whether a password is right.
    WrongPasswordOrDamaged {
        /// Whether only the files are affected, and not the list of them.
        is_listed: bool,
    },
    /// The archive is damaged. The text says how.
    Damaged(String),
    /// Only a newer version of Tracer Zip can open the archive.
    TooNew,
    Other(String),
}

impl Error {
    pub fn other(what: impl fmt::Display) -> Self {
        Error::Other(what.to_string())
    }

    /// Whether another password could help.
    pub fn is_about_password(&self) -> bool {
        matches!(
            self,
            Error::PasswordNeeded | Error::WrongPassword | Error::WrongPasswordOrDamaged { .. }
        )
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Error::NotAnArchive => "This is not an archive that Tracer Zip knows.",
            Error::PasswordNeeded => "This archive has a password.",
            Error::WrongPassword => "This is not the password of the archive.",
            Error::WrongPasswordOrDamaged { .. } => {
                "The password is wrong, or the archive is damaged."
            }
            Error::TooNew => "It was made with a newer version of Tracer Zip.",
            Error::Damaged(what) | Error::Other(what) => what,
        })
    }
}

impl From<taf_tracer::Error> for Error {
    fn from(e: taf_tracer::Error) -> Self {
        use taf_tracer::Error as E;
        match e {
            E::NotAnArchive => Error::NotAnArchive,
            E::PasswordNeeded => Error::PasswordNeeded,
            E::WrongPassword => Error::WrongPassword,
            E::Corrupt(_) | E::Checksum => Error::Damaged(e.to_string()),
            e if e.is_too_new() => Error::TooNew,
            e => Error::other(e),
        }
    }
}

impl From<common::Error> for Error {
    fn from(e: common::Error) -> Self {
        use common::Error as E;
        match e {
            E::UnknownFormat => Error::NotAnArchive,
            E::Encrypted => Error::PasswordNeeded,
            E::WrongPassword => Error::WrongPassword,
            E::WrongPasswordOrDamaged => Error::WrongPasswordOrDamaged { is_listed: false },
            E::Corrupt(_) | E::Checksum => Error::Damaged(e.to_string()),
            // The archive may be fine, so this is not called damage.
            E::MissingVolume(Some(name)) => Error::Other(format!("{name} is missing.")),
            e => Error::other(e),
        }
    }
}

/// Errors of the libraries go through [`Read`] as errors of this kind.
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        let e = match e.downcast::<taf_tracer::Error>() {
            Ok(e) => return e.into(),
            Err(e) => e,
        };
        common::Error::from(e).into()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Taf,
    Zip,
    SevenZ,
    Tar,
    TarGz,
    TarXz,
    TarBz2,
    TarZst,
    Gzip,
    Xz,
    Bzip2,
    Zstd,
    Rar,
    /// One that archive-tracer has learned since this was written.
    Unknown,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Format::Taf => "TAF",
            Format::Zip => "ZIP",
            Format::SevenZ => "7z",
            Format::Tar => "tar",
            Format::TarGz => "tar.gz",
            Format::TarXz => "tar.xz",
            Format::TarBz2 => "tar.bz2",
            Format::TarZst => "tar.zst",
            Format::Bzip2 => "bzip2",
            Format::Zstd => "zstd",
            Format::Gzip => "gzip",
            Format::Xz => "xz",
            Format::Rar => "RAR",
            Format::Unknown => "Archive",
        }
    }

    /// Whether everything before a file has to be unpacked to get to it.
    pub fn is_solid(self) -> bool {
        matches!(
            self,
            Format::SevenZ | Format::TarGz | Format::TarXz | Format::TarBz2 | Format::TarZst
        )
    }

    /// Whether the archive says how large each file is in it.
    pub fn has_packed_sizes(self) -> bool {
        matches!(self, Format::Zip | Format::Rar)
    }
}

impl From<common::Format> for Format {
    fn from(f: common::Format) -> Self {
        use common::Format as F;
        match f {
            F::Zip => Format::Zip,
            F::Gzip => Format::Gzip,
            F::Xz => Format::Xz,
            F::Tar => Format::Tar,
            F::TarGz => Format::TarGz,
            F::TarXz => Format::TarXz,
            F::TarBz2 => Format::TarBz2,
            F::TarZst => Format::TarZst,
            F::Bzip2 => Format::Bzip2,
            F::Zstd => Format::Zstd,
            F::SevenZ => Format::SevenZ,
            F::Rar => Format::Rar,
            _ => Format::Unknown,
        }
    }
}

/// Tells whether a file is still the same one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
}

impl Stamp {
    pub fn len(self) -> u64 {
        self.len
    }

    pub fn of(path: &Path) -> io::Result<Self> {
        let data = fs::metadata(path)?;
        Ok(Stamp {
            len: data.len(),
            modified: data.modified().ok(),
        })
    }
}

/// An entry of an archive, as far as the list shows it.
pub struct Entry<'a> {
    pub path: &'a str,
    pub is_dir: bool,
    pub size: Option<u64>,
    pub packed: Option<u64>,
    pub modified: Option<SystemTime>,
    /// Whether it needs a password that the archive can be opened without.
    pub is_encrypted: bool,
}

enum Reader {
    Taf(taf_tracer::Archive),
    /// It is only locked for short moments, as it gives out its entries only to its owner.
    Common(Box<Mutex<common::Archive>>),
}

/// An open archive. Only its list of files is in memory.
pub struct Archive {
    pub path: PathBuf,
    pub stamp: Stamp,
    pub format: Format,
    /// How many files there are, how large they are together, and how much is left of them.
    pub files: u64,
    pub size: u64,
    pub packed: u64,
    pub has_password: bool,
    /// Why the files with a password cannot be read, if they cannot.
    refusal: Mutex<Option<Error>>,
    /// The files of an archive that is split. Otherwise there is only one.
    pub volumes: Vec<PathBuf>,
    /// Why the list of files is not complete, if it is not.
    pub cut: Option<Error>,
    pub has_recovery: bool,
    /// The folder that everything is in, if there is one.
    pub top: Option<String>,
    reader: Reader,
    /// How well each part of it is packed, for the last number of parts that was asked for.
    shares: Mutex<Vec<f32>>,
}

impl fmt::Debug for Archive {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Archive").field("path", &self.path).finish()
    }
}

/// How far something is, in bytes. `total` is 0 as long as nobody knows.
#[derive(Debug, Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
}

impl Progress {
    fn add(&self, bytes: u64) {
        self.done.fetch_add(bytes, Ordering::Relaxed);
    }
}

/// Something that was left out, or is not as it should be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The path in the archive. It is empty if this is about the archive itself.
    pub path: String,
    pub what: String,
    pub is_damage: bool,
    /// Another password could help.
    pub is_locked: bool,
}

impl Problem {
    /// Something about the archive itself, as a whole sentence.
    pub fn whole(what: impl Into<String>) -> Self {
        Problem {
            path: String::new(),
            what: what.into(),
            is_damage: true,
            is_locked: false,
        }
    }

    /// Why nothing more could be read.
    fn rest(error: &Error) -> Self {
        Problem {
            is_damage: matches!(error, Error::Damaged(_)),
            is_locked: error.is_about_password(),
            ..Problem::whole(format!("The rest of the archive: {error}"))
        }
    }

    fn new(path: impl Into<String>, error: &Error) -> Self {
        Problem {
            path: path.into(),
            what: error.to_string(),
            is_damage: matches!(error, Error::Damaged(_)),
            is_locked: error.is_about_password(),
        }
    }
}

/// ZIP archives often have the local time, and not the time zone. Most of them were made in the same
/// one. A library gives such a time as if it was in UTC.
fn from_local(time: SystemTime) -> SystemTime {
    let time = DateTime::<Utc>::from(time);
    let local = Local.from_local_datetime(&time.naive_utc());
    // In spring, there is an hour that does not exist.
    local.earliest().map_or(time.into(), Into::into)
}

impl Archive {
    /// Opens an archive to look at it. That can work without the password for its files, and then
    /// [`refusal`](Self::refusal) says so.
    pub fn open(path: &Path, password: Option<&Password>) -> Result<Self> {
        let stamp = Stamp::of(path)?;
        let file = File::open(path)?;
        let limits = taf_tracer::Limits::default();
        let taf = match password {
            Some(p) => taf_tracer::Archive::from_reader_with_password(file, &p.taf, limits),
            None => taf_tracer::Archive::from_reader(file, limits),
        };
        let has_password;
        let mut refusal = None;
        let mut cut = None;
        let mut volumes = Vec::new();
        let (format, reader) = match taf {
            Ok(a) => {
                has_password = a.is_encrypted();
                (Format::Taf, Reader::Taf(a))
            }
            Err(taf_tracer::Error::NotAnArchive) => {
                let mut limits = common::Limits::default();
                // 7z packs empty disk images to less than a thousandth. Those that say how large
                // they are, are compared with the free space before they are unpacked.
                limits.max_ratio = Some(MAX_RATIO);
                let mut options = common::OpenOptions::default().limits(limits);
                options.password = password.map(|p| p.common.clone());
                let mut a = common::Archive::open_with(path, options)?;
                volumes = a.volumes().to_vec();
                a.set_local_time(from_local)?;
                // For tar archives, this is where they are read.
                has_password = a.known_entries()?.iter().any(|e| e.encrypted);
                cut = a.entries().err().map(Error::from);
                if has_password {
                    refusal = match a.check_password() {
                        Ok(()) => None,
                        Err(common::Error::Io(e)) => return Err(e.into()),
                        Err(common::Error::WrongPasswordOrDamaged) => {
                            Some(Error::WrongPasswordOrDamaged { is_listed: true })
                        }
                        Err(e) => Some(e.into()),
                    };
                }
                (a.format().into(), Reader::Common(Box::new(Mutex::new(a))))
            }
            Err(e) => return Err(e.into()),
        };
        let mut archive = Archive {
            path: path.to_owned(),
            stamp,
            format,
            files: 0,
            size: 0,
            packed: if volumes.len() > 1 {
                let sizes = volumes.iter().filter_map(|v| Stamp::of(v).ok());
                sizes.map(Stamp::len).sum()
            } else {
                stamp.len
            },
            has_password,
            refusal: Mutex::new(refusal),
            volumes,
            cut,
            has_recovery: matches!(&reader, Reader::Taf(a) if a.has_recovery()),
            top: None,
            reader,
            shares: Mutex::new(Vec::new()),
        };
        let (mut files, mut size) = (0, 0u64);
        let mut top: Option<Option<String>> = None;
        archive.each(|e| {
            if !e.is_dir {
                files += 1;
                size = size.saturating_add(e.size.unwrap_or(0));
            }
            let mut path = parts(e.path);
            let Some(first) = path.next() else { return };
            let is_in_folder = (e.is_dir || path.next().is_some()) && first != "..";
            match &top {
                None => top = Some(is_in_folder.then(|| first.to_owned())),
                Some(Some(t)) if !is_in_folder || t != first => top = Some(None),
                _ => {}
            }
        });
        (archive.files, archive.size, archive.top) = (files, size, top.flatten());
        Ok(archive)
    }

    /// Opens an archive to use the files of a part of it, or takes one that is open. Without the
    /// right password for them, this is an error, unless someone `insists` on it.
    pub fn open_for(
        path: &Path,
        known: Option<Arc<Archive>>,
        password: Option<&Password>,
        part: impl Fn(&Archive) -> Part,
        insists: bool,
    ) -> Result<Arc<Archive>> {
        let known = known.filter(|a| {
            a.is_current(path) && (password.is_none() || a.refusal(&part(a)).is_none())
        });
        let archive = match known {
            Some(a) => a,
            None => Arc::new(Archive::open(path, password)?),
        };
        match archive.refusal(&part(&archive)) {
            Some(e) if !(insists && password.is_some()) => Err(e),
            Some(_) => {
                *lock(&archive.refusal) = None;
                Ok(archive)
            }
            None => Ok(archive),
        }
    }

    /// Why this part cannot be read, if it needs another password.
    pub fn refusal(&self, part: &Part) -> Option<Error> {
        let refusal = lock(&self.refusal).clone()?;
        let mut is_needed = false;
        self.each(|e| {
            is_needed |= e.is_encrypted && part.relative(e.path, e.is_dir).is_some();
        });
        is_needed.then_some(refusal)
    }

    /// Asks for a password again the next time, because this one was wrong after all.
    pub fn refuse(&self) {
        *lock(&self.refusal) = Some(Error::PasswordNeeded);
    }

    pub fn is_current(&self, path: &Path) -> bool {
        self.path == path && Stamp::of(path).is_ok_and(|s| s == self.stamp)
    }

    /// Calls `f` for all entries, in the order that they have in the archive.
    pub fn each(&self, mut f: impl FnMut(Entry)) {
        match &self.reader {
            Reader::Taf(a) => {
                for e in a.entries() {
                    f(Entry {
                        path: &e.path,
                        is_dir: e.is_dir(),
                        size: Some(e.size),
                        packed: None,
                        modified: e.modified,
                        is_encrypted: false,
                    });
                }
            }
            Reader::Common(a) => {
                // They were read when this was opened, so there is no error any more.
                for e in lock(a).known_entries().unwrap_or_default() {
                    f(Entry {
                        path: &e.path,
                        is_dir: e.is_dir(),
                        size: e.size,
                        packed: e.packed_size,
                        modified: e.modified,
                        is_encrypted: e.encrypted,
                    });
                }
            }
        }
    }

    fn walk(&self) -> Result<Walk> {
        Ok(match &self.reader {
            Reader::Taf(a) => Walk::Taf(a.walk()),
            Reader::Common(a) => Walk::Common(lock(a).walk()?),
        })
    }

    /// Cuts the data of all files into `count` equal parts, and says how much is left of each,
    /// from 0 to 1.
    pub fn shares(&self, count: usize) -> Vec<f32> {
        let mut shares = lock(&self.shares);
        if shares.len() == count {
            return shares.clone();
        }
        if self.size == 0 || !self.format.has_packed_sizes() {
            let all = (self.packed as f64 / self.size.max(1) as f64).min(1.0);
            *shares = vec![all as f32; count];
            return shares.clone();
        }
        let step = self.size as f64 / count as f64;
        let mut sums = vec![0.0; count];
        let mut start = 0.0;
        self.each(|e| {
            let size = e.size.unwrap_or(0) as f64;
            if e.is_dir || size == 0.0 {
                return;
            }
            let share = e.packed.map_or(1.0, |p| (p as f64 / size).min(1.0));
            let end = start + size;
            for (i, sum) in sums.iter_mut().enumerate().skip((start / step) as usize) {
                let i = i as f64;
                if i * step >= end {
                    break;
                }
                *sum += (end.min((i + 1.0) * step) - start.max(i * step)) / step * share;
            }
            start = end;
        });
        *shares = sums.into_iter().map(|s| s as f32).collect();
        shares.clone()
    }

    /// What of this part of the archive is in the folder already.
    pub fn count_existing(&self, folder: &Path, part: &Part) -> u64 {
        let mut count = 0;
        if folder.is_dir() {
            self.each(|e| {
                if !e.is_dir
                    && let Some(path) = part.relative(e.path, false)
                    && !parts(&path).any(|p| p == "..")
                    && folder.join(path).symlink_metadata().is_ok()
                {
                    count += 1;
                }
            });
        }
        count
    }

    /// How large the files of this part are, as far as the archive says it.
    pub fn size_of(&self, part: &Part) -> u64 {
        let mut size = 0u64;
        self.each(|e| {
            if !e.is_dir && part.relative(e.path, false).is_some() {
                size = size.saturating_add(e.size.unwrap_or(0));
            }
        });
        size
    }

    /// Unpacks a part of the archive. The paths of the files start in the folder of that part.
    pub fn extract(
        &self,
        folder: &Path,
        part: &Part,
        existing: Existing,
        stop: &Stop,
        progress: &Progress,
    ) -> Result<Vec<Problem>> {
        let is_solid = self.format.is_solid();
        // How many entries have to be looked at, and how much of their data is unpacked.
        let (mut count, mut last, mut before, mut total) = (0, 0, 0, 0);
        self.each(|e| {
            count += 1;
            let is_wanted = part.relative(e.path, e.is_dir).is_some();
            if is_wanted || is_solid {
                before += e.size.unwrap_or(0);
            }
            if is_wanted {
                (last, total) = (count, before);
            }
        });
        progress.total.store(total, Ordering::Relaxed);

        let options = ExtractOptions::default()
            .existing(existing)
            .keep_going(true)
            .mark(disk::download_mark(&self.path).map(Into::into))
            .stop(stop.clone());
        let mut handler = Handler(progress);
        let mut x = Extractor::<Found, Error>::new(folder, &options)?;
        let mut run = || -> Result<()> {
            let mut walk = self.walk()?;
            let mut done = 0;
            for _ in 0..last {
                if x.is_stopped() {
                    break;
                }
                let Some(mut found) = walk.next()? else {
                    // The list has more than this, so something would be missing.
                    return Err(Error::Damaged("Some files are missing.".into()));
                };
                let size = found.size;
                if let Some(path) = part.relative(&found.path, found.kind == Kind::Directory) {
                    found.path = path;
                    if matches!(found.kind, Kind::HardLink | Kind::Copy)
                        && let Some(target) = &mut found.target
                        && let Some(inner) = part.inside(target)
                    {
                        *target = inner;
                    }
                    if found.kind == Kind::Symlink && found.target.is_none() {
                        // The target is the data.
                        let mut target = Vec::new();
                        if let Err(e) = (&mut walk).take(MAX_TARGET).read_to_end(&mut target) {
                            x.fail(&found, e.into())?;
                            continue;
                        }
                        found.target = Some(String::from_utf8_lossy(&target).into_owned());
                    }
                    x.entry(&found, &mut walk, &mut handler)?;
                } else if is_solid {
                    // It has to be unpacked in any case. Doing it here shows how far it is, and
                    // can be stopped. If it is damaged, that matters only for what comes later.
                    let _ = drain(&mut walk, stop, progress);
                } else {
                    continue;
                }
                done += size;
                progress.done.store(done, Ordering::Relaxed);
            }
            Ok(())
        };
        let result = run();
        let report = x.finish(result, &mut handler)?;
        let skipped = report.skipped.into_iter().map(|(path, reason)| Problem {
            path,
            what: reason.to_string(),
            is_damage: false,
            is_locked: false,
        });
        // What the user chose to skip is not a problem.
        let mut problems: Vec<_> = skipped
            .filter(|p| p.what != extract_tracer::SkipReason::Exists.to_string())
            .collect();
        problems.extend(report.failed.iter().map(|(p, e)| Problem::new(p, e)));
        problems.extend(report.ended_early.iter().map(Problem::rest));
        if report.ended_early.is_none() && !report.stopped && !part.is_picked() {
            problems.extend(self.cut.iter().map(Problem::rest));
        }
        Ok(problems)
    }

    /// Unpacks everything without writing it, and returns what is wrong. `later` is how much there
    /// is to do afterwards, for the progress.
    pub fn test(&self, stop: &Stop, progress: &Progress, later: u64) -> Result<Vec<Problem>> {
        progress.done.store(0, Ordering::Relaxed);
        progress.total.store(self.size + later, Ordering::Relaxed);
        let mut problems = Vec::new();
        let mut walk = self.walk()?;
        let mut done = 0;
        while !stop.is_stopped() {
            let found = match walk.next() {
                Ok(Some(f)) => f,
                Ok(None) => break,
                Err(e) => {
                    problems.push(Problem::rest(&e));
                    break;
                }
            };
            if found.kind != Kind::File {
                continue;
            }
            if let Err(e) = drain(&mut walk, stop, progress) {
                problems.push(Problem::new(found.path, &e.into()));
            }
            done += found.size;
            progress.done.store(done, Ordering::Relaxed);
        }
        Ok(problems)
    }

    /// Unpacks a single file to a folder of its own, and returns where it is.
    pub fn extract_one(
        &self,
        folder: &Path,
        inner: &[String],
        name: &str,
        stop: &Stop,
        progress: &Progress,
    ) -> Result<PathBuf> {
        let part = Part::file(inner.to_vec(), name);
        let problems = self.extract(folder, &part, Existing::Replace, stop, progress)?;
        if let Some(p) = problems.into_iter().next() {
            return Err(if p.is_locked {
                Error::WrongPasswordOrDamaged { is_listed: true }
            } else {
                Error::Other(p.what)
            });
        }
        // It has another name if the system does not allow this one, but it is the only one here.
        let mut files = fs::read_dir(folder)?.flatten().map(|f| f.path());
        files
            .find(|f| f.is_file())
            .ok_or_else(|| Error::other("The file could not be unpacked."))
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads the data of the current entry to its end, which also checks it.
fn drain(walk: &mut Walk, stop: &Stop, progress: &Progress) -> io::Result<()> {
    let mut piece = vec![0; 1 << 17];
    while !stop.is_stopped() {
        let n = walk.read(&mut piece)?;
        if n == 0 {
            break;
        }
        progress.add(n as u64);
    }
    Ok(())
}

struct Handler<'a>(&'a Progress);

impl ExtractHandler<Found> for Handler<'_> {
    fn progress(&mut self, _: &Found, bytes: u64) {
        self.0.add(bytes);
    }
}

/// An entry on its way to the disk.
#[derive(Clone)]
struct Found {
    path: String,
    kind: Kind,
    target: Option<String>,
    details: Details,
    size: u64,
}

impl Item for Found {
    fn path(&self) -> &str {
        &self.path
    }

    fn kind(&self) -> Kind {
        self.kind
    }

    fn link_target(&self) -> Option<&str> {
        self.target.as_deref()
    }

    fn details(&self) -> Details {
        self.details
    }
}

impl Found {
    fn new(item: &impl Item, size: Option<u64>) -> Self {
        Found {
            path: item.path().to_owned(),
            kind: item.kind(),
            target: item.link_target().map(str::to_owned),
            details: item.details(),
            size: size.unwrap_or(0),
        }
    }
}

enum Walk {
    Taf(taf_tracer::Walk),
    Common(common::Walk),
}

impl Walk {
    fn next(&mut self) -> Result<Option<Found>> {
        Ok(match self {
            Walk::Taf(w) => w.next_entry().map(|e| Found::new(e, Some(e.size))),
            Walk::Common(w) => w.next_entry()?.map(|e| Found::new(e, e.size)),
        })
    }
}

impl Read for Walk {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        match self {
            Walk::Taf(w) => w.read(out),
            Walk::Common(w) => w.read(out),
        }
    }
}
