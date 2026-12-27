# Removing an actor undoes the grants it made on things the remover does not sync
> Summary: A removal keeps only the grants and removals its writer had received. On a thing the remover does not sync that is none, so everything the removed actor did to the roles there falls, however old: those it granted lose their role and their writes, and those it removed are back. A making of an actor falls the same way, and its later removals are then told to nobody.
> Priority: critical
> Tags: perm, spec, security, tess-call

Grants and removals: roles-model `a_removal_far_away_keeps_what_an_admin_of_the_thing_signs` shows it and the direction. The making is read, not run.

## What happens
Org has admin on a thing D. Alice syncs Org and not D. Bob, by his admin on Org, grants Dave write on D and removes Mallory from D. Dave writes for months, and all who sync D have everything. Then Alice removes Bob from Org.

Her removal's list (§1.7) names what she had received resting on Bob's grant, so nothing on D. Once it reaches D's nodes:
- **Bob's content on D** stays: D's other writers write addenda for it (§2.4).
- **Bob's grant to Dave** falls (§1.4): nothing vouches for a role write.
- **Dave's writes** fall with it. Addenda speak only against a cut of the write's own path (§2.3), and Alice's removal is on Bob's. A new grant to Dave brings back only what he wrote after it (§2.5).
- **Bob's removal of Mallory** falls, so she has her role again, and the next writer seals the read key to her.

Nobody is hostile. Syncing first does not help, as Alice never syncs D, and nothing can tell her that Org has a role on it. The same goes for an account that removes an old node of its own. notes/removal.md knows the loss only for role writes made shortly before a removal.

## The making of an actor falls too
Yan, an admin of M, makes M an actor, and T grants M a role. Xia, offline, removes Yan from M, with a list that lacks the making. The making falls, so M never was an actor and has no permissions unit (spec/sync-judgement.md §2 Permissions units). Nobody serves it: Bob, who holds T and not M, never hears that Yan was removed. He goes on serving Yan what M reads and taking his writes, though other nodes hold both M and T. The same for Zed, whom Xia removes from M later. It ends once M is made an actor again.

It stops honest admins too. Whoever does not hold M takes no role commit of T signed through it, the hop inside M being shown nowhere (spec/sync-store.md §3). An admin of T that had not heard and names such a commit in the basis of its own removal has that one, and all it writes after, pend there until then. An admin about to be removed can bring this about on purpose, with a second key to cut the making. Read, not run.

A unit that holds M's role commits up to the removal that cut the making is no answer. It tells Bob of Yan and never of Zed, who comes after. Letting in what comes after fails another way: where M was private all along and Yan, once removed, dates a making back, M's commits are the same ones, and it would open the grants made since. Holding that M has no role on anything until made an actor again would cut a whole team, and what M minted, off their things because two admins were out of touch.

## The rule is not vision's
vision/permissions.md (Revocation) keeps what the remaining writers had synced, and makes no exception for grants and removals.

The reason for the exception (notes/removal.md, Nothing vouches for a role write): a removed admin and a removed friend could vouch for each other's backdated role writes, and no node can tell that from an honest vouch. roles-model `a_removal_the_remover_did_not_hold_is_undone` holds the two worlds.

## Direction
notes/studies/vouching.md: an admin of the thing who had the act before the removal vouches for it, unasked, and it then stands on that admin's word. Modelled, a making included; not built.

What no other admin had falls, as no rule can tell it from one made up later. An admin may restore it by hand, and is told (issues/removal-result.md).

For Tess: what a thing is on others' things while its making has fallen and nobody has vouched for it (the study, For Tess). spec/permissions.md §1.5 keeps its roles; the study advises that it has none until an admin of it vouches. That covers Eve too: she acts on T through her thing P, whose making is then cut inside P. issues/addenda-gaps.md asks the same as this issue for purges.
