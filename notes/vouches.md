# Vouches
> Summary: Why nodes speak for what a revoke's writer had not heard of, and for what was signed with keys since replaced; who may, what is asked before writing a word, what lying gains, how a party ends a fork for everybody, and where each rule is in the code.

Rules: spec/validity.md §1.5, §1.7, §1.8; spec/actors.md §5. Why this rule and not others: notes/studies/vouching.md, notes/studies/actor-keys.md.

**Principle: whoever could do a thing is a witness for it.** A revoke takes what its writer had not received, and a succession what the replaced keys had signed. All that tells an honest act from one made up afterwards is that somebody still in had it before, or knows who wrote it. So they say so, in a commit of their own that falls with them.

- **One form**, for content, purges, grants, revokes and vouches: a role commit that names commits and what it speaks against. It shows IDs alone.
- **Who may**: whoever could do the like now, an admin for a grant; against a succession the actor itself too. A lying witness gains nothing over doing it themselves, but the name on it. A revoked party's word falls with it, and two let in by the revoked one cannot hold each other up.
- **A node speaks unasked** (`Perm::owed`): for what it received in time, and behind an actor for what somebody still in wrote, whenever it came. Receipt is local and cannot be proved. Words against a lowering are tried on a copy of the reading first, and left out for every revoke if one would open a fork.
- **That who wrote a commit is in is said only as its own author**: a node that is two actors would else show outsiders that these have somebody in common.
- **Not for what it counts by its side alone**: where a revoke rests on what a succession takes by its date, two stories look alike to a node (notes/perm.md, Two stories). A word would settle it for everybody by who heard what first.
- **For a succession too**, against a revoke of its actor by one who had not heard of it. Without it what the succession's date took turns good once its actor is out.
- **Not against what takes the vouch's own keys**: it would need a word itself, and so on without end. Beside a rival that nobody has merged only what came before it is spoken for, for the same reason.
- **Nothing is let go of partway through an input**: what fell to a revoke just heard keeps its body and its entries for peers until this node had its say. An entry gone may not be made again while a rotation is due, and nobody would be served what the vouch keeps.
- **No second vouch** where one stands. If a voucher is revoked by somebody who had not heard, another who had the act vouches in turn.
- **Nobody undoes their own revoke**: a node vouches against no lowering of the grant its vouch rests on.
- **What no one still in had** falls, and nobody restores it: a grant is given anew, an edit written again.

## Giving way
**In a fork of grants**: a leave dated before one's own revoke strikes it, and the other's revoke strikes the leave: no side can hold the revoke, so it falls at every node. It is the one commit a node dates below what it holds. It is tried on a copy of the reading first, and not written where the revoke would not fall: the choice is then the node's own, as any.
- **Three who each revoked both others**: no leave settles that, nor two or three. An admin outside the fork ends it, or each user chooses.
- **A revoke made the very moment its writer was let in, or had let the other in**: no date fits between.
- **Another node of the account chooses**: the revoke is not its own, so its choice is local.

**In a fork of keys** (spec/actors.md §8): who made a set and is out signs it over to the keys of those still in. Without it an outsider that had the set first takes nothing from anybody in until its user chooses.

## Known corners
- **Who had it reads on, who comes later does not**, where nobody who had it in time may speak any more. Counted in `core/perm/tests/it/honest.rs`.
- issues/a-vouch-dated-back-settles-a-fork.md, issues/vouches-open-forks-unasked.md, issues/what-a-revoke-leaves-out-comes-back.md.
