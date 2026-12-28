//! The picture of an archive: a zip whose teeth are equal parts of the data. A tooth is as long as
//! what is left of its part after packing.

use crate::theme::{BACK, BRASS, WARM};
use iced::mouse::{self, Cursor};
use iced::widget::canvas::{self, Action, Event, Geometry, Path};
use iced::{Point, Rectangle, Renderer, Size, Theme};

/// From one tooth to the next.
const PITCH: f32 = 4.0;

pub fn teeth(width: f32) -> usize {
    ((width / PITCH) as usize).max(1)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tooth {
    Plain,
    Marked,
    Damaged,
}

pub struct Map<M> {
    /// How long each tooth is, from 0 to 1, and how it looks.
    pub teeth: Vec<(f32, Tooth)>,
    /// Gets the place of a click, from 0 to 1.
    pub on_press: fn(f32) -> M,
}

impl<M> canvas::Program<M> for Map<M> {
    type State = ();

    fn update(
        &self,
        _: &mut (),
        event: &Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<Action<M>> {
        let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event else {
            return None;
        };
        let at = cursor.position_in(bounds)?;
        let share = at.x / (self.teeth.len() as f32 * PITCH);
        Some(Action::publish((self.on_press)(share)).and_capture())
    }

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: Cursor,
    ) -> Vec<Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let back = Path::rounded_rectangle(Point::ORIGIN, bounds.size(), 4.into());
        frame.fill(&back, BACK);
        let has_marked = self.teeth.iter().any(|(_, t)| *t == Tooth::Marked);
        for (i, (share, tooth)) in self.teeth.iter().enumerate() {
            let color = match tooth {
                Tooth::Damaged => WARM,
                Tooth::Plain if has_marked => BRASS.scale_alpha(0.42),
                _ => BRASS,
            };
            let length = match tooth {
                Tooth::Damaged => bounds.height,
                _ => ((share * bounds.height / 2.0).round() * 2.0).max(2.0),
            };
            let corner = Point::new(i as f32 * PITCH, (bounds.height - length) / 2.0);
            frame.fill_rectangle(corner, Size::new(PITCH - 1.0, length), color);
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, _: &(), bounds: Rectangle, cursor: Cursor) -> mouse::Interaction {
        if cursor.is_over(bounds) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }
}
