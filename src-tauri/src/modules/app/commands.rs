//! The window's commands.

use std::path::PathBuf;

use serde::Serialize;
use tauri::{AppHandle, Manager, State as Managed};

use super::notify::publish;
use super::{App, KEYCHAIN, lock, save};
use crate::model::{AccountState, Settings};
use crate::modules::accounts::login::{Pending, Start, find_claude, import};
use crate::modules::accounts::store::write_atomic;
use crate::modules::claude_code::cli::now;
use crate::modules::claude_code::install;
use crate::modules::switching::engine::Effect;

const URL_WAIT: std::time::Duration = std::time::Duration::from_secs(30);
const PROJECT_PAGE: &str = "https://github.com/Tarekrahman5500";

#[derive(Serialize)]
pub struct View {
    accounts: Vec<AccountState>,
    active: String,
    settings: Settings,
    statusline_installed: bool,
    signing_in: bool,
    version: &'static str,
}

type Reply<T> = Result<T, String>;

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn claude_settings(app: &App) -> PathBuf {
    app.home.join(".claude/settings.json")
}

#[tauri::command(async)]
pub fn get_state(app: Managed<App>) -> View {
    let installed = std::fs::read_to_string(claude_settings(&app))
        .is_ok_and(|s| s.contains("claude-switcher") && s.contains(" statusline"));
    let signing_in = lock(&app.pending).is_some();
    let engine = lock(&app.engine);
    View {
        accounts: engine.state.accounts.clone(),
        active: engine.active.clone(),
        settings: engine.state.settings.clone(),
        statusline_installed: installed,
        signing_in,
        version: env!("CARGO_PKG_VERSION"),
    }
}

/// Starts a sign-in and returns its link, for use in another browser profile.
#[tauri::command(async)]
pub fn add_start(app: Managed<App>) -> Reply<String> {
    let claude = find_claude(&app.home).ok_or("Claude Code was not found")?;
    let start = Start {
        claude: &claude,
        home: app.home.clone(),
        keychain: KEYCHAIN,
    };
    let mut pending = Pending::start(start).map_err(text)?;
    let url = pending.url(URL_WAIT).map_err(text)?;
    *lock(&app.pending) = Some(pending);
    Ok(url)
}

#[tauri::command(async)]
pub fn add_cancel(app: Managed<App>) {
    // Dropping it stops `claude` and removes the temporary login.
    drop(lock(&app.pending).take());
}

/// The author's page, in the default browser. A fixed address: the window cannot choose it.
#[tauri::command(async)]
pub fn open_project_page() -> Reply<()> {
    let (program, args): (&str, &[&str]) = if cfg!(target_os = "macos") {
        ("open", &[])
    } else if cfg!(windows) {
        ("cmd", &["/C", "start", ""])
    } else {
        ("xdg-open", &[])
    };
    let opened = std::process::Command::new(program)
        .args(args)
        .arg(PROJECT_PAGE)
        .spawn();
    opened.map(drop).map_err(text)
}

#[tauri::command(async)]
pub fn add_submit(app: Managed<App>, code: String) -> Reply<()> {
    match lock(&app.pending).as_mut() {
        Some(pending) => pending.submit(&code).map_err(text),
        None => Err("No sign-in is running".into()),
    }
}

#[tauri::command(async)]
pub fn import_current(app: AppHandle) -> Reply<()> {
    let shared = app.state::<App>();
    {
        let mut engine = lock(&shared.engine);
        let record = import(&engine.store, &engine.vault).map_err(text)?;
        engine.sync(Some(&record.id)).map_err(text)?;
    }
    publish(&app, Vec::new());
    Ok(())
}

#[tauri::command(async)]
pub fn remove_account(app: AppHandle, id: String) -> Reply<()> {
    let shared = app.state::<App>();
    {
        let mut engine = lock(&shared.engine);
        engine.vault.remove(&id).map_err(text)?;
        engine.sync(None).map_err(text)?;
    }
    publish(&app, Vec::new());
    Ok(())
}

#[tauri::command(async)]
pub fn switch_account(app: AppHandle, id: String) -> Reply<()> {
    let effects = lock(&app.state::<App>().engine).switch_manual(&id, now());
    let problem = effects.iter().find_map(|effect| match effect {
        Effect::Failed(why) => Some(format!("Switch failed: {why}")),
        Effect::ImportActive => Some("Import the current login first.".into()),
        _ => None,
    });
    publish(&app, effects);
    problem.map_or(Ok(()), Err)
}

#[tauri::command(async)]
pub fn set_settings(app: AppHandle, favourite: Option<String>, threshold: f64, auto_switch: bool) {
    {
        let shared = app.state::<App>();
        let mut engine = lock(&shared.engine);
        let settings = &mut engine.state.settings;
        settings.favourite = favourite;
        settings.threshold = threshold.clamp(1.0, 100.0);
        settings.auto_switch = auto_switch;
    }
    publish(&app, Vec::new());
}

/// Adds or removes our statusline and hook in Claude Code's settings.
#[tauri::command(async)]
pub fn set_statusline(app: Managed<App>, on: bool) -> Reply<()> {
    let path = claude_settings(&app);
    let current = match std::fs::read_to_string(&path) {
        Ok(current) => current,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "{}".into(),
        Err(e) => return Err(text(e)),
    };
    let mut engine = lock(&app.engine);
    let new = if on {
        // An AppImage runs from a mount that is gone after exit.
        let exe = match std::env::var_os("APPIMAGE") {
            Some(image) => PathBuf::from(image),
            None => std::env::current_exe().map_err(text)?,
        };
        let (new, previous) = install::install(&current, &exe).map_err(text)?;
        if previous.is_some() {
            engine.state.settings.previous_statusline = previous;
        }
        new
    } else {
        let previous = engine.state.settings.previous_statusline.as_deref();
        install::uninstall(&current, previous).map_err(text)?
    };
    // Saved before Claude Code can run the new statusline, which reads it.
    save(&app, &engine.state);
    std::fs::create_dir_all(app.home.join(".claude")).map_err(text)?;
    write_atomic(&path, &new).map_err(text)?;
    // Forgotten only once the file has it back.
    if !on {
        engine.state.settings.previous_statusline = None;
        save(&app, &engine.state);
    }
    Ok(())
}
