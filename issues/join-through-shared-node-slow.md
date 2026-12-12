# A join waits a redial pause on a sharer just started again, or fails until the joiner restarts
> Summary: World seed 670149062725 (`promises_hold_of_any_history_plain`) has a join by a locator wait one `REDIAL_MS` around a sharer whose node was just started again offline and brought back; and in notes/dogfood.md's setup a `chat join` once kept failing its 60 s timeout until the joiner's daemon restarted. Causes untraced. The world bounds joins at one redial pause until fixed (Interim, `JOIN_MS`); fixed, 0.
> Priority: normal
> Tags: sync, tests

**Seed**: `OSIS_WORLD_START=670149062725 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain` with `JOIN_MS` 0: "node 2 joined Q44C4d5WHPJfpV9fkLuA by node 3's locator in 30000 ms, past 0" (core/osis/tests/it/world/mod.rs, `World::redeem`), in the history's last step (`Fork`, which brings every node online and shares by locators). The trace shows a node started again while offline in the world (`World::reopen`): its first dials are cut as the world marks it offline, and nothing is dialed again until a redial pause later, though a redemption starting dials its sharers and quiet peers at once (spec/sync-opens.md §1 Redial). Not shrunk: `OSIS_WORLD_SHRINK=1` made no progress in 18 minutes.

**Dogfood** (bf9d534d3, loopback, `--no-lan` everywhere): shared node H `serve --listen`; Alice's daemon dials H; `chat create`, `chat link`, `chat relay` to H's account; H `link redeem` the locators of the chat and of K (`link locator`, made on Alice's node); a fresh Bob store with a daemon dialing H; `chat join LINK --timeout 60s`, repeated with fresh Bobs. Replay on main: the redial waits that slowed every such join are gone; the restart-only failure is not replayed since. Lead (guessed): a redemption or dial state only a fresh process clears.

**Check**: the world times every join (`World::redeem` through `ManualNet::drive`) against `JOIN_MS`.
