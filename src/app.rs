//! What the window knows, and what happens when someone does something.

use crate::archive::{Archive, Error, Format, Password, Problem, Progress, Result, Stamp};
use crate::disk::{self, Drive};
use crate::jobs::{Job, State, Work, in_background};
use crate::names::{is_archive_name, stem};
use crate::paths::{Key, Part, parts};
use crate::repair::{self, Chance, Repaired, Tested};
use crate::rows::{self, Column, Row, compare_rows};
use crate::theme::Icon;
use crate::updater;
use extract_tracer::{Existing, Stop};
use iced::keyboard::{self, Modifiers, key::Named};
use iced::widget::operation;
use iced::widget::scrollable::{AbsoluteOffset, Viewport};
use iced::{Size, Task, event, mouse, window};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const LIST: &str = "list";
pub const SEARCH: &str = "search";
pub const RENAME: &str = "rename";
pub const SECRET: &str = "secret";
/// The height of a row in the list.
pub const ROW: f32 = 30.0;
/// The size of a small window when it opens.
pub const SMALL: Size = Size::new(440.0, 180.0);
/// How many archives stay open for going back to them.
const KEPT: usize = 3;
/// How many places can be gone back to.
const HISTORY: usize = 100;
/// How long closing the window waits for tasks to clean up.
const PATIENCE: Duration = Duration::from_secs(3);

/// What the window shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Folder(PathBuf),
    Archive {
        path: PathBuf,
        inner: Vec<String>,
        /// Where the archive is, if that is in another archive. `path` is a temporary file then.
        outer: Option<Box<Place>>,
    },
}

impl Place {
    pub fn archive(path: PathBuf) -> Self {
        Place::Archive {
            path,
            inner: Vec::new(),
            outer: None,
        }
    }

    pub fn is_archive(&self) -> bool {
        matches!(self, Place::Archive { .. })
    }

    /// The folder on the disk that this is in.
    pub fn folder(&self) -> &Path {
        match self {
            Place::Folder(path) => path,
            Place::Archive {
                outer: Some(outer), ..
            } => outer.folder(),
            Place::Archive { path, .. } => path.parent().unwrap_or(path),
        }
    }

    fn up(&self) -> Option<Place> {
        match self {
            Place::Folder(path) => Some(Place::Folder(path.parent()?.to_owned())),
            Place::Archive { path, inner, outer } => Some(match (inner.split_last(), outer) {
                (Some((_, rest)), _) => Place::Archive {
                    path: path.clone(),
                    inner: rest.to_vec(),
                    outer: outer.clone(),
                },
                (None, Some(outer)) => (**outer).clone(),
                (None, None) => Place::Folder(self.folder().to_owned()),
            }),
        }
    }

    /// The name that this place has in the one above it.
    fn key(&self) -> Key {
        match self {
            Place::Archive { inner, .. } if !inner.is_empty() => Key {
                name: inner.last().cloned().unwrap_or_default(),
                is_dir: true,
            },
            Place::Archive { path, .. } | Place::Folder(path) => Key {
                name: path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                is_dir: !self.is_archive(),
            },
        }
    }
}

/// How the current place changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    New,
    Back,
    Forward,
    Refresh,
}

/// Something that has to open archives first, which can take a while and need passwords.
enum Goal {
    Visit(Place, Step),
    Use {
        work: Work,
        left: Vec<PathBuf>,
        ready: Vec<Arc<Archive>>,
        /// Which part to extract. Without it, that is everything.
        part: Option<Part>,
        target: PathBuf,
        /// Whether each archive gets a folder of its own there.
        is_many: bool,
    },
    /// Open a file of an archive with another program.
    Open {
        archive: PathBuf,
        inner: Vec<String>,
        name: String,
        outer: Place,
    },
}

pub enum Dialog {
    Password {
        path: PathBuf,
        verb: &'static str,
        secret: String,
        is_shown: bool,
        /// What was wrong with the last password.
        refusal: Option<Error>,
        is_checking: bool,
    },
    /// So many files are where new ones should go.
    Existing(u64),
    /// There is less space than the files need.
    Space {
        needed: u64,
        free: u64,
        existing: u64,
    },
    /// These files were opened from an archive and changed, and would be lost now.
    Edited {
        names: Vec<String>,
        /// Whether the window closes afterwards.
        closes: bool,
        is_saving: bool,
    },
    Delete(Vec<Key>),
    /// Only a newer version of the program can open the archive with this name.
    TooNew(String),
    /// What is in the new version, or in this one after an update.
    News,
    /// This version, and how it looks for updates.
    About,
    /// This archive is too damaged to open it, but perhaps it can be repaired.
    Damaged(PathBuf),
    Notice {
        title: String,
        text: String,
        lines: Vec<String>,
    },
}

/// What is known about an archive that is damaged.
pub struct Damage {
    /// The damaged files. There are none if it is only the data around them.
    pub paths: Vec<String>,
    pub chance: Chance,
    pub repaired: Option<Repaired>,
}

impl Damage {
    fn of(problems: &[Problem], chance: Chance) -> Option<Self> {
        let damaged = problems.iter().filter(|p| p.is_damage);
        let is_damaged = damaged.clone().next().is_some();
        let paths = damaged.map(|p| &p.path).filter(|p| !p.is_empty());
        is_damaged.then(|| Damage {
            paths: paths.cloned().collect(),
            chance,
            repaired: None,
        })
    }
}

/// A file that was unpacked to open it with another program.
struct Opened {
    path: PathBuf,
    stamp: Stamp,
    /// The folder that its archive is in.
    home: PathBuf,
}

impl Opened {
    fn is_edited(&self) -> bool {
        Stamp::of(&self.path).is_ok_and(|s| s != self.stamp)
    }
}

/// What extracting would mean for the disk.
#[derive(Clone, Copy, Debug)]
pub struct Need {
    /// How many files are there already.
    pub existing: u64,
    pub size: u64,
    pub free: Option<u64>,
}

/// What was read to show a place.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub place: Place,
    pub archive: Option<Arc<Archive>>,
    pub rows: Vec<Row>,
    pub free: Option<u64>,
}

#[derive(Clone, Debug)]
pub enum Message {
    // The window
    Drag,
    Resize(window::Direction),
    Minimize,
    Maximize,
    Close,
    Resized(Size),
    Maximized(bool),
    Focused,
    Dropped(PathBuf),
    Modifiers(Modifiers),
    Key(keyboard::Key, Modifiers, bool),
    Tick,
    // Going somewhere
    Go(Place),
    /// Goes to the folder of a file, and selects it.
    Reveal(PathBuf),
    Back,
    Forward,
    Up,
    Loaded(u64, Result<Loaded>),
    Opened(u64, Result<Arc<Archive>>),
    Counted(u64, Result<Need>),
    Drives(Vec<Drive>),
    // The list
    Search(String),
    Sort(Column),
    Hover(usize),
    Leave(usize),
    Pick(usize),
    PickNone,
    PickAt(f32),
    Enter(usize),
    Scrolled(Viewport),
    // The buttons
    /// The program opens another window for this.
    Add,
    Extract,
    Test,
    /// Adds recovery data to the archive that is shown.
    Protect,
    /// Writes a repaired copy of this archive.
    Repair(PathBuf),
    Target(String),
    Browse,
    Browsed(Option<PathBuf>),
    Rename,
    NewName(String),
    Renamed,
    Delete,
    // Dialogs
    Secret(String),
    ShowSecret,
    Confirm,
    Existing(Existing),
    /// Extracts although there seems to be too little space.
    IgnoreSpace,
    /// Copies changed files next to their archives.
    SaveEdits,
    DropEdits,
    /// Which files were copied, and what they were like then. The error is about the next one.
    EditsSaved(Vec<(PathBuf, Stamp)>, Option<Error>),
    Cancel,
    Deleted(Result<()>),
    Launched(Result<()>),
    // Tasks
    Worked(u64, Result<Vec<Problem>>),
    Tested(u64, Result<Tested>),
    Repaired(u64, Result<Repaired>),
    Unpacked(u64, Place, Result<PathBuf>),
    StopJob(u64),
    ShowJob(u64),
    /// The program does this, because updates are not only for one window.
    Update(updater::Message),
}

/// What a small window without the file manager is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Small {
    Extract(To),
    Test,
}

impl Small {
    pub fn verb(self) -> &'static str {
        match self {
            Small::Extract(_) => "Extract",
            Small::Test => "Test",
        }
    }
}

/// Where a small window extracts to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    /// Next to the archive.
    Here,
    /// A folder with the name of the archive, next to it.
    Folder,
    /// It asks for the folder.
    Chosen,
}

pub struct App {
    pub id: window::Id,
    /// This is set if it is only a small window for a task.
    pub small: Option<Small>,
    /// The archives that the small window is for.
    pub small_paths: Vec<PathBuf>,
    pub place: Place,
    past: Vec<Place>,
    future: Vec<Place>,
    /// The archive that is shown.
    pub archive: Option<Arc<Archive>>,
    /// The last archives, the newest one last.
    kept: Vec<Arc<Archive>>,
    passwords: HashMap<PathBuf, Password>,
    /// The archives that were found to be damaged.
    damage: HashMap<(PathBuf, Stamp), Damage>,

    pub rows: Vec<Row>,
    /// The numbers of the rows that are shown, in their order.
    pub shown: Vec<usize>,
    pub picked: HashSet<Key>,
    /// Where a selection with Shift starts, and where the arrow keys are.
    anchor: Option<Key>,
    cursor: Option<Key>,
    pub hovered: Option<usize>,
    pub damaged: HashSet<Key>,
    pub damaged_spans: Vec<(u64, u64)>,
    pub search: String,
    pub order: Column,
    pub is_reversed: bool,
    pub scrolled: f32,
    list_height: Option<f32>,
    pub renaming: Option<(Key, String)>,
    /// Something to select when its folder is shown.
    revealed: Option<Key>,
    /// A folder for extracting that the user chose.
    own_target: Option<String>,

    pub drives: Vec<Drive>,
    pub places: Vec<(Icon, &'static str, PathBuf)>,
    pub free: Option<u64>,

    goal: Option<Goal>,
    /// Tells results for the current goal from those that come too late.
    turn: u64,
    trying: Option<Password>,
    insists: bool,
    pub dialog: Option<Dialog>,
    pub jobs: Vec<Job>,
    next_job: u64,
    temp: Option<tempfile::TempDir>,
    opened: Vec<Opened>,

    pub window: Size,
    /// The height that a small window was given last.
    wanted_height: f32,
    pub is_maximized: bool,
    modifiers: Modifiers,
    /// Whether a place was shown yet.
    has_started: bool,
    closing: Option<Instant>,
}

/// Whether to go on with a password that may be wrong. If only the files are affected, nobody
/// can know this without trying, and they may be damaged with the right one.
pub fn insists(refusal: &Option<Error>) -> bool {
    matches!(
        refusal,
        Some(Error::WrongPasswordOrDamaged { is_listed: true })
    )
}

/// Reads what a place has. This runs in the background.
pub fn load(
    place: Place,
    known: Option<Arc<Archive>>,
    password: Option<Password>,
) -> Result<Loaded> {
    let free = disk::free_space(place.folder());
    match place {
        Place::Folder(path) => Ok(Loaded {
            rows: rows::of_folder(&path)?,
            place: Place::Folder(path),
            archive: None,
            free,
        }),
        Place::Archive { path, inner, outer } => {
            let archive = match known.filter(|a| a.is_current(&path)) {
                Some(a) => a,
                None => Arc::new(Archive::open(&path, password.as_ref())?),
            };
            Ok(Loaded {
                rows: rows::of_archive(&archive, &inner),
                place: Place::Archive { path, inner, outer },
                archive: Some(archive),
                free,
            })
        }
    }
}

/// What a window does with something that happens to it.
pub fn event(event: iced::Event, status: event::Status) -> Option<Message> {
    match event {
        iced::Event::Window(event) => match event {
            window::Event::Opened { size, .. } | window::Event::Resized(size) => {
                Some(Message::Resized(size))
            }
            window::Event::Focused => Some(Message::Focused),
            window::Event::FileDropped(path) => Some(Message::Dropped(path)),
            window::Event::CloseRequested => Some(Message::Close),
            _ => None,
        },
        iced::Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => Some(Message::Modifiers(m)),
        iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
            let is_free = status == event::Status::Ignored;
            Some(Message::Key(key, modifiers, is_free))
        }
        iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Back)) => Some(Message::Back),
        iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Forward)) => {
            Some(Message::Forward)
        }
        _ => None,
    }
}

impl App {
    /// Starts at a folder or an archive, or at home.
    pub fn new(id: window::Id, start: Option<PathBuf>) -> (Self, Task<Message>) {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
        let mut app = App::empty(id, home.clone());
        let start = start.and_then(|p| std::path::absolute(p).ok());
        let go = match start {
            Some(path) => app.go_to_path(path),
            None => app.visit(Place::Folder(home), Step::Refresh),
        };
        (app, Task::batch([go, look_for_drives()]))
    }

    /// Does one thing with some archives, in a small window.
    pub fn small(id: window::Id, small: Small, paths: Vec<PathBuf>) -> (Self, Task<Message>) {
        let folder = paths.first().and_then(|p| p.parent());
        let folder = folder.unwrap_or(Path::new("/")).to_owned();
        let mut app = App::empty(id, folder.clone());
        app.small = Some(small);
        app.small_paths = paths;
        let task = if small == Small::Extract(To::Chosen) {
            choose_folder(folder)
        } else {
            // An empty path is the folder of each archive.
            app.start_small(PathBuf::new())
        };
        (app, task)
    }

    fn start_small(&mut self, target: PathBuf) -> Task<Message> {
        let Some(small) = self.small else {
            return Task::none();
        };
        let mut left = self.small_paths.clone();
        let is_many = left.len() > 1;
        // They are taken from the end.
        left.reverse();
        self.pursue(Goal::Use {
            work: match small {
                Small::Extract(_) => Work::Extract,
                Small::Test => Work::Test,
            },
            left,
            ready: Vec::new(),
            // What is extracted right here keeps the folder that it is in.
            part: (small == Small::Extract(To::Here)).then(Part::default),
            target,
            is_many: match small {
                Small::Extract(To::Folder) => true,
                Small::Extract(To::Chosen) => is_many,
                _ => false,
            },
        })
    }

    fn empty(id: window::Id, home: PathBuf) -> Self {
        App {
            id,
            small: None,
            small_paths: Vec::new(),
            place: Place::Folder(home),
            past: Vec::new(),
            future: Vec::new(),
            archive: None,
            kept: Vec::new(),
            passwords: HashMap::new(),
            damage: HashMap::new(),
            rows: Vec::new(),
            shown: Vec::new(),
            picked: HashSet::new(),
            anchor: None,
            cursor: None,
            hovered: None,
            damaged: HashSet::new(),
            damaged_spans: Vec::new(),
            search: String::new(),
            order: Column::Name,
            is_reversed: false,
            scrolled: 0.0,
            list_height: None,
            renaming: None,
            revealed: None,
            own_target: None,
            drives: Vec::new(),
            places: disk::places(),
            free: None,
            goal: None,
            turn: 0,
            trying: None,
            insists: false,
            dialog: None,
            jobs: Vec::new(),
            next_job: 0,
            temp: None,
            opened: Vec::new(),
            window: crate::SIZE,
            wanted_height: 0.0,
            is_maximized: false,
            modifiers: Modifiers::default(),
            has_started: false,
            closing: None,
        }
    }

    pub fn title(&self) -> String {
        if let Some(small) = self.small {
            return format!("{} {}", small.verb(), self.small_name());
        }
        let name = self.place.key().name;
        if name.is_empty() {
            "Tracer Zip".into()
        } else {
            format!("{name} - Tracer Zip")
        }
    }

    /// The names of the archives of a small window, as one short text.
    pub fn small_name(&self) -> String {
        crate::names::short_list(&self.small_paths)
    }

    /// Closes the small window if there is nothing to see in it, or gives it the right size.
    fn settle_small(&mut self) -> Task<Message> {
        if self.closing.is_some() {
            return Task::none();
        }
        let is_nothing_left = self.jobs.iter().all(|j| match &j.state {
            State::Running | State::Failed(_) => false,
            State::Stopped => true,
            // An answer is what a test is for.
            State::Done(problems) => problems.is_empty() && j.work == Work::Extract,
        });
        if is_nothing_left && self.dialog.is_none() && self.goal.is_none() {
            return window::close(self.id);
        }
        let height = self.small_height();
        // The window itself may still be on its way to that height.
        if height == self.wanted_height {
            return Task::none();
        }
        self.wanted_height = height;
        window::resize(self.id, Size::new(SMALL.width, height))
    }

    /// Whether there are tasks to look at again and again.
    pub fn is_busy(&self) -> bool {
        self.closing.is_some() || self.jobs.iter().any(Job::is_running)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        if self.small.is_none() {
            return self.handle(message);
        }
        let can_change = !matches!(
            message,
            Message::Resized(_) | Message::Maximized(_) | Message::Tick | Message::Modifiers(_)
        );
        let task = match message {
            // There is no list to show again.
            Message::Focused | Message::Dropped(_) => return Task::none(),
            Message::Browsed(None) => return window::close(self.id),
            Message::Browsed(Some(path)) => self.start_small(path),
            message => self.handle(message),
        };
        if can_change {
            task.chain(self.settle_small())
        } else {
            task
        }
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Drag => return window::drag(self.id),
            Message::Resize(direction) => {
                return window::drag_resize(self.id, direction);
            }
            Message::Minimize => {
                return window::minimize(self.id, true);
            }
            Message::Maximize => return window::toggle_maximize(self.id),
            Message::Close => {
                if self.closing.is_none() && self.ask_about_edits(true) {
                    return Task::none();
                }
                for job in &self.jobs {
                    job.stop.stop();
                }
                self.closing.get_or_insert_with(Instant::now);
                return self.close_if_ready();
            }
            Message::Resized(size) => {
                self.window = size;
                self.list_height = None;
                return window::is_maximized(self.id).map(Message::Maximized);
            }
            Message::Maximized(yes) => self.is_maximized = yes,
            Message::Focused => {
                let is_idle =
                    self.goal.is_none() && self.dialog.is_none() && self.renaming.is_none();
                if is_idle {
                    return Task::batch([self.refresh(), look_for_drives()]);
                }
            }
            Message::Dropped(path) => {
                if self.dialog.is_none() {
                    return self.go_to_path(path);
                }
            }
            Message::Modifiers(m) => self.modifiers = m,
            Message::Key(key, modifiers, is_free) => return self.press(key, modifiers, is_free),
            Message::Tick => return self.close_if_ready(),

            Message::Go(place) => return self.visit(place, Step::New),
            Message::Reveal(path) => {
                let place = Place::archive(path);
                let folder = Place::Folder(place.folder().to_owned());
                let task = self.visit(folder, Step::New);
                self.revealed = Some(place.key());
                return task;
            }
            Message::Back => {
                if self.dialog.is_none()
                    && let Some(place) = self.past.last().cloned()
                {
                    return self.visit(place, Step::Back);
                }
            }
            Message::Forward => {
                if self.dialog.is_none()
                    && let Some(place) = self.future.last().cloned()
                {
                    return self.visit(place, Step::Forward);
                }
            }
            Message::Up => {
                if let Some(place) = self.place.up() {
                    return self.visit(place, Step::New);
                }
            }
            Message::Loaded(turn, result) if turn == self.turn => return self.loaded(result),
            Message::Opened(turn, result) if turn == self.turn => return self.opened(result),
            Message::Counted(turn, result) if turn == self.turn => match result {
                Ok(need) => return self.counted(need),
                Err(e) => self.give_up("Cannot extract", &e),
            },
            Message::Loaded(..) | Message::Opened(..) | Message::Counted(..) => {}
            Message::Drives(drives) => self.drives = drives,

            Message::Search(text) => {
                self.search = text;
                self.arrange();
                return self.scroll_to(0.0);
            }
            Message::Sort(column) => {
                self.is_reversed = self.order == column && !self.is_reversed;
                self.order = column;
                self.arrange();
            }
            Message::Hover(i) => self.hovered = Some(i),
            Message::Leave(i) => {
                if self.hovered == Some(i) {
                    self.hovered = None;
                }
            }
            Message::Pick(i) => self.pick(i, self.modifiers.command(), self.modifiers.shift()),
            Message::PickNone => self.pick_none(),
            Message::PickAt(share) => {
                let size = self.archive.as_ref().map_or(0, |a| a.size);
                let at = (share as f64 * size as f64) as u64;
                let row = self
                    .shown
                    .iter()
                    .position(|i| (self.rows[*i].span.0..self.rows[*i].span.1).contains(&at));
                if let Some(i) = row {
                    self.pick(i, self.modifiers.command(), self.modifiers.shift());
                    return self.scroll_to_row(i);
                }
            }
            Message::Enter(i) => return self.enter(i),
            Message::Scrolled(viewport) => {
                self.scrolled = viewport.absolute_offset().y;
                self.list_height = Some(viewport.bounds().height);
            }

            Message::Add | Message::Update(_) => {}
            Message::Extract => return self.extract(),
            Message::Test => return self.test(),
            Message::Protect => return self.protect(),
            Message::Repair(path) => return self.repair(path),
            Message::Target(text) => self.own_target = Some(text),
            Message::Browse => {
                return choose_folder(self.place.folder().to_owned());
            }
            Message::Browsed(path) => {
                if let Some(path) = path {
                    self.own_target = Some(path.to_string_lossy().into_owned());
                }
            }
            Message::Rename => {
                if self.can_rename()
                    && let Some(key) = self.picked.iter().next().cloned()
                {
                    // The ending stays unless someone wants to change it.
                    let name = key.name.clone();
                    let end = match name.rfind('.') {
                        Some(dot) if dot > 0 && !key.is_dir => name[..dot].chars().count(),
                        _ => name.chars().count(),
                    };
                    self.renaming = Some((key, name));
                    return operation::focus(RENAME).chain(operation::select_range(RENAME, 0, end));
                }
            }
            Message::NewName(text) => {
                if let Some((_, name)) = &mut self.renaming {
                    *name = text;
                }
            }
            Message::Renamed => {
                if let (Some((key, name)), Place::Folder(folder)) =
                    (self.renaming.take(), &self.place)
                    && key.name != name
                {
                    match disk::rename(folder, &key.name, &name) {
                        Ok(()) => {
                            let key = Key { name, ..key };
                            self.picked = [key.clone()].into();
                            (self.anchor, self.cursor) = (Some(key.clone()), Some(key));
                            return self.refresh();
                        }
                        Err(e) => self.notice("Cannot rename", e.to_string()),
                    }
                }
            }
            Message::Delete => {
                if self.can_delete() {
                    let mut keys: Vec<_> = self.picked_rows().map(|r| r.key.clone()).collect();
                    keys.sort_by(|a, b| crate::format::compare(&a.name, &b.name));
                    self.dialog = Some(Dialog::Delete(keys));
                }
            }

            Message::Secret(text) => {
                if let Some(Dialog::Password {
                    secret, refusal, ..
                }) = &mut self.dialog
                {
                    *secret = text;
                    *refusal = None;
                }
            }
            Message::ShowSecret => {
                if let Some(Dialog::Password { is_shown, .. }) = &mut self.dialog {
                    *is_shown = !*is_shown;
                }
            }
            Message::Confirm => return self.confirm(),
            Message::Existing(existing) => {
                self.dialog = None;
                return self.start_jobs(existing);
            }
            Message::IgnoreSpace => {
                if let Some(Dialog::Space { existing, .. }) = self.dialog.take() {
                    return self.ask_about_existing(existing);
                }
            }
            Message::SaveEdits => return self.save_edits(),
            Message::DropEdits => {
                // If they change again, that is new.
                for opened in &mut self.opened {
                    opened.stamp = Stamp::of(&opened.path).unwrap_or(opened.stamp);
                }
                return self.go_on_after_edits();
            }
            Message::EditsSaved(saved, error) => {
                for (path, stamp) in saved {
                    let opened = self.opened.iter_mut().find(|o| o.path == path);
                    if let Some(opened) = opened {
                        opened.stamp = stamp;
                    }
                }
                match error {
                    None => return self.go_on_after_edits(),
                    Some(e) => self.notice("Cannot save", e.to_string()),
                }
            }
            Message::Cancel => self.cancel(),
            Message::Deleted(result) => {
                if let Err(e) = result {
                    self.notice("Cannot delete", e.to_string());
                }
                return self.refresh();
            }
            Message::Launched(result) => {
                if let Err(e) = result {
                    self.notice("Cannot open", e.to_string());
                }
            }

            Message::Worked(id, result) => return self.worked(id, result),
            Message::Tested(id, result) => return self.tested(id, result),
            Message::Repaired(id, result) => return self.repaired(id, result),
            Message::Unpacked(id, outer, result) => return self.unpacked(id, outer, result),
            Message::StopJob(id) => {
                if let Some(at) = self.jobs.iter().position(|j| j.id == id) {
                    if self.jobs[at].is_running() {
                        self.jobs[at].stop.stop();
                    } else {
                        self.jobs.remove(at);
                    }
                }
            }
            Message::ShowJob(id) => {
                if let Some(job) = self.jobs.iter().find(|j| j.id == id)
                    && let Some((text, lines)) = job.details()
                {
                    self.dialog = Some(Dialog::Notice {
                        title: job.name.clone(),
                        text,
                        lines,
                    });
                }
            }
        }
        Task::none()
    }

    // Keys

    fn press(&mut self, key: keyboard::Key, modifiers: Modifiers, is_free: bool) -> Task<Message> {
        self.modifiers = modifiers;
        if key == keyboard::Key::Named(Named::Escape) {
            if self.dialog.is_some() || self.goal.is_some() {
                self.cancel();
            } else if self.small.is_some() {
                return self.handle(Message::Close);
            } else if self.renaming.take().is_none() && !self.search.is_empty() {
                return self.update(Message::Search(String::new()));
            }
            return Task::none();
        }
        if !is_free {
            return Task::none();
        }
        if self.dialog.is_some() {
            return match key.as_ref() {
                keyboard::Key::Named(Named::Enter) => self.confirm(),
                keyboard::Key::Named(Named::Tab) => operation::focus_next(),
                _ => Task::none(),
            };
        }
        if self.small.is_some() {
            return Task::none();
        }
        let last = self.shown.len().saturating_sub(1);
        let page = ((self.list_height() / ROW) as usize).max(2) - 1;
        let at = self
            .cursor
            .as_ref()
            .and_then(|c| self.shown.iter().position(|i| self.rows[*i].key == *c));
        let message = match key.as_ref() {
            keyboard::Key::Named(named) => match named {
                Named::ArrowLeft if modifiers.alt() => Message::Back,
                Named::ArrowRight if modifiers.alt() => Message::Forward,
                Named::ArrowUp if modifiers.alt() => Message::Up,
                Named::Backspace => Message::Up,
                Named::ArrowDown => return self.move_to(at.map_or(0, |i| i + 1).min(last)),
                Named::ArrowUp => return self.move_to(at.map_or(0, |i| i.saturating_sub(1))),
                Named::PageDown => return self.move_to((at.unwrap_or(0) + page).min(last)),
                Named::PageUp => return self.move_to(at.unwrap_or(0).saturating_sub(page)),
                Named::Home => return self.move_to(0),
                Named::End => return self.move_to(last),
                Named::Enter => match at {
                    Some(i) => Message::Enter(i),
                    None => return Task::none(),
                },
                Named::Delete => Message::Delete,
                Named::F2 => Message::Rename,
                Named::F5 => return Task::batch([self.refresh(), look_for_drives()]),
                _ => return Task::none(),
            },
            keyboard::Key::Character("a") if modifiers.command() => {
                self.picked = self.shown_rows().map(|r| r.key.clone()).collect();
                return Task::none();
            }
            keyboard::Key::Character("f") if modifiers.command() => {
                return operation::focus(SEARCH);
            }
            _ => return Task::none(),
        };
        self.update(message)
    }

    fn move_to(&mut self, i: usize) -> Task<Message> {
        if self.shown.is_empty() {
            return Task::none();
        }
        self.pick(i, false, self.modifiers.shift());
        self.scroll_to_row(i)
    }

    /// The part of the list that can be seen, or a guess.
    fn list_height(&self) -> f32 {
        let around = if self.archive.is_some() { 247.0 } else { 162.0 };
        self.list_height
            .unwrap_or(self.window.height - around)
            .max(ROW)
    }

    fn scroll_to_row(&self, i: usize) -> Task<Message> {
        let top = i as f32 * ROW;
        let height = self.list_height();
        if top < self.scrolled {
            self.scroll_to(top)
        } else if top + ROW > self.scrolled + height {
            self.scroll_to(top + ROW - height)
        } else {
            Task::none()
        }
    }

    fn scroll_to(&self, y: f32) -> Task<Message> {
        operation::scroll_to(LIST, AbsoluteOffset { x: 0.0, y })
    }

    // The list

    pub fn shown_rows(&self) -> impl Iterator<Item = &Row> {
        self.shown.iter().map(|i| &self.rows[*i])
    }

    pub fn picked_rows(&self) -> impl Iterator<Item = &Row> {
        self.shown_rows().filter(|r| self.picked.contains(&r.key))
    }

    /// Chooses the rows to show, and sorts them.
    fn arrange(&mut self) {
        let wanted = self.search.trim().to_lowercase();
        let rows = &self.rows;
        self.shown = (0..rows.len())
            .filter(|i| wanted.is_empty() || rows[*i].key.name.to_lowercase().contains(&wanted))
            .collect();
        self.shown
            .sort_by(|a, b| compare_rows(&rows[*a], &rows[*b], self.order, self.is_reversed));
        self.hovered = None;
        // Nobody should delete what they do not see.
        let shown: HashSet<_> = self.shown_rows().map(|r| &r.key).cloned().collect();
        self.picked.retain(|k| shown.contains(k));
    }

    fn pick(&mut self, i: usize, is_added: bool, is_range: bool) {
        self.renaming = None;
        let Some(key) = self.shown.get(i).map(|i| self.rows[*i].key.clone()) else {
            return;
        };
        let anchor = self
            .anchor
            .as_ref()
            .and_then(|a| self.shown_rows().position(|r| r.key == *a));
        match anchor {
            Some(a) if is_range => {
                let range = a.min(i)..=a.max(i);
                let keys = self.shown[range].iter().map(|i| self.rows[*i].key.clone());
                self.picked = keys.collect();
            }
            _ if is_added => {
                if !self.picked.remove(&key) {
                    self.picked.insert(key.clone());
                }
                self.anchor = Some(key.clone());
            }
            _ => {
                self.picked = [key.clone()].into();
                self.anchor = Some(key.clone());
            }
        }
        self.cursor = Some(key);
    }

    fn pick_none(&mut self) {
        self.renaming = None;
        self.picked.clear();
        (self.anchor, self.cursor) = (None, None);
    }

    fn enter(&mut self, i: usize) -> Task<Message> {
        if self.renaming.is_some() {
            return Task::none();
        }
        let Some(row) = self.shown.get(i).map(|i| self.rows[*i].clone()) else {
            return Task::none();
        };
        let name = row.key.name.clone();
        match &self.place {
            Place::Folder(folder) => {
                let path = folder.join(&name);
                if row.key.is_dir {
                    self.visit(Place::Folder(path), Step::New)
                } else if row.is_archive() {
                    self.visit(Place::archive(path), Step::New)
                } else {
                    launch(path)
                }
            }
            Place::Archive { path, inner, outer } if row.key.is_dir => {
                let mut inner = inner.clone();
                inner.push(name);
                let place = Place::Archive {
                    path: path.clone(),
                    inner,
                    outer: outer.clone(),
                };
                self.visit(place, Step::New)
            }
            Place::Archive { .. } => self.open_from_archive(name),
        }
    }

    // Going somewhere

    fn go_to_path(&mut self, path: PathBuf) -> Task<Message> {
        let place = if path.is_dir() {
            Place::Folder(path)
        } else if is_archive_name(&path) {
            Place::archive(path)
        } else {
            Place::Folder(path.parent().unwrap_or(&path).to_owned())
        };
        self.visit(place, Step::New)
    }

    fn visit(&mut self, place: Place, step: Step) -> Task<Message> {
        self.pursue(Goal::Visit(place, step))
    }

    fn refresh(&mut self) -> Task<Message> {
        if self.goal.is_some() || self.small.is_some() {
            return Task::none();
        }
        self.visit(self.place.clone(), Step::Refresh)
    }

    fn pursue(&mut self, goal: Goal) -> Task<Message> {
        self.goal = Some(goal);
        self.revealed = None;
        self.dialog = None;
        self.trying = None;
        self.advance()
    }

    /// The name of the archive that is being opened now, if this takes a while.
    pub fn is_opening(&self) -> Option<String> {
        if self.dialog.is_some() {
            return None;
        }
        let path = match self.goal.as_ref()? {
            Goal::Visit(Place::Archive { path, .. }, Step::New | Step::Back | Step::Forward) => {
                path
            }
            Goal::Use { left, .. } => left.last()?,
            Goal::Open { archive, .. } => archive,
            _ => return None,
        };
        Some(path.file_name()?.to_string_lossy().into_owned())
    }

    fn password_for(&self, path: &Path) -> Option<Password> {
        (self.trying.clone()).or_else(|| self.passwords.get(path).cloned())
    }

    /// Does the next thing for the current goal.
    fn advance(&mut self) -> Task<Message> {
        self.turn += 1;
        let turn = self.turn;
        let insists = std::mem::take(&mut self.insists);
        let known = |path: &Path| {
            let mut all = self.archive.iter().chain(&self.kept);
            all.find(|a| a.path == path).cloned()
        };
        match &self.goal {
            None => Task::none(),
            Some(Goal::Visit(place, _)) => {
                let place = place.clone();
                let (archive, password) = match &place {
                    Place::Archive { path, .. } => (known(path), self.password_for(path)),
                    Place::Folder(_) => (None, None),
                };
                in_background(
                    move || load(place, archive, password),
                    move |r| Message::Loaded(turn, r),
                )
            }
            Some(Goal::Use {
                work,
                left,
                ready,
                part,
                target,
                is_many,
            }) => {
                if let Some(path) = left.last().cloned() {
                    let archive = known(&path);
                    let password = self.password_for(&path);
                    let (part, target, is_many) = (part.clone(), target.clone(), *is_many);
                    let open = move || {
                        let part = |a: &Archive| extraction(a, part.as_ref(), &target, is_many).1;
                        Archive::open_for(&path, archive, password.as_ref(), part, insists)
                    };
                    return in_background(open, move |r| Message::Opened(turn, r));
                }
                if *work != Work::Extract {
                    return self.start_jobs(Existing::Fail);
                }
                let plan: Vec<_> = ready
                    .iter()
                    .map(|a| {
                        let (to, part) = extraction(a, part.as_ref(), target, *is_many);
                        (a.clone(), to, part)
                    })
                    .collect();
                let count = move || {
                    let mut need = Need {
                        existing: 0,
                        size: 0,
                        free: plan.first().and_then(|(_, to, _)| disk::space_for(to)),
                    };
                    for (archive, to, part) in &plan {
                        need.existing += archive.count_existing(to, part);
                        need.size = need.size.saturating_add(archive.size_of(part));
                    }
                    Ok(need)
                };
                in_background(count, move |r| Message::Counted(turn, r))
            }
            Some(Goal::Open {
                archive: path,
                inner,
                name,
                ..
            }) => {
                let (path, part) = (path.clone(), Part::file(inner.clone(), name));
                let archive = known(&path);
                let password = self.password_for(&path);
                let open = move || {
                    let part = |_: &Archive| part.clone();
                    Archive::open_for(&path, archive, password.as_ref(), part, insists)
                };
                in_background(open, move |r| Message::Opened(turn, r))
            }
        }
    }

    /// Keeps an archive that was opened, and the password that was right.
    fn keep(&mut self, archive: &Arc<Archive>) {
        if archive.has_password
            && let Some(password) = self.trying.take()
        {
            self.passwords.insert(archive.path.clone(), password);
        }
        self.trying = None;
        // This one may have a password that the other one did not have.
        if let Some(here) = &mut self.archive
            && here.path == archive.path
            && here.stamp == archive.stamp
        {
            *here = archive.clone();
        }
        self.kept.retain(|a| a.path != archive.path);
        self.kept.push(archive.clone());
        if self.kept.len() > KEPT {
            self.kept.remove(0);
        }
    }

    /// An archive could not be opened. Perhaps it needs a password.
    fn refused(&mut self, path: PathBuf, verb: &'static str, error: Error) -> Task<Message> {
        self.trying = None;
        match error {
            e if e.is_about_password() => {
                self.passwords.remove(&path);
                if let Some(Dialog::Password {
                    refusal,
                    is_checking,
                    ..
                }) = &mut self.dialog
                {
                    *refusal = Some(e).filter(|e| *e != Error::PasswordNeeded);
                    *is_checking = false;
                } else {
                    self.dialog = Some(Dialog::Password {
                        path,
                        verb,
                        secret: String::new(),
                        is_shown: false,
                        refusal: None,
                        is_checking: false,
                    });
                }
                operation::focus(SECRET)
            }
            Error::TooNew if self.small.is_none() => {
                let name = path.file_name().unwrap_or(path.as_os_str());
                self.goal = None;
                self.dialog = Some(Dialog::TooNew(name.to_string_lossy().into_owned()));
                Task::none()
            }
            Error::Damaged(_) | Error::NotAnArchive if is_taf_name(&path) => {
                self.goal = None;
                self.dialog = Some(Dialog::Damaged(path));
                Task::none()
            }
            e => {
                let name = path.file_name().unwrap_or(path.as_os_str());
                self.give_up(&name.to_string_lossy(), &e);
                Task::none()
            }
        }
    }

    fn give_up(&mut self, title: &str, error: &Error) {
        self.goal = None;
        self.notice(title, error.to_string());
    }

    fn notice(&mut self, title: &str, text: String) {
        self.dialog = Some(Dialog::Notice {
            title: title.into(),
            text,
            lines: Vec::new(),
        });
    }

    fn loaded(&mut self, result: Result<Loaded>) -> Task<Message> {
        let Some(Goal::Visit(place, step)) = &self.goal else {
            return Task::none();
        };
        let step = *step;
        let loaded = match result {
            Ok(l) => l,
            Err(_) if step == Step::Refresh && !place.folder().is_dir() => {
                // The folder is gone, so show the next one that is still there.
                let up = place.folder().ancestors().find(|p| p.is_dir());
                let Some(up) = up.map(Path::to_owned) else {
                    self.goal = None;
                    return Task::none();
                };
                return self.visit(Place::Folder(up), Step::New);
            }
            Err(e) => {
                let path = match place {
                    Place::Folder(path) | Place::Archive { path, .. } => path.clone(),
                };
                return self.refused(path, "Open", e);
            }
        };
        if matches!(self.dialog, Some(Dialog::Password { .. })) {
            self.dialog = None;
        }
        if let Some(archive) = &loaded.archive {
            self.keep(archive);
            // An archive with a single folder opens at what is in it.
            if step == Step::New
                && let Place::Archive { path, inner, outer } = &loaded.place
                && inner.is_empty()
                && !self.is_inside(path)
                && let Some(top) = &archive.top
            {
                let place = Place::Archive {
                    path: path.clone(),
                    inner: vec![top.clone()],
                    outer: outer.clone(),
                };
                return self.visit(place, Step::New);
            }
        }
        self.goal = None;
        self.show(loaded, step)
    }

    fn is_inside(&self, archive: &Path) -> bool {
        matches!(&self.place, Place::Archive { path, .. } if path == archive)
    }

    fn show(&mut self, loaded: Loaded, step: Step) -> Task<Message> {
        let old = std::mem::replace(&mut self.place, loaded.place);
        let is_same = old == self.place;
        self.archive = loaded.archive;
        self.rows = loaded.rows;
        self.free = loaded.free;
        if !is_same {
            match step {
                // There is no way back to before the start.
                Step::New if !self.has_started => {}
                Step::New => {
                    self.past.push(old.clone());
                    self.future.clear();
                    if self.past.len() > HISTORY {
                        self.past.remove(0);
                    }
                }
                Step::Back => {
                    self.past.pop();
                    self.future.push(old.clone());
                }
                Step::Forward => {
                    self.future.pop();
                    self.past.push(old.clone());
                }
                Step::Refresh => {}
            }
            self.search.clear();
            self.own_target = None;
            self.pick_none();
            // Someone who goes up can see where they were.
            if old.up().as_ref() == Some(&self.place) {
                let key = old.key();
                self.picked = [key.clone()].into();
                (self.anchor, self.cursor) = (Some(key.clone()), Some(key));
            }
        }
        self.has_started = true;
        self.arrange();
        self.mark_damage();
        let revealed = self.revealed.take();
        let revealed = revealed.filter(|k| self.shown_rows().any(|r| r.key == *k));
        if let Some(key) = &revealed {
            self.picked = [key.clone()].into();
            (self.anchor, self.cursor) = (revealed.clone(), revealed.clone());
        }
        if is_same {
            let at = revealed.and_then(|k| self.shown_rows().position(|r| r.key == k));
            return at.map_or_else(Task::none, |i| self.scroll_to_row(i));
        }
        self.scrolled = 0.0;
        self.list_height = None;
        let at = self.shown_rows().position(|r| self.picked.contains(&r.key));
        // The list can still be at another place from before.
        self.scroll_to(0.0)
            .chain(at.map_or_else(Task::none, |i| self.scroll_to_row(i)))
    }

    /// Finds the damage that a test found in what is shown.
    fn mark_damage(&mut self) {
        self.damaged.clear();
        self.damaged_spans.clear();
        let (Some(archive), Place::Archive { inner, .. }) = (&self.archive, &self.place) else {
            return;
        };
        let Some(damage) = self.damage.get(&(archive.path.clone(), archive.stamp)) else {
            return;
        };
        let paths = &damage.paths;
        let here = Part::new(inner.clone(), None);
        for path in paths {
            if let Some(path) = here.inside(path) {
                let mut parts = parts(&path);
                self.damaged.extend(parts.next().map(|name| Key {
                    name: name.to_owned(),
                    is_dir: parts.next().is_some(),
                }));
            }
        }
        let paths: HashSet<_> = paths.iter().map(String::as_str).collect();
        let mut start = 0;
        archive.each(|e| {
            let size = if e.is_dir { 0 } else { e.size.unwrap_or(0) };
            if paths.contains(e.path) {
                self.damaged_spans.push((start, start + size));
            }
            start += size;
        });
    }

    /// What is wrong with the archive that is shown.
    pub fn damage(&self) -> Option<&Damage> {
        let archive = self.archive.as_ref()?;
        self.damage.get(&(archive.path.clone(), archive.stamp))
    }

    /// Whether something is done with the archive that is shown right now.
    pub fn is_doing(&self, work: Work) -> bool {
        let archive = self.archive.as_ref();
        archive.is_some_and(|a| self.is_doing_with(work, &a.path))
    }

    fn is_doing_with(&self, work: Work, path: &Path) -> bool {
        let mut jobs = self.jobs.iter().filter(|j| j.is_running());
        jobs.any(|j| j.work == work && j.archive == path)
    }

    // What the buttons do

    pub fn can_go_back(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn can_go_up(&self) -> bool {
        self.place.up().is_some()
    }

    /// Whether the selection can be extracted, or the archive that is shown.
    pub fn can_extract(&self) -> bool {
        if self.place.is_archive() {
            return true;
        }
        let mut picked = self.picked_rows().peekable();
        picked.peek().is_some() && picked.all(Row::is_archive)
    }

    pub fn can_add(&self) -> bool {
        !self.place.is_archive() && !self.picked.is_empty()
    }

    // Archives cannot be changed yet.
    pub fn can_rename(&self) -> bool {
        !self.place.is_archive() && self.picked.len() == 1
    }

    pub fn can_delete(&self) -> bool {
        !self.place.is_archive() && !self.picked.is_empty()
    }

    /// Whether the archive that is shown could have recovery data, but has none.
    pub fn can_protect(&self) -> bool {
        // An archive in another one is only here for a while.
        let is_on_disk = matches!(self.place, Place::Archive { outer: None, .. });
        let is_without = |a: &Arc<Archive>| a.format == Format::Taf && !a.has_recovery;
        is_on_disk
            && self.archive.as_ref().is_some_and(is_without)
            && self.damage().is_none()
            && !self.is_doing(Work::Protect)
    }

    /// Whether a repaired copy can be made of the archive that is shown, and is of use.
    pub fn can_repair(&self) -> bool {
        let is_on_disk = matches!(self.place, Place::Archive { outer: None, .. });
        let is_of_use = |d: &Damage| {
            matches!(d.chance, Chance::Some | Chance::All)
                && d.repaired.as_ref().is_none_or(|r| !r.copy.exists())
        };
        is_on_disk && self.damage().is_some_and(is_of_use) && !self.is_doing(Work::Repair)
    }

    /// Where files are extracted to.
    pub fn target(&self) -> String {
        if let Some(own) = &self.own_target {
            return own.clone();
        }
        let folder = self.place.folder();
        let name = match &self.place {
            Place::Archive { path, .. } => {
                path.file_name().map(|n| n.to_string_lossy().into_owned())
            }
            Place::Folder(_) => {
                let mut picked = self.picked_rows();
                let first = picked.next().map(|r| r.key.name.clone());
                first.filter(|_| picked.next().is_none())
            }
        };
        let path = match name {
            Some(name) => folder.join(stem(&name)),
            None => folder.to_owned(),
        };
        path.to_string_lossy().into_owned()
    }

    /// What is selected, in the order of the list.
    pub fn sources(&self) -> Vec<PathBuf> {
        let mut paths = self.picked_paths();
        paths.reverse();
        paths
    }

    fn picked_paths(&self) -> Vec<PathBuf> {
        let folder = self.place.folder();
        let mut paths: Vec<_> = self
            .picked_rows()
            .map(|r| folder.join(&r.key.name))
            .collect();
        // They are taken from the end.
        paths.reverse();
        paths
    }

    fn extract(&mut self) -> Task<Message> {
        let target = self.target();
        if !self.can_extract() || target.trim().is_empty() {
            return Task::none();
        }
        // A folder without a path is meant to be here, and not where the program was started.
        let target = self.place.folder().join(target.trim());
        let goal = match (&self.place, &self.archive) {
            (Place::Archive { inner, .. }, Some(archive)) => {
                let part = (!self.picked.is_empty())
                    .then(|| Part::new(inner.clone(), Some(self.picked.clone())));
                let wanted = extraction(archive, part.as_ref(), &target, false).1;
                let (left, ready) = left_or_ready(archive, &wanted);
                Goal::Use {
                    work: Work::Extract,
                    left,
                    ready,
                    part,
                    target,
                    is_many: false,
                }
            }
            _ => {
                let left = self.picked_paths();
                Goal::Use {
                    work: Work::Extract,
                    is_many: left.len() > 1,
                    left,
                    ready: Vec::new(),
                    part: None,
                    target,
                }
            }
        };
        self.pursue(goal)
    }

    /// Does everything up to the point where it is known what extracting needs.
    #[cfg(test)]
    pub fn prepare_extract(&mut self, target: PathBuf) {
        self.own_target = Some(target.to_string_lossy().into_owned());
        let _ = self.extract();
    }

    fn test(&mut self) -> Task<Message> {
        if !self.can_extract() {
            return Task::none();
        }
        let (left, ready) = match &self.archive {
            Some(archive) => left_or_ready(archive, &Part::default()),
            None => (self.picked_paths(), Vec::new()),
        };
        self.pursue(Goal::Use {
            work: Work::Test,
            left,
            ready,
            part: Some(Part::default()),
            target: PathBuf::new(),
            is_many: false,
        })
    }

    fn opened(&mut self, result: Result<Arc<Archive>>) -> Task<Message> {
        let (work, left, ready) = match &mut self.goal {
            Some(Goal::Use {
                work, left, ready, ..
            }) => (work, left, ready),
            Some(Goal::Open { archive, .. }) => {
                let path = archive.clone();
                return match result {
                    Ok(archive) => {
                        self.keep(&archive);
                        self.dialog = None;
                        match self.goal.take() {
                            Some(Goal::Open {
                                inner, name, outer, ..
                            }) => self.unpack(archive, inner, name, outer),
                            _ => Task::none(),
                        }
                    }
                    Err(e) => self.refused(path, "Open", e),
                };
            }
            _ => return Task::none(),
        };
        match result {
            Ok(archive) => {
                left.pop();
                // Someone may have picked all parts of an archive that is split.
                left.retain(|p| !archive.volumes.contains(p));
                ready.push(archive.clone());
                if matches!(self.dialog, Some(Dialog::Password { .. })) {
                    self.dialog = None;
                }
                self.keep(&archive);
                self.advance()
            }
            Err(e) => {
                let verb = if *work == Work::Test {
                    "Test"
                } else {
                    "Extract"
                };
                let path = left.last().cloned().unwrap_or_default();
                self.refused(path, verb, e)
            }
        }
    }

    fn start_jobs(&mut self, existing: Existing) -> Task<Message> {
        let Some(Goal::Use {
            work,
            ready,
            part,
            target,
            is_many,
            ..
        }) = self.goal.take()
        else {
            return Task::none();
        };
        let tasks: Vec<_> = ready
            .iter()
            .map(|archive| {
                let (id, stop, progress) = self.add_job(work, &archive.path, None);
                if work == Work::Test {
                    let archive = archive.clone();
                    return in_background(
                        move || repair::test(&archive, &stop, &progress),
                        move |r| Message::Tested(id, r),
                    );
                }
                let (to, part) = extraction(archive, part.as_ref(), &target, is_many);
                let archive = archive.clone();
                let run = move || archive.extract(&to, &part, existing, &stop, &progress);
                in_background(run, move |r| Message::Worked(id, r))
            })
            .collect();
        Task::batch(tasks)
    }

    fn add_job(
        &mut self,
        work: Work,
        archive: &Path,
        name: Option<String>,
    ) -> (u64, Stop, Arc<Progress>) {
        self.next_job += 1;
        let (stop, progress) = (Stop::default(), Arc::<Progress>::default());
        self.jobs.push(Job {
            id: self.next_job,
            work,
            name: name.unwrap_or_else(|| {
                let name = archive.file_name().unwrap_or_default();
                name.to_string_lossy().into_owned()
            }),
            archive: archive.to_owned(),
            stop: stop.clone(),
            progress: progress.clone(),
            started: Instant::now(),
            state: State::Running,
        });
        (self.next_job, stop, progress)
    }

    /// Whether nothing is in the way of showing the current place again.
    fn is_idle(&self) -> bool {
        self.dialog.is_none() && self.renaming.is_none() && self.closing.is_none()
    }

    /// Notes how a task ended.
    fn finish(&mut self, id: u64, result: Result<Vec<Problem>>) -> Task<Message> {
        let Some(job) = self.jobs.iter_mut().find(|j| j.id == id) else {
            return Task::none();
        };
        let is_refused = match &result {
            Ok(problems) => problems.iter().any(|p| p.is_locked),
            Err(e) => e.is_about_password(),
        };
        let path = is_refused.then(|| job.archive.clone());
        job.state = match result {
            _ if job.stop.is_stopped() => State::Stopped,
            Ok(problems) => State::Done(problems),
            Err(e) => State::Failed(e),
        };
        if let Some(path) = path {
            self.forget_password(&path);
        }
        self.close_if_ready()
    }

    /// Asks for the password again the next time. Not every format says at once that it is wrong,
    /// and the files of an archive can have different ones.
    fn forget_password(&mut self, path: &Path) {
        self.passwords.remove(path);
        for archive in self.archive.iter().chain(&self.kept) {
            if archive.path == path {
                archive.refuse();
            }
        }
    }

    fn worked(&mut self, id: u64, result: Result<Vec<Problem>>) -> Task<Message> {
        let task = self.finish(id, result);
        let job = self.jobs.iter().find(|j| j.id == id);
        if job.is_some_and(|j| j.work == Work::Protect) {
            self.learn_damage(id, Chance::Missing);
        }
        if self.is_idle() {
            return Task::batch([task, self.refresh()]);
        }
        task
    }

    fn tested(&mut self, id: u64, result: Result<Tested>) -> Task<Message> {
        let (result, chance) = match result {
            Ok(tested) => (Ok(tested.problems), tested.chance),
            Err(e) => (Err(e), Chance::Missing),
        };
        let mut task = self.finish(id, result);
        self.learn_damage(id, chance);
        if self.is_idle() {
            task = Task::batch([task, self.refresh()]);
        }
        task
    }

    /// Remembers what a task found to be damaged, or that nothing is.
    fn learn_damage(&mut self, id: u64, chance: Chance) {
        let Some(job) = self.jobs.iter().find(|j| j.id == id) else {
            return;
        };
        let (State::Done(problems), Ok(stamp)) = (&job.state, Stamp::of(&job.archive)) else {
            return;
        };
        let key = (job.archive.clone(), stamp);
        let repaired = self.damage.remove(&key).and_then(|d| d.repaired);
        if let Some(damage) = Damage::of(problems, chance) {
            self.damage.insert(key, Damage { repaired, ..damage });
        }
        self.mark_damage();
    }

    fn protect(&mut self) -> Task<Message> {
        let Some(archive) = self.archive.clone().filter(|_| self.can_protect()) else {
            return Task::none();
        };
        let (id, stop, progress) = self.add_job(Work::Protect, &archive.path, None);
        in_background(
            move || repair::protect(&archive, &stop, &progress),
            move |r| Message::Worked(id, r),
        )
    }

    fn repair(&mut self, path: PathBuf) -> Task<Message> {
        self.dialog = None;
        if self.is_doing_with(Work::Repair, &path) {
            return Task::none();
        }
        let password = self.passwords.get(&path).cloned();
        let (id, stop, progress) = self.add_job(Work::Repair, &path, None);
        in_background(
            move || repair::repair(&path, password.as_ref(), &stop, &progress),
            move |r| Message::Repaired(id, r),
        )
    }

    fn repaired(&mut self, id: u64, result: Result<Repaired>) -> Task<Message> {
        let (result, repaired) = match result {
            Ok(repaired) => (Ok(repaired.problems.clone()), Some(repaired)),
            Err(e) => (Err(e), None),
        };
        let task = self.finish(id, result);
        let job = self.jobs.iter().find(|j| j.id == id);
        let (Some(repaired), Some(job)) = (repaired, job) else {
            return task;
        };
        let path = job.archive.clone();
        if let Some(password) = self.passwords.get(&path).cloned() {
            self.passwords.insert(repaired.copy.clone(), password);
        }
        // Everything that could be repaired in the copy is repaired.
        if let Some(damage) = Damage::of(&repaired.problems, Chance::Nothing)
            && let Ok(stamp) = Stamp::of(&repaired.copy)
        {
            self.damage.insert((repaired.copy.clone(), stamp), damage);
        }
        let copy = repaired.copy.clone();
        if let Ok(stamp) = Stamp::of(&path)
            && let Some(damage) = self.damage.get_mut(&(path, stamp))
        {
            damage.repaired = Some(repaired);
        }
        if !self.is_idle() || self.goal.is_some() {
            return task;
        }
        // In a folder, the copy is what people wait for.
        let is_here = matches!(&self.place, Place::Folder(f) if copy.parent() == Some(f));
        let refresh = self.refresh();
        if is_here {
            self.revealed = Some(Place::archive(copy).key());
        }
        Task::batch([task, refresh])
    }

    /// Unpacks a file to a temporary folder, and opens it from there.
    fn open_from_archive(&mut self, name: String) -> Task<Message> {
        let (Some(archive), Place::Archive { inner, .. }) = (self.archive.clone(), &self.place)
        else {
            return Task::none();
        };
        let (inner, outer) = (inner.clone(), self.place.clone());
        if archive.refusal(&Part::file(inner.clone(), &name)).is_some() {
            return self.pursue(Goal::Open {
                archive: archive.path.clone(),
                inner,
                name,
                outer,
            });
        }
        self.unpack(archive, inner, name, outer)
    }

    fn unpack(
        &mut self,
        archive: Arc<Archive>,
        inner: Vec<String>,
        name: String,
        outer: Place,
    ) -> Task<Message> {
        let temp = match &self.temp {
            Some(t) => t,
            None => match tempfile::Builder::new().prefix("tracer-zip-").tempdir() {
                Ok(t) => self.temp.insert(t),
                Err(e) => {
                    self.notice("Cannot open", e.to_string());
                    return Task::none();
                }
            },
        };
        // Each file has its own folder, because another program can still use an older one.
        let folder = temp.path().join((self.next_job + 1).to_string());
        let (id, stop, progress) = self.add_job(Work::Open, &archive.path, Some(name.clone()));
        in_background(
            move || archive.extract_one(&folder, &inner, &name, &stop, &progress),
            move |r| Message::Unpacked(id, outer, r),
        )
    }

    fn unpacked(&mut self, id: u64, outer: Place, result: Result<PathBuf>) -> Task<Message> {
        let Some(at) = self.jobs.iter().position(|j| j.id == id) else {
            return Task::none();
        };
        if self.jobs[at].stop.is_stopped() {
            self.jobs[at].state = State::Stopped;
            return self.close_if_ready();
        }
        match result {
            Ok(path) => {
                self.jobs.remove(at);
                if is_archive_name(&path) {
                    let place = Place::Archive {
                        path,
                        inner: Vec::new(),
                        outer: Some(Box::new(outer)),
                    };
                    self.visit(place, Step::New)
                } else {
                    self.note_opened(path.clone(), &outer);
                    launch(path)
                }
            }
            Err(e) => {
                if e.is_about_password() {
                    let path = self.jobs[at].archive.clone();
                    self.forget_password(&path);
                }
                self.jobs[at].state = State::Failed(e);
                Task::none()
            }
        }
    }

    // Dialogs

    fn confirm(&mut self) -> Task<Message> {
        match &mut self.dialog {
            Some(Dialog::Password {
                secret,
                refusal,
                is_checking,
                ..
            }) => {
                if secret.is_empty() || *is_checking {
                    return Task::none();
                }
                *is_checking = true;
                self.insists = insists(refusal);
                self.trying = Some(Password::from(&secret[..]));
                self.advance()
            }
            Some(Dialog::Delete(keys)) => {
                let folder = self.place.folder();
                let paths: Vec<_> = keys.iter().map(|k| folder.join(&k.name)).collect();
                self.dialog = None;
                in_background(
                    move || disk::delete(&paths).map_err(Error::Other),
                    Message::Deleted,
                )
            }
            Some(Dialog::Damaged(path)) => {
                let path = path.clone();
                self.repair(path)
            }
            Some(Dialog::Notice { .. } | Dialog::About) => {
                self.dialog = None;
                Task::none()
            }
            // These have no answer that is right for everyone.
            Some(
                Dialog::Existing(_)
                | Dialog::Space { .. }
                | Dialog::Edited { .. }
                | Dialog::TooNew(_)
                | Dialog::News,
            )
            | None => Task::none(),
        }
    }

    /// Remembers a file that another program opens now, to see later whether it was changed.
    pub fn note_opened(&mut self, path: PathBuf, outer: &Place) {
        if let Ok(stamp) = Stamp::of(&path) {
            let home = outer.folder().to_owned();
            self.opened.push(Opened { path, stamp, home });
        }
    }

    /// Asks about what is in the way of extracting, or starts it.
    pub fn counted(&mut self, need: Need) -> Task<Message> {
        match need.free {
            Some(free) if free < need.size => {
                self.dialog = Some(Dialog::Space {
                    needed: need.size,
                    free,
                    existing: need.existing,
                });
                Task::none()
            }
            _ => self.ask_about_existing(need.existing),
        }
    }

    fn ask_about_existing(&mut self, count: u64) -> Task<Message> {
        if count == 0 {
            return self.start_jobs(Existing::KeepBoth);
        }
        self.dialog = Some(Dialog::Existing(count));
        Task::none()
    }

    /// Asks what to do with files that were opened from an archive and changed, because they are
    /// deleted when the window closes. Returns whether there are any.
    pub fn ask_about_edits(&mut self, closes: bool) -> bool {
        let is_saving = matches!(
            self.dialog,
            Some(Dialog::Edited {
                is_saving: true,
                ..
            })
        );
        if is_saving {
            return true;
        }
        let edited = self.opened.iter().filter(|o| o.is_edited());
        let names = edited.map(|o| o.path.file_name().unwrap_or_default());
        let names: Vec<_> = names.map(|n| n.to_string_lossy().into_owned()).collect();
        if names.is_empty() {
            return false;
        }
        self.cancel();
        self.dialog = Some(Dialog::Edited {
            names,
            closes,
            is_saving: false,
        });
        true
    }

    fn save_edits(&mut self) -> Task<Message> {
        let Some(Dialog::Edited { is_saving, .. }) = &mut self.dialog else {
            return Task::none();
        };
        if std::mem::replace(is_saving, true) {
            return Task::none();
        }
        let edited = self.opened.iter().filter(|o| o.is_edited());
        let files: Vec<_> = edited.map(|o| (o.path.clone(), o.home.clone())).collect();
        in_background(
            move || {
                let mut saved = Vec::new();
                for (file, home) in files {
                    // It can change once more while it is copied.
                    let stamp = Stamp::of(&file);
                    match stamp.and_then(|s| disk::save_copy(&file, &home).map(|_| s)) {
                        Ok(stamp) => saved.push((file, stamp)),
                        Err(e) => {
                            let name = file.file_name().unwrap_or_default().to_string_lossy();
                            let error = Error::Other(format!("{name}: {e}"));
                            return Ok((saved, Some(error)));
                        }
                    }
                }
                Ok((saved, None))
            },
            |result| match result {
                Ok((saved, error)) => Message::EditsSaved(saved, error),
                Err(e) => Message::EditsSaved(Vec::new(), Some(e)),
            },
        )
    }

    /// Closes the window, if that is why someone was asked about their changes.
    fn go_on_after_edits(&mut self) -> Task<Message> {
        match self.dialog.take() {
            Some(Dialog::Edited { closes: true, .. }) => self.handle(Message::Close),
            _ => self.refresh(),
        }
    }

    fn cancel(&mut self) {
        self.dialog = None;
        self.goal = None;
        self.trying = None;
        // What is still on its way comes too late now.
        self.turn += 1;
    }

    fn close_if_ready(&mut self) -> Task<Message> {
        match self.closing {
            Some(since) if since.elapsed() > PATIENCE || !self.jobs.iter().any(Job::is_running) => {
                window::close(self.id)
            }
            _ => Task::none(),
        }
    }
}

/// What to extract of an archive, and where to.
fn extraction(
    archive: &Archive,
    part: Option<&Part>,
    target: &Path,
    is_many: bool,
) -> (PathBuf, Part) {
    let folder = archive.path.parent().unwrap_or(Path::new(""));
    let target = folder.join(target);
    let to = if is_many {
        let name = archive.path.file_name().unwrap_or_default();
        target.join(stem(&name.to_string_lossy()))
    } else {
        target
    };
    // If the archive has everything in one folder, that would only be a folder in a folder.
    let all = || Part::new(archive.top.iter().cloned().collect(), None);
    (to, part.cloned().unwrap_or_else(all))
}

/// Whether an open archive has to be opened once more, because this part needs a password.
fn left_or_ready(archive: &Arc<Archive>, part: &Part) -> (Vec<PathBuf>, Vec<Arc<Archive>>) {
    if archive.refusal(part).is_some() {
        (vec![archive.path.clone()], Vec::new())
    } else {
        (Vec::new(), vec![archive.clone()])
    }
}

fn choose_folder(start: PathBuf) -> Task<Message> {
    Task::perform(
        async move {
            rfd::AsyncFileDialog::new()
                .set_title("Extract to")
                .set_directory(start)
                .pick_folder()
                .await
                .map(|f| f.path().to_owned())
        },
        Message::Browsed,
    )
}

fn is_taf_name(path: &Path) -> bool {
    let end = path.extension().unwrap_or_default();
    end.eq_ignore_ascii_case("taf")
}

fn launch(path: PathBuf) -> Task<Message> {
    in_background(
        move || opener::open(path).map_err(Error::other),
        Message::Launched,
    )
}

fn look_for_drives() -> Task<Message> {
    in_background(
        || Ok(disk::drives()),
        |r| Message::Drives(r.unwrap_or_default()),
    )
}
