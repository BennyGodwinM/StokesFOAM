# Release process

How StokesFOAM versions, records and ships releases. The short command sequence is in
CLAUDE.md's **Release Protocol**; this page is the full policy and checklist.

- **Version single source of truth:** `Cargo.toml` `[workspace.package] version` (every crate uses
  `version.workspace = true`; the binary reads it through `env!("CARGO_PKG_VERSION")`).
- **Change record:** [`CHANGELOG.md`](../CHANGELOG.md), Keep a Changelog format.
- **Branches:** work merges into `develop` (`--no-ff`); `main` receives only release merges and
  hotfix releases; every release is an annotated tag `vX.Y.Z` on `main`.
- **Automation:** pushing a `vX.Y.Z` tag runs [`.github/workflows/release.yml`](../.github/workflows/release.yml),
  which checks the version, builds, packages and creates the GitHub Release.

## Version plan

Each implementation-plan phase (GitHub milestone) ships as one minor version. Before 1.0 every
release is a GitHub **pre-release**.

| Version | Phases | GitHub milestones | Scope | Release type |
|---------|--------|-------------------|-------|--------------|
| 0.1.0 | 0, 1, 2 | Phase 0: Toolchain and Walking Skeleton; Phase 1: Foundation; Phase 2: First Run Pipeline | Walking skeleton and first run pipeline (STL → mesh → simpleFoam → post-processing), plus the Phase 3 epics already merged to `develop` (l44GpCB reliability, notBBDU change history, KbcEj8T numerical trust) | pre-release |
| 0.2.0 | 3 | Phase 3: Reliability, History, and Queue | Phase 3 completion: roll back and suppress every kind of change (epic czhzI0d), queue; UI/viewer/workspace overhaul, ParaView integration, user guide | pre-release |
| 0.3.0 | 4 | Phase 4: Solver Families | | pre-release |
| 0.4.0 | 5 | Phase 5: Advanced Meshing | | pre-release |
| 0.5.0 | 6 | Phase 6: Parametric Studies and Numerical Trust | | pre-release |
| 0.6.0 | 7 | Phase 7: Visualization and Post-Processing | | pre-release |
| 0.7.0 | 8a | Phase 8a: Internal Flow, Subsonic, Rotors, Integration | | pre-release |
| 0.8.0 | 8b | Phase 8b: Hypersonic, Moving Bodies, Coupling, Specialist Physics | | pre-release |
| 0.9.0 | — | — | Reserved: the spare minor before 1.0, for a phase that splits or a release candidate | pre-release |
| 1.0.0 | 9 | Phase 9: Release Hardening | Signed installer (VER-16), release hardening | release |

Notes:

- Phases 4 to 8b are six phases, so they take 0.3.0 to 0.8.0 and 0.9.0 stays reserved. If a
  phase is split or merged, update this table in the same PR that changes the plan.
- A version ships when its milestone's epics are Complete (status sidecars in
  `docs/implementation-plan/status/`), not on a date.
- Release tracking issues carry the `release` label ("Release vX.Y.Z") and hold the checklist
  below; they are independent of the phase milestones, so a release can span milestones.

## When to bump what

StokesFOAM follows [Semantic Versioning](https://semver.org/). Before 1.0 the public surface is
not frozen, so:

| Bump | When | Example |
|------|------|---------|
| **Major** (`X`) | Only at 1.0.0 (Phase 9). After 1.0: a breaking change to the project file format with no automatic upgrade, the headless CLI/sweep-file contract, or exit codes. | 0.9.0 → 1.0.0 |
| **Minor** (`Y`) | A phase/milestone ships; new screens, solver families or user-visible features; before 1.0, also any breaking change (documented under **Changed** with the migration). | 0.1.0 → 0.2.0 |
| **Patch** (`Z`) | Hotfixes to a released version: bug fixes, security fixes, doc corrections. No new features, no saved-format changes. | 0.1.0 → 0.1.1 |

Project files must stay readable across versions: the golden old-format project files and the
schema guard (`crates/app` tests, [#118](https://github.com/BennyGodwinM/StokesFOAM/issues/118),
[#187](https://github.com/BennyGodwinM/StokesFOAM/issues/187)) are part of every release gate.

## How every PR records its change

Every PR to `develop` does exactly one of:

1. **Adds an entry under `## [Unreleased]`** in `CHANGELOG.md`, in the right group:
   - **Added** — new features; **Changed** — changes to existing behaviour; **Deprecated**;
     **Removed**; **Fixed** — bug fixes; **Security** — vulnerability or hardening fixes.
   - User-facing wording, one line, ending with the PR and issue links, e.g.
     `- Stop waits for the solver to exit ([#169](https://github.com/BennyGodwinM/StokesFOAM/pull/169), [#101](https://github.com/BennyGodwinM/StokesFOAM/issues/101)).`
   - If the PR number is not known yet, add the issue link and the PR link after opening it.
2. **Carries the `changelog: skip` label**, for PRs that change nothing a user or integrator can
   observe: docs/requirements/plan-only changes, CI, tests-only, refactors with no behaviour change.

The [changelog guard](../.github/workflows/changelog.yml) fails a non-draft PR to `develop` that
does neither. The [PR template](../.github/pull_request_template.md) has the matching checkbox.

Docs that ship with a change are updated in the same PR: the user-guide chapter for the screen,
the epic doc/status sidecar, and the TOR feature file when behaviour against a requirement changes.

## Release checklist

Open a tracking issue "Release vX.Y.Z" (label `release`) with this checklist, and tick items as
they become true.

**Scope**
- [ ] Every epic in the version's milestone(s) is Complete (status sidecar), or explicitly moved
      to a later version in the tracking issue.
- [ ] Open bugs in scope are fixed or listed under **Known limitations** in the CHANGELOG.

**Gates** (on `develop`, from a clean tree)
- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] `cargo build --release`
- [ ] `cargo run --release -- --version` prints `stokesfoam vX.Y.Z` and exits 0
- [ ] Validation reference cases (`docs/implementation-plan.md` §7.1) for this version's scope run
      against the real WSL2 backend, results recorded in `docs/verification/`
- [ ] Owner on-screen checks for this version done ([#167](https://github.com/BennyGodwinM/StokesFOAM/issues/167) style)

**Docs**
- [ ] `CHANGELOG.md`: `[Unreleased]` entries moved into `## [X.Y.Z] — YYYY-MM-DD`, empty groups
      dropped, Known limitations current, compare links updated
- [ ] `scripts/check-version.sh` passes (Cargo.toml version has a CHANGELOG heading)
- [ ] User guide rebuilt from the release commit and stamped with `vX.Y.Z` (once
      `docs/user-guide/build.py` exists; the release workflow attaches the PDF)
- [ ] Epic docs and status sidecars (`docs/implementation-plan/`) updated
- [ ] `docs/traceability-table.md` updated for the requirements this version covers
- [ ] README current (install, OpenFOAM prerequisites)

**Ship**
- [ ] Release commit on `develop`: `chore: release vX.Y.Z`
- [ ] `develop` merged into `main` with `--no-ff`
- [ ] Annotated tag `vX.Y.Z` on `main`; pushed (ask the owner first)
- [ ] Release workflow green: GitHub Release created (pre-release while major is 0) with the
      CHANGELOG section as notes, `StokesFOAM-vX.Y.Z-windows-x64.zip`, `SHA256SUMS.txt`, and the
      user-guide PDF when it exists
- [ ] `main` merged back into `develop` with `--no-ff`
- [ ] Milestone(s) closed; project-board items set to Done
- [ ] Post-release bump on `develop`: next version in `Cargo.toml` `[workspace.package]`,
      `Cargo.lock` refreshed, `## [X.Y+1.0] — UNDER DEVELOPMENT` heading added
      (`chore: bump version for next development cycle`)
- [ ] Tracking issue closed with a link to the GitHub Release

The binary is **unsigned** until the code-signing certificate and signed installer land
(VER-16, Phase 9 / 1.0.0). Release notes say so, and users verify downloads with `SHA256SUMS.txt`.

## Release workflow

[`.github/workflows/release.yml`](../.github/workflows/release.yml) runs on a pushed `v*.*.*` tag
(windows-latest, cargo cache):

1. `scripts/check-version.sh` — the tag, `Cargo.toml` version and a CHANGELOG heading agree.
2. `cargo build --release`; `target/release/stokesfoam.exe --version` must print
   `stokesfoam vX.Y.Z`.
3. Packages `StokesFOAM-vX.Y.Z-windows-x64.zip` (exe, LICENSE if present, README.md,
   CHANGELOG.md) and `SHA256SUMS.txt`.
4. Builds the user-guide PDF if `docs/user-guide/build.py` exists; otherwise skips.
5. `scripts/changelog-section.sh X.Y.Z` extracts the release notes; `gh release create` publishes
   the release, with `--prerelease` while the major version is 0.

If the workflow fails after the tag is pushed, fix forward on `develop`, delete the remote tag only
if no release was published, and re-tag; never move a tag that already has a published release.

## Hotfix flow (patch releases)

Day-to-day fixes (`hotfix/issue-<N>-<slug>`) branch from `develop` and ship in the next minor
release like any other change. A **patch release** is for a fix that cannot wait for the next
minor version:

1. Branch from the release tag: `git checkout -b hotfix/vX.Y.(Z+1)-<slug> vX.Y.Z`.
2. Fix with a test; add the entry under a new `## [X.Y.(Z+1)] — YYYY-MM-DD` heading; bump
   `Cargo.toml` `[workspace.package] version` to `X.Y.(Z+1)`.
3. Run the gates above.
4. Merge into `main` with `--no-ff`; tag `vX.Y.(Z+1)`; push (ask the owner first). The release
   workflow publishes it.
5. Merge `main` back into `develop` with `--no-ff`, keeping `develop`'s higher version and
   carrying the fix's CHANGELOG section into the history.
