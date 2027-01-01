# One granted without history does not get values that end
> Summary: A grant without history owes no snapshot for held writes with an expiry, so its actor never reads them, against spec/keys.md §11 (Writes that expire). Counting them as owed needs a way to tell that a held snapshot already gives one.
> Priority: normal
> Tags: engine, keys

Shown by osis-engine's `repro_one_without_history_reads_a_value_that_ends`: the actor reads the lasting value under the brief one, where everybody else reads the brief one. An aspect holding nothing but writes that end gets no snapshot at all.

Cause: `State::states_behind` (`retention/resnapshots.rs`) leaves out every body with an expiry, so none is ever among those `write_expiring` is given. It has to: what is owed is read from what is held, and a snapshot that ends names nothing it carries (its tables claim nothing, `snapshot::reaches` is false for a body that ends). So each such body would be owed for ever, and written again by every writer at every cause.

What to choose, with what a snapshot says of others' writes (issues/design-pass.md, Broken, no fix known, 2):
- A snapshot that ends says which writes it carries, so that a body it gives is no longer owed.
- Or the promise goes, and `write_expiring` and `expiring_carriers` with it (issues/spec-rewrite.md, item 39): who is let in without history reads values that end only where they are written after.
