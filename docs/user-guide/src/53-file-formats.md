---
title: "File formats"
---

# File formats {#sec:formats}

All files are UTF-8 JSON, except logs. Field lists come from the source of the 0.1.0 branch. Exact values may change between versions.

## Project file

`<name>.stokesfoam.json` holds the geometry reference, patches, domain, refinement box, material point, mesh settings, core count and Case Setup values. It is written atomically (a temporary file, then a rename). `.recovery-a.json` and `.recovery-b.json` are alternating copies.

## Change history

`<name>.history.jsonl` has one JSON object per line, in order. Entries are appended and never rewritten.

| Field | Meaning |
|---|---|
| `timestamp` | UTC time of the change. |
| `kind` | The entry kind (below). |
| `description` | Human-readable summary. |
| `justification` | Reason, for overrides. |
| `field`, `old_value`, `new_value` | What changed. |
| `patch_created`, `patch_referenced` | Patch names involved. |
| `suppresses`, `resolves`, `restores` | Ordinals this entry acts on. |
| `snapshot`, `before_snapshot` | Snapshot ids around the change. |
| `category` | For project edits (below). |
| `touches` | What the change affects. |
| `rolls_back_to`, `undoes_rollback` | Rollback links (engine only). |

: Change-history entry fields. {#tbl:hist-fields}

| `kind` | Written when |
|---|---|
| `field_edit` | A Case Setup field changes. |
| `project_edit` | A project edit; `category` is one of `geometry`, `patch`, `domain`, `refinement_box`, `material_point`, `mesh_setting`, `core_count`. |
| `mesh_quality_override` | The mesh gate is overridden. |
| `recovery_note` | A recovery action. |
| `case_setup` | Legacy entry of older projects. |
| `suppression`, `dependency_resolution`, `restoration` | Suppress, resolve, restore. |
| `rollback`, `rollback_undo` | Engine only; not written by the screens. |

: Entry kinds. {#tbl:hist-kinds}

`<name>.history-behind.json` is present when the history lags the project.

## Snapshot store

```text
<name>.snapshots/
  snapshots/<id>.json
  blobs/<sha256>.bin
  journal.json
```

Snapshot files list blob hashes; large content is stored once by SHA-256. Everything is written with an atomic write. The engine reports `snapshot_count`, `blob_count` and `total_bytes`. Undo in this release uses snapshots of its own.

## Run history

`<name>.runs.json` lists runs: id (`run-<n>-<pid>`), result (Converged, Failed, Stopped), the solver, and the source (interactive, or `Headless(<script>)`). `<name>.convergence.json` holds study results and `<name>.credibility.json` the credibility record.

## Convergence study folders

Each study works in a `convergence-study-<id>` folder with a case copy per mesh.

## Headless script

TOML, see @sec:headless and @tbl:sweep-keys.
