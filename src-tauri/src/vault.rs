//! Saved accounts in the OS secret store.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::Error;

pub trait SecretStore {
    fn get(&self, key: &str) -> Result<Option<String>, Error>;
    fn set(&self, key: &str, value: &str) -> Result<(), Error>;
    fn delete(&self, key: &str) -> Result<(), Error>;
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    pub email: String,
    /// The `claudeAiOauth` value.
    pub oauth: Value,
    pub oauth_account: Value,
}

pub struct Vault<S: SecretStore>(pub S);

/// Windows Credential Manager takes at most 2560 bytes (1280 UTF-16 units).
const PART: usize = 1200;
const INDEX: &str = "index";
const SERVICE: &str = "claude-switcher";

impl<S: SecretStore> Vault<S> {
    /// Replaces a record with the same id.
    pub fn save(&self, record: &Record) -> Result<(), Error> {
        let json = serde_json::to_string(record).map_err(|_| invalid())?;
        self.put(&record.id, &json)?;
        let mut ids = self.ids()?;
        if !ids.contains(&record.id) {
            ids.push(record.id.clone());
            self.put_index(&ids)?;
        }
        Ok(())
    }

    pub fn load(&self, id: &str) -> Result<Option<Record>, Error> {
        let parse = |json: String| serde_json::from_str(&json).map_err(|_| invalid());
        self.take(id)?.map(parse).transpose()
    }

    pub fn remove(&self, id: &str) -> Result<(), Error> {
        let mut ids = self.ids()?;
        ids.retain(|other| other != id);
        self.put_index(&ids)?;
        for part in 0..self.parts(id)? {
            self.0.delete(&format!("{id}:{part}"))?;
        }
        self.0.delete(id)
    }

    /// In the order added.
    pub fn ids(&self) -> Result<Vec<String>, Error> {
        match self.take(INDEX)? {
            Some(json) => serde_json::from_str(&json).map_err(|_| invalid()),
            None => Ok(Vec::new()),
        }
    }

    fn put_index(&self, ids: &[String]) -> Result<(), Error> {
        let json = serde_json::to_string(ids).map_err(|_| invalid())?;
        self.put(INDEX, &json)
    }

    /// `key` holds the number of parts, `key:N` the parts.
    fn put(&self, key: &str, value: &str) -> Result<(), Error> {
        let old = self.parts(key)?;
        let chars: Vec<char> = value.chars().collect();
        // A char is at most two UTF-16 units, so half the size always fits non-BMP text.
        let size = if value.len() == chars.len() {
            PART
        } else {
            PART / 2
        };
        let chunks: Vec<String> = chars.chunks(size).map(|c| c.iter().collect()).collect();
        for (part, chunk) in chunks.iter().enumerate() {
            self.0.set(&format!("{key}:{part}"), chunk)?;
        }
        self.0.set(key, &chunks.len().to_string())?;
        for part in chunks.len()..old {
            self.0.delete(&format!("{key}:{part}"))?;
        }
        Ok(())
    }

    fn take(&self, key: &str) -> Result<Option<String>, Error> {
        if self.0.get(key)?.is_none() {
            return Ok(None);
        }
        let mut value = String::new();
        for part in 0..self.parts(key)? {
            let chunk = self.0.get(&format!("{key}:{part}"))?;
            value.push_str(&chunk.ok_or_else(invalid)?);
        }
        Ok(Some(value))
    }

    fn parts(&self, key: &str) -> Result<usize, Error> {
        match self.0.get(key)? {
            Some(count) => count.parse().map_err(|_| invalid()),
            None => Ok(0),
        }
    }
}

fn invalid() -> Error {
    Error::Invalid("saved account".into())
}

/// The OS secret store.
pub struct KeyringStore;

impl KeyringStore {
    fn entry(key: &str) -> Result<keyring::Entry, Error> {
        keyring::Entry::new(SERVICE, key).map_err(secret)
    }
}

fn secret(e: keyring::Error) -> Error {
    Error::Secret(e.to_string())
}

impl SecretStore for KeyringStore {
    fn get(&self, key: &str) -> Result<Option<String>, Error> {
        match Self::entry(key)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(secret(e)),
        }
    }

    fn set(&self, key: &str, value: &str) -> Result<(), Error> {
        Self::entry(key)?.set_password(value).map_err(secret)
    }

    fn delete(&self, key: &str) -> Result<(), Error> {
        match Self::entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(secret(e)),
        }
    }
}

#[cfg(test)]
#[path = "vault_tests.rs"]
pub mod vault_tests;
