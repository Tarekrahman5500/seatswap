//! The running app: the engine, the 2 s poll loop and the window's commands.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::Serialize;
use tauri::{AppHandle, Manager, RunEvent, State as Managed, WindowEvent};
use tauri_plugin_notification::NotificationExt;

use crate::cli::{Event, data_dir, now};
use crate::engine::{Effect, Engine, State};
use crate::login::{Pending, Start, find_claude, import, sweep};
use crate::model::{AccountState, Settings};
use crate::store::{DiskStore, read_json, write_atomic};
use crate::usage::Report;
use crate::vault::{OS_STORE, OsStore, Vault};
use crate::{install, tray};

const POLL: std::time::Duration = std::time::Duration::from_secs(2);
const URL_WAIT: std::time::Duration = std::time::Duration::from_secs(30);
const PROJECT_PAGE: &str = "https://github.com/Tarekrahman5500";
const KEYCHAIN: bool = cfg!(target_os = "macos");

pub struct App {
    pub engine: Mutex<Engine<DiskStore, OsStore>>,
    pending: Mutex<Option<Pending>>,
    home: PathBuf,
    data: PathBuf,
}

/// A poisoned lock only means an earlier panic; the data is still usable.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            tray::show_window(app);
        }))
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![
            get_state,
            add_start,
            add_submit,
            add_cancel,
            open_project_page,
            import_current,
            remove_account,
            switch_account,
            set_settings,
            set_statusline,
        ])
        .setup(|app| {
            let state = load()?;
            let first_run = state.engine_is_empty();
            app.manage(state);
            tray::create(app.handle())?;
            if first_run {
                tray::show_window(app.handle());
            }
            let handle = app.handle().clone();
            std::thread::spawn(move || poll(handle));
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the window keeps the app in the tray.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .build(tauri::generate_context!())?
        .run(|app, event| {
            if let RunEvent::Exit = event {
                let shared = app.state::<App>();
                // Wait for a switch in progress, so its locks are released.
                let _engine = lock(&shared.engine);
                // Stops a running sign-in and removes its temporary login.
                drop(lock(&shared.pending).take());
            }
        });
    Ok(())
}

impl App {
    fn engine_is_empty(&self) -> bool {
        lock(&self.engine).state.accounts.is_empty()
    }
}

fn load() -> Result<App, Box<dyn std::error::Error>> {
    let home = dirs::home_dir().ok_or("no home directory")?;
    let data = data_dir().ok_or("no data directory")?;
    std::fs::create_dir_all(&data)?;
    sweep(KEYCHAIN);
    // A damaged file must not keep the app from starting.
    let saved = read_json(&data.join("state.json")).ok();
    let state: State = saved
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    let store = DiskStore {
        home: home.clone(),
        config_dir: None,
        keychain: KEYCHAIN,
    };
    let engine = Engine::new(store, Vault(OS_STORE), state)?;
    Ok(App {
        engine: Mutex::new(engine),
        pending: Mutex::new(None),
        home,
        data,
    })
}

/// No tokens: those live only in the secret store. The statusline reads `settings.json`.
fn save(app: &App, state: &State) {
    let write = |name: &str, json: serde_json::Result<String>| {
        let written = json
            .map_err(|e| e.to_string())
            .and_then(|json| write_atomic(&app.data.join(name), &json).map_err(|e| e.to_string()));
        if let Err(e) = written {
            eprintln!("claude-switcher: could not save {name}: {e}");
        }
    };
    write("state.json", serde_json::to_string(state));
    write("settings.json", serde_json::to_string(&state.settings));
}

fn notify(app: &AppHandle, text: &str) {
    let _ = app
        .notification()
        .builder()
        .title("Claude Switcher")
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

fn poll(app: AppHandle) {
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

#[derive(Serialize)]
struct View {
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
fn get_state(app: Managed<App>) -> View {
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
fn add_start(app: Managed<App>) -> Reply<String> {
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
fn add_cancel(app: Managed<App>) {
    // Dropping it stops `claude` and removes the temporary login.
    drop(lock(&app.pending).take());
}

/// The author's page, in the default browser. A fixed address: the window cannot choose it.
#[tauri::command(async)]
fn open_project_page() -> Reply<()> {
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
fn add_submit(app: Managed<App>, code: String) -> Reply<()> {
    match lock(&app.pending).as_mut() {
        Some(pending) => pending.submit(&code).map_err(text),
        None => Err("No sign-in is running".into()),
    }
}

#[tauri::command(async)]
fn import_current(app: AppHandle) -> Reply<()> {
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
fn remove_account(app: AppHandle, id: String) -> Reply<()> {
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
fn switch_account(app: AppHandle, id: String) -> Reply<()> {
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
fn set_settings(app: AppHandle, favourite: Option<String>, threshold: f64, auto_switch: bool) {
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
fn set_statusline(app: Managed<App>, on: bool) -> Reply<()> {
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

#[cfg(test)]
#[path = "app_tests.rs"]
mod app_tests;
