# A store cannot open another side's later role entries
> Summary: A node keeping S unread under a fight takes in keys by its own reading, so another side's role entries wrapped under that side's later sync secrets do not open there; they are charged to their bringer and never serve as superseding entries, so past one rotation that side's head falls behind at the store.
> Priority: normal
> Tags: sync, engine, keys, security

spec/sync-store.md §5 Peer budget says a role commit some side holds giving gives at such a store. Not built: `Engine::gives` and the store's charging read this node's own reading only.

Found (checked): osis-sync `disputes::a_store_serves_every_side_of_a_fight_plain` with the store's `peer_bytes` at 4000 fails at seeds 2, 3, 7 (`seed 2: node 4 holds its side's write ...`): b rotates three times; its later rotation entries are wrapped under the sync roles secret of b's earlier rotation, which the store's own reading excludes, so they do not open there and are refused past their bringer's budget. Judging gives on a trial side alone did not pass it, since what a trial takes in is rolled back.

The same gap limits the outdated service (`Engine::superseding` reads every side's lineage): a superseding entry is found by the commit its blob opened as, so a reader two rotations behind its side's head is served only the first.

Proposed: make keys side-blind at intake as the model already says they are for Stale (notes/forks-principle.md, Why it holds: exclusion decides what applies and what is encrypted under, never what a key opens): a box held in a commit that waits (excluded, at a reader or a store) gives its secret for opening, never for encrypting under or for the head. Then the store opens every side's role entries by its own key store, and an entry giving on some side (`StoreSides`, per side) counts as given at arrival. Check first that no reader then reads content it should not: opening is not applying, and what names a defeated lowering still waits.
