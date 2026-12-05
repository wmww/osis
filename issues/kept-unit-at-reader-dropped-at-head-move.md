# A reader drops a kept unit while its store's head moves
> Summary: A head move at a store ends the readers' opens by the old sync key; between that end and the open by the new key no record holds T's kept unit shared, so the reader stops it at once and shreds it (spec/sync-set.md §2 Kept units at readers, §3 Stopping: no source, at once), then syncs it from the start: a head move costs O(the unit) both ways, against spec/sync-opens.md §6 (both sides rejoin where they stopped).
> Priority: normal
> Tags: sync, spec

Checked (osis-sync `growth::a_head_move_relists_nothing_between_a_reader_and_a_store_at_n_and_10n`, ignored): node 1 keeps thing 0 unread, nodes 2 and 3 read it; node 3's removal moves node 1's head. Node 2 holds no entry of the kept unit for 56 of the 365 steps to quiet, at 3 and 30 entries alike, then pulls it whole: PullReply 1->2 6.2 KB at n, 11.6 KB at 10n; Stream 2->1 6.2 KB, 11.5 KB (growth.rs:452, bytes store to reader, reader to store, (27721, 41850) at n, (33026, 37440) at 10n; the spec gives the same at both).

The spec contradicts itself here: Kept units at readers founds the unit only on a record sharing it or a live naming, and Stopping drops a unit with no source at once, so the gap between an ended open and its successor is a stop. Something must hold the unit across it (the ended open's member still counting while the peer may open it again by the new key, or the stop waiting for the opens a head move ends to be replaced); which one is a carriage design call (notes/carriage-design.md).
