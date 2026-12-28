//! Draws the window with checksums.

use super::{Part as AnyPart, frame, icon_button, thin_scroll, word};
use crate::cut::cut;
use crate::format;
use crate::sums::{Message, Summed, Sums};
use crate::theme::{self, Icon, MONO, SANS, SANS_BOLD};
use iced::widget::{button, column, container, progress_bar, row, space, text};
use iced::{Center, Fill};
use std::sync::atomic::Ordering::Relaxed;

type Part<'a> = AnyPart<'a, Message>;

/// More files than this only get in the way. "Copy all" has them.
const MOST: usize = 200;

impl Sums {
    pub fn view(&self) -> Part<'_> {
        let close = || word("Close", Some(Message::Close), theme::plain_button);
        let (body, foot): (Part, _) = match &self.result {
            None => {
                let done = self.progress.done.load(Relaxed);
                let total = self.progress.total.load(Relaxed);
                let share = done as f32 / total.max(1) as f32;
                let bar = progress_bar(0.0..=1.0, share)
                    .girth(4)
                    .style(theme::progress);
                let about = format!("{} of {}", format::size(done), format::size(total));
                let about = text(about).size(13).color(theme::MUTED);
                let stop = word("Stop", Some(Message::Close), theme::plain_button);
                (
                    column![text("Reading the files").size(13), bar, about]
                        .spacing(9)
                        .into(),
                    row![space().width(Fill), stop],
                )
            }
            Some(Err(e)) => (
                text(e.to_string()).size(13).into(),
                row![space().width(Fill), close()],
            ),
            Some(Ok(files)) => {
                let shown = files.iter().take(MOST).map(|f| self.file(f));
                let more = files.len().saturating_sub(MOST);
                let more = (more > 0).then(|| {
                    text(format!("and {more} more"))
                        .size(13)
                        .color(theme::MUTED)
                });
                let list = column(shown).push(more).spacing(14);
                let list = container(list).padding(iced::padding::right(12).bottom(16));
                let hint = if self.copied.is_some() {
                    "Copied."
                } else {
                    "Click a checksum to copy it."
                };
                (
                    thin_scroll(list).height(Fill).into(),
                    row![
                        text(hint).size(13).color(theme::MUTED).width(Fill),
                        close(),
                        word("Copy all", Some(Message::CopyAll), theme::main_button),
                    ],
                )
            }
        };
        frame(
            "Checksums",
            self.about(),
            icon_button(Icon::Close, "Close", Some(Message::Close)),
            body,
            foot,
            Message::Drag,
        )
    }

    fn file<'a>(&'a self, file: &'a Summed) -> Part<'a> {
        let name = cut(&file.name, 13.0, SANS_BOLD, theme::TEXT);
        let sums = match &file.sums {
            Ok(sums) => sums,
            Err(e) => {
                return column![name, cut(e, 13.0, SANS, theme::WARM)]
                    .spacing(4)
                    .into();
            }
        };
        let sums = self.kinds.iter().zip(sums).map(|(kind, sum)| {
            let is_copied = self.copied.as_ref() == Some(sum);
            let color = if is_copied { theme::GOOD } else { theme::TEXT };
            let label = row![
                text(kind.name()).size(12).color(theme::MUTED).width(66),
                text(sum).size(12).font(MONO).color(color),
            ]
            .align_y(Center);
            button(container(label).center_y(Fill))
                .on_press(Message::Copy(sum.clone()))
                .style(theme::quiet_button(5.0))
                .width(Fill)
                .height(24)
                .padding([0, 6])
                .into()
        });
        column![name, column(sums)].spacing(3).into()
    }
}
