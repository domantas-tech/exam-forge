# exam-forge

exam-forge is an offline desktop app that turns exam files written in the
Exam Forge Format (EFF, see `docs/TEMPLATE_SPEC.md`) into interactive
practice exams.

## Layout

- `crates/eff` — pure parser library for EFF v1 (no GUI, no network).
- `tests/fixtures` — valid and invalid EFF files used by the parser tests.
- `docs/examples` — complete example exams.

## Build & test

Requires Rust 1.97 or newer.

```bash
cargo build
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```
