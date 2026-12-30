use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::model::Usage;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Report {
    pub session_id: String,
    pub usage: Usage,
    pub at: u64,
}

/// Decides whether a session's report belongs to the active account.
#[derive(Default)]
pub struct Tracker {
    last: HashMap<String, Usage>,
    /// What each session showed at the last switch.
    stale: HashMap<String, Usage>,
    previous: Usage,
}

impl Tracker {
    pub fn switched(&mut self, previous: &Usage) {
        self.stale = self.last.clone();
        self.previous = previous.clone();
    }

    /// `Some` means the usage belongs to the active account.
    pub fn accept(&mut self, report: &Report) -> Option<Usage> {
        let id = &report.session_id;
        self.last.insert(id.clone(), report.usage.clone());
        if same_resets(&self.previous, &report.usage) || self.stale.get(id) == Some(&report.usage) {
            return None;
        }
        self.stale.remove(id);
        Some(report.usage.clone())
    }
}

/// Both windows reset at the same times. One alone can coincide, as reset times are rounded.
pub fn same_resets(a: &Usage, b: &Usage) -> bool {
    match (&a.five_hour, &a.seven_day, &b.five_hour, &b.seven_day) {
        (Some(a5), Some(a7), Some(b5), Some(b7)) => {
            a5.resets_at == b5.resets_at && a7.resets_at == b7.resets_at
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "usage_tests.rs"]
mod usage_tests;
