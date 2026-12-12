# Joining a chat through the shared node takes from seconds to over a minute
> Summary: In notes/dogfood.md's setup (members dial only the shared node, which keeps the chat and its link's K in a blind store) `chat join` by link took 9 s, 29 s, and twice failed its 60 s timeout ("could not confirm this link yet"); once it kept failing until the joiner's daemon restarted, after which it joined at once. The app joining the same way took about 90 s. Cause untraced.
> Priority: normal
> Tags: sync, tests

**Steps** (bf9d534d3, loopback, `--no-lan` everywhere): shared node H `serve --listen`; Alice's daemon dials H; `chat create`, `chat link`, `chat relay` to H's account; H `link redeem` the locators of the chat and of K (`link locator`, made on Alice's node); a fresh Bob store with a daemon dialing H; `chat join LINK --timeout 60s`. Repeated with fresh Bobs: 9 s, 29 s, 60 s timeout. The app log (`osis-app DIR --dial H`) shows its first connection to H `closed: shares nothing` before the link was pasted, the next dial to H about 30 s later, and dials to the sharer's empty `peer://` failing every 30 s.

**Leads** (guessed): the joiner's connection to H closes as sharing nothing before the redemption starts and H is then a quiet candidate, redialed no sooner than `REDIAL_MS` (30 s) after its last dial (core/sync/src/driver/dials.rs); whatever else must happen before H answers the redemption for K (H opening K for the joiner) may cost further rounds. The case that needed a daemon restart suggests a redemption or dial state that only a fresh process clears.

**Smaller**: two nodes, contacts, all up: node 1 keeps t in a blind store from node 0, then redeems node 0's locator of u: 30 000 ms of simulated time, one `REDIAL_MS` (osis `promises::a_second_join_from_a_connected_sharer_waits_on_no_timer`, ignored on this issue). Six world tests join so.

**Check**: the world times every join (`World::redeem` through `ManualNet::drive`) against `JOIN_MS`, Interim one redial pause naming this issue; fixed, it is 0 (a join to a reachable sharer waits on no timer).
