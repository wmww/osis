# Addenda: a removed writer's honest purge is lost
> Summary: An addendum vouches for content that others had received before a removal, but not for a purge. So a deletion made by a node later removed is undone, though a witness had it. Two smaller gaps in the rules for lists and addenda.
> Priority: normal
> Tags: perm, engine, spec, tests

Rules: spec/validity.md §2.3 and §2.4, notes/addenda.md.

1. **Purges.** An addendum should vouch for a purge request as for content. Modelled (roles-model `Rules::purge_addenda`). To do: drop the clause "carries no purge request", turn the rule on in the model, the walk and the engine's writer, and change the tests that cite it. Test: roles-model `repro_a_request_only_a_witness_received_stands`, ignored here. A purge aimed at `addenda.0` itself stays unvouched, or validity would need a fixpoint. notes/studies/removed-acts.md has the same rule for grants and removals.
2. **What the remover leaves out of its list** (a lowering of itself by the removed party) is not in spec/validity.md §1.7. With today's writer it matters in one corner only: the removed party's writes on a thing that its class reaches otherwise count and are not listed. Build it with a test that gets there.
3. **"None of its own vouches"** (§2.4): each node signs as its own node thing, so must every node of an account write an addendum, or one?
