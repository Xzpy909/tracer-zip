//! Tracer Zip, a file manager for archives.

// Without this, Windows opens a console next to the window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![deny(unsafe_code)]

mod app;
mod archive;
mod create;
mod cut;
mod disk;
mod format;
mod jobs;
mod map;
mod memory;
mod pack;
mod paths;
mod program;
mod repair;
mod rows;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_create;
#[cfg(test)]
mod tests_repair;
#[cfg(test)]
mod tests_update;
mod theme;
mod update;
mod updater;
mod view;

use iced::{Size, window};
use program::Program;

/// The size of the window when it opens.
const SIZE: Size = Size::new(1280.0, 800.0);

fn main() -> iced::Result {
    let start = std::env::args_os().nth(1);
    let is_updated = start.as_ref().is_some_and(|s| s == "--after-update");
    let start = start.filter(|_| !is_updated).map(Into::into);
    let mut program = iced::daemon(
        move || Program::new(start.clone(), is_updated),
        Program::update,
        Program::view,
    )
    .title(Program::title)
    .subscription(Program::subscription)
    .theme(|_: &Program, _| theme::theme())
    .default_font(theme::SANS);
    for font in theme::FONTS {
        program = program.font(font);
    }
    program.run()
}

/// What all windows have in common.
fn window_settings() -> window::Settings {
    window::Settings {
        // The windows have title bars of their own.
        decorations: false,
        icon: icon(),
        platform_specific: platform(),
        exit_on_close_request: false,
        ..window::Settings::default()
    }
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
