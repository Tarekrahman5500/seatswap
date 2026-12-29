//! Adding accounts.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};

use crate::model::Error;
use crate::store::{ClaudeStore, DiskStore};
use crate::vault::{Record, SecretStore, Vault};

/// Saves the login `store` holds now.
pub fn import<S: SecretStore>(store: &dyn ClaudeStore, vault: &Vault<S>) -> Result<Record, Error> {
    let missing = || Error::Invalid("Claude login".into());
    let oauth = store.read_oauth()?.ok_or_else(missing)?;
    let oauth_account = store.read_account()?.ok_or_else(missing)?;
    let id = oauth["accountUuid"]
        .as_str()
        .ok_or_else(missing)?
        .to_string();
    let email = oauth_account["emailAddress"]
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
            .env("CLAUDE_CONFIG_DIR", &dir)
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

    /// Blocks until the sign-in link is printed.
    pub fn url(&mut self) -> Result<String, Error> {
        let missing = || Error::Invalid("claude auth login output".into());
        let output = self.output.as_mut().ok_or_else(missing)?;
        let mut line = String::new();
        while output.read_line(&mut line)? > 0 {
            if let Some(at) = line.find("https://") {
                return Ok(line[at..].trim().to_string());
            }
            line.clear();
        }
        Err(missing())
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
        // Only the suffixed entry of the throwaway dir: the default login has no suffix.
        if self.store.keychain && self.store.config_dir.is_some() {
            let _ = Command::new("security")
                .args(["delete-generic-password", "-s", &self.store.service()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        if let Some(dir) = &self.store.config_dir {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

fn temp_dir() -> Result<PathBuf, Error> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "claude-switcher-login-{}-{nanos}",
        std::process::id()
    ));
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir)?;
    Ok(dir)
}

/// A desktop app does not get the shell's `PATH`, so look in the usual places too.
pub fn find_claude(home: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "claude.exe"
    } else {
        "claude"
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
        .map(|dir| dir.join(name))
        .find(|file| file.is_file())
}

#[cfg(test)]
#[path = "login_tests.rs"]
mod login_tests;
