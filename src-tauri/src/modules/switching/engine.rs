//! Reports and events in, switches out.

use serde::{Deserialize, Serialize};

use crate::model::{AccountState, Error, Settings, Usage};
use crate::modules::accounts::store::ClaudeStore;
use crate::modules::accounts::vault::{SecretStore, Vault};
use crate::modules::claude_code::cli::{Event, EventKind};
use crate::modules::switching::rules::{Decision, RuleInput, decide};
use crate::modules::switching::switch::{keep, recheck, replace_login, switch_to};
use crate::modules::switching::usage::{Report, Tracker, same_resets};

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
    /// Who was logged in when this was saved.
    #[serde(default)]
    pub active: String,
    /// The user chose this nearly full account, so it is kept until really full.
    #[serde(default)]
    pub pinned: bool,
}

pub struct Engine<C: ClaudeStore, S: SecretStore> {
    pub store: C,
    pub vault: Vault<S>,
    pub state: State,
    pub active: String,
    tracker: Tracker,
    /// When and from which account the last switch was.
    last_switch: Option<(u64, String)>,
    /// Events before this may belong to the login in use until now.
    quiet_until: u64,
    /// Whether the user was asked to type "continue" since the last switch.
    asked_continue: bool,
    /// When the stored login was last saved back.
    kept_at: u64,
    /// The problem already reported, so a timer does not repeat it.
    reported: Vec<Effect>,
}

/// Events this soon after a switch may still come from the old token.
const OLD_TOKEN_SECS: u64 = 65;
/// How often the stored login is checked for a rotated token.
const KEEP_SECS: u64 = 60;
/// How long an old session may still write the previous login back.
const RECHECK_SECS: u64 = 120;
const DEFAULT_LIMIT_SECS: u64 = 5 * 3600;

impl<C: ClaudeStore, S: SecretStore> Engine<C, S> {
    pub fn new(store: C, vault: Vault<S>, state: State) -> Result<Self, Error> {
        let before = state.active.clone();
        let mut engine = Self {
            store,
            vault,
            state,
            active: String::new(),
            tracker: Tracker::default(),
            last_switch: None,
            quiet_until: 0,
            asked_continue: false,
            kept_at: 0,
            reported: Vec::new(),
        };
        engine.sync(None)?;
        // A /login made while the app was off is the user's choice.
        if !before.is_empty() && before != engine.active {
            engine.state.left_favourite = false;
        }
        Ok(engine)
    }

    /// After accounts were added or removed; `added` may log in again.
    pub fn sync(&mut self, added: Option<&str>) -> Result<(), Error> {
        let mut accounts = Vec::new();
        for id in self.vault.ids()? {
            let known = self.state.accounts.iter().find(|a| a.id == id);
            let mut account = known.cloned().unwrap_or_default();
            account.id = id.clone();
            match self.vault.load(&id) {
                Ok(Some(record)) => account.email = record.email,
                Ok(None) => continue,
                // Keep it listed, so the user can sign in again or remove it.
                Err(Error::Invalid(_)) => account.needs_login = true,
                Err(e) => return Err(e),
            }
            if added == Some(account.id.as_str()) {
                account.needs_login = false;
            }
            accounts.push(account);
        }
        self.state.accounts = accounts;
        let current = self.logged_in()?.unwrap_or_default();
        self.set_active(current);
        self.reported.clear();
        // Claude Code still holds the old login of an account signed in again.
        if added == Some(self.active.as_str()) {
            replace_login(&self.store, &self.vault, &self.active)?;
        }
        Ok(())
    }

    pub fn on_report(&mut self, report: &Report, now: u64) -> Vec<Effect> {
        let mut effects = self.follow_login(now);
        let usage = self.tracker.accept(report);
        // Written before the switch, so it is the previous account's.
        let old = self
            .last_switch
            .as_ref()
            .is_some_and(|(at, _)| report.at < *at);
        let (Some(usage), false) = (usage, old) else {
            return effects;
        };
        if self.belongs_to_another(&usage) {
            return effects;
        }
        if let Some(account) = self.active_account() {
            account.usage = usage;
        }
        effects.extend(self.apply(now));
        effects
    }

    pub fn on_event(&mut self, event: &Event, now: u64) -> Vec<Effect> {
        let mut effects = self.follow_login(now);
        if now < self.quiet_until {
            // The session did stop, even if a report already made us switch.
            let switched = self.last_switch.is_some();
            if event.kind == EventKind::RateLimit && switched && !self.asked_continue {
                self.asked_continue = true;
                effects.push(Effect::TypeContinue {
                    at: self.quiet_until,
                });
            }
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
                    self.asked_continue = true;
                    effects.push(Effect::TypeContinue {
                        at: now + OLD_TOKEN_SECS,
                    });
                }
            }
        }
        effects
    }

    pub fn switch_manual(&mut self, id: &str, now: u64) -> Vec<Effect> {
        self.reported.clear();
        if id == self.active {
            // Only repairs a mismatch; usage tracking must not reset.
            let repaired = switch_to(&self.store, &self.vault, id);
            let failed = repaired.err().map(|e| Effect::Failed(e.to_string()));
            return failed.and_then(|f| self.once(f)).into_iter().collect();
        }
        let effects = self.switch(id, now);
        if matches!(effects.first(), Some(Effect::Switched { .. })) {
            self.state.left_favourite = false;
            self.pin(now);
        }
        effects
    }

    pub fn tick(&mut self, now: u64) -> Vec<Effect> {
        let mut effects = self.follow_login(now);
        if now.saturating_sub(self.kept_at) >= KEEP_SECS {
            self.kept_at = now;
            if let Err(e) = keep(&self.store, &self.vault) {
                effects.extend(self.background_failure(e));
            }
        }
        if let Some((at, previous)) = self.last_switch.clone()
            && now.saturating_sub(at) < RECHECK_SECS
            && let Err(e) = recheck(&self.store, &self.vault, &self.active, &previous)
        {
            effects.extend(self.background_failure(e));
        }
        effects.extend(self.apply(now));
        effects
    }

    fn set_active(&mut self, id: String) {
        self.state.active = id.clone();
        self.active = id;
    }

    fn logged_in(&self) -> Result<Option<String>, Error> {
        let account = self.store.read_account()?;
        Ok(account.and_then(|a| a["accountUuid"].as_str().map(String::from)))
    }

    /// Notices a `/login` done by hand.
    fn follow_login(&mut self, now: u64) -> Vec<Effect> {
        let Ok(Some(id)) = self.logged_in() else {
            return Vec::new();
        };
        if id == self.active {
            return Vec::new();
        }
        self.forget_usage_of_active();
        self.set_active(id);
        self.last_switch = None;
        self.quiet_until = now + OLD_TOKEN_SECS;
        self.state.left_favourite = false;
        self.pin(now);
        if let Some(account) = self.active_account() {
            account.needs_login = false;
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

    /// An idle session can repeat another account's numbers, also after a restart.
    fn belongs_to_another(&self, usage: &Usage) -> bool {
        let matches = |a: &&AccountState| same_resets(&a.usage, usage);
        let mine = |a: &&AccountState| a.id == self.active;
        !self.state.accounts.iter().filter(mine).any(|a| matches(&a))
            && self
                .state
                .accounts
                .iter()
                .filter(|a| !mine(a))
                .any(|a| matches(&a))
    }

    fn once(&mut self, problem: Effect) -> Option<Effect> {
        if self.reported.contains(&problem) {
            return None;
        }
        self.reported.push(problem.clone());
        Some(problem)
    }

    /// Nobody asked for this work, and a briefly held lock clears by the next tick.
    fn background_failure(&mut self, e: Error) -> Option<Effect> {
        match e {
            Error::Locked(_) => None,
            e => self.once(Effect::Failed(e.to_string())),
        }
    }

    fn pin(&mut self, now: u64) {
        self.state.pinned = self.nearly_full(now);
    }

    /// Over the threshold but still usable.
    fn nearly_full(&self, now: u64) -> bool {
        let found = self.state.accounts.iter().find(|a| a.id == self.active);
        let Some(a) =
            found.filter(|a| !a.needs_login && a.exhausted_until.is_none_or(|t| t <= now))
        else {
            return false;
        };
        let windows = [&a.usage.five_hour, &a.usage.seven_day]
            .into_iter()
            .flatten();
        let used = windows
            .filter(|w| w.resets_at > now)
            .map(|w| w.used_percentage)
            .fold(0.0, f64::max);
        used >= self.state.settings.threshold && used < 100.0
    }

    fn apply(&mut self, now: u64) -> Vec<Effect> {
        // Once it is full, or has room again, the normal rules take over.
        self.state.pinned = self.state.pinned && self.nearly_full(now);
        if self.state.pinned {
            return Vec::new();
        }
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
                self.quiet_until = now + OLD_TOKEN_SECS;
                self.asked_continue = false;
                self.set_active(to.into());
                self.reported.clear();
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
