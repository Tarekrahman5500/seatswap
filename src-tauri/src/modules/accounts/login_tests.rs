use super::*;
use crate::modules::accounts::vault::vault_tests::record;
use crate::modules::switching::switch::switch_tests::{FakeStore, vault};
use serde_json::json;

fn logged_in(id: &str, token: &str) -> FakeStore {
    let mut r = record(id, token);
    r.oauth_account = json!({"accountUuid": id, "emailAddress": format!("{id}@example.com")});
    FakeStore::logged_in(&r)
}

#[test]
fn import_saves_uuid_and_email() {
    let v = vault(&[]);
    let r = import(&logged_in("a", "fake-a"), &v).unwrap();
    assert_eq!((r.id.as_str(), r.email.as_str()), ("a", "a@example.com"));
    assert_eq!(v.load("a").unwrap(), Some(r));
}

#[test]
fn import_without_login_is_an_error() {
    let v = vault(&[]);
    assert!(import(&FakeStore::default(), &v).is_err());
    assert!(v.ids().unwrap().is_empty());
}

#[test]
fn reimport_keeps_position_and_replaces_token() {
    let v = vault(&[record("a", "old"), record("b", "fake-b")]);
    import(&logged_in("a", "new"), &v).unwrap();
    assert_eq!(v.ids().unwrap(), ["a", "b"]);
    assert_eq!(v.load("a").unwrap().unwrap().oauth["accessToken"], "new");
}

/// A stand-in for `claude auth login` that writes what the real one writes.
#[cfg(unix)]
#[test]
fn pending_login_saves_the_account_and_removes_its_dir() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("claude");
    std::fs::write(
        &script,
        r#"#!/bin/sh
echo "visit: https://claude.ai/oauth/authorize?x=1"
read code
printf '{"claudeAiOauth":{"accountUuid":"%s"}}' "$code" > "$CLAUDE_CONFIG_DIR/.credentials.json"
echo '{"oauthAccount":{"emailAddress":"n@example.com"}}' > "$CLAUDE_CONFIG_DIR/.claude.json"
"#,
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
    let v = vault(&[]);
    let start = Start {
        claude: &script,
        home: dir.path().into(),
        keychain: false,
    };
    let mut pending = Pending::start(start).unwrap();
    let temp = pending.store.config_dir.clone().unwrap();
    assert_eq!(
        pending.url(std::time::Duration::from_secs(10)).unwrap(),
        "https://claude.ai/oauth/authorize?x=1"
    );
    pending.submit("new-id").unwrap();
    assert_eq!(pending.finish(&v).unwrap().id, "new-id");
    assert!(!temp.exists());
}

#[test]
fn import_refuses_a_token_and_identity_of_different_accounts() {
    let v = vault(&[]);
    let store = logged_in("a", "fake-a");
    store
        .account
        .borrow_mut()
        .replace(json!({"accountUuid": "b"}));
    assert!(import(&store, &v).is_err());
    assert!(v.ids().unwrap().is_empty());
}

/// The id ends up in a `security -i` command line, where quotes and newlines are syntax.
#[test]
fn import_rejects_an_account_id_that_is_not_a_uuid() {
    for bad in ["a\"b", "a\nb", "a b", "a:b", "", "index"] {
        let v = vault(&[]);
        assert!(import(&logged_in(bad, "fake"), &v).is_err(), "{bad:?}");
        assert!(v.ids().unwrap().is_empty());
    }
}

#[cfg(unix)]
#[test]
fn a_silent_claude_does_not_block_the_sign_in_forever() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("claude");
    std::fs::write(&script, "#!/bin/sh\nexec sleep 30\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
    let start = Start {
        claude: &script,
        home: dir.path().into(),
        keychain: false,
    };
    let mut pending = Pending::start(start).unwrap();
    let began = std::time::Instant::now();
    assert!(pending.url(std::time::Duration::from_secs(1)).is_err());
    assert!(began.elapsed().as_secs() < 10);
}
