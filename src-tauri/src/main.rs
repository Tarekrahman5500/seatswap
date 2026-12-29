#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod cli;
mod engine;
mod install;
mod login;
mod model;
mod rules;
mod store;
mod switch;
mod tray;
mod usage;
mod vault;

fn main() {
    if let Some(command @ ("statusline" | "hook")) = std::env::args().nth(1).as_deref() {
        return cli::run(command);
    }
    if let Err(e) = app::run() {
        eprintln!("claude-switcher failed to start: {e}");
        std::process::exit(1);
    }
}
