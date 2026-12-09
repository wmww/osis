# A store judges a thing kept unread by its own reading
> Summary: Under a fight, a node keeping S unread still judges some of S's thing by its own reading alone (`Engine::gives`, the sync secrets that stay in rotation `lost.rs`, the reading-only caps), where notes/store-sides-design.md has every side's readings decide; and no test shows a side's reader several rotations behind its head catching up at a store.
> Priority: normal
> Tags: sync, engine, keys, security

Design: notes/store-sides-design.md (2 Holding and opening are blind to sides; build piece 3, The view). What is in place: every role commit brought is held whole (spec/history.md §12 Kept), so another side's rotations are held at the store; a box in a commit invalid or pending here gives its secret for opening (`apply::keys::read_invalid`), so a held rotation of another side opens the next; superseding entries read every side's lineage (`Engine::superseding`).

Found while a per-peer budget refused entries that did not open: osis-sync `disputes::a_store_serves_every_side_of_a_fight_plain` with a 4000-byte budget failed at seeds 2, 3, 7 (b rotates three times; its later rotation entries were refused at the store). With every role commit held the test no longer reaches it, and it never checked a reader more than one rotation behind.

Left to build (piece 3): one engine view of a unit's readings that the store, opens, streams and the engine's judgements of a thing kept unread all read; the store test gains a side's reader three rotations behind catching up, and a store whose holder one side removed serving the other.
