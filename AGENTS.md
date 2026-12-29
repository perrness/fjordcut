# Working on Fjordcut

## One main branch for macOS and Windows

Develop both platforms together from `main`. Keep the shared change and
any platform-specific work in the same PR. Both builds ship from the same
commit with the same version. Historical Windows releases are for reference.

- Check `git status --short --branch` before editing. Preserve unrelated work.
  If Windows code seems to be missing, compare the checkout with `origin/main`
  before assuming a separate port is needed. Never overwrite local edits to sync.
- For each feature or fix, describe one user action and its expected outcome
  on both systems. Trace the shared code and each affected platform path.
  For a bug, check whether the same cause or symptom exists on the other OS.
- Keep editing rules in shared Rust. Isolate OS calls, native handles, tool
  discovery and packaging. Use path APIs and separate process arguments.
  Cover spaces, non-ASCII names and moved media when changing file handling.
- Give users the same actions, timeline, undo history and saved project on
  both systems. Follow local conventions for menus, dialogs and shortcuts
  (for example, Cmd+I on Mac and Ctrl+I on Windows). If an OS limitation
  requires a difference, document its impact and the closest available workflow.

## Project boundaries

- Start with `src/model.rs` for editing, `src/store.rs` for persistence,
  `src/ui/` for the editor and `src/mcp/` for agent tools. When UI and MCP
  expose the same edit, check that both produce the same project state.
- Check `src/media.rs`, `native/` (Mac) and `src/media/windows/` (Windows)
  for media changes. Preserve offline editing and export. Compare preview
  and export for timing, picture and sound. Encoders can produce different bytes.
- Keep existing `.fjord` files readable. Use disposable project copies for
  tests. For storage changes, open an older project, save a copy, then reopen
  and relink it on the other OS. Include history when testing undo.
- Update English and Norwegian UI text and manuals together for user-visible
  changes. Update [MCP docs](docs/MCP.md) when changing the tool contract.

## Verify the outcome

Add a focused behavior test for a feature or a regression test for a fix.
Reproduce the bug first when practical. Prefer a shared test that runs
on both targets. Exercise affected native paths separately.

For example, split the same clip at frame 30 on each platform. Check the
cut position and total duration, undo once and verify the original clip
is back.

[Checks](.github/workflows/checks.yml) runs these commands on macOS and
Windows for PRs targeting `main` and pushes to it. Run focused tests first,
then the relevant checks for the change.

```sh
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --release --locked
```

- [macOS setup](docs/Development.md). CI also runs `cargo fmt --all --check`.
  Use `scripts/test-media.sh` in a logged-in Mac session for native media tests.
- [Windows setup](docs/Windows.md). Provide the subtitle font and FFmpeg as
  in Checks. For packaged media changes, run `python -X utf8 tests/windows.py`
  with the extracted Fjordcut folder as its argument. Test changed desktop
  interactions on the actual OS.
- For packaging and updates, follow [Releases](docs/Releases.md). Keep test
  runs separate from publishing.

Report results separately for macOS and Windows. Distinguish inspection,
cross-compilation, Wine and native runs. State what passed, what failed
and the next concrete check for any unverified behavior.
