//! Recovery data of TAF archives: adding it, checking it, and repairing an archive with it.

use crate::archive::{Archive, Error, Format, Password, Problem, Progress, Result};
use extract_tracer::Stop;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use taf_tracer::Recovery;

/// How much recovery data an archive gets, in percent of its size.
const PERCENT: u32 = 5;

/// What the recovery data of a damaged archive can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chance {
    /// There is no recovery data.
    Missing,
    /// There is too much damage everywhere.
    Nothing,
    /// There is too much damage, but not everywhere.
    Some,
    All,
}

/// What a test found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tested {
    pub problems: Vec<Problem>,
    pub chance: Chance,
}

/// A repaired copy, and what is still damaged in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repaired {
    pub copy: PathBuf,
    pub problems: Vec<Problem>,
}

/// A file whose use can be stopped, and is counted.
struct Watched<'a> {
    file: File,
    stop: &'a Stop,
    /// What gets the number of bytes that are read, if this is the file that is counted.
    progress: Option<&'a Progress>,
}

impl Watched<'_> {
    fn check(&self) -> io::Result<()> {
        if self.stop.is_stopped() {
            return Err(io::Error::other("stopped"));
        }
        Ok(())
    }
}

impl Read for Watched<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.check()?;
        let n = self.file.read(out)?;
        if let Some(progress) = self.progress {
            progress.done.fetch_add(n as u64, Ordering::Relaxed);
        }
        Ok(n)
    }
}

impl Write for Watched<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.check()?;
        self.file.write(data)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Seek for Watched<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}

/// A file that becomes something else when it is finished. Until then, it is deleted if anything
/// goes wrong.
struct Part {
    path: PathBuf,
    is_kept: bool,
}

impl Part {
    fn new(target: &Path) -> io::Result<(Self, File)> {
        for number in 1.. {
            let mut name = target.file_name().unwrap_or_default().to_owned();
            if number > 1 {
                name.push(format!(" {number}"));
            }
            name.push(".part");
            let path = target.with_file_name(name);
            let mut options = File::options();
            match options.read(true).write(true).create_new(true).open(&path) {
                Ok(file) => {
                    let is_kept = false;
                    return Ok((Part { path, is_kept }, file));
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && number < 1000 => {}
                Err(e) => return Err(e),
            }
        }
        unreachable!("the last number gives an error")
    }

    fn finish(mut self, target: &Path) -> io::Result<()> {
        fs::rename(&self.path, target)?;
        self.is_kept = true;
        Ok(())
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        if !self.is_kept {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Unpacks everything without writing it, and also checks the recovery data if there is any.
pub fn test(archive: &Archive, stop: &Stop, progress: &Progress) -> Result<Tested> {
    let recovery = if archive.has_recovery {
        archive.stamp.len()
    } else {
        0
    };
    let mut problems = archive.test(stop, progress, recovery)?;
    // If the end of the file is damaged, there can be recovery data that nobody has seen yet.
    let is_taf = archive.format == Format::Taf;
    let is_needless = !archive.has_recovery && (problems.is_empty() || !is_taf);
    if is_needless || stop.is_stopped() {
        let chance = Chance::Missing;
        return Ok(Tested { problems, chance });
    }
    let mut file = Watched {
        file: File::open(&archive.path)?,
        stop,
        progress: Some(progress),
    };
    let chance = match Recovery::default().check(&mut file) {
        Ok(report) => {
            if !report.is_fine() && problems.is_empty() {
                problems.push(Problem::whole(
                    "All files are fine, but the data around them is damaged.",
                ));
            }
            if report.is_repairable() {
                Chance::All
            } else if report.lost < report.damaged {
                Chance::Some
            } else {
                Chance::Nothing
            }
        }
        Err(taf_tracer::Error::NoRecoveryData) => Chance::Missing,
        Err(e) => return Err(e.into()),
    };
    Ok(Tested { problems, chance })
}

/// Adds recovery data to an archive. The archive only changes when everything went well. If it is
/// damaged already, it stays as it is, and the damage is returned.
pub fn protect(archive: &Archive, stop: &Stop, progress: &Progress) -> Result<Vec<Problem>> {
    let len = archive.stamp.len();
    // It is tested, copied, and then read again for the recovery data.
    let problems = archive.test(stop, progress, 2 * len)?;
    if !problems.is_empty() || stop.is_stopped() {
        return Ok(problems);
    }
    let (part, file) = Part::new(&archive.path)?;
    let mut file = Watched {
        file,
        stop,
        progress: None,
    };
    let mut source = Watched {
        file: File::open(&archive.path)?,
        stop,
        progress: Some(progress),
    };
    io::copy(&mut source, &mut file)?;
    file.progress = Some(progress);
    Recovery::default().percent(PERCENT).add(&mut file)?;
    file.file.sync_all()?;
    drop((source, file));
    if !archive.is_current(&archive.path) {
        return Err(Error::other("The archive has changed in the meantime."));
    }
    part.finish(&archive.path)?;
    Ok(Vec::new())
}

/// Where the repaired copy of an archive goes. Nothing is there yet.
pub fn copy_of(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let stem = crate::names::stem(&name);
    let mut copy = path.with_file_name(format!("{stem} repaired.taf"));
    let mut number = 2;
    while copy.symlink_metadata().is_ok() {
        copy = path.with_file_name(format!("{stem} repaired {number}.taf"));
        number += 1;
    }
    copy
}

/// Writes a repaired copy of an archive next to it. The archive itself never changes. It does not
/// have to be possible to open it.
pub fn repair(
    path: &Path,
    password: Option<&Password>,
    stop: &Stop,
    progress: &Progress,
) -> Result<Repaired> {
    let file = File::open(path)?;
    progress
        .total
        .store(file.metadata()?.len(), Ordering::Relaxed);
    let mut source = Watched {
        file,
        stop,
        progress: Some(progress),
    };
    let copy = copy_of(path);
    let (part, file) = Part::new(&copy)?;
    let mut out = Watched {
        file,
        stop,
        progress: None,
    };
    let report = Recovery::default()
        .repair(&mut source, &mut out)
        .map_err(|e| match e {
            taf_tracer::Error::NoRecoveryData => {
                Error::other("There is no recovery data in this file, so it cannot be repaired.")
            }
            e => e.into(),
        })?;
    out.file.sync_all()?;
    drop(out);
    let mut problems = Vec::new();
    if !report.is_repairable() {
        // Only a test can tell which files are still damaged.
        problems = match Archive::open(&part.path, password) {
            Ok(archive) => archive.test(stop, progress, 0)?,
            Err(Error::PasswordNeeded | Error::WrongPassword) => vec![Problem::whole(
                "It is not known which files are still damaged. Test the copy to see it.",
            )],
            Err(e) => return Err(e),
        };
    }
    if stop.is_stopped() {
        return Err(Error::other("stopped"));
    }
    part.finish(&copy)?;
    Ok(Repaired { copy, problems })
}
