# Open-issue notes: real WSL2/OpenFOAM behaviour

These two issues depend on how the real solvers behave on a case under `/mnt/c`. They could
not be reproduced on the Linux development container, so no fix was attempted. Each note says
what a fix would involve and how to prove it.

## #89 Convergence stop ignored on `/mnt/c` (stopAt writeNow edit)

1. Cause to confirm first: with the case on drvfs/9P, the solver's `runTimeModifiable` poll does not see the
   `controlDict` edit (mtime skew 5-10 s, `fileModificationChecking timeStampMaster`). Measure on
   real v2406 and OpenFOAM 11 by logging iteration at edit time versus iteration at exit.
2. Preferred fix: stop without relying on the `controlDict` re-read. Have the case writer add a
   `stopAtFile`-style function object (v2406 `abort` function object watching a file; OpenFOAM 11
   `stopAtFile`) and make `Session::check_monitored_convergence` (crates/run-control/src/session.rs)
   create that file, with `write` as the abort action. Keep the `stopAt writeNow` edit as a second request.
3. Fallback fix: write `fileModificationChecking timeStamp; fileModificationSkew 0` (or a small value)
   into the generated `controlDict`, and bump the file's mtime (rewrite after a short delay) when
   requesting the stop. Per-version differences must be tested; do not assume they behave alike.
4. Keep `FINAL_WRITE_TIMEOUT` as the last-resort kill, and keep the `final_write_note` that says
   when the clean path was not taken.
5. Proof: a `real_solvers` test on both versions with the case on `/mnt/c` asserting that the stop
   iteration minus the convergence iteration is a handful (not hundreds or thousands), that the
   last time directory is complete, and that Resume works from it. Run it several times; one pass proves nothing.

## #193 Stop truncates the newest processor time (SIGTERM mid-write)

1. Cause: `Session::cancel` ends via `begin_stopping`, which sends SIGTERM. v2406 has no handler,
   so a signal arriving during a write leaves a truncated `processorN/<t>/p`, and the recovery
   `reconstructPar` then exits 1 ("Bad token").
2. Stop should ask for a clean stop first, using whatever mechanism #89 lands (stop-trigger file,
   or `stopAt writeNow`). SIGTERM, then Kill now, stay as the fallback after `stop_timeout`, and
   `stop_note` must say when the clean path was not taken.
3. Make recovery robust (`poll_recovering_results` / `fail_recovery`): when the newest time cannot be
   reconstructed, find the newest time that is complete on every `processorN` (all fields present,
   each parses to its declared count), reconstruct that, and name the dropped time and why in the log. Delete
   nothing silently; move the bad time aside or ask, never remove without saying.
4. The "complete on every processor" check belongs next to `discard_incomplete_reconstruct` and the
   reconstruct marker in session.rs, with a stub-backend test that plants a truncated newest time.
5. Proof: the real Stop-then-Resume test passes 10 of 10 on v2406 and OpenFOAM 11, with the
   stub-backend truncation test covering the fallback deterministically. #193 depends on #89's mechanism.
