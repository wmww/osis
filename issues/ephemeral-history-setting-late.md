# An ephemeral write superseded before its history setting is heard never lists
> Summary: A node that hears the setting keeping history of an ephemeral aspect after the writes it covers has dropped the superseded ones already, and nothing asks for them again. So nodes holding the same commits list different histories and undo differently.
> Priority: low
> Tags: engine, spec, purge

spec/sync-compaction.md §2 Superseded parts: a drop stands until a held part on the aspect falls, and a setting arriving is no fall. Durable writes come back in the same place. Found by the pairs table (engine `history/pairs.rs`, `ephemeral`, the setting given last: `Reversed`); the histories leave ephemeral aspects out of what they compare (`history/node.rs`, `shown`).

Direction: a keep taking force counts as a fall, or an ephemeral aspect has no history (issues/purge-history-expiry.md may say so).
