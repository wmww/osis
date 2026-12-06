# A paired node holds no role on its account at quiet
> Summary: osis-sync `differential::histories_hold_their_closure_plain` at OSIS_SYNC_START=11232036507 fails on main: "node 3, paired by node 0, holds no role on its account at quiet". Not traced.
> Priority: normal
> Tags: sync, accounts

Replay: `OSIS_SYNC_START=11232036507 OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored --exact differential::histories_hold_their_closure_plain` (`OSIS_SYNC_SHRINK=1` shrinks it). Seen by a gate as failing on the base too; maybe related to issues/paired-node-grant-to-its-account.md.
