//! The tray icon: the active account and a click to switch.

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};

use super::notify::publish;
use super::{App, lock};
use crate::model::{AccountState, Window};
use crate::modules::claude_code::cli::now;

const ID: &str = "main";
const SETTINGS: &str = "settings";
const QUIT: &str = "quit";
const ACCOUNT: &str = "account:";

pub fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let (accounts, active) = {
        let shared = app.state::<App>();
        let engine = lock(&shared.engine);
        (engine.state.accounts.clone(), engine.active.clone())
    };
    let mut tray = TrayIconBuilder::with_id(ID)
        .menu(&menu(app, &accounts, &active)?)
        .on_menu_event(|app, event| match event.id().as_ref() {
            SETTINGS => show_window(app),
            QUIT => app.exit(0),
            other => {
                if let Some(id) = other.strip_prefix(ACCOUNT) {
                    // Off the UI thread: a switch can wait on locks and the keychain.
                    let (app, id) = (app.clone(), id.to_string());
                    std::thread::spawn(move || {
                        let effects = lock(&app.state::<App>().engine).switch_manual(&id, now());
                        publish(&app, effects);
                    });
                }
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    update(app, &accounts, &active);
    Ok(())
}

pub fn update(app: &AppHandle, accounts: &[AccountState], active: &str) {
    let Some(tray) = app.tray_by_id(ID) else {
        return;
    };
    match menu(app, accounts, active) {
        Ok(menu) => drop(tray.set_menu(Some(menu))),
        Err(e) => eprintln!("claude-switcher: tray menu: {e}"),
    }
    let current = accounts.iter().find(|a| a.id == active);
    let tip = current.map_or_else(|| "Claude Switcher".into(), line);
    let _ = tray.set_tooltip(Some(tip));
}

fn line(a: &AccountState) -> String {
    let used = |w: &Option<Window>| match w {
        Some(w) if w.resets_at > now() => format!("{:.0}%", w.used_percentage),
        Some(_) => "0%".into(),
        None => "?".into(),
    };
    let login = if a.needs_login { "  (needs login)" } else { "" };
    format!(
        "{}  5h {} · 7d {}{login}",
        a.email,
        used(&a.usage.five_hour),
        used(&a.usage.seven_day)
    )
}

fn menu(app: &AppHandle, accounts: &[AccountState], active: &str) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::new(app)?;
    for a in accounts {
        let id = format!("{ACCOUNT}{}", a.id);
        let item = CheckMenuItem::with_id(app, id, line(a), true, a.id == active, None::<&str>)?;
        menu.append(&item)?;
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(
        app,
        SETTINGS,
        "Settings…",
        true,
        None::<&str>,
    )?)?;
    menu.append(&MenuItem::with_id(app, QUIT, "Quit", true, None::<&str>)?)?;
    Ok(menu)
}
