# A thing's sync ID becomes its tid; stores answer nothing to a bare name
> Summary: Replace the genesis seed (a sync ID chained from the mint admin's, which a writer minting with X as mint admin cannot compute and which gives everyone ever up the mint-admin chain a lasting power to squat stores) with sync ID = tid; every holder, sync-only stores included, holds the thing's role entries and judges steps by the admin write recording them; every per-thing answer needs a credential. Planned and reviewed, not built.
> Priority: normal
> Tags: sync, crypto, data-model, spec

The design (Tess's direction; detail and jobs in the coordinator's plan, to become a design note when built):
- Sync ID = tid. No genesis seed or genesis step. Making a thing independent (or minting with a key) records a root step; concurrent promotions give sibling roots under the one ID.
- Every holder of a thing, a store keeping it unread included, holds its role entries (a full stub) and judges a step by the admin write in `sync.0` that records it, as readers do. Store anchors, Register, endorsements and step signatures go; valid role commits move a store on their own signature.
- Head: each step is a child of its issuer's head; the head is the deepest counted step; a step is due when the head bears a key of no epoch current at the issuer. No clock decides anything. A step whose recording write loses validity drops out and the head moves back.
- Nothing is answered to a bare name: Head, filters, deposits, Lost and the rest need the sync ID open on the connection or a proven role; public things answer Head to anyone.
- What holders then see, stores keeping it unread included (accepted by Tess for the simplification): the thing's roster, admin history and creation record (mint admin, link target), and commit frontiers. spec/requirements.md lines 62 and 64 need new wording to match (Tess signs off).

Order: a TLA model of the design first, then steps under the tid, every holder holding the stub, credentialed answers, the deposit key, the rename.
