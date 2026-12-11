# Store failures read as answers
> Summary: Sync and engine call sites turn any error, a store failure included, into a default answer (`.ok()`, `unwrap_or_default`, `let _ =`), some kept in a memo; a store failure must fail the step instead.
> Priority: low
> Tags: sync, engine

A store failure fails the step and closes the node (notes/sync-driver.md, Failures); these instead read it as an answer, which may be wrong and, in a memo, stays wrong:
- sync: `redeem.rs` `Redemptions::redeem(..).unwrap_or(Waiting::Never(..))` (its row write and `follow_link` too), `settings_named().ok()`, `redeem_locator(..).is_ok()`; `opens/holds.rs` `covering`, `stub_covering`, `answers_head`, `read_credentials`, `head_claim_keys`, `superseding_marks`, `credential_epoch`, `take_deposit`, `hear_heads` (`let _ = open_entry`), `set_found`; `streams/mod.rs` `unread_wrap_opens`, `signing_keys`, `read_credentials`, `supersedes_epoch`, `current_read_secrets`; `read/live.rs` `store.entry(..).ok()` in `held_blobs`; `driver` `next_timer().ok()` in `next_wake`, `others_may_hold(..).unwrap_or(true)`.
- engine: `kept_sync_secrets`, `part_short`, `minted_above_floor` (memoized), `with_blob_parts`' `read_thing`, `large.rs` reading chunks as absent on `Storage`.

A failed durable write closes the store anyway, so the harm is a failed read taken as an answer. Direction: those whose callers can return take the store failure through (`FromEngine::isolate` where a peer's data can make the call refuse); the rest say why not.
