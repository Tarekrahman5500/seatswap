#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod model;
mod rules;
mod store;
mod switch;
mod usage;
mod vault;

fn main() {
    if let Err(e) = tauri::Builder::default().run(tauri::generate_context!()) {
        eprintln!("claude-switcher failed to start: {e}");
        std::process::exit(1);
    }
}
