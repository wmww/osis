# Expiring grants go
> Summary: A grant no longer carries an end time, and the finalize, the write that ended it for keys, goes with it. Roles change by grants, lowerings, removals, self-removals and closes alone. A link keeps an end date, as data its sharer's node acts on.
> Priority: normal
> Tags: perm, keys, engine, sync, osis, cli, spec

vision/ has expiring data and no expiring grants. `until` is a field of the grant with rules of its own, and binds little: whoever's time ran out opens what is written until a writer finalizes, and the holder of a link can date a join before its end (notes/links.md).

**What goes**, with all that is there for it alone:
- spec/permissions.md §2.2 `until` and the `retain` a grant carries for it (a removal says retain in its header, which stays), §2.3 Finalize. spec/validity.md: the finalize as an act, its need and condition, a giving that also takes, "every `until` disregarded", an `until` in §1.8, in cuts and in re-grants. spec/keys.md: ended grants among the reading actors, the finalize that a writer owes, §12 By an `until` and `LOST_HEARD_WAIT_MS`. spec/wire.md, spec/links.md.
- A role then never turns on a clock: look for what else reads the time for roles alone (wakes, `State` memos by `now`, sync's loss wait) and is needless.
- osis: `until` and `retain_copy` of `GrantOpts` and of what lists roles; the "untimed" last admin becomes the last admin. CLI: `--until` on a grant. notes/timed-ends.md, issues/timed-loss-wait.md, the tests and model parts of both.

**What stays**: expiry of data and of things; the `until` of a client's secret on a node (core/osis `clients.rs`), which is no grant.

**Links.** The end date is plain data of the link, in what its redeemer reads before joining (spec/links.md §1). An honest redeemer does not join past it. A node of the sharer ends the link by an ordinary removal once it has passed, after a complete pass, as it does now. While all the sharer's nodes are offline the link goes on working, and a holder that is not honest is bound by the removal alone, as today. Whether a joiner's own node should also stop, and what a renewal is, to settle simply.

**Done when** no role anywhere turns on a time, spec, code and tests are shorter, and the grant has one shape less. Count what went.
