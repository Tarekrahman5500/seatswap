# Claude Switcher Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A tray app that switches the Claude Code login to another account before the active one hits its 5-hour or weekly limit.

**Architecture:** One Tauri 2 binary. Run normally it is the tray app; run as `claude-switcher statusline` or `claude-switcher hook` it records usage for the app to read. All decisions live in pure modules; storage sits behind two traits so tests use fakes.

**Tech Stack:** Rust 2024, Tauri 2, plain HTML/JS settings window (no framework), `serde`/`serde_json`, `keyring` 3, `dirs`, `tauri-plugin-notification`, `tauri-plugin-single-instance`.

**Spec:** `docs/superpowers/specs/2026-12-29-claude-switcher-design.md`

## Global Constraints

- macOS, Windows, Linux. Do not claim a platform works until it has run there.
- Tokens are never logged, printed, put in process arguments, or written to test fixtures. Fixtures use values like `fake-a`.
- In Claude Code's credentials, only the `claudeAiOauth` key is replaced. Every other key is kept.
- In `~/.claude.json` only `oauthAccount` is replaced; in `~/.claude/settings.json` only `statusLine` and `hooks.StopFailure` are touched.
- Every write to a Claude Code file is atomic (temp file, then rename) and keeps the file mode.
- Threshold default 95. Switch re-check window 120 s. "Type continue" notice delay 65 s.
- No `unwrap()`/`expect()` outside tests. Tests live in `foo_tests.rs` next to `foo.rs`.
- Commit steps run only if the user has allowed commits; ask once before Task 1.
- `cargo` commands run in `src-tauri/`.

## Review Focus

1. Credentials also hold other logins (for example MCP server OAuth). A switch must not move or lose them. (Task 4)
2. An idle session reports the old account's numbers long after a switch. No second switch. (Task 3)
3. The user ran `/login` by hand with an account not in the vault. It must not be overwritten. (Task 6)
4. `settings.json` already has a statusline and hooks, or is not valid JSON. Keep them; refuse to write on invalid JSON. (Task 7)
5. The statusline report and the rate-limit hook fire together, or an old-token error arrives just after a switch. Exactly one switch. (Task 9)

## File Structure

```
src-tauri/src/
  main.rs      # dispatch: statusline | hook | tray app
  model.rs     # shared types
  rules.rs     # which account to use
  usage.rs     # which account a report belongs to
  store.rs     # Claude Code's own login and oauthAccount
  vault.rs     # saved accounts in the OS secret store
  switch.rs    # one safe switch
  cli.rs       # statusline and hook subcommands
  install.rs   # edits settings.json
  login.rs     # add / import account
  engine.rs    # reports in, switches out
  tray.rs      # tray menu, window commands, file polling
ui/index.html  # accounts and settings
```

---

### Task 1: Check what the design assumes

No product code. Needs the user: two Claude accounts and a normal terminal. All checks run in throwaway `CLAUDE_CONFIG_DIR`s; the real login is never swapped.

**Files:** Create: `docs/findings.md`

- [ ] **Step 1: Statusline data.** Point `statusLine` in a throwaway `CLAUDE_CONFIG_DIR` at a command that saves stdin to a file. Log in, send one message in the terminal UI, then in the IDE extension. Record whether `rate_limits.five_hour` and `seven_day` with `used_percentage` and `resets_at` appear in each.
- [ ] **Step 2: Add-account flow.** Run `CLAUDE_CONFIG_DIR=<temp> claude auth login`. Record where the login is stored (keychain service name or file), and that the default login still works.
- [ ] **Step 3: Secret shape.** List the top-level keys of the credentials JSON and its byte length. Keys and length only, never values. Check whether `.credentials.json.overflow*` or `.sealed` files exist and when Claude Code uses them.
- [ ] **Step 4: Real swap.** Log two accounts into two throwaway dirs (Step 2), then swap the second's `claudeAiOauth` and `oauthAccount` into the first under its running terminal session. Record which account serves the next reply and the one after 65 s.
- [ ] **Step 5: Expired token.** In the throwaway dir, swap in a login with `expiresAt` edited into the past. Record whether Claude Code refreshes it.
- [ ] **Step 6: Locks.** While Claude Code refreshes, run `ls -A` on the config dir filtered for `lock`, and look for a lock beside `.claude.json`. Record the names, file or directory, content, and how long they live.
- [ ] **Step 7: Token owner.** Find a source that names the account from the token itself. Check whether `claude auth status` does, or only echoes the cached `oauthAccount`: put account B's token next to A's `oauthAccount` and see which it reports. Also record whether a token refresh rewrites `oauthAccount`.
- [ ] **Step 8: Gate.** If Step 1 shows no `rate_limits`, or Step 4 fails, stop and bring the result to the user. Otherwise update the tasks below where the findings differ.

### Task 2: Scaffold, types and switching rules

**Files:** Create: `src-tauri/` (Tauri 2 project), `ui/index.html`, `model.rs`, `rules.rs`, `rules_tests.rs`

**Interfaces — Produces:**

```rust
pub struct Window { pub used_percentage: f64, pub resets_at: u64 }          // epoch seconds
pub struct Usage { pub five_hour: Option<Window>, pub seven_day: Option<Window> }
pub struct AccountState { pub id: String, pub email: String, pub usage: Usage, pub needs_login: bool,
                          pub exhausted_until: Option<u64> }  // set by a rate-limit event
pub struct Settings { pub favourite: Option<String>, pub threshold: f64, pub auto_switch: bool,
                      pub previous_statusline: Option<String> }
pub enum Decision { Stay, Switch(String), AllFull { earliest_reset: Option<u64> } }
pub struct RuleInput<'a> { pub accounts: &'a [AccountState], pub active: &'a str,
                           pub settings: &'a Settings, pub left_favourite: bool, pub now: u64 }
pub fn decide(input: RuleInput) -> Decision
```

`id` is `oauthAccount.accountUuid`. `left_favourite` is true only when the app itself switched away from the favourite, so a manual choice is not undone.

- [ ] **Step 1: Scaffold** with `npm create tauri-app@latest` (vanilla), `git init`, then `cargo test` passes.
- [ ] **Step 2: Write failing tests** in `rules_tests.rs`:
  - `below_threshold_stays`: 94.9 gives `Stay`.
  - `either_window_triggers`: five_hour 95, and separately seven_day 95, give `Switch`.
  - `favourite_first_then_list_order`
  - `past_reset_counts_as_free`: used 100 with `resets_at < now` is a valid target.
  - `needs_login_is_skipped`
  - `exhausted_until_triggers_and_excludes`: a future `exhausted_until` switches away even at 80% or unknown usage, and is not a target.
  - `all_full_reports_earliest_reset`: earliest time at which any account is usable again.
  - `returns_to_favourite_only_if_app_left_it`
  - `auto_switch_off_stays`
- [ ] **Step 3: Run** `cargo test rules` — FAIL.
- [ ] **Step 4: Implement** `decide`. Unknown usage counts as free.
- [ ] **Step 5: Run** `cargo test rules` — PASS. Commit `feat: switching rules`.

### Task 3: Report attribution

**Files:** Create: `usage.rs`, `usage_tests.rs`

**Interfaces — Produces:**

```rust
pub struct Report { pub session_id: String, pub usage: Usage, pub at: u64 }
#[derive(Default)] pub struct Tracker { /* last usage per session, previous account's usage */ }
impl Tracker {
    pub fn switched(&mut self, previous: &Usage);
    pub fn accept(&mut self, report: &Report) -> Option<Usage>;  // Some = belongs to the active account
}
```

- [ ] **Step 1: Write failing tests:**
  - `accepts_before_any_switch`
  - `idle_session_repeating_old_numbers_is_ignored`: same report 600 s after `switched` gives `None`.
  - `changed_report_from_old_session_is_accepted`
  - `both_windows_resets_matching_previous_is_ignored`: even with a different percentage.
  - `one_matching_reset_is_accepted`: reset times may be rounded and coincide.
  - `new_session_is_accepted`
- [ ] **Step 2: Run** `cargo test usage` — FAIL.
- [ ] **Step 3: Implement** `Tracker`.
- [ ] **Step 4: Run** `cargo test usage` — PASS. Commit `feat: usage attribution`.

### Task 4: Claude Code's login storage

**Files:** Create: `store.rs`, `store_tests.rs`

**Interfaces — Produces:**

```rust
pub trait ClaudeStore {
    fn read_oauth(&self) -> Result<Option<Value>, Error>;      // the claudeAiOauth value
    fn write_oauth(&self, oauth: &Value) -> Result<(), Error>;
    fn read_account(&self) -> Result<Option<Value>, Error>;    // oauthAccount
    fn write_account(&self, account: &Value) -> Result<(), Error>;
}
pub struct DiskStore { pub config_dir: Option<PathBuf> }       // None = default login
impl ClaudeStore for DiskStore
```

macOS: keychain service `Claude Code-credentials` (suffixed for a custom dir, as recorded in Task 1), written through `security -i` on stdin. Windows and Linux: `.credentials.json`. `Error` is one enum in `model.rs`; its messages never include file content.

- [ ] **Step 1: Write failing tests** on a temp dir:
  - `write_oauth_keeps_other_credential_keys`: `mcpOAuth` survives unchanged.
  - `write_account_keeps_other_claude_json_keys`
  - `invalid_json_is_an_error_and_file_is_untouched`
  - `missing_file_reads_as_none`
  - `file_mode_stays_0600` (unix)
  - `keychain_round_trip_over_5kb` (`#[ignore]`): `security -i` may truncate long lines. If it fails, use another write method that keeps the token out of process arguments.
- [ ] **Step 2: Run** `cargo test store` — FAIL.
- [ ] **Step 3: Implement** `DiskStore`. File tests force the file backend; the keychain test uses a suffixed service and deletes it.
- [ ] **Step 4: Run** `cargo test store` — PASS; on macOS also `cargo test store -- --ignored`. Commit `feat: claude login store`.

### Task 5: Vault

**Files:** Create: `vault.rs`, `vault_tests.rs`

**Interfaces — Produces:**

```rust
pub trait SecretStore { fn get(&self, key: &str) -> Result<Option<String>, Error>;
                        fn set(&self, key: &str, value: &str) -> Result<(), Error>;
                        fn delete(&self, key: &str) -> Result<(), Error>; }
pub struct Record { pub id: String, pub email: String, pub oauth: Value, pub oauth_account: Value }
pub struct Vault<S: SecretStore>(pub S);
impl<S: SecretStore> Vault<S> {
    pub fn save(&self, record: &Record) -> Result<(), Error>;   // replaces same id
    pub fn load(&self, id: &str) -> Result<Option<Record>, Error>;
    pub fn remove(&self, id: &str) -> Result<(), Error>;
    pub fn ids(&self) -> Result<Vec<String>, Error>;            // in the order added
}
```

Windows Credential Manager limits a secret to 2560 bytes, so values are split into parts of 1200 characters.

- [ ] **Step 1: Write failing tests** with a `HashMap` fake that rejects values over 1200 characters: `save_load_round_trip_of_large_record` (5000 chars), `shorter_resave_leaves_no_old_parts`, `remove_deletes_all_parts`, `ids_keep_add_order`.
- [ ] **Step 2: Run** `cargo test vault` — FAIL.
- [ ] **Step 3: Implement** `Vault`, and `KeyringStore` over the `keyring` crate with each OS's native backend feature enabled (otherwise it may keep secrets only in memory). Add an `#[ignore]` test that writes in one run and reads in a second.
- [ ] **Step 4: Run** `cargo test vault` — PASS. Commit `feat: account vault`.

### Task 6: One safe switch

**Files:** Create: `switch.rs`, `switch_tests.rs`

**Interfaces — Consumes:** `ClaudeStore`, `Vault`, `Record`.
**Produces:**

```rust
pub enum Recheck { Held, Restored { from: String } }
pub fn switch_to<S: SecretStore>(store: &dyn ClaudeStore, vault: &Vault<S>, target: &str)
    -> Result<Option<String>, Error>;      // Some = id that was active
pub struct Written<'a> { pub target: &'a str, pub previous: &'a str, pub oauth: &'a Value }
pub fn recheck<S: SecretStore>(store: &dyn ClaudeStore, vault: &Vault<S>, written: Written)
    -> Result<Recheck, Error>;
```

Order: take locks (protocol from Task 1), read the active account, save its current `oauth` to its own record, write target `oauth` then `oauthAccount`. An active `accountUuid` with no record gives `Error::UnknownActive` and writes nothing.

`accountUuid` does not prove whose token is stored: an old session may rewrite only `claudeAiOauth`. In `recheck`, a stored token that differs from `written.oauth` is not saved to any record until its owner is confirmed by the source found in Task 1 Step 7; then the target is written again. If the active account is neither `target` nor `previous`, the user ran `/login`: leave it. If Task 1 finds no owner source, keep the differing token out of the vault and mark `previous` as `needs_login`.

- [ ] **Step 1: Write failing tests** with a fake store:
  - `saves_rotated_token_back_before_switching`
  - `manual_login_to_another_saved_account_updates_that_record`
  - `unknown_active_account_writes_nothing`
  - `missing_target_writes_nothing`
  - `failed_account_write_restores_previous_oauth`
  - `recheck_restores_target_when_old_session_wrote_back`
  - `recheck_detects_old_token_under_target_uuid`: account fields say target, token differs. The target's record is unchanged.
  - `recheck_leaves_manual_login_alone`
- [ ] **Step 2: Run** `cargo test switch` — FAIL.
- [ ] **Step 3: Implement** both functions.
- [ ] **Step 4: Run** `cargo test switch` — PASS. Commit `feat: safe account switch`.

### Task 7: Statusline, hook and installer

**Files:** Create: `cli.rs`, `cli_tests.rs`, `install.rs`, `install_tests.rs`; Modify: `main.rs`

**Interfaces — Produces:**

```rust
pub fn record_statusline(stdin: &str, data_dir: &Path, now: u64) -> Result<(), Error>; // reports/<session_id>.json = Report
pub enum EventKind { RateLimit, AuthFailed }
pub struct Event { pub session_id: String, pub kind: EventKind, pub at: u64 }
pub fn record_failure(stdin: &str, data_dir: &Path, now: u64) -> Result<(), Error>; // events/<session_id>.json = Event
pub fn install(settings_json: &str, exe: &Path) -> Result<(String, Option<String>), Error>; // new JSON, previous statusline command
pub fn uninstall(settings_json: &str, previous: Option<&str>) -> Result<String, Error>;
```

- [ ] **Step 1: Write failing tests:**
  - `statusline_without_rate_limits_writes_nothing`
  - `session_id_with_path_characters_is_rejected` (`../x`)
  - `install_keeps_other_settings_and_hooks`
  - `install_returns_previous_statusline`
  - `install_twice_changes_nothing`: the app never chains to itself.
  - `invalid_settings_json_is_an_error`
  - `failure_kind_comes_from_hook_error_field`: `rate_limit` and `authentication_failed`; the hook matcher is `rate_limit|authentication_failed`.
  - `uninstall_restores_original`
- [ ] **Step 2: Run** `cargo test cli install` — FAIL (`cargo test -- cli install`).
- [ ] **Step 3: Implement.** `statusline` then runs `previous_statusline` through the platform shell with the same stdin and prints its stdout. A recording failure never suppresses that output. Both subcommands exit 0.
- [ ] **Step 4: Run** `cargo test -- cli install` — PASS. Commit `feat: statusline and hook`.

### Task 8: Add and import accounts

**Files:** Create: `login.rs`, `login_tests.rs`

**Interfaces — Produces:**

```rust
pub fn import<S: SecretStore>(store: &dyn ClaudeStore, vault: &Vault<S>) -> Result<Record, Error>;
pub fn add_account<S: SecretStore>(claude: &Path, vault: &Vault<S>) -> Result<Record, Error>;
```

`add_account` runs `claude auth login` with a temporary `CLAUDE_CONFIG_DIR`, imports from `DiskStore { config_dir: Some(temp) }`, then removes the temp directory and its keychain entry, also on failure.

- [ ] **Step 1: Write failing tests:** `import_saves_uuid_and_email`, `import_without_login_is_an_error`, `reimport_clears_needs_login_and_keeps_position`.
- [ ] **Step 2: Run** `cargo test login` — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test login` — PASS. By hand: add the second account; the first stays logged in. Commit `feat: add accounts`.

### Task 9: Engine

**Files:** Create: `engine.rs`, `engine_tests.rs`

**Interfaces — Consumes:** everything above.
**Produces:**

```rust
pub enum Effect { Switched { to: String }, AllFull { earliest_reset: Option<u64> },
                  TypeContinue { at: u64 }, NeedsLogin(String), ImportActive }
impl<S: SecretStore> Engine<S> {
    pub fn on_report(&mut self, report: &Report, now: u64) -> Vec<Effect>;
    pub fn on_event(&mut self, event: &Event, now: u64) -> Vec<Effect>;
    pub fn switch_manual(&mut self, id: &str, now: u64) -> Vec<Effect>;
    pub fn tick(&mut self, now: u64) -> Vec<Effect>;   // recheck for 120 s, window resets
}
```

A `RateLimit` event sets the active account's `exhausted_until` to the latest known `resets_at` of a window at or over the threshold, else to now + 5 h. `AuthFailed` sets `needs_login`. For 65 s after a switch, events of either kind are ignored, because they may come from the old token. `tick` calls `Tracker::switched` when the active account changed by a manual `/login`. Account usage and settings are saved as JSON in the app data directory (no tokens).

- [ ] **Step 1: Write failing tests:**
  - `report_over_threshold_switches_once`
  - `report_and_rate_limit_together_switch_once`
  - `rate_limit_asks_to_continue_after_65s`
  - `manual_switch_is_not_reverted`
  - `auth_failure_marks_needs_login_and_moves_on`
  - `event_30s_after_switch_does_not_mark_new_account`: both kinds.
  - `rate_limit_at_80_percent_still_switches`
  - `manual_slash_login_resets_attribution`
  - `unknown_active_asks_to_import`
- [ ] **Step 2: Run** `cargo test engine` — FAIL.
- [ ] **Step 3: Implement** `Engine`.
- [ ] **Step 4: Run** `cargo test engine` — PASS. Commit `feat: switching engine`.

### Task 10: Tray and settings window

**Files:** Create: `tray.rs`; Modify: `main.rs`, `ui/index.html`

**Interfaces — Consumes:** `Engine`, `Effect`, `add_account`, `import`, `install`, `uninstall`. The app holds one `Engine` behind a mutex and reads `reports/` and `events/` every 2 s.

- [ ] **Step 1: Tray and window.** Tray: active account and both percentages, one menu item per account (click switches), Settings, Quit. Window: add, re-login, remove, choose favourite, threshold, auto switch on/off, install/uninstall statusline. Single instance. Notifications for each `Effect`.
- [ ] **Step 2: By hand** with `cargo tauri dev`: set the threshold below the current usage and confirm the running session moves to the second account. Commit `feat: tray app`.

### Task 11: Builds for three platforms

**Files:** Create: `.github/workflows/build.yml`, `README.md`

- [ ] **Step 1: Workflow** running `cargo test` and `tauri build` on `macos-latest`, `windows-latest`, `ubuntu-latest`. Pushing it to GitHub needs the user's yes.
- [ ] **Step 2: README:** install, add accounts, the terms-of-service risk, and which platforms were actually run.
- [ ] **Step 3: Verify** `cargo test` and `cargo tauri build` pass locally. Commit `ci: three-platform build`.
