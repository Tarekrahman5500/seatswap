use super::*;
use serde_json::json;
use std::fs;

fn disk() -> (tempfile::TempDir, DiskStore) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().to_path_buf();
    fs::create_dir(home.join(".claude")).unwrap();
    (
        dir,
        DiskStore {
            home,
            config_dir: None,
            keychain: false,
        },
    )
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn write_oauth_keeps_other_credential_keys() {
    let (dir, store) = disk();
    let file = dir.path().join(".claude/.credentials.json");
    fs::write(
        &file,
        r#"{"claudeAiOauth":{"accessToken":"fake-a"},"mcpOAuth":{"x":1}}"#,
    )
    .unwrap();
    store
        .write_oauth(&json!({"accessToken": "fake-b"}))
        .unwrap();
    assert_eq!(
        read(&file),
        json!({"claudeAiOauth":{"accessToken":"fake-b"},"mcpOAuth":{"x":1}})
    );
    assert_eq!(
        store.read_oauth().unwrap(),
        Some(json!({"accessToken": "fake-b"}))
    );
}

#[test]
fn write_account_keeps_other_claude_json_keys() {
    let (dir, store) = disk();
    let file = dir.path().join(".claude.json");
    fs::write(
        &file,
        r#"{"theme":"dark","oauthAccount":{"accountUuid":"a"}}"#,
    )
    .unwrap();
    store.write_account(&json!({"accountUuid": "b"})).unwrap();
    assert_eq!(
        read(&file),
        json!({"theme":"dark","oauthAccount":{"accountUuid":"b"}})
    );
}

#[test]
fn invalid_json_is_an_error_and_file_is_untouched() {
    let (dir, store) = disk();
    let file = dir.path().join(".claude.json");
    fs::write(&file, "{broken").unwrap();
    assert!(matches!(
        store.write_account(&json!({})),
        Err(Error::Invalid(_))
    ));
    assert_eq!(fs::read_to_string(&file).unwrap(), "{broken");
}

#[test]
fn missing_file_reads_as_none() {
    let (_dir, store) = disk();
    assert_eq!(store.read_oauth().unwrap(), None);
    assert_eq!(store.read_account().unwrap(), None);
}

#[cfg(unix)]
#[test]
fn file_mode_stays_0600() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, store) = disk();
    store.write_oauth(&json!({})).unwrap();
    let mode = fs::metadata(dir.path().join(".claude/.credentials.json"))
        .unwrap()
        .permissions();
    assert_eq!(mode.mode() & 0o777, 0o600);
}

#[test]
fn lock_is_exclusive_and_released() {
    let (_dir, store) = disk();
    let guard = store.lock().unwrap();
    assert!(matches!(store.lock(), Err(Error::Locked(_))));
    drop(guard);
    assert!(store.lock().is_ok());
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "writes a throwaway Keychain entry"]
fn keychain_round_trip_over_5kb() {
    let (dir, mut store) = disk();
    store.keychain = true;
    store.config_dir = Some(dir.path().join(".claude"));
    let big = json!({"accessToken": "fake-".repeat(1200)});
    // Like the real case, the entry already exists, made by `security`.
    let small = store.write_oauth(&json!({"accessToken": "fake-a"}));
    let wrote = store.write_oauth(&big);
    let got = store.read_oauth();
    let service = store.service();
    let _ = std::process::Command::new("security")
        .args(["delete-generic-password", "-s", &service])
        .output();
    assert_ne!(service, "Claude Code-credentials");
    small.unwrap();
    wrote.unwrap();
    assert_eq!(got.unwrap(), Some(big));
}

#[cfg(unix)]
#[test]
fn a_lock_left_long_ago_is_taken_over() {
    let (dir, store) = disk();
    let lock = dir.path().join(".claude/.storage-write.lock");
    fs::create_dir(&lock).unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(600);
    fs::File::open(&lock).unwrap().set_modified(old).unwrap();
    assert!(store.lock().is_ok());
}

/// Under the line limit of `security -i`, so no framework write and no prompt.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "writes a throwaway Keychain entry"]
fn keychain_takes_3kb_with_quotes_without_a_prompt() {
    let (dir, mut store) = disk();
    store.keychain = true;
    store.config_dir = Some(dir.path().join(".claude"));
    let value = json!({"accessToken": "abcdefgh\" \\$x".repeat(200)});
    assert!(value.to_string().len() > 2500);
    let wrote = store.write_oauth(&value);
    let got = store.read_oauth();
    let service = store.service();
    assert_ne!(service, "Claude Code-credentials");
    let _ = std::process::Command::new("security")
        .args(["delete-generic-password", "-s", &service])
        .output();
    wrote.unwrap();
    assert_eq!(got.unwrap(), Some(value));
}
