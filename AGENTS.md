# Claude Switcher

A tray app (Tauri 2, Rust 2024, plain HTML/CSS/JS) that saves several Claude Code
logins and switches between them when a usage limit is reached.

Read all of `.claude/rules/` before changing code.

```bash
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cd src-tauri && cargo audit
npx --yes @tauri-apps/cli@2 build
```

Design and plan: `docs/superpowers/`. Open findings: `docs/findings.md`.
Only macOS has been run. Windows and Linux are untested.
