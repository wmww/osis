# Every per-thing answer needs a credential; the last store remnants go
> Summary: A thing's sync ID is its tid; its steps are unsigned and count by the admin write recording them at every holder, stores included, which hold the role entries (under the sync roles secret) and take them on their own signature (built). Left: nothing answered to a bare name, a stamp test at a store's head revert. The headers of role commits sync holders open and the role-entry wording to Tess.
> Priority: normal
> Tags: sync, crypto, data-model, spec, tess-call

Built: sync ID = tid; roots; sibling roots under one ID; the clock-free head rule (deepest counted, ties by lowest step ID); unsigned steps; role parts, their blobs' wraps and the certificate blobs a store reads under the sync roles secret (other certificates under a read roles secret) (spec/crypto.md §4 Roles secrets), so every holder opens every role commit; one claim per holder (blob key and role-section key); a node keeping a thing unread opens and judges its role entries and serves the path its `sync.0` records; the due rule (a step is due while the head bears a key of no epoch current at the issuer); a source serves an older-step member the commits recording later steps. Model: core/test/tla/syncid.

Left (Tess's direction; detail in the coordinator's plan):
- Nothing is answered to a bare name: Head, filters, deposits, Lost and the rest need the sync ID open on the connection or a proven role; public things answer Head to anyone (spec/sync-hostile.md §2 lists today's leak).
- A stamp held at a store under a step that stopped counting (head moved back, spec/sync-ids.md §6 Stamp): stores re-check stamps on every served head move as readers do (`charge_unvouched`), untested for a revert. A hostile peer's forged role commit is judged by the walk as any (osis-sync `inbox::a_removed_admins_step_moves_no_store_holding_the_removal`), and charged to its bringer while it gives nothing held.
- The term "sync ID" goes (a rename to tid).
- Link texts, locators and sync-only cuts carry no step; the cut still carries a sync ID field.

What holders see, stores keeping it unread included (accepted by Tess for the simplification): the thing's roster (key grants included), admin history and creation record (mint admin, link target), and commit frontiers. spec/requirements.md lines 62 and 64 need new wording to match (Tess signs off).
- What a sync holder of T opens beyond that: the evidence of T's role entries (the grants on T's admins' paths, records up their chains) and the public key records of T's holders (accepted by Tess), under T's sync roles secret, each a copy of the walk's cut, apart from S's cut of the same commit and thing under a read roles secret (spec/permissions.md §4 Copies, spec/crypto.md §5 Who wraps under what); and, to put to her, the header of every role commit it opens (each thing and aspect that commit writes).
