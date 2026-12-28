//! Adds recovery data, damages archives, and repairs them.

use crate::app::{App, Dialog, Message, Place};
use crate::archive::Archive;
use crate::jobs::State;
use crate::repair::Chance;
use crate::tests::{names, pick, send, start};
use extract_tracer::Stop;
use std::fs;
use std::path::{Path, PathBuf};
use taf_tracer::{ArchiveWriter, WriteOptions};
use tempfile::TempDir;

/// Data that cannot be packed, so that it is known where it is in the archive.
fn noise(mut seed: u32, len: usize) -> Vec<u8> {
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as u8
    };
    (0..len).map(|_| next()).collect()
}

fn taf(folder: &TempDir, password: Option<&str>) -> PathBuf {
    let path = folder.path().join("Moonforge.taf");
    let mut options = WriteOptions::default();
    options.password = password.map(Into::into);
    let source = TempDir::new().unwrap();
    for (seed, name) in [(1, "harbor.level"), (2, "canal.level"), (3, "forge.level")] {
        fs::write(source.path().join(name), noise(seed, 600_000)).unwrap();
    }
    let mut taf = ArchiveWriter::create(&path, &options).unwrap();
    let report = taf.add_tree(source.path(), "Moonforge").unwrap();
    assert!(report.skipped.is_empty());
    taf.finish().unwrap();
    path
}

/// Changes some of the bytes at each of these places.
fn damage(path: &Path, places: &[usize]) {
    let mut data = fs::read(path).unwrap();
    for at in places {
        for byte in &mut data[*at..*at + 40] {
            *byte ^= 0x55;
        }
    }
    fs::write(path, data).unwrap();
}

fn files(folder: &TempDir) -> Vec<String> {
    let entries = fs::read_dir(folder.path()).unwrap();
    let mut names: Vec<_> = entries
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn protect(app: &mut App) {
    assert!(app.can_protect());
    send(app, Message::Protect);
    assert!(matches!(&app.jobs.last().unwrap().state, State::Done(p) if p.is_empty()));
}

fn is_fine(path: &Path, password: Option<&str>) -> bool {
    let archive = Archive::open(path, password.map(Into::into).as_ref()).unwrap();
    let tested = crate::repair::test(&archive, &Stop::default(), &Default::default());
    tested.unwrap().problems.is_empty()
}

#[test]
fn recovery_data_repairs_an_archive() {
    let folder = TempDir::new().unwrap();
    let path = taf(&folder, None);
    let mut app = start(&path);
    let before = fs::read(&path).unwrap();
    protect(&mut app);
    // The window shows the new state, and the archive is only longer.
    assert!(app.archive.as_ref().unwrap().has_recovery);
    assert!(!app.can_protect());
    assert!(fs::read(&path).unwrap().starts_with(&before));
    let good = fs::read(&path).unwrap();
    assert_eq!(files(&folder), ["Moonforge.taf"]);
    send(&mut app, Message::Test);
    assert!(app.damage().is_none());

    damage(&path, &[700_000]);
    let bad = fs::read(&path).unwrap();
    send(&mut app, Message::Focused);
    send(&mut app, Message::Test);
    let found = app.damage().unwrap();
    // All three share the block that is damaged.
    assert_eq!((found.paths.len(), found.chance), (3, Chance::All));
    assert_eq!(app.damaged.len(), 3);
    assert!(app.can_repair());

    send(&mut app, Message::Repair(path.clone()));
    let repaired = app.damage().unwrap().repaired.clone().unwrap();
    assert_eq!(repaired.copy, folder.path().join("Moonforge repaired.taf"));
    assert!(repaired.problems.is_empty() && !app.can_repair());
    assert_eq!(fs::read(&repaired.copy).unwrap(), good);
    assert_eq!(fs::read(&path).unwrap(), bad);
    assert_eq!(files(&folder), ["Moonforge repaired.taf", "Moonforge.taf"]);
    // Without the copy, it can be repaired again.
    fs::remove_file(&repaired.copy).unwrap();
    assert!(app.can_repair());
}

#[test]
fn too_much_damage_is_repaired_as_far_as_possible() {
    for password in [None, Some("anvil")] {
        let folder = TempDir::new().unwrap();
        let path = taf(&folder, password);
        let mut app = start(&path);
        if let Some(password) = password {
            send(&mut app, Message::Secret(password.into()));
            send(&mut app, Message::Confirm);
        }
        protect(&mut app);
        let places: Vec<_> = (700_000..1_100_000).step_by(1000).collect();
        damage(&path, &places);
        send(&mut app, Message::Focused);
        send(&mut app, Message::Test);
        let found = app.damage().unwrap();
        let chance = found.chance;
        assert!(
            matches!(chance, Chance::Some | Chance::Nothing),
            "{chance:?}"
        );

        send(&mut app, Message::Repair(path.clone()));
        let repaired = app.damage().unwrap().repaired.clone().unwrap();
        assert!(!repaired.problems.is_empty());
        // What is left is known in the copy too, and nothing more can be done there.
        send(&mut app, Message::Go(Place::archive(repaired.copy)));
        assert!(app.dialog.is_none());
        assert_eq!(app.damage().unwrap().chance, Chance::Nothing);
        assert!(!app.can_repair() && !app.can_protect());
    }
}

#[test]
fn archives_that_do_not_open_can_be_repaired() {
    for (name, password) in [("start", None), ("index", None), ("secret", Some("anvil"))] {
        let folder = TempDir::new().unwrap();
        let path = taf(&folder, password);
        let len = fs::metadata(&path).unwrap().len() as usize;
        let archive = Archive::open(&path, password.map(Into::into).as_ref()).unwrap();
        crate::repair::protect(&archive, &Stop::default(), &Default::default()).unwrap();
        drop(archive);
        damage(&path, &[if name == "index" { len - 60 } else { 0 }]);

        let mut app = start(folder.path());
        send(&mut app, Message::Enter(0));
        assert!(matches!(app.dialog, Some(Dialog::Damaged(_))), "{name}");
        send(&mut app, Message::Confirm);
        assert!(app.dialog.is_none(), "{name}");
        assert_eq!(names(&app), ["Moonforge repaired.taf", "Moonforge.taf"]);
        assert_eq!(
            app.picked.iter().next().unwrap().name,
            "Moonforge repaired.taf"
        );
        assert!(is_fine(
            &folder.path().join("Moonforge repaired.taf"),
            password
        ));
    }
}

#[test]
fn damaged_archives_get_no_recovery_data() {
    let folder = TempDir::new().unwrap();
    let path = taf(&folder, None);
    damage(&path, &[700_000]);
    let before = fs::read(&path).unwrap();
    let mut app = start(&path);
    send(&mut app, Message::Protect);
    let job = app.jobs.last().unwrap();
    assert!(matches!(&job.state, State::Done(p) if p.len() == 3));
    assert_eq!(app.damage().unwrap().chance, Chance::Missing);
    assert!(!app.can_repair() && !app.can_protect());
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(files(&folder), ["Moonforge.taf"]);
}

#[test]
fn without_recovery_data_there_is_no_copy() {
    let folder = TempDir::new().unwrap();
    let path = taf(&folder, None);
    damage(&path, &[0]);
    let mut app = start(folder.path());
    pick(&mut app, &["Moonforge.taf"]);
    send(&mut app, Message::Repair(path));
    let (text, _) = app.jobs.last().unwrap().details().unwrap();
    assert_eq!(
        text,
        "There is no recovery data in this file, so it cannot be repaired."
    );
    assert_eq!(files(&folder), ["Moonforge.taf"]);
}

#[test]
fn stopping_leaves_nothing_behind() {
    let folder = TempDir::new().unwrap();
    let path = taf(&folder, None);
    let archive = Archive::open(&path, None).unwrap();
    let stop = Stop::default();
    stop.stop();
    let _ = crate::repair::protect(&archive, &stop, &Default::default());
    assert!(!Archive::open(&path, None).unwrap().has_recovery);
    crate::repair::protect(&archive, &Stop::default(), &Default::default()).unwrap();
    assert!(crate::repair::repair(&path, None, &stop, &Default::default()).is_err());
    assert_eq!(files(&folder), ["Moonforge.taf"]);

    // The same in the window.
    let mut app = start(&path);
    let task = app.update(Message::Repair(path));
    send(&mut app, Message::StopJob(1));
    crate::tests::settle(&mut app, task);
    assert!(matches!(app.jobs[0].state, State::Stopped));
    assert_eq!(files(&folder), ["Moonforge.taf"]);
}
