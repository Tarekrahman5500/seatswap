//! Claude Code's own login and `oauthAccount`.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::model::Error;

pub trait ClaudeStore {
    /// The `claudeAiOauth` value.
    fn read_oauth(&self) -> Result<Option<Value>, Error>;
    fn write_oauth(&self, oauth: &Value) -> Result<(), Error>;
    fn read_account(&self) -> Result<Option<Value>, Error>;
    fn write_account(&self, account: &Value) -> Result<(), Error>;
    /// Holds Claude Code's locks until the guard drops.
    fn lock(&self) -> Result<Box<dyn std::any::Any>, Error>;
}

pub struct DiskStore {
    pub home: PathBuf,
    /// `None` is the default login.
    pub config_dir: Option<PathBuf>,
    /// The login is in the macOS Keychain, not in `.credentials.json`.
    pub keychain: bool,
}

const OAUTH: &str = "claudeAiOauth";
const ACCOUNT: &str = "oauthAccount";
const SERVICE: &str = "Claude Code-credentials";
/// `security` exit code for a missing entry.
const NOT_FOUND: i32 = 44;
#[cfg(target_os = "macos")]
const SECURITY_LINE_MAX: usize = 4000;

impl ClaudeStore for DiskStore {
    fn read_oauth(&self) -> Result<Option<Value>, Error> {
        Ok(self.read_credentials()?.get(OAUTH).cloned())
    }

    fn write_oauth(&self, oauth: &Value) -> Result<(), Error> {
        let mut all = self.read_credentials()?;
        set(&mut all, OAUTH, oauth, SERVICE)?;
        if self.keychain {
            return self.keychain_write(&all.to_string());
        }
        write_atomic(&self.credentials_file(), &all.to_string())
    }

    fn read_account(&self) -> Result<Option<Value>, Error> {
        Ok(read_json(&self.claude_json())?.get(ACCOUNT).cloned())
    }

    fn write_account(&self, account: &Value) -> Result<(), Error> {
        let path = self.claude_json();
        let mut all = read_json(&path)?;
        set(&mut all, ACCOUNT, account, ".claude.json")?;
        write_atomic(&path, &format!("{all:#}"))
    }

    fn lock(&self) -> Result<Box<dyn std::any::Any>, Error> {
        let config = self.config();
        std::fs::create_dir_all(&config)?;
        let mut claude_json = self.claude_json().into_os_string();
        claude_json.push(".lock");
        let paths = [
            config.join(".oauth_refresh.lock"),
            config.join(".storage-write.lock"),
            claude_json.into(),
        ];
        let locks: Vec<DirLock> = paths
            .into_iter()
            .map(DirLock::take)
            .collect::<Result<_, _>>()?;
        Ok(Box::new(locks))
    }
}

/// Claude Code's locks are directories.
struct DirLock(PathBuf);

impl DirLock {
    fn take(path: PathBuf) -> Result<Self, Error> {
        for _ in 0..20 {
            match std::fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    // Its owner died: Claude Code refreshes a lock it still holds.
                    if age(&path).is_some_and(|age| age > STALE_LOCK) {
                        let _ = std::fs::remove_dir(&path);
                        continue;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                Err(e) => return Err(e.into()),
            }
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        Err(Error::Locked(name.into_owned()))
    }
}

const STALE_LOCK: std::time::Duration = std::time::Duration::from_secs(60);

fn age(path: &Path) -> Option<std::time::Duration> {
    std::fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .elapsed()
        .ok()
}

impl Drop for DirLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir(&self.0);
    }
}

impl DiskStore {
    fn config(&self) -> PathBuf {
        self.config_dir
            .clone()
            .unwrap_or_else(|| self.home.join(".claude"))
    }

    fn claude_json(&self) -> PathBuf {
        self.config_dir
            .as_ref()
            .unwrap_or(&self.home)
            .join(".claude.json")
    }

    fn credentials_file(&self) -> PathBuf {
        self.config().join(".credentials.json")
    }

    /// Keychain service name, suffixed for a custom config dir as Claude Code does.
    pub fn service(&self) -> String {
        use sha2::{Digest, Sha256};
        let Some(dir) = &self.config_dir else {
            return SERVICE.into();
        };
        let hash = Sha256::digest(dir.to_string_lossy().as_bytes());
        format!("{SERVICE}-{}", hex(&hash[..4]))
    }

    fn read_credentials(&self) -> Result<Value, Error> {
        if !self.keychain {
            return read_json(&self.credentials_file());
        }
        let out = std::process::Command::new("security")
            .args([
                "find-generic-password",
                "-a",
                &user()?,
                "-s",
                &self.service(),
                "-w",
            ])
            .output()?;
        if out.status.code() == Some(NOT_FOUND) {
            return Ok(Value::Object(Default::default()));
        }
        // Any other failure must not look like "empty", or a write would drop keys.
        if !out.status.success() {
            return Err(Error::Secret("Keychain read failed".into()));
        }
        serde_json::from_slice(&out.stdout).map_err(|_| Error::Invalid(SERVICE.into()))
    }

    /// Sent on stdin so the token never shows in the process list.
    fn keychain_write(&self, secret: &str) -> Result<(), Error> {
        use std::io::Write;
        // Quoted, not hex: hex doubles the size and the line is limited. JSON from
        // `to_string` has no raw newline, so only these two characters need escaping.
        let quoted = secret.replace('\\', "\\\\").replace('"', "\\\"");
        let command = format!(
            "add-generic-password -U -a \"{}\" -s \"{}\" -w \"{quoted}\"\n",
            user()?,
            self.service()
        );
        // `security -i` cuts long lines. Writing those through the framework keeps
        // the token off the command line; macOS may ask the user to allow it once.
        #[cfg(target_os = "macos")]
        if command.len() > SECURITY_LINE_MAX {
            security_framework::passwords::set_generic_password(
                &self.service(),
                &user()?,
                secret.as_bytes(),
            )
            .map_err(|_| Error::Secret("Keychain write was refused".into()))?;
            return self.verify(secret);
        }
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
        self.verify(secret)
    }

    /// `security -i` can exit 0 after a failed command: read back.
    fn verify(&self, secret: &str) -> Result<(), Error> {
        let want: Value =
            serde_json::from_str(secret).map_err(|_| Error::Invalid(SERVICE.into()))?;
        if self.read_credentials()? != want {
            return Err(Error::Secret("Keychain write failed".into()));
        }
        Ok(())
    }
}

fn user() -> Result<String, Error> {
    std::env::var("USER").map_err(|_| Error::Secret("USER is not set".into()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn set(all: &mut Value, key: &str, value: &Value, name: &str) -> Result<(), Error> {
    let object = all
        .as_object_mut()
        .ok_or_else(|| Error::Invalid(name.into()))?;
    object.insert(key.into(), value.clone());
    Ok(())
}

/// A missing file reads as an empty object.
pub fn read_json(path: &Path) -> Result<Value, Error> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Value::Object(Default::default()));
        }
        Err(e) => return Err(e.into()),
    };
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    serde_json::from_str(&text).map_err(|_| Error::Invalid(name.into_owned()))
}

/// Temp file then rename. Keeps the file mode; new files are private.
pub fn write_atomic(path: &Path, content: &str) -> Result<(), Error> {
    use std::io::Write;
    // A symlinked file (dotfiles) must stay a symlink.
    let path = &std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut tmp = path.clone().into_os_string();
    tmp.push(format!(".tmp{}", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mode = std::fs::metadata(path).map_or(0o600, |m| m.permissions().mode() & 0o777);
        options.mode(mode);
    }
    let written = options
        .open(&tmp)
        .and_then(|mut file| file.write_all(content.as_bytes()))
        .and_then(|()| std::fs::rename(&tmp, path));
    // The content may be a token: leave no copy behind.
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(written?)
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod store_tests;
