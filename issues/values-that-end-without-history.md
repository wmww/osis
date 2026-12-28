# One granted without history does not get values that end
> Summary: A grant without history owes no snapshot for held writes with an expiry, so its actor never reads them; the spec promises they come in snapshots of their own.
> Priority: normal
> Tags: engine, keys

By reading, not run. spec/keys.md §11 (Writes that expire) has a writer give each value that ends in a snapshot ending with it. The engine's `states_behind` (`retention/resnapshots.rs`) leaves out every body with an expiry, so such a body is never among those owed, and `write_expiring` gets none of them from a grant. An aspect holding nothing but writes that end gets no snapshot at all.

Direction: a test in the engine's keys tests (a value with an expiry, then a grant without history: does the actor read it?). Then either count those bodies as behind, or drop the promise and `write_expiring` with it (issues/spec-rewrite.md, item 39).
