//! The colours, fonts and icons. They come from TracerForge, so that the programs look related.

use iced::border::Radius;
use iced::font::{Family, Weight};
use iced::widget::{button, checkbox, container, progress_bar, scrollable, svg, text_input};
use iced::{Border, Color, Element, Font, Theme, color};
use std::collections::HashMap;
use std::sync::LazyLock;

pub const BACK: Color = color!(0x161618);
pub const PANEL: Color = color!(0x1f1f22);
pub const CARD: Color = color!(0x29292c);
pub const FOOT: Color = color!(0x2b2b2e);
pub const FIELD: Color = color!(0x232326);
pub const BUTTON: Color = color!(0x323236);
pub const PICKED: Color = color!(0x38383d);
pub const HOVERED: Color = color!(0x212124);
pub const LINE: Color = color!(0x333338);
pub const EDGE: Color = color!(0x404046);
pub const GROOVE: Color = color!(0x34343a);
pub const TEXT: Color = color!(0xe6e6e6);
pub const SOFT: Color = color!(0xc4c4c8);
pub const MUTED: Color = color!(0xaeaeb4);
pub const FAINT: Color = color!(0x85858c);
pub const SILVER: Color = color!(0xd4d4d8);
pub const INK: Color = color!(0x1c1c1f);
/// The colour of Tracer Zip. It is only for archives and packed data, and never for text.
pub const BRASS: Color = color!(0xc4963c);
/// Something needs attention.
pub const WARM: Color = color!(0xffb98a);
pub const GOOD: Color = color!(0x93cf9f);

pub const SANS: Font = Font {
    family: Family::Name("Open Sans"),
    ..Font::DEFAULT
};
pub const SANS_BOLD: Font = Font {
    weight: Weight::Semibold,
    ..SANS
};
pub const MONO: Font = Font {
    family: Family::Name("JetBrains Mono"),
    ..Font::DEFAULT
};
pub const MONO_BOLD: Font = Font {
    weight: Weight::Semibold,
    ..MONO
};
/// Small versions of the fonts, see `assets/fonts/README.md`.
pub const FONTS: [&[u8]; 4] = [
    include_bytes!("../assets/fonts/OpenSans-400.ttf"),
    include_bytes!("../assets/fonts/OpenSans-600.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-400.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-600.ttf"),
];

pub fn theme() -> Theme {
    Theme::custom(
        "Tracer Zip",
        iced::theme::Palette {
            background: BACK,
            text: TEXT,
            primary: SILVER,
            success: GOOD,
            warning: WARM,
            danger: WARM,
        },
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Back,
    Forward,
    Up,
    Arrow,
    Search,
    Minimize,
    Maximize,
    Close,
    Folder,
    Archive,
    /// A TAF archive. It has colours of its own.
    Taf,
    File,
    Text,
    Picture,
    Sound,
    Video,
    Program,
    Desktop,
    Downloads,
    Drive,
    Eye,
}

const ICONS: [(Icon, &str); 20] = [
    (Icon::Back, "M15 6l-6 6 6 6"),
    (Icon::Forward, "M9 6l6 6-6 6"),
    (Icon::Up, "M12 19V5M6 11l6-6 6 6"),
    (Icon::Arrow, "M9 6l6 6-6 6"),
    (
        Icon::Search,
        "M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13zM15.5 15.5 20 20",
    ),
    (Icon::Minimize, "M6 12h12"),
    (Icon::Maximize, "M7 7h10v10H7z"),
    (Icon::Close, "M6 6l12 12M18 6 6 18"),
    (
        Icon::Folder,
        "M3.5 18.2V6.3c0-.7.6-1.3 1.3-1.3h4.4l2.2 2.6h7.8c.7 0 1.3.6 1.3 1.3v9.3c0 .7-.6 1.3-1.3 \
         1.3H4.8c-.7 0-1.3-.6-1.3-1.3z",
    ),
    (
        Icon::Archive,
        "M5.3 4h13.4c.7 0 1.3.6 1.3 1.3v13.4c0 .7-.6 1.3-1.3 1.3H5.3c-.7 0-1.3-.6-1.3-1.3V5.3C4 \
         4.6 4.6 4 5.3 4zM12.6 7.4h3M8.4 10.5h3M12.6 13.6h3M8.4 16.7h3",
    ),
    (
        Icon::File,
        "M6 4.3c0-.5.4-.8.8-.8h6.7L18 8v11.7c0 .5-.4.8-.8.8H6.8c-.5 0-.8-.4-.8-.8zM13.3 3.7v4.5h4.5",
    ),
    (
        Icon::Text,
        "M6 4.3c0-.5.4-.8.8-.8h6.7L18 8v11.7c0 .5-.4.8-.8.8H6.8c-.5 0-.8-.4-.8-.8zM13.3 \
         3.7v4.5h4.5M9 12.7h6M9 16.3h6",
    ),
    (
        Icon::Picture,
        "M4 5.5h16v13H4zM4.5 16.5l4.7-4.7 3.6 3.6 2.2-2.2 4.7 4.7M15.2 9.2h.01",
    ),
    (
        Icon::Sound,
        "M9 17.5V6l9.5-1.7v11.5M9 17.5a2.5 2.3 0 1 1-5 0 2.5 2.3 0 0 1 5 0zM18.5 15.8a2.5 2.3 0 1 \
         1-5 0 2.5 2.3 0 0 1 5 0z",
    ),
    (Icon::Video, "M4 5.5h16v13H4zM10 9.2v5.6l4.8-2.8z"),
    (Icon::Program, "M4 5h16v14H4zM4 9h16"),
    (Icon::Desktop, "M4 5h16v11H4zM8.5 20h7M12 16v4"),
    (
        Icon::Downloads,
        "M12 4v11M7.5 10.8 12 15.3l4.5-4.5M5 19.5h14",
    ),
    (
        Icon::Drive,
        "M4 14.5 6.3 6h11.4L20 14.5V19H4zM4 14.5h16M16.5 16.8h.01",
    ),
    (
        Icon::Eye,
        "M3 12s3.3-6 9-6 9 6 9 6-3.3 6-9 6-9-6-9-6zM12 14.6a2.6 2.6 0 1 0 0-5.2 2.6 2.6 0 0 0 0 \
         5.2z",
    ),
];

static HANDLES: LazyLock<HashMap<Icon, svg::Handle>> = LazyLock::new(|| {
    ICONS
        .iter()
        .map(|(icon, path)| {
            let width = if *icon == Icon::Arrow { 2.4 } else { 1.8 };
            let image = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="{path}" fill="none" stroke="#000" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round"/></svg>"##
            );
            (*icon, svg::Handle::from_memory(image.into_bytes()))
        })
        .chain([(
            Icon::Taf,
            svg::Handle::from_memory(include_bytes!("../assets/taf-archive-small.svg").as_slice()),
        )])
        .collect()
});

pub fn icon<'a, M: 'a>(icon: Icon, size: u32, color: Color) -> Element<'a, M> {
    svg(HANDLES[&icon].clone())
        .width(size)
        .height(size)
        .style(move |_, _| svg::Style {
            color: (icon != Icon::Taf).then_some(color),
        })
        .into()
}

pub fn logo<'a, M: 'a>() -> Element<'a, M> {
    static LOGO: LazyLock<svg::Handle> = LazyLock::new(|| {
        svg::Handle::from_memory(include_bytes!("../assets/tracer-zip-icon-small.svg").as_slice())
    });
    svg(LOGO.clone()).width(22).height(22).into()
}

pub fn border(color: Color, radius: impl Into<Radius>) -> Border {
    Border {
        color,
        width: 1.0,
        radius: radius.into(),
    }
}

/// A box with a colour and nothing else.
pub fn fill(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::background(color)
}

pub fn boxed(back: Color, edge: Color, radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        border: border(edge, radius),
        ..container::background(back)
    }
}

/// It has no shadow, because iced draws it again and again when only a part of the window changes.
pub fn progress(_: &Theme) -> progress_bar::Style {
    progress_bar::Style {
        background: color!(0x151517).into(),
        bar: SILVER.into(),
        border: iced::border::rounded(2),
    }
}

pub fn dialog(_: &Theme) -> container::Style {
    container::Style {
        border: border(EDGE, 9),
        ..container::background(PANEL)
    }
}

fn button_style(back: Option<Color>, edge: Color, text: Color, radius: f32) -> button::Style {
    button::Style {
        background: back.map(Into::into),
        text_color: text,
        border: border(edge, radius),
        ..button::Style::default()
    }
}

fn dim(mut style: button::Style, status: button::Status) -> button::Style {
    if status == button::Status::Disabled {
        style.background = style.background.map(|b| b.scale_alpha(0.4));
        style.text_color = style.text_color.scale_alpha(0.4);
        style.border.color = style.border.color.scale_alpha(0.4);
    }
    style
}

/// The button for what most people want to do.
pub fn main_button(_: &Theme, status: button::Status) -> button::Style {
    let back = match status {
        button::Status::Hovered => color!(0xe9e9ed),
        _ => SILVER,
    };
    dim(
        button_style(Some(back), Color::TRANSPARENT, INK, 6.0),
        status,
    )
}

pub fn plain_button(_: &Theme, status: button::Status) -> button::Style {
    let (back, edge) = match status {
        button::Status::Hovered => (color!(0x464649), color!(0x5d5d60)),
        _ => (BUTTON, EDGE),
    };
    dim(button_style(Some(back), edge, TEXT, 6.0), status)
}

/// A button that is only a word or an icon until the mouse is over it.
pub fn quiet_button(radius: f32) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let style = match status {
            button::Status::Hovered | button::Status::Pressed => {
                button_style(Some(BUTTON), EDGE, Color::WHITE, radius)
            }
            _ => button_style(None, Color::TRANSPARENT, TEXT, radius),
        };
        dim(style, status)
    }
}

/// A line in the list of places. `is_here` marks the current one.
pub fn place_button(is_here: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let mut style = quiet_button(6.0)(theme, status);
        if is_here {
            style.background = Some(PICKED.into());
        }
        style
    }
}

/// One of several choices next to each other.
pub fn choice(is_on: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let style = if is_on {
            button_style(Some(color!(0x3a3a3f)), color!(0x4a4a50), Color::WHITE, 4.0)
        } else {
            let color = match status {
                button::Status::Hovered => Color::WHITE,
                _ => MUTED,
            };
            button_style(None, Color::TRANSPARENT, color, 4.0)
        };
        dim(style, status)
    }
}

pub fn check(_: &Theme, status: checkbox::Status) -> checkbox::Style {
    let (is_checked, is_possible) = match status {
        checkbox::Status::Active { is_checked } | checkbox::Status::Hovered { is_checked } => {
            (is_checked, true)
        }
        checkbox::Status::Disabled { is_checked } => (is_checked, false),
    };
    let alpha = if is_possible { 1.0 } else { 0.45 };
    let (back, edge) = if is_checked {
        (SILVER, SILVER)
    } else {
        (FIELD, color!(0x6b6b72))
    };
    checkbox::Style {
        background: back.scale_alpha(alpha).into(),
        icon_color: INK,
        border: border(edge.scale_alpha(alpha), 4),
        text_color: Some(TEXT.scale_alpha(alpha)),
    }
}

/// The name of a column.
pub fn word_button(_: &Theme, status: button::Status) -> button::Style {
    let color = match status {
        button::Status::Hovered => Color::WHITE,
        _ => MUTED,
    };
    button_style(None, Color::TRANSPARENT, color, 0.0)
}

pub fn field(edge: Color) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_, status| text_input::Style {
        background: FIELD.into(),
        border: border(
            match status {
                text_input::Status::Focused { .. } if edge == EDGE => color!(0x8d8d95),
                _ => edge,
            },
            6,
        ),
        icon: MUTED,
        placeholder: color!(0x96969c),
        value: TEXT,
        selection: color!(0x5a5a62),
    }
}

/// A field inside of a box that has the border already.
pub fn bare_field(theme: &Theme, status: text_input::Status) -> text_input::Style {
    text_input::Style {
        background: Color::TRANSPARENT.into(),
        border: Border::default(),
        ..field(EDGE)(theme, status)
    }
}

pub fn scroll(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let mut style = scrollable::default(theme, status);
    let is_hovered = matches!(
        status,
        scrollable::Status::Hovered {
            is_vertical_scrollbar_hovered: true,
            ..
        } | scrollable::Status::Dragged { .. }
    );
    style.vertical_rail.background = None;
    style.vertical_rail.border = Border::default();
    style.vertical_rail.scroller = scrollable::Scroller {
        background: if is_hovered {
            color!(0x6a6a72)
        } else {
            color!(0x4a4a50)
        }
        .into(),
        border: iced::border::rounded(3),
    };
    style
}
