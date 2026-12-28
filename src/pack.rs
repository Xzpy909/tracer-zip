//! Makes archives. This runs in a thread of its own, which the window watches through [`Control`].

use crate::archive::{Archive, Error, Password, Progress, Result};
use crate::{disk, format};
use archive_tracer::{self as common, ZipWriter};
use extract_tracer::{SkipReason, Stop};
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File, FileType, Metadata};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::SystemTime;
use taf_tracer::{ArchiveWriter, Recovery, WriteOptions};
use tempfile::TempPath;

/// Pictures, sound and video that are packed already. Others, such as WAV, get a lot smaller.
const MEDIA: &str = "jpg jpeg jxl png gif webp heic avif mp3 ogg opus flac m4a aac wma \
                     mp4 m4v mkv webm mov avi wmv mpg mpeg";
/// How many points of the curve there are at most, apart from those of small files.
const POINTS: u64 = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Taf,
    Zip,
}

impl Format {
    pub const ALL: [Format; 2] = [Format::Taf, Format::Zip];

    pub fn name(self) -> &'static str {
        match self {
            Format::Taf => "TAF",
            Format::Zip => "ZIP",
        }
    }

    pub fn ending(self) -> &'static str {
        match self {
            Format::Taf => ".taf",
            Format::Zip => ".zip",
        }
    }

    /// The format that a name asks for with its ending.
    pub fn of(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| {
            let at = name.len().checked_sub(f.ending().len());
            at.and_then(|at| name.get(at..))
                .is_some_and(|end| end.eq_ignore_ascii_case(f.ending()))
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Stored,
    Fastest,
    Fast,
    Normal,
    Small,
    Smallest,
}

const MIB: u64 = 1 << 20;
/// The most memory that taf-tracer uses if it can work with less.
const MOST: u64 = 1 << 32;
/// What it takes to turn a password into a key.
const KEY: u64 = 256 * MIB;

impl Profile {
    pub const ALL: [Profile; 6] = [
        Profile::Stored,
        Profile::Fastest,
        Profile::Fast,
        Profile::Normal,
        Profile::Small,
        Profile::Smallest,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Profile::Stored => "Stored",
            Profile::Fastest => "Fastest",
            Profile::Fast => "Fast",
            Profile::Normal => "Normal",
            Profile::Small => "Small",
            Profile::Smallest => "Smallest",
        }
    }

    fn zip(self) -> common::Profile {
        match self {
            Profile::Stored => common::Profile::Stored,
            Profile::Fastest => common::Profile::Fastest,
            Profile::Fast => common::Profile::Fast,
            Profile::Normal => common::Profile::Normal,
            Profile::Small => common::Profile::Small,
            Profile::Smallest => common::Profile::Smallest,
        }
    }

    fn taf(self) -> taf_tracer::Profile {
        match self {
            Profile::Stored => taf_tracer::Profile::Stored,
            Profile::Fastest => taf_tracer::Profile::Fastest,
            Profile::Fast => taf_tracer::Profile::Fast,
            Profile::Normal => taf_tracer::Profile::Normal,
            Profile::Small => taf_tracer::Profile::Small,
            Profile::Smallest => taf_tracer::Profile::Smallest,
        }
    }

    /// How much data of a TAF archive is packed together. These are the defaults of taf-tracer,
    /// but the progress depends on them.
    fn block(self) -> u64 {
        match self {
            Profile::Stored | Profile::Fastest => 4 * MIB,
            Profile::Fast => 8 * MIB,
            Profile::Normal => 16 * MIB,
            Profile::Small | Profile::Smallest => 64 * MIB,
        }
    }
}

/// About how much memory packing and unpacking need.
pub fn memory(format: Format, profile: Profile, has_password: bool, limit: u64) -> (u64, u64) {
    let (pack, unpack) = match format {
        // Measured. Unpacking needs far less than a megabyte.
        Format::Zip => match profile {
            Profile::Stored => (MIB, 0),
            Profile::Smallest => (10 * MIB, 0),
            _ => (3 * MIB, 0),
        },
        // How taf-tracer plans with each block. It works on one for each processor.
        Format::Taf => {
            let block = profile.block();
            let (pack, unpack) = match profile {
                Profile::Stored => (block, 2 * block),
                Profile::Fastest | Profile::Fast => (6 * block + 2 * MIB, block * 3 / 2),
                Profile::Normal | Profile::Small => (14 * block + 16 * MIB, block * 3 / 2),
                Profile::Smallest => (2 * block + 272 * MIB, block * 3 / 2 + 264 * MIB),
            };
            let processors = thread::available_parallelism().map_or(1, |n| n.get() as u64);
            let all = |one: u64, limit: u64| one * processors.min(limit / one).max(1);
            (all(pack, limit.min(MOST)), all(unpack + MIB, MOST))
        }
    };
    let key = if has_password { KEY } else { 0 };
    (pack.max(key), unpack.max(key))
}

/// How much memory packing may use, so that something is left for other programs.
pub fn limit(free: Option<u64>) -> u64 {
    free.map_or(MOST, |f| (f / 4 * 3).min(MOST))
}

/// What should be done.
#[derive(Clone, Debug)]
pub struct Order {
    pub sources: Vec<PathBuf>,
    pub target: PathBuf,
    /// Whether the user knows that there is an archive at the target.
    pub is_replacing: bool,
    pub format: Format,
    pub profile: Profile,
    pub password: Option<Password>,
    /// Whether to store pictures, sound and video in a ZIP without packing them.
    pub keeps_media: bool,
    /// How large the recovery data is, in percent.
    pub recovery: Option<u32>,
    pub is_tested: bool,
    /// Whether to delete the original files after a test.
    pub is_deleting: bool,
}

/// How it went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// Where the archive is. It has another name if something else had that one in the meantime.
    pub path: PathBuf,
    pub files: u64,
    pub read: u64,
    pub size: u64,
    pub left_out: usize,
    /// Why the original files are still there, if they should have been deleted.
    pub not_deleted: Option<String>,
}

/// Something that could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    disk: PathBuf,
    pub name: String,
    pub size: u64,
    pub why: String,
    /// Whether another program has it open.
    pub is_in_use: bool,
    /// Whether it cannot get better, for example because of the name.
    is_final: bool,
}

impl Missing {
    fn new(disk: PathBuf, name: String, size: u64, error: &io::Error) -> Self {
        // A sharing violation, and a lock on a part of a file.
        let is_in_use = cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33));
        Missing {
            disk,
            name,
            size,
            why: error.to_string(),
            is_in_use,
            is_final: false,
        }
    }

    fn forever(disk: PathBuf, name: String, why: &str) -> Self {
        Missing {
            is_final: true,
            ..Missing::new(disk, name, 0, &io::Error::other(why))
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Looking,
    Packing,
    /// Some files could not be read, and the user has to say what to do.
    Asking,
    Protecting,
    Testing,
    Deleting,
}

/// What the window shows while an archive is made.
#[derive(Clone, Debug, Default)]
pub struct Live {
    pub phase: Phase,
    pub files: u64,
    pub total: u64,
    /// How much was read, and how large the archive was then.
    pub read: u64,
    pub written: u64,
    /// The current file and its number. TAF archives have files next to each other that are
    /// similar, so nobody knows this for them.
    pub file: Option<(String, u64)>,
    /// The size of the archive after so many bytes. It starts at nothing.
    curve: Vec<(u64, u64)>,
    /// The folders, and where their data starts and ends. They are only known for ZIP archives.
    pub folders: Vec<(String, u64, u64)>,
    pub missing: Vec<Missing>,
    /// The archive has this name until it is finished.
    temp: Option<PathBuf>,
    pub test: Arc<Progress>,
}

impl Live {
    fn mark(&mut self, read: u64, written: u64) {
        (self.read, self.written) = (read, written);
        let step = self.total / POINTS;
        let before = self
            .curve
            .len()
            .checked_sub(2)
            .map_or(0, |i| self.curve[i].0);
        match self.curve.last_mut() {
            Some(last) if read <= last.0 => last.1 = last.1.max(written),
            // It is too close to the one before.
            Some(last) if last.0 - before < step => *last = (read, written),
            _ if read > 0 => self.curve.push((read, written)),
            _ => {}
        }
    }

    /// Notes the end of a file that started after so many bytes. A part of its packed data was held
    /// back until now, so the archive was a bit larger than it seemed at the points before.
    fn end_file(&mut self, start: u64, read: u64, written: u64) {
        let first = self.curve.partition_point(|p| p.0 <= start);
        let before = first.checked_sub(1).map_or(0, |i| self.curve[i].1);
        if let Some(last) = self.curve[first..].last() {
            let share = written.saturating_sub(before) as f64 / (read - start).max(1) as f64;
            let expected = written as f64 - (read - last.0) as f64 * share;
            let held = (expected as u64).saturating_sub(last.1);
            for point in &mut self.curve[first..] {
                point.1 = if point.1 > before {
                    point.1 + held
                } else {
                    // Nothing of the file was written yet.
                    before + ((point.0 - start) as f64 * share) as u64
                };
            }
        }
        self.mark(read, written);
    }

    /// Notes that data was added later which belongs behind so many bytes.
    fn fill(&mut self, start: u64, written: u64) {
        let more = written.saturating_sub(self.written);
        for point in self.curve.iter_mut().filter(|p| p.0 > start) {
            point.1 += more;
        }
        self.written = written;
    }

    /// How much is left of each of `count` equal parts of the data, from 0 to 1, as far as this is
    /// known.
    pub fn shares(&self, count: usize) -> Vec<f32> {
        let step = self.total as f64 / count as f64;
        let mut points = [(0, 0)]
            .into_iter()
            .chain(self.curve.iter().copied())
            .map(|(r, w)| (r as f64, w as f64))
            .collect::<VecDeque<_>>();
        // The archive's size where that much was read.
        let mut size_at = |read: f64| {
            while points.len() > 2 && points[1].0 < read {
                points.pop_front();
            }
            match (points.front(), points.get(1)) {
                (Some(a), Some(b)) => {
                    let share = ((read - a.0) / (b.0 - a.0)).min(1.0);
                    a.1 + (b.1 - a.1) * share
                }
                _ => 0.0,
            }
        };
        let known = (self.read as f64 / step.max(1.0)) as usize;
        let mut before = 0.0;
        (1..=known.min(count))
            .map(|i| {
                let size = size_at(i as f64 * step);
                let share = (size - before) / step;
                before = size;
                share.clamp(0.0, 1.0) as f32
            })
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    LeaveOut,
    TryAgain,
}

#[derive(Default)]
struct Wishes {
    is_paused: bool,
    answer: Option<Answer>,
}

/// The connection between the window and the thread that works.
#[derive(Default)]
pub struct Control {
    stop: Stop,
    wishes: Mutex<Wishes>,
    changed: Condvar,
    live: Mutex<Live>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Control {
    pub fn live(&self) -> MutexGuard<'_, Live> {
        lock(&self.live)
    }

    pub fn stop(&self) {
        self.stop.stop();
        // Whoever waits has to look again. The lock makes sure that they do not miss it.
        let _wishes = lock(&self.wishes);
        self.changed.notify_all();
    }

    pub fn is_stopped(&self) -> bool {
        self.stop.is_stopped()
    }

    pub fn pause(&self, yes: bool) {
        lock(&self.wishes).is_paused = yes;
        self.changed.notify_all();
    }

    pub fn answer(&self, answer: Answer) {
        lock(&self.wishes).answer = Some(answer);
        self.changed.notify_all();
    }

    /// Deletes the unfinished archive, if the thread takes too long to do that by itself.
    pub fn clean_up(&self) {
        if let Some(path) = self.live().temp.take() {
            let _ = fs::remove_file(path);
        }
    }

    /// Waits as long as this is paused. Gives an error if it is stopped.
    fn check(&self) -> io::Result<()> {
        let mut wishes = lock(&self.wishes);
        while wishes.is_paused && !self.is_stopped() {
            wishes = self.changed.wait(wishes).unwrap_or_else(|e| e.into_inner());
        }
        if self.is_stopped() {
            Err(io::Error::other("stopped"))
        } else {
            Ok(())
        }
    }

    fn wait_for_answer(&self) -> io::Result<Answer> {
        let mut wishes = lock(&self.wishes);
        loop {
            if self.is_stopped() {
                return Err(io::Error::other("stopped"));
            }
            if let Some(answer) = wishes.answer.take() {
                return Ok(answer);
            }
            wishes = self.changed.wait(wishes).unwrap_or_else(|e| e.into_inner());
        }
    }
}

struct Item {
    disk: PathBuf,
    name: String,
    kind: FileType,
    size: u64,
    modified: Option<SystemTime>,
    mode: Option<u32>,
}

/// Everything that belongs into an archive, with folders before what is in them.
#[derive(Default)]
struct Found {
    items: Vec<Item>,
    missing: Vec<Missing>,
    files: u64,
    size: u64,
}

fn mode_of(_data: &Metadata) -> Option<u32> {
    #[cfg(unix)]
    return Some(std::os::unix::fs::MetadataExt::mode(_data) & 0o7777);
    #[cfg(not(unix))]
    None
}

/// The archive that is made, which must not be added to itself.
struct Skip(Vec<PathBuf>);

impl Skip {
    fn new<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Self {
        let paths = paths.into_iter();
        Skip(paths.filter_map(|p| p.canonicalize().ok()).collect())
    }

    fn has(&self, path: &Path) -> bool {
        self.0.iter().any(|p| {
            // Asking the system for the full path takes long, so this is only for similar names.
            let names = (p.file_name(), path.file_name());
            matches!(names, (Some(a), Some(b)) if a.eq_ignore_ascii_case(b))
                && path.canonicalize().is_ok_and(|path| path == *p)
        })
    }
}

const NO_UNICODE: &str = "The name is not valid Unicode text.";

/// A place on the disk, and its name in the archive.
type Tree = (PathBuf, String);
type Trees = Vec<Tree>;

/// Finds the names of what should be in the archive.
fn named(sources: &[PathBuf]) -> (Trees, Vec<Missing>) {
    let (mut trees, mut missing) = (Vec::new(), Vec::new());
    for disk in sources {
        let name = disk.file_name().unwrap_or(disk.as_os_str());
        match name.to_str() {
            Some(name) => trees.push((disk.clone(), name.to_owned())),
            None => {
                let name = name.to_string_lossy().into_owned();
                missing.push(Missing::forever(disk.clone(), name, NO_UNICODE));
            }
        }
    }
    (trees, missing)
}

/// What is in a folder, with folders first and then as people sort names.
fn inside(disk: &Path, name: &str) -> io::Result<(Trees, Vec<Missing>)> {
    let mut missing = Vec::new();
    let mut inside = Vec::new();
    for item in fs::read_dir(disk)? {
        let item = item?;
        match item.file_name().to_str() {
            Some(n) => {
                let is_file = !item.file_type().is_ok_and(|t| t.is_dir());
                inside.push((is_file, n.to_owned(), item.path()));
            }
            None => {
                let name = format!("{name}/{}", item.file_name().to_string_lossy());
                missing.push(Missing::forever(item.path(), name, NO_UNICODE));
            }
        }
    }
    inside.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| format::compare(&a.1, &b.1)));
    let inside = inside.into_iter();
    let inside = inside.map(|(_, n, path)| (path, format!("{name}/{n}")));
    Ok((inside.collect(), missing))
}

fn look(trees: Trees, skip: &Skip, stop: &Stop) -> Found {
    let mut found = Found::default();
    let mut open = trees;
    open.reverse();
    while let Some((disk, name)) = open.pop() {
        if stop.is_stopped() {
            break;
        }
        if skip.has(&disk) {
            continue;
        }
        let data = match fs::symlink_metadata(&disk) {
            Ok(d) => d,
            Err(e) => {
                found.missing.push(Missing::new(disk, name, 0, &e));
                continue;
            }
        };
        let kind = data.file_type();
        if kind.is_dir() {
            match inside(&disk, &name) {
                Ok((inside, missing)) => {
                    open.extend(inside.into_iter().rev());
                    found.missing.extend(missing);
                }
                Err(e) => {
                    found.missing.push(Missing::new(disk, name, 0, &e));
                    continue;
                }
            }
        } else if kind.is_file() {
            found.files += 1;
            found.size += data.len();
        } else if !kind.is_symlink() {
            let what = "This is not a file.";
            found.missing.push(Missing::forever(disk, name, what));
            continue;
        }
        found.items.push(Item {
            disk,
            name,
            kind,
            size: data.len(),
            modified: data.modified().ok(),
            mode: mode_of(&data),
        });
    }
    found
}

/// Counts the files and their size.
pub fn measure(sources: &[PathBuf], stop: &Stop) -> (u64, u64) {
    let found = look(named(sources).0, &Skip(Vec::new()), stop);
    (found.files, found.size)
}

/// Where the data of the folders is. If everything is in one folder, these are the folders in it.
fn folders(items: &[Item]) -> Vec<(String, u64, u64)> {
    let top = items.first().filter(|i| i.kind.is_dir()).map(|i| &i.name);
    let top = top.filter(|t| {
        let is_in_top = |i: &Item| {
            i.name
                .strip_prefix(&t[..])
                .is_some_and(|r| r.starts_with('/'))
        };
        items[1..].iter().all(is_in_top)
    });
    let mut folders: Vec<(String, u64, u64)> = Vec::new();
    let mut at = 0;
    for item in items.iter().filter(|i| i.kind.is_file()) {
        let name = match top {
            Some(t) => &item.name[t.len() + 1..],
            None => &item.name,
        };
        let end = at + item.size;
        if let Some((folder, _)) = name.split_once('/') {
            match folders.last_mut() {
                Some((last, _, to)) if last == folder => *to = end,
                _ => folders.push((folder.to_owned(), at, end)),
            }
        }
        at = end;
    }
    folders
}

fn is_media(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ending)| {
        let ending = ending.to_ascii_lowercase();
        MEDIA.split_whitespace().any(|m| m == ending)
    })
}

/// The file that becomes the archive. If anything goes wrong, it is deleted.
struct Temp<'a> {
    path: PathBuf,
    control: &'a Control,
}

impl<'a> Temp<'a> {
    fn new(target: &Path, control: &'a Control) -> io::Result<Self> {
        let mut number = 1;
        loop {
            let mut name = target.file_name().unwrap_or_default().to_owned();
            if number > 1 {
                name.push(format!(" {number}"));
            }
            name.push(".part");
            let path = target.with_file_name(name);
            match File::create_new(&path) {
                Ok(_) => {
                    control.live().temp = Some(path.clone());
                    return Ok(Temp { path, control });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && number < 1000 => number += 1,
                Err(e) => return Err(e),
            }
        }
    }
}

impl Drop for Temp<'_> {
    fn drop(&mut self) {
        self.control.clean_up();
    }
}

/// Makes an archive. The target only changes when everything went well.
pub fn pack(order: &Order, control: &Control) -> Result<Report> {
    let is_there = order.target.symlink_metadata().is_ok();
    if is_there && !order.is_replacing {
        return Err(Error::other("There is an archive with this name now."));
    }
    if let Some(folder) = order.target.parent() {
        fs::create_dir_all(folder)?;
    }
    let (trees, unnamed) = named(&order.sources);
    let look = |trees| {
        let skip = Skip::new([order.target.as_path()]);
        look(trees, &skip, &control.stop)
    };
    let mut found = look(trees.clone());
    found.missing.extend(unnamed);
    control.check()?;
    let temp = Temp::new(&order.target, control)?;
    {
        let mut live = control.live();
        (live.files, live.total) = (found.files, found.size);
        if order.format == Format::Zip {
            live.folders = folders(&found.items);
        }
        live.phase = Phase::Packing;
    }
    let (files, read, left_out) = match order.format {
        Format::Zip => write_zip(order, &temp, &found, control)?,
        Format::Taf => write_taf(order, &temp, trees, found.missing, control)?,
    };
    control.check()?;
    if files == 0 && left_out > 0 {
        return Err(Error::other("None of the files could be read."));
    }

    {
        let mut live = control.live();
        // Files that are in the archive twice need no space, so this can be a step forward.
        let total = live.total;
        live.mark(total, fs::metadata(&temp.path)?.len());
    }
    if let Some(percent) = order.recovery {
        control.live().phase = Phase::Protecting;
        let mut file = File::options().read(true).write(true).open(&temp.path)?;
        Recovery::default().percent(percent).add(&mut file)?;
        control.check()?;
    }
    let size = fs::metadata(&temp.path)?.len();
    control.live().written = size;
    if order.is_tested {
        let progress = {
            let mut live = control.live();
            live.phase = Phase::Testing;
            live.test.clone()
        };
        let archive = Archive::open(&temp.path, order.password.as_ref())?;
        let problems = archive.test(&control.stop, &progress, 0)?;
        control.check()?;
        if let Some(problem) = problems.first() {
            return Err(Error::Damaged(format!(
                "The test found an error in the new archive, so it was not kept. {}: {}",
                problem.path, problem.what
            )));
        }
    }
    if order.is_deleting {
        // The archive has to be on the disk before the original files go.
        File::options().write(true).open(&temp.path)?.sync_all()?;
    }
    let path = put(&temp.path, order)?;
    control.live().temp = None;

    let mut not_deleted = None;
    if order.is_deleting {
        control.live().phase = Phase::Deleting;
        let is_changed = || {
            let now = look(named(&order.sources).0);
            let what = |i: &Item| (i.name.clone(), i.kind, i.size, i.modified);
            !now.items.iter().map(what).eq(found.items.iter().map(what))
        };
        not_deleted = if !order.is_tested {
            Some("The archive was not tested.".into())
        } else if left_out > 0 {
            Some("Some of the files are not in the archive.".into())
        } else if is_inside(&path, &order.sources) {
            Some("The archive is in the same folder.".into())
        } else if is_changed() {
            Some("Some of the files have changed.".into())
        } else {
            disk::delete(&order.sources).err()
        };
    }
    Ok(Report {
        path,
        files,
        read,
        size,
        left_out,
        not_deleted,
    })
}

/// Gives the finished archive its name. If something nobody knows of has that name now, both stay.
pub fn put(temp: &Path, order: &Order) -> io::Result<PathBuf> {
    if order.is_replacing {
        fs::rename(temp, &order.target)?;
        return Ok(order.target.clone());
    }
    let mut path = order.target.clone();
    let mut temp = TempPath::try_from_path(temp)?;
    for number in 2.. {
        match temp.persist_noclobber(&path) {
            Ok(()) => break,
            Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists && number < 1000 => {
                temp = e.path;
            }
            Err(e) => return Err(e.error),
        }
        let name = order.target.file_name().unwrap_or_default();
        let name = name.to_string_lossy();
        let ending = Format::of(&name).map_or(0, |f| f.ending().len());
        let (stem, ending) = name.split_at(name.len() - ending);
        path.set_file_name(format!("{stem} {number}{ending}"));
    }
    Ok(path)
}

/// Whether a file is one of these, or in one of these folders.
pub fn is_inside(path: &Path, sources: &[PathBuf]) -> bool {
    let full = |path: &Path| {
        path.canonicalize().ok().or_else(|| {
            // The archive is not there yet, but its folder can be.
            Some(path.parent()?.canonicalize().ok()?.join(path.file_name()?))
        })
    };
    let Some(path) = full(path) else { return false };
    let mut sources = sources.iter().filter_map(|s| full(s));
    sources.any(|s| path.starts_with(s))
}

/// Asks what to do with files that could not be read, until there are none or they are left out.
/// Returns how many were left out.
fn ask(
    mut missing: Vec<Missing>,
    control: &Control,
    mut again: impl FnMut(Vec<Missing>) -> Result<Vec<Missing>>,
) -> Result<usize> {
    while !missing.is_empty() {
        {
            let mut live = control.live();
            live.missing = missing.clone();
            live.phase = Phase::Asking;
        }
        let answer = control.wait_for_answer()?;
        control.live().phase = Phase::Packing;
        if answer == Answer::LeaveOut {
            break;
        }
        missing = again(missing)?;
        control.live().missing.clear();
    }
    Ok(missing.len())
}

/// Takes a folder that could not be read apart, as the folder itself is in the archive already.
fn retry(missing: Vec<Missing>, skip: &Skip) -> (Trees, Vec<Missing>) {
    let (mut trees, mut still) = (Vec::new(), Vec::new());
    for m in missing {
        if m.is_final {
            still.push(m);
            continue;
        }
        if !m.disk.symlink_metadata().is_ok_and(|d| d.is_dir()) {
            trees.push((m.disk, m.name));
            continue;
        }
        match inside(&m.disk, &m.name) {
            Ok((inside, missing)) => {
                trees.extend(inside.into_iter().filter(|(disk, _)| !skip.has(disk)));
                still.extend(missing);
            }
            Err(e) => still.push(Missing::new(m.disk, m.name, m.size, &e)),
        }
    }
    (trees, still)
}

// ZIP

struct Zip<'a> {
    zip: ZipWriter<BufWriter<File>>,
    /// Another look at the same file, to know how large it is.
    file: File,
    order: &'a Order,
    control: &'a Control,
    files: u64,
    read: u64,
    /// How far this is in the data of all files, with those that could not be read.
    at: u64,
    /// Where the data of those starts.
    gaps: HashMap<String, u64>,
}

fn write_zip(
    order: &Order,
    temp: &Temp,
    found: &Found,
    control: &Control,
) -> Result<(u64, u64, usize)> {
    let mut zip = Zip {
        zip: ZipWriter::create(&temp.path)?,
        file: File::open(&temp.path)?,
        order,
        control,
        files: 0,
        read: 0,
        at: 0,
        gaps: HashMap::new(),
    };
    let mut missing = found.missing.clone();
    // A folder that could not be read is still there.
    for m in missing.iter().filter(|m| !m.is_final && m.disk.is_dir()) {
        zip.zip.add_directory(&m.name, &Default::default())?;
    }
    missing.extend(zip.add_all(&found.items)?);
    let skip = Skip::new([order.target.as_path(), temp.path.as_path()]);
    let left_out = ask(missing, control, |missing| {
        let (trees, mut missing) = retry(missing, &skip);
        let found = look(trees, &skip, &control.stop);
        missing.extend(found.missing);
        missing.extend(zip.add_all(&found.items)?);
        Ok(missing)
    })?;
    zip.zip.finish()?;
    Ok((zip.files, zip.read, left_out))
}

impl Zip<'_> {
    fn add_all(&mut self, items: &[Item]) -> Result<Vec<Missing>> {
        let mut missing = Vec::new();
        for item in items {
            self.control.check()?;
            let (disk, name) = (item.disk.clone(), item.name.clone());
            if name.contains('\\') {
                let why = "A ZIP archive cannot have \\ in a name.";
                missing.push(Missing::forever(disk, name, why));
            } else if let Err(e) = self.add(item)? {
                missing.push(Missing::new(disk, name, item.size, &e));
            }
        }
        Ok(missing)
    }

    /// The outer error is one of the archive, and the inner one is about the file.
    fn add(&mut self, item: &Item) -> Result<io::Result<()>> {
        let mut options = common::FileOptions::default().profile(self.order.profile.zip());
        options.modified = item.modified;
        options.mode = item.mode;
        if item.kind.is_dir() {
            self.zip.add_directory(&item.name, &options)?;
            return Ok(Ok(()));
        }
        if item.kind.is_symlink() {
            let target = match fs::read_link(&item.disk) {
                Ok(t) => t,
                Err(e) => return Ok(Err(e)),
            };
            let Some(target) = target.to_str() else {
                return Ok(Err(io::Error::other(NO_UNICODE)));
            };
            let target = if cfg!(windows) {
                &target.replace('\\', "/")
            } else {
                target
            };
            self.zip.add_symlink(&item.name, target, &options)?;
            return Ok(Ok(()));
        }
        {
            let mut live = self.control.live();
            // Someone who tries again starts from the first of the missing files.
            let number = live.file.as_ref().map_or(0, |(_, n)| *n);
            live.file = Some((item.name.clone(), (number + 1).min(live.files)));
        }
        if self.order.keeps_media && is_media(&item.name) {
            options.profile = common::Profile::Stored;
        }
        // This has a value if it is not the first try.
        let gap = self.gaps.get(&item.name).copied();
        options.size = Some(item.size);
        let mut result = self.add_data(item, &options)?;
        if matches!(&result, Ok(size) if *size != item.size) {
            // The file is changing, so its size is only known afterwards.
            options.size = None;
            result = self.add_data(item, &options)?;
        }
        let written = self.file.metadata().map_or(0, |d| d.len());
        let mut live = self.control.live();
        let total = live.total;
        let start = self.at.min(total);
        if let (Some(gap), Ok(_)) = (gap, &result) {
            live.fill(gap, written);
        } else if gap.is_none() {
            // The next file also starts after this one if it could not be read.
            self.at += result.as_ref().map_or(item.size, |size| *size);
            live.end_file(start, self.at.min(total), written);
        }
        Ok(match result {
            Ok(size) => {
                self.files += 1;
                self.read += size;
                Ok(())
            }
            Err(e) => {
                self.gaps.entry(item.name.clone()).or_insert(start);
                Err(e)
            }
        })
    }

    /// Returns how much data there was, or why it could not be read. If the size is not the one in
    /// the options, the file is not in the archive.
    fn add_data(&mut self, item: &Item, options: &common::FileOptions) -> Result<io::Result<u64>> {
        let mut source = Source {
            file: match File::open(&item.disk) {
                Ok(f) => f,
                Err(e) => return Ok(Err(e)),
            },
            archive: &self.file,
            control: self.control,
            before: (!self.gaps.contains_key(&item.name)).then_some(self.at),
            size: 0,
            error: None,
        };
        let result = self.zip.add_file(&item.name, options, &mut source);
        let (size, error) = (source.size, source.error.take());
        match (result, error) {
            (Ok(size), _) => Ok(Ok(size)),
            _ if self.control.is_stopped() => Err(Error::other("stopped")),
            (Err(_), Some(e)) => Ok(Err(e)),
            (Err(_), None) if options.size.is_some_and(|s| s != size) => Ok(Ok(size)),
            (Err(e), None) => Err(e.into()),
        }
    }
}

/// A file on its way into a ZIP archive.
struct Source<'a> {
    file: File,
    archive: &'a File,
    control: &'a Control,
    /// Where its data starts in that of all files, if this is the first try.
    before: Option<u64>,
    size: u64,
    /// The error that this gave, to know it from one of the archive.
    error: Option<io::Error>,
}

impl Read for Source<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.control.check()?;
        match self.file.read(out) {
            Ok(n) => {
                self.size += n as u64;
                // Not for every piece, because asking for the size takes a moment.
                if let Some(before) = self.before
                    && self.size >> 20 != (self.size - n as u64) >> 20
                {
                    let written = self.archive.metadata()?.len();
                    let mut live = self.control.live();
                    let read = (before + self.size).min(live.total);
                    live.mark(read, written);
                }
                Ok(n)
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => Err(e),
            Err(e) => {
                let copy = match e.raw_os_error() {
                    Some(code) => io::Error::from_raw_os_error(code),
                    None => io::Error::new(e.kind(), e.to_string()),
                };
                self.error = Some(copy);
                Err(e)
            }
        }
    }
}

// TAF

/// The end of a TAF archive that is being written. taf-tracer writes each block at once, after a
/// header, and that shows how far it is.
struct Blocks<'a> {
    file: File,
    control: &'a Control,
    block: u64,
    /// How many blocks there are, with the header as the first one.
    count: u64,
    written: u64,
}

impl Write for Blocks<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.control.check()?;
        self.file.write_all(data)?;
        self.written += data.len() as u64;
        let mut live = self.control.live();
        let read = (self.count * self.block).min(live.total);
        live.mark(read, self.written);
        self.count += 1;
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

fn write_taf(
    order: &Order,
    temp: &Temp,
    trees: Trees,
    found: Vec<Missing>,
    control: &Control,
) -> Result<(u64, u64, usize)> {
    let mut options = WriteOptions::default()
        .profile(order.profile.taf())
        .block_size(order.profile.block())
        .max_memory(limit(crate::memory::free()));
    options.password = order.password.as_ref().map(|p| p.taf.clone());
    let out = Blocks {
        file: File::create(&temp.path)?,
        control,
        block: order.profile.block(),
        count: 0,
        written: 0,
    };
    let mut taf = ArchiveWriter::new(out, &options)?;
    let skip = Skip::new([order.target.as_path(), temp.path.as_path()]);
    let (mut files, mut read) = (0, 0);
    let mut add = |trees: &[Tree]| -> Result<Vec<Missing>> {
        let report = taf.add_trees_if(trees, |path| !control.is_stopped() && !skip.has(path))?;
        control.check()?;
        files += report.files;
        read += report.bytes;
        let skipped = report.skipped.into_iter().map(|(disk, reason)| {
            // taf-tracer does not say why, but the system does.
            let error = match fs::symlink_metadata(&disk) {
                Ok(d) if d.is_dir() => fs::read_dir(&disk).err(),
                Ok(d) if d.is_file() => File::open(&disk).err(),
                _ => None,
            };
            let error = error.unwrap_or_else(|| io::Error::other(reason.to_string()));
            let size = fs::metadata(&disk).map_or(0, |d| if d.is_file() { d.len() } else { 0 });
            Missing {
                is_final: matches!(reason, SkipReason::InvalidName | SkipReason::NotAFile),
                ..Missing::new(disk.clone(), name_of(&disk, trees), size, &error)
            }
        });
        Ok(skipped.collect())
    };
    // These are not in the trees, because they have no name. taf-tracer finds the others itself.
    let mut missing: Vec<_> = found
        .into_iter()
        .filter(|m| !trees.iter().any(|(disk, _)| m.disk.starts_with(disk)))
        .collect();
    missing.extend(add(&trees)?);
    let left_out = ask(missing, control, |missing| {
        let (trees, mut missing) = retry(missing, &skip);
        // One that is gone would be an error for the whole archive.
        let (trees, gone): (Vec<_>, Vec<_>) = trees
            .into_iter()
            .partition(|(disk, _)| disk.symlink_metadata().is_ok());
        let error = io::Error::from(io::ErrorKind::NotFound);
        let gone = gone.into_iter();
        missing.extend(gone.map(|(disk, name)| Missing::new(disk, name, 0, &error)));
        missing.extend(add(&trees)?);
        Ok(missing)
    })?;
    taf.finish()?;
    Ok((files, read, left_out))
}

/// The name in the archive for something that is in one of these trees.
fn name_of(disk: &Path, trees: &[Tree]) -> String {
    for (root, name) in trees {
        if let Ok(rest) = disk.strip_prefix(root) {
            let rest = rest.iter().map(|p| p.to_string_lossy());
            let parts: Vec<_> = [name.into()].into_iter().chain(rest).collect();
            return parts.join("/");
        }
    }
    disk.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gap_is_filled_where_it_is() {
        let mut live = Live {
            total: 400,
            ..Live::default()
        };
        live.end_file(0, 100, 50);
        // The second file cannot be read.
        live.end_file(100, 200, 50);
        live.end_file(200, 400, 250);
        assert_eq!(live.shares(4), [0.5, 0.0, 1.0, 1.0]);
        live.fill(100, 320);
        assert_eq!(live.shares(4), [0.5, 0.7, 1.0, 1.0]);
    }

    #[test]
    fn data_that_was_held_back() {
        let mut live = Live {
            total: 1000,
            ..Live::default()
        };
        // 100 bytes of it are not written yet.
        for i in 1..10 {
            live.mark(i * 100, (i * 50).saturating_sub(100));
        }
        live.end_file(0, 1000, 500);
        assert!(live.shares(10).iter().all(|s| (s - 0.5).abs() < 0.01));
    }

    #[test]
    fn media_by_name() {
        assert!(is_media("Moonforge/cover.PNG"));
        assert!(!is_media("Moonforge/bell.wav"));
        assert!(!is_media("png"));
    }
}
