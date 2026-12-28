//! The window that makes an archive. First it asks how, and then it shows how far it is.

use crate::archive::{Password, Result};
use crate::jobs::in_background;
use crate::names::{name_for, short_list};
use crate::pack::{self, Answer, Control, Format, Order, Phase, Profile, Report};
use crate::{app, memory};
use extract_tracer::Stop;
use iced::keyboard::{self, Modifiers, key::Named};
use iced::widget::{Id, operation};
use iced::{Size, Task, window};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The size of the window while it asks, and while it works.
pub const ASKING: Size = Size::new(640.0, 616.0);
pub const WORKING: Size = Size::new(560.0, 392.0);
/// How long closing the window waits for the work to end.
const PATIENCE: Duration = Duration::from_secs(3);

/// What is at the place for the archive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum There {
    #[default]
    Nothing,
    File,
    Folder,
    /// It is one of the files to add.
    Source,
}

/// A run of the work.
pub struct Run {
    pub control: Arc<Control>,
    pub since: Instant,
    /// How long it has worked, without pauses, before `since`.
    before: Duration,
    pub is_paused: bool,
    /// Whether the user is asked if they really want to stop.
    pub is_asking: bool,
    /// When it was stopped.
    pub stopped: Option<Instant>,
    pub closes: bool,
    pub memory: Option<u64>,
    /// How long it took until the test, which does not count for the speed.
    packing: Option<Duration>,
}

impl Run {
    fn new() -> Self {
        Run {
            control: Arc::default(),
            since: Instant::now(),
            before: Duration::ZERO,
            is_paused: false,
            is_asking: false,
            stopped: None,
            closes: false,
            memory: memory::used(),
            packing: None,
        }
    }

    /// How long it has packed.
    pub fn packing(&self) -> Duration {
        self.packing.unwrap_or_else(|| self.spent())
    }

    fn note_packing(&mut self) {
        let phase = self.control.live().phase;
        if matches!(phase, Phase::Protecting | Phase::Testing | Phase::Deleting) {
            self.packing = Some(self.packing());
        }
    }

    /// How long it has worked, without pauses.
    pub fn spent(&self) -> Duration {
        if self.is_paused {
            self.before
        } else {
            self.before + self.since.elapsed()
        }
    }

    pub fn is_asking_about_files(&self) -> bool {
        self.control.live().phase == Phase::Asking
    }

    /// Stops and starts the clock.
    fn pause(&mut self, yes: bool) {
        if self.is_paused != yes {
            self.before = self.spent();
            self.since = Instant::now();
            self.is_paused = yes;
        }
    }
}

pub enum Step {
    Asking,
    Working(Run),
    Over { run: Run, result: Result<Report> },
}

#[derive(Clone, Debug)]
pub enum Message {
    Measured(u64, u64),
    Checked(u64, There),
    Target(String),
    Browse,
    Browsed(Option<PathBuf>),
    Format(Format),
    Profile(Profile),
    Secret(String),
    Again(String),
    ShowSecret,
    KeepMedia(bool),
    Protect(bool),
    Percent(u32),
    Test(bool),
    Delete(bool),
    Create,
    // While it works
    CloseWhenDone(bool),
    Pause,
    Resume,
    Ask,
    GoOn,
    Stop,
    Answer(Answer),
    Done(Result<Report>),
    // Afterwards, the program does these with its other window
    Show(PathBuf),
    Open(PathBuf),
    // The window
    Tick,
    /// Goes on from the field that has the focus, or back.
    Tabbed(Option<usize>, bool),
    Drag,
    Minimize,
    Close,
}

pub struct Create {
    pub id: window::Id,
    pub sources: Vec<PathBuf>,
    /// The number and size of the files, when they are known.
    pub measured: Option<(u64, u64)>,
    measuring: Stop,
    /// Whether it starts without any questions, if nothing is in the way.
    is_quick: bool,
    pub target: String,
    pub there: There,
    /// Tells the last check of the target from earlier ones.
    turn: u64,
    pub format: Format,
    pub profile: Profile,
    pub secret: String,
    pub again: String,
    pub is_shown: bool,
    pub keeps_media: bool,
    pub is_protected: bool,
    pub percent: u32,
    pub is_tested: bool,
    pub is_deleting: bool,
    pub free: Option<u64>,
    pub step: Step,
    /// The names of the fields for the text: the target, the password, and again.
    pub fields: [Id; 3],
}

impl Create {
    pub fn new(id: window::Id, sources: Vec<PathBuf>) -> (Self, Task<Message>) {
        let format = Format::Zip;
        let name = name_for(&sources);
        let folder = sources.first().and_then(|p| p.parent());
        let folder = folder.unwrap_or(Path::new("")).to_owned();
        let mut target = folder.join(format!("{name}{}", format.ending()));
        let mut number = 2;
        // This is for making a ZIP of a ZIP.
        while sources.contains(&target) {
            target = folder.join(format!("{name} {number}{}", format.ending()));
            number += 1;
        }
        let mut create = Create {
            id,
            measured: None,
            measuring: Stop::default(),
            is_quick: false,
            target: target.to_string_lossy().into_owned(),
            there: There::Nothing,
            turn: 0,
            format,
            profile: Profile::Normal,
            secret: String::new(),
            again: String::new(),
            is_shown: false,
            keeps_media: true,
            is_protected: false,
            percent: 5,
            is_tested: true,
            is_deleting: false,
            free: memory::free(),
            step: Step::Asking,
            fields: [Id::unique(), Id::unique(), Id::unique()],
            sources: sources.clone(),
        };
        let stop = create.measuring.clone();
        let measure = in_background(
            move || Ok(pack::measure(&sources, &stop)),
            |r| {
                let (files, size) = r.unwrap_or_default();
                Message::Measured(files, size)
            },
        );
        let check = create.check();
        (create, Task::batch([measure, check]))
    }

    /// Makes an archive with the usual options next to the files. It only asks if there is
    /// something with its name.
    pub fn quick(id: window::Id, sources: Vec<PathBuf>, format: Format) -> (Self, Task<Message>) {
        let (mut create, measure) = Create::new(id, sources);
        create.is_quick = true;
        // This also looks at what is there.
        let check = create.update(Message::Format(format));
        (create, Task::batch([measure, check]))
    }

    /// The names of what is added, as one short text.
    pub fn about(&self) -> String {
        short_list(&self.sources)
    }

    pub fn archive_name(&self) -> String {
        let path = self.path();
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }

    pub fn title(&self) -> String {
        let name = self.archive_name();
        match &self.step {
            Step::Asking => "Add to archive".into(),
            // The numbers are first, because the taskbar only shows the start.
            Step::Working(run) => match self.share(run) {
                Some(share) => format!("{:.0}% {name}", (share * 100.0).floor()),
                None => format!("Compressing {name}"),
            },
            Step::Over { result: Ok(_), .. } => format!("Finished {name}"),
            Step::Over { .. } => format!("Failed {name}"),
        }
    }

    /// How far it is, from 0 to 1, in the steps that can tell.
    pub fn share(&self, run: &Run) -> Option<f64> {
        use std::sync::atomic::Ordering::Relaxed;
        let live = run.control.live();
        let (done, total) = match live.phase {
            Phase::Packing => (live.read, live.total),
            Phase::Testing => (live.test.done.load(Relaxed), live.test.total.load(Relaxed)),
            _ => return None,
        };
        (total > 0).then(|| (done as f64 / total as f64).min(1.0))
    }

    /// The path of the archive, always with an ending that fits to the format.
    pub fn path(&self) -> PathBuf {
        let mut name = self.target.trim().to_owned();
        if Format::of(&name) != Some(self.format) {
            name += self.format.ending();
        }
        let folder = self.sources.first().and_then(|p| p.parent());
        folder.unwrap_or(Path::new("")).join(name)
    }

    pub fn has_password(&self) -> bool {
        self.format == Format::Taf && !self.secret.is_empty()
    }

    /// Whether both passwords have to be the same, but are not.
    pub fn is_unequal(&self) -> bool {
        self.has_password() && !self.is_shown && self.secret != self.again
    }

    /// Whether the archive would be deleted with the original files.
    pub fn is_in_source(&self) -> bool {
        let path = self.path();
        self.sources.iter().any(|s| path.starts_with(s))
    }

    pub fn deletes(&self) -> bool {
        self.is_deleting && self.is_tested && !self.is_in_source()
    }

    pub fn can_create(&self) -> bool {
        matches!(self.step, Step::Asking)
            && !self.is_unequal()
            && matches!(self.there, There::Nothing | There::File)
            && Path::new(self.target.trim()).file_name().is_some()
            && !self.target.trim().ends_with(['/', '\\'])
    }

    pub fn is_busy(&self) -> bool {
        matches!(self.step, Step::Working(_))
    }

    /// Looks at what is where the archive should go. A drive can take its time to answer.
    fn check(&mut self) -> Task<Message> {
        self.turn += 1;
        let (turn, path) = (self.turn, self.path());
        let is_source = self.sources.contains(&path);
        in_background(
            move || {
                Ok(match path.metadata() {
                    _ if is_source => There::Source,
                    Ok(data) if data.is_dir() => There::Folder,
                    Ok(_) => There::File,
                    Err(_) => There::Nothing,
                })
            },
            move |r| Message::Checked(turn, r.unwrap_or_default()),
        )
    }

    pub fn event(&mut self, message: app::Message) -> Task<Message> {
        match message {
            app::Message::Close => self.update(Message::Close),
            app::Message::Focused if matches!(self.step, Step::Asking) => {
                self.free = memory::free();
                self.check()
            }
            app::Message::Key(key, modifiers, is_free) => self.press(key, modifiers, is_free),
            _ => Task::none(),
        }
    }

    fn press(&mut self, key: keyboard::Key, modifiers: Modifiers, is_free: bool) -> Task<Message> {
        match key {
            keyboard::Key::Named(Named::Escape) => match &self.step {
                Step::Working(run) if run.is_asking => self.update(Message::GoOn),
                _ => self.update(Message::Close),
            },
            keyboard::Key::Named(Named::Enter) if is_free => self.update(Message::Create),
            keyboard::Key::Named(Named::Tab) if matches!(self.step, Step::Asking) => {
                // iced would also go to the fields of other windows.
                let checks = self.fields.iter().enumerate().map(|(i, field)| {
                    // A field that is not there gives no answer.
                    let check = operation::is_focused(field.clone()).collect();
                    check.map(move |found: Vec<bool>| found.contains(&true).then_some(i))
                });
                let is_back = modifiers.shift();
                Task::batch(checks)
                    .collect()
                    .map(move |found: Vec<Option<usize>>| {
                        Message::Tabbed(found.into_iter().flatten().next(), is_back)
                    })
            }
            _ => Task::none(),
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Measured(files, size) => self.measured = Some((files, size)),
            Message::Checked(turn, there) => {
                if turn == self.turn {
                    self.there = there;
                    if std::mem::take(&mut self.is_quick) {
                        if there == There::Nothing {
                            return self.create();
                        }
                        return window::resize(self.id, ASKING);
                    }
                }
            }
            Message::Target(text) => {
                self.target = text;
                if let Some(format) = Format::of(self.target.trim()) {
                    self.format = format;
                }
                return self.check();
            }
            Message::Browse => {
                let path = self.path();
                let name = self.archive_name();
                let folder = path.parent().unwrap_or(Path::new("")).to_owned();
                let format = self.format;
                return Task::perform(
                    async move {
                        rfd::AsyncFileDialog::new()
                            .set_title("Add to archive")
                            .set_directory(folder)
                            .set_file_name(name)
                            .add_filter(format.name(), &[&format.ending()[1..]])
                            .save_file()
                            .await
                            .map(|f| f.path().to_owned())
                    },
                    Message::Browsed,
                );
            }
            Message::Browsed(path) => {
                if let Some(path) = path {
                    return self.update(Message::Target(path.to_string_lossy().into_owned()));
                }
            }
            Message::Format(format) => {
                if let Some(old) = Format::of(self.target.trim()) {
                    let target = self.target.trim();
                    let name = &target[..target.len() - old.ending().len()];
                    self.target = format!("{name}{}", format.ending());
                }
                self.format = format;
                return self.check();
            }
            Message::Profile(profile) => self.profile = profile,
            Message::Secret(text) => self.secret = text,
            Message::Again(text) => self.again = text,
            Message::ShowSecret => {
                self.is_shown = !self.is_shown;
                // Someone who saw it does not have to write it again.
                self.again = self.secret.clone();
            }
            Message::KeepMedia(yes) => self.keeps_media = yes,
            Message::Protect(yes) => self.is_protected = yes,
            Message::Percent(percent) => self.percent = percent,
            Message::Test(yes) => self.is_tested = yes,
            Message::Delete(yes) => self.is_deleting = yes,
            Message::Create => return self.create(),

            Message::CloseWhenDone(yes) => {
                if let Step::Working(run) = &mut self.step {
                    run.closes = yes;
                }
            }
            Message::Pause | Message::Resume => {
                if let Step::Working(run) = &mut self.step {
                    let is_paused = matches!(message, Message::Pause);
                    run.pause(is_paused);
                    run.control.pause(is_paused);
                }
            }
            Message::Ask => {
                if let Step::Working(run) = &mut self.step {
                    run.is_asking = run.stopped.is_none();
                }
            }
            Message::GoOn => {
                if let Step::Working(run) = &mut self.step {
                    run.is_asking = false;
                }
            }
            Message::Stop => {
                if let Step::Working(run) = &mut self.step {
                    run.is_asking = false;
                    run.stopped.get_or_insert_with(Instant::now);
                    run.control.stop();
                }
            }
            Message::Answer(answer) => {
                if let Step::Working(run) = &mut self.step {
                    run.pause(false);
                    run.control.live().phase = Phase::Packing;
                    run.control.answer(answer);
                }
            }
            Message::Done(result) => return self.done(result),
            Message::Tick => {
                if let Step::Working(run) = &mut self.step {
                    run.memory = memory::used().or(run.memory);
                    run.note_packing();
                    // The time that the user needs for an answer is not that of the work.
                    if run.is_asking_about_files() {
                        run.pause(true);
                    }
                    if run.stopped.is_some_and(|t| t.elapsed() > PATIENCE) {
                        run.control.clean_up();
                        return window::close(self.id);
                    }
                }
            }
            Message::Tabbed(focused, is_back) => {
                let is_there = |i: &usize| match i {
                    0 => true,
                    1 => self.format == Format::Taf,
                    _ => self.has_password() && !self.is_shown,
                };
                let fields: Vec<_> = (0..3).filter(is_there).collect();
                let at = fields.iter().position(|i| focused == Some(*i));
                let count = fields.len();
                let next = match at {
                    Some(i) if is_back => (i + count - 1) % count,
                    Some(i) => (i + 1) % count,
                    None => 0,
                };
                let id = self.fields[fields[next]].clone();
                return operation::focus(id);
            }
            // The program does these.
            Message::Show(_) | Message::Open(_) => return window::close(self.id),
            Message::Drag => return window::drag(self.id),
            Message::Minimize => return window::minimize(self.id, true),
            Message::Close => match &self.step {
                Step::Working(_) => return self.update(Message::Ask),
                _ => {
                    self.measuring.stop();
                    return window::close(self.id);
                }
            },
        }
        Task::none()
    }

    fn create(&mut self) -> Task<Message> {
        if !self.can_create() {
            return Task::none();
        }
        self.measuring.stop();
        let is_taf = self.format == Format::Taf;
        let order = Order {
            sources: self.sources.clone(),
            target: self.path(),
            is_replacing: self.there == There::File,
            format: self.format,
            profile: self.profile,
            password: self
                .has_password()
                .then(|| Password::from(&self.secret[..])),
            keeps_media: self.keeps_media,
            recovery: (is_taf && self.is_protected).then_some(self.percent),
            is_tested: self.is_tested,
            is_deleting: self.deletes(),
        };
        let run = Run::new();
        let control = run.control.clone();
        self.step = Step::Working(run);
        Task::batch([
            window::resize(self.id, WORKING),
            in_background(move || pack::pack(&order, &control), Message::Done),
        ])
    }

    fn done(&mut self, result: Result<Report>) -> Task<Message> {
        let Step::Working(mut run) = std::mem::replace(&mut self.step, Step::Asking) else {
            return Task::none();
        };
        run.pause(true);
        run.note_packing();
        // It can also have finished just before it was stopped.
        let is_fine = matches!(&result, Ok(r) if r.left_out == 0 && r.not_deleted.is_none());
        let closes = run.stopped.is_some() || run.closes && is_fine;
        if let Ok(report) = &result {
            self.target = report.path.to_string_lossy().into_owned();
        }
        self.step = Step::Over { run, result };
        if closes {
            window::close(self.id)
        } else {
            Task::none()
        }
    }
}

/// The settings of the window.
pub fn settings(size: Size) -> window::Settings {
    window::Settings {
        size,
        position: window::Position::Centered,
        resizable: false,
        ..crate::window_settings()
    }
}
