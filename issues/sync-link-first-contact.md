# Link redeemer: the refusal end
> Summary: A redeemer joins K from the link alone (K's unit carries K's evidence as certificate copies and the records as a record blob), but its refusal end (spec/permissions.md §7: every route of K's unit failed, one refusing L's claim) is unbuilt, so an ended link whose sources all refuse L is followed for good.
> Priority: normal
> Tags: sync, tests

A face of issues/waits-on-a-designated-node.md.

- Only the role-history end is built (`Engine::link_ended`), and only before the join: a joined link ended before any source took its join (finalized, or its single use taken by another redeemer) whose sources all refuse L's claim, so the removal never arrives, is followed until this end exists (its row, L and the sharer dialed at the redial pace).
