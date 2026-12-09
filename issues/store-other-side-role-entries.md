# A store cannot open another side's later role entries
> Summary: A node keeping S unread under a fight takes in keys by its own reading, so another side's role entries wrapped under that side's later sync secrets do not open there; they never serve as superseding entries, so past one rotation that side's head falls behind at the store.
> Priority: normal
> Tags: sync, engine, keys, security

Found (checked, while a per-peer budget refused what did not open): osis-sync `disputes::a_store_serves_every_side_of_a_fight_plain` with a 4000-byte budget failed at seeds 2, 3, 7 (`seed 2: node 4 holds its side's write ...`): b rotates three times; its later rotation entries are wrapped under the sync roles secret of b's earlier rotation, which the store's own reading excludes, so they do not open there. With no budget they are kept unopened, so the test no longer shows it; the store still cannot take them as role entries. Judging gives on a trial side alone did not pass it, since what a trial takes in is rolled back.

The same gap limits the outdated service (`Engine::superseding` reads every side's lineage): a superseding entry is found by the commit its blob opened as, so a reader two rotations behind its side's head is served only the first.

Design: notes/store-sides-design.md (2 Holding and opening are blind to sides; build piece 3). Checked for it:
- Opening is not the gap. A box in a commit invalid or pending here already gives its secret for reading (`apply::keys::read_invalid`), so a held rotation of another side opens the next. The gap is holding: the entry was refused past its bringer's budget. With the peer budget removed every role commit brought is held, and this case goes with it.
- Left to build: the engine's judgements of a thing kept unread that still read the own reading (`Engine::gives`, the sync secrets that stay in rotation `lost.rs`, the reading-only caps), and a test that a side's reader three rotations behind catches up at a store.
