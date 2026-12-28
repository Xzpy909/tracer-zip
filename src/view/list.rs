//! The files of a folder, and the picture of an archive below them.

use super::{Part, thin_scroll};
use crate::app::{App, LIST, Message, RENAME, ROW};
use crate::archive::Archive;
use crate::cut::cut;
use crate::format;
use crate::map::{Map, Tooth, teeth};
use crate::rows::{Column, Row};
use crate::theme::{self, Icon, MONO, MONO_BOLD, SANS, icon};
use iced::border::Radius;
use iced::widget::{
    button, canvas, column, container, mouse_area, pin, responsive, row, space, stack, text,
    text_input,
};
use iced::{Border, Center, Color, Fill, Length, Right};
use std::ops::Range;

/// In a window that is not wider than this, the names need the space of the bars.
const NARROW: f32 = 1100.0;

/// How wide the columns are, apart from the name.
fn width(column: Column, is_narrow: bool) -> Length {
    match column {
        Column::Name => Fill,
        Column::Modified => 160.into(),
        Column::Type => 150.into(),
        Column::Size | Column::Packed => 108.into(),
        Column::Ratio if is_narrow => 72.into(),
        Column::Ratio => 184.into(),
    }
}

/// Rows that are drawn above and below what can be seen, so that fast scrolling shows no gaps.
const MORE: usize = 4;

impl App {
    fn is_narrow(&self) -> bool {
        self.window.width < NARROW
    }

    fn columns(&self) -> &'static [Column] {
        match &self.archive {
            Some(a) if a.format.has_packed_sizes() => &[
                Column::Name,
                Column::Modified,
                Column::Size,
                Column::Packed,
                Column::Ratio,
            ],
            _ => &[Column::Name, Column::Modified, Column::Type, Column::Size],
        }
    }

    /// The selected rows, and the one that the mouse is on.
    pub(super) fn marked_rows(&self) -> impl Iterator<Item = &Row> {
        let hovered = self.hovered.and_then(|i| self.shown.get(i));
        self.picked_rows().chain(hovered.map(|i| &self.rows[*i]))
    }

    pub(super) fn list(&self) -> Part<'_> {
        let head = row(self.columns().iter().map(|c| self.head(*c)))
            .height(32)
            .align_y(Center)
            .padding([0, 8]);
        // Only the rows that can be seen are made, however many there are.
        let first = ((self.scrolled / ROW) as usize)
            .saturating_sub(MORE)
            .min(self.shown.len());
        let count = (self.window.height / ROW) as usize + 2 * MORE;
        let last = (first + count).min(self.shown.len());
        let rows = column![space().height(first as f32 * ROW)]
            .extend((first..last).map(|i| self.row(i)))
            .push(space().height((self.shown.len() - last) as f32 * ROW))
            .padding(iced::padding::horizontal(8).bottom(8));
        let list = if self.shown.is_empty() {
            let note = match (self.rows.is_empty(), &self.free) {
                // Nothing was read yet.
                (true, None) => "",
                (true, _) => "This folder is empty.",
                _ => "Nothing here has this name.",
            };
            let note = text(note).size(13).color(theme::MUTED);
            container(note).padding([14, 18]).height(Fill).into()
        } else {
            Part::from(
                thin_scroll(rows)
                    .id(LIST)
                    .on_scroll(Message::Scrolled)
                    .height(Fill),
            )
        };
        mouse_area(column![head, list].width(Fill).height(Fill))
            .on_press(Message::PickNone)
            .into()
    }

    fn head(&self, column: Column) -> Part<'_> {
        let name = match column {
            Column::Name => "Name",
            Column::Modified => "Modified",
            Column::Type => "Type",
            Column::Size => "Size",
            Column::Packed => "Packed",
            Column::Ratio => "Ratio",
        };
        let arrow = match (self.order == column, self.is_reversed) {
            (false, _) => "",
            (true, false) => "↑",
            (true, true) => "↓",
        };
        let is_number = matches!(column, Column::Size | Column::Packed | Column::Ratio);
        let words = if is_number {
            [arrow, name]
        } else {
            [name, arrow]
        };
        let words = row(words
            .into_iter()
            .filter(|w| !w.is_empty())
            .map(|w| text(w).size(12).into()))
        .spacing(6);
        let head = button(words)
            .on_press(Message::Sort(column))
            .style(theme::word_button)
            .padding(0);
        let cell = container(head)
            .padding([0, 10])
            .width(width(column, self.is_narrow()));
        if is_number {
            cell.align_x(Right).into()
        } else {
            cell.into()
        }
    }

    fn row(&self, i: usize) -> Part<'_> {
        let is_picked = |i: Option<usize>| {
            let row = i.and_then(|i| self.shown.get(i)).map(|i| &self.rows[*i]);
            row.is_some_and(|r| self.picked.contains(&r.key))
        };
        let row_data = &self.rows[self.shown[i]];
        let is_on = is_picked(Some(i));
        let soft = if is_on { theme::SILVER } else { theme::MUTED };
        let cells = self.columns().iter().map(|c| self.cell(row_data, *c, soft));
        let back = match (is_on, self.hovered == Some(i)) {
            (true, _) => theme::PICKED,
            (_, true) => theme::HOVERED,
            _ => Color::TRANSPARENT,
        };
        // Selected rows next to each other look like one box.
        let top = if is_on && is_picked(i.checked_sub(1)) {
            0
        } else {
            6
        };
        let bottom = if is_on && is_picked(Some(i + 1)) {
            0
        } else {
            6
        };
        let content =
            container(row(cells).height(ROW).align_y(Center)).style(move |_| container::Style {
                border: Border {
                    radius: Radius::default().top(top).bottom(bottom),
                    ..Border::default()
                },
                ..container::background(back)
            });
        mouse_area(content)
            .on_press(Message::Pick(i))
            .on_double_click(Message::Enter(i))
            .on_enter(Message::Hover(i))
            .on_exit(Message::Leave(i))
            .into()
    }

    fn cell<'a>(&'a self, data: &'a Row, column: Column, soft: Color) -> Part<'a> {
        let number = |text: String| Part::from(cut(text, 12.0, MONO, soft));
        let size = |bytes: Option<u64>| number(bytes.map(format::size).unwrap_or_default());
        let (content, is_number): (Part, bool) = match column {
            Column::Name => (self.name(data), false),
            Column::Modified => {
                let time = data.modified.map(format::time).unwrap_or_default();
                (number(time), false)
            }
            Column::Type => (cut(data.kind().1, 13.0, SANS, soft).into(), false),
            Column::Size => (size(data.size), true),
            Column::Packed => (size(data.packed), true),
            Column::Ratio => (
                data.share()
                    .map(|share| {
                        let percent = number(format!("{:.0}%", share * 100.0));
                        row![
                            (!self.is_narrow()).then(|| ratio(share as f32)),
                            container(percent).width(34).align_x(Right)
                        ]
                        .spacing(10)
                        .align_y(Center)
                    })
                    .unwrap_or_else(|| row![])
                    .into(),
                true,
            ),
        };
        let cell = container(content)
            .padding([0, 10])
            .width(width(column, self.is_narrow()));
        if is_number {
            cell.align_x(Right).into()
        } else {
            cell.into()
        }
    }

    fn name<'a>(&'a self, data: &'a Row) -> Part<'a> {
        let (kind, _) = data.kind();
        let color = match kind {
            Icon::Archive => theme::BRASS,
            Icon::Folder => theme::SILVER,
            _ => Color::from_rgb8(0x96, 0x96, 0x9c),
        };
        let name: Part = match &self.renaming {
            Some((key, name)) if *key == data.key => text_input("Name", name)
                .id(RENAME)
                .on_input(Message::NewName)
                .on_submit(Message::Renamed)
                .size(13)
                .padding([2, 5])
                .style(theme::field(theme::EDGE))
                .into(),
            _ => cut(&data.key.name, 13.0, SANS, theme::TEXT).into(),
        };
        let mark =
            (self.damaged.contains(&data.key)).then(|| text("damaged").size(12).color(theme::WARM));
        row![icon(kind, 17, color), container(name).width(Fill), mark]
            .spacing(10)
            .align_y(Center)
            .into()
    }

    /// How the archive is filled, with the names of what is in this folder.
    pub(super) fn map<'a>(&'a self, archive: &'a Archive) -> Part<'a> {
        let sizes = column![
            text(format::size(archive.packed)).size(17).font(MONO_BOLD),
            text(format!("packed from {}", format::size(archive.size)))
                .size(12)
                .color(theme::MUTED),
        ]
        .width(148);
        let picture = responsive(move |area| {
            let count = teeth(area.width);
            let total = archive.size.max(1) as f64;
            // The numbers of the teeth that some data is in, which are always one at least.
            let range = |(from, to): (u64, u64)| -> Range<usize> {
                let at = |byte: u64| byte as f64 / total * count as f64;
                let first = (at(from) as usize).min(count - 1);
                first..(at(to).ceil() as usize).clamp(first + 1, count)
            };
            let shares = archive.shares(count);
            let mut teeth: Vec<_> = shares.into_iter().map(|s| (s, Tooth::Plain)).collect();
            let has_data = |span: &(u64, u64)| span.0 < span.1;
            for span in self.marked_rows().map(|r| r.span).filter(has_data) {
                teeth[range(span)]
                    .iter_mut()
                    .for_each(|t| t.1 = Tooth::Marked);
            }
            for span in self.damaged_spans.iter().copied().filter(has_data) {
                teeth[range(span)]
                    .iter_mut()
                    .for_each(|t| t.1 = Tooth::Damaged);
            }
            let map = canvas(Map {
                teeth,
                on_press: Message::PickAt,
            })
            .width(Fill)
            .height(40);
            // In the order of the archive. Folders can be mixed up in it, and then only the first of
            // those that would cover each other has a name.
            let mut order: Vec<_> = self.shown.iter().enumerate().collect();
            order.sort_by_key(|(_, n)| self.rows[**n].span);
            let mut free = 0;
            let names = order.into_iter().filter_map(move |(i, n)| {
                let data = &self.rows[*n];
                if data.span.0 < free {
                    return None;
                }
                let at = |byte: u64| (byte as f64 / total * area.width as f64) as f32;
                let (x, end) = (at(data.span.0), at(data.span.1));
                (end - x > 49.0).then(|| {
                    free = data.span.1;
                    let is_on = self.hovered == Some(i) || self.picked.contains(&data.key);
                    let (edge, color) = if is_on {
                        (theme::SILVER, theme::TEXT)
                    } else {
                        (Color::from_rgb8(0x4a, 0x4a, 0x50), theme::MUTED)
                    };
                    let edge = container(space())
                        .style(theme::fill(edge))
                        .width(Fill)
                        .height(1);
                    let name = column![edge, cut(&data.key.name, 11.0, SANS, color)];
                    pin(name.width(end - x - 3.0)).x(x).y(44).into()
                })
            });
            let all = stack![space().width(Fill).height(62), map];
            all.extend(names).into()
        });
        let map = row![sizes, container(picture).height(62)].spacing(20);
        let map = container(map)
            .style(theme::fill(theme::PANEL))
            .padding(iced::padding::all(13).bottom(9).left(18).right(16))
            .width(Fill);
        map.into()
    }
}

/// A bar that shows how much is left after packing.
fn ratio<'a>(share: f32) -> Part<'a> {
    const WIDTH: f32 = 92.0;
    let bar = |width: f32, color: Color| {
        container(space())
            .style(move |_| container::Style {
                border: iced::border::rounded(3),
                ..container::background(color)
            })
            .width(width)
            .height(6)
    };
    stack![
        bar(WIDTH, theme::GROOVE),
        bar((WIDTH * share).max(3.0), theme::BRASS)
    ]
    .into()
}
