# Golden files from earlier formats (issue #118)

Each file here is real output of the app's own serializers at the commit named by its folder —
built from git history, not written by hand and not edited since. They are checked in so that
`cargo test` opens them with today's code (`tests/golden_old_projects.rs`, and
`gui::tests::test_issue_118_state_file_from_before_the_dock_layout_still_loads`).

| Folder | Commit | What it holds |
| --- | --- | --- |
| `7c0afdb/` | 7c0afdb (2026-11-17) | the first project-state format: a bare project file with geometry and a mesh run — no `layer_coverage`, no case setup, no run settings |
| `e6505f1/` | e6505f1 (2026-11-18) | a project with geometry, mesh run, case setup and run settings (`.stokesfoam.json`, stamped), its run history (`.runs.json`), change history (`.history.jsonl`), and a variant with a failed mesh stage and cause |
| `e80eb5f-parent/` | the parent of e80eb5f (2026-11-23) | the app state file before the dock layout (#124) and General settings (#73) |
| `enum-variants.json` | e6505f1 | every variant of the persisted enums, which must keep deserializing |

How they were made: the commit was checked out in a scratch worktree and a temporary test (not
committed) serialized that commit's own test fixture (`non_trivial_state()`, or a `PersistedState`
literal) with that commit's own save functions. The fixtures are the original epics' own test
data.

## When a golden test fails

A new field on a persisted struct needs `#[serde(default)]` (or must be an `Option`-with-default);
a renamed or removed enum variant needs a migration (a serde alias or an explicit conversion).
Fix the code, not the golden file. Add a new golden file (from a real save at the new format) when a
format changes in a way that old files cannot express; never edit or regenerate an existing one.
