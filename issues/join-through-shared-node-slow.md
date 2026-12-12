# A join through the shared node failed until the joiner's daemon restarted
> Summary: In notes/dogfood.md's setup (members dial only the shared node, which keeps the chat and its link's K in a blind store) `chat join` by link once kept failing its 60 s timeout ("could not confirm this link yet") until the joiner's daemon restarted, after which it joined at once. Cause untraced; the redial waits that slowed every such join are gone (spec/sync-opens.md §1 Redial), this one is not replayed since.
> Priority: normal
> Tags: sync

**Steps** (bf9d534d3, loopback, `--no-lan` everywhere): shared node H `serve --listen`; Alice's daemon dials H; `chat create`, `chat link`, `chat relay` to H's account; H `link redeem` the locators of the chat and of K (`link locator`, made on Alice's node); a fresh Bob store with a daemon dialing H; `chat join LINK --timeout 60s`, repeated with fresh Bobs.

**Lead** (guessed): a redemption or dial state that only a fresh process clears. Replay the steps on main first: if every join now lands within a few seconds, delete this issue.

**Check**: the world times every join (`World::redeem` through `ManualNet::drive`) against `JOIN_MS`, 0: a join to a reachable sharer waits on no timer.
