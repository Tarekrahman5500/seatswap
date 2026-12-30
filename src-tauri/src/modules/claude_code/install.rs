//! Adds and removes our entries in Claude Code's `settings.json`.

use std::path::Path;

use serde_json::{Map, Value, json};

use crate::constants::{APP, CLAUDE, CLI};
use crate::model::Error;

/// Returns the new JSON and the statusline command that was there before.
pub fn install(settings_json: &str, exe: &Path) -> Result<(String, Option<String>), Error> {
    let mut root = parse(settings_json)?;
    // Forward slashes: Claude Code runs these through bash on Windows too.
    let exe = exe.to_string_lossy().replace('\\', "/");
    let previous = root[CLAUDE.status_line]["command"]
        .as_str()
        .filter(|c| !ours(c, CLI.statusline))
        .map(String::from);
    let line = object(&mut root, CLAUDE.status_line)?;
    line.insert("type".into(), "command".into());
    line.insert(
        "command".into(),
        format!("\"{exe}\" {}", CLI.statusline).into(),
    );

    let hooks = object(&mut root, CLAUDE.hooks)?;
    let list = hooks
        .entry(CLAUDE.stop_failure)
        .or_insert_with(|| json!([]));
    let list = list.as_array_mut().ok_or_else(invalid)?;
    list.retain(|entry| !is_our_hook(entry));
    let hook = json!({"type": "command", "command": format!("\"{exe}\" {}", CLI.hook)});
    list.push(json!({"matcher": format!("{}|{}", CLAUDE.rate_limit, CLAUDE.auth_failed), "hooks": [hook]}));
    Ok((format!("{root:#}"), previous))
}

pub fn uninstall(settings_json: &str, previous: Option<&str>) -> Result<String, Error> {
    let mut root = parse(settings_json)?;
    let mine = root[CLAUDE.status_line]["command"]
        .as_str()
        .is_some_and(|c| ours(c, CLI.statusline));
    if mine {
        match previous {
            Some(command) => root[CLAUDE.status_line]["command"] = command.into(),
            None => drop(root_mut(&mut root)?.shift_remove(CLAUDE.status_line)),
        }
    }
    if let Some(list) = root
        .pointer_mut(&format!("/{}/{}", CLAUDE.hooks, CLAUDE.stop_failure))
        .and_then(Value::as_array_mut)
    {
        list.retain(|entry| !is_our_hook(entry));
        if list.is_empty() {
            let hooks = object(&mut root, CLAUDE.hooks)?;
            hooks.shift_remove(CLAUDE.stop_failure);
            if hooks.is_empty() {
                root_mut(&mut root)?.shift_remove(CLAUDE.hooks);
            }
        }
    }
    Ok(format!("{root:#}"))
}

fn invalid() -> Error {
    Error::Invalid(CLAUDE.settings.into())
}

fn parse(text: &str) -> Result<Value, Error> {
    let value: Value = serde_json::from_str(text).map_err(|_| invalid())?;
    value.is_object().then_some(value).ok_or_else(invalid)
}

fn root_mut(root: &mut Value) -> Result<&mut Map<String, Value>, Error> {
    root.as_object_mut().ok_or_else(invalid)
}

/// The object at `key`, created if missing.
fn object<'a>(root: &'a mut Value, key: &str) -> Result<&'a mut Map<String, Value>, Error> {
    let value = root_mut(root)?.entry(key).or_insert_with(|| json!({}));
    value.as_object_mut().ok_or_else(invalid)
}

fn ours(command: &str, subcommand: &str) -> bool {
    command.contains(APP.id) && command.ends_with(&format!(" {subcommand}"))
}

fn is_our_hook(entry: &Value) -> bool {
    entry[CLAUDE.hooks].as_array().is_some_and(|h| {
        h.iter()
            .any(|h| h["command"].as_str().is_some_and(|c| ours(c, CLI.hook)))
    })
}

#[cfg(test)]
#[path = "install_tests.rs"]
mod install_tests;
