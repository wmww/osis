# An ephemeral write superseded before its history setting is heard never lists
> Summary: A node that hears the setting keeping history of an ephemeral aspect after the writes it covers has dropped the superseded ones already, and nothing asks for them again, so nodes holding the same commits list different histories and undo differently.
> Priority: low
> Tags: engine, spec, purge

spec/sync-compaction.md §2 Superseded parts drops a superseded part while the aspect has no keep, and lets the drop stand until a held part on the aspect falls. A setting arriving changes neither. A durable write in the same place comes back: its drop is judged again when the setting moves.

Found by the pairs table (engine `history/pairs.rs`, `ephemeral` with any feature, the setting given last: `Reversed`). Listed: 2 of 3 writes. The histories leave ephemeral aspects out of what they compare as history (`history/node.rs`, `shown`).

Direction: either a keep taking force counts as a fall (the aspect's live entries asked for again, as `retention::memory::fell` does), or an ephemeral aspect has no history, which the purge design may say (issues/purge-history-expiry.md).
