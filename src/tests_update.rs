//! Updates, from a small server on this computer.

use crate::app::{self, Dialog};
use crate::command::Command;
use crate::program::{self, Program};
use crate::tests::folder;
use crate::tests_create::results;
use crate::update::{self, Kind, Memo, Source, VERSION, When};
use crate::updater::{Message, Phase, Updater};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;
use tempfile::TempDir;

const SETUP: &[u8] = b"the installer";

/// Serves these files until the tests end, and returns the address.
fn serve(files: HashMap<String, Vec<u8>>, listener: TcpListener) {
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let first = lines.next().unwrap().unwrap();
            while lines.next().is_some_and(|l| !l.unwrap().is_empty()) {}
            let name = first.split(' ').nth(1).unwrap().trim_start_matches('/');
            let (state, body) = match files.get(name) {
                Some(body) => ("200 OK", &body[..]),
                None => ("404 Not Found", &b""[..]),
            };
            let length = body.len();
            let head = format!(
                "HTTP/1.1 {state}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body);
        }
    });
}

/// A release with this version. `sent` is what the server sends as the installer.
fn release(version: &str, sent: &[u8]) -> Source {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let files = format!(
        "http://127.0.0.1:{}/",
        listener.local_addr().unwrap().port()
    );
    let sum = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, SETUP);
    let sum: String = sum.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    let list = serde_json::json!({
        "version": version,
        "date": "2026-12-28",
        "notes": ["The harbor has water now"],
        "windows": { "url": format!("{files}setup.exe"), "size": SETUP.len(), "sha256": sum },
        "something": "that a later version adds",
    });
    let list = list.to_string().into_bytes();
    let secret = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let secret = Ed25519KeyPair::from_pkcs8(secret.as_ref()).unwrap();
    let signature = STANDARD.encode(secret.sign(&list)).into_bytes();
    let all = [
        ("latest.json", list),
        ("latest.json.sig", signature),
        ("setup.exe", sent.to_vec()),
    ];
    serve(all.map(|(n, d)| (n.to_owned(), d)).into(), listener);
    Source {
        files,
        key: secret.public_key().as_ref().to_vec(),
    }
}

fn updater(source: &Source, folder: &Path) -> Updater {
    Updater::with(
        Some(source.clone()),
        Kind::Installed,
        Some(folder.to_owned()),
    )
}

/// Everything that comes of a message, except the end of the program.
fn send(updater: &mut Updater, message: Message) {
    for message in results(updater.update(message)) {
        send(updater, message);
    }
}

#[test]
fn compares_versions() {
    assert!(update::is_newer("0.2.0", "0.1.9"));
    assert!(update::is_newer("0.10.0", "0.9.0"));
    assert!(update::is_newer("1.0.0", "1.0.0-rc1"));
    assert!(!update::is_newer("1.0.0-rc1", "1.0.0"));
    assert!(!update::is_newer("0.1.0", "0.1.0"));
    assert!(!update::is_newer("new", "0.1.0"));
    assert!(!update::is_newer("0.2.0", ""));
}

#[test]
fn this_version_has_notes() {
    assert!(!update::own_notes().is_empty());
}

#[test]
fn downloads_an_update_and_asks() {
    let dir = TempDir::new().unwrap();
    let source = release("99.0.0", SETUP);
    let mut updater = updater(&source, dir.path());
    send(&mut updater, Message::Due);
    let Phase::Ready(path) = &updater.phase else {
        panic!("{:?}", updater.phase);
    };
    assert_eq!(fs::read(path).unwrap(), SETUP);
    assert_eq!(updater.share(), 1.0);
    assert_eq!(updater.release.as_ref().unwrap().notes.len(), 1);
    assert!(Memo::load(dir.path()).looked > 0);

    // The next start does not wait a day, because the update is not installed yet.
    let mut next = self::updater(&source, dir.path());
    send(&mut next, Message::Due);
    assert!(next.is_ready());
    // It does not come back when it is not wanted, unless someone asks.
    send(&mut next, Message::Skip);
    send(&mut next, Message::Due);
    assert_eq!(next.phase, Phase::Nothing);
    send(&mut next, Message::Look);
    assert!(next.is_ready());
}

#[test]
fn looks_only_once_a_day_and_only_if_it_may() {
    let dir = TempDir::new().unwrap();
    let source = release(VERSION, SETUP);
    let mut updater = updater(&source, dir.path());
    send(&mut updater, Message::SetLooks(false));
    send(&mut updater, Message::Due);
    assert_eq!(updater.memo.looked, 0);
    send(&mut updater, Message::SetLooks(true));
    let looked = updater.memo.looked;
    assert!(looked > 0);
    assert_eq!(updater.phase, Phase::Nothing);
    assert!(results(updater.update(Message::Due)).is_empty());
    send(&mut updater, Message::Look);
    assert!(updater.has_answer && !updater.has_new());
}

#[test]
fn only_tells_if_that_was_chosen() {
    let dir = TempDir::new().unwrap();
    let source = release("99.0.0", SETUP);
    let mut updater = updater(&source, dir.path());
    send(&mut updater, Message::SetWhen(When::Tell));
    send(&mut updater, Message::Due);
    assert_eq!(updater.phase, Phase::Available);
    send(&mut updater, Message::SetWhen(When::Ask));
    assert!(updater.is_ready());
}

#[test]
fn refuses_what_is_not_signed() {
    let dir = TempDir::new().unwrap();
    let mut source = release("99.0.0", SETUP);
    source.key[0] ^= 1;
    let mut updater = updater(&source, dir.path());
    send(&mut updater, Message::Look);
    assert!(updater.problem.is_some());
    assert_eq!(updater.phase, Phase::Nothing);
}

#[test]
fn refuses_another_installer() {
    for sent in [&b"another thing"[..], b"the", b"the installer and more"] {
        let dir = TempDir::new().unwrap();
        let source = release("99.0.0", sent);
        let mut updater = updater(&source, dir.path());
        send(&mut updater, Message::Due);
        assert!(matches!(updater.phase, Phase::Failed(_)));
        // Nothing of it is left.
        let left = fs::read_dir(dir.path().join("updates")).unwrap();
        assert_eq!(left.count(), 0);
    }
}

#[test]
fn refuses_an_installer_that_was_changed_later() {
    let dir = TempDir::new().unwrap();
    let source = release("99.0.0", SETUP);
    let mut updater = updater(&source, dir.path());
    send(&mut updater, Message::Due);
    let Phase::Ready(path) = &updater.phase else {
        panic!("{:?}", updater.phase);
    };
    fs::write(path, "another thing").unwrap();
    assert!(!updater.install_now(Some(dir.path().to_owned())));
    assert!(matches!(updater.phase, Phase::Failed(_)));
    assert_eq!(Memo::load(dir.path()).reopen, None);
}

#[test]
fn tells_once_that_it_was_updated() {
    let dir = TempDir::new().unwrap();
    let memo = Memo {
        seen: "0.0.1".into(),
        reopen: Some("/Moonforge".into()),
        ..Memo::default()
    };
    memo.save(dir.path());
    let new = || Updater::with(None, Kind::Installed, Some(dir.path().to_owned()));
    let mut updater = new();
    updater.start();
    assert_eq!(updater.phase, Phase::Updated);
    assert_eq!(updater.take_reopen(), Some("/Moonforge".into()));
    let mut updater = new();
    updater.start();
    assert_eq!(updater.phase, Phase::Nothing);
    assert_eq!(updater.take_reopen(), None);
}

#[test]
fn offers_an_update_for_an_archive_that_is_too_new() {
    let dir = folder();
    let path = dir.path().join("Calypso.taf");
    let writer = taf_tracer::ArchiveWriter::create(&path, &taf_tracer::WriteOptions::default());
    writer.unwrap().finish().unwrap();
    let mut bytes = fs::read(&path).unwrap();
    // The version of the format.
    bytes[8..10].copy_from_slice(&999u16.to_le_bytes());
    // With the old checksum at the end, it would only be damaged.
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&path, bytes).unwrap();

    let data = TempDir::new().unwrap();
    let (mut program, task) = Program::new(Command::Browse(Some(path)));
    let source = release("99.0.0", SETUP);
    program.updater = Updater::with(Some(source), Kind::Manual, Some(data.path().to_owned()));
    let mut messages = results(task);
    while let Some(message) = messages.pop() {
        messages.extend(results(program.update(message)));
    }
    let id = program.manager.as_ref().unwrap().id;
    let dialog = |p: &Program| match &p.manager.as_ref().unwrap().dialog {
        Some(Dialog::TooNew(name)) => name.clone(),
        Some(Dialog::News) => "News".into(),
        _ => String::new(),
    };
    assert_eq!(dialog(&program), "Calypso.taf");
    let mut ui = iced_test::simulator(program.view(id));
    assert!(ui.find("Look for updates").is_ok());
    drop(ui);
    let look = app::Message::Update(Message::Look);
    let mut messages = vec![program::Message::Manager(look)];
    while let Some(message) = messages.pop() {
        messages.extend(results(program.update(message)));
    }
    assert_eq!(dialog(&program), "News");
    let mut ui = iced_test::simulator(program.view(id));
    assert!(ui.find("The harbor has water now").is_ok());
    assert!(ui.find("Download").is_ok());
}
