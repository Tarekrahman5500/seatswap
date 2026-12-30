//! Adding accounts.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::Duration;

use crate::constants::{CLAUDE, SECRET};
use crate::model::Error;
use crate::modules::accounts::store::{ClaudeStore, DiskStore};
use crate::modules::accounts::vault::{Record, SecretStore, Vault};

/// Saves the login `store` holds now.
pub fn import<S: SecretStore>(store: &dyn ClaudeStore, vault: &Vault<S>) -> Result<Record, Error> {
    let missing = || Error::Invalid("Claude login".into());
    let _locks = store.lock()?;
    let oauth = store.read_oauth()?.ok_or_else(missing)?;
    let oauth_account = store.read_account()?.ok_or_else(missing)?;
    let id = oauth[CLAUDE.account_uuid]
        .as_str()
        .ok_or_else(missing)?
        .to_string();
    // It becomes a secret-store key and part of a `security -i` command line.
    let plain = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !plain || id == SECRET.index {
        return Err(missing());
    }
    // Mid-switch, or after an interrupted one, the two can name different accounts.
    if oauth_account[CLAUDE.account_uuid]
        .as_str()
        .is_some_and(|named| named != id)
    {
        return Err(missing());
    }
    let email = oauth_account[CLAUDE.email]
        .as_str()
        .unwrap_or(&id)
        .to_string();
    let record = Record {
        id,
        email,
        oauth,
        oauth_account,
    };
    vault.save(&record)?;
    Ok(record)
}

/// A running `claude auth login` in a throwaway config dir, so the current login is untouched.
pub struct Pending {
    child: Child,
    output: Option<BufReader<ChildStdout>>,
    store: DiskStore,
}

pub struct Start<'a> {
    pub claude: &'a Path,
    pub home: PathBuf,
    pub keychain: bool,
}

impl Pending {
    pub fn start(start: Start) -> Result<Self, Error> {
        let dir = temp_dir()?;
        let mut command = Command::new(start.claude);
        command
            .args(["auth", "login"])
            .env(CLAUDE.config_dir_env, &dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let store = DiskStore {
            home: start.home,
            config_dir: Some(dir.clone()),
            keychain: start.keychain,
        };
        match command.spawn() {
            Ok(mut child) => {
                let output = child.stdout.take().map(BufReader::new);
                Ok(Self {
                    child,
                    output,
                    store,
                })
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(dir);
                Err(e.into())
            }
        }
    }

    /// Waits at most `limit` for the sign-in link.
    pub fn url(&mut self, limit: Duration) -> Result<String, Error> {
        let missing = || Error::Invalid("claude auth login output".into());
        let mut output = self.output.take().ok_or_else(missing)?;
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            while output.read_line(&mut line).is_ok_and(|read| read > 0) {
                if let Some(at) = line.find("https://") {
                    let url = line[at..].trim().to_string();
                    let _ = send.send((url, output));
                    return;
                }
                line.clear();
            }
        });
        let (url, output) = receive.recv_timeout(limit).map_err(|_| missing())?;
        self.output = Some(output);
        Ok(url)
    }

    /// The code shown by the sign-in page, if it shows one.
    pub fn submit(&mut self, code: &str) -> Result<(), Error> {
        if let Some(stdin) = self.child.stdin.as_mut() {
            writeln!(stdin, "{}", code.trim())?;
        }
        Ok(())
    }

    /// True once `claude` has exited, so `finish` will not block.
    pub fn exited(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }

    /// Waits for the sign-in, then saves the account.
    pub fn finish<S: SecretStore>(mut self, vault: &Vault<S>) -> Result<Record, Error> {
        // Drain, so the child never blocks on a full pipe.
        if let Some(mut output) = self.output.take() {
            std::io::copy(&mut output, &mut std::io::sink())?;
        }
        if !self.child.wait()?.success() {
            return Err(Error::Invalid("sign-in".into()));
        }
        import(&self.store, vault)
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        discard(&self.store);
    }
}

/// Removes what a sign-in cut off by a crash left behind. Run only at startup.
pub fn sweep(keychain: bool) {
    let temp = real_path(std::env::temp_dir()).unwrap_or_else(|_| std::env::temp_dir());
    let Ok(entries) = std::fs::read_dir(temp) else {
        return;
    };
    for entry in entries.flatten() {
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with(SECRET.temp_prefix)
        {
            let config_dir = Some(entry.path());
            discard(&DiskStore {
                home: PathBuf::new(),
                config_dir,
                keychain,
            });
        }
    }
}

/// Only for a throwaway dir: its entry is suffixed, the default login's is not.
fn discard(store: &DiskStore) {
    let Some(dir) = &store.config_dir else {
        return;
    };
    if store.keychain {
        let _ = Command::new("security")
            .args(["delete-generic-password", "-s", &store.service()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

fn temp_dir() -> Result<PathBuf, Error> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "{}{}-{nanos}",
        SECRET.temp_prefix,
        std::process::id()
    ));
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir)?;
    real_path(dir)
}

/// macOS temp is behind a symlink, and the Keychain name hashes the path text.
/// Not on Windows, where this adds a `\\?\` prefix.
fn real_path(path: PathBuf) -> Result<PathBuf, Error> {
    if cfg!(unix) {
        return Ok(std::fs::canonicalize(path)?);
    }
    Ok(path)
}

/// A desktop app does not get the shell's `PATH`, so look in the usual places too.
pub fn find_claude(home: &Path) -> Option<PathBuf> {
    // npm installs are claude.cmd on Windows.
    let names: &[&str] = if cfg!(windows) {
        &["claude.exe", "claude.cmd"]
    } else {
        &["claude"]
    };
    let usual = [
        home.join(".local/bin"),
        "/opt/homebrew/bin".into(),
        "/usr/local/bin".into(),
    ];
    let path = std::env::var_os("PATH").unwrap_or_default();
    usual
        .into_iter()
        .chain(std::env::split_paths(&path))
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|file| file.is_file())
}

#[cfg(test)]
#[path = "login_tests.rs"]
mod login_tests;
