## Summary

<!-- What changes for the user, in a few lines. -->

## Linked issue / epic

<!-- e.g. Closes #123 · Epic czhzI0d (#156) · TOR-06-iTPXv3J -->

## Change record

- [ ] `CHANGELOG.md` has an entry under `## [Unreleased]` (Added / Changed / Fixed / Security), with this PR's and the issue's links
- [ ] or: no user-visible change (docs / CI / tests only) and the PR has the `changelog: skip` label

See [docs/release-process.md](https://github.com/BennyGodwinM/StokesFOAM/blob/develop/docs/release-process.md#how-every-pr-records-its-change).

## Docs updated

- [ ] User guide chapter for the affected screen (`docs/user-guide/`)
- [ ] Epic doc / status sidecar (`docs/implementation-plan/`)
- [ ] TOR feature file (`docs/requirements/*.feature.md`) when behaviour against a requirement changed
- [ ] None needed

## Verification

<!-- The commands you ran and what they showed. -->

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] `cargo build --release`
- [ ] `cargo run -- --version` → `stokesfoam v<version>`
- [ ] Real WSL2 OpenFOAM check (when the change touches solver/mesher behaviour):

## Screenshots (UI changes)

<!-- Before / after, at 1920x1080 or the 1024x768 minimum when layout changed. -->
