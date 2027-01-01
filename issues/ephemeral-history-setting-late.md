# History of ephemeral aspects: two gaps
> Summary: A node that hears the setting keeping history of an ephemeral aspect after the writes it covers has dropped the superseded ones, and nothing asks for them again: nodes holding the same commits list different histories. And held ephemeral history keeps no reference's target.
> Priority: low
> Tags: engine, spec, purge, data-model

- **A setting heard late**: a drop stands until a held part on the aspect falls (spec/sync-compaction.md §2 Superseded parts), and a setting arriving is no fall. Durable writes come back in the same place. Found by the pairs table (engine `history/pairs.rs`, `ephemeral`, the setting given last: `Reversed`); the histories leave ephemeral aspects out of what they compare (`history/node.rs`, `shown`). Direction: a keep taking force counts as a fall.
- **Targets**: with `history_holds_targets`, a strong in a held old body keeps its target only of durable aspects (`refs::kept::counted`, spec/data-model.md §8), though an ephemeral aspect's current value counts while held.

Both go if an ephemeral aspect has no history.
