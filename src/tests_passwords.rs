//! Archives of other programs with the password "anvil". Those in `tests_passwords` have two files
//! in the folder `Moonforge`. In those with "names", the list of files is encrypted too.

use crate::app::{App, Dialog, Message, Small, To};
use crate::archive::{Archive, Error, Password};
use crate::jobs::State;
use crate::paths::Part;
use crate::tests::{FILES, names, pick, read, send, settle, start, tar, zip};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

const LISTED: [(&str, &[u8]); 3] = [
    ("aes.zip", include_bytes!("tests_passwords/aes.zip")),
    ("old.zip", include_bytes!("tests_passwords/old.zip")),
    ("plain.7z", include_bytes!("tests_passwords/plain.7z")),
];
const UNLISTED: [(&str, &[u8]); 2] = [
    ("names.7z", include_bytes!("tests_passwords/names.7z")),
    ("names.rar", include_bytes!("tests_passwords/names.rar")),
];
const ANYWAY: Error = Error::WrongPasswordOrDamaged { is_listed: true };

fn write(data: &[u8], name: &str) -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    fs::write(&path, data).unwrap();
    (dir, path)
}

/// What the dialog says about the last password. Without a dialog, this fails.
fn refusal(app: &App) -> Option<Error> {
    match &app.dialog {
        Some(Dialog::Password { refusal, .. }) => refusal.clone(),
        _ => panic!("it does not ask"),
    }
}

fn answer(app: &mut App, password: &str) {
    send(app, Message::Secret(password.into()));
    send(app, Message::Confirm);
}

fn check_files(folder: &Path) {
    assert_eq!(read(folder.join("notes.txt")), "a forge on the moon");
    assert_eq!(read(folder.join("readme.txt")), "read this");
}

#[test]
fn asks_when_the_files_are_needed() {
    for (name, data) in LISTED {
        let (dir, path) = write(data, name);
        let mut app = start(&path);
        // The list can be read without it.
        assert_eq!(names(&app), ["notes.txt", "readme.txt"], "{name}");
        assert!(app.dialog.is_none());

        send(&mut app, Message::Extract);
        assert_eq!(refusal(&app), None);
        assert!(app.jobs.is_empty() && fs::read_dir(dir.path()).unwrap().count() == 1);
        answer(&mut app, "hammer");
        assert!(refusal(&app).is_some_and(|e| e.is_about_password()));
        answer(&mut app, "anvil");
        assert!(app.dialog.is_none());
        check_files(&dir.path().join(name.split_once('.').unwrap().0));

        // It is not needed again.
        send(&mut app, Message::Test);
        assert!(app.dialog.is_none());
        assert_eq!(app.jobs[1].outcome().0, "No errors");
    }
}

#[test]
fn asks_before_it_shows_an_encrypted_list() {
    for (name, data) in UNLISTED {
        let (dir, path) = write(data, name);
        let mut app = start(&path);
        assert_eq!(refusal(&app), None, "{name}");
        answer(&mut app, "hammer");
        // Without the list, there is nothing to try anyway.
        assert!(refusal(&app).is_some_and(|e| e != ANYWAY));
        answer(&mut app, "anvil");
        assert_eq!(names(&app), ["notes.txt", "readme.txt"]);
        send(&mut app, Message::Extract);
        assert!(app.dialog.is_none());
        check_files(&dir.path().join("names"));
    }
}

#[test]
fn asks_in_the_small_window() {
    for (name, data) in LISTED.into_iter().chain(UNLISTED) {
        for small in [Small::Extract(To::Folder), Small::Test] {
            let (dir, path) = write(data, name);
            let (mut app, task) = App::small(iced::window::Id::unique(), small, vec![path]);
            settle(&mut app, task);
            assert_eq!(refusal(&app), None);
            answer(&mut app, "hammer");
            assert!(refusal(&app).is_some() && app.jobs.is_empty());
            answer(&mut app, "anvil");
            assert!(matches!(&app.jobs[0].state, State::Done(p) if p.is_empty()));
            if small != Small::Test {
                check_files(&dir.path().join(name.split_once('.').unwrap().0));
            }
        }
    }
}

/// 7z cannot tell a wrong password from damage, so it must be possible to go on.
#[test]
fn goes_on_with_a_password_that_may_be_wrong() {
    let (dir, path) = write(LISTED[2].1, LISTED[2].0);
    let mut app = start(&path);
    send(&mut app, Message::Extract);
    answer(&mut app, "hammer");
    assert_eq!(refusal(&app), Some(ANYWAY));
    // Something else was typed, so this is another try.
    send(&mut app, Message::Secret("tongs".into()));
    assert_eq!(refusal(&app), None);
    send(&mut app, Message::Confirm);
    assert_eq!(refusal(&app), Some(ANYWAY));
    send(&mut app, Message::Confirm);
    assert!(app.dialog.is_none());
    assert_eq!(app.jobs[0].outcome().0, "Could not decrypt");
    assert!(!dir.path().join("plain/notes.txt").exists());
    // It asks again, as this one did not work.
    send(&mut app, Message::Extract);
    assert_eq!(refusal(&app), None);
    answer(&mut app, "anvil");
    check_files(&dir.path().join("plain"));
}

#[test]
fn asks_only_for_files_that_are_encrypted() {
    let (dir, path) = write(&[], "Calypso.zip");
    zip(&path, &FILES);
    // Only the first file, in both of its headers.
    let mut data = fs::read(&path).unwrap();
    for (start, flags) in [(b"PK\x03\x04", 6), (b"PK\x01\x02", 8)] {
        let at = data.windows(4).position(|w| w == start).unwrap();
        data[at + flags] |= 1;
    }
    fs::write(&path, data).unwrap();
    let mut app = start(&path);
    pick(&mut app, &["notes.txt", "readme.txt"]);
    send(&mut app, Message::Extract);
    assert!(app.dialog.is_none());
    check_files(&dir.path().join("Calypso"));
    pick(&mut app, &["levels"]);
    send(&mut app, Message::Extract);
    assert_eq!(refusal(&app), None);
}

#[test]
fn opens_a_single_file() {
    let (_dir, path) = write(LISTED[0].1, LISTED[0].0);
    let open = |password: &str| {
        let password = Password::from(password);
        let part = |_: &Archive| Part::file(vec!["Moonforge".into()], "notes.txt");
        Archive::open_for(&path, None, Some(&password), part, false)
    };
    assert_eq!(open("hammer").unwrap_err(), Error::WrongPassword);
    let archive = open("anvil").unwrap();
    let temp = tempfile::tempdir().unwrap();
    let inner = ["Moonforge".to_owned()];
    let file = archive.extract_one(
        temp.path(),
        &inner,
        "notes.txt",
        &Default::default(),
        &Default::default(),
    );
    assert_eq!(read(file.unwrap()), "a forge on the moon");

    let mut app = start(&path);
    let row = app.shown_rows().position(|r| r.key.name == "notes.txt");
    send(&mut app, Message::Enter(row.unwrap()));
    assert_eq!(refusal(&app), None);
    answer(&mut app, "hammer");
    assert_eq!(refusal(&app), Some(Error::WrongPassword));
    assert!(app.jobs.is_empty());
}

#[test]
fn opens_an_archive_that_is_split() {
    let dir = tempfile::tempdir().unwrap();
    let data = LISTED[2].1;
    let parts: Vec<_> = (1..)
        .map(|n| dir.path().join(format!("Whiplash.7z.{n:03}")))
        .take(3)
        .collect();
    for (path, data) in parts.iter().zip(data.chunks(100)) {
        fs::write(path, data).unwrap();
    }
    // All parts are picked, but it is only one archive.
    let id = iced::window::Id::unique();
    let (mut app, task) = App::small(id, Small::Extract(To::Folder), parts.clone());
    settle(&mut app, task);
    answer(&mut app, "anvil");
    assert_eq!(app.jobs.len(), 1);
    check_files(&dir.path().join("Whiplash"));

    // Any part will do.
    let app = start(&parts[1]);
    assert_eq!(app.archive.as_ref().unwrap().packed, data.len() as u64);
    fs::remove_file(&parts[2]).unwrap();
    let error = Archive::open(&parts[0], None).unwrap_err();
    assert_eq!(error.to_string(), "Whiplash.7z.003 is missing.");
}

/// What is left of an archive that was cut off can be used, but it never looks complete.
#[test]
fn says_that_the_end_is_missing() {
    // Each file has two blocks here. Of the last one, only a part of the first is left.
    let (dir, path) = write(&[], "Calypso.tar");
    tar(&path, &FILES);
    let data = fs::read(&path).unwrap();
    fs::write(&path, &data[..6 * 512 + 100]).unwrap();
    use_the_rest(dir.path(), &path);

    // Without the list at the end, and without a part of the last file.
    let (dir, path) = write(&[], "Calypso.zip");
    zip(&path, &FILES);
    let data = fs::read(&path).unwrap();
    let last = data.windows(4).rposition(|w| w == b"PK\x03\x04").unwrap();
    fs::write(&path, &data[..last + 40]).unwrap();
    use_the_rest(dir.path(), &path);
}

fn use_the_rest(dir: &Path, path: &Path) {
    let path = path.to_owned();
    let mut app = start(&path);
    assert!(app.archive.as_ref().unwrap().cut.is_some());
    send(&mut app, Message::Extract);
    assert_eq!(app.jobs[0].outcome().0, "Damaged");
    assert_eq!(read(dir.join("Calypso/notes.txt")), "a forge on the moon");
    send(&mut app, Message::Test);
    assert_eq!(app.jobs[1].outcome().0, "Damaged");
    // A single file that is there is fine.
    pick(&mut app, &["notes.txt"]);
    send(&mut app, Message::Target("again".into()));
    send(&mut app, Message::Extract);
    assert_eq!(app.jobs[2].outcome().0, "Done");
}

#[cfg(windows)]
#[test]
fn knows_how_older_programs_store_a_password() {
    // This is the code page of the system for Windows in English.
    assert!(crate::disk::old_encodings("\u{e9}").contains(&vec![0xe9]));
    // Greek is not in it, and must not become something else.
    assert!(!crate::disk::old_encodings("\u{3a9}\u{e9}").contains(&b"Oe".to_vec()));
}
