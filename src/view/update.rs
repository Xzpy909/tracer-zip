//! Everything about updates: the card on the left, and its windows.

use super::dialogs::window;
use super::{Part, word};
use crate::app::Message;
use crate::cut::cut;
use crate::format;
use crate::theme::{self, Icon, MONO, SANS, SANS_BOLD};
use crate::update::{self, Kind, VERSION, When};
use crate::updater::{self, Message as M, Phase, Updater};
use chrono::{DateTime, Local, NaiveDate};
use iced::widget::{
    Column, button, checkbox, column, container, progress_bar, row, space, stack, text,
};
use iced::{Center, Color, Fill};

const BUSY: &str = "This is possible when all tasks are finished and all new archives are closed.";

fn send(message: updater::Message) -> Option<Message> {
    Some(Message::Update(message))
}

/// What stands below the places: news about updates, or only the version.
pub fn card(updater: &Updater) -> Part<'_> {
    let version = updater.release.as_ref().map_or("", |r| &r.version);
    let is_manual = updater.kind == Kind::Manual;
    let (title, about, label, message) = match &updater.phase {
        Phase::Updated => (
            "Updated",
            format!("This is Tracer Zip {VERSION} now."),
            "What is new",
            Some(M::News),
        ),
        _ if updater.is_hidden => return quiet(),
        Phase::Nothing => return quiet(),
        Phase::Downloading => (
            "Downloading the update",
            format!("Tracer Zip {version}"),
            "",
            None,
        ),
        Phase::Failed(e) => ("The update failed", e.clone(), "Try again", Some(M::Go)),
        Phase::Ready(_) if updater.is_for_later => (
            "Update ready",
            format!("Tracer Zip {version} is installed when you close the program."),
            "Show",
            Some(M::News),
        ),
        Phase::Ready(_) => (
            "Update ready",
            format!("Tracer Zip {version}"),
            "Show",
            Some(M::News),
        ),
        Phase::Available => (
            "New version",
            format!("Tracer Zip {version}"),
            if is_manual { "Show" } else { "Update" },
            Some(if is_manual { M::News } else { M::Go }),
        ),
    };
    let mut card = column![
        container(text(title).size(12).font(SANS_BOLD)).padding(iced::padding::right(20)),
        text(about).size(12).color(theme::MUTED),
    ]
    .spacing(2);
    if updater.is_downloading() {
        card = card.push(container(bar(updater)).padding(iced::padding::top(6).bottom(3)));
    }
    if let Some(message) = message {
        let button = button(container(text(label).size(12)).center(Fill))
            .on_press(Message::Update(message))
            .style(theme::plain_button)
            .width(Fill)
            .height(26)
            .padding(0);
        card = card.push(container(button).padding(iced::padding::top(7)));
    }
    let card = container(card)
        .style(theme::boxed(theme::CARD, theme::LINE, 9.0))
        .padding([7, 9])
        .width(Fill);
    let hide = (!updater.is_downloading()).then(|| {
        let hide = button(theme::icon(Icon::Close, 12, theme::MUTED))
            .on_press(Message::Update(M::Hide))
            .style(theme::quiet_button(6.0))
            .padding(4);
        container(super::tip(hide, "Hide"))
            .padding(5)
            .align_right(Fill)
    });
    container(stack![card, hide]).padding(8).into()
}

fn quiet<'a>() -> Part<'a> {
    let name = text(concat!("Tracer Zip ", env!("CARGO_PKG_VERSION")))
        .size(12)
        .color(theme::MUTED);
    let button = button(container(name).center_y(Fill))
        .on_press(Message::Update(M::About))
        .style(theme::quiet_button(6.0))
        .width(Fill)
        .height(26)
        .padding([0, 8]);
    container(super::tip(button, "Version and updates"))
        .padding([5, 8])
        .into()
}

fn bar<'a>(updater: &Updater) -> Part<'a> {
    progress_bar(0.0..=1.0, updater.share())
        .girth(3)
        .style(|_| progress_bar::Style {
            background: Color::from_rgb8(0x15, 0x15, 0x17).into(),
            bar: theme::SILVER.into(),
            border: iced::border::rounded(2),
        })
        .into()
}

fn muted<'a>(what: impl text::IntoFragment<'a>) -> Part<'a> {
    text(what).size(13).color(theme::MUTED).into()
}

fn page_link<'a>() -> Part<'a> {
    let label = text("Show the release on GitHub").size(12);
    button(label)
        .on_press(Message::Update(M::Page))
        .style(theme::plain_button)
        .padding([4, 10])
        .into()
}

fn list(notes: Vec<String>) -> Part<'static> {
    let notes = notes.into_iter().map(|n| {
        row![
            text("•").size(13).color(theme::MUTED),
            text(n).size(13).width(Fill)
        ]
        .spacing(9)
        .into()
    });
    container(super::thin_scroll(
        Column::with_children(notes)
            .spacing(6)
            .padding(iced::padding::right(10)),
    ))
    .max_height(260)
    .into()
}

/// What is new, and the choice what to do about it.
pub fn news(updater: &Updater) -> Part<'_> {
    let release = updater.release.as_ref().filter(|_| updater.has_new());
    let Some(release) = release else {
        let body = column![
            text(format!("What is new in Tracer Zip {VERSION}"))
                .size(13)
                .font(SANS_BOLD),
            space().height(10),
            list(update::own_notes()),
            space().height(10),
            page_link(),
            space().height(10),
        ];
        let close = word("Close", Some(Message::Cancel), theme::main_button);
        return window("Updated", "", body, vec![close]);
    };
    let date = NaiveDate::parse_from_str(&release.date, "%Y-%m-%d");
    let date = date.map_or(String::new(), |d| format!(", from {}", format::day(d)));
    let is_manual = updater.kind == Kind::Manual;
    let size = format::size(release.windows.size);
    let how = match &updater.phase {
        Phase::Failed(e) => e.clone(),
        _ if is_manual => {
            "This copy cannot update itself. The download is on the page of the release.".into()
        }
        _ if updater.has_to_wait => BUSY.into(),
        Phase::Ready(_) => "Tracer Zip closes, installs the update and opens again. This takes a \
                            few seconds. \"Later\" installs it when you close the program."
            .into(),
        Phase::Downloading => format!("The download has {size}."),
        _ => format!("The download has {size}. Then Tracer Zip closes and opens again."),
    };
    let mut body = column![
        text(format!("Tracer Zip {}{date}", release.version))
            .size(13)
            .font(SANS_BOLD),
        space().height(3),
        muted(format!("You have {VERSION}.")),
        space().height(12),
        list(release.notes.clone()),
        space().height(10),
        page_link(),
        space().height(8),
        muted(how),
        space().height(16),
    ];
    if updater.is_downloading() {
        body = body.push(bar(updater)).push(space().height(16));
    }
    let (label, is_possible) = match &updater.phase {
        _ if is_manual => ("Download", true),
        Phase::Downloading => ("Downloading", false),
        Phase::Ready(_) => ("Restart and update", !updater.has_to_wait),
        Phase::Failed(_) => ("Try again", true),
        _ => ("Update", !updater.has_to_wait),
    };
    let go = send(M::Go).filter(|_| is_possible);
    let buttons = vec![
        word("Skip this version", send(M::Skip), theme::quiet_button(6.0)),
        word("Later", send(M::Later), theme::plain_button),
        word(label, go, theme::main_button),
    ];
    window("Update", "", body, buttons)
}

/// The answer to a search for updates, once there is one.
fn answer(updater: &Updater, nothing: &'static str) -> Option<Part<'static>> {
    let line = if updater.is_looking {
        muted("Looking for updates…")
    } else if updater.problem.is_some() {
        text("GitHub could not be reached, or its answer was wrong. Try again later.")
            .size(13)
            .color(theme::WARM)
            .into()
    } else if updater.has_answer {
        muted(nothing)
    } else {
        return None;
    };
    Some(line)
}

/// For an archive that only a newer version can open.
pub fn too_new<'a>(name: &'a str, updater: &'a Updater) -> Part<'a> {
    let close = word("Close", Some(Message::Cancel), theme::plain_button);
    let (about, go) = if updater.has_new() {
        (
            "There is an update.",
            word("Show the update", send(M::News), theme::main_button),
        )
    } else if updater.source.is_none() {
        (
            "You can look on the page of Tracer Zip if there is one.",
            word("Open the page", send(M::Page), theme::main_button),
        )
    } else {
        let look = send(M::Look).filter(|_| !updater.is_looking);
        (
            "Tracer Zip can look for an update now.",
            word("Look for updates", look, theme::main_button),
        )
    };
    let about = answer(
        updater,
        "There is no newer version yet. Try again in a few days.",
    )
    .filter(|_| !updater.has_new())
    .unwrap_or_else(|| muted(about));
    let body = column![
        cut(name, 12.0, MONO, theme::SOFT),
        space().height(8),
        text("This archive needs a newer version of Tracer Zip. It is not damaged.").size(13),
        space().height(8),
        about,
        space().height(16),
    ];
    window("Too new", "", body, vec![close, go])
}

/// The version, and how to get the next one.
pub fn about(updater: &Updater) -> Part<'_> {
    let title = text(concat!("Tracer Zip ", env!("CARGO_PKG_VERSION")))
        .size(13)
        .font(SANS_BOLD);
    let mut body = column![title, space().height(8)];
    let mut buttons = vec![word("Close", Some(Message::Cancel), theme::plain_button)];
    if updater.source.is_none() {
        body = body.push(muted("This copy cannot look for updates."));
    } else {
        let looked = DateTime::from_timestamp(updater.memo.looked, 0)
            .filter(|_| updater.memo.looked > 0)
            .map(|t| format::day(t.with_timezone(&Local).date_naive()));
        let state = match (&updater.release, looked) {
            (Some(r), _) if updater.has_new() => muted(format!("Version {} is out.", r.version)),
            (_, looked) => {
                answer(updater, "This is the newest version.").unwrap_or_else(|| match looked {
                    Some(day) => muted(format!("It last looked for updates {day}.")),
                    None => muted("It has not looked for updates yet."),
                })
            }
        };
        let looks = checkbox(updater.memo.looks)
            .label("Look for updates once a day")
            .on_toggle(|yes| Message::Update(M::SetLooks(yes)))
            .size(15)
            .spacing(9)
            .text_size(13)
            .style(theme::check);
        body = body.extend([state, space().height(16).into(), looks.into()]);
        if updater.kind == Kind::Installed {
            let choices = [
                ("Download, then ask", When::Ask),
                ("Install when closing", When::Close),
                ("Only tell me", When::Tell),
            ];
            let choices = choices.map(|(label, when)| {
                button(container(cut(label, 12.0, SANS, theme::TEXT)).center(Fill))
                    .on_press(Message::Update(M::SetWhen(when)))
                    .style(theme::choice(when == updater.memo.when))
                    .width(Fill)
                    .height(24)
                    .padding(0)
                    .into()
            });
            let choices = container(row(choices).spacing(2).align_y(Center))
                .style(theme::boxed(theme::FIELD, theme::EDGE, 6.0))
                .padding(2);
            body = body.push(space().height(10)).push(choices);
        }
        buttons.push(if updater.has_new() {
            word("Show the update", send(M::News), theme::main_button)
        } else {
            let look = send(M::Look).filter(|_| !updater.is_looking);
            word("Look now", look, theme::main_button)
        });
    }
    let body = body.push(space().height(18));
    window("Version and updates", "", body, buttons)
}
