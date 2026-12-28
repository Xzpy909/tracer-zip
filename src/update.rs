//! Finds new versions of Tracer Zip, downloads and installs them. `updater.rs` decides when.
//!
//! The newest release on GitHub has a file `latest.json` with a signature, `latest.json.sig`. Only
//! the owner of the signing key can make one that is accepted here, and it has the checksum of the
//! installer. Nothing about the user is sent. `packaging/update/README.md` says how releases are made.

use crate::archive::{Error, Result};
use aws_lc_rs::digest::{Context, SHA256};
use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// For people. It always leads to the newest release.
pub const PAGE: &str = "https://github.com/Xzpy909/tracer-zip/releases/latest";
/// For the program.
const FILES: &str = "https://github.com/Xzpy909/tracer-zip/releases/latest/download/";
/// Half of the signing key, in base64. Without one, no update can be trusted, so none are looked for.
const PUBLIC_KEY: &str = include_str!("../packaging/update/public-key.txt");
/// What is new in this version. The next update has its own list.
const NOTES: &str = include_str!(concat!(
    "../docs/releases/",
    env!("CARGO_PKG_VERSION"),
    ".md"
));
/// Real ones have about 1 kB.
const MOST: u64 = 1 << 20;
/// Downloads that nobody has used for so long are deleted.
const OLD: Duration = Duration::from_secs(24 * 3600);

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Release {
    pub version: String,
    /// Such as "2026-12-28".
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub notes: Vec<String>,
    pub windows: Asset,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Asset {
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

/// How this copy of the program gets a new version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The installer replaces it.
    Installed,
    /// It only says that there is one, for example because it runs from another folder.
    Manual,
}

pub fn kind() -> Kind {
    let uninstaller = std::env::current_exe().map(|exe| exe.with_file_name("uninstall.exe"));
    let is_installed = cfg!(windows) && uninstaller.is_ok_and(|u| u.is_file());
    if is_installed || for_tests("TRACER_ZIP_UPDATE_KIND").is_some_and(|k| k == "installed") {
        Kind::Installed
    } else {
        Kind::Manual
    }
}

/// Reads a variable that only counts in debug builds. In a release, whoever can set one could
/// otherwise make the program accept any update.
fn for_tests(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|_| cfg!(debug_assertions))
}

/// Where updates come from.
#[derive(Clone, Debug)]
pub struct Source {
    pub files: String,
    pub key: Vec<u8>,
}

impl Source {
    pub fn new() -> Option<Self> {
        let key = for_tests("TRACER_ZIP_UPDATE_KEY").unwrap_or_else(|| PUBLIC_KEY.into());
        let key = STANDARD.decode(key.trim()).ok().filter(|k| k.len() == 32)?;
        let files = for_tests("TRACER_ZIP_UPDATE_URL").unwrap_or_else(|| FILES.into());
        Some(Source { files, key })
    }

    fn agent(&self) -> ureq::Agent {
        ureq::Agent::config_builder()
            .user_agent(format!("TracerZip/{VERSION}"))
            .https_only(!self.files.starts_with("http://127.0.0.1:"))
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .build()
            .into()
    }

    /// The newest release, even if it is not newer than this program.
    pub fn newest(&self) -> Result<Release> {
        let agent = self.agent();
        let get = |name: &str| {
            let mut answer = agent.get(format!("{}{name}", self.files)).call()?;
            answer.body_mut().with_config().limit(MOST).read_to_vec()
        };
        let list = get("latest.json").map_err(Error::other)?;
        let signature = get("latest.json.sig").map_err(Error::other)?;
        self.read(&list, &signature)
    }

    fn read(&self, list: &[u8], signature: &[u8]) -> Result<Release> {
        let wrong = || Error::other("The signature of the update is wrong.");
        let signature = STANDARD
            .decode(signature.trim_ascii())
            .map_err(|_| wrong())?;
        UnparsedPublicKey::new(&ED25519, &self.key)
            .verify(list, &signature)
            .map_err(|_| wrong())?;
        serde_json::from_slice(list).map_err(Error::other)
    }

    /// Downloads the installer into a folder, unless it is there already. `progress` gets the
    /// number of bytes.
    pub fn download(
        &self,
        asset: &Asset,
        folder: &Path,
        progress: impl Fn(u64),
    ) -> Result<PathBuf> {
        fs::create_dir_all(folder)?;
        // Several copies of Tracer Zip can run at the same time, so nothing is taken from the
        // address, and an unfinished file never has the final name.
        let path = folder.join(format!("setup-{}.exe", asset.sha256.to_ascii_lowercase()));
        if !asset.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::other("The checksum of the update is not one."));
        }
        if check(&path, asset).is_ok() {
            return Ok(path);
        }
        clean(folder);
        let mut part = tempfile::NamedTempFile::new_in(folder)?;
        let mut answer = self.agent().get(&asset.url).call().map_err(Error::other)?;
        // One more byte shows that it is too long.
        let mut body = answer.body_mut().as_reader().take(asset.size + 1);
        let mut buffer = vec![0; 1 << 16];
        let mut done = 0;
        loop {
            let n = body.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            part.write_all(&buffer[..n])?;
            done += n as u64;
            progress(done);
        }
        part.as_file().sync_all()?;
        check(part.path(), asset)?;
        // Windows cannot run a file that is still open.
        part.into_temp_path().persist(&path).map_err(Error::other)?;
        Ok(path)
    }
}

/// Whether a file is the one that the signed list describes.
pub fn check(path: &Path, asset: &Asset) -> Result<()> {
    let mut file = File::open(path)?;
    let mut sum = Context::new(&SHA256);
    let mut buffer = vec![0; 1 << 16];
    loop {
        match file.read(&mut buffer)? {
            0 => break,
            n => sum.update(&buffer[..n]),
        }
    }
    let sum: String = (sum.finish().as_ref().iter())
        .map(|b| format!("{b:02x}"))
        .collect();
    if file.metadata()?.len() == asset.size && sum.eq_ignore_ascii_case(&asset.sha256) {
        Ok(())
    } else {
        Err(Error::other("The download is damaged."))
    }
}

/// Deletes old installers and unfinished downloads.
pub fn clean(folder: &Path) {
    for file in fs::read_dir(folder).into_iter().flatten().flatten() {
        let time = file.metadata().and_then(|m| m.modified());
        let age = time.map(|t| SystemTime::now().duration_since(t).unwrap_or_default());
        if age.is_ok_and(|a| a > OLD) {
            let _ = fs::remove_file(file.path());
        }
    }
}

/// Deletes programs that the installer has replaced while they were still running.
pub fn clean_replaced() {
    let Some(folder) = std::env::current_exe()
        .ok()
        .filter(|_| kind() == Kind::Installed)
        .and_then(|exe| exe.parent().map(Path::to_owned))
    else {
        return;
    };
    for file in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = file.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("replaced-") && name.ends_with(".exe") {
            // It stays if it is still running.
            let _ = fs::remove_file(file.path());
        }
    }
}

/// Starts the installer without a window. It goes on when this program has ended.
pub fn install(path: &Path, asset: &Asset, opens_again: bool) -> Result<()> {
    // The download can be from days ago.
    check(path, asset)?;
    let mut command = Command::new(path);
    command.arg("/S");
    if opens_again {
        command.arg("/RELAUNCH");
    }
    command.spawn()?;
    Ok(())
}

/// The lines of the notes that start with a dash.
fn lines(notes: &str) -> Vec<String> {
    let lines = notes.lines().filter_map(|l| l.strip_prefix("- "));
    lines.map(|l| l.trim().to_owned()).collect()
}

pub fn own_notes() -> Vec<String> {
    lines(NOTES)
}

/// The numbers of a version, and whether it is a finished one ("1.0.0-rc1" is not).
fn numbers(version: &str) -> Option<([u64; 3], bool)> {
    let (core, is_final) = match version.split_once('-') {
        Some((core, _)) => (core, false),
        None => (version, true),
    };
    let numbers: Vec<_> = (core.split('.').map(|n| n.parse().ok())).collect::<Option<_>>()?;
    Some((numbers.try_into().ok()?, is_final))
}

pub fn is_newer(version: &str, than: &str) -> bool {
    matches!((numbers(version), numbers(than)), (Some(a), Some(b)) if a > b)
}

/// When a new version is installed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum When {
    /// Download it, and then ask.
    #[default]
    Ask,
    /// Download it, and install it when the program is closed.
    Close,
    /// Only tell that there is one.
    Tell,
}

/// What is kept between two runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memo {
    /// Whether to look for updates every day.
    pub looks: bool,
    pub when: When,
    /// When it last looked, in seconds since 1970.
    pub looked: i64,
    /// The newest version at that time.
    pub found: String,
    /// The user does not want this one.
    pub skipped: String,
    /// The version that ran last.
    pub seen: String,
    /// What to show after an update.
    pub reopen: Option<PathBuf>,
}

impl Default for Memo {
    fn default() -> Self {
        Memo {
            looks: true,
            when: When::Ask,
            looked: 0,
            found: String::new(),
            skipped: String::new(),
            seen: String::new(),
            reopen: None,
        }
    }
}

impl Memo {
    fn file(folder: &Path) -> PathBuf {
        folder.join("updates.json")
    }

    pub fn load(folder: &Path) -> Self {
        let text = fs::read(Self::file(folder)).unwrap_or_default();
        serde_json::from_slice(&text).unwrap_or_default()
    }

    /// If this fails, it only means that the program looks for updates again sooner.
    pub fn save(&self, folder: &Path) {
        let save = || -> Result<()> {
            fs::create_dir_all(folder)?;
            let mut file = tempfile::NamedTempFile::new_in(folder)?;
            serde_json::to_writer_pretty(&mut file, self).map_err(Error::other)?;
            file.persist(Self::file(folder)).map_err(Error::other)?;
            Ok(())
        };
        let _ = save();
    }
}
