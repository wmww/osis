# A pairing by link costs about twice the work of the grant alone
> Summary: Since pairing waits on the offer's link join, one pairing in osis-account's tests costs 2.7 to 5.4 G more instructions: two more things minted at the offering node, synced to the new node and ended. Product cost of the design, no hot spot; the open question is the offer's own empty thing.
> Priority: low
> Tags: accounts, sync, tests, performance

**Measured** (`tools/icount BIN -q --exact TEST`, main 9eeb45a9af against 5c6d294ef3^; `tools/cpuprof` of each): `pairing_and_removing_a_node` 3.06 G to 7.55 G, `an_accepted_offer_whose_node_never_comes_writes_nothing` 0.49 G to 1.31 G; osis-account/it 48 G to 75 G, osis-app/it 271 G to 331 G.

**Cause** (checked, by profile): per offer, at the offering node, `offer_pairing` about 0.4 G (minting the empty thing it links to, then `make_link` minting K) and dropping the `Offering` about 0.3 G (`end_link`, which rotates K, and the unholds); per pairing, the new node's join syncs both things: the join's delivery rounds go from about 1.3 G to 3.3 G, spread over the usual sync work (opens, bodies taken, judgement, ingest) with no one function growing out of proportion. So the cost is two more things made, synced and ended per pairing, at about what a thing costs today (notes/thing-cost.md).

**Direction**: the empty thing exists only to have a link target that carries nothing of the account. A link to a thing the new node gets anyway (the account's profile, already in the offer) would drop one of the two things from every pairing, if a link to it is safe to hand out once; otherwise this cost is the design's.
