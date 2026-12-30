use serde::{Deserialize, Serialize};

use crate::constants::SWITCHING;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub used_percentage: f64,
    /// Epoch seconds.
    pub resets_at: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub five_hour: Option<Window>,
    pub seven_day: Option<Window>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AccountState {
    /// `accountUuid` of the login.
    pub id: String,
    pub email: String,
    pub usage: Usage,
    pub needs_login: bool,
    /// Set by a rate-limit event.
    pub exhausted_until: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    pub favourite: Option<String>,
    pub threshold: f64,
    pub auto_switch: bool,
    pub previous_statusline: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            favourite: None,
            threshold: SWITCHING.threshold,
            auto_switch: true,
            previous_statusline: None,
        }
    }
}

/// Messages never include file or secret content.
#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    /// The named file or entry is not the JSON we expect.
    Invalid(String),
    Secret(String),
    /// Another process holds the named lock.
    Locked(String),
    /// The active login belongs to no saved account.
    UnknownActive,
    UnknownAccount,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "file error: {e}"),
            Self::Invalid(name) => write!(f, "{name} is not valid"),
            Self::Secret(what) => write!(f, "secret store error: {what}"),
            Self::Locked(name) => write!(f, "{name} is locked, try again"),
            Self::UnknownActive => write!(f, "the active login is not saved yet, import it first"),
            Self::UnknownAccount => write!(f, "no such saved account"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}
