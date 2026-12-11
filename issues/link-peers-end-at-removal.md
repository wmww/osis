# A removed link redeemer stops dialing the link's peers
> Summary: A redeemed locator's peers stay dial hints while a strong of the node closure names the target (spec/links.md §5), so a node that heard its removal but not the grant again behind it finds the granter; a joined link's peers (rows `p/`) still stop once no own thing holds the thing by a grant, so a link redeemer in the same shape has nothing to dial. Untested: the world hands locators only.
> Priority: normal
> Tags: sync, tests

The rule is about addresses learned for a thing the node still follows (its stub, spec/sync-set.md §2 Stubs, is how it hears a grant again), not about how it got them. Direction: one lifetime for every kept peer row, link's or locator's: dial hints while the node closure names the thing the peers serve (for a link, its target as well as K), kept until release; then `Redemptions::kept_locators` and the two row prefixes may merge. Test: a link redeemer removed and granted again, the granter offline once it has heard only the removal (the shape of `promises::a_node_hearing_only_its_removal_dials_on_for_the_grant_behind_it`).
