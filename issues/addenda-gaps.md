# Addenda: a removed writer's honest purges are lost, and three gaps
> Summary: An addendum vouches for content but not for a purge request, so a delete a removed node made before its removal, received by a witness, is undone (spec/validity.md §2.3 Addenda: plain content "carries no purge request"; CLAUDE.md, Antipatterns: no "safer" option). Also: the remover's leaving out is not in the spec, the order harness plays no addenda, and whose addendum counts as "of its own" when each node signs as its node thing is unsettled.
> Priority: normal
> Tags: perm, engine, spec, tests

Addenda: spec/validity.md §2.3 Addenda, notes/addenda.md.

1. **Purge requests**: an addendum should vouch for a purge request as for content (modelled: notes/purge-model.md finding 41, roles-model `Rules::purge_addenda`). To do: drop the purge-request clause of plain content (spec/validity.md §2.3), turn `purge_addenda` on in `Rules::fixed`, have the walk and the engine's writing rule take requests, update the tests citing the sentence. A purge request on `addenda.0` stays unvouched: vouched, an addendum's body would hang on purge rights that hang on addenda, and validity would need a fixpoint again.
2. **The remover's leaving out** (notes/write-path.md §1, The list is its writer's): a list naming X's lowering of the remover voids the removal, so the remover leaves out what its removal would not apply with. Not in spec/validity.md §1.7 Frontier. With today's writer rule it changes nothing reachable but one corner: X's writes on a thing reached where X's class does not fall are seeds but not listed, and a remover's authority resting on one would apply R with no list. Build it with a test that reaches it.
3. **The order harness plays no addenda**: no `order` emphasis has nodes writing addenda (`order::under_test`, `local_peer_off` turn them off), so `held_set_decides` checks nothing of them.
4. **"Of its own"** (§2.4 Writing: a node writes an addendum where none of its own vouches): each node signs as its own node thing; settle whether every node writes one or one per account counts.
