use super::*;
use serde_json::json;

const EXE: &str = "/opt/my apps/claude-switcher";

fn original() -> Value {
    json!({
        "theme": "dark",
        "statusLine": {"type": "command", "command": "~/mine.sh", "padding": 1},
        "hooks": {
            "Stop": [{"hooks": [{"type": "command", "command": "beep"}]}],
            "StopFailure": [{"matcher": "server_error", "hooks": [{"type": "command", "command": "log"}]}]
        }
    })
}

fn installed(input: &Value) -> (Value, Option<String>) {
    let (text, previous) = install(&input.to_string(), Path::new(EXE)).unwrap();
    (serde_json::from_str(&text).unwrap(), previous)
}

#[test]
fn install_keeps_other_settings_and_hooks() {
    let (out, _) = installed(&original());
    assert_eq!(out["theme"], "dark");
    assert_eq!(out["statusLine"]["padding"], 1);
    assert_eq!(
        out["statusLine"]["command"],
        format!("\"{EXE}\" statusline")
    );
    assert_eq!(out["hooks"]["Stop"], original()["hooks"]["Stop"]);
    assert_eq!(
        out["hooks"]["StopFailure"][0],
        original()["hooks"]["StopFailure"][0]
    );
    assert_eq!(
        out["hooks"]["StopFailure"][1]["matcher"],
        "rate_limit|authentication_failed"
    );
}

#[test]
fn install_returns_previous_statusline() {
    assert_eq!(installed(&original()).1.as_deref(), Some("~/mine.sh"));
    assert_eq!(installed(&json!({})).1, None);
}

#[test]
fn install_twice_changes_nothing() {
    let (once, _) = installed(&original());
    let (twice, previous) = installed(&once);
    assert_eq!(twice, once);
    assert_eq!(previous, None);
}

#[test]
fn invalid_settings_json_is_an_error() {
    for bad in ["{broken", "[]", r#"{"hooks": 1}"#] {
        assert!(install(bad, Path::new(EXE)).is_err(), "{bad}");
    }
}

#[test]
fn uninstall_restores_original() {
    for start in [original(), json!({}), json!({"theme": "dark"})] {
        let (out, previous) = installed(&start);
        let back = uninstall(&out.to_string(), previous.as_deref()).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&back).unwrap(), start);
    }
}
