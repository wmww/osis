# A local sync write's transaction end runs peer data with no set-aside
> Summary: The `local` engine writes sync makes (`close_pass`, `note_complete_pass`, `shredding`, `released`, `removal_done`) run a whole transaction end, whose table acts work over what peers wrote outside any unit's split; a fault there closes the node.
> Priority: normal
> Tags: security, engine, sync

A `local` engine call (`types::FromEngine`, notes/sync-driver.md, Failures) that errs for anything but the store fails the step and closes the node. The reads are bounded: a trial switch refuses as a value (`Engine::trial_sides`, `Readings::refused`), reads run as reads (`bodies_under`'s `lasting`, `delta_live`), and `tick`, `forget_commits` and `held_fate`'s cover judgement take each item's refusal as its own. Left: a sync write's transaction end (`Engine::run`: `end_flows`, `end_drops`, `end_settle`) acts on every table due, over held peer data. Its examinations are steps (`retry_pending` sets a commit aside), but the tables' acts (drops, leaving, needed, resnapshots, compaction's `Trigger::counts`, `resnapshots::write_owed`'s reads) are not: one faulting fails the write.

No concrete trigger is known. Direction: a write whose own work succeeded and whose end faults takes the end's fault as the faulting table key's (set aside, told), as `take_units` does for units, so the end never fails the call that ran it.
