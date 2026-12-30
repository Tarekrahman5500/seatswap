//! The running app: state, startup and shutdown.

mod commands;
mod notify;
mod poll;
mod tray;

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use tauri::{Manager, RunEvent, WindowEvent};

use crate::modules::accounts::login::{Pending, sweep};
use crate::modules::accounts::store::{DiskStore, read_json, write_atomic};
use crate::modules::accounts::vault::{OS_STORE, OsStore, Vault};
use crate::modules::claude_code::cli::data_dir;
use crate::modules::switching::engine::{Engine, State};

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
            commands::get_state,
            commands::add_start,
            commands::add_submit,
            commands::add_cancel,
            commands::open_project_page,
            commands::import_current,
            commands::remove_account,
            commands::switch_account,
            commands::set_settings,
            commands::set_statusline,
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
            std::thread::spawn(move || poll::poll(handle));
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
