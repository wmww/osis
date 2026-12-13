# A join by a locator waits a redial pause, or fails until the joiner restarts
> Summary: World seed 2 (`promises_hold_of_any_history_plain`) has a join by a locator wait one `REDIAL_MS`; and in notes/dogfood.md's setup a `chat join` once kept failing its 60 s timeout until the joiner's daemon restarted. Causes untraced. The world bounds joins at one redial pause until fixed (Interim, `JOIN_MS`); fixed, 0.
> Priority: normal
> Tags: sync, tests

**Seeds** (`JOIN_MS` set to 0, at de17fb89da): seed 670149062725, where a node started again offline (`World::reopen`) had its first dials cut and dialed nothing until a redial pause later, now passes. Gate seed 2 fails: `OSIS_WORLD_START=2 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`: "node 2 joined GoWw0tQdCuY5hxYvuxoD by node 0's locator in 30000 ms, past 0" (core/osis/tests/it/world/mod.rs, `World::redeem`) at its last step, `Share(0, 0, 2, Admin)`, 44 steps in; the history has a `Lose(2)` and a crash of node 0's device but no restart while offline. Untraced.

**Dogfood** (bf9d534d3, loopback, `--no-lan` everywhere): shared node H `serve --listen`; Alice's daemon dials H; `chat create`, `chat link`, `chat relay` to H's account; H `link redeem` the locators of the chat and of K (`link locator`, made on Alice's node); a fresh Bob store with a daemon dialing H; `chat join LINK --timeout 60s`, repeated with fresh Bobs. Replay on main: the redial waits that slowed every such join are gone; the restart-only failure is not replayed since. Lead (guessed): a redemption or dial state only a fresh process clears.

**Check**: the world times every join (`World::redeem` through `ManualNet::drive`) against `JOIN_MS`.
