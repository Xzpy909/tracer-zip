//! Makes archives as the windows do it, and looks at what is in them.

use crate::app::{self, App};
use crate::archive::{Archive, Error, Password};
use crate::command::Command;
use crate::create::{Create, Message, Step, There};
use crate::pack::{self, Answer, Control, Format, Order, Phase, Profile, Report};
use crate::program::{self, Program};
use crate::tests::{FILES, read, write_files};
use iced::futures::{StreamExt, executor::block_on};
use iced::{Task, window};
use iced_test::runtime::{Action, task::into_stream};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use tempfile::TempDir;

/// What comes of a task, without what is for the window.
pub fn results<M: Send + 'static>(task: Task<M>) -> Vec<M> {
    let Some(stream) = into_stream(task) else {
        return Vec::new();
    };
    block_on(
        stream
            .filter_map(async |action| match action {
                Action::Output(message) => Some(message),
                _ => None,
            })
            .collect(),
    )
}

fn send(create: &mut Create, message: Message) {
    for message in results(create.update(message)) {
        send(create, message);
    }
}

fn start(sources: &[&Path]) -> Create {
    let sources = sources.iter().map(|p| (*p).to_owned()).collect();
    let (mut create, task) = Create::new(window::Id::unique(), sources);
    for message in results(task) {
        send(&mut create, message);
    }
    create
}

fn report(create: &Create) -> &Report {
    match &create.step {
        Step::Over { result, .. } => result.as_ref().unwrap(),
        _ => panic!("it is not finished"),
    }
}

/// A folder with the folder `Moonforge`.
pub fn folder() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    write_files(dir.path());
    dir
}

fn order(source: &Path, target: PathBuf, format: Format) -> Order {
    Order {
        sources: vec![source.to_owned()],
        target,
        is_replacing: false,
        format,
        profile: Profile::Fast,
        password: None,
        keeps_media: true,
        recovery: None,
        is_tested: true,
        is_deleting: false,
    }
}

/// The paths in an archive, without folders.
fn paths(archive: &Archive) -> Vec<String> {
    let mut paths = Vec::new();
    archive.each(|e| {
        if !e.is_dir {
            paths.push(e.path.to_owned());
        }
    });
    paths.sort();
    paths
}

/// Everything in a folder, to see that nothing is left behind.
fn list(folder: &Path) -> Vec<String> {
    let items = fs::read_dir(folder).unwrap();
    let mut names: Vec<_> = items
        .map(|i| i.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn makes_an_archive_of_each_format() {
    let dir = folder();
    let source = dir.path().join("Moonforge");
    for format in Format::ALL {
        let mut create = start(&[&source]);
        assert_eq!(create.measured, Some((4, 43)));
        send(&mut create, Message::Format(format));
        let path = dir.path().join(format!("Moonforge{}", format.ending()));
        assert_eq!(create.path(), path);
        assert_eq!(create.there, There::Nothing);
        send(&mut create, Message::Create);
        let report = report(&create);
        assert_eq!((report.files, report.read, report.left_out), (4, 43, 0));
        assert_eq!(report.size, fs::metadata(&path).unwrap().len());
        let archive = Archive::open(&path, None).unwrap();
        let mut names: Vec<_> = FILES.iter().map(|f| f.0).collect();
        names.sort();
        assert_eq!(paths(&archive), names);
        assert_eq!(archive.top.as_deref(), Some("Moonforge"));
    }
    assert_eq!(
        list(dir.path()),
        ["Moonforge", "Moonforge.taf", "Moonforge.zip"]
    );
}

#[test]
fn encrypts_and_protects() {
    let dir = folder();
    let mut create = start(&[&dir.path().join("Moonforge")]);
    // A ZIP archive has neither of these.
    send(&mut create, Message::Secret("anvil".into()));
    send(&mut create, Message::Protect(true));
    assert!(!create.has_password() && create.can_create());
    send(&mut create, Message::Format(Format::Taf));
    assert!(create.is_unequal() && !create.can_create());
    send(&mut create, Message::Again("anvil".into()));
    assert!(create.can_create());
    send(&mut create, Message::Create);
    assert_eq!(report(&create).files, 4);
    let path = create.path();
    let error = Archive::open(&path, None).unwrap_err();
    assert_eq!(error, Error::PasswordNeeded);
    let archive = Archive::open(&path, Some(&Password::from("anvil"))).unwrap();
    assert!(archive.has_recovery);
}

#[test]
fn the_ending_chooses_the_format() {
    let dir = folder();
    let mut create = start(&[&dir.path().join("Moonforge/notes.txt")]);
    let folder = dir.path().join("Moonforge");
    assert_eq!(create.path(), folder.join("notes.zip"));
    send(&mut create, Message::Target("Backup.TAF".into()));
    assert_eq!(create.format, Format::Taf);
    // A name without a path is meant to be next to the files.
    assert_eq!(create.path(), folder.join("Backup.TAF"));
    send(&mut create, Message::Target("Version 1.2".into()));
    assert_eq!(create.path(), folder.join("Version 1.2.taf"));
    send(&mut create, Message::Target(" ".into()));
    assert!(!create.can_create());
}

#[test]
fn never_replaces_by_surprise() {
    let dir = folder();
    let source = dir.path().join("Moonforge");
    let target = dir.path().join("Moonforge.zip");
    fs::write(&target, "old").unwrap();
    let create = start(&[&source]);
    assert_eq!(create.there, There::File);

    // It appeared after the window looked.
    let order = order(&source, target.clone(), Format::Zip);
    assert!(pack::pack(&order, &Control::default()).is_err());
    assert_eq!(read(target.clone()), "old");
    let order = Order {
        is_replacing: true,
        ..order
    };
    // Replacing works while the file manager has it open.
    let old = fs::File::open(&target).unwrap();
    pack::pack(&order, &Control::default()).unwrap();
    drop(old);
    assert_eq!(Archive::open(&target, None).unwrap().files, 4);
    assert_eq!(list(dir.path()), ["Moonforge", "Moonforge.zip"]);

    // Its own source cannot be the target.
    let mut create = start(&[&target]);
    assert_eq!(create.path(), dir.path().join("Moonforge 2.zip"));
    send(&mut create, Message::Target("Moonforge.zip".into()));
    assert_eq!(create.there, There::Source);
    assert!(!create.can_create());
}

#[test]
fn an_archive_is_not_in_itself() {
    let dir = folder();
    let source = dir.path().join("Moonforge");
    for format in Format::ALL {
        let target = source.join(format!("all{}", format.ending()));
        for is_replacing in [false, true] {
            let order = Order {
                is_replacing,
                is_deleting: true,
                ..order(&source, target.clone(), format)
            };
            let report = pack::pack(&order, &Control::default()).unwrap();
            assert_eq!(report.files, 4);
            // Deleting the folder would also delete the archive.
            assert!(report.not_deleted.is_some());
            assert!(source.join("notes.txt").exists());
        }
        fs::remove_file(target).unwrap();
    }
}

/// Waits until the work is at this step, or fails.
fn wait_for(control: &Control, is_there: impl Fn(&pack::Live) -> bool) {
    let start = Instant::now();
    while !is_there(&control.live()) {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "it takes too long"
        );
        thread::sleep(Duration::from_millis(1));
    }
}

/// Data that is not packed quickly, but gets smaller.
fn large_file(path: &Path, size: usize) {
    let mut state = 1u32;
    let data: Vec<u8> = (0..size)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            b'a' + (state % 20) as u8
        })
        .collect();
    fs::write(path, data).unwrap();
}

#[test]
fn stopping_leaves_nothing_behind() {
    let dir = folder();
    let source = dir.path().join("Moonforge");
    large_file(&source.join("large.level"), 60_000_000);
    for format in Format::ALL {
        let target = dir.path().join(format!("old{}", format.ending()));
        fs::write(&target, "old").unwrap();
        let control = Arc::new(Control::default());
        let order = Order {
            is_replacing: true,
            profile: Profile::Small,
            ..order(&source, target.clone(), format)
        };
        let work = {
            let control = control.clone();
            thread::spawn(move || pack::pack(&order, &control))
        };
        wait_for(&control, |l| l.phase == Phase::Packing);
        control.pause(true);
        // What is on its way can still arrive.
        thread::sleep(Duration::from_millis(300));
        control.stop();
        assert!(work.join().unwrap().is_err());
        assert_eq!(read(target.clone()), "old");
        fs::remove_file(target).unwrap();
        assert_eq!(list(dir.path()), ["Moonforge"]);
    }
}

#[test]
fn a_pause_is_a_pause() {
    let dir = folder();
    let source = dir.path().join("Moonforge");
    large_file(&source.join("large.level"), 20_000_000);
    let control = Arc::new(Control::default());
    control.pause(true);
    let order = order(&source, dir.path().join("a.zip"), Format::Zip);
    let work = {
        let control = control.clone();
        thread::spawn(move || pack::pack(&order, &control))
    };
    thread::sleep(Duration::from_millis(100));
    assert_eq!(control.live().read, 0);
    assert!(!work.is_finished());
    control.pause(false);
    assert_eq!(work.join().unwrap().unwrap().files, 5);
    let live = control.live();
    assert_eq!(live.read, live.total);
    let shares = live.shares(128);
    assert_eq!(shares.len(), 128);
    // This data needs a bit more than half of its space.
    assert!(shares.iter().all(|s| (0.5..0.75).contains(s)), "{shares:?}");
}

/// Runs the work with a file that cannot be read at first.
fn with_locked_file(format: Format, answer: Answer) -> (TempDir, Report) {
    let dir = folder();
    let source = dir.path().join("Moonforge");
    let locked = source.join("notes.txt");
    #[cfg(windows)]
    let lock = {
        use std::os::windows::fs::OpenOptionsExt;
        let mut options = fs::File::options();
        options.read(true).share_mode(0).open(&locked).unwrap()
    };
    #[cfg(unix)]
    let set_mode = |mode| {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&locked, fs::Permissions::from_mode(mode)).unwrap();
    };
    #[cfg(unix)]
    set_mode(0o000);

    let control = Arc::new(Control::default());
    let order = order(&source, dir.path().join("Moonforge.any"), format);
    let work = {
        let control = control.clone();
        thread::spawn(move || pack::pack(&order, &control))
    };
    wait_for(&control, |l| l.phase == Phase::Asking);
    {
        let live = control.live();
        assert_eq!(live.missing.len(), 1);
        assert_eq!(live.missing[0].name, "Moonforge/notes.txt");
        assert_eq!(live.missing[0].is_in_use, cfg!(windows));
    }
    #[cfg(windows)]
    drop(lock);
    #[cfg(unix)]
    set_mode(0o644);
    control.answer(answer);
    let report = work.join().unwrap().unwrap();
    (dir, report)
}

#[test]
fn asks_about_files_that_cannot_be_read() {
    // The administrator of Linux can read everything.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let file = tempfile::NamedTempFile::new().unwrap();
        fs::set_permissions(file.path(), fs::Permissions::from_mode(0o000)).unwrap();
        if fs::File::open(file.path()).is_ok() {
            return;
        }
    }
    for format in Format::ALL {
        let (dir, report) = with_locked_file(format, Answer::TryAgain);
        assert_eq!((report.files, report.left_out), (4, 0));
        let archive = Archive::open(&dir.path().join("Moonforge.any"), None).unwrap();
        assert_eq!(archive.files, 4);
        let (dir, report) = with_locked_file(format, Answer::LeaveOut);
        assert_eq!((report.files, report.left_out), (3, 1));
        let archive = Archive::open(&dir.path().join("Moonforge.any"), None).unwrap();
        assert_eq!(archive.files, 3);
    }
}

fn send_all(program: &mut Program, message: program::Message) {
    for message in results(program.update(message)) {
        send_all(program, message);
    }
}

fn manager(program: &Program) -> &App {
    program.manager.as_ref().unwrap()
}

#[test]
fn goes_from_the_file_manager_to_the_new_archive() {
    let dir = folder();
    let (mut program, task) = Program::new(Command::Browse(Some(dir.path().to_owned())));
    for message in results(task) {
        send_all(&mut program, message);
    }
    assert!(!manager(&program).can_add());
    send_all(
        &mut program,
        program::Message::Manager(app::Message::Pick(0)),
    );
    send_all(&mut program, program::Message::Manager(app::Message::Add));
    let id = program.creating[0].id;
    let mut ui = iced_test::simulator(program.view(id));
    assert!(ui.find("Create archive").is_ok());
    assert!(ui.find("1 kB in 4 files").is_ok());
    drop(ui);
    send_all(&mut program, program::Message::Create(id, Message::Create));
    let mut ui = iced_test::simulator(program.view(id));
    assert!(ui.find("Finished").is_ok());
    assert!(ui.find("No errors").is_ok());
    drop(ui);
    // The list has it already.
    assert_eq!(manager(&program).shown.len(), 2);
    let path = program.creating[0].path();
    let show = Message::Show(path.clone());
    send_all(&mut program, program::Message::Create(id, show));
    let picked: Vec<_> = manager(&program).picked_rows().collect();
    assert_eq!(picked[0].key.name, "Moonforge.zip");
    send_all(&mut program, program::Message::Closed(id));
    assert!(program.creating.is_empty());
}
