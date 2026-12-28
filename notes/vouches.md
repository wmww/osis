# Vouches
> Summary: Why nodes vouch for what a revoke's writer had not heard of, who may, what is asked before writing one, what lying gains, how a party ends a fork for everybody, and where each rule is in the code.

Rules: spec/validity.md §1.5, §1.7, §1.8. Why this rule and not others: notes/studies/vouching.md.

**Principle: whoever could do a thing is a witness for it.** A revoke takes what its writer had not received. All that tells an honest act from one made up afterwards is that somebody still in had it before, and only they know. So they say so, in a commit of their own that falls with them.

- **One form**, for content, purges, grants and revokes: a role commit with a list whose one part names the revoke. It is open like any role commit, and shows IDs alone.
- **Who may**: whoever could do the like now, an admin for a grant. A lying witness gains nothing over doing it themselves, but the name on it. A revoked party's vouch falls with it, and two let in by the revoked one cannot hold each other up.
- **A node vouches unasked** for what it received by the revoke's `ts` and before the revoke itself. Receipt is local and cannot be proved. It tries the vouch on a copy of its reading first (`Paths::vouching`) and leaves out every revoke if one would open a fork.
- **Nothing is let go of partway through an input**: what fell to a revoke just heard keeps its body and its entries for peers until this node had its say (`retention::drops`, `Engine::body_facts`). An entry gone may not be made again while a rotation is due, and nobody would be served what the vouch keeps.
- **No second vouch** where one stands. If a voucher is revoked by somebody who had not heard, another who had the act vouches in turn.
- **Nobody undoes their own revoke**: a node vouches against no lowering of a grant its own path rests on. One who keeps a role by another path does vouch for what they had written.
- **What no one still in had** falls, and nobody restores it: a grant is given anew, an edit written again.

## Giving way
A leave dated before one's own revoke strikes it, and the other's revoke strikes the leave: no side can hold the revoke, so it falls at every node (`Engine::give_way`, by `choose_side`). It is the one commit a node dates below what it holds. It is tried on a copy of the reading first, and not written where the revoke would not fall: the choice is then the node's own, as any.
- **Three who each revoked both others**: no leave settles that, nor two or three (tried in osis-perm). An admin outside the fork ends it, or each user chooses.
- **A revoke made the very moment its writer was let in, or had let the other in**: no date fits between.
- **Another node of the account chooses**: the revoke is not its own, so its choice is local.

## Known corners
issues/a-vouch-dated-back-settles-a-fork.md, issues/vouches-open-forks-unasked.md, issues/what-a-revoke-leaves-out-comes-back.md, issues/revoke-undoes-grants-on-things-not-synced.md (a making that falls).
