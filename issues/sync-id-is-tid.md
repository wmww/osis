# Every per-thing answer needs a credential; the sync-only cut and the last store remnants go
> Summary: A thing's sync ID is its tid; its steps are unsigned and count by the admin write recording them at every holder, stores included, which hold the role entries (under the sync roles secret) and take them on their own signature (built). Left: nothing answered to a bare name, the sync-only cut, focused tests of store judging. Requirements wording to Tess.
> Priority: normal
> Tags: sync, crypto, data-model, spec, tess-call

Built: sync ID = tid; roots; sibling roots under one ID; the clock-free head rule (deepest counted, ties by lowest step ID); unsigned steps; role parts, their blobs' wraps and certificate blobs under the sync roles secret (spec/crypto.md §4 Roles secrets), so every holder opens every role commit; one claim per holder (blob key and role-section key); a node keeping a thing unread opens and judges its role entries and serves the path its `sync.0` records; the due rule (a step is due while the head bears a key of no epoch current at the issuer); a source serves an older-step member the commits recording later steps. Model: core/test/tla/syncid.

Left (Tess's direction; detail in the coordinator's plan):
- Nothing is answered to a bare name: Head, filters, deposits, Lost and the rest need the sync ID open on the connection or a proven role; public things answer Head to anyone (spec/sync-hostile.md §2 lists today's leak).
- The sync-only cut (spec/permissions.md §4 Stub, spec/wire.md §4 `SyncOnlyCut`, `sync_ids::unread`) goes: every unit reader keeping a thing unread holds its role entries from the thing's own sync ID. Its claimants then come from the node closure's referrers (`Closure::referrers`) and the roster held; a holder reached only through a chain of holders is found by no claim until it holds the roster.
- A stamp held at a store under a step that stopped counting (head moved back, spec/sync-ids.md §6 Stamp): stores re-check stamps on every served head move as readers do (`charge_unvouched`), untested for a revert. Also untested by a focused test: a fellow holder's forged role commit moving no store, a store behind moved by another store with no reader online, a removed admin's post-removal step moving no store holding the removal.
- The term "sync ID" goes (a rename to tid).
- Link texts, locators and sync-only cuts carry no step; the cut still carries a sync ID field.

What holders see, stores keeping it unread included (accepted by Tess for the simplification): the thing's roster, admin history and creation record (mint admin, link target), and commit frontiers. spec/requirements.md lines 62 and 64 need new wording to match (Tess signs off).
