//! Work that goes on while the window stays usable.

use crate::archive::{Error, Problem, Progress, Result};
use crate::format;
use extract_tracer::Stop;
use iced::Task;
use iced::futures::channel::oneshot;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

/// Runs something in a thread of its own. The program can end without waiting for it.
pub fn in_background<T: Send + 'static, M: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
    message: impl FnOnce(Result<T>) -> M + Send + 'static,
) -> Task<M> {
    let (sender, receiver) = oneshot::channel();
    let thread = thread::Builder::new().spawn(move || {
        // Nobody listens any more when the program ends.
        let _ = sender.send(work());
    });
    let failed = thread.err().map(Error::other);
    Task::future(async move {
        let result = match failed {
            Some(e) => Err(e),
            // The sender is only gone if the thread panicked.
            None => receiver
                .await
                .unwrap_or_else(|_| Err(Error::other("Something went wrong in Tracer Zip."))),
        };
        message(result)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    Extract,
    Test,
    /// Adds recovery data.
    Protect,
    /// Writes a repaired copy.
    Repair,
    /// Unpacks a single file to open it.
    Open,
}

#[derive(Clone, Debug)]
pub enum State {
    Running,
    Stopped,
    /// It has come to its end, but there can be problems.
    Done(Vec<Problem>),
    Failed(Error),
}

pub struct Job {
    pub id: u64,
    pub work: Work,
    pub name: String,
    /// The archive that this is about.
    pub archive: PathBuf,
    pub stop: Stop,
    pub progress: Arc<Progress>,
    pub started: Instant,
    pub state: State,
}

/// How the right side of a task looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Plain,
    Good,
    Bad,
}

impl Job {
    pub fn is_running(&self) -> bool {
        matches!(self.state, State::Running)
    }

    pub fn verb(&self) -> &'static str {
        match self.work {
            Work::Extract => "Extracting",
            Work::Test => "Testing",
            Work::Protect => "Adding recovery data",
            Work::Repair => "Repairing",
            Work::Open => "Opening",
        }
    }

    /// How far it is, from 0 to 1.
    pub fn share(&self) -> f32 {
        if !self.is_running() {
            return 1.0;
        }
        let total = self.progress.total.load(Ordering::Relaxed);
        let done = self.progress.done.load(Ordering::Relaxed);
        if total == 0 {
            0.0
        } else {
            (done as f64 / total as f64).min(1.0) as f32
        }
    }

    pub fn outcome(&self) -> (String, Mood) {
        match &self.state {
            State::Running if self.stop.is_stopped() => ("Stopping".into(), Mood::Plain),
            State::Running => {
                let share = self.share() as f64;
                let spent = self.started.elapsed();
                if share > 0.01 && spent > Duration::from_millis(500) {
                    let left = spent.mul_f64((1.0 - share) / share);
                    (format!("{} left", format::duration(left)), Mood::Plain)
                } else {
                    let done = self.progress.done.load(Ordering::Relaxed);
                    let has_total = self.progress.total.load(Ordering::Relaxed) > 0;
                    let text = if done > 0 && !has_total {
                        format::size(done)
                    } else {
                        String::new()
                    };
                    (text, Mood::Plain)
                }
            }
            State::Stopped => ("Stopped".into(), Mood::Plain),
            State::Failed(Error::Locked) => ("Has a password".into(), Mood::Bad),
            State::Failed(_) => ("Failed".into(), Mood::Bad),
            State::Done(problems) if problems.is_empty() => match self.work {
                Work::Test => ("No errors".into(), Mood::Good),
                _ => ("Done".into(), Mood::Plain),
            },
            State::Done(problems) => {
                let text = if problems.iter().any(|p| p.is_damage) {
                    "Damaged".into()
                } else if problems.iter().all(|p| p.is_locked) {
                    "Has a password".into()
                } else {
                    format::count(problems.len(), "problem")
                };
                (text, Mood::Bad)
            }
        }
    }

    /// What went wrong: a sentence, and a list if there is one.
    pub fn details(&self) -> Option<(String, Vec<String>)> {
        match &self.state {
            State::Failed(e) => Some((e.to_string(), Vec::new())),
            State::Done(problems) if !problems.is_empty() => {
                let text = match self.work {
                    Work::Test if problems.iter().all(|p| p.is_locked) => {
                        "These have a password, so they could not be tested. All others are fine."
                    }
                    Work::Test => "These are damaged or cannot be read. All others are fine.",
                    Work::Protect => {
                        "The archive is damaged already, so it did not get recovery data. It is as \
                         it was before."
                    }
                    Work::Repair => {
                        "There is too much damage for these, so they are still damaged in the \
                         copy. All others are fine."
                    }
                    _ => "These were left out. All others are there.",
                };
                let lines = problems.iter().map(|p| {
                    if p.path.is_empty() {
                        p.what.clone()
                    } else {
                        format!("{}: {}", p.path, p.what)
                    }
                });
                Some((text.into(), lines.collect()))
            }
            _ => None,
        }
    }
}
