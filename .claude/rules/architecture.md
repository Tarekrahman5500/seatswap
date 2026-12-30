# Architecture

`src-tauri/src/`:

- `main.rs`: subcommands (`statusline`, `hook`) or the app.
- `constants.rs`, `model.rs`: shared names, limits and types.
- `modules/app/`: state, window commands, poll loop, notifications, tray.
- `modules/accounts/`: Claude Code's login, the saved accounts, sign-in.
- `modules/switching/`: the rules, the engine, one safe switch, usage reports.
- `modules/claude_code/`: the subcommands and the entries in Claude Code's settings.

The window (`ui/`) calls commands; commands call the engine. The rules in
`switching/rules.rs` stay pure: no files, no clock. Disk and secret stores sit
behind the `ClaudeStore` and `SecretStore` traits so tests use fakes.
