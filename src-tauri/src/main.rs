#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod model;
mod modules;

use modules::app;
use modules::claude_code::cli;

fn main() {
    if let Some(command @ ("statusline" | "hook")) = std::env::args().nth(1).as_deref() {
        return cli::run(command);
    }
    if let Err(e) = app::run() {
        eprintln!("claude-switcher failed to start: {e}");
        std::process::exit(1);
    }
}
