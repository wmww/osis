# A redeem and a kept peer row share dial hints
> Summary: `hints` is one map by tid for links and locators being redeemed and for kept peer rows, so where one thing has both, one drops the other's hints. An edge case, read and not tested.
> Priority: low
> Tags: sync

core/sync/src/redeem.rs: `follow` and `follow_locator` overwrite `hints[t]` while a kept row of `t` is wanted. `forget` removes them while an older kept row may stay wanted, and the `kept` settle removes them from a redeem under way. Direction: two maps, `dial_hints` their union.
