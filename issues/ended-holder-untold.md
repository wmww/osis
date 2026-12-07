# An ended holder is never told what ends it
> Summary: Ends that reach no holder after readable ends (built: spec/sync-judgement.md §1 Readable end): a joined link whose every source refuses its claim is followed for good; and, guessed, a write whose certificate epoch moves once a role snapshot covers the `secrets.0` of the old commits giving it.
> Priority: normal
> Tags: sync, keys, perm

## A link every source refuses
spec/links.md §2 Redeem ends a link once every route of K's unit failed, one refusing L's claim; only the role-history end is built (`Engine::link_ended`), and only before the join. A joined link ended before any source took its join (finalized, or its single use taken by another redeemer) whose sources all refuse L's claim is followed for good (its row, L and the sharer dialed at the redial pace). Also a face of issues/waits-on-a-designated-node.md.

## Certificate epochs after a role snapshot (guessed, unchecked)
A write E's certificate epoch is the least wrap epoch of the held commits giving sync epochs whose evidence holds E (spec/crypto.md §5), so its readable end opens for every holder of the commit giving it its grant (notes/convergence-design.md, Routes). Role-class aspects are compacted (`rotation::tests_carried::rotation_judged_alike_by_a_node_joining_after_compaction_plain` drops a rotation's `secrets.0` as covered), and a giver whose `secrets.0` is not held counts for no certificate epoch (`Engine::cert_epochs`): once the old givers holding E are covered, E's certificate epoch moves to a newer giver, or E has none, and a holder left out since may open neither E's body nor its copy. Not reproduced; the same holds for every certificate blob, not only readable ends.
