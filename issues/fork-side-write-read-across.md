# A write on one side of a fork is read by a non-party on the other
> Summary: Writer 3 on node 1's side of a fork writes; reader 2 on node 0's side reads the write while node 0 does not: one side reads unlike (notes/forks-principle.md, Properties 3 and 4).
> Priority: normal
> Tags: engine, sync, tests

Failing: `cargo test -p osis --test it -- --ignored --exact promises::a_write_on_one_side_reaches_that_side_alone`, at core/osis/tests/it/world/check.rs `sides_read_alike`: "forks: side of node 0 on .. reads w:b.0 unlike: [(0, None), (2, Some(1))]". Shape: admins 0 and 1 of t remove each other cut off; reader 2 hears node 0's removal first, writer 3 node 1's, and each takes that side by default; node 3 then writes.

Untraced. Node 3 writes under node 1's rotation epoch, which names node 1's lowering of node 0, so on node 0's side the write is excluded (notes/forks-principle.md, The integrity rule) and node 2 should not read it; node 0, which holds no key of that epoch, reads nothing there. Leads: which epoch node 3's write names, and whether node 2's exclusion checks the epoch's names at all (with exclusion off in `sides::defeat` the named fork tests pass alike).

The world driver runs without forks (issues/world-forks-seeds-fail.md); `sides_read_alike` checks every write by a node on a side, so this shape would fail it there too.
