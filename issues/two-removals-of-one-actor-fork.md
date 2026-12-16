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

**Direction**: an act of a removed actor counts if a party that still holds the needed role had received it before the removal (notes/removal.md). R1's writer had received G. So where neither removal takes down the other, what either lists stands, whatever their dates: one reading for every node, and no fork. That fits vision/forks.md, where a fork is two admins' revocations in conflict.

The friend above gives nothing new while it is an admin: it could have made those grants itself. If it is removed and its removal not listed, its list falls with it.

To model before building (roles-model): chains of such friends, three removals of one actor, a removal that lists another's removal, timed grants, and two removals of one admin with different lists that turn on dates with no fork shown (notes/studies/joint-promises.md), which this rule may settle too. It changes the walk, so it waits until the keys branch has landed.
