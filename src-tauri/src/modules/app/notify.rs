//! What the user is told.

use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

use super::{App, lock, save, tray};
use crate::constants::APP;
use crate::modules::claude_code::cli::now;
use crate::modules::switching::engine::Effect;

pub fn notify(app: &AppHandle, text: &str) {
    let _ = app
        .notification()
        .builder()
        .title(APP.title)
        .body(text)
        .show();
}

/// Saves, redraws the tray and tells the user what happened.
pub fn publish(app: &AppHandle, effects: Vec<Effect>) {
    let shared = app.state::<App>();
    let (state, active) = {
        let engine = lock(&shared.engine);
        // Under the lock, so two threads never write the same file at once.
        save(&shared, &engine.state);
        (engine.state.clone(), engine.active.clone())
    };
    tray::update(app, &state.accounts, &active);
    let name = |id: &str| {
        let found = state.accounts.iter().find(|a| a.id == id);
        found.map_or_else(|| id.to_string(), |a| a.email.clone())
    };
    for effect in effects {
        match effect {
            Effect::Switched { to } => notify(app, &format!("Switched to {}", name(&to))),
            Effect::AllFull { earliest_reset } => notify(app, &all_full(earliest_reset)),
            Effect::NeedsLogin(id) => notify(app, &format!("{} needs a new login", name(&id))),
            Effect::ImportActive => {
                notify(app, "The current Claude login is not saved. Import it.")
            }
            Effect::Failed(why) => notify(app, &format!("Switch failed: {why}")),
            Effect::TypeContinue { at } => {
                let app = app.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(at.saturating_sub(now())));
                    notify(
                        &app,
                        "Type \"continue\" in the stopped Claude Code session.",
                    );
                });
            }
        }
    }
}

fn all_full(earliest_reset: Option<u64>) -> String {
    let minutes = earliest_reset.map(|at| at.saturating_sub(now()) / 60);
    match minutes {
        Some(m) => format!(
            "All accounts are at their limit. One frees up in {}h {}m.",
            m / 60,
            m % 60
        ),
        None => "No account can be used.".into(),
    }
}
