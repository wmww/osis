# An entry carrier can outlive its entries until a restart
> Summary: sync releases a commit's `Carrier::Entry` (`store::follow::release`) when a blob leaving the store maps back to the commit (`Engine::blob_commit`); a blob whose row went first (opened again bad: `bodies::unnote_blob`) maps to nothing, so the carrier, and a pending copy it alone carries, stay until the next start's sweep (`entry_carried_all`).
> Priority: low
> Tags: engine, sync

Found by reading. An entry carrier is a fact from the take until sync lets the entry go, for pending and applied commits alike (spec/commits.md §4 Pending storage), and `Carriers::settle` hears of the last entry going only through the store's unnamed feed, mapped blob to commit. An entry reopened bad leaves the store (`open_held` unlogs it) after its blob row went, so `blob_commit` finds no commit and `release` is never called for it while the node runs.

Direction: a sync-side verdict per entry-carried commit (an `Effects` in `Carriers`, keyed by the engine's entry carriers) reading the engine's `commit_blobs` of it and the store's naming of each, so a blob row going and a blob unnamed both move it (notes/engine-verdicts.md, Still by hand). Or, smaller: release by what the store names, not by the blob row: on a blob leaving, also judge the commits whose carrier rows no longer have a named blob, or keep the commit with the unnamed event. Test: a pending commit whose one entry reopens bad (a part checked once its record came) loses its pending copy in that step.
