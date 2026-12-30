//! Adds and removes our entries in Claude Code's `settings.json`.

use std::path::Path;

use serde_json::{Map, Value, json};

use crate::model::Error;

const MATCHER: &str = "rate_limit|authentication_failed";

/// Returns the new JSON and the statusline command that was there before.
pub fn install(settings_json: &str, exe: &Path) -> Result<(String, Option<String>), Error> {
    let mut root = parse(settings_json)?;
    // Forward slashes: Claude Code runs these through bash on Windows too.
    let exe = exe.to_string_lossy().replace('\\', "/");
    let previous = root["statusLine"]["command"]
        .as_str()
        .filter(|c| !ours(c, "statusline"))
        .map(String::from);
    let line = object(&mut root, "statusLine")?;
    line.insert("type".into(), "command".into());
    line.insert("command".into(), format!("\"{exe}\" statusline").into());

    let hooks = object(&mut root, "hooks")?;
    let list = hooks.entry("StopFailure").or_insert_with(|| json!([]));
    let list = list.as_array_mut().ok_or_else(invalid)?;
    list.retain(|entry| !is_our_hook(entry));
    let hook = json!({"type": "command", "command": format!("\"{exe}\" hook")});
    list.push(json!({"matcher": MATCHER, "hooks": [hook]}));
    Ok((format!("{root:#}"), previous))
}

pub fn uninstall(settings_json: &str, previous: Option<&str>) -> Result<String, Error> {
    let mut root = parse(settings_json)?;
    let mine = root["statusLine"]["command"]
        .as_str()
        .is_some_and(|c| ours(c, "statusline"));
    if mine {
        match previous {
            Some(command) => root["statusLine"]["command"] = command.into(),
            None => drop(root_mut(&mut root)?.shift_remove("statusLine")),
        }
    }
    if let Some(list) = root
        .pointer_mut("/hooks/StopFailure")
        .and_then(Value::as_array_mut)
    {
        list.retain(|entry| !is_our_hook(entry));
        if list.is_empty() {
            let hooks = object(&mut root, "hooks")?;
            hooks.shift_remove("StopFailure");
            if hooks.is_empty() {
                root_mut(&mut root)?.shift_remove("hooks");
            }
        }
    }
    Ok(format!("{root:#}"))
}

fn invalid() -> Error {
    Error::Invalid("settings.json".into())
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
    command.contains("claude-switcher") && command.ends_with(&format!(" {subcommand}"))
}

fn is_our_hook(entry: &Value) -> bool {
    entry["hooks"].as_array().is_some_and(|h| {
        h.iter()
            .any(|h| h["command"].as_str().is_some_and(|c| ours(c, "hook")))
    })
}

#[cfg(test)]
#[path = "install_tests.rs"]
mod install_tests;
