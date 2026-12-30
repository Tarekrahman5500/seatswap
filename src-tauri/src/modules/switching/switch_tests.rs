use super::*;
use crate::modules::accounts::vault::vault_tests::{Fake, record};
use serde_json::json;
use std::cell::{Cell, RefCell};

#[derive(Default)]
pub struct FakeStore {
    pub oauth: RefCell<Option<Value>>,
    pub account: RefCell<Option<Value>>,
    pub fail_account: Cell<bool>,
}

impl FakeStore {
    pub fn logged_in(r: &Record) -> Self {
        let s = Self::default();
        *s.oauth.borrow_mut() = Some(r.oauth.clone());
        *s.account.borrow_mut() = Some(r.oauth_account.clone());
        s
    }
}

impl ClaudeStore for FakeStore {
    fn read_oauth(&self) -> Result<Option<Value>, Error> {
        Ok(self.oauth.borrow().clone())
    }
    fn write_oauth(&self, v: &Value) -> Result<(), Error> {
        *self.oauth.borrow_mut() = Some(v.clone());
        Ok(())
    }
    fn read_account(&self) -> Result<Option<Value>, Error> {
        Ok(self.account.borrow().clone())
    }
    fn write_account(&self, v: &Value) -> Result<(), Error> {
        if self.fail_account.get() {
            return Err(Error::Invalid(".claude.json".into()));
        }
        *self.account.borrow_mut() = Some(v.clone());
        Ok(())
    }
    fn lock(&self) -> Result<Box<dyn std::any::Any>, Error> {
        Ok(Box::new(()))
    }
}

pub fn vault(records: &[Record]) -> Vault<Fake> {
    let v = Vault(Fake::default());
    records.iter().for_each(|r| v.save(r).unwrap());
    v
}

fn token(v: &Vault<Fake>, id: &str) -> Value {
    v.load(id).unwrap().unwrap().oauth["accessToken"].clone()
}

fn a() -> Record {
    record("a", "fake-a")
}
fn b() -> Record {
    record("b", "fake-b")
}

#[test]
fn saves_rotated_token_back_before_switching() {
    let v = vault(&[a(), b()]);
    let store = FakeStore::logged_in(&record("a", "fake-a2"));
    assert_eq!(switch_to(&store, &v, "b").unwrap(), Some("a".into()));
    assert_eq!(token(&v, "a"), "fake-a2");
    assert_eq!(store.oauth.borrow().clone(), Some(b().oauth));
    assert_eq!(store.account.borrow().clone(), Some(b().oauth_account));
}

#[test]
fn manual_login_to_another_saved_account_updates_that_record() {
    let v = vault(&[a(), b(), record("c", "fake-c")]);
    let store = FakeStore::logged_in(&record("c", "fake-c2"));
    switch_to(&store, &v, "b").unwrap();
    assert_eq!(
        (token(&v, "c"), token(&v, "a")),
        (json!("fake-c2"), json!("fake-a"))
    );
}

#[test]
fn switching_to_the_active_account_keeps_its_newer_token() {
    let v = vault(&[a()]);
    let store = FakeStore::logged_in(&record("a", "fake-a2"));
    switch_to(&store, &v, "a").unwrap();
    assert_eq!(
        store.oauth.borrow().clone(),
        Some(record("a", "fake-a2").oauth)
    );
    assert_eq!(token(&v, "a"), "fake-a2");
}

#[test]
fn unknown_active_account_writes_nothing() {
    let v = vault(&[b()]);
    let store = FakeStore::logged_in(&a());
    assert!(matches!(
        switch_to(&store, &v, "b"),
        Err(Error::UnknownActive)
    ));
    assert_eq!(store.oauth.borrow().clone(), Some(a().oauth));
}

#[test]
fn missing_target_writes_nothing() {
    let v = vault(&[a()]);
    let store = FakeStore::logged_in(&record("a", "fake-a2"));
    assert!(matches!(
        switch_to(&store, &v, "zz"),
        Err(Error::UnknownAccount)
    ));
    assert_eq!(token(&v, "a"), "fake-a");
}

#[test]
fn failed_account_write_restores_previous_oauth() {
    let v = vault(&[a(), b()]);
    let store = FakeStore::logged_in(&a());
    store.fail_account.set(true);
    assert!(switch_to(&store, &v, "b").is_err());
    assert_eq!(store.oauth.borrow().clone(), Some(a().oauth));
}

#[test]
fn recheck_restores_target_when_old_session_wrote_back() {
    let v = vault(&[a(), b()]);
    let store = FakeStore::logged_in(&b());
    store.write_oauth(&record("a", "fake-a3").oauth).unwrap();
    let got = recheck(&store, &v, "b", "a").unwrap();
    assert_eq!(got, Recheck::Restored { from: "a".into() });
    assert_eq!(store.oauth.borrow().clone(), Some(b().oauth));
    assert_eq!(
        (token(&v, "a"), token(&v, "b")),
        (json!("fake-a3"), json!("fake-b"))
    );
}

#[test]
fn recheck_saves_a_refreshed_target_token() {
    let v = vault(&[a(), b()]);
    let store = FakeStore::logged_in(&record("b", "fake-b2"));
    assert_eq!(recheck(&store, &v, "b", "a").unwrap(), Recheck::Held);
    assert_eq!(token(&v, "b"), "fake-b2");
}

#[test]
fn recheck_leaves_manual_login_alone() {
    let v = vault(&[a(), b()]);
    let store = FakeStore::logged_in(&a());
    assert_eq!(
        recheck(&store, &v, "b", "a").unwrap(),
        Recheck::ChangedByUser
    );
    assert_eq!(store.oauth.borrow().clone(), Some(a().oauth));
}

#[test]
fn switching_to_the_account_the_token_names_repairs_oauth_account() {
    let v = vault(&[a(), b()]);
    let store = FakeStore::logged_in(&a());
    store.write_account(&b().oauth_account).unwrap();
    switch_to(&store, &v, "a").unwrap();
    assert_eq!(store.account.borrow().clone(), Some(a().oauth_account));
}

#[test]
fn an_older_token_never_replaces_a_newer_saved_one() {
    let with_expiry = |token: &str, expires: u64| {
        let mut r = record("a", token);
        r.oauth["expiresAt"] = json!(expires);
        r
    };
    let v = vault(&[with_expiry("new", 200), b()]);
    let store = FakeStore::logged_in(&with_expiry("dead", 100));
    switch_to(&store, &v, "b").unwrap();
    assert_eq!(token(&v, "a"), "new");
}
