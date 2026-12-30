//! Every fixed name, key and limit, grouped by concern. Tests keep their own literals,
//! so a wrong value here fails them.

use std::time::Duration;

pub struct AppConsts {
    /// Also the data folder name and the mark of our entries in Claude Code's settings.
    pub id: &'static str,
    pub title: &'static str,
    pub window: &'static str,
    pub project_page: &'static str,
    /// Claude Code keeps its login in the Keychain on macOS only.
    pub keychain: bool,
    pub poll: Duration,
    pub url_wait: Duration,
}

pub const APP: AppConsts = AppConsts {
    id: "claude-switcher",
    title: "Claude Switcher",
    window: "main",
    project_page: "https://github.com/Tarekrahman5500",
    keychain: cfg!(target_os = "macos"),
    poll: Duration::from_secs(2),
    url_wait: Duration::from_secs(30),
};

/// The files the app and its subcommands share, in the data folder.
pub struct DataConsts {
    pub state: &'static str,
    pub settings: &'static str,
    pub reports: &'static str,
    pub events: &'static str,
}

pub const DATA: DataConsts = DataConsts {
    state: "state.json",
    settings: "settings.json",
    reports: "reports",
    events: "events",
};

/// The subcommands Claude Code runs.
pub struct CliConsts {
    pub statusline: &'static str,
    pub hook: &'static str,
}

pub const CLI: CliConsts = CliConsts {
    statusline: "statusline",
    hook: "hook",
};

/// Claude Code's files and the names inside them.
pub struct ClaudeConsts {
    pub dir: &'static str,
    pub json: &'static str,
    pub credentials: &'static str,
    pub settings: &'static str,
    pub config_dir_env: &'static str,
    pub oauth_lock: &'static str,
    pub storage_lock: &'static str,
    /// Its locks are refreshed while held, so an older one has no owner.
    pub stale_lock: Duration,
    pub oauth: &'static str,
    pub oauth_account: &'static str,
    pub account_uuid: &'static str,
    pub email: &'static str,
    pub expires_at: &'static str,
    pub status_line: &'static str,
    pub hooks: &'static str,
    pub stop_failure: &'static str,
    pub rate_limits: &'static str,
    pub session_id: &'static str,
    pub error: &'static str,
    pub rate_limit: &'static str,
    pub auth_failed: &'static str,
}

pub const CLAUDE: ClaudeConsts = ClaudeConsts {
    dir: ".claude",
    json: ".claude.json",
    credentials: ".credentials.json",
    settings: "settings.json",
    config_dir_env: "CLAUDE_CONFIG_DIR",
    oauth_lock: ".oauth_refresh.lock",
    storage_lock: ".storage-write.lock",
    stale_lock: Duration::from_secs(60),
    oauth: "claudeAiOauth",
    oauth_account: "oauthAccount",
    account_uuid: "accountUuid",
    email: "emailAddress",
    expires_at: "expiresAt",
    status_line: "statusLine",
    hooks: "hooks",
    stop_failure: "StopFailure",
    rate_limits: "rate_limits",
    session_id: "session_id",
    error: "error",
    rate_limit: "rate_limit",
    auth_failed: "authentication_failed",
};

/// The OS secret store. Changing a name here loses the logins saved under the old one.
pub struct SecretConsts {
    /// Claude Code's own login.
    pub login_service: &'static str,
    /// Our saved accounts.
    pub vault_service: &'static str,
    /// The vault entry that lists the accounts.
    pub index: &'static str,
    /// Windows Credential Manager takes at most 2560 bytes (1280 UTF-16 units).
    pub part: usize,
    /// `security` exit code for a missing entry.
    pub not_found: i32,
    /// `security -i` cuts longer lines.
    #[cfg(target_os = "macos")]
    pub line_max: usize,
    /// Start of the throwaway config folder of a sign-in.
    pub temp_prefix: &'static str,
}

pub const SECRET: SecretConsts = SecretConsts {
    login_service: "Claude Code-credentials",
    vault_service: "claude-switcher-vault",
    index: "index",
    part: 900,
    not_found: 44,
    #[cfg(target_os = "macos")]
    line_max: 4000,
    temp_prefix: "claude-switcher-login-",
};

pub struct SwitchingConsts {
    /// Percent used at which an account is left, unless the user picks another.
    pub threshold: f64,
    /// Events this soon after a switch may still come from the old token.
    pub old_token_secs: u64,
    /// How often the stored login is checked for a rotated token.
    pub keep_secs: u64,
    /// How long an old session may still write the previous login back.
    pub recheck_secs: u64,
    pub default_limit_secs: u64,
}

pub const SWITCHING: SwitchingConsts = SwitchingConsts {
    threshold: 95.0,
    old_token_secs: 65,
    keep_secs: 60,
    recheck_secs: 120,
    default_limit_secs: 5 * 3600,
};

pub struct TrayConsts {
    pub id: &'static str,
    pub settings: &'static str,
    pub quit: &'static str,
    /// Prefix of an account's menu item id.
    pub account: &'static str,
}

pub const TRAY: TrayConsts = TrayConsts {
    id: "main",
    settings: "settings",
    quit: "quit",
    account: "account:",
};
