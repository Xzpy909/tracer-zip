//! The windows of the program: the file manager, and one for each archive that is made. The
//! menu of Windows also opens small windows that do a single thing.

use crate::app::{self, App, Dialog};
use crate::command::Command;
use crate::create::{self, Create};
use crate::jobs::Job;
use crate::sums::{self, Sums};
use crate::updater::{self, Updater};
use iced::{Element, Subscription, Task, event, window};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Debug)]
pub enum Message {
    /// Something happened to a window.
    Event(window::Id, app::Message),
    Manager(app::Message),
    Create(window::Id, create::Message),
    Small(app::Message),
    Sums(sums::Message),
    Opened,
    Closed(window::Id),
    Tick,
    Update(updater::Message),
}

pub struct Program {
    /// It can be closed while archives are still being made.
    pub manager: Option<App>,
    pub creating: Vec<Create>,
    /// A window for a single task, and one for checksums.
    pub small: Option<App>,
    pub sums: Option<Sums>,
    pub updater: Updater,
}

impl Program {
    pub fn new(command: Command) -> (Self, Task<Message>) {
        let (updater, wait) = Updater::new();
        let mut program = Program {
            manager: None,
            creating: Vec::new(),
            small: None,
            sums: None,
            updater,
        };
        let open = program.start(command);
        (program, Task::batch([open, wait.map(Message::Update)]))
    }

    fn start(&mut self, command: Command) -> Task<Message> {
        match command {
            Command::Browse(start) => {
                // This was only for the first start after an update.
                if start.is_none() {
                    self.updater.take_reopen();
                }
                self.open_manager(start)
            }
            Command::AfterUpdate => {
                let start = self.updater.take_reopen();
                self.open_manager(start)
            }
            Command::Add(paths) => {
                let (id, open) = window::open(create::settings(create::ASKING));
                self.add(open, Create::new(id, paths))
            }
            Command::Pack(format, paths) => {
                let (id, open) = window::open(create::settings(create::WORKING));
                self.add(open, Create::quick(id, paths, format))
            }
            Command::Small(small, paths) => {
                let (id, open) = window::open(create::settings(app::SMALL));
                let (app, task) = App::small(id, small, paths);
                self.small = Some(app);
                Task::batch([open.map(|_| Message::Opened), task.map(Message::Small)])
            }
            Command::Sums(kinds, paths) => {
                let (id, open) = window::open(create::settings(sums::SIZE));
                let (sums, task) = Sums::new(id, kinds, paths);
                self.sums = Some(sums);
                Task::batch([open.map(|_| Message::Opened), task.map(Message::Sums)])
            }
        }
    }

    fn add(
        &mut self,
        open: Task<window::Id>,
        (create, task): (Create, Task<create::Message>),
    ) -> Task<Message> {
        let id = create.id;
        self.creating.push(create);
        Task::batch([
            open.map(|_| Message::Opened),
            task.map(move |m| Message::Create(id, m)),
        ])
    }

    fn open_manager(&mut self, start: Option<PathBuf>) -> Task<Message> {
        let (id, open) = window::open(window::Settings {
            size: crate::SIZE,
            min_size: Some(iced::Size::new(920.0, 480.0)),
            ..crate::window_settings()
        });
        let (app, task) = App::new(id, start);
        self.manager = Some(app);
        Task::batch([open.map(|_| Message::Opened), task.map(Message::Manager)])
    }

    pub fn title(&self, id: window::Id) -> String {
        if let Some(app) = self.small.as_ref().filter(|app| app.id == id) {
            return app.title();
        }
        if let Some(sums) = self.sums.as_ref().filter(|s| s.id == id) {
            return sums.title();
        }
        match (&self.manager, self.creating.iter().find(|c| c.id == id)) {
            (_, Some(create)) => create.title(),
            (Some(app), None) => app.title(),
            (None, None) => "Tracer Zip".into(),
        }
    }

    pub fn view(&self, id: window::Id) -> Element<'_, Message> {
        if let Some(create) = self.creating.iter().find(|c| c.id == id) {
            return create.view().map(move |m| Message::Create(id, m));
        }
        if let Some(app) = self.small.as_ref().filter(|app| app.id == id) {
            return app.small_view(&self.updater).map(Message::Small);
        }
        if let Some(sums) = self.sums.as_ref().filter(|s| s.id == id) {
            return sums.view().map(Message::Sums);
        }
        match &self.manager {
            Some(app) if app.id == id => app.view(&self.updater).map(Message::Manager),
            _ => iced::widget::space().into(),
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let events = event::listen_with(|event, status, id| {
            if let iced::Event::Window(window::Event::Closed) = event {
                return Some(Message::Closed(id));
            }
            app::event(event, status).map(|m| Message::Event(id, m))
        });
        let is_busy = self.manager.as_ref().is_some_and(App::is_busy)
            || self.creating.iter().any(Create::is_busy)
            || self.small.as_ref().is_some_and(App::is_busy)
            || self.sums.as_ref().is_some_and(Sums::is_busy)
            || self.updater.is_downloading();
        let ticks = if is_busy {
            iced::time::every(Duration::from_millis(200)).map(|_| Message::Tick)
        } else {
            Subscription::none()
        };
        // The program can be open for days.
        let hours = iced::time::every(Duration::from_secs(3600))
            .map(|_| Message::Update(updater::Message::Due));
        Subscription::batch([events, ticks, hours])
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.handle(message);
        self.updater.has_to_wait = self.is_working();
        task
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Event(id, message) => {
                if let Some(create) = self.creating.iter_mut().find(|c| c.id == id) {
                    let task = create.event(message);
                    return task.map(move |m| Message::Create(id, m));
                }
                if self.manager.as_ref().is_some_and(|app| app.id == id) {
                    return self.manage(message);
                }
                if self.small.as_ref().is_some_and(|app| app.id == id) {
                    return self.handle(Message::Small(message));
                }
                if let Some(sums) = self.sums.as_mut().filter(|s| s.id == id) {
                    return sums.event(message).map(Message::Sums);
                }
            }
            Message::Small(message) => {
                let app = self.small.as_mut();
                return app.map_or_else(Task::none, |a| a.update(message).map(Message::Small));
            }
            Message::Sums(message) => {
                let sums = self.sums.as_mut();
                return sums.map_or_else(Task::none, |s| s.update(message).map(Message::Sums));
            }
            Message::Manager(message) => return self.manage(message),
            Message::Create(id, message) => {
                let other = match &message {
                    create::Message::Show(path) => {
                        self.bring_manager(app::Message::Reveal(path.clone()))
                    }
                    create::Message::Open(path) => {
                        let place = app::Place::archive(path.clone());
                        self.bring_manager(app::Message::Go(place))
                    }
                    // The new archive should be in the list.
                    create::Message::Done(_) => match &self.manager {
                        Some(_) => self.manage(app::Message::Focused),
                        None => Task::none(),
                    },
                    _ => Task::none(),
                };
                let create = self.creating.iter_mut().find(|c| c.id == id);
                let task = create.map_or_else(Task::none, |c| c.update(message));
                return Task::batch([other, task.map(move |m| Message::Create(id, m))]);
            }
            Message::Opened => {}
            Message::Update(message) => return self.renew(message),
            Message::Closed(id) => {
                self.creating.retain(|c| c.id != id);
                self.manager = self.manager.take().filter(|app| app.id != id);
                self.small = self.small.take().filter(|app| app.id != id);
                self.sums = self.sums.take().filter(|s| s.id != id);
                let is_empty = self.manager.is_none() && self.creating.is_empty();
                if is_empty && self.small.is_none() && self.sums.is_none() {
                    self.updater.install_at_the_end();
                    return iced::exit();
                }
            }
            Message::Tick => {
                let mut tasks = vec![match &self.manager {
                    Some(_) => self.manage(app::Message::Tick),
                    None => Task::none(),
                }];
                if let Some(app) = &mut self.small {
                    tasks.push(app.update(app::Message::Tick).map(Message::Small));
                }
                for create in &mut self.creating {
                    let id = create.id;
                    let task = create.update(create::Message::Tick);
                    tasks.push(task.map(move |m| Message::Create(id, m)));
                }
                return Task::batch(tasks);
            }
        }
        Task::none()
    }

    fn manage(&mut self, message: app::Message) -> Task<Message> {
        let Some(app) = &mut self.manager else {
            return Task::none();
        };
        if matches!(message, app::Message::Add) && app.can_add() {
            let sources = app.sources();
            let (id, open) = window::open(create::settings(create::ASKING));
            return self.add(open, Create::new(id, sources));
        }
        if let app::Message::Update(message) = message {
            return self.renew(message);
        }
        app.update(message).map(Message::Manager)
    }

    /// Whether something would be lost if the program ended now.
    fn is_working(&self) -> bool {
        let apps = self.manager.iter().chain(&self.small);
        let jobs = apps.flat_map(|app| &app.jobs);
        !self.creating.is_empty() || self.sums.is_some() || jobs.into_iter().any(Job::is_running)
    }

    /// Everything about updates.
    fn renew(&mut self, message: updater::Message) -> Task<Message> {
        use updater::Message as M;
        let dialog = self.manager.as_mut().map(|app| &mut app.dialog);
        match (&message, dialog) {
            (M::Go, _) if self.updater.is_ready() => {
                let is_asking = |app: &mut App| app.ask_about_edits(false);
                if !self.is_working() && self.manager.as_mut().is_some_and(is_asking) {
                    return Task::none();
                }
                let here = self.manager.as_ref();
                let here = here.map(|app| app.place.folder().to_owned());
                if !self.is_working() && self.updater.install_now(here) {
                    return iced::exit();
                }
                return Task::none();
            }
            (M::News, Some(dialog)) => *dialog = Some(Dialog::News),
            (M::About, Some(dialog)) => *dialog = Some(Dialog::About),
            (M::Go | M::Later | M::Skip, Some(dialog)) => {
                dialog.take_if(|d| matches!(d, Dialog::News));
            }
            _ => {}
        }
        let is_answer = matches!(message, M::Looked(_));
        let task = self.updater.update(message);
        // Someone is waiting for this.
        if is_answer
            && self.updater.has_new()
            && let Some(app) = &mut self.manager
            && matches!(app.dialog, Some(Dialog::TooNew(_) | Dialog::About))
        {
            app.dialog = Some(Dialog::News);
        }
        task.map(Message::Update)
    }

    /// Shows the file manager, and tells it something.
    fn bring_manager(&mut self, message: app::Message) -> Task<Message> {
        let open = match &self.manager {
            Some(app) => window::gain_focus(app.id),
            None => self.open_manager(None),
        };
        // This comes after the start, which is for another folder.
        Task::batch([open, self.manage(message)])
    }
}
