# A lasting copy of an expiring write dates what that write replaced
> Summary: Where history is kept, a snapshot without an expiry that carries a write of a delta with one makes the held writes say that what it replaced died, though it reads again at the end. So it may leave history too early.
> Priority: normal
> Tags: engine, security

Replay: osis-engine `history::hostile::repro_a_lasting_copy_of_an_expiring_write_replaces_what_lasts`. Debug builds fail in `check_rows` (retention/leaving.rs): `dated from the held writes` gives a time, `the state's deaths` none. The copy need not be false in its value or shape, only carried without an end. No honest writer that holds the delta's header makes one, and any hostile writer can.

**Traced: a fault of the code, nothing for issues/design-pass.md.** None is right. The write ends with its own delta wherever a copy is (spec/crdt.md §4.7), so it supersedes nothing that lasts (§4.8), as `ending_before` (retention/snapshot.rs) has it. The held writes (`osis_crdt::Held`) let a write last as long as the longest body holding it, and `body_writes` (retention/bounds.rs) gives each body the end of its own part. By reading, not run: a release build takes the replaced body for out of history too early, and may drop it under a cover.

Direction: a write whose delta's header is held ends as that delta does, in the held writes too. They are then no function of the bodies alone: a header arriving or going after a snapshot has to place its writes again.

The stories of `history::paged::any_history_is_the_same_in_pages_large` hold no false copy where history is kept until this is solved.
