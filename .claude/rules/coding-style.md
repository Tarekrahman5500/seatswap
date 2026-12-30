# Coding style

- No `unwrap()` or `expect()` outside tests. Return `Result` and use `?`.
- Fixed names, keys and limits go in `constants.rs`, as fields of a typed struct with
  one `pub const` object. No standalone scalar constants. One-off messages stay inline.
- Keep functions small. Do not add a dependency for a few lines.
- Tests live in `<name>_tests.rs` beside the source, never inline. Write the failing
  test first. Tests spell names out as literals, so a wrong constant fails them.
- `cargo test`, `clippy -D warnings` and `fmt --check` pass before a commit.
- Never commit or push unless asked.
