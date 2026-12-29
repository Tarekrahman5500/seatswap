//! Reports and events in, switches out.

use serde::{Deserialize, Serialize};

use crate::cli::{Event, EventKind};
use crate::model::{AccountState, Error, Settings};
use crate::rules::{Decision, RuleInput, decide};
use crate::store::ClaudeStore;
use crate::switch::{recheck, switch_to};
use crate::usage::{Report, Tracker};
use crate::vault::{SecretStore, Vault};

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Switched { to: String },
    AllFull { earliest_reset: Option<u64> },
    TypeContinue { at: u64 },
    NeedsLogin(String),
    ImportActive,
    Failed(String),
}

/// What is saved between runs. No tokens.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct State {
    pub accounts: Vec<AccountState>,
    pub settings: Settings,
    pub left_favourite: bool,
}

pub struct Engine<C: ClaudeStore, S: SecretStore> {
    pub store: C,
    pub vault: Vault<S>,
    pub state: State,
    pub active: String,
    tracker: Tracker,
    /// When and from which account the last switch was.
    last_switch: Option<(u64, String)>,
    /// The problem already reported, so a timer does not repeat it.
    reported: Option<Effect>,
}

/// Events this soon after a switch may still come from the old token.
const OLD_TOKEN_SECS: u64 = 65;
/// How long an old session may still write the previous login back.
const RECHECK_SECS: u64 = 120;
const DEFAULT_LIMIT_SECS: u64 = 5 * 3600;

impl<C: ClaudeStore, S: SecretStore> Engine<C, S> {
    pub fn new(store: C, vault: Vault<S>, state: State) -> Result<Self, Error> {
        let mut engine = Self {
            store,
            vault,
            state,
            active: String::new(),
            tracker: Tracker::default(),
            last_switch: None,
            reported: None,
        };
        engine.sync(None)?;
        Ok(engine)
    }

    /// After accounts were added or removed; `added` may log in again.
    pub fn sync(&mut self, added: Option<&str>) -> Result<(), Error> {
        let mut accounts = Vec::new();
        for id in self.vault.ids()? {
            let Some(record) = self.vault.load(&id)? else {
                continue;
            };
            let known = self.state.accounts.iter().find(|a| a.id == id);
            let mut account = known.cloned().unwrap_or_default();
            (account.id, account.email) = (record.id, record.email);
            if added == Some(account.id.as_str()) {
                account.needs_login = false;
            }
            accounts.push(account);
        }
        self.state.accounts = accounts;
        self.active = self.logged_in()?.unwrap_or_default();
        self.reported = None;
        Ok(())
    }

    pub fn on_report(&mut self, report: &Report, now: u64) -> Vec<Effect> {
        let mut effects = self.follow_login();
        let usage = self.tracker.accept(report);
        // Written before the switch, so it is the previous account's.
        let old = self
            .last_switch
            .as_ref()
            .is_some_and(|(at, _)| report.at < *at);
        let (Some(usage), false) = (usage, old) else {
            return effects;
        };
        if let Some(account) = self.active_account() {
            account.usage = usage;
        }
        effects.extend(self.apply(now));
        effects
    }

    pub fn on_event(&mut self, event: &Event, now: u64) -> Vec<Effect> {
        let mut effects = self.follow_login();
        if self
            .since_switch(now)
            .is_some_and(|secs| secs < OLD_TOKEN_SECS)
        {
            return effects;
        }
        let threshold = self.state.settings.threshold;
        let Some(account) = self.active_account() else {
            return effects;
        };
        match event.kind {
            EventKind::AuthFailed => {
                account.needs_login = true;
                effects.push(Effect::NeedsLogin(account.id.clone()));
                effects.extend(self.apply(now));
            }
            EventKind::RateLimit => {
                let reset = [&account.usage.five_hour, &account.usage.seven_day]
                    .into_iter()
                    .flatten()
                    .filter(|w| w.used_percentage >= threshold && w.resets_at > now)
                    .map(|w| w.resets_at)
                    .max();
                account.exhausted_until = Some(reset.unwrap_or(now + DEFAULT_LIMIT_SECS));
                let switching = self.apply(now);
                let switched = matches!(switching.first(), Some(Effect::Switched { .. }));
                effects.extend(switching);
                if switched {
                    effects.push(Effect::TypeContinue {
                        at: now + OLD_TOKEN_SECS,
                    });
                }
            }
        }
        effects
    }

    pub fn switch_manual(&mut self, id: &str, now: u64) -> Vec<Effect> {
        self.reported = None;
        let effects = self.switch(id, now);
        if matches!(effects.first(), Some(Effect::Switched { .. })) {
            self.state.left_favourite = false;
        }
        effects
    }

    pub fn tick(&mut self, now: u64) -> Vec<Effect> {
        let mut effects = self.follow_login();
        if let Some((at, previous)) = self.last_switch.clone() {
            if now.saturating_sub(at) < RECHECK_SECS {
                if let Err(e) = recheck(&self.store, &self.vault, &self.active, &previous) {
                    effects.extend(self.once(Effect::Failed(e.to_string())));
                }
            }
        }
        effects.extend(self.apply(now));
        effects
    }

    fn logged_in(&self) -> Result<Option<String>, Error> {
        let account = self.store.read_account()?;
        Ok(account.and_then(|a| a["accountUuid"].as_str().map(String::from)))
    }

    /// Notices a `/login` done by hand.
    fn follow_login(&mut self) -> Vec<Effect> {
        let Ok(Some(id)) = self.logged_in() else {
            return Vec::new();
        };
        if id == self.active {
            return Vec::new();
        }
        self.forget_usage_of_active();
        self.active = id;
        self.last_switch = None;
        self.state.left_favourite = false;
        if self.active_account().is_some() {
            return Vec::new();
        }
        self.once(Effect::ImportActive).into_iter().collect()
    }

    fn forget_usage_of_active(&mut self) {
        let usage = self.active_account().map(|a| a.usage.clone());
        self.tracker.switched(&usage.unwrap_or_default());
    }

    fn active_account(&mut self) -> Option<&mut AccountState> {
        let active = &self.active;
        self.state.accounts.iter_mut().find(|a| &a.id == active)
    }

    fn since_switch(&self, now: u64) -> Option<u64> {
        self.last_switch
            .as_ref()
            .map(|(at, _)| now.saturating_sub(*at))
    }

    fn once(&mut self, problem: Effect) -> Option<Effect> {
        if self.reported.as_ref() == Some(&problem) {
            return None;
        }
        self.reported = Some(problem.clone());
        Some(problem)
    }

    fn apply(&mut self, now: u64) -> Vec<Effect> {
        let decision = decide(RuleInput {
            accounts: &self.state.accounts,
            active: &self.active,
            settings: &self.state.settings,
            left_favourite: self.state.left_favourite,
            now,
        });
        match decision {
            Decision::Stay => Vec::new(),
            Decision::AllFull { earliest_reset } => self
                .once(Effect::AllFull { earliest_reset })
                .into_iter()
                .collect(),
            Decision::Switch(to) => {
                let from = self.active.clone();
                let effects = self.switch(&to, now);
                if matches!(effects.first(), Some(Effect::Switched { .. })) {
                    let favourite = self.state.settings.favourite.as_ref();
                    self.state.left_favourite = favourite
                        .is_some_and(|f| f != &to && (f == &from || self.state.left_favourite));
                }
                effects
            }
        }
    }

    fn switch(&mut self, to: &str, now: u64) -> Vec<Effect> {
        match switch_to(&self.store, &self.vault, to) {
            Ok(previous) => {
                self.forget_usage_of_active();
                self.last_switch = previous.map(|p| (now, p));
                self.active = to.into();
                self.reported = None;
                vec![Effect::Switched { to: to.into() }]
            }
            Err(Error::UnknownActive) => self.once(Effect::ImportActive).into_iter().collect(),
            Err(e) => self
                .once(Effect::Failed(e.to_string()))
                .into_iter()
                .collect(),
        }
    }
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod engine_tests;
