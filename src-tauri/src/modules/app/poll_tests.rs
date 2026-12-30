use super::*;

#[test]
fn a_report_is_read_once_and_removed_oldest_first() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, at: u64| {
        let json = format!(r#"{{"session_id":"{name}","usage":{{}},"at":{at}}}"#);
        std::fs::write(dir.path().join(format!("{name}.json")), json).unwrap();
    };
    write("newer", 20);
    write("older", 10);
    std::fs::write(dir.path().join("broken.json"), "{").unwrap();
    let got: Vec<Report> = take(dir.path());
    assert_eq!(got.iter().map(|r| r.at).collect::<Vec<_>>(), [10, 20]);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
