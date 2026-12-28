//! The small windows over the file manager.

use super::{Part, icon_button, line, thin_scroll, word};
use crate::app::{App, Dialog, Message, SECRET};
use crate::cut::cut;
use crate::disk::BIN;
use crate::format;
use crate::theme::{self, Icon, MONO, SANS, SANS_BOLD, icon};
use crate::updater::Updater;
use extract_tracer::Existing;
use iced::widget::{button, column, container, mouse_area, opaque, row, space, text, text_input};
use iced::{Center, Color, Fill};

impl App {
    /// The dialog, if there is one.
    pub(super) fn dialog_box<'a>(&'a self, updater: &'a Updater) -> Option<Part<'a>> {
        let dialog = match self.dialog.as_ref()? {
            Dialog::Password {
                path,
                verb,
                secret,
                is_shown,
                is_wrong,
                is_checking,
            } => {
                let edge = if *is_wrong { theme::WARM } else { theme::EDGE };
                let field = text_input("Password", secret)
                    .id(SECRET)
                    .secure(!*is_shown)
                    .on_input(Message::Secret)
                    .on_submit(Message::Confirm)
                    .font(MONO)
                    .size(12)
                    .padding([6, 9])
                    .style(theme::field(edge));
                let eye = if *is_shown {
                    Color::WHITE
                } else {
                    theme::MUTED
                };
                let show = button(container(icon(Icon::Eye, 16, eye)).center(Fill))
                    .on_press(Message::ShowSecret)
                    .style(theme::plain_button)
                    .width(34)
                    .height(30)
                    .padding(0);
                let note = if *is_wrong {
                    "This is not the password of the archive."
                } else {
                    ""
                };
                let body = column![
                    text("This archive has a password.").size(13),
                    space().height(8),
                    row![field, show].spacing(8),
                    space().height(7),
                    text(note).size(12).color(theme::WARM),
                    space().height(12),
                ];
                let send = (!secret.is_empty() && !is_checking).then_some(Message::Confirm);
                let label = if *is_checking { "Checking" } else { verb };
                window(
                    verb,
                    path.file_name().unwrap_or_default().to_string_lossy(),
                    body,
                    vec![
                        word("Cancel", Some(Message::Cancel), theme::plain_button),
                        word(label, send, theme::main_button),
                    ],
                )
            }
            Dialog::Existing(count) => {
                let (are, them) = match count {
                    1 => ("file is", "it"),
                    _ => ("files are", "them"),
                };
                let body = column![
                    text(format!("{count} {are} there already.")).size(13),
                    space().height(8),
                    text(format!(
                        "Replace {them} with those from the archive, keep both under different \
                         names, or leave {them} as before?"
                    ))
                    .size(13)
                    .color(theme::MUTED),
                    space().height(16),
                ];
                let choose = |e| Some(Message::Existing(e));
                window(
                    "Extract",
                    "",
                    body,
                    vec![
                        word("Cancel", Some(Message::Cancel), theme::quiet_button(6.0)),
                        word("Skip", choose(Existing::Skip), theme::plain_button),
                        word("Replace", choose(Existing::Replace), theme::plain_button),
                        word("Keep both", choose(Existing::KeepBoth), theme::main_button),
                    ],
                )
            }
            Dialog::Delete(keys) => {
                let question = match &keys[..] {
                    [key] => format!("Delete {}?", key.name),
                    keys => format!("Delete {}?", format::count(keys.len(), "item")),
                };
                let them = if keys.len() == 1 { "it" } else { "them" };
                let body = column![
                    text(question).size(13),
                    space().height(8),
                    text(format!("You can get {them} back from the {BIN}."))
                        .size(13)
                        .color(theme::MUTED),
                    space().height(16),
                ];
                window(
                    "Delete",
                    "",
                    body,
                    vec![
                        word("Cancel", Some(Message::Cancel), theme::plain_button),
                        word("Delete", Some(Message::Confirm), theme::main_button),
                    ],
                )
            }
            Dialog::TooNew(name) => super::update::too_new(name, updater),
            Dialog::News => super::update::news(updater),
            Dialog::About => super::update::about(updater),
            Dialog::Damaged(path) => {
                let body = column![
                    text("This archive is too damaged to open it.").size(13),
                    space().height(8),
                    text(
                        "If it has recovery data, Tracer Zip can perhaps repair it. This writes a \
                         new file next to it, and does not change the damaged one."
                    )
                    .size(13)
                    .color(theme::MUTED),
                    space().height(16),
                ];
                window(
                    "Damaged",
                    path.file_name().unwrap_or_default().to_string_lossy(),
                    body,
                    vec![
                        word("Cancel", Some(Message::Cancel), theme::plain_button),
                        word("Try to repair", Some(Message::Confirm), theme::main_button),
                    ],
                )
            }
            Dialog::Notice {
                title,
                text: about,
                lines,
            } => {
                /// More than this is no help to anyone.
                const MOST: usize = 500;
                let mut body = column![text(about).size(13), space().height(12)];
                if !lines.is_empty() {
                    let rest = lines.len().saturating_sub(MOST);
                    let rest = (rest > 0).then(|| format!("and {rest} more"));
                    let lines = lines.iter().take(MOST).cloned().chain(rest);
                    let list = column(
                        lines.map(|l| text(l).size(12).font(MONO).color(theme::SOFT).into()),
                    )
                    .spacing(4)
                    .padding(10);
                    let list = container(thin_scroll(list))
                        .style(theme::boxed(theme::BACK, theme::LINE, 6.0))
                        .width(Fill)
                        .max_height(260);
                    body = body.push(list).push(space().height(16));
                }
                window(
                    title,
                    "",
                    body,
                    vec![word("Close", Some(Message::Confirm), theme::main_button)],
                )
            }
        };
        Some(dialog)
    }

    /// The dialog, over everything else in the window.
    pub(super) fn dialog<'a>(&'a self, updater: &'a Updater) -> Option<Part<'a>> {
        let dialog = self.dialog_box(updater)?;
        let dim = container(opaque(dialog))
            .style(theme::fill(Color::BLACK.scale_alpha(0.5)))
            .center(Fill);
        // Nothing below reacts to the mouse, but the window can still be moved.
        let dim = opaque(dim);
        Some(
            column![
                mouse_area(space().width(Fill).height(0)).on_press(Message::Drag),
                dim
            ]
            .into(),
        )
    }
}

pub(super) fn window<'a>(
    title: &'a str,
    name: impl Into<std::borrow::Cow<'a, str>>,
    body: impl Into<Part<'a>>,
    buttons: Vec<Part<'a>>,
) -> Part<'a> {
    let name = cut(name, 13.0, SANS, theme::MUTED);
    let top = row![
        theme::logo(),
        cut(title, 13.0, SANS_BOLD, theme::TEXT),
        container(name).width(Fill),
        icon_button(Icon::Close, "Close", Some(Message::Cancel)),
    ]
    .spacing(12)
    .align_y(Center);
    let foot = row![space().width(Fill)]
        .extend(buttons)
        .spacing(8)
        .align_y(Center);
    let foot = container(foot)
        .style(|_| container::Style {
            border: iced::border::rounded(iced::border::bottom(8)),
            ..container::background(theme::FOOT)
        })
        .padding(iced::padding::left(24).right(16))
        .width(Fill)
        .center_y(60);
    let window = column![
        container(top)
            .padding(iced::padding::left(12).right(8))
            .width(Fill)
            .center_y(46),
        line(),
        container(body).padding(iced::padding::horizontal(24).top(16)),
        line(),
        foot,
    ];
    container(window)
        .style(theme::dialog)
        .padding(1)
        .width(440)
        .into()
}
