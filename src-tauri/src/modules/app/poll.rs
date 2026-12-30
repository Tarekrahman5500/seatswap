//! The 2 s loop: what the subcommands left and a finished sign-in.

use std::path::Path;

use tauri::{AppHandle, Manager};

use super::notify::{notify, publish};
use super::{App, lock};
use crate::modules::accounts::store::read_json;
use crate::modules::claude_code::cli::{Event, now};
use crate::modules::switching::engine::Effect;
use crate::modules::switching::usage::Report;

const POLL: std::time::Duration = std::time::Duration::from_secs(2);

trait Stamped {
    fn at(&self) -> u64;
}

impl Stamped for Report {
    fn at(&self) -> u64 {
        self.at
    }
}

impl Stamped for Event {
    fn at(&self) -> u64 {
        self.at
    }
}

/// Reads and removes what the subcommands left, oldest first.
fn take<T: serde::de::DeserializeOwned + Stamped>(dir: &Path) -> Vec<T> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let json = entries.flatten().map(|e| e.path());
    let mut found: Vec<T> = json
        .filter(|path| path.extension().is_some_and(|x| x == "json"))
        .filter_map(|path| {
            let value = read_json(&path)
                .ok()
                .and_then(|v| serde_json::from_value(v).ok());
            let _ = std::fs::remove_file(path);
            value
        })
        .collect();
    found.sort_by_key(Stamped::at);
    found
}

pub fn poll(app: AppHandle) {
    let shared = app.state::<App>();
    // Reports from before this run describe whoever was logged in then.
    let started = now();
    let mut shown = String::new();
    loop {
        std::thread::sleep(POLL);
        let mut effects = finish_login(&app);
        {
            let mut engine = lock(&shared.engine);
            // Older ones describe whoever was logged in before this run.
            for report in take::<Report>(&shared.data.join("reports")) {
                if report.at >= started {
                    effects.extend(engine.on_report(&report, now()));
                }
            }
            for event in take::<Event>(&shared.data.join("events")) {
                if event.at >= started {
                    effects.extend(engine.on_event(&event, now()));
                }
            }
            effects.extend(engine.tick(now()));
        }
        // Redrawing the menu every tick would close it under the user's pointer.
        let current = {
            let engine = lock(&shared.engine);
            format!("{}{:?}", engine.active, engine.state.accounts)
        };
        if current != shown || !effects.is_empty() {
            shown = current;
            publish(&app, effects);
        }
    }
}

/// Saves the account once the browser sign-in is over.
fn finish_login(app: &AppHandle) -> Vec<Effect> {
    let shared = app.state::<App>();
    let done = lock(&shared.pending).take_if(|p| p.exited());
    let Some(pending) = done else {
        return Vec::new();
    };
    // Held over the save too: the account list must not change under it.
    let added = {
        let mut engine = lock(&shared.engine);
        pending.finish(&engine.vault).and_then(|record| {
            engine.sync(Some(&record.id))?;
            Ok(record)
        })
    };
    match added {
        Ok(record) => notify(app, &format!("Added {}", record.email)),
        Err(e) => notify(app, &format!("Sign-in failed: {e}")),
    }
    Vec::new()
}

#[cfg(test)]
#[path = "poll_tests.rs"]
mod poll_tests;
