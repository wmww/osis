# Revoking an actor undoes the grants it made on things the revoker does not sync
> Summary: A revoke keeps only the grants and revokes its writer had received. On a thing the revoker does not sync that is none, so everything the revoked actor did to the roles there falls, however old: those it granted lose their role and their writes, and those it revoked are back. A making of an actor falls the same way, and its later revokes are then told to nobody.
> Priority: critical
> Tags: perm, spec, security, tess-call

Grants and revokes: roles-model `a_removal_far_away_keeps_what_an_admin_of_the_thing_signs` shows it and the direction. The making is read, not run.

## What happens
Org has admin on a thing D. Alice syncs Org and not D. Bob, by his admin on Org, grants Dave write on D and revokes Mallory from D. Dave writes for months, and all who sync D have everything. Then Alice revokes Bob from Org.

Her revoke's list (§1.7) names what she had received resting on Bob's grant, so nothing on D. Once it reaches D's nodes:
- **Bob's content on D** stays: D's other writers write addenda for it (§2.4).
- **Bob's grant to Dave** falls (§1.4): nothing vouches for a role write.
- **Dave's writes** fall with it. Addenda speak only against a cut of the write's own path (§2.3), and Alice's revoke is on Bob's. A new grant to Dave brings back only what he wrote after it (§2.5).
- **Bob's revoke of Mallory** falls, so she has her role again, and the next writer seals the read key to her.

Nobody is hostile. Syncing first does not help, as Alice never syncs D, and nothing can tell her that Org has a role on it. The same goes for an account that revokes an old node of its own. notes/revoking.md knows the loss only for role writes made shortly before a revoke.

## The making of an actor falls too
Yan, an admin of M, makes M an actor, and T grants M a role. Xia, offline, revokes Yan from M, with a list that lacks the making. The making falls, so M never was an actor and has no permissions unit (spec/sync-judgement.md §2 Permissions units). Nobody serves it: Bob, who holds T and not M, never hears that Yan was revoked. He goes on serving Yan what M reads and taking his writes, though other nodes hold both M and T. The same for Zed, whom Xia revokes from M later. It ends once M is made an actor again.

It stops honest admins too. Whoever does not hold M takes no role commit of T signed through it, the hop on M being shown nowhere (spec/sync-store.md §3). An admin of T that had not heard and names such a commit in the basis of its own revoke has that one, and all it writes after, pend there until then. An admin about to be revoked can bring this about on purpose, with a second key to cut the making. Read, not run.

A unit that holds M's role commits up to the revoke that cut the making is no answer. It tells Bob of Yan and never of Zed, who comes after. Letting in what comes after fails another way: where M was private all along and Yan, once revoked, dates a making back, M's commits are the same ones, and it would open the grants made since. Holding that M has no role on anything until made an actor again would cut everyone with a role on it, and what M minted, off their things because two admins were out of touch.

## The rule is not vision's
vision/permissions.md (Revocation) keeps what the remaining writers had synced, and makes no exception for grants and revokes.

The reason for the exception (notes/revoking.md, Nothing vouches for a role write): a revoked admin and a revoked friend could vouch for each other's backdated role writes, and no node can tell that from an honest vouch. roles-model `a_removal_the_remover_did_not_hold_is_undone` holds the two worlds.

## Direction
notes/studies/vouching.md: an admin of the thing who had the act before the revoke vouches for it, unasked, and it then stands on that admin's word. Modelled, a making included; not built.

What no other admin had falls, as no rule can tell it from one made up later. An admin may restore it by hand, and is told (issues/revoke-result.md).

For Tess: what a thing is on others' things while its making has fallen and nobody has vouched for it (the study, For Tess). spec/permissions.md §1.5 keeps its roles; the study advises that it has none until an admin of it vouches. That covers Eve too: she acts on T through her thing P, whose making is then cut on P. issues/addenda-gaps.md asks the same as this issue for purges.
