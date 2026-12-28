//! The windows of the program: the file manager, and one for each archive that is made.

use crate::app::{self, App};
use crate::create::{self, Create};
use iced::{Element, Subscription, Task, event, window};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Debug)]
pub enum Message {
    /// Something happened to a window.
    Event(window::Id, app::Message),
    Manager(app::Message),
    Create(window::Id, create::Message),
    Opened,
    Closed(window::Id),
    Tick,
}

pub struct Program {
    /// It can be closed while archives are still being made.
    pub manager: Option<App>,
    pub creating: Vec<Create>,
}

impl Program {
    pub fn new(start: Option<PathBuf>) -> (Self, Task<Message>) {
        let mut program = Program {
            manager: None,
            creating: Vec::new(),
        };
        let task = program.open_manager(start);
        (program, task)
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
        match &self.manager {
            Some(app) if app.id == id => app.view().map(Message::Manager),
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
            || self.creating.iter().any(Create::is_busy);
        let ticks = if is_busy {
            iced::time::every(Duration::from_millis(200)).map(|_| Message::Tick)
        } else {
            Subscription::none()
        };
        Subscription::batch([events, ticks])
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Event(id, message) => {
                if let Some(create) = self.creating.iter_mut().find(|c| c.id == id) {
                    let task = create.event(message);
                    return task.map(move |m| Message::Create(id, m));
                }
                if self.manager.as_ref().is_some_and(|app| app.id == id) {
                    return self.manage(message);
                }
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
            Message::Closed(id) => {
                self.creating.retain(|c| c.id != id);
                self.manager = self.manager.take().filter(|app| app.id != id);
                if self.manager.is_none() && self.creating.is_empty() {
                    return iced::exit();
                }
            }
            Message::Tick => {
                let mut tasks = vec![match &self.manager {
                    Some(_) => self.manage(app::Message::Tick),
                    None => Task::none(),
                }];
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
            let (id, open) = window::open(create::settings());
            let (create, task) = Create::new(id, sources);
            self.creating.push(create);
            return Task::batch([
                open.map(|_| Message::Opened),
                task.map(move |m| Message::Create(id, m)),
            ]);
        }
        app.update(message).map(Message::Manager)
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
