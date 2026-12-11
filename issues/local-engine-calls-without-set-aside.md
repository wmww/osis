# Engine calls sync takes as local run peer data with no set-aside
> Summary: Several engine calls sync classifies `local` (a refusal closes the node) reach work over peer-written data that no per-unit set-aside guards; they are safe only while the engine never faults on peer data (spec/commits.md §4), which is unverified along these paths.
> Priority: normal
> Tags: security, engine, sync

A `local` engine call (`types::FromEngine`, notes/sync-driver.md, Failures) that errs for anything but the store fails the step and closes the node. These reach work over what peers wrote, outside `take_units`' split, so one fault on peer data there closes the node at every step:
- **Fork readings**: `Engine::unit_head` → `readings_now` → `trial_sides` (sides.rs) re-takes held peer commits under each side (`apply::take_in`, `rejudged`). Under `read_thing`/`unit_thing`, so under most of read's, status's and leave's calls and `follow()`; `Cutoff::refresh_in` keeps a failed key due, so the failure repeats every round. `retry_pending`'s catch-all passes Parked-class errors up.
- **Transaction end in a read**: `bodies_under` runs `retention::lasting` in `self.run` (per_unit/blobs.rs) and `delta_live` runs a transaction: the whole end (`end_flows`'s `take_due`, drops, settle) runs under `sync_body`, `sync_bodies`, `may_log`, `read_facts`, `neither`, `blob_loses`. Likewise every `local` call that writes (`close_pass`, `note_complete_pass`, `shredding`, `released`, `removal_done`, `forget_commits`). Parts of the end return errors (`resnapshots::write_owed`'s reads outside its step, `compact::act`'s `Trigger::counts`).
- **`tick`**: `resnapshot_fallen` runs before the per-unit split.
- **`forget_commits`**, `covered_drops`: a rebuild or a joined fragment re-encoded (`state::encode`) over peer bodies.

No concrete trigger is known. Direction: reads run as reads (`lasting` and `delta_live` through `Engine::read`); the end's work and the trial take each unit's fault as theirs (set aside, as `take_units` does), so no `local` call can surface one; then the classification rests on the engine's own boundary, not on each path being total.
