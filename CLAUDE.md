# CLAUDE.md

Read [docs/ROUTER.md](docs/ROUTER.md) first; it routes to every doc.

**This repository is public.** Never name or describe a private project, client, employer, person,
machine or business plan in code, comments, docs, commits or PRs. Write the orchestrator generically
("an external orchestrator"). No machine-specific paths (drive letters, user names, local target
directories) in any file.

## Commands

All three must pass before a commit:

```
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

`CARGO_TARGET_DIR` may point outside the checkout (for example to a fast disk). Run one cargo
build at a time.

## Gotchas

- Integration tests find the bins through `CARGO_BIN_EXE_*`, which is not set for unit tests in
  `src/`, so any test that runs a bin belongs under `crates/reqdrive/tests/`.
- On Windows std passes every inheritable handle to every child whatever its `Stdio`, so a child
  could hold or forge the harness's stdout. `main` first makes the harness's own std handles
  non-inheritable (`proc::stop_std_handle_inheritance`); keep that call first.
- On Windows only the direct child can be killed, so `REQDRIVE_CLAUDE_BIN` must name a real `.exe`.
