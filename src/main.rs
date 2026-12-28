//! Tracer Zip, a file manager for archives.

// Without this, Windows opens a console next to the window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![deny(unsafe_code)]

mod app;
mod archive;
mod cut;
mod disk;
mod format;
mod jobs;
mod map;
mod paths;
mod rows;
#[cfg(test)]
mod tests;
mod theme;
mod view;

use app::App;
use iced::{Size, window};

/// The size of the window when it opens.
const SIZE: Size = Size::new(1280.0, 800.0);

fn main() -> iced::Result {
    let start = std::env::args_os().nth(1).map(Into::into);
    let mut program = iced::application(move || App::new(start.clone()), App::update, App::view)
        .title(App::title)
        .subscription(App::subscription)
        .theme(|_: &App| theme::theme())
        .default_font(theme::SANS)
        .window(window::Settings {
            size: SIZE,
            min_size: Some(Size::new(920.0, 480.0)),
            // The window has a title bar of its own, with the path and the search in it.
            decorations: false,
            icon: icon(),
            platform_specific: platform(),
            exit_on_close_request: false,
            ..window::Settings::default()
        });
    for font in theme::FONTS {
        program = program.font(font);
    }
    program.run()
}

fn icon() -> Option<window::Icon> {
    let image = include_bytes!("../assets/tracer-zip-icon-64.png");
    let mut reader = png::Decoder::new(std::io::Cursor::new(image))
        .read_info()
        .ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    window::icon::from_rgba(pixels, info.width, info.height).ok()
}

#[cfg(windows)]
fn platform() -> window::settings::PlatformSpecific {
    use window::settings::platform::CornerPreference;
    window::settings::PlatformSpecific {
        undecorated_shadow: true,
        corner_preference: CornerPreference::Round,
        ..Default::default()
    }
}

#[cfg(target_os = "linux")]
fn platform() -> window::settings::PlatformSpecific {
    window::settings::PlatformSpecific {
        application_id: "tracer-zip".into(),
        ..Default::default()
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn platform() -> window::settings::PlatformSpecific {
    Default::default()
}
