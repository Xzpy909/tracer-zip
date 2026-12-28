//! Uses the program as a whole, with real archives in temporary folders.

use crate::app::{App, Dialog, Message, Place};
use crate::archive::{Archive, Error};
use crate::jobs::State;
use crate::paths::Key;
use crate::update::Kind;
use crate::updater::Updater;
use archive_tracer::{FileOptions, ZipWriter};
use extract_tracer::Existing;
use iced::futures::{StreamExt, executor::block_on};
use iced::{Task, window};
use iced_test::runtime::{Action, task::into_stream};
use std::fs;
use std::path::{Path, PathBuf};
use taf_tracer::{ArchiveWriter, WriteOptions};
use tempfile::TempDir;

/// Sends a message, and everything that comes of it.
pub fn send(app: &mut App, message: Message) {
    let task = app.update(message);
    settle(app, task);
}

pub fn settle(app: &mut App, task: Task<Message>) {
    let Some(mut stream) = into_stream(task) else {
        return;
    };
    let mut messages = Vec::new();
    block_on(async {
        while let Some(action) = stream.next().await {
            // The others are for the window, which is not there.
            if let Action::Output(message) = action {
                messages.push(message);
            }
        }
    });
    for message in messages {
        send(app, message);
    }
}

pub fn start(path: &Path) -> App {
    let (mut app, task) = App::new(window::Id::unique(), Some(path.to_owned()));
    settle(&mut app, task);
    app
}

pub fn names(app: &App) -> Vec<&str> {
    app.shown_rows().map(|r| &r.key.name[..]).collect()
}

pub fn pick(app: &mut App, names: &[&str]) {
    app.picked = app
        .shown_rows()
        .map(|r| r.key.clone())
        .filter(|k| names.contains(&&k.name[..]))
        .collect();
    assert_eq!(app.picked.len(), names.len());
}

fn enter(app: &mut App, name: &str) {
    let row = app.shown_rows().position(|r| r.key.name == name).unwrap();
    send(app, Message::Enter(row));
}

pub const FILES: [(&str, &str); 4] = [
    ("Moonforge/levels/harbor.level", "water"),
    ("Moonforge/levels/deep/canal.level", "more water"),
    ("Moonforge/notes.txt", "a forge on the moon"),
    ("Moonforge/readme.txt", "read this"),
];

pub fn zip(path: &Path, files: &[(&str, &str)]) {
    let mut zip = ZipWriter::create(path).unwrap();
    for (name, data) in files {
        let options = FileOptions::default();
        zip.add_file(name, &options, data.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

/// A tar archive, which archive-tracer cannot make yet.
pub fn tar(path: &Path, files: &[(&str, &str)]) {
    let mut out = Vec::new();
    for (name, data) in files {
        let mut head = [0; 512];
        head[..name.len()].copy_from_slice(name.as_bytes());
        head[100..108].copy_from_slice(b"0000644\0");
        let size = format!("{:011o}\0", data.len());
        head[124..136].copy_from_slice(size.as_bytes());
        head[136..148].copy_from_slice(b"00000000000\0");
        head[156] = b'0';
        head[257..265].copy_from_slice(b"ustar\x0000");
        head[148..156].fill(b' ');
        let sum: u32 = head.iter().map(|b| *b as u32).sum();
        head[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        out.extend(head);
        out.extend(data.as_bytes());
        out.resize(out.len().next_multiple_of(512), 0);
    }
    out.resize(out.len() + 1024, 0);
    fs::write(path, out).unwrap();
}

pub fn taf(path: &Path, password: Option<&str>) {
    let folder = tempfile::tempdir().unwrap();
    write_files(folder.path());
    let mut options = WriteOptions::default();
    options.password = password.map(Into::into);
    let mut taf = ArchiveWriter::create(path, &options).unwrap();
    let report = taf
        .add_tree(folder.path().join("Moonforge"), "Moonforge")
        .unwrap();
    assert!(report.skipped.is_empty());
    taf.finish().unwrap();
}

pub fn write_files(folder: &Path) {
    for (name, data) in FILES {
        let path = folder.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }
}

pub fn read(path: PathBuf) -> String {
    fs::read_to_string(path).unwrap()
}

/// A folder with `Moonforge.zip`, `Moonforge.taf` and `Moonforge.tar`.
pub fn folder() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    zip(&dir.path().join("Moonforge.zip"), &FILES);
    taf(&dir.path().join("Moonforge.taf"), None);
    tar(&dir.path().join("Moonforge.tar"), &FILES);
    dir
}

#[test]
fn walks_through_folders_and_archives() {
    let dir = folder();
    fs::create_dir(dir.path().join("Whiplash")).unwrap();
    let mut app = start(dir.path());
    assert!(!app.can_go_back());
    for name in ["Moonforge.zip", "Moonforge.taf", "Moonforge.tar"] {
        enter(&mut app, name);
        // It opens at what is in its only folder.
        assert_eq!(names(&app), ["levels", "notes.txt", "readme.txt"], "{name}");
        enter(&mut app, "levels");
        assert_eq!(names(&app), ["deep", "harbor.level"]);
        send(&mut app, Message::Up);
        // Where one was is selected.
        let levels = Key {
            name: "levels".into(),
            is_dir: true,
        };
        assert!(app.picked.contains(&levels));
        send(&mut app, Message::Up);
        assert_eq!(names(&app), ["Moonforge"]);
        send(&mut app, Message::Up);
        assert_eq!(app.place, Place::Folder(dir.path().to_owned()));
    }
    send(&mut app, Message::Back);
    assert_eq!(names(&app), ["Moonforge"]);
    send(&mut app, Message::Forward);
    assert_eq!(names(&app)[0], "Whiplash");
    assert!(!app.can_go_forward());
}

#[test]
fn searches_and_forgets_hidden_selections() {
    let dir = folder();
    let mut app = start(dir.path());
    pick(&mut app, &["Moonforge.zip", "Moonforge.tar"]);
    send(&mut app, Message::Search(" ZIP".into()));
    assert_eq!(names(&app), ["Moonforge.zip"]);
    assert_eq!(app.picked.len(), 1);
}

#[test]
fn extracts_everything_without_a_folder_in_a_folder() {
    for name in ["Moonforge.zip", "Moonforge.taf", "Moonforge.tar"] {
        let dir = folder();
        let mut app = start(dir.path());
        pick(&mut app, &[name]);
        send(&mut app, Message::Extract);
        for (path, data) in FILES {
            assert_eq!(read(dir.path().join(path)), data, "{name}");
        }
        assert!(matches!(&app.jobs[0].state, State::Done(p) if p.is_empty()));
        // The new folder is in the list.
        assert!(names(&app).contains(&"Moonforge"));
    }
}

#[test]
fn extracts_a_selection_from_the_current_folder() {
    for name in ["Moonforge.zip", "Moonforge.taf", "Moonforge.tar"] {
        let dir = folder();
        let mut app = start(&dir.path().join(name));
        pick(&mut app, &["levels", "notes.txt"]);
        send(&mut app, Message::Target("some of it".into()));
        send(&mut app, Message::Extract);
        let out = dir.path().join("some of it");
        assert_eq!(read(out.join("levels/deep/canal.level")), "more water");
        assert_eq!(read(out.join("notes.txt")), "a forge on the moon");
        assert_eq!(fs::read_dir(out).unwrap().count(), 2, "{name}");
    }
}

#[test]
fn extracts_several_archives_to_folders_of_their_own() {
    let dir = folder();
    zip(
        &dir.path().join("Calypso.zip"),
        &[("a.txt", "a"), ("b.txt", "b")],
    );
    let mut app = start(dir.path());
    pick(&mut app, &["Calypso.zip", "Moonforge.taf"]);
    send(&mut app, Message::Extract);
    assert_eq!(app.jobs.len(), 2);
    assert_eq!(read(dir.path().join("Calypso/b.txt")), "b");
    assert_eq!(read(dir.path().join("Moonforge/readme.txt")), "read this");
}

#[test]
fn asks_before_it_replaces_files() {
    let dir = folder();
    let own = dir.path().join("Moonforge/notes.txt");
    fs::create_dir(own.parent().unwrap()).unwrap();
    for (existing, expected, count) in [
        (Existing::Skip, "mine", 3),
        (Existing::KeepBoth, "mine", 4),
        (Existing::Replace, "a forge on the moon", 3),
    ] {
        fs::remove_dir_all(own.parent().unwrap()).unwrap();
        fs::create_dir(own.parent().unwrap()).unwrap();
        fs::write(&own, "mine").unwrap();
        let mut app = start(dir.path());
        pick(&mut app, &["Moonforge.zip"]);
        send(&mut app, Message::Extract);
        assert!(matches!(app.dialog, Some(Dialog::Existing(1))));
        assert!(app.jobs.is_empty());
        send(&mut app, Message::Existing(existing));
        assert_eq!(read(own.clone()), expected);
        let files = fs::read_dir(own.parent().unwrap()).unwrap().count();
        assert_eq!(files, count, "{existing:?}");
        assert!(matches!(&app.jobs[0].state, State::Done(p) if p.is_empty()));
    }
}

#[test]
fn asks_for_a_password_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Secret.taf");
    taf(&path, Some("moonlight"));
    let mut app = start(dir.path());
    enter(&mut app, "Secret.taf");
    assert!(matches!(app.dialog, Some(Dialog::Password { .. })));
    send(&mut app, Message::Secret("sunlight".into()));
    send(&mut app, Message::Confirm);
    assert!(matches!(
        app.dialog,
        Some(Dialog::Password {
            refusal: Some(Error::WrongPassword),
            ..
        })
    ));
    send(&mut app, Message::Secret("moonlight".into()));
    send(&mut app, Message::Confirm);
    assert!(app.dialog.is_none());
    assert_eq!(names(&app), ["levels", "notes.txt", "readme.txt"]);

    send(&mut app, Message::Up);
    send(&mut app, Message::Up);
    pick(&mut app, &["Secret.taf"]);
    send(&mut app, Message::Extract);
    assert!(app.dialog.is_none());
    assert_eq!(read(dir.path().join("Secret/readme.txt")), "read this");
}

#[test]
fn cancelling_a_password_stays_where_it_was() {
    let dir = tempfile::tempdir().unwrap();
    taf(&dir.path().join("Secret.taf"), Some("moonlight"));
    let mut app = start(dir.path());
    enter(&mut app, "Secret.taf");
    send(&mut app, Message::Cancel);
    assert!(app.dialog.is_none());
    assert_eq!(app.place, Place::Folder(dir.path().to_owned()));
}

#[test]
fn a_test_finds_damage() {
    let dir = folder();
    let path = dir.path().join("Moonforge.zip");
    // The first byte of the first file, after its header with the name.
    let mut data = fs::read(&path).unwrap();
    let at = 30 + FILES[0].0.len() + u16::from_le_bytes([data[28], data[29]]) as usize;
    data[at] ^= 0x10;
    fs::write(&path, data).unwrap();

    let mut app = start(&path);
    send(&mut app, Message::Test);
    let State::Done(problems) = &app.jobs[0].state else {
        panic!("it did not end");
    };
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].path, "Moonforge/levels/harbor.level");
    assert!(problems[0].is_damage);
    let damaged: Vec<_> = app.damaged.iter().map(|k| &k.name[..]).collect();
    assert_eq!(damaged, ["levels"]);
    assert_eq!(app.damaged_spans, [(0, 5)]);

    // Everything else can still be extracted.
    send(&mut app, Message::Extract);
    let State::Done(problems) = &app.jobs[1].state else {
        panic!("it did not end");
    };
    assert_eq!(problems.len(), 1);
    assert_eq!(read(dir.path().join("Moonforge/readme.txt")), "read this");
    assert!(!dir.path().join("Moonforge/levels/harbor.level").exists());
}

#[test]
fn nothing_gets_out_of_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let files = [("x/../../../evil.txt", "evil"), ("x/good.txt", "good")];
    fs::create_dir(dir.path().join("in")).unwrap();
    tar(&dir.path().join("in/bad.tar"), &files);
    let mut app = start(&dir.path().join("in/bad.tar"));
    send(&mut app, Message::Extract);
    assert!(!dir.path().join("evil.txt").exists());
    assert!(!dir.path().join("in/evil.txt").exists());
    assert_eq!(read(dir.path().join("in/bad/good.txt")), "good");
    assert!(matches!(&app.jobs[0].state, State::Done(p) if p.len() == 1));
}

#[test]
fn opens_an_archive_in_an_archive() {
    let dir = folder();
    let inner = fs::read(dir.path().join("Moonforge.tar")).unwrap();
    let outer = dir.path().join("Outer.zip");
    let mut zip = ZipWriter::create(&outer).unwrap();
    zip.add_file("a.txt", &FileOptions::default(), &b"a"[..])
        .unwrap();
    zip.add_file("Moonforge.tar", &FileOptions::default(), &inner[..])
        .unwrap();
    zip.finish().unwrap();

    let mut app = start(&outer);
    enter(&mut app, "Moonforge.tar");
    assert_eq!(names(&app), ["levels", "notes.txt", "readme.txt"]);
    // It is extracted next to the archive on the disk, and not to the temporary folder.
    let target = dir.path().join("Moonforge");
    assert_eq!(app.target(), target.to_string_lossy());
    send(&mut app, Message::Up);
    send(&mut app, Message::Up);
    assert_eq!(names(&app), ["a.txt", "Moonforge.tar"]);
}

#[test]
fn renames_a_file() {
    let dir = folder();
    let mut app = start(dir.path());
    pick(&mut app, &["Moonforge.tar"]);
    send(&mut app, Message::Rename);
    send(&mut app, Message::NewName("Moonforge.zip".into()));
    send(&mut app, Message::Renamed);
    assert!(matches!(app.dialog, Some(Dialog::Notice { .. })));
    send(&mut app, Message::Confirm);
    send(&mut app, Message::Rename);
    send(&mut app, Message::NewName("Whiplash.tar".into()));
    send(&mut app, Message::Renamed);
    assert!(names(&app).contains(&"Whiplash.tar"));
    assert_eq!(app.picked.len(), 1);
}

#[test]
fn says_what_is_not_an_archive() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.zip");
    fs::write(&path, "These are only notes.").unwrap();
    assert_eq!(Archive::open(&path, None).unwrap_err(), Error::NotAnArchive);
    let mut app = start(dir.path());
    enter(&mut app, "notes.zip");
    assert!(matches!(app.dialog, Some(Dialog::Notice { .. })));
    assert_eq!(app.place, Place::Folder(dir.path().to_owned()));
}

#[test]
fn draws_all_that_can_be_seen() {
    let dir = folder();
    for i in 0..5000 {
        fs::write(dir.path().join(format!("track {i}.ogg")), "").unwrap();
    }
    let mut app = start(dir.path());
    assert_eq!(names(&app).len(), 5003);
    let updater = Updater::with(None, Kind::Manual, None);
    // Only a few of them are drawn, but all of them have their space.
    let mut ui = iced_test::simulator(app.view(&updater));
    assert!(ui.find("Add to archive").is_ok());
    assert!(ui.find("5003 items").is_ok());
    drop(ui);
    enter(&mut app, "Moonforge.zip");
    let mut ui = iced_test::simulator(app.view(&updater));
    assert!(ui.find("Extract all").is_ok());
    assert!(ui.find("ZIP, 4 files, read-only").is_ok());
}
