//! Tracer Zip, a file manager for archives.

// Without this, Windows opens a console next to the window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![deny(unsafe_code)]

mod app;
mod archive;
mod command;
mod create;
mod cut;
mod disk;
mod format;
mod jobs;
mod map;
mod memory;
mod names;
mod pack;
mod paths;
mod program;
mod repair;
mod rows;
mod sums;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_command;
#[cfg(test)]
mod tests_create;
#[cfg(test)]
mod tests_failures;
#[cfg(test)]
mod tests_passwords;
#[cfg(test)]
mod tests_repair;
#[cfg(test)]
mod tests_update;
mod theme;
mod update;
mod updater;
mod view;

use command::Command;
use iced::{Size, window};
use program::Program;

/// The size of the window when it opens.
const SIZE: Size = Size::new(1280.0, 800.0);

fn main() -> iced::Result {
    let command = Command::read(std::env::args_os().skip(1), std::io::stdin());
    let mut program = iced::daemon(
        move || Program::new(command.clone()),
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
