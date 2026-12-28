//! Draws the small window for a single task.

use super::{Part, frame, icon_button, job_card, thin_scroll, word};
use crate::app::{App, Dialog, Message, SMALL};
use crate::jobs::Job;
use crate::theme::{self, Icon};
use crate::updater::Updater;
use iced::widget::{column, container, mouse_area, row, space, stack, text};
use iced::{Fill, Shrink};

/// The height of the title bar, and of the line with the buttons.
const TOP: f32 = 47.0;
const FOOT: f32 = 61.0;
const MOST: f32 = 460.0;

impl App {
    pub fn small_view<'a>(&'a self, updater: &'a Updater) -> Part<'a> {
        if let Some(dialog) = self.dialog_box(updater) {
            // The rest of the title bar is there to drag the window.
            let drag = mouse_area(space().width(Fill).height(TOP)).on_press(Message::Drag);
            let drag = row![drag, space().width(46)];
            return container(stack![dialog, drag].height(Shrink))
                .style(theme::boxed(theme::FOOT, theme::EDGE, 0.0))
                .width(Fill)
                .height(Fill)
                .into();
        }
        let small = self.small.map_or("", |s| s.verb());
        let is_running = self.jobs.iter().any(Job::is_running);
        let body: Part = if let Some(name) = self.is_opening() {
            text(format!("Opening {name}")).size(13).into()
        } else if self.jobs.is_empty() {
            text("Choose a folder").size(13).into()
        } else {
            let jobs = column(self.jobs.iter().map(job_card)).spacing(6);
            thin_scroll(jobs).height(Fill).into()
        };
        let label = if is_running { "Stop" } else { "Close" };
        let style = if is_running {
            theme::plain_button
        } else {
            theme::main_button
        };
        frame(
            small,
            self.small_name(),
            icon_button(Icon::Close, "Close", Some(Message::Close)),
            body,
            row![
                space().width(Fill),
                word(label, Some(Message::Close), style)
            ],
            Message::Drag,
        )
    }

    /// How high the small window has to be for what is in it.
    pub fn small_height(&self) -> f32 {
        let body = match &self.dialog {
            Some(Dialog::Password { .. }) => 109.0,
            Some(Dialog::Existing(_) | Dialog::Space { .. }) => 94.0,
            Some(Dialog::Damaged(_)) => 109.0,
            Some(Dialog::Notice { lines, .. }) => match lines.len() {
                // Its text can be two lines.
                0 => 66.0,
                n => 100.0 + (n as f32 * 20.0 + 16.0).min(260.0),
            },
            _ => {
                let card = |j: &Job| if j.details().is_some() { 100.0 } else { 67.0 };
                let jobs: f32 = self.jobs.iter().map(card).sum();
                (jobs + 26.0).max(72.0)
            }
        };
        (TOP + body + FOOT + 2.0).clamp(SMALL.height, MOST)
    }
}
