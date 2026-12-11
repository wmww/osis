# A node switched to a fork's other side writes what no peer takes
> Summary: After `choose_side` moves a writer to the side of a fork it did not take by default, its next write on the forked thing reaches no node, its side's admin included.
> Priority: normal
> Tags: sync, engine, tests

Cause: untraced. Admins 0 and 1 of t remove each other cut off; writer 3 takes node 0's side by default, then `choose_side` puts it on node 1's. Its next write on t is held by no other node at quiet (`commit_ids` of nodes 0-2 lack it), and none pends it; node 1 reads nothing there. With node 3 left on its default side the write reaches its side (`a_fork_keeps_each_side_apart_and_syncing`).

Failing: `cargo test -p osis --test it -- --ignored promises::a_writer_switched_to_a_side_reaches_it`, at core/osis/tests/it/world/check.rs `sides_read_alike`: "forks: side of node 1 on .. reads w:a.0 unlike: [(1, None), (3, Some(1))]". Disabled there; the world puts nodes on their default side only (Interim in `World::choose_sides`).

Leads: which epoch node 3 writes under after the switch (notes/forks-principle.md: a write names its epoch; one naming the defeated side's lowering is excluded on node 1's side), and whether node 3 still has an open of t with any peer after the switch (stores serve every side; a reader's opens by its head).
