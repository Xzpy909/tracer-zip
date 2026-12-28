//! What the menu of Windows starts: the commands, and their small windows.

use crate::app::{App, Dialog, Message, SMALL, Small, To};
use crate::archive::Error;
use crate::command::Command;
use crate::create::{Create, Step, There};
use crate::jobs::State;
use crate::pack::Format;
use crate::sums::{self, Kind, Sums};
use crate::tests::{FILES, folder, settle, taf, zip};
use crate::tests_create::results;
use iced::window;
use std::fs;
use std::path::{Path, PathBuf};

fn read(arguments: &[&str], input: &[u8]) -> Command {
    Command::read(arguments.iter().map(Into::into), input)
}

fn small(small: Small, paths: &[&Path]) -> App {
    let paths = paths.iter().map(|p| (*p).to_owned()).collect();
    let (mut app, task) = App::small(window::Id::unique(), small, paths);
    settle(&mut app, task);
    app
}

fn send(app: &mut App, message: Message) {
    let task = app.update(message);
    settle(app, task);
}

#[test]
fn commands_are_read() {
    let (a, b) = (PathBuf::from("/a b"), PathBuf::from("/ü"));
    assert_eq!(read(&[], &[]), Command::Browse(None));
    assert_eq!(read(&["--after-update"], &[]), Command::AfterUpdate);
    assert_eq!(read(&["x.zip"], &[]), Command::Browse(Some("x.zip".into())));
    assert_eq!(read(&["--test"], &[]), Command::Browse(None));
    if cfg!(windows) {
        return;
    }
    let both = vec![a, b];
    assert_eq!(
        read(&["--add", "/a b", "/ü"], &[]),
        Command::Add(both.clone())
    );
    let input: Vec<u8> = "/a b\0/ü\0"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    assert_eq!(
        read(&["--add-to-taf", "--from-stdin"], &input),
        Command::Pack(Format::Taf, both)
    );
}

#[test]
fn small_windows_extract() {
    let dir = folder();
    let archive = dir.path().join("Backup.zip");
    zip(&archive, &FILES);
    // With the folder that is in the archive, there would be two.
    let app = small(Small::Extract(To::Folder), &[&archive]);
    assert!(matches!(&app.jobs[0].state, State::Done(p) if p.is_empty()));
    assert!(dir.path().join("Backup/notes.txt").is_file());

    let there = tempfile::tempdir().unwrap();
    let other = there.path().join("Other.zip");
    zip(&other, &FILES);
    let app = small(Small::Extract(To::Here), &[&other]);
    assert!(app.dialog.is_none());
    assert!(there.path().join("Moonforge/notes.txt").is_file());

    // Now everything is there already.
    let mut app = small(Small::Extract(To::Here), &[&other]);
    assert!(matches!(app.dialog, Some(Dialog::Existing(4))));
    assert!(app.small_height() >= SMALL.height);
    send(&mut app, Message::Existing(extract_tracer::Existing::Skip));
    assert!(matches!(app.jobs[0].state, State::Done(_)));
}

#[test]
fn each_archive_is_extracted_where_it_is() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let paths = [one.path().join("a.zip"), two.path().join("b.zip")];
    for path in &paths {
        zip(path, &FILES);
    }
    small(Small::Extract(To::Folder), &[&paths[0], &paths[1]]);
    assert!(one.path().join("a/notes.txt").is_file());
    assert!(two.path().join("b/notes.txt").is_file());
}

#[test]
fn small_windows_ask_for_the_password() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("Backup.taf");
    taf(&archive, Some("anvil"));
    let mut app = small(Small::Test, &[&archive]);
    assert!(matches!(app.dialog, Some(Dialog::Password { .. })));
    send(&mut app, Message::Secret("hammer".into()));
    send(&mut app, Message::Confirm);
    assert!(matches!(
        app.dialog,
        Some(Dialog::Password {
            refusal: Some(Error::WrongPassword),
            ..
        })
    ));
    send(&mut app, Message::Secret("anvil".into()));
    send(&mut app, Message::Confirm);
    assert!(app.dialog.is_none());
    assert_eq!(app.jobs[0].outcome().0, "No errors");
}

#[test]
fn small_windows_say_what_is_wrong() {
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("Backup.zip");
    fs::write(&archive, "this is no archive").unwrap();
    let app = small(Small::Extract(To::Here), &[&archive]);
    assert!(matches!(app.dialog, Some(Dialog::Notice { .. })));
    assert!(app.jobs.is_empty());
}

fn quick(source: &Path, format: Format) -> Create {
    let sources = vec![source.to_owned()];
    let (mut create, task) = Create::quick(window::Id::unique(), sources, format);
    let mut messages = results(task);
    while let Some(message) = messages.pop() {
        messages.extend(results(create.update(message)));
    }
    create
}

#[test]
fn archives_are_made_without_questions() {
    let dir = crate::tests_create::folder();
    for (format, name) in [
        (Format::Taf, "Moonforge.taf"),
        (Format::Zip, "Moonforge.zip"),
    ] {
        let create = quick(&dir.path().join("Moonforge"), format);
        assert!(matches!(&create.step, Step::Over { result: Ok(_), .. }));
        let path = dir.path().join(name);
        let before = fs::read(&path).unwrap();
        // It does not replace anything without asking.
        let create = quick(&dir.path().join("Moonforge"), format);
        assert!(matches!(create.step, Step::Asking));
        assert_eq!(create.there, There::File);
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}

#[test]
fn checksums_are_right() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("Calypso")).unwrap();
    fs::write(dir.path().join("Calypso/check.txt"), "123456789").unwrap();
    let gone = dir.path().join("gone.txt");
    let paths = vec![dir.path().join("Calypso"), gone];
    let (mut sums, task) = Sums::new(window::Id::unique(), Kind::ALL.to_vec(), paths);
    for message in results(task) {
        assert!(matches!(message, sums::Message::Done(_)));
        let _ = sums.update(message);
    }
    let files = sums.result.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(files[0].name, "Calypso/check.txt");
    // The first three are the known values for this text.
    let found = files[0].sums.as_ref().unwrap();
    assert_eq!(found[0], "CBF43926");
    assert_eq!(found[1], "995DC9BBDF1939FA");
    assert_eq!(
        found[2],
        "15e2b0d3c33891ebb0f1ef609ec419420c20e320ce94c65fbc8c3312448eb225"
    );
    assert_eq!(found[3].len(), 64);
    assert!(files[1].sums.is_err());
    assert!(
        sums.text()
            .starts_with("CRC-32\nCBF43926  Calypso/check.txt\nCRC-64\n")
    );
}
