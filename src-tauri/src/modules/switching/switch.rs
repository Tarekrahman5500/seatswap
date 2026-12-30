//! One safe switch of Claude Code's login.

use serde_json::Value;

use crate::constants::CLAUDE;
use crate::model::Error;
use crate::modules::accounts::store::ClaudeStore;
use crate::modules::accounts::vault::{Record, SecretStore, Vault};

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
    // Already active: the stored login is at least as new as ours, but `oauthAccount`
    // may name someone else after an interrupted switch.
    if previous.as_deref() == Some(target) {
        store.write_account(&next.oauth_account)?;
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

/// Saves the stored login to its account if it changed, so a rotated token is not lost.
pub fn keep<S: SecretStore>(store: &dyn ClaudeStore, vault: &Vault<S>) -> Result<(), Error> {
    let _locks = store.lock()?;
    match store.read_oauth()? {
        Some(oauth) => match save_back(vault, &oauth) {
            Err(Error::UnknownActive) => Ok(()),
            other => other.map(drop),
        },
        None => Ok(()),
    }
}

/// Puts a fresh sign-in of the active account where Claude Code reads it.
pub fn replace_login<S: SecretStore>(
    store: &dyn ClaudeStore,
    vault: &Vault<S>,
    id: &str,
) -> Result<(), Error> {
    let _locks = store.lock()?;
    let record = vault.load(id)?.ok_or(Error::UnknownAccount)?;
    store.write_oauth(&record.oauth)?;
    store.write_account(&record.oauth_account)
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
    let named = account
        .as_ref()
        .and_then(|a| a[CLAUDE.account_uuid].as_str());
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
    oauth[CLAUDE.account_uuid].as_str()
}

/// Tokens rotate, so the stored login replaces the saved one of the account it names.
fn save_back<S: SecretStore>(vault: &Vault<S>, oauth: &Value) -> Result<String, Error> {
    let id = owner(oauth).ok_or(Error::UnknownActive)?;
    let record = vault.load(id)?.ok_or(Error::UnknownActive)?;
    // Unchanged, or older than a later sign-in of the same account: keep ours.
    let expiry = |v: &Value| v[CLAUDE.expires_at].as_u64().unwrap_or(0);
    if record.oauth != *oauth && expiry(oauth) >= expiry(&record.oauth) {
        let oauth = oauth.clone();
        vault.save(&Record { oauth, ..record })?;
    }
    Ok(id.into())
}

#[cfg(test)]
#[path = "switch_tests.rs"]
pub mod switch_tests;
