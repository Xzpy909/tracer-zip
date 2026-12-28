//! The picture of an archive: a zip whose teeth are equal parts of the data. A tooth is as long as
//! what is left of its part after packing.

use crate::theme::{BACK, BRASS, WARM};
use iced::mouse::{self, Cursor};
use iced::widget::canvas::{self, Action, Event, Geometry, Path};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme, color};

/// From one tooth to the next.
const PITCH: f32 = 4.0;
/// Data that was not looked at yet, and the place where the work is.
const REST: Color = color!(0x55555c);
const SLIDER: Color = color!(0xececf0);

pub fn teeth(width: f32) -> usize {
    ((width / PITCH) as usize).max(1)
}

fn tooth(frame: &mut canvas::Frame, i: usize, share: f32, height: f32, color: Color) {
    let length = ((share * height / 2.0).round() * 2.0).max(2.0);
    let corner = Point::new(i as f32 * PITCH, (height - length) / 2.0);
    frame.fill_rectangle(corner, Size::new(PITCH - 1.0, length), color);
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
            let share = if *tooth == Tooth::Damaged {
                1.0
            } else {
                *share
            };
            self::tooth(&mut frame, i, share, bounds.height, color);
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

/// The picture of an archive that is being made. The teeth are the same as in [`Map`], and those of
/// the data that comes later are grey.
pub struct Trace {
    pub count: usize,
    /// How long the teeth are of which this is known, from 0 to 1.
    pub shares: Vec<f32>,
    /// Whether the last one is the current one.
    pub is_running: bool,
}

impl<M> canvas::Program<M> for Trace {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: Cursor,
    ) -> Vec<Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let back = Path::rounded_rectangle(Point::ORIGIN, bounds.size(), 5.into());
        frame.fill(&back, BACK);
        let at = self.shares.len();
        for i in 0..self.count {
            let (share, color) = match self.shares.get(i) {
                Some(share) => (*share, BRASS),
                None if i == at && self.is_running => (1.0, SLIDER),
                None => (1.0, REST),
            };
            tooth(&mut frame, i, share, bounds.height, color);
        }
        vec![frame.into_geometry()]
    }
}

/// Teeth that are all the same, for what a profile leaves.
pub struct Sample {
    pub share: f32,
    pub is_on: bool,
}

impl<M> canvas::Program<M> for Sample {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: Cursor,
    ) -> Vec<Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let color = if self.is_on { BRASS } else { REST };
        for i in 0..teeth(bounds.width + 1.0) {
            tooth(&mut frame, i, self.share, bounds.height, color);
        }
        vec![frame.into_geometry()]
    }
}
