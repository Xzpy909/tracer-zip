//! Draws the window that makes an archive.

use super::{Part as AnyPart, icon_button, line, word};
use crate::create::{Create, Message, Run, Step, There};
use crate::cut::cut;
use crate::disk::BIN;
use crate::format;
use crate::map::{Sample, Trace};
use crate::pack::{self, Answer, Format, Live, Phase, Profile, Report};
use crate::theme::{self, Icon, MONO, MONO_BOLD, SANS, SANS_BOLD, icon};
use iced::widget::{
    Space, button, canvas, checkbox, column, container, mouse_area, pin, row, space, stack, text,
    text_input,
};
use iced::{Bottom, Center, Color, Element, Fill};
use std::time::Duration;

type Part<'a> = AnyPart<'a, Message>;

/// The width of the picture of the progress, and how many teeth it has.
const WIDTH: f32 = 512.0;
const TEETH: usize = 128;
/// This makes fields as high as buttons.
const FIELD: iced::Padding = iced::Padding {
    top: 7.2,
    right: 9.0,
    bottom: 7.2,
    left: 9.0,
};
/// How many files that cannot be read fit into the window.
const LISTED: usize = 3;

impl Create {
    pub fn view(&self) -> Part<'_> {
        let (title, name) = match &self.step {
            Step::Asking => ("Add to archive", self.about()),
            Step::Working(run) => (run.title(), self.archive_name()),
            Step::Over { result: Ok(_), .. } => ("Finished", self.archive_name()),
            Step::Over { .. } => ("Failed", self.archive_name()),
        };
        let can_minimize = !matches!(self.step, Step::Asking);
        let minimize =
            can_minimize.then(|| icon_button(Icon::Minimize, "Minimize", Some(Message::Minimize)));
        let top = row![
            theme::logo(),
            text(title).size(13).font(SANS_BOLD),
            container(cut(name, 13.0, SANS, theme::MUTED)).width(Fill),
            row![
                minimize,
                icon_button(Icon::Close, "Close", Some(Message::Close))
            ],
        ]
        .spacing(12)
        .align_y(Center);
        let top = container(top)
            .padding(iced::padding::left(12).right(8))
            .width(Fill)
            .center_y(46);
        let (body, foot) = match &self.step {
            Step::Asking => (self.questions(), self.question_buttons()),
            Step::Working(run) => (self.work(run), run.buttons()),
            Step::Over { run, result } => match result {
                Ok(report) => (self.finished(run, report), self.finished_buttons()),
                Err(e) => (
                    column![
                        text("The archive was not made.").size(20).font(SANS_BOLD),
                        text(e.to_string()).size(13).color(theme::SOFT),
                    ]
                    .spacing(12)
                    .into(),
                    row![
                        space().width(Fill),
                        word("Close", Some(Message::Close), theme::main_button)
                    ],
                ),
            },
        };
        let foot = container(foot.spacing(8).align_y(Center))
            .style(theme::fill(theme::FOOT))
            .padding(iced::padding::left(24).right(16))
            .width(Fill)
            .center_y(60);
        let window = column![
            mouse_area(top).on_press(Message::Drag),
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

    // Asking

    fn questions(&self) -> Part<'_> {
        let is_taf = self.format == Format::Taf;
        let browse = word("Browse", Some(Message::Browse), theme::plain_button);
        let target = text_input("Archive", &self.target)
            .id(self.fields[0].clone())
            .on_input(Message::Target)
            .on_submit(Message::Create)
            .font(MONO)
            .size(12)
            .padding(FIELD)
            .style(theme::field(theme::EDGE));

        let formats = Format::ALL.into_iter().map(|f| {
            let label = text(f.name()).size(12);
            choice(label, f == self.format, Some(Message::Format(f)))
        });
        let about_format = match self.format {
            Format::Taf => "For storage. Others need Tracer Zip to open it.",
            Format::Zip => "Opens everywhere. Best for sending files to others.",
        };

        let profiles = Profile::ALL.into_iter().map(|p| {
            let is_on = p == self.profile;
            // How much the picture of each profile leaves.
            let share = match p {
                Profile::Stored => 1.0,
                Profile::Fastest => 0.75,
                Profile::Fast => 0.65,
                Profile::Normal => 0.5,
                Profile::Small => 0.4,
                Profile::Smallest => 0.25,
            };
            let picture = canvas(Sample { share, is_on }).width(79).height(40);
            let label = column![picture, text(p.name()).size(12)]
                .spacing(5)
                .align_x(Center);
            button(container(label).center_x(Fill).align_y(Bottom).height(Fill))
                .on_press(Message::Profile(p))
                .style(theme::choice(is_on))
                .width(Fill)
                .height(72)
                .padding(iced::padding::bottom(4))
                .into()
        });
        let about_profile = match (self.profile, is_taf) {
            (Profile::Stored, _) => "No compression. Best for pictures, sound and video.",
            (Profile::Fastest, _) => "As fast as possible.",
            (Profile::Fast, _) => "Fast, but smaller than Fastest.",
            (Profile::Normal, _) => "Good for most files.",
            (Profile::Small, false) => "Smaller than Normal, for more time.",
            (Profile::Small, true) => "Smaller than Normal, for more time. As fast to extract.",
            (Profile::Smallest, false) => {
                "As small as possible, however long it takes. It is no slower to extract."
            }
            (Profile::Smallest, true) => "An experiment. Very slow, and just as slow to extract.",
        };

        let limit = pack::limit(self.free);
        let (packs, unpacks) = pack::memory(self.format, self.profile, self.has_password(), limit);
        // Recovery data is made for up to 1 GiB of the archive at once. How large that gets is not
        // known yet, but it is not more than the files.
        let packs = match self.measured {
            Some((_, size)) if is_taf && self.is_protected => {
                packs.max((size / 2 * 3).min(3 << 29))
            }
            _ => packs,
        };
        let memory = row![
            text(format!(
                "{} to compress, {} to extract",
                amount(packs),
                amount(unpacks)
            ))
            .size(13)
            .width(Fill),
            self.free.map(|f| text(format!("{} free", amount(f)))
                .size(13)
                .color(theme::MUTED)),
        ];

        let secret = |i: usize, name, value: &str, is_hidden, message: fn(String) -> Message| {
            text_input(name, value)
                .id(self.fields[i].clone())
                .secure(is_hidden)
                .on_input_maybe(is_taf.then_some(message))
                .on_submit(Message::Create)
                .font(MONO)
                .size(12)
                .padding(FIELD)
                .style(theme::field(theme::EDGE))
        };
        let is_repeated = self.has_password() && !self.is_shown;
        let written = if is_taf { &self.secret[..] } else { "" };
        let eye = if self.is_shown && is_taf {
            Color::WHITE
        } else {
            theme::MUTED
        };
        let password = row![
            secret(1, "None", written, !self.is_shown, Message::Secret),
            is_repeated.then(|| secret(2, "The same again", &self.again, true, Message::Again)),
            button(container(icon(Icon::Eye, 16, eye)).center(Fill))
                .on_press_maybe(is_taf.then_some(Message::ShowSecret))
                .style(theme::plain_button)
                .width(34)
                .height(30)
                .padding(0),
        ]
        .spacing(8);
        let is_wrong = self.is_unequal() && !self.again.is_empty();
        let about_password = if !is_taf {
            "Only TAF archives can have a password or recovery data."
        } else if is_wrong {
            "These two are not the same."
        } else if self.has_password() {
            "Without the password, nobody can open the archive. Keep it somewhere safe."
        } else {
            "Encrypts the files and their names."
        };

        let can_keep = !is_taf && self.profile != Profile::Stored;
        let can_delete = self.is_tested && !self.is_in_source();
        let amounts = (is_taf && self.is_protected).then(|| {
            choices([2, 5, 10, 20].map(|p| {
                let label = text(format!("{p}%")).size(12);
                button(container(label).center(Fill))
                    .on_press(Message::Percent(p))
                    .style(theme::choice(p == self.percent))
                    .width(44)
                    .height(22)
                    .padding(0)
                    .into()
            }))
        });
        let warning = self.deletes().then(|| {
            if self.has_password() {
                text("Without the password, they are lost.")
                    .size(13)
                    .color(theme::WARM)
            } else {
                text(format!("They go to the {BIN}."))
                    .size(13)
                    .color(theme::MUTED)
            }
        });
        let options = column![
            check(
                "Store pictures, sound and video as they are",
                self.keeps_media,
                can_keep.then_some(Message::KeepMedia)
            ),
            row![
                check(
                    "Add recovery data, to repair damage later",
                    self.is_protected && is_taf,
                    is_taf.then_some(Message::Protect)
                ),
                space().width(Fill),
                amounts,
            ]
            .height(28)
            .align_y(Center),
            check(
                "Test the archive when it is finished",
                self.is_tested,
                Some(Message::Test)
            ),
            row![
                space().width(24),
                check(
                    "Then delete the original files",
                    self.deletes(),
                    can_delete.then_some(Message::Delete)
                ),
                space().width(Fill),
                warning,
            ],
        ]
        .spacing(9);

        column![
            part("Archive", 6, row![target, browse].spacing(8)),
            part(
                "Format",
                6,
                noted(choices(formats), about_format, theme::MUTED)
            ),
            part(
                "Profile",
                6,
                noted(choices(profiles), about_profile, theme::MUTED)
            ),
            part("Memory", 0, memory),
            part(
                "Password",
                6,
                noted(
                    password,
                    about_password,
                    if is_wrong { theme::WARM } else { theme::MUTED }
                )
            ),
            part("Options", 0, options),
        ]
        .spacing(20)
        .into()
    }

    fn question_buttons(&self) -> iced::widget::Row<'_, Message> {
        let warn = |what| text(what).size(13).color(theme::WARM);
        let about = match self.there {
            There::File => warn("This archive exists, and will be replaced."),
            There::Folder => warn("There is a folder with this name."),
            There::Source => warn("This is one of the files to add."),
            There::Nothing => {
                let mut about = match self.measured {
                    Some((files, size)) => format!(
                        "{} in {}",
                        format::size(size),
                        format::count(files as usize, "file")
                    ),
                    None => "Counting the files".into(),
                };
                if self.format == Format::Taf && self.is_protected {
                    about += &format!(", and {}% for recovery", self.percent);
                }
                text(about).size(13).color(theme::MUTED)
            }
        };
        let label = if self.there == There::File {
            "Replace archive"
        } else {
            "Create archive"
        };
        row![
            about.width(Fill),
            word("Cancel", Some(Message::Close), theme::plain_button),
            word(
                label,
                self.can_create().then_some(Message::Create),
                theme::main_button
            ),
        ]
    }

    // Working

    fn work<'a>(&'a self, run: &'a Run) -> Part<'a> {
        let live = run.control.live();
        if live.phase == Phase::Asking {
            return missing(&live);
        }
        let share = {
            // It looks at the same data.
            drop(live);
            self.share(run)
        };
        let live = run.control.live();
        let big = match (live.phase, share) {
            (Phase::Looking, _) => text("Counting the files").size(27).font(SANS_BOLD),
            (Phase::Protecting, _) => text("Adding recovery data").size(27).font(SANS_BOLD),
            (Phase::Deleting, _) => text("Deleting the files").size(27).font(SANS_BOLD),
            (_, share) => {
                let percent = (share.unwrap_or(0.0) * 100.0).floor();
                text(format!("{percent}%")).size(30).font(MONO_BOLD)
            }
        };
        let spent = run.spent();
        let side = match (live.phase, share) {
            _ if run.stopped.is_some() => "Stopping".into(),
            (Phase::Packing, Some(s)) if s > 0.01 && spent > Duration::from_millis(500) => {
                format!("{} left", format::duration(spent.mul_f64((1.0 - s) / s)))
            }
            // iced does not always draw text that was empty before.
            _ => " ".into(),
        };
        let (name, count) = match (&live.file, live.phase) {
            (Some((name, number)), Phase::Packing) => {
                // The folder that everything is in says nothing new.
                (name.clone(), format!("{number} of {} files", live.files))
            }
            (_, Phase::Looking) => (String::new(), " ".into()),
            _ => (String::new(), format::count(live.files as usize, "file")),
        };
        let facts = [
            (
                178,
                Some(Color::from_rgb8(0x6b, 0x6b, 0x72)),
                "Read",
                format!(
                    "{} of {}",
                    format::size(live.read),
                    format::size(live.total)
                ),
            ),
            (
                98,
                Some(theme::BRASS),
                "Archive",
                format::size(live.written),
            ),
            (108, None, "Speed", speed(live.read, run.packing())),
            (80, None, "Time", format::duration(spent)),
            (
                48,
                None,
                "Memory",
                run.memory.map(whole).unwrap_or_default(),
            ),
        ];
        column![
            heads(big, text(side).size(13).color(theme::SOFT)),
            space().height(12),
            picture(&live, true),
            space().height(14),
            row![
                container(cut(name, 12.0, MONO, theme::SOFT)).width(Fill),
                text(count).size(12).font(MONO).color(theme::MUTED),
            ]
            .spacing(20),
            space().height(14),
            row(facts.map(|(width, color, name, value)| {
                fact(width, color, name, value, theme::TEXT)
            })),
        ]
        .into()
    }

    fn finished<'a>(&'a self, run: &'a Run, report: &'a Report) -> Part<'a> {
        let live = run.control.live();
        let about = format!("packed from {}", format::size(report.read));
        let (test, color) = if self.is_tested {
            ("No errors", theme::GOOD)
        } else {
            ("Not done", theme::MUTED)
        };
        let spent = run.spent();
        let facts = [
            (92, "Files", report.files.to_string(), theme::TEXT),
            (112, "Time", format::duration(spent), theme::TEXT),
            (124, "Speed", speed(report.read, run.packing()), theme::TEXT),
            (
                104,
                "Memory",
                run.memory.map(whole).unwrap_or_default(),
                theme::TEXT,
            ),
            (80, "Test", test.into(), color),
        ];
        let mut notes = Vec::new();
        if report.left_out > 0 {
            let files = format::count(report.left_out, "file");
            notes.push(format!("{files} left out."));
        }
        if let Some(why) = &report.not_deleted {
            notes.push(format!("The original files are still there. {why}"));
        }
        let line = if notes.is_empty() {
            let path = self.path().to_string_lossy().into_owned();
            cut(path, 12.0, MONO, theme::SOFT)
        } else {
            cut(notes.join(" "), 13.0, SANS, theme::WARM)
        };
        column![
            heads(
                text(format::size(report.size)).size(30).font(MONO_BOLD),
                text(about).size(13).color(theme::SOFT)
            ),
            space().height(12),
            picture(&live, false),
            space().height(14),
            line,
            space().height(14),
            row(facts.map(|(width, name, value, color)| fact(width, None, name, value, color))),
        ]
        .into()
    }

    fn finished_buttons(&self) -> iced::widget::Row<'_, Message> {
        let path = self.path();
        row![
            word(
                "Show in folder",
                Some(Message::Show(path.clone())),
                theme::plain_button
            ),
            space().width(Fill),
            word("Close", Some(Message::Close), theme::plain_button),
            word(
                "Open archive",
                Some(Message::Open(path)),
                theme::main_button
            ),
        ]
    }
}

impl Run {
    fn title(&self) -> &'static str {
        match self.control.live().phase {
            Phase::Asking => "Almost finished",
            _ if self.is_paused => "Paused",
            Phase::Testing => "Testing",
            _ => "Compressing",
        }
    }

    fn buttons(&self) -> iced::widget::Row<'_, Message> {
        let about = |what, color| text(what).size(13).color(color).width(Fill);
        if self.stopped.is_some() {
            return row![
                about("The unfinished archive is being deleted.", theme::MUTED),
                word("Stop", None, theme::plain_button)
            ];
        }
        if self.is_asking {
            return row![
                about("The unfinished archive will be deleted.", theme::WARM),
                word("Stop", Some(Message::Stop), theme::plain_button),
                word("Go on", Some(Message::GoOn), theme::main_button),
            ];
        }
        let live = self.control.live();
        if live.phase == Phase::Asking {
            let hint = if live.missing.iter().any(|m| m.is_in_use) {
                "Close the other program first."
            } else {
                ""
            };
            return row![
                about(hint, theme::MUTED),
                word(
                    "Leave them out",
                    Some(Message::Answer(Answer::LeaveOut)),
                    theme::plain_button
                ),
                word(
                    "Try again",
                    Some(Message::Answer(Answer::TryAgain)),
                    theme::main_button
                ),
            ];
        }
        let close = check(
            "Close when finished",
            self.closes,
            Some(Message::CloseWhenDone),
        );
        // The other steps are short, or cannot wait.
        let can_pause = live.phase == Phase::Packing;
        let pause = if self.is_paused {
            word("Resume", Some(Message::Resume), theme::main_button)
        } else {
            word(
                "Pause",
                can_pause.then_some(Message::Pause),
                theme::plain_button,
            )
        };
        row![
            close,
            space().width(Fill),
            pause,
            word("Stop", Some(Message::Ask), theme::plain_button),
        ]
    }
}

/// A row with a name at the left.
fn part<'a>(name: &'a str, down: u32, content: impl Into<Part<'a>>) -> Part<'a> {
    let name = container(text(name).size(13).color(theme::MUTED))
        .padding(iced::padding::top(down))
        .width(88);
    row![name, container(content).width(Fill)].into()
}

fn noted<'a>(content: impl Into<Part<'a>>, note: &'a str, color: Color) -> Part<'a> {
    column![content.into(), text(note).size(12).color(color)]
        .spacing(6)
        .into()
}

fn choices<'a>(all: impl IntoIterator<Item = Part<'a>>) -> Part<'a> {
    container(row(all).spacing(2))
        .style(theme::boxed(theme::FIELD, theme::EDGE, 6.0))
        .padding(2)
        .into()
}

fn choice<'a>(
    label: impl Into<Element<'a, Message>>,
    is_on: bool,
    message: Option<Message>,
) -> Part<'a> {
    button(container(label).center(Fill))
        .on_press_maybe(message)
        .style(theme::choice(is_on))
        .width(Fill)
        .height(24)
        .padding(0)
        .into()
}

fn check<'a>(name: &'a str, is_on: bool, message: Option<fn(bool) -> Message>) -> Part<'a> {
    checkbox(is_on)
        .label(name)
        .on_toggle_maybe(message)
        .size(15)
        .spacing(9)
        .text_size(13)
        .style(theme::check)
        .into()
}

/// The large number, and what stands at the other end of its line.
fn heads<'a>(big: iced::widget::Text<'a>, side: iced::widget::Text<'a>) -> Part<'a> {
    row![
        container(big.line_height(iced::Pixels(38.0))).height(38),
        space().width(Fill),
        container(side).padding(iced::padding::bottom(6)),
    ]
    .align_y(Bottom)
    .into()
}

fn picture<'a>(live: &Live, is_running: bool) -> Part<'a> {
    let trace = canvas(Trace {
        count: TEETH,
        shares: live.shares(TEETH),
        is_running,
    })
    .width(WIDTH)
    .height(88);
    let total = live.total.max(1) as f32;
    let read = live.read;
    let names = live.folders.iter().filter_map(|(name, from, to)| {
        let (x, end) = (*from as f32 / total * WIDTH, *to as f32 / total * WIDTH);
        let is_done = read >= *from;
        let (edge, color) = if is_done {
            (theme::FAINT, theme::SOFT)
        } else {
            (
                Color::from_rgb8(0x3a, 0x3a, 0x40),
                Color::from_rgb8(0x96, 0x96, 0x9c),
            )
        };
        let width = (end - x - 3.0).round();
        (width > 30.0).then(|| {
            let edge = container(space())
                .style(theme::fill(edge))
                .width(Fill)
                .height(1);
            let name = column![edge, cut(name.clone(), 11.0, SANS, color)].width(width);
            pin(name).x(x.round()).y(5).into()
        })
    });
    let names = stack![Space::new().width(WIDTH).height(22)].extend(names);
    column![trace, names].into()
}

/// Files that could not be read, and what about them.
fn missing<'a>(live: &Live) -> Part<'a> {
    let count = live.missing.len();
    let side = if live.missing.iter().all(|m| m.is_in_use) {
        "Another program has them open."
    } else {
        "They cannot be read."
    };
    let shown = if count > LISTED { LISTED - 1 } else { count };
    let files = live.missing.iter().take(shown).map(|m| {
        let size = (m.size > 0).then(|| format::size(m.size));
        let content = row![
            icon(Icon::File, 15, theme::WARM),
            container(cut(m.name.clone(), 12.0, MONO, theme::TEXT)).width(Fill),
            text(size.unwrap_or_default())
                .size(12)
                .font(MONO)
                .color(theme::MUTED),
        ]
        .spacing(9)
        .align_y(Center);
        let content = column![content, cut(m.why.clone(), 12.0, SANS, theme::MUTED)].spacing(2);
        container(content)
            .style(theme::boxed(theme::CARD, theme::LINE, 6.0))
            .padding([6, 10])
            .width(Fill)
            .into()
    });
    let more = (count > shown).then(|| {
        text(format!("and {} more", count - shown))
            .size(13)
            .color(theme::MUTED)
    });
    column![
        heads(
            text(format!("{} left", format::count(count, "file")))
                .size(27)
                .font(SANS_BOLD),
            text(side).size(13).color(theme::WARM)
        ),
        space().height(12),
        column(files).spacing(6),
        space().height(8),
        more,
    ]
    .into()
}

fn fact<'a>(
    width: u32,
    swatch: Option<Color>,
    name: &'a str,
    value: String,
    color: Color,
) -> Part<'a> {
    let swatch = swatch.map(|c| {
        container(space().width(8).height(8)).style(move |_| container::Style {
            border: iced::border::rounded(2),
            ..container::background(c)
        })
    });
    column![
        row![swatch, text(name).size(12).color(theme::MUTED)]
            .spacing(6)
            .align_y(Center),
        text(value)
            .size(13)
            .font(MONO)
            .color(color)
            .wrapping(text::Wrapping::None),
    ]
    .spacing(1)
    .width(width)
    .into()
}

fn speed(bytes: u64, spent: Duration) -> String {
    if bytes == 0 {
        return " ".into();
    }
    let rate = bytes as f64 / spent.as_secs_f64().max(0.001) / 1e6;
    if rate >= 1000.0 {
        format!("{:.1} GB/s", rate / 1000.0)
    } else {
        format!("{rate:.1} MB/s")
    }
}

/// Memory in short, where one digit more says nothing.
fn whole(bytes: u64) -> String {
    match bytes {
        1_000_000_000.. => format!("{:.1} GB", bytes as f64 / 1e9),
        _ => format!("{:.0} MB", bytes as f64 / 1e6),
    }
}

fn amount(bytes: u64) -> String {
    match bytes {
        0..500_000 => "less than 1 MB".into(),
        _ => whole(bytes),
    }
}
