# Addenda: a removed writer's honest purges are lost, and three gaps
> Summary: An addendum vouches for content but not for a purge request, so a delete a removed node made before its removal, received by a witness, is undone (spec/permissions.md §6 "An addendum vouches for no purge request"; notes/principles.md, Deleting has no safe side). Also: the remover's leaving out is not in the spec, held-model and the order harness play no addenda, and whose addendum counts as "of its own" when each node signs as its node thing is unsettled.
> Priority: normal
> Tags: perm, engine, spec, tests

Addenda: spec/permissions.md §5.2, notes/addenda.md.

1. **Purge requests**: an addendum should vouch for a purge request as for content (modelled: notes/purge-model.md finding 41, roles-model `Rules::purge_addenda`). To do: drop the spec/permissions.md §6 sentence, turn `purge_addenda` on in `Rules::fixed`, have the walk and the engine's writing rule take requests, update the tests citing the sentence.
2. **The remover's leaving out** (notes/write-path-design.md §1, The list is its writer's): a list naming X's lowering of the remover voids the removal, so the remover leaves out what its removal would not apply with. Not in spec/permissions.md §5.1 Frontier. With today's writer rule it changes nothing reachable but one corner: X's writes on a thing reached where X's class does not fall are seeds but not listed, and a remover's authority resting on one would apply R with no list. Build it with a test that reaches it.
3. **held-model and the order harness play no addenda**: held-model's role judgment lacks the gaps rule, and no `order` emphasis has nodes writing addenda (`order::under_test`, `local_peer_off` turn them off), so `held_set_decides` checks nothing of them.
4. **"Of its own"** (§5.2 Writing: a node writes an addendum where none of its own vouches): each node signs as its own node thing; settle whether every node writes one or one per account counts.
