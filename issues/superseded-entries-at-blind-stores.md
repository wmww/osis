# Superseded ephemeral entries stay at blind stores until their expiry
> Summary: a node keeping S in a blind store keeps every entry of an ephemeral edit superseded at readers until the entry expires, one per edit; and a fallen ephemeral part's re-ask (`Streams::ephemeral_again`) lifts no own tombstone, which spec/sync-compaction.md §1 asks for a fallen snapshot.
> Priority: normal
> Tags: sync, engine

Checked by a probe (osis-sync, `three(Gives::Reads, 1)`, `u:e+.0`): node 0 makes `k` and edits it three times, a day's expiry; past `MAX_DRIFT` the author and the reader hold and know two commits, the blind store holds all four entries. The same held before superseded commits were forgotten at once, when a carrier rule (the standing superseders) existed but no Delete went: cause of that untraced.

Now a superseded part's commit is forgotten at once (spec/sync-compaction.md §2), so no node knows which entries a superseded part had, and spec says they stay to expiry. A cursor rewritten often fills the store's ephemeral cap with dead entries (spec/sync-store.md §6 Caps).

Direction: a node dropping a part as superseded keeps, only while a store shows an entry of it, the entry's blob ID and its superseder, and deletes it there once the superseder's entry is held there (the carrier rule, spec/sync-compaction.md §1 Carriers); state then follows what stores hold, not edits. Test: entries at the store after n and 10n edits.

Also: `ephemeral_again` only asks again. A memory snapshot falling should also lift this node's tombstones of the entries it dropped under it (spec/sync-compaction.md §1 A snapshot turning invalid), else a listed entry within `MAX_DRIFT` of its delete is not fetched. The superseded path leaves no tombstone (checked: none to lift in `streams::a_superseder_falling_asks_again_for_what_it_superseded`), so nothing tests a lift; an engine test cannot write a memory snapshot over another author's write: `Engine::ingest_memory` hands plaintext bytes, so the node records no opening of the part and may not pass it on (`per_unit::opened::passes_on`), the snapshot waits (`snapshot_waits` `Later`), and `Engine::snapshot` reports any wait as `Permission { needs: Write }`. A world test is needed.
