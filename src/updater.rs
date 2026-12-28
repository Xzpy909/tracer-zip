//! Decides when to look for updates, and what to do with them.

use crate::archive::{Error, Result};
use crate::jobs::in_background;
use crate::update::{self, Kind, Memo, Release, Source, VERSION, When};
use iced::Task;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// The start of the program comes first.
const DELAY: Duration = Duration::from_secs(5);
const DAY: i64 = 24 * 3600;

#[derive(Clone, Debug)]
pub enum Message {
    /// It could be time to look for updates.
    Due,
    /// The user wants to know now.
    Look,
    Looked(Result<Release>),
    Downloaded(Result<PathBuf>),
    /// Update, or whatever is next on the way to that.
    Go,
    Later,
    Skip,
    /// Close the card.
    Hide,
    /// The page of the release.
    Page,
    Paged,
    News,
    About,
    SetLooks(bool),
    SetWhen(When),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Nothing,
    /// There is a new version.
    Available,
    Downloading,
    Ready(PathBuf),
    Failed(String),
    /// This is the first start after an update.
    Updated,
}

pub struct Updater {
    /// Without it, there are no updates.
    pub source: Option<Source>,
    pub kind: Kind,
    folder: Option<PathBuf>,
    pub memo: Memo,
    pub phase: Phase,
    pub release: Option<Release>,
    /// How many bytes of the installer are there.
    progress: Arc<AtomicU64>,
    pub is_looking: bool,
    /// The user is waiting for the result.
    is_asked: bool,
    /// What went wrong when the user wanted to know.
    pub problem: Option<Error>,
    /// Whether the user wanted to know, and knows now.
    pub has_answer: bool,
    /// Install it when the program is closed.
    pub is_for_later: bool,
    pub is_hidden: bool,
    /// Install it as soon as it is there.
    is_wanted: bool,
    /// The program is doing something that would be lost if it ended now.
    pub has_to_wait: bool,
}

impl Updater {
    pub fn new() -> (Self, Task<Message>) {
        let folder = match std::env::var_os("TRACER_ZIP_DATA").filter(|_| cfg!(debug_assertions)) {
            Some(folder) => Some(folder.into()),
            None => dirs::data_local_dir().map(|d| d.join("Tracer Zip")),
        };
        // Tests bring their own.
        let folder = folder.filter(|_| !cfg!(test));
        let source = Source::new().filter(|_| !cfg!(test));
        let mut updater = Updater::with(source, update::kind(), folder);
        updater.start();
        let wait = || {
            update::clean_replaced();
            std::thread::sleep(DELAY);
            Ok(())
        };
        let task = match updater.source {
            Some(_) => in_background(wait, |_| Message::Due),
            None => Task::none(),
        };
        (updater, task)
    }

    pub fn with(source: Option<Source>, kind: Kind, folder: Option<PathBuf>) -> Self {
        Updater {
            source,
            kind,
            memo: folder.as_deref().map(Memo::load).unwrap_or_default(),
            folder,
            phase: Phase::Nothing,
            release: None,
            progress: Arc::default(),
            is_looking: false,
            is_asked: false,
            problem: None,
            has_answer: false,
            is_for_later: false,
            is_hidden: false,
            is_wanted: false,
            has_to_wait: false,
        }
    }

    pub fn start(&mut self) {
        if update::is_newer(VERSION, &self.memo.seen) {
            self.phase = Phase::Updated;
        }
        if self.memo.seen != VERSION {
            self.change(|m| m.seen = VERSION.into());
        }
    }

    /// Other copies of the program can have changed the file too.
    fn change(&mut self, f: impl FnOnce(&mut Memo)) {
        if let Some(folder) = &self.folder {
            self.memo = Memo::load(folder);
        }
        f(&mut self.memo);
        if let Some(folder) = &self.folder {
            self.memo.save(folder);
        }
    }

    /// What was shown before the update, for the first start after it.
    pub fn take_reopen(&mut self) -> Option<PathBuf> {
        let path = self.memo.reopen.clone()?;
        self.change(|m| m.reopen = None);
        Some(path)
    }

    /// Whether there is something new, and not only news about this version.
    pub fn has_new(&self) -> bool {
        !matches!(self.phase, Phase::Nothing | Phase::Updated)
    }

    pub fn is_downloading(&self) -> bool {
        self.phase == Phase::Downloading
    }

    /// How much of the installer is there, from 0 to 1.
    pub fn share(&self) -> f32 {
        let size = self.release.as_ref().map_or(1, |r| r.windows.size.max(1));
        (self.progress.load(Ordering::Relaxed) as f64 / size as f64).min(1.0) as f32
    }

    /// Whether a click on the main button ends the program.
    pub fn is_ready(&self) -> bool {
        matches!(self.phase, Phase::Ready(_))
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Due => return self.look(false),
            Message::Look => return self.look(true),
            Message::Looked(result) => return self.looked(result),
            Message::Downloaded(Ok(path)) => {
                self.phase = Phase::Ready(path);
                if std::mem::take(&mut self.is_wanted) {
                    return Task::done(Message::Go);
                }
            }
            Message::Downloaded(Err(e)) => {
                self.phase = Phase::Failed(e.to_string());
                self.is_wanted = false;
            }
            Message::Go => match (&self.phase, self.kind) {
                (_, Kind::Manual) => return self.update(Message::Page),
                (Phase::Available | Phase::Failed(_), Kind::Installed) => {
                    self.is_wanted = true;
                    return self.download();
                }
                // The program does the rest, because it has to end for it.
                _ => {}
            },
            Message::Later => {
                self.is_for_later = self.kind == Kind::Installed;
                self.is_hidden = !self.is_for_later;
            }
            Message::Skip => {
                let version = self.release.as_ref().map(|r| r.version.clone());
                self.change(|m| m.skipped = version.unwrap_or_default());
                self.phase = Phase::Nothing;
                self.is_for_later = false;
            }
            Message::Hide if self.phase == Phase::Updated => self.phase = Phase::Nothing,
            Message::Hide => self.is_hidden = true,
            Message::Page => {
                return in_background(
                    || opener::open_browser(update::PAGE).map_err(Error::other),
                    |_| Message::Paged,
                );
            }
            Message::Paged | Message::News | Message::About => {}
            Message::SetLooks(yes) => {
                self.change(|m| m.looks = yes);
                return self.look(false);
            }
            Message::SetWhen(when) => {
                self.change(|m| m.when = when);
                if self.phase == Phase::Available {
                    return self.download_early();
                }
            }
        }
        Task::none()
    }

    fn look(&mut self, is_asked: bool) -> Task<Message> {
        let Some(source) = self.source.clone() else {
            return Task::none();
        };
        if is_asked {
            self.is_asked = true;
            self.has_answer = false;
            self.problem = None;
        }
        if self.is_looking || self.is_downloading() {
            self.is_asked &= self.is_looking;
            return Task::none();
        }
        if !is_asked {
            if let Some(folder) = &self.folder {
                self.memo = Memo::load(folder);
            }
            let now = chrono::Utc::now().timestamp();
            // A clock can also go back.
            let is_due = !(0..DAY).contains(&(now - self.memo.looked));
            // This program may have been closed before the update was installed.
            let is_known = self.phase == Phase::Nothing && self.is_wanted_version(&self.memo.found);
            if !self.memo.looks || !(is_due || is_known) {
                return Task::none();
            }
        }
        self.is_looking = true;
        in_background(move || source.newest(), Message::Looked)
    }

    fn is_wanted_version(&self, version: &str) -> bool {
        update::is_newer(version, VERSION) && self.memo.skipped != version
    }

    fn looked(&mut self, result: Result<Release>) -> Task<Message> {
        self.is_looking = false;
        let is_asked = std::mem::take(&mut self.is_asked);
        let release = match result {
            Ok(r) => r,
            Err(e) => {
                self.has_answer |= is_asked;
                self.problem = is_asked.then_some(e);
                return Task::none();
            }
        };
        self.has_answer |= is_asked;
        self.change(|m| {
            m.looked = chrono::Utc::now().timestamp();
            m.found = release.version.clone();
        });
        let is_new = if is_asked {
            update::is_newer(&release.version, VERSION)
        } else {
            self.is_wanted_version(&release.version)
        };
        let is_known = self.has_new() && self.release.as_ref() == Some(&release);
        if is_asked {
            self.is_hidden = false;
        }
        if !is_new || is_known {
            return Task::none();
        }
        self.release = Some(release);
        self.phase = Phase::Available;
        self.is_hidden = false;
        self.download_early()
    }

    /// Downloads the update, if this should be done before asking.
    fn download_early(&mut self) -> Task<Message> {
        if self.kind == Kind::Installed && self.memo.when != When::Tell {
            self.download()
        } else {
            Task::none()
        }
    }

    fn download(&mut self) -> Task<Message> {
        let (Some(source), Some(release)) = (self.source.clone(), &self.release) else {
            return Task::none();
        };
        let asset = release.windows.clone();
        let folder = match &self.folder {
            Some(folder) => folder.join("updates"),
            None => std::env::temp_dir().join("Tracer Zip updates"),
        };
        self.phase = Phase::Downloading;
        self.progress = Arc::default();
        let progress = self.progress.clone();
        in_background(
            move || source.download(&asset, &folder, |n| progress.store(n, Ordering::Relaxed)),
            Message::Downloaded,
        )
    }

    /// Starts the installer. If this works, the program has to end now. It shows `here` when it
    /// opens again.
    pub fn install_now(&mut self, here: Option<PathBuf>) -> bool {
        self.change(|m| m.reopen = here);
        let is_started = self.install(true);
        if !is_started {
            self.change(|m| m.reopen = None);
        }
        is_started
    }

    /// Installs an update that was left for this moment.
    pub fn install_at_the_end(&mut self) {
        if self.is_for_later || self.memo.when == When::Close {
            self.install(false);
        }
    }

    fn install(&mut self, opens_again: bool) -> bool {
        let (Phase::Ready(path), Some(release)) = (&self.phase, &self.release) else {
            return false;
        };
        match update::install(path, &release.windows, opens_again) {
            Ok(()) => true,
            Err(e) => {
                self.phase = Phase::Failed(e.to_string());
                false
            }
        }
    }
}
