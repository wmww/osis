# A claim's sync secret skips the one read path
> Summary: `Engine::take_claims` (core/engine/src/sync_ids/claims.rs) keeps a sync secret by `edit_epochs` without `flows::reopen_dependents`, so a box that secret opens (a pending commit's history box of S's thing) is taken only when something re-reads it; every case tests reach is covered within the same input by `settle`'s `open_parked`, by chance of the route.
> Priority: low
> Tags: engine

notes/engine-roles.md (Ingestion): an actor whose secrets grew by any input has everything they may open read again (`reopen_dependents`). A probe calling `reopen_dependents` right after the take learns from a pending commit in `grants::a_reader_removed_then_granted_sync_keeps_it_unread_*` and `grants::a_removed_reader_given_sync_again_keeps_the_epoch_its_claim_gave_*`, but in both the same input's `settle` re-opens a parked entry carrying that commit (`open_parked` → `ingest_carrying` → `read_pending_boxes`), so the epochs held after every step equal a restart's. A test comparing them per step passes without a fix. A failing case needs a pending commit of S's thing, a history box keyed to the claim's epoch, whose entry is not parked when the claim lands.

Fix when a test shows it: run `reopen_dependents(tx, thing)` in the transaction that keeps the secret.
