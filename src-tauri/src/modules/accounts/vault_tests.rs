use super::*;
use serde_json::json;
use std::{cell::RefCell, collections::HashMap};

/// Rejects what Windows Credential Manager would reject.
#[derive(Default)]
pub struct Fake(pub RefCell<HashMap<String, String>>);

impl SecretStore for Fake {
    fn get(&self, key: &str) -> Result<Option<String>, Error> {
        Ok(self.0.borrow().get(key).cloned())
    }
    fn set(&self, key: &str, value: &str) -> Result<(), Error> {
        if value.encode_utf16().count() > 1200 {
            return Err(Error::Secret("too long".into()));
        }
        let mut map = self.0.borrow_mut();
        // "fail-after" = how many more writes succeed.
        if let Some(left) = map.get("fail-after").and_then(|n| n.parse::<u32>().ok()) {
            if left == 0 {
                return Err(Error::Secret("interrupted".into()));
            }
            map.insert("fail-after".into(), (left - 1).to_string());
        }
        map.insert(key.into(), value.into());
        Ok(())
    }
    fn delete(&self, key: &str) -> Result<(), Error> {
        self.0.borrow_mut().remove(key);
        Ok(())
    }
}

pub fn record(id: &str, token: &str) -> Record {
    Record {
        id: id.into(),
        email: format!("{id}@example.com"),
        oauth: json!({"accountUuid": id, "accessToken": token}),
        oauth_account: json!({"accountUuid": id}),
    }
}

fn vault() -> Vault<Fake> {
    Vault(Fake::default())
}

#[test]
fn save_load_round_trip_of_large_record() {
    let v = vault();
    let big = record("a", &"é€".repeat(2500));
    v.save(&big).unwrap();
    assert_eq!(v.load("a").unwrap(), Some(big));
}

#[test]
fn shorter_resave_leaves_no_old_parts() {
    let v = vault();
    v.save(&record("a", &"x".repeat(5000))).unwrap();
    let entries = v.0.0.borrow().len();
    v.save(&record("a", "fake-a")).unwrap();
    assert!(v.0.0.borrow().len() < entries);
    assert_eq!(v.load("a").unwrap(), Some(record("a", "fake-a")));
}

#[test]
fn remove_deletes_all_parts() {
    let v = vault();
    v.save(&record("a", &"x".repeat(5000))).unwrap();
    v.remove("a").unwrap();
    assert_eq!(v.load("a").unwrap(), None);
    assert!(
        v.0.0.borrow().keys().all(|k| k.starts_with("index")),
        "parts left"
    );
}

#[test]
fn ids_keep_add_order() {
    let v = vault();
    for id in ["b", "a", "b"] {
        v.save(&record(id, "fake")).unwrap();
    }
    assert_eq!(v.ids().unwrap(), ["b", "a"]);
}

// Run `write`, then `read` in a second process: proves the store is not memory only.
#[test]
#[ignore = "writes to the real secret store"]
fn keyring_write() {
    OS_STORE.set("self-test", "fake-value").unwrap();
}

#[test]
#[ignore = "run after keyring_write"]
fn keyring_read() {
    let got = OS_STORE.get("self-test");
    OS_STORE.delete("self-test").unwrap();
    assert_eq!(got.unwrap().as_deref(), Some("fake-value"));
}

#[test]
fn an_interrupted_save_keeps_the_old_record() {
    let v = vault();
    let old = record("a", &"x".repeat(3000));
    v.save(&old).unwrap();
    v.0.0.borrow_mut().insert("fail-after".into(), "1".into());
    assert!(v.save(&record("a", &"y".repeat(3000))).is_err());
    assert_eq!(v.load("a").unwrap(), Some(old));
}

// `security -w` prints non-ASCII values as hex, so this is the case that breaks.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "writes a throwaway Keychain entry"]
fn security_store_round_trips_any_text() {
    let value = "é€ \"quoted\" ".repeat(40);
    let key = "self-test";
    let wrote = SecurityStore.set(key, &value);
    let got = SecurityStore.get(key);
    SecurityStore.delete(key).unwrap();
    wrote.unwrap();
    assert_eq!(got.unwrap(), Some(value));
    assert_eq!(SecurityStore.get(key).unwrap(), None);
}
