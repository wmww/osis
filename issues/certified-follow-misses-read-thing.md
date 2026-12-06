# Certified follow leaves a read thing unfollowed
> Summary: The engine's debug comparison in `Engine::follow_due` (core/engine/src/sync/certified.rs) finds a read thing whose followed certificates are none while those derived anew are empty: some path makes a thing read without the follow wanting it. Seen on the opens-build branch at the sync differential's seed 423957906739, where main fails that seed earlier (issues/differential-classes.md).
> Priority: normal
> Tags: engine, sync

Replay: `OSIS_SYNC_START=423957906739 OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored --exact differential::histories_hold_their_closure_plain`. Panic: `the followed certificates differ from those derived anew`, `read thing ..: followed None, derived anew Certs { all empty }`.

Not traced. The follow wants each thing the `SyncRows::read` feed adds after `follow_rows`; checked and ruled out: `Feed::added` reports a key removed and added again, and a settle to none unwants only when it changed. Candidates: `read` written by something the follow's own reads run (`kept_evidence`, `sync_certificates`) after `came` was read, so the comparison sees a thing the round never wanted.
