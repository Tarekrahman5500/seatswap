use super::*;
use std::fs;

const LIMITS: &str = r#"{"session_id":"s-1","rate_limits":{"five_hour":{"used_percentage":1,"resets_at":100},"seven_day":{"used_percentage":25,"resets_at":900}}}"#;

fn dir() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn statusline_writes_one_report_per_session() {
    let d = dir();
    record_statusline(LIMITS, d.path(), 7).unwrap();
    let text = fs::read_to_string(d.path().join("reports/s-1.json")).unwrap();
    let report: Report = serde_json::from_str(&text).unwrap();
    assert_eq!(
        (report.at, report.usage.seven_day.unwrap().used_percentage),
        (7, 25.0)
    );
}

#[test]
fn statusline_without_rate_limits_writes_nothing() {
    let d = dir();
    record_statusline(r#"{"session_id":"s"}"#, d.path(), 7).unwrap();
    assert!(!d.path().join("reports").exists());
}

#[test]
fn session_id_with_path_characters_is_rejected() {
    let d = dir();
    let bad = LIMITS.replace("s-1", "../x");
    assert!(record_statusline(&bad, d.path(), 7).is_err());
    assert!(!d.path().join("x.json").exists());
}

#[test]
fn failure_kind_comes_from_hook_error_field() {
    let d = dir();
    for (error, kind) in [
        ("rate_limit", EventKind::RateLimit),
        ("authentication_failed", EventKind::AuthFailed),
    ] {
        let stdin = format!(r#"{{"session_id":"s","error":"{error}"}}"#);
        record_failure(&stdin, d.path(), 7).unwrap();
        let text = fs::read_to_string(d.path().join("events/s.json")).unwrap();
        assert_eq!(serde_json::from_str::<Event>(&text).unwrap().kind, kind);
    }
}

#[cfg(unix)]
#[test]
fn previous_statusline_gets_the_same_input() {
    assert_eq!(chain("cat", "hello"), b"hello");
}
