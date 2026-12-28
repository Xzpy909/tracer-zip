//! What must not happen to someone's files, and what is said when something does not work.

use crate::app::{App, Dialog, Message, Small, To};
use crate::archive::{Archive, Error};
use crate::disk;
use crate::jobs::State;
use crate::pack::{Control, Format, Order, Profile, pack};
use crate::tests::{FILES, folder, pick, read, send, settle, start, zip};
use std::fs;
use std::path::{Path, PathBuf};

/// Unpacks a file as if someone opened it, but without another program.
fn open_file(app: &mut App, archive: &Path, name: &str) -> PathBuf {
    let outer = app.place.clone();
    let archive = Archive::open(archive, None).unwrap();
    let temp = tempfile::tempdir().unwrap().keep();
    let inner = ["Moonforge".to_owned()];
    let path = archive
        .extract_one(
            &temp,
            &inner,
            name,
            &Default::default(),
            &Default::default(),
        )
        .unwrap();
    app.note_opened(path.clone(), &outer);
    path
}

fn edited(app: &App) -> Option<(&[String], bool)> {
    match &app.dialog {
        Some(Dialog::Edited { names, closes, .. }) => Some((names, *closes)),
        _ => None,
    }
}

#[test]
fn asks_before_changes_are_lost() {
    let dir = folder();
    let archive = dir.path().join("Moonforge.zip");
    let mut app = start(&archive);
    let notes = open_file(&mut app, &archive, "notes.txt");
    let readme = open_file(&mut app, &archive, "readme.txt");
    assert!(!app.ask_about_edits(true));

    fs::write(&notes, "a longer text than before").unwrap();
    send(&mut app, Message::Close);
    assert_eq!(edited(&app), Some((&["notes.txt".to_owned()][..], true)));
    assert!(!app.is_busy());
    // Nothing happens to the changes without an answer.
    send(&mut app, Message::Cancel);
    assert!(app.dialog.is_none() && !app.is_busy());

    send(&mut app, Message::Close);
    send(&mut app, Message::SaveEdits);
    assert!(app.dialog.is_none() && app.is_busy());
    let copy = dir.path().join("notes (edited).txt");
    assert_eq!(read(copy.clone()), "a longer text than before");

    // Another change is another copy, and the first one stays.
    let mut app = start(&archive);
    app.note_opened(notes.clone(), &app.place.clone());
    app.note_opened(readme.clone(), &app.place.clone());
    fs::write(&notes, "once more, but different").unwrap();
    fs::write(&readme, "and this one").unwrap();
    assert!(app.ask_about_edits(false));
    assert_eq!(edited(&app).unwrap().0.len(), 2);
    send(&mut app, Message::SaveEdits);
    assert!(app.dialog.is_none() && !app.is_busy());
    assert_eq!(read(copy), "a longer text than before");
    let second = dir.path().join("notes (edited 2).txt");
    assert_eq!(read(second), "once more, but different");
    assert_eq!(read(dir.path().join("readme (edited).txt")), "and this one");
    assert!(!app.ask_about_edits(true));

    // Without saving
    fs::write(&notes, "this does not matter").unwrap();
    send(&mut app, Message::Close);
    send(&mut app, Message::DropEdits);
    assert!(app.is_busy() && !dir.path().join("notes (edited 3).txt").exists());
}

#[test]
fn changes_that_cannot_be_saved_stay() {
    let dir = folder();
    let archive = dir.path().join("Moonforge.zip");
    let mut app = start(&archive);
    let notes = open_file(&mut app, &archive, "notes.txt");
    fs::write(&notes, "a longer text than before").unwrap();
    // The folder of the archive is gone.
    drop(dir);
    send(&mut app, Message::Close);
    send(&mut app, Message::SaveEdits);
    assert!(matches!(app.dialog, Some(Dialog::Notice { .. })) && !app.is_busy());
    assert!(notes.exists());
    send(&mut app, Message::Close);
    assert!(edited(&app).is_some());
}

/// Marks all files of a ZIP archive as encrypted, or only the first one.
fn encrypt(path: &Path, is_all: bool) {
    let mut data = fs::read(path).unwrap();
    for (start, flags) in [(b"PK\x03\x04", 6), (b"PK\x01\x02", 8)] {
        let places: Vec<_> = (0..data.len() - 4)
            .filter(|i| data[*i..].starts_with(start))
            .collect();
        for at in places.into_iter().take(if is_all { usize::MAX } else { 1 }) {
            data[at + flags] |= 1;
        }
    }
    fs::write(path, data).unwrap();
}

#[test]
fn says_that_there_is_a_password() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Calypso.zip");
    zip(&path, &FILES);
    encrypt(&path, true);
    for small in [Small::Extract(To::Folder), Small::Test] {
        let id = iced::window::Id::unique();
        let (mut app, task) = App::small(id, small, vec![path.clone()]);
        settle(&mut app, task);
        assert!(matches!(app.jobs[0].state, State::Failed(Error::Locked)));
        assert_eq!(app.jobs[0].outcome().0, "Has a password");
    }
    // There is no empty folder.
    assert!(!dir.path().join("Calypso").exists());

    zip(&path, &FILES);
    encrypt(&path, false);
    let mut app = start(&path);
    send(&mut app, Message::Test);
    assert_eq!(app.jobs[0].outcome().0, "Has a password");
    assert!(app.jobs[0].details().unwrap().0.contains("password"));
    send(&mut app, Message::Extract);
    let there = fs::read_dir(dir.path().join("Calypso")).unwrap().count();
    assert_eq!(there, 3);
}

#[test]
fn says_that_there_is_too_little_space() {
    let dir = folder();
    let mut app = start(&dir.path().join("Moonforge.zip"));
    pick(&mut app, &["notes.txt"]);
    let part = crate::paths::Part::new(vec!["Moonforge".into()], Some(app.picked.clone()));
    assert_eq!(app.archive.as_ref().unwrap().size_of(&part), 19);
    assert!(disk::space_for(&dir.path().join("not/there/yet")).is_some());

    let target = dir.path().join("out");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("notes.txt"), "mine").unwrap();
    let ask = |app: &mut App| {
        app.prepare_extract(target.clone());
        let _ = app.counted(crate::app::Need {
            existing: 1,
            size: 19,
            free: Some(5),
        });
        assert!(matches!(
            app.dialog,
            Some(Dialog::Space {
                needed: 19,
                free: 5,
                ..
            })
        ));
    };
    ask(&mut app);
    send(&mut app, Message::Cancel);
    assert!(app.jobs.is_empty());
    ask(&mut app);
    // The question about the files comes afterwards.
    send(&mut app, Message::IgnoreSpace);
    assert!(matches!(app.dialog, Some(Dialog::Existing(1))));
}

#[test]
fn a_file_that_appears_while_packing_stays() {
    let dir = tempfile::tempdir().unwrap();
    crate::tests::write_files(dir.path());
    // Large enough that the archive is not finished before the other file is there.
    let data: Vec<u8> = (0..20_000_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    fs::write(dir.path().join("Moonforge/big"), data).unwrap();
    for format in Format::ALL {
        let target = dir.path().join(format!("Whiplash{}", format.ending()));
        let order = Order {
            sources: vec![dir.path().join("Moonforge")],
            target: target.clone(),
            is_replacing: false,
            format,
            profile: Profile::Small,
            password: None,
            keeps_media: true,
            recovery: None,
            is_tested: true,
            is_deleting: false,
        };
        let control = Control::default();
        let report = std::thread::scope(|s| {
            let work = s.spawn(|| pack(&order, &control));
            // The file is there from the start of packing on.
            while !target.with_added_extension("part").exists() && !work.is_finished() {
                std::thread::yield_now();
            }
            fs::write(&target, "mine").unwrap();
            work.join().unwrap().unwrap()
        });
        assert_eq!(read(target), "mine");
        let name = format!("Whiplash 2{}", format.ending());
        assert_eq!(report.path, dir.path().join(name));
        assert_eq!(Archive::open(&report.path, None).unwrap().files, 5);
    }
    let left = fs::read_dir(dir.path()).unwrap().flatten();
    let mut left = left.map(|f| f.path());
    assert!(!left.any(|p| p.extension().is_some_and(|e| e == "part")));
}

/// A 7z archive with one file, which has no name. 7-Zip makes such archives from piped data.
const NAMELESS: &str = "377abcaf271c00046df39e8615000000000000003a0000000000000051918bc50100106e6f\
    7468696e672062757420746578740a000104060001091500070b010001212101180c1100080a01619ff67900000501\
    1903000000140a0100af0203970b97dd0115060100218000800000";

#[test]
fn a_file_without_a_name_gets_the_name_of_the_archive() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Whiplash.7z");
    let digits = NAMELESS.as_bytes().chunks(2);
    let data = digits.map(|d| u8::from_str_radix(std::str::from_utf8(d).unwrap(), 16).unwrap());
    fs::write(&path, data.collect::<Vec<_>>()).unwrap();
    let mut app = start(&path);
    send(&mut app, Message::Extract);
    assert_eq!(app.jobs[0].outcome().0, "Done");
    // Its mode in the archive does not let anyone read it.
    let file = dir.path().join("Whiplash/Whiplash");
    assert_eq!(fs::metadata(file).unwrap().len(), 17);
}
