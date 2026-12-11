// SPDX-License-Identifier: GPL-2.0-only

mod manifest;

use manifest::{Release, Version};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io::{self, BufReader};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const REPOSITORY: &str = "https://github.com/dvkam/invizbox-firmware/releases";
const INDEX: &str = "invizbox-2-stable.json";
const INSTALL_TAG: &str = "/etc/invizbox-release";
const KEY: &str = "/etc/invizbox-update.pub";
const STATE: &str = "/var/run/invizbox-updater";
const SYSUPGRADE: &str = "/sbin/sysupgrade";
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Deserialize, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum State {
    Unknown,
    Checking,
    Installing,
    Available { version: String },
    Current { version: String },
    Rebooting { version: String },
    Error { message: String },
}

#[derive(Deserialize, Serialize)]
struct Status {
    #[serde(flatten)]
    state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    installed: Option<String>,
}

enum Operation {
    Check,
    Install(String),
}

impl Operation {
    fn new(command: &str, version: Option<String>) -> Result<Self> {
        match (command, version) {
            ("check" | "check-worker", None) => Ok(Self::Check),
            ("install" | "install-worker", Some(version)) if Version::parse(&version).is_some() => {
                Ok(Self::Install(version))
            }
            _ => {
                Err("Expected update action and a stable InvizBox v5 version for installs.".into())
            }
        }
    }
}

fn approved_url(url: &str) -> bool {
    let Some((host, _)) = url
        .strip_prefix("https://")
        .and_then(|rest| rest.split_once('/'))
    else {
        return false;
    };
    matches!(
        host,
        "github.com" | "release-assets.githubusercontent.com" | "objects.githubusercontent.com"
    ) && !url
        .bytes()
        .any(|byte| !byte.is_ascii_graphic() || byte == b'\\')
}

fn download(mut url: String, path: &Path, maximum: u64) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(600);
    let limit = maximum.to_string();
    for _ in 0..=5 {
        if !approved_url(&url) {
            return Err("Update URL redirects outside GitHub HTTPS downloads.".into());
        }
        let timeout = deadline.saturating_duration_since(Instant::now()).as_secs();
        if timeout == 0 {
            return Err("Update download exceeded its time limit.".into());
        }

        // Follow each redirect only after validating the next origin. Curl enforces the
        // size limit while streaming, including responses without Content-Length.
        let output = Command::new("/usr/bin/curl")
            .args([
                "--disable",
                "--silent",
                "--fail",
                "--globoff",
                "--proto",
                "=https",
                "--connect-timeout",
                "15",
                "--max-time",
                &timeout.to_string(),
                "--max-filesize",
                &limit,
                "--write-out",
                "%{http_code}\n%{redirect_url}",
                "--output",
            ])
            .arg(path)
            .arg(&url)
            .output()?;
        if !output.status.success() {
            return Err("Unable to download the update from GitHub within its limits.".into());
        }
        let response = std::str::from_utf8(&output.stdout)?;
        let (status, redirect) = response
            .split_once('\n')
            .ok_or("Invalid download result.")?;
        match status {
            "200" => {
                if fs::metadata(path)?.len() > maximum {
                    return Err("Update download exceeded its size limit.".into());
                }
                return Ok(());
            }
            "301" | "302" | "303" | "307" | "308" => url = redirect.to_owned(),
            _ => return Err("Unexpected HTTP response while checking for updates.".into()),
        }
    }
    Err("Too many redirects while checking for updates.".into())
}

fn verified_release(directory: &Path) -> Result<Release> {
    if fs::read_to_string("/tmp/sysinfo/board_name")?.trim() != manifest::BOARD {
        return Err("Updater requires InvizBox 2.".into());
    }
    let installed = fs::read_to_string(INSTALL_TAG)?;
    let installed =
        Version::parse(installed.trim()).ok_or("Expected a stable InvizBox v5 version.")?;
    if !Path::new(KEY).is_file() {
        return Err("A trusted release key must be provisioned.".into());
    }
    let signature_name = format!("{INDEX}.sig");
    let index = directory.join(INDEX);
    let signature = directory.join(&signature_name);
    for (name, path) in [(INDEX, &index), (&signature_name, &signature)] {
        download(
            format!("{REPOSITORY}/latest/download/{name}"),
            path,
            manifest::MAX_INDEX,
        )?;
    }
    let success = Command::new("/usr/bin/usign")
        .args(["-V", "-p", KEY, "-m"])
        .arg(&index)
        .arg("-x")
        .arg(&signature)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?
        .success();
    if !success {
        return Err("Update signature verification failed.".into());
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    Ok(manifest::parse(&fs::read(index)?, installed, now)?)
}

fn digest(file: File) -> io::Result<String> {
    let mut digest = Sha256::new();
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    io::copy(&mut reader, &mut digest)?;
    Ok(format!("{:x}", digest.finalize()))
}

fn install(release: Release, version: String, directory: &Path) -> Result<State> {
    if !release.available || release.version != version {
        return Err("The available release changed. Check again before installing.".into());
    }
    let file = directory.join(&release.image);
    let url = format!("{REPOSITORY}/download/{version}/{}", release.image);
    download(url, &file, release.bytes)?;
    let staged_file = File::open(&file)?;
    if staged_file.metadata()?.len() != release.bytes || digest(staged_file)? != release.sha256 {
        return Err("Downloaded firmware size or SHA-256 differs.".into());
    }
    // sysupgrade may consume the image after the initiating process exits.
    let staged = Path::new(STATE).join("sysupgrade.bin");
    if !Command::new(SYSUPGRADE)
        .arg("-T")
        .arg(&file)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?
        .success()
    {
        return Err("OpenWrt rejected the firmware image.".into());
    }
    fs::rename(&file, &staged)?;
    let rebooting = State::Rebooting { version };
    save_status(&rebooting)?;
    let launched = Command::new(SYSUPGRADE)
        .arg(&staged)
        .stdout(Stdio::null())
        .status();
    if !launched.is_ok_and(|status| status.success()) {
        let _ = fs::remove_file(&staged);
        return Err("OpenWrt could not start the firmware upgrade.".into());
    }
    Ok(rebooting)
}

fn execute(operation: Operation) -> Result<State> {
    let directory = tempfile::tempdir_in(STATE)?;
    let release = verified_release(directory.path())?;
    match operation {
        Operation::Install(version) => install(release, version, directory.path()),
        Operation::Check if release.available => Ok(State::Available {
            version: release.version,
        }),
        Operation::Check => Ok(State::Current {
            version: release.version,
        }),
    }
}

fn status_path() -> PathBuf {
    Path::new(STATE).join("status.json")
}

fn prepare_runtime() -> Result<()> {
    match DirBuilder::new().mode(0o700).create(STATE) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    let metadata = fs::symlink_metadata(STATE)?;
    if !metadata.is_dir() || metadata.uid() != 0 || metadata.mode() & 0o777 != 0o700 {
        return Err("Updater needs a private runtime directory owned by root.".into());
    }
    Ok(())
}

fn acquire_lock() -> io::Result<Option<File>> {
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(Path::new(STATE).join("install.lock"))?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(lock)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

fn status(state: State) -> Status {
    Status {
        state,
        installed: fs::read_to_string(INSTALL_TAG)
            .ok()
            .map(|tag| tag.trim().to_owned()),
    }
}

fn save_status(state: &State) -> Result<()> {
    let file = tempfile::NamedTempFile::new_in(STATE)?;
    serde_json::to_writer(&file, state)?;
    file.persist(status_path())?;
    Ok(())
}

fn read_status() -> Result<State> {
    let state: State = match File::open(status_path()) {
        Ok(file) => serde_json::from_reader(BufReader::new(file))?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => State::Unknown,
        Err(error) => return Err(error.into()),
    };
    if matches!(state, State::Checking | State::Installing) && acquire_lock()?.is_some() {
        return Ok(State::Unknown);
    }
    Ok(state)
}

fn launch(operation: Operation) -> Result<State> {
    let lock = acquire_lock()?.ok_or("Another update operation is running.")?;
    let mut cmd = Command::new("/usr/libexec/invizbox-updater");
    let pending = match operation {
        Operation::Check => {
            cmd.arg("check-worker");
            State::Checking
        }
        Operation::Install(version) => {
            cmd.args(["install-worker", &version]);
            State::Installing
        }
    };
    save_status(&pending)?;
    // The worker inherits the open file description that holds the operation lock.
    // It never reads stdin. The lock is released by the kernel on worker exit.
    if cmd
        .stdin(Stdio::from(lock))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .is_err()
    {
        let failed = State::Error {
            message: "Unable to start the update worker.".to_owned(),
        };
        save_status(&failed)?;
        return Ok(failed);
    }
    Ok(pending)
}

fn error_state(error: Box<dyn std::error::Error>) -> State {
    State::Error {
        message: error.to_string(),
    }
}

fn main() -> Result<()> {
    prepare_runtime()?;
    let mut args = std::env::args().skip(1);
    let command = args.next().ok_or("Specify an update action.")?;
    let version = args.next();
    if args.next().is_some() {
        return Err("Too many update arguments.".into());
    }
    let result = match command.as_str() {
        "status" if version.is_none() => read_status(),
        "check" | "install" => Operation::new(&command, version).and_then(launch),
        "check-worker" | "install-worker" => {
            let result = execute(Operation::new(&command, version)?).unwrap_or_else(error_state);
            return save_status(&result);
        }
        _ => return Err("Unknown update action.".into()),
    };
    println!(
        "{}",
        serde_json::to_string(&status(result.unwrap_or_else(error_state)))?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_allows_only_literal_https_github_origins() {
        assert!(approved_url(
            "https://github.com/dvkam/invizbox-firmware/releases/latest"
        ));
        assert!(approved_url(
            "https://release-assets.githubusercontent.com/file?x=y"
        ));
        for url in [
            "http://github.com/file",
            "https://github.com.evil.invalid/file",
            "https://github.com@evil.invalid/file",
            "https://github.com:443/file",
            "https://github.com\\@evil.invalid/file",
            "https://github.com/\nfile",
        ] {
            assert!(!approved_url(url), "{url}");
        }
    }

    #[test]
    fn hashes_the_downloaded_bytes() {
        let mut file = tempfile::tempfile().unwrap();
        use io::{Seek, Write};
        file.write_all(b"abc").unwrap();
        file.rewind().unwrap();
        assert_eq!(
            digest(file).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
