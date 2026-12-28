//! Text in a single line that ends with `…` if there is not enough space for it.

use iced::advanced::text::{self, Paragraph as _, Renderer as _};
use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Layout, Widget, layout, mouse, renderer};
use iced::{Color, Element, Font, Length, Point, Rectangle, Renderer, Size, Theme, alignment};
use std::borrow::Cow;

type Paragraph = <Renderer as text::Renderer>::Paragraph;

pub struct Cut<'a> {
    text: Cow<'a, str>,
    size: f32,
    font: Font,
    color: Color,
}

/// `size` is that of the letters. A line is 18 pixels high.
pub fn cut<'a>(text: impl Into<Cow<'a, str>>, size: f32, font: Font, color: Color) -> Cut<'a> {
    Cut {
        text: text.into(),
        size,
        font,
        color,
    }
}

const HEIGHT: f32 = 18.0;
/// A space that is kept at the start and the end of a line.
///
/// Some letters, such as an f at the end, are a little wider than the space that they take. iced
/// does not know that when it draws only what has changed, and leaves specks behind when the text
/// moves. So each text is laid out with a space at both ends, where such letters have room. They
/// stand outside of the bounds of the widget.
const SPACE: char = '\u{a0}';

#[derive(Default)]
struct State {
    /// What was laid out last, and in which width.
    text: String,
    width: f32,
    font: Option<(Font, f32)>,
    paragraph: Paragraph,
    /// The width of the space at each end.
    space: f32,
}

impl Cut<'_> {
    fn paragraph(&self, content: &str) -> Paragraph {
        Paragraph::with_text(text::Text {
            content: &format!("{SPACE}{content}{SPACE}"),
            bounds: Size::INFINITE,
            size: self.size.into(),
            line_height: text::LineHeight::Absolute(HEIGHT.into()),
            font: self.font,
            align_x: text::Alignment::Left,
            align_y: alignment::Vertical::Top,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::None,
        })
    }

    /// `width` includes the spaces.
    fn fitting(&self, width: f32) -> Paragraph {
        // Names can have line breaks on Unix, and archives can have anything.
        let line: String = self
            .text
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let whole = self.paragraph(&line);
        if whole.min_width() <= width {
            return whole;
        }
        let ends: Vec<_> = line.char_indices().map(|(i, _)| i).collect();
        let shorter = |n: usize| {
            let start = line[..ends[n]].trim_end();
            self.paragraph(&format!("{start}…"))
        };
        // The first number of letters that is too much.
        let (mut low, mut high) = (0, ends.len());
        while low < high {
            let middle = (low + high) / 2;
            if shorter(middle).min_width() <= width {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        shorter(low.saturating_sub(1))
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Cut<'_> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn layout(&mut self, tree: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        let state: &mut State = tree.state.downcast_mut();
        let width = limits.max().width;
        let font = Some((self.font, self.size));
        if state.text != self.text || state.width != width || state.font != font {
            let space = self.paragraph("").min_width() / 2.0;
            *state = State {
                text: self.text.to_string(),
                width,
                font,
                paragraph: self.fitting(width + 2.0 * space),
                space,
            };
        }
        layout::Node::new(limits.resolve(
            Length::Shrink,
            Length::Shrink,
            Size::new(
                (state.paragraph.min_width() - 2.0 * state.space).ceil(),
                HEIGHT,
            ),
        ))
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state: &State = tree.state.downcast_ref();
        let bounds = layout.bounds();
        if let Some(clip) = bounds.expand([0.0, state.space]).intersection(viewport) {
            let position = Point::new(bounds.x - state.space, bounds.y);
            renderer.fill_paragraph(&state.paragraph, position, self.color, clip);
        }
    }
}

impl<'a, Message: 'a> From<Cut<'a>> for Element<'a, Message> {
    fn from(cut: Cut<'a>) -> Self {
        Element::new(cut)
    }
}
