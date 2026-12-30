//! The `statusline` and `hook` subcommands Claude Code runs.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::constants::{APP, CLAUDE, CLI, DATA};
use crate::model::{Error, Settings, Usage};
use crate::modules::accounts::store::{read_json, write_atomic};
use crate::modules::switching::usage::Report;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum EventKind {
    RateLimit,
    AuthFailed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub session_id: String,
    pub kind: EventKind,
    pub at: u64,
}

/// Writes `reports/<session_id>.json`.
pub fn record_statusline(stdin: &str, data_dir: &Path, now: u64) -> Result<(), Error> {
    let input = parse(stdin)?;
    let usage: Usage =
        serde_json::from_value(input[CLAUDE.rate_limits].clone()).unwrap_or_default();
    if usage == Usage::default() {
        return Ok(());
    }
    let session_id = session_id(&input)?;
    let report = Report {
        session_id,
        usage,
        at: now,
    };
    write(data_dir.join(DATA.reports), &report.session_id, &report)
}

/// Writes `events/<session_id>.json` for a `StopFailure` hook.
pub fn record_failure(stdin: &str, data_dir: &Path, now: u64) -> Result<(), Error> {
    let input = parse(stdin)?;
    let kind = match input[CLAUDE.error].as_str() {
        Some(e) if e == CLAUDE.rate_limit => EventKind::RateLimit,
        Some(e) if e == CLAUDE.auth_failed => EventKind::AuthFailed,
        _ => return Ok(()),
    };
    let session_id = session_id(&input)?;
    let event = Event {
        session_id,
        kind,
        at: now,
    };
    write(data_dir.join(DATA.events), &event.session_id, &event)
}

fn parse(stdin: &str) -> Result<Value, Error> {
    serde_json::from_str(stdin).map_err(|_| Error::Invalid("hook input".into()))
}

/// Used as a file name, so only the characters of a UUID are accepted.
fn session_id(input: &Value) -> Result<String, Error> {
    let id = input[CLAUDE.session_id].as_str().unwrap_or_default();
    let safe = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    safe.then(|| id.into())
        .ok_or_else(|| Error::Invalid("session id".into()))
}

fn write(dir: PathBuf, name: &str, value: &impl Serialize) -> Result<(), Error> {
    std::fs::create_dir_all(&dir)?;
    let json = serde_json::to_string(value).map_err(|_| Error::Invalid(name.into()))?;
    write_atomic(&dir.join(format!("{name}.json")), &json)
}

/// Runs the user's own statusline with the same input.
fn chain(command: &str, stdin: &str) -> Vec<u8> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    // Claude Code uses bash on Windows when there is one, so do the same.
    let bash = cfg!(windows) && Command::new("bash").arg("--version").output().is_ok();
    let (shell, flag) = match (cfg!(windows), bash) {
        (true, false) => ("cmd", "/C"),
        (true, true) => ("bash", "-c"),
        _ => ("sh", "-c"),
    };
    let child = Command::new(shell)
        .args([flag, command])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn();
    let Ok(mut child) = child else {
        return Vec::new();
    };
    if let Some(mut pipe) = child.stdin.take() {
        // The command may not read its input.
        let _ = pipe.write_all(stdin.as_bytes());
    }
    child
        .wait_with_output()
        .map(|o| o.stdout)
        .unwrap_or_default()
}

/// Where the app and the subcommands meet.
pub fn data_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join(APP.id))
}

/// Both subcommands always succeed: a failure here must not disturb Claude Code.
pub fn run(command: &str) {
    use std::io::{Read, Write};
    let mut stdin = String::new();
    let (Ok(_), Some(dir)) = (std::io::stdin().read_to_string(&mut stdin), data_dir()) else {
        return;
    };
    let now = now();
    let recorded = match command {
        c if c == CLI.statusline => record_statusline(&stdin, &dir, now),
        _ => record_failure(&stdin, &dir, now),
    };
    if let Err(e) = recorded {
        eprintln!("claude-switcher: {e}");
    }
    if command != CLI.statusline {
        return;
    }
    let settings: Settings = read_json(&dir.join(DATA.settings))
        .ok()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    if let Some(previous) = settings.previous_statusline {
        let _ = std::io::stdout().write_all(&chain(&previous, &stdin));
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
#[path = "cli_tests.rs"]
mod cli_tests;
