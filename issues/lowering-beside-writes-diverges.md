# A writer and the admin read unlike across a reader's lowering
> Summary: A writer granted write twice, another holder lowered to sync, then the writer writes: at quiet the admin and the writer read an aspect unlike (convergence; world seeds 91000283, 91000261). Untraced. Fails on main with every driver Interim in place: the driver is not green over random seeds.
> Priority: normal
> Tags: engine, sync, tests

Reproducer: osis `it` `promises::a_writer_and_the_admin_read_alike_across_a_readers_lowering` (ignored on this issue), `replay(91000283, 3, [Mint(0), Share(0, 0, 1, Write), Write(1, 0, 0), Share(0, 0, 2, Read), Share(0, 0, 1, Write), Write(1, 0, 0), Lower(0, 0, 2), Write(1, 0, 1)])`, fails `convergence: holders of .. read w:a.0 unlike: [(0, Some(1)), (1, Some(2))]`. It passes without the second `Share(0, 0, 1, Write)`, without the last write, or under seed 7 (the seed draws the contacts and clocks): the route the writer's second write takes to the admin likely passes through node 2.

Seed 91000261 fails `convergence` too, shrunk to `[Mint(0), Share(0, 0, 2, Write), Share(0, 0, 1, Write), Share(0, 0, 1, Write), Quiet, Lower(0, 0, 2), Offline(1), Write(1, 0, 0)]`. Both hold a writer granted write twice and another holder lowered to sync, with no removal (so the driver's regrant Interim does not touch them). Both turned up in a 480-seed sweep from 91000000.
