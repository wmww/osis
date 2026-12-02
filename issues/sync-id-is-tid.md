# Stores judge steps by admin writes; nothing is answered to a bare name
> Summary: A thing's sync ID is its tid and its steps count by the admin write recording them at readers (built). Left: every holder, sync-only stores included, holds the thing's role entries and judges steps as readers do (deleting Register, endorsements, step signatures and the first-come root at an empty store); every per-thing answer needs a credential. Planned and reviewed; requirements wording to Tess.
> Priority: normal
> Tags: sync, crypto, data-model, spec, tess-call

Built: sync ID = tid; roots (a promotion or minting with a key records a child of the promoter's head where it holds the head's admin secret, else a root); sibling roots under one ID; the clock-free head rule (deepest counted, ties by lowest step ID). Model: core/test/tla/syncid.

Left (Tess's direction; detail in the coordinator's plan):
- Every holder of a thing, a store keeping it unread included, holds its role entries (a full stub) and judges a step by the admin write in `sync.0` that records it, as readers do. Store anchors, Register, endorsements and step signatures go; valid role commits move a store on their own signature. This closes the interim gap: a store holding no step of S takes the first root registered, whoever made it (`core/sync/src/store/path.rs` `register`, marked Interim; spec/sync-hostile.md §2 A first registrar).
- Due rule addition once steps are unsigned: a step is due while the head bears a key of no epoch current at the issuer (heals a junk or invalidated head). With signed steps a head bearing a delete key no admin holds cannot be stepped past.
- Nothing is answered to a bare name: Head, filters, deposits, Lost and the rest need the sync ID open on the connection or a proven role; public things answer Head to anyone.
- The term "sync ID" goes (a rename to tid).
- Link texts, locators and sync-only cuts carry no step; the cut still carries a sync ID field, which counts only where it is the thing's tid (it goes with the cut).

What holders then see, stores keeping it unread included (accepted by Tess for the simplification): the thing's roster, admin history and creation record (mint admin, link target), and commit frontiers. spec/requirements.md lines 62 and 64 need new wording to match (Tess signs off).
