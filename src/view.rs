//! Draws the window.

mod create;
mod dialogs;
mod list;
mod small;
mod sums;
mod update;

use crate::app::{App, Damage, Message, Place, SEARCH};
use crate::archive::Archive;
use crate::cut::cut;
use crate::disk;
use crate::format;
use crate::jobs::{Job, Mood, Work};
use crate::names::archive_ending;
use crate::repair::{self, Chance};
use crate::rows::archive_icon;
use crate::theme::{self, Icon, MONO, SANS, SANS_BOLD, icon};
use crate::updater::Updater;
use iced::widget::{
    Space, button, column, container, mouse_area, progress_bar, row, scrollable, space, stack,
    text, text_input, tooltip,
};
use iced::window::Direction;
use iced::{Center, Color, Element, Fill, Length, mouse};
use std::borrow::Cow;

type Part<'a, M = Message> = Element<'a, M>;

impl App {
    pub fn view<'a>(&'a self, updater: &'a Updater) -> Part<'a> {
        let mut main = column![self.tools(), self.list()].width(Fill);
        if let Some(archive) = &self.archive {
            if let Some(damage) = self.damage() {
                main = main.push(line()).push(self.damage_strip(archive, damage));
            }
            main = main.push(line()).push(self.map(archive));
        }
        let body = row![self.side(updater), upright_line(), main].height(Fill);
        let window = column![self.top(), line(), body, line(), self.foot()];
        let window = container(window)
            .style(theme::fill(theme::BACK))
            .width(Fill)
            .height(Fill);
        stack![
            window,
            self.dialog(updater),
            (!self.is_maximized).then(edges)
        ]
        .into()
    }

    /// The title bar, with the path and the search.
    fn top(&self) -> Part<'_> {
        let go = |i, name, message, is_possible: bool| {
            icon_button(i, name, is_possible.then_some(message))
        };
        let search = container(
            row![
                icon(Icon::Search, 15, theme::MUTED),
                text_input("Search this folder", &self.search)
                    .id(SEARCH)
                    .on_input(Message::Search)
                    .size(13)
                    .padding(0)
                    .style(theme::bare_field),
            ]
            .spacing(7)
            .align_y(Center),
        )
        .style(theme::boxed(theme::FIELD, theme::EDGE, 6.0))
        .padding([0, 9])
        .width(200)
        .center_y(30);
        let bar = row![
            theme::logo(),
            space().width(0),
            go(Icon::Back, "Back", Message::Back, self.can_go_back()),
            go(
                Icon::Forward,
                "Forward",
                Message::Forward,
                self.can_go_forward()
            ),
            go(Icon::Up, "Up", Message::Up, self.can_go_up()),
            space().width(0),
            self.path(),
            space().width(0),
            search,
            space().width(0),
            icon_button(Icon::Minimize, "Minimize", Some(Message::Minimize)),
            icon_button(
                Icon::Maximize,
                if self.is_maximized {
                    "Restore"
                } else {
                    "Maximize"
                },
                Some(Message::Maximize)
            ),
            icon_button(Icon::Close, "Close", Some(Message::Close)),
        ]
        .spacing(5)
        .align_y(Center);
        let bar = container(bar)
            .style(theme::fill(theme::PANEL))
            .padding(iced::padding::left(12).right(8))
            .width(Fill)
            .center_y(46);
        mouse_area(bar)
            .on_press(Message::Drag)
            .on_double_click(Message::Maximize)
            .into()
    }

    fn path(&self) -> Part<'_> {
        /// Roughly how much space a crumb needs.
        fn width(name: &str) -> f32 {
            name.chars().count() as f32 * 7.2 + 26.0
        }
        // From the inside to the outside, as the last ones are the most important.
        let mut space = self.window.width - 500.0;
        let mut groups: Vec<Part> = Vec::new();
        let mut place = Some(&self.place);
        let mut is_cut = false;
        while let Some(here) = place {
            // Folders have no icon here.
            let (crumbs, archive): (Vec<(String, Place)>, Option<Icon>) = match here {
                Place::Folder(path) => {
                    let crumbs = disk::crumbs(path).into_iter();
                    (crumbs.map(|(n, p)| (n, Place::Folder(p))).collect(), None)
                }
                Place::Archive { path, inner, outer } => {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    let format = archive_ending(&name).map_or("", |(_, format)| format);
                    let icon = archive_icon(format);
                    let crumb = |i: usize, name: String| {
                        let inner = inner[..i].to_vec();
                        let (path, outer) = (path.clone(), outer.clone());
                        (name, Place::Archive { path, inner, outer })
                    };
                    let first = crumb(0, name.into_owned());
                    let others = inner.iter().enumerate();
                    let others = others.map(|(i, name)| crumb(i + 1, name.clone()));
                    ([first].into_iter().chain(others).collect(), Some(icon))
                }
            };
            let is_archive = archive.is_some();
            let mut parts: Vec<Part> = Vec::new();
            for (name, place) in crumbs.into_iter().rev() {
                let is_last = groups.is_empty() && parts.is_empty();
                space -= width(&name);
                if is_cut || (space < 0.0 && !is_last) {
                    is_cut = true;
                    break;
                }
                if !parts.is_empty() {
                    parts.push(icon(Icon::Arrow, 11, theme::FAINT));
                }
                let label = cut(name, 13.0, SANS, theme::TEXT);
                let crumb = button(container(label).center_y(Fill))
                    .on_press(Message::Go(place))
                    .height(if is_archive { 20 } else { 22 })
                    .padding([0, 6])
                    .style(theme::quiet_button(4.0));
                parts.push(crumb.into());
            }
            if let Some(archive) = archive {
                parts.push(icon(archive, 15, theme::BRASS));
            }
            parts.reverse();
            let group = row(parts).spacing(2).align_y(Center);
            if !groups.is_empty() {
                groups.push(icon(Icon::Arrow, 11, theme::FAINT));
            }
            groups.push(if is_archive {
                let edge = theme::BRASS.scale_alpha(0.48);
                container(group)
                    .style(theme::boxed(theme::BRASS.scale_alpha(0.15), edge, 5.0))
                    .padding(iced::padding::left(7).right(3))
                    .center_y(24)
                    .into()
            } else {
                group.into()
            });
            place = match here {
                Place::Archive {
                    outer: Some(outer), ..
                } => Some(outer),
                Place::Archive { .. } => {
                    // Its folder has no place of its own to borrow.
                    let mut crumbs: Vec<Part> = Vec::new();
                    for (name, path) in disk::crumbs(here.folder()).into_iter().rev() {
                        space -= width(&name);
                        if is_cut || space < 0.0 {
                            is_cut = true;
                            break;
                        }
                        if !crumbs.is_empty() {
                            crumbs.push(icon(Icon::Arrow, 11, theme::FAINT));
                        }
                        crumbs.push(
                            button(container(cut(name, 13.0, SANS, theme::TEXT)).center_y(Fill))
                                .on_press(Message::Go(Place::Folder(path)))
                                .height(22)
                                .padding([0, 6])
                                .style(theme::quiet_button(4.0))
                                .into(),
                        );
                    }
                    if !crumbs.is_empty() {
                        crumbs.reverse();
                        groups.push(icon(Icon::Arrow, 11, theme::FAINT));
                        groups.push(row(crumbs).spacing(2).align_y(Center).into());
                    }
                    None
                }
                Place::Folder(_) => None,
            };
        }
        if is_cut {
            groups.push(icon(Icon::Arrow, 11, theme::FAINT));
            groups.push(text("…").size(13).color(theme::MUTED).into());
        }
        groups.reverse();
        container(row(groups).spacing(2).align_y(Center))
            .style(theme::boxed(theme::FIELD, theme::EDGE, 6.0))
            .padding(iced::padding::left(5).right(3))
            .width(Fill)
            .center_y(30)
            .clip(true)
            .into()
    }

    /// The places, the drives and the tasks.
    fn side<'a>(&'a self, updater: &'a Updater) -> Part<'a> {
        let here = match &self.place {
            Place::Folder(path) => Some(path),
            Place::Archive { .. } => None,
        };
        let places = self.places.iter().map(|(i, name, path)| {
            let is_here = here == Some(path);
            place_button(*i, name, None, Place::Folder(path.clone()), is_here)
        });
        let folder = self.place.folder();
        let is_in_place = self.places.iter().any(|(_, _, path)| here == Some(path));
        let drives = self.drives.iter().map(|d| {
            let is_here = !is_in_place && folder.starts_with(&d.path);
            let free = d.free.map(format::free);
            let place = Place::Folder(d.path.clone());
            place_button(Icon::Drive, &d.name, free, place, is_here)
        });
        let list = column![heading("Places")]
            .extend(places)
            .push(heading("Drives"))
            .extend(drives)
            .padding([0, 8]);
        let mut side = column![thin_scroll(list).height(Fill)].width(216);
        if !self.jobs.is_empty() {
            let title = row![
                text("Tasks").size(12).color(theme::MUTED),
                text(self.jobs.len()).size(12).font(SANS_BOLD)
            ]
            .spacing(8)
            .padding(iced::padding::all(6).top(12));
            // The newest ones are what people look for.
            let jobs = column(self.jobs.iter().rev().map(job_card)).spacing(6);
            let most = (self.window.height * 0.5).max(160.0);
            side = side.push(line()).push(
                container(column![
                    title,
                    container(thin_scroll(jobs)).max_height(most),
                ])
                .padding(iced::padding::horizontal(8).bottom(10)),
            );
        }
        side = side.push(line()).push(update::card(updater));
        container(side)
            .style(theme::fill(theme::PANEL))
            .height(Fill)
            .into()
    }

    /// The buttons above the list.
    fn tools(&self) -> Part<'_> {
        let is_archive = self.place.is_archive();
        let can_extract = self.can_extract();
        let mut tools = row![].spacing(6).align_y(Center);
        if !is_archive {
            let add = self.can_add().then_some(Message::Add);
            tools = tools.push(word("Add to archive", add, theme::plain_button));
        }
        if can_extract {
            let label = self.extract_label();
            let target = text_input("Folder", &self.target())
                .on_input(Message::Target)
                .on_submit(Message::Extract)
                .font(MONO)
                .size(12)
                .padding([6, 9])
                .style(theme::field(theme::EDGE));
            tools = tools.extend([
                word(label, Some(Message::Extract), theme::main_button),
                space().width(0).into(),
                text("to").size(13).color(theme::MUTED).into(),
                container(target).width(Fill).max_width(306).into(),
                word("Browse", Some(Message::Browse), theme::plain_button),
            ]);
        } else {
            tools = tools.push(word("Extract", None, theme::plain_button));
        }
        let quiet = |label: &'static str, message, is_possible: bool| {
            word(
                label,
                is_possible.then_some(message),
                theme::quiet_button(6.0),
            )
        };
        tools = tools.push(space().width(Fill));
        if self.can_protect() {
            tools = tools.push(quiet("Add recovery data", Message::Protect, true));
        }
        tools = tools.extend([
            quiet("Test", Message::Test, can_extract),
            quiet("Rename", Message::Rename, self.can_rename()),
            quiet("Delete", Message::Delete, self.can_delete()),
        ]);
        let tools = container(tools)
            .style(theme::fill(theme::PANEL))
            .padding([10, 12])
            .width(Fill);
        column![tools, line()].into()
    }

    /// What is wrong with the archive, and what can be done about it.
    fn damage_strip<'a>(&self, archive: &Archive, damage: &'a Damage) -> Part<'a> {
        let copy = damage.repaired.as_ref().filter(|r| r.copy.exists());
        let can_repair = self.can_repair();
        let (title, color, about) = if self.is_doing(Work::Repair) {
            (
                "Repairing".into(),
                theme::TEXT,
                "This writes a new file, and does not change the damaged archive.",
            )
        } else if let Some(copy) = copy {
            let files = copy.problems.iter().filter(|p| !p.path.is_empty());
            let (title, color) = match files.count() {
                _ if copy.problems.is_empty() => ("Repaired".into(), theme::GOOD),
                0 => ("Repaired as far as possible".into(), theme::WARM),
                n => {
                    let files = format::count(n, "file");
                    (format!("Repaired, except for {files}"), theme::WARM)
                }
            };
            let about =
                "The damaged archive is still there. Look at the copy before you delete it.";
            (title, color, about)
        } else {
            let about = match damage.chance {
                Chance::All if can_repair => "The recovery data can repair all of it.",
                Chance::Some if can_repair => {
                    "There is too much damage for some of it. The recovery data can repair the rest."
                }
                Chance::All | Chance::Some => "Extract this archive to repair it.",
                Chance::Nothing => "There is not enough recovery data for it.",
                Chance::Missing => "There is no recovery data to repair it with.",
            };
            let title = match damage.paths.len() {
                0 => "Damaged".into(),
                n => format!("{} damaged", format::count(n, "file")),
            };
            (title, theme::WARM, about)
        };
        let words = column![
            text(title).size(13).font(SANS_BOLD).color(color),
            text(about).size(13).color(theme::SOFT),
        ];
        let mut strip = row![words.width(Fill)].spacing(8).align_y(Center);
        if can_repair {
            let target = repair::copy_of(&archive.path);
            let target = target.file_name().unwrap_or_default().to_string_lossy();
            let label = match damage.chance {
                Chance::Some => "Repair the rest",
                _ => "Repair",
            };
            let repair = Message::Repair(archive.path.clone());
            strip = strip.extend([
                text("to").size(13).color(theme::MUTED).into(),
                container(cut(target.into_owned(), 12.0, MONO, theme::TEXT))
                    .max_width(280)
                    .into(),
                space().width(4).into(),
                word(label, Some(repair), theme::main_button),
            ]);
        } else if let Some(copy) = copy {
            let open = Message::Go(Place::archive(copy.copy.clone()));
            strip = strip.push(word(
                "Open the repaired copy",
                Some(open),
                theme::plain_button,
            ));
        }
        container(strip)
            .style(theme::fill(theme::FOOT))
            .padding(iced::padding::vertical(11).left(18).right(12))
            .width(Fill)
            .into()
    }

    fn extract_label(&self) -> String {
        let picked: Vec<_> = self.picked_rows().collect();
        if !self.place.is_archive() {
            return match picked.len() {
                0 | 1 => "Extract".into(),
                n => format!("Extract {n} archives"),
            };
        }
        if picked.is_empty() {
            return "Extract all".into();
        }
        let folders = picked.iter().filter(|r| r.key.is_dir).count();
        let noun = match folders {
            0 => "file",
            n if n == picked.len() => "folder",
            _ => "item",
        };
        format!("Extract {}", format::count(picked.len(), noun))
    }

    /// The line at the bottom.
    fn foot(&self) -> Part<'_> {
        let picked: Vec<_> = self.picked_rows().collect();
        let mut left = vec![if picked.is_empty() {
            format::count(self.shown.len(), "item")
        } else {
            format!("{} of {} selected", picked.len(), self.shown.len())
        }];
        let counted = match (picked.is_empty(), &self.archive) {
            (false, _) => picked,
            (true, Some(_)) => self.shown_rows().collect(),
            (true, None) => Vec::new(),
        };
        let sum = |of: fn(&crate::rows::Row) -> Option<u64>| {
            let sizes = counted.iter().map(|r| of(r));
            sizes.sum::<Option<u64>>().filter(|_| !counted.is_empty())
        };
        left.extend(sum(|r| r.size).map(format::size));
        left.extend(sum(|r| r.packed).map(|s| format!("{} packed", format::size(s))));

        let mut right = Vec::new();
        if let Some(name) = self.is_opening() {
            right.push(format!("Opening {name}"));
        } else if let Some(archive) = &self.archive {
            let marked = self.marked_rows().map(|r| r.span.0).min().unwrap_or(0);
            if archive.format.is_solid() && marked > 1_000_000 {
                let before = format::size(marked);
                right.push(format!("{before} before this must be read too"));
            }
        }
        match &self.archive {
            Some(a) => {
                let files = format::count(a.files as usize, "file");
                let mut about = format!("{}, {files}, read-only", a.format.name());
                if a.has_password {
                    about += ", password";
                }
                if a.cut.is_some() {
                    about += ", incomplete";
                }
                if a.has_recovery {
                    about += ", recovery data";
                }
                right.push(about);
            }
            None => right.extend(self.free.map(format::free)),
        }
        let words = |words: Vec<String>, color| {
            row(words
                .into_iter()
                .map(|w| text(w).size(12).font(MONO).color(color).into()))
            .spacing(22)
        };
        let foot = row![
            words(left, theme::SOFT),
            space().width(Fill),
            words(right, theme::MUTED)
        ];
        container(foot)
            .style(theme::fill(theme::PANEL))
            .padding([0, 14])
            .width(Fill)
            .center_y(28)
            .clip(true)
            .into()
    }
}

fn job_card(job: &Job) -> Part<'_> {
    let (outcome, mood) = job.outcome();
    let color = match mood {
        Mood::Plain => theme::MUTED,
        Mood::Good => theme::GOOD,
        Mood::Bad => theme::WARM,
    };
    let bar = progress_bar(0.0..=1.0, job.share())
        .girth(3)
        .style(theme::progress);
    let mut card = column![
        container(cut(&job.name, 12.0, SANS, theme::TEXT)).padding(iced::padding::right(20)),
        container(bar).padding([5, 0]),
        row![
            text(job.verb()).size(12).color(theme::MUTED),
            space().width(Fill),
            text(outcome).size(12).color(color),
        ],
    ];
    if job.details().is_some() {
        let show = button(container(text("Show what is wrong").size(12)).center(Fill))
            .on_press(Message::ShowJob(job.id))
            .style(theme::plain_button)
            .width(Fill)
            .height(26)
            .padding(0);
        card = card.push(container(show).padding(iced::padding::top(7)));
    }
    let card = container(card)
        .style(theme::boxed(theme::CARD, theme::LINE, 9.0))
        .padding([7, 9])
        .width(Fill);
    let name = if job.is_running() { "Stop" } else { "Remove" };
    let stop = button(icon(Icon::Close, 12, theme::MUTED))
        .on_press(Message::StopJob(job.id))
        .style(theme::quiet_button(6.0))
        .padding(4);
    let stop = container(tip(stop, name)).padding(5);
    stack![card, container(stop).align_right(Fill)].into()
}

fn heading<'a>(name: &'a str) -> Part<'a> {
    container(text(name).size(12).color(theme::MUTED))
        .padding(iced::padding::all(6).top(12))
        .into()
}

fn place_button<'a>(
    i: Icon,
    name: &'a str,
    note: Option<String>,
    place: Place,
    is_here: bool,
) -> Part<'a> {
    let content = row![
        icon(i, 16, theme::MUTED),
        text(name).size(13).width(Fill),
        note.map(|n| text(n).size(12).color(theme::MUTED)),
    ]
    .spacing(9)
    .align_y(Center);
    button(container(content).center_y(Fill))
        .on_press(Message::Go(place))
        .style(theme::place_button(is_here))
        .width(Fill)
        .height(28)
        .padding([0, 8])
        .into()
}

fn line<'a, M: 'a>() -> Part<'a, M> {
    container(space())
        .style(theme::fill(theme::LINE))
        .width(Fill)
        .height(1)
        .into()
}

fn upright_line<'a, M: 'a>() -> Part<'a, M> {
    container(space())
        .style(theme::fill(theme::LINE))
        .width(1)
        .height(Fill)
        .into()
}

/// A window of its own, with a title bar and a line for the buttons.
fn frame<'a, M: Clone + 'a>(
    title: &'a str,
    name: String,
    controls: impl Into<Part<'a, M>>,
    body: impl Into<Part<'a, M>>,
    foot: iced::widget::Row<'a, M>,
    drag: M,
) -> Part<'a, M> {
    let top = row![
        theme::logo(),
        text(title).size(13).font(SANS_BOLD),
        container(cut(name, 13.0, SANS, theme::MUTED)).width(Fill),
        controls.into(),
    ]
    .spacing(12)
    .align_y(Center);
    let top = container(top)
        .padding(iced::padding::left(12).right(8))
        .width(Fill)
        .center_y(46);
    let foot = container(foot.spacing(8).align_y(Center))
        .style(theme::fill(theme::FOOT))
        .padding(iced::padding::left(24).right(16))
        .width(Fill)
        .center_y(60);
    let window = column![
        mouse_area(top).on_press(drag),
        line(),
        container(body)
            .padding(iced::padding::horizontal(24).top(16))
            .width(Fill)
            .height(Fill)
            .clip(true),
        line(),
        foot,
    ];
    // Not every system draws an edge or a shadow, and this can be over the file manager.
    container(window)
        .style(theme::boxed(theme::PANEL, theme::EDGE, 0.0))
        .padding(1)
        .width(Fill)
        .height(Fill)
        .into()
}

fn thin_scroll<'a, M: 'a>(content: impl Into<Part<'a, M>>) -> scrollable::Scrollable<'a, M> {
    scrollable(content)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new().width(8).scroller_width(6),
        ))
        .style(theme::scroll)
        .width(Fill)
}

fn tip<'a, M: 'a>(content: impl Into<Part<'a, M>>, name: &'a str) -> Part<'a, M> {
    let label = container(text(name).size(12))
        .style(theme::boxed(theme::CARD, theme::EDGE, 5.0))
        .padding([3, 7]);
    tooltip(content, label, tooltip::Position::Bottom)
        .delay(std::time::Duration::from_millis(600))
        .gap(4)
        .into()
}

fn icon_button<'a, M: Clone + 'a>(i: Icon, name: &'a str, message: Option<M>) -> Part<'a, M> {
    let color = if message.is_some() {
        theme::TEXT
    } else {
        // Icons are drawn without the alpha of their colour.
        Color::from_rgb8(0x6e, 0x6e, 0x71)
    };
    let button = button(container(icon(i, 16, color)).center(Fill))
        .on_press_maybe(message)
        .style(theme::quiet_button(6.0))
        .width(30)
        .height(28)
        .padding(0);
    tip(button, name)
}

/// A button with a word.
fn word<'a, M: Clone + 'a>(
    label: impl Into<Cow<'a, str>>,
    message: Option<M>,
    style: impl Fn(&iced::Theme, button::Status) -> button::Style + 'a,
) -> Part<'a, M> {
    let label = text(label.into()).size(13).wrapping(text::Wrapping::None);
    button(container(label).center_y(Fill))
        .on_press_maybe(message)
        .style(style)
        .height(30)
        .padding([0, 12])
        .into()
}

/// The edges of the window, which has no frame of the system.
fn edges<'a>() -> Part<'a> {
    const WIDTH: u32 = 5;
    let edge = |width: Length, height: Length, direction, interaction| {
        mouse_area(Space::new().width(width).height(height))
            .on_press(Message::Resize(direction))
            .interaction(interaction)
    };
    let side = |direction, interaction| edge(WIDTH.into(), Fill, direction, interaction);
    let flat = |direction| {
        edge(
            Fill,
            WIDTH.into(),
            direction,
            mouse::Interaction::ResizingVertically,
        )
    };
    let corner = |direction, interaction| edge(WIDTH.into(), WIDTH.into(), direction, interaction);
    use mouse::Interaction::{ResizingDiagonallyDown, ResizingDiagonallyUp, ResizingHorizontally};
    column![
        row![
            corner(Direction::NorthWest, ResizingDiagonallyDown),
            flat(Direction::North),
            corner(Direction::NorthEast, ResizingDiagonallyUp),
        ],
        row![
            side(Direction::West, ResizingHorizontally),
            space().width(Fill).height(Fill),
            side(Direction::East, ResizingHorizontally),
        ],
        row![
            corner(Direction::SouthWest, ResizingDiagonallyUp),
            flat(Direction::South),
            corner(Direction::SouthEast, ResizingDiagonallyDown),
        ],
    ]
    .into()
}
