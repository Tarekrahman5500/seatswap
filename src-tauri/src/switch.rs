//! One safe switch of Claude Code's login.

use serde_json::Value;

use crate::model::Error;
use crate::store::ClaudeStore;
use crate::vault::{Record, SecretStore, Vault};

#[derive(Debug, PartialEq)]
pub enum Recheck {
    Held,
    /// An old session wrote the previous login back; the target was written again.
    Restored {
        from: String,
    },
    ChangedByUser,
}

/// `Some` is the id that was active.
pub fn switch_to<S: SecretStore>(
    store: &dyn ClaudeStore,
    vault: &Vault<S>,
    target: &str,
) -> Result<Option<String>, Error> {
    let _locks = store.lock()?;
    let next = vault.load(target)?.ok_or(Error::UnknownAccount)?;
    let current = store.read_oauth()?;
    let previous = match &current {
        Some(oauth) => Some(save_back(vault, oauth)?),
        None => None,
    };
    // Already active: the stored login is at least as new as ours.
    if previous.as_deref() == Some(target) {
        return Ok(previous);
    }
    store.write_oauth(&next.oauth)?;
    if let Err(e) = store.write_account(&next.oauth_account) {
        if let Some(oauth) = &current {
            store.write_oauth(oauth)?;
        }
        return Err(e);
    }
    Ok(previous)
}

/// Run for a while after a switch: a session still holding the old login may refresh it.
pub fn recheck<S: SecretStore>(
    store: &dyn ClaudeStore,
    vault: &Vault<S>,
    target: &str,
    previous: &str,
) -> Result<Recheck, Error> {
    let _locks = store.lock()?;
    let Some(oauth) = store.read_oauth()? else {
        return Ok(Recheck::ChangedByUser);
    };
    let owner = owner(&oauth);
    let account = store.read_account()?;
    let named = account.as_ref().and_then(|a| a["accountUuid"].as_str());
    if owner == Some(target) {
        save_back(vault, &oauth)?;
        return Ok(Recheck::Held);
    }
    // A manual /login rewrites both; a refresh by an old session only the token.
    if owner != Some(previous) || named != Some(target) {
        return Ok(Recheck::ChangedByUser);
    }
    save_back(vault, &oauth)?;
    let next = vault.load(target)?.ok_or(Error::UnknownAccount)?;
    store.write_oauth(&next.oauth)?;
    Ok(Recheck::Restored {
        from: previous.into(),
    })
}

fn owner(oauth: &Value) -> Option<&str> {
    oauth["accountUuid"].as_str()
}

/// Tokens rotate, so the stored login replaces the saved one of the account it names.
fn save_back<S: SecretStore>(vault: &Vault<S>, oauth: &Value) -> Result<String, Error> {
    let id = owner(oauth).ok_or(Error::UnknownActive)?;
    let record = vault.load(id)?.ok_or(Error::UnknownActive)?;
    let oauth = oauth.clone();
    vault.save(&Record { oauth, ..record })?;
    Ok(id.into())
}

#[cfg(test)]
#[path = "switch_tests.rs"]
pub mod switch_tests;
