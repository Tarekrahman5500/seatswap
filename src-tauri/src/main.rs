#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod constants;
mod model;
mod modules;

use crate::constants::CLI;
use modules::app;
use modules::claude_code::cli;

fn main() {
    let command = std::env::args().nth(1);
    if let Some(command) = command.filter(|c| c == CLI.statusline || c == CLI.hook) {
        return cli::run(&command);
    }
    if let Err(e) = app::run() {
        eprintln!("claude-switcher failed to start: {e}");
        std::process::exit(1);
    }
}
