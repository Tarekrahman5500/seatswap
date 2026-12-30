//! Saved accounts in the OS secret store.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::constants::SECRET;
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
        // Both generations: an interrupted save may have left the other one.
        if let Ok(Some((_, count))) = self.pointer(id) {
            self.drop_parts(id, 0, count)?;
            self.drop_parts(id, 1, count)?;
        }
        self.0.delete(id)
    }

    /// In the order added.
    pub fn ids(&self) -> Result<Vec<String>, Error> {
        match self.take(SECRET.index)? {
            Some(json) => serde_json::from_str(&json).map_err(|_| invalid()),
            None => Ok(Vec::new()),
        }
    }

    fn put_index(&self, ids: &[String]) -> Result<(), Error> {
        let json = serde_json::to_string(ids).map_err(|_| invalid())?;
        self.put(SECRET.index, &json)
    }

    /// `key` holds `generation:count`, `key:generation:N` the parts. New parts are written
    /// beside the old ones and `key` last, so an interrupted save keeps the old value.
    fn put(&self, key: &str, value: &str) -> Result<(), Error> {
        let (old, old_count) = self.pointer(key)?.unwrap_or((0, 0));
        let generation = 1 - old;
        let chars: Vec<char> = value.chars().collect();
        // A char is at most two UTF-16 units, so half the size always fits non-BMP text.
        let size = if value.len() == chars.len() {
            SECRET.part
        } else {
            SECRET.part / 2
        };
        let chunks: Vec<String> = chars.chunks(size).map(|c| c.iter().collect()).collect();
        for (part, chunk) in chunks.iter().enumerate() {
            self.0.set(&format!("{key}:{generation}:{part}"), chunk)?;
        }
        self.0.set(key, &format!("{generation}:{}", chunks.len()))?;
        self.drop_parts(key, old, old_count)
    }

    fn take(&self, key: &str) -> Result<Option<String>, Error> {
        let Some((generation, count)) = self.pointer(key)? else {
            return Ok(None);
        };
        let mut value = String::new();
        for part in 0..count {
            let chunk = self.0.get(&format!("{key}:{generation}:{part}"))?;
            value.push_str(&chunk.ok_or_else(invalid)?);
        }
        Ok(Some(value))
    }

    fn drop_parts(&self, key: &str, generation: usize, count: usize) -> Result<(), Error> {
        for part in 0..count {
            self.0.delete(&format!("{key}:{generation}:{part}"))?;
        }
        Ok(())
    }

    fn pointer(&self, key: &str) -> Result<Option<(usize, usize)>, Error> {
        let Some(text) = self.0.get(key)? else {
            return Ok(None);
        };
        let parsed = text
            .split_once(':')
            .and_then(|(g, n)| Some((g.parse().ok()?, n.parse().ok()?)));
        parsed
            .filter(|(g, _)| *g <= 1)
            .map(Some)
            .ok_or_else(invalid)
    }
}

fn invalid() -> Error {
    Error::Invalid("saved account".into())
}

/// macOS: through the `security` tool, as Claude Code does for its own login. An entry made
/// by the app itself asks for the password again after every update of an unsigned build.
#[cfg(target_os = "macos")]
pub type OsStore = SecurityStore;
#[cfg(not(target_os = "macos"))]
pub type OsStore = KeyringStore;

#[cfg(target_os = "macos")]
pub const OS_STORE: OsStore = SecurityStore;
#[cfg(not(target_os = "macos"))]
pub const OS_STORE: OsStore = KeyringStore;

#[cfg(target_os = "macos")]
pub struct SecurityStore;

#[cfg(target_os = "macos")]
impl SecurityStore {
    fn run(args: &[&str]) -> Result<std::process::Output, Error> {
        Ok(std::process::Command::new("security").args(args).output()?)
    }
}

#[cfg(target_os = "macos")]
impl SecretStore for SecurityStore {
    fn get(&self, key: &str) -> Result<Option<String>, Error> {
        let out = Self::run(&[
            "find-generic-password",
            "-a",
            key,
            "-s",
            SECRET.vault_service,
            "-w",
        ])?;
        if out.status.code() == Some(SECRET.not_found) {
            return Ok(None);
        }
        if !out.status.success() {
            return Err(Error::Secret("Keychain read failed".into()));
        }
        unhex(String::from_utf8_lossy(&out.stdout).trim()).map(Some)
    }

    /// Stored as hex, sent on stdin so the token never shows in the process list.
    fn set(&self, key: &str, value: &str) -> Result<(), Error> {
        use std::io::Write;
        let hex: String = value.bytes().map(|b| format!("{b:02x}")).collect();
        let command = format!(
            "add-generic-password -U -a \"{key}\" -s \"{}\" -w {hex}\n",
            SECRET.vault_service
        );
        let mut child = std::process::Command::new("security")
            .arg("-i")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(command.as_bytes())?;
        }
        child.wait()?;
        // `security -i` can exit 0 after a failed command: read back.
        if self.get(key)?.as_deref() != Some(value) {
            return Err(Error::Secret("Keychain write failed".into()));
        }
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), Error> {
        let out = Self::run(&[
            "delete-generic-password",
            "-a",
            key,
            "-s",
            SECRET.vault_service,
        ])?;
        if out.status.success() || out.status.code() == Some(SECRET.not_found) {
            return Ok(());
        }
        Err(Error::Secret("Keychain delete failed".into()))
    }
}

#[cfg(target_os = "macos")]
fn unhex(text: &str) -> Result<String, Error> {
    let byte = |i: usize| {
        text.get(i..i + 2)
            .and_then(|h| u8::from_str_radix(h, 16).ok())
    };
    let bytes: Option<Vec<u8>> = (0..text.len()).step_by(2).map(byte).collect();
    bytes
        .and_then(|b| String::from_utf8(b).ok())
        .ok_or_else(invalid)
}

#[cfg(not(target_os = "macos"))]
pub struct KeyringStore;

#[cfg(not(target_os = "macos"))]
impl KeyringStore {
    fn entry(key: &str) -> Result<keyring::Entry, Error> {
        keyring::Entry::new(SECRET.vault_service, key).map_err(secret)
    }
}

#[cfg(not(target_os = "macos"))]
fn secret(e: keyring::Error) -> Error {
    Error::Secret(e.to_string())
}

#[cfg(not(target_os = "macos"))]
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
