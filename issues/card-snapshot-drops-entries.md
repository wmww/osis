# A writer of A drops or rewrites other nodes' card entries by a compaction snapshot
> Summary: A compaction snapshot of A's card along a path through A is its writer's word on every entry (spec/permissions.md §5.2 Copies), so any writer of A writing the host can carry a reset or tombstones taking every other node's entry, or forged copies under their stamps. With no entry left the card stands no more and no node writes it again (`refresh_card` keeps only standing cards): one snapshot ends A's external grantability on that host until a node of A puts the card again.
> Priority: low
> Tags: security, engine

Deltas cannot do this (`validity::own_entry`), and a snapshot off a path through A is invalid whatever it carries. What remains is the general snapshot power (issues/forged-copy-undetected.md, Tess: a snapshot carries its writer's word), here aimed at the one aspect whose rule is "an entry is its node's alone". It is loud (A stops being externally grantable there) and needs write on A.

Shape of a reproduction: `cards::a_card_snapshot_off_its_path_is_invalid_spec_permissions_5_2` forges a reset-only snapshot; the same with node 1 a writer of A0 (`writer(&mut lp, &accs)`) and the path `[accs[0]]` is valid and leaves node 0 no card.

Options:
1. Accept, as for forged copies elsewhere.
2. A card snapshot carries its signer's entry alone (and removals of its own entries' dots); other entries' deltas stay until their own node compacts them. Each entry is then covered only by its node's word, but a snapshot is no longer the writer's whole state of the aspect (spec/crdt.md §8), a second snapshot shape.
3. A node of A keeps its entry wherever A's card aspect was ever written along a path through A, not only where it stands. This makes a reset heal, but a card could then never be removed while any node of A may write the host.
