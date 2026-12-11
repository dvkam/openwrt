// SPDX-License-Identifier: GPL-2.0-only

use crate::{Result, require};
use serde_json::Value;
use std::fs::{self, OpenOptions, TryLockError};
use std::io::{self, Read, Seek};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;
use wait_timeout::ChildExt;

const CONFIG: &str = "/etc/config";
const DELTA: &str = "/tmp/.uci";
const LOCK: &str = "/var/run/invizbox-network.lock";

pub struct Output {
    pub success: bool,
    pub stdout: String,
}

impl Output {
    pub fn checked(self) -> Result<String> {
        if self.success {
            Ok(self.stdout)
        } else {
            Err("The router command failed.".into())
        }
    }
}

pub fn command(program: &str, args: &[&str], timeout: u64, capture: bool) -> Result<Output> {
    let mut buffer = capture.then(tempfile::tempfile).transpose()?;
    let stdout = match &buffer {
        Some(file) => Stdio::from(file.try_clone()?),
        None => Stdio::null(),
    };
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(Stdio::null())
        .spawn()?;
    let status = match child.wait_timeout(Duration::from_secs(timeout)) {
        Ok(Some(status)) => status,
        result => {
            let _ = child.kill();
            let _ = child.wait();
            result?;
            return Err("The router command timed out.".into());
        }
    };
    let mut stdout = String::new();
    if let Some(file) = &mut buffer {
        file.rewind()?;
        file.take(1024 * 1024 + 1).read_to_string(&mut stdout)?;
        require(
            stdout.len() <= 1024 * 1024,
            "Router command returned too much data.",
        )?;
    }
    Ok(Output {
        success: status.success(),
        stdout,
    })
}

pub fn capture(program: &str, args: &[&str]) -> Result<Output> {
    command(program, args, 5, true)
}

pub fn run(program: &str, args: &[&str]) -> Result<()> {
    command(program, args, 12, false)?.checked()?;
    Ok(())
}

pub fn uci(key: &str) -> Result<String> {
    let output = capture("uci", &["-q", "get", key])?;
    if output.success {
        Ok(output.stdout.trim().to_owned())
    } else {
        Ok(String::new())
    }
}

pub fn radios() -> Result<Value> {
    let status = capture("ubus", &["call", "network.wireless", "status"])?.checked()?;
    let radios: std::collections::BTreeMap<String, Value> = serde_json::from_str(&status)?;
    Ok(serde_json::json!({"radios": radios.into_keys().collect::<Vec<_>>()}))
}

pub struct Section<'a> {
    pub name: &'a str,
    pub kind: &'static str,
    pub fields: Vec<(&'static str, &'a str)>,
}

pub type Changes<'a> = &'a [(&'static str, Vec<Section<'a>>)];

fn stage_package(work: &Path, delta: &Path, package: &str, updates: &[Section<'_>]) -> Result<()> {
    let work = work.to_str().ok_or("Invalid UCI staging path.")?;
    let delta = delta.to_str().ok_or("Invalid UCI staging path.")?;
    let prefix = ["-c", work, "-C", work, "-t", delta];
    for section in updates {
        let target = format!("{package}.{}", section.name);
        let found = capture(
            "uci",
            &[prefix.as_slice(), &["-q", "get", &target]].concat(),
        )?;
        if found.success {
            require(
                found.stdout.trim() == section.kind,
                "Configuration section has a different type.",
            )?;
        }
        let section_kind = format!("{target}={}", section.kind);
        run(
            "uci",
            &[prefix.as_slice(), &["set", &section_kind]].concat(),
        )?;
        for (key, value) in &section.fields {
            let assignment = format!("{target}.{key}={value}");
            run("uci", &[prefix.as_slice(), &["set", &assignment]].concat())?;
        }
    }
    run("uci", &[prefix.as_slice(), &["commit", package]].concat())
}

pub fn checked_edits(changes: Changes<'_>, activate: impl Fn() -> Result<()>) -> Result<()> {
    edit_paths(
        Path::new(CONFIG),
        Path::new(DELTA),
        Path::new(LOCK),
        changes,
        activate,
    )
}

fn edit_paths(
    config: &Path,
    pending: &Path,
    lock_path: &Path,
    changes: Changes<'_>,
    activate: impl Fn() -> Result<()>,
) -> Result<()> {
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(lock_path)?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Err("Another network change is running.".into()),
        Err(TryLockError::Error(error)) => return Err(error.into()),
    }

    let work = tempfile::tempdir_in(config.parent().ok_or("Missing UCI parent directory.")?)?;
    let staged = work.path().join("staged");
    let delta = work.path().join("delta");
    fs::create_dir(&staged)?;
    fs::create_dir(&delta)?;
    let mut originals = Vec::with_capacity(changes.len());
    for (package, _) in changes {
        let live = config.join(package);
        require(
            !pending.join(package).exists(),
            "Save or discard pending UCI edits first.",
        )?;
        require(
            fs::symlink_metadata(&live)?.is_file(),
            "UCI configuration is not a regular file.",
        )?;
        let original = fs::read(&live)?;
        fs::copy(&live, staged.join(package))?;
        fs::copy(&live, work.path().join(package))?;
        originals.push(original);
    }
    for (package, updates) in changes {
        stage_package(&staged, &delta, package, updates)?;
    }
    for ((package, _), original) in changes.iter().zip(&originals) {
        let live = config.join(package);
        require(
            fs::symlink_metadata(&live)?.is_file()
                && fs::read(live)? == *original
                && !pending.join(package).exists(),
            "Network configuration changed. Retry after saving the other edits.",
        )?;
    }

    let mut replaced = Vec::new();
    let result = (|| {
        for (package, _) in changes {
            let live = config.join(package);
            let staged_file = staged.join(package);
            fs::set_permissions(&staged_file, fs::metadata(&live)?.permissions())?;
            fs::rename(staged_file, live)?;
            replaced.push(*package);
        }
        activate()
    })();

    if result.is_err() && !replaced.is_empty() {
        let mut rollback_error = None;
        for package in replaced.into_iter().rev() {
            if let Err(error) = fs::rename(work.path().join(package), config.join(package)) {
                rollback_error = Some(error);
            }
        }
        let activated = activate();
        if let Some(error) = rollback_error {
            let backups = work.keep();
            eprintln!(
                "UCI rollback failed: {error}. Private backups: {}",
                backups.display()
            );
            return Err("Network rollback could not restore every configuration file.".into());
        }
        if activated.is_err() {
            return Err(
                "Previous configuration was restored. Reload the network to apply it.".into(),
            );
        }
    }
    result
}

pub fn is_io_error(error: &(dyn std::error::Error + 'static)) -> bool {
    error.is::<io::Error>() || error.is::<serde_json::Error>()
}
