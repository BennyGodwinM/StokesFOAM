//! Epic czhzI0d: carries a [`HistoryRequest`] out against the whole project — suppress a change
//! of any kind (with or without the changes that depend on it), restore it, roll the case back to
//! any recorded change, undo a roll-back — and returns what the History & Trust screen shows.
//!
//! Every function here works on plain values (the project state, the change log, the
//! [`Snapshotter`], the project folder and name), so it is tested with real files and no window
//! (`history_actions/tests.rs`). `gui.rs` runs [`carry_out`] on a background thread and applies
//! the result to the live screens.
//!
//! # Every action is all-or-nothing and crash-safe (TOR-06-1nZkFiD)
//!
//! 1. A snapshot of the case as it is now is written, and a *journal* naming it and the length of
//!    the change history is written — before anything else is touched.
//! 2. The new case is worked out in memory and checked against the target by a state comparison
//!    (zero differences from the snapshot rolled back to; only the parts the change wrote
//!    differing for a suppression). A mismatch is an error and nothing has been written.
//! 3. The history entries are appended, the project file is saved, and only then is the journal
//!    removed.
//!
//! A journal found when a project is opened ([`recover_interrupted`]) means the process stopped
//! somewhere in step 3: the history is cut back to the recorded length, the case is put back to
//! the snapshot, and the journal removed — never a half-applied roll-back. Any failure in step 3
//! is undone the same way before the error is returned.

use crate::case_snapshots::{set_path, Difference, Snapshotter};
use crate::history_requests::{stop_instruction, HistoryOutcome, HistoryRequest};
use crate::project_state::ProjectState;
use crate::widgets::error_banner::ErrorBanner;
use change_history::{
    ordinals_text, ChangeEntry, ChangeLog, FieldChange, FIELD_EDIT_KIND, PROJECT_EDIT_KIND,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const JOURNAL_FORMAT: u32 = 1;

/// What an interrupted action leaves behind (`SnapshotStore::write_journal`): enough to put the
/// project back the way it was.
#[derive(Serialize, Deserialize)]
struct Journal {
    format: u32,
    /// What was being done, as a sentence ("Roll back to change #4").
    action: String,
    /// The snapshot of the case before the action.
    before_snapshot: String,
    /// How many entries the change history held before the action.
    history_len: usize,
    started: String,
}

/// The case's mesh was built from inputs this action has changed: handed to the mesh-status code
/// (`note_case_changed_by_history`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeshChange {
    /// The change that was suppressed, restored or rolled back to (for "undo a roll-back": the
    /// roll-back that was undone).
    pub change_id: u64,
    pub description: String,
}

/// An action that was carried out.
#[derive(Clone, Debug)]
pub struct Applied {
    /// The case now: apply it to the live screens.
    pub state: ProjectState,
    pub outcome: HistoryOutcome,
    /// `Some` when the action changed anything the mesh is built from (the geometry or the mesh
    /// settings).
    pub mesh_change: Option<MeshChange>,
}

/// `<project_dir>/<project_name>.stokesfoam.json` — the project file.
pub fn project_file_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.stokesfoam.json"))
}

/// Whether [`carry_out`] performs `request`. A Case Setup field edit is suppressed and restored
/// by the History & Trust screen itself (it rebuilds the wizard from the replayed values); every
/// other request, and every request about a change of any other kind, is carried out here.
pub fn handles(log: &ChangeLog, request: &HistoryRequest) -> bool {
    match request {
        HistoryRequest::Suppress { id }
        | HistoryRequest::SuppressWithDependents { id }
        | HistoryRequest::Restore { id } => !log
            .entry(*id)
            .is_some_and(|entry| entry.kind == FIELD_EDIT_KIND),
        HistoryRequest::RollBack { .. } | HistoryRequest::UndoRollback { .. } => true,
    }
}

fn verb(request: &HistoryRequest) -> String {
    match request {
        HistoryRequest::Suppress { id } | HistoryRequest::SuppressWithDependents { id } => {
            format!("suppress change #{id}")
        }
        HistoryRequest::Restore { id } => format!("restore change #{id}"),
        HistoryRequest::RollBack { id } => format!("roll back to change #{id}"),
        HistoryRequest::UndoRollback { .. } => "undo the roll-back".to_string(),
    }
}

/// The refusal while a mesher or solver runs (TOR-06-xudsVCW): names the job and how to stop it.
pub fn refused_while_running(job: &str, request: &HistoryRequest) -> ErrorBanner {
    ErrorBanner::new(
        format!(
            "Could not {}: {job} is running, and the case must not change under it. The case \
             was left unchanged.",
            verb(request)
        ),
        stop_instruction(job),
        "Dismiss",
    )
}

/// A request that cannot be carried out as asked (nothing was tried).
fn refused(request: &HistoryRequest, reason: impl std::fmt::Display) -> ErrorBanner {
    ErrorBanner::new(
        format!(
            "Could not {}: {reason}. The case and its change history were left unchanged.",
            verb(request)
        ),
        "Choose another change in History & Trust (S-06), or reopen the screen so the list is \
         read again.",
        "Dismiss",
    )
}

/// An action that was tried and could not be completed (everything was put back).
fn failed(request: &HistoryRequest, reason: impl std::fmt::Display) -> ErrorBanner {
    ErrorBanner::new(
        format!(
            "Could not {}: {reason}. The case and its change history were left unchanged.",
            verb(request)
        ),
        "Check the project folder is writable and the disk is not full, then try again. If it \
         keeps failing, reopen the project: an interrupted action is undone when it opens.",
        "Dismiss",
    )
}

/// What a change is called in a sentence: its field, or its description.
fn what(entry: &ChangeEntry) -> String {
    entry
        .field
        .clone()
        .filter(|f| !f.is_empty())
        .unwrap_or_else(|| entry.description.clone())
}

/// Whether two dotted names of parts of the case are the same part, or one holds the other.
fn related(a: &str, b: &str) -> bool {
    let (a, b) = (
        a.strip_suffix(".*").unwrap_or(a),
        b.strip_suffix(".*").unwrap_or(b),
    );
    let under = |inner: &str, outer: &str| {
        inner == outer
            || inner
                .strip_prefix(outer)
                .is_some_and(|rest| rest.starts_with('.'))
    };
    under(a, b) || under(b, a)
}

fn is_mesh_input(difference: &Difference) -> bool {
    difference.path.starts_with("geometry.") || difference.path.starts_with("mesh_settings.")
}

/// Which changes a request would suppress, and the reasons it cannot be done, checked before
/// anything is written.
fn check(request: &HistoryRequest, log: &ChangeLog) -> Result<(), ErrorBanner> {
    let refuse = |reason: String| Err(refused(request, reason));
    match request {
        HistoryRequest::Suppress { id } => {
            if let change_history::Suppressibility::Cannot(reason) = log.suppressibility(*id, None)
            {
                let next = if log.dependents_closure(*id).is_empty() {
                    "Choose another change, or reopen History & Trust (S-06) and try again."
                        .to_string()
                } else {
                    format!(
                        "Choose \"Suppress with its dependents\" to suppress change #{id} \
                         together with {}, or suppress those first.",
                        ordinals_text(&log.dependents_closure(*id))
                    )
                };
                return Err(ErrorBanner::new(
                    format!(
                        "Could not suppress change #{id}: {reason}. The case and its change \
                         history were left unchanged."
                    ),
                    next,
                    "Dismiss",
                ));
            }
            Ok(())
        }
        HistoryRequest::SuppressWithDependents { id } => {
            let Some(entry) = log.entry(*id) else {
                return refuse(format!("there is no change #{id}"));
            };
            if entry.kind != PROJECT_EDIT_KIND || entry.category.is_none() {
                return refuse("it is not an edit that can be suppressed with its dependents".into());
            }
            if log.is_rolled_back(*id) {
                return refuse("it was rolled back and is kept for audit only".into());
            }
            if log.is_suppressed(*id) {
                return refuse("it is already suppressed".into());
            }
            if entry.snapshot.is_none() {
                return refuse(
                    "no snapshot of the case was kept after this change, so the case cannot be \
                     rebuilt without it"
                        .into(),
                );
            }
            Ok(())
        }
        HistoryRequest::Restore { id } => {
            let Some(entry) = log.entry(*id) else {
                return refuse(format!("there is no change #{id}"));
            };
            if entry.kind != PROJECT_EDIT_KIND {
                return refuse("it is not a change that was suppressed here".into());
            }
            if !log.is_suppressed(*id) {
                return refuse("it is not suppressed".into());
            }
            Ok(())
        }
        HistoryRequest::RollBack { id } => log
            .can_roll_back_to(*id, None)
            .map_err(|reason| refused(request, reason)),
        HistoryRequest::UndoRollback { rollback_id } => {
            if log.undoable_rollback() == Some(*rollback_id) {
                Ok(())
            } else {
                refuse(
                    "a later edit would be lost, or the roll-back was already undone".to_string(),
                )
            }
        }
    }
}

/// The part of the log the action is allowed to change in the case, for the check afterwards:
/// every part the suppressed (or restored) changes wrote.
fn written_parts(snap: &Snapshotter, log: &ChangeLog, ids: &[u64]) -> Result<Vec<String>, String> {
    let mut parts = Vec::new();
    for id in ids {
        let snapshot = log
            .entry(*id)
            .and_then(|e| e.snapshot.as_deref())
            .ok_or_else(|| format!("change #{id} has no snapshot"))?;
        for op in snap.load(snapshot).map_err(|e| e.to_string())?.ops {
            parts.push(op.path);
        }
    }
    Ok(parts)
}

/// Writes `value` over the part of `snapshot_ops`, for restoring a change: the case with change
/// `id` brought back — each part it wrote takes the value it gave it, except a part a later live
/// change wrote again, which keeps that later value (the same rule as
/// [`Snapshotter::without_change`], the other way round).
fn with_change(
    snap: &mut Snapshotter,
    log: &ChangeLog,
    id: u64,
    live: &ProjectState,
) -> Result<ProjectState, String> {
    let entry = log
        .entry(id)
        .ok_or_else(|| format!("there is no change #{id}"))?;
    let snapshot_id = entry
        .snapshot
        .as_deref()
        .ok_or("no snapshot of the case was kept after this change")?;
    let file = snap.load(snapshot_id).map_err(|e| e.to_string())?;
    if file.ops.is_empty() {
        return Err(format!(
            "change #{id} wrote nothing of its own: it was made in one step with a neighbouring change"
        ));
    }
    let mut inputs = snap.inputs(live).map_err(|e| e.to_string())?;
    for op in &file.ops {
        let overridden = ((id + 1)..=log.len() as u64).any(|later| {
            log.is_live(later)
                && log
                    .entry(later)
                    .is_some_and(|e| e.touches.iter().any(|t| *t == op.path))
        });
        if !overridden {
            set_path(&mut inputs, &op.path, op.new.clone())?;
        }
    }
    let state = snap
        .apply_inputs(&inputs, live)
        .map_err(|e| e.to_string())?;
    snap.note_applied(&inputs, &state);
    Ok(state)
}

/// What [`perform`] worked out.
struct Performed {
    state: ProjectState,
    summary: String,
    also: Vec<String>,
    /// The change the mesh status is told about.
    anchor: u64,
    /// For a suppression or restoration: every change whose written parts the case may differ in.
    suppressed_or_restored: Vec<u64>,
}

/// Works the request out in memory: the log gets its new entries, and the new case is returned.
/// Nothing is written to the project here (snapshots of the cases it passes through excepted).
fn perform(
    request: &HistoryRequest,
    live: &ProjectState,
    log: &mut ChangeLog,
    snap: &mut Snapshotter,
    before_snapshot: &str,
) -> Result<Performed, String> {
    match request {
        HistoryRequest::RollBack { id } => {
            let target = log
                .entry(*id)
                .and_then(|e| e.snapshot.clone())
                .ok_or("no snapshot of the case was kept after this change")?;
            let rolled = log.roll_back(*id, before_snapshot.to_string())?;
            let inputs = snap.load(&target).map_err(|e| e.to_string())?.state;
            let state = snap
                .apply_inputs(&inputs, live)
                .map_err(|e| e.to_string())?;
            snap.note_applied(&inputs, &state);
            let differences = snap
                .differences_from_snapshot(&state, &target)
                .map_err(|e| e.to_string())?;
            if !differences.is_empty() {
                return Err(format!(
                    "the case did not equal its state after change #{id} once rolled back \
                     ({} parts differ)",
                    differences.len()
                ));
            }
            let also = if rolled.rolled_back.is_empty() {
                Vec::new()
            } else {
                vec![format!(
                    "{} {} now marked \"Rolled back\": kept in the list for audit, not applied.",
                    capitalised(&ordinals_text(&rolled.rolled_back)),
                    if rolled.rolled_back.len() == 1 { "is" } else { "are" }
                )]
            };
            Ok(Performed {
                state,
                summary: format!("Rolled back to change #{id}."),
                also,
                anchor: *id,
                suppressed_or_restored: Vec::new(),
            })
        }
        HistoryRequest::UndoRollback { rollback_id } => {
            let was_marked: Vec<u64> = (1..=log.len() as u64)
                .filter(|id| log.rolled_back_by(*id) == Some(*rollback_id))
                .collect();
            let target = log
                .entry(*rollback_id)
                .and_then(|e| e.before_snapshot.clone())
                .ok_or("the roll-back kept no snapshot of the case before it")?;
            let to = log
                .entry(*rollback_id)
                .and_then(|e| e.rolls_back_to)
                .unwrap_or(0);
            log.undo_rollback(*rollback_id)?;
            let inputs = snap.load(&target).map_err(|e| e.to_string())?.state;
            let state = snap
                .apply_inputs(&inputs, live)
                .map_err(|e| e.to_string())?;
            snap.note_applied(&inputs, &state);
            let differences = snap
                .differences_from_snapshot(&state, &target)
                .map_err(|e| e.to_string())?;
            if !differences.is_empty() {
                return Err(format!(
                    "the case did not equal its state before the roll-back once it was undone \
                     ({} parts differ)",
                    differences.len()
                ));
            }
            let also = if was_marked.is_empty() {
                Vec::new()
            } else {
                vec![format!(
                    "{} {} no longer marked \"Rolled back\".",
                    capitalised(&ordinals_text(&was_marked)),
                    if was_marked.len() == 1 { "is" } else { "are" }
                )]
            };
            Ok(Performed {
                state,
                summary: format!("Undid the roll-back to change #{to}."),
                also,
                anchor: *rollback_id,
                suppressed_or_restored: Vec::new(),
            })
        }
        HistoryRequest::Suppress { id } => {
            log.suppress(*id).map_err(|conflict| {
                format!(
                    "{} depend on it",
                    ordinals_text(&conflict.dependent_ids)
                )
            })?;
            let state = snap.without_change(log, *id, live)?;
            Ok(Performed {
                state,
                summary: format!("Suppressed change #{id}."),
                also: Vec::new(),
                anchor: *id,
                suppressed_or_restored: vec![*id],
            })
        }
        HistoryRequest::SuppressWithDependents { id } => {
            let closure = log.dependents_closure(*id);
            let is_project_edit =
                |log: &ChangeLog, n: u64| log.entry(n).is_some_and(|e| e.kind == PROJECT_EDIT_KIND);
            let mut also = Vec::new();
            log.resolve_and_suppress(*id);
            // A Case Setup edit that depends on a patch a suppressed change made keeps its value,
            // but its reference to the patch is cleared — recorded, and named below.
            for &dependent in &closure {
                let referenced = log
                    .entry(dependent)
                    .is_some_and(|e| e.kind == FIELD_EDIT_KIND)
                    && log.effective_patch_referenced(dependent).is_some();
                if referenced {
                    log.record(ChangeEntry {
                        timestamp: change_history::now_rfc3339(),
                        kind: "dependency_resolution".to_string(),
                        description: format!(
                            "Change #{dependent} updated to resolve its dependency on change #{id}"
                        ),
                        resolves: Some(dependent),
                        ..Default::default()
                    });
                }
            }
            let mut suppressed: Vec<u64> = closure
                .iter()
                .copied()
                .filter(|n| is_project_edit(log, *n))
                .collect();
            suppressed.push(*id);
            suppressed.sort_unstable();
            // Newest first: each change is taken out from the case the later ones left.
            let mut state = live.clone();
            for &n in suppressed.iter().rev() {
                state = snap.without_change(log, n, &state)?;
            }
            for &dependent in &closure {
                let entry = log.entry(dependent).cloned().unwrap_or_default();
                if entry.kind == PROJECT_EDIT_KIND {
                    also.push(format!(
                        "Change #{dependent} ({}) was suppressed with it, because it depends on \
                         change #{id}.",
                        what(&entry)
                    ));
                } else {
                    also.push(format!(
                        "Change #{dependent} ({}) was kept, but its dependency on change #{id} \
                         was cleared: the patch it refers to is no longer in the case.",
                        what(&entry)
                    ));
                }
            }
            let summary = if closure.is_empty() {
                format!("Suppressed change #{id}.")
            } else {
                format!(
                    "Suppressed change #{id} together with {}.",
                    ordinals_text(&closure)
                )
            };
            Ok(Performed {
                state,
                summary,
                also,
                anchor: *id,
                suppressed_or_restored: suppressed,
            })
        }
        HistoryRequest::Restore { id } => {
            log.restore(*id)
                .ok_or_else(|| format!("change #{id} is not suppressed"))?;
            let state = with_change(snap, log, *id, live)?;
            Ok(Performed {
                state,
                summary: format!("Restored change #{id}."),
                also: Vec::new(),
                anchor: *id,
                suppressed_or_restored: vec![*id],
            })
        }
    }
}

fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// The fields that differ between two cases, as the History & Trust diff lists them: the fields
/// of the edits outside Case Setup (the same text the change history records for an edit), and
/// Case Setup's replayed field values.
fn changed_fields(
    before: &ProjectState,
    after: &ProjectState,
    values_before: &std::collections::BTreeMap<String, String>,
    values_after: &std::collections::BTreeMap<String, String>,
) -> Vec<FieldChange> {
    let mut out: Vec<FieldChange> =
        crate::state_history::changes(before, after, &change_history::now_rfc3339())
            .into_iter()
            .filter_map(|e| {
                Some(FieldChange {
                    field: e.field?,
                    before: e.old_value,
                    after: e.new_value,
                })
            })
            .collect();
    for field in change_history::diff(values_before, values_after) {
        out.push(FieldChange {
            before: values_before.get(&field).cloned(),
            after: values_after.get(&field).cloned(),
            field,
        });
    }
    out
}

fn now_ns() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

/// Carries `request` out against the project: `live` is the case as the screens hold it, `log`
/// the change history as read from `dir`/`name`'s history file (a clean copy: it is changed here
/// to the log the file now holds, or left as it was on error). `running_job` names a running
/// mesher or solver, which refuses the request (TOR-06-xudsVCW).
///
/// All-or-nothing (see the module comment): on `Err` the project file, the history file, `log`
/// and the case are exactly as they were; on `Ok` the history entries are written and the project
/// file holds the returned case.
pub fn carry_out(
    request: &HistoryRequest,
    live: &ProjectState,
    log: &mut ChangeLog,
    snap: &mut Snapshotter,
    dir: &Path,
    name: &str,
    running_job: Option<&str>,
) -> Result<Applied, ErrorBanner> {
    if let Some(job) = running_job {
        return Err(refused_while_running(job, request));
    }
    check(request, log)?;
    let start = log.len();
    let values_before = log.rebuild_full();

    // 1. The way back, written before anything is touched.
    let before_snapshot = snap
        .snapshot_of(live)
        .map_err(|e| failed(request, format!("the case could not be saved as a snapshot ({e})")))?;
    let journal = Journal {
        format: JOURNAL_FORMAT,
        action: verb(request),
        before_snapshot: before_snapshot.clone(),
        history_len: start,
        started: change_history::now_rfc3339(),
    };
    let journal_text = serde_json::to_string_pretty(&journal)
        .map_err(|e| failed(request, format!("the journal could not be written ({e})")))?;
    snap.store()
        .write_journal(&journal_text)
        .map_err(|e| failed(request, format!("the journal could not be written ({e})")))?;
    let abandon = |log: &mut ChangeLog, snap: &Snapshotter| {
        log.truncate(start);
        let _ = snap.store().clear_journal();
    };

    // 2. The new case, in memory, and its check.
    let performed = match perform(request, live, log, snap, &before_snapshot) {
        Ok(p) => p,
        Err(reason) => {
            abandon(log, snap);
            return Err(failed(request, reason));
        }
    };
    let differences = match snap.differences(live, &performed.state) {
        Ok(d) => d,
        Err(e) => {
            abandon(log, snap);
            return Err(failed(request, format!("the new case could not be checked ({e})")));
        }
    };
    if !performed.suppressed_or_restored.is_empty() {
        // Only what the change wrote may differ — and nothing else of the case.
        let allowed = match written_parts(snap, log, &performed.suppressed_or_restored) {
            Ok(a) => a,
            Err(reason) => {
                abandon(log, snap);
                return Err(failed(request, reason));
            }
        };
        let stray: Vec<&Difference> = differences
            .iter()
            .filter(|d| !allowed.iter().any(|a| related(&d.path, a)))
            .collect();
        if !stray.is_empty() {
            abandon(log, snap);
            return Err(failed(
                request,
                format!(
                    "the case differed from the rebuilt one in {} part(s) the change did not \
                     write ({})",
                    stray.len(),
                    stray
                        .iter()
                        .take(3)
                        .map(|d| d.path.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ));
        }
        // The case after a suppression or restoration is itself a state to roll back to.
        match snap.snapshot_of(&performed.state) {
            Ok(id) => {
                log.set_snapshot(log.len() as u64, id);
            }
            Err(e) => {
                abandon(log, snap);
                return Err(failed(
                    request,
                    format!("the new case could not be saved as a snapshot ({e})"),
                ));
            }
        }
    }

    // 3. History, then project file, then the journal goes.
    let undo_writes = |log: &mut ChangeLog, snap: &Snapshotter| {
        log.truncate(start);
        let _ = change_history::truncate_history(dir, name, start);
        let _ = project_store::autosave::save_stamped(
            &project_file_path(dir, name),
            live,
            now_ns(),
        );
        let _ = snap.store().clear_journal();
    };
    if let Err(e) = log.persist_from(dir, name, start) {
        undo_writes(log, snap);
        return Err(failed(request, format!("the change history could not be written ({e})")));
    }
    if let Err(e) = project_store::autosave::save_stamped(
        &project_file_path(dir, name),
        &performed.state,
        now_ns(),
    ) {
        undo_writes(log, snap);
        return Err(failed(request, format!("the project could not be saved ({e})")));
    }
    if let Err(e) = snap.store().clear_journal() {
        undo_writes(log, snap);
        return Err(failed(request, format!("the journal could not be removed ({e})")));
    }

    let values_after = log.rebuild_full();
    let changed = changed_fields(live, &performed.state, &values_before, &values_after);
    let mut also = performed.also;
    also.dedup();
    let mesh_change = differences
        .iter()
        .any(is_mesh_input)
        .then(|| MeshChange {
            change_id: performed.anchor,
            description: performed.summary.clone(),
        });
    Ok(Applied {
        state: performed.state,
        outcome: HistoryOutcome {
            summary: performed.summary,
            changed,
            also,
        },
        mesh_change,
    })
}

/// What [`recover_interrupted`] did.
#[derive(Clone, Debug)]
pub struct Recovered {
    /// The case before the interrupted action: the state to open the project with.
    pub state: ProjectState,
    /// What was being done ("roll back to change #4").
    pub action: String,
    /// How many history entries the interrupted action had already written, now removed.
    pub entries_removed: usize,
}

impl Recovered {
    /// The notice shown when the project opens.
    pub fn banner(&self) -> ErrorBanner {
        ErrorBanner::new(
            format!(
                "The last session stopped while it was trying to {}. The case was put back to how \
                 it was before that began, and no part of it was applied.",
                self.action
            ),
            "Open History & Trust (S-06) and do it again if you still want it.",
            "Dismiss",
        )
    }
}

/// TOR-06-1nZkFiD: when a project is opened — `loaded` is the case its file holds — finishes
/// what a crash cut short. A journal means an action stopped before it finished: the change
/// history is cut back to the length the journal records, the case is put back to the snapshot
/// the journal names (checked by a state comparison: zero differences), the project file is
/// saved with it, and the journal is removed. `None` when no action was interrupted.
///
/// Safe to run again if it is itself interrupted: the journal is removed last.
pub fn recover_interrupted(
    dir: &Path,
    name: &str,
    loaded: &ProjectState,
    snap: &mut Snapshotter,
) -> Result<Option<Recovered>, ErrorBanner> {
    let problem = |text: String| {
        ErrorBanner::new(
            format!("An interrupted roll-back or suppression could not be undone: {text}."),
            "Check the project folder is writable, then open the project again; the case is \
             shown as it was last saved until then.",
            "Dismiss",
        )
    };
    let text = match snap.store().read_journal() {
        Ok(Some(text)) => text,
        Ok(None) => return Ok(None),
        Err(e) => return Err(problem(format!("its journal could not be read ({e})"))),
    };
    let journal: Journal = match serde_json::from_str(&text) {
        Ok(j) if matches!(&j, Journal { format, .. } if *format == JOURNAL_FORMAT) => j,
        _ => {
            // Nothing can be done with it, and it would be found again at every open.
            let _ = snap.store().clear_journal();
            return Err(ErrorBanner::new(
                "A roll-back or suppression was interrupted, but the record of how to undo it \
                 could not be read, so the case is shown as it was last saved.",
                "Check the Change History in History & Trust (S-06) for entries that were not \
                 applied, and roll back to the last change you trust.",
                "Dismiss",
            ));
        }
    };
    let inputs = snap
        .load(&journal.before_snapshot)
        .map_err(|e| problem(format!("the snapshot from before it could not be read ({e})")))?
        .state;
    let state = snap
        .apply_inputs(&inputs, loaded)
        .map_err(|e| problem(e.to_string()))?;
    snap.note_applied(&inputs, &state);
    let differences = snap
        .differences_from_snapshot(&state, &journal.before_snapshot)
        .map_err(|e| problem(e.to_string()))?;
    if !differences.is_empty() {
        return Err(problem(format!(
            "the case did not equal its state from before it ({} parts differ)",
            differences.len()
        )));
    }
    let entries_removed = change_history::truncate_history(dir, name, journal.history_len)
        .map_err(|e| problem(format!("the change history could not be cut back ({e})")))?;
    project_store::autosave::save_stamped(&project_file_path(dir, name), &state, now_ns())
        .map_err(|e| problem(format!("the project could not be saved ({e})")))?;
    snap.store()
        .clear_journal()
        .map_err(|e| problem(format!("its journal could not be removed ({e})")))?;
    tracing::warn!(
        "an interrupted action ({}) was undone: {entries_removed} history entr(ies) removed",
        journal.action
    );
    Ok(Some(Recovered {
        state,
        action: journal.action,
        entries_removed,
    }))
}

#[cfg(test)]
mod tests;
