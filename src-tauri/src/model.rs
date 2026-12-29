use serde::{Deserialize, Serialize};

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
            threshold: 95.0,
            auto_switch: true,
            previous_statusline: None,
        }
    }
}
