# Two admins removing the same actor apart can leave one of them shut out
> Summary: Two admins remove the same actor, neither knowing of the other, and one had received a grant that actor made which the other had not. That counts as an open fork, though neither removed the other: the admin that removed first holds the thing, and all it reaches, pending until its user picks a side. Two nodes of one account ending an expired link come to it with nobody hostile.
> Priority: critical
> Tags: perm, spec, security

Test: engine `keys::links::a_link_ended_by_two_is_no_fork` (ignored on this).

How: the first removal R1 lists the actor's grant G. R2, later, does not. By the walk R2 cuts nothing, as R1 ended the hop, so G stands. Trusting R2 would void G, so the reading would differ, and R2 is an open fork (spec/validity.md §5.3). R2's writer trusts it as its own and reads without G. R1's writer has recorded no side for R2, so it is pending.

- **Links**: each node of the sharer writes the end itself once the link expired or was used up (spec/links.md §4). A join that reached one of two nodes out of touch is enough. The sharer then cannot read or write its own target at one node, and the two disagree on whether the joiner is in.
- **On purpose**: whoever holds the link can join at one of the sharer's nodes alone.
- It is the same for any removed actor that could grant.

Not a fix: to count R2 as no fork because it cuts nothing. A friend of the removed actor could then remove it first, dated earlier, with a list naming all it backdated, and the honest removal would say nothing (the hole in notes/forks.md, wider).

**Direction**: notes/studies/removed-acts.md, the rule that also answers issues/removal-undoes-grants-on-things-not-synced.md. A removal's list vouches for what it names, against removals dated after it. What the earlier removal left out, the later one's writer vouches for once it hears. Every removal asks after every earlier act, so the order of two decides nothing. Modelled (roles-model `two_removals_of_one_actor_are_no_fork`, and a search); not built.

Not the rule: that what either lists stands whatever their dates. A removed party could hand an admin who has not heard a grant dated back, and that admin's own removal would keep it. It changes the walk, so it waits until the keys branch has landed.
