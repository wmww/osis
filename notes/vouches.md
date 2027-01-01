# Vouches
> Summary: Why nodes speak for what a revoke's writer had not heard of, and for what was signed with keys since replaced; who may, what is asked before writing a word, answers, what lying gains, how a party ends a fork for everybody.

Rules: spec/validity.md §1.7, §1.8; spec/actors.md §5. Why this rule and not others: notes/studies/vouching.md, notes/studies/succession-rules.md. Code: osis-perm `vouch.rs` says what is owed, the engine's `flows/vouches.rs` writes it (notes/engine-roles.md, Writing).

**Principle: whoever could do a thing is a witness for it.** A revoke takes what its writer had not received, and a succession what the replaced keys had signed. All that tells an honest act from one made up afterwards is that somebody still in had it before, or knows who wrote it. So they say so, in a commit of their own that falls with them.

- **One form**, for content, purges, grants, revokes and vouches: a role commit that names commits and what it speaks against. It shows IDs alone.
- **Who may**: whoever could do the like now, an admin for a grant; against a succession the actor itself too. A lying witness gains nothing over doing it themselves, but the name on it. A revoked party's word falls with it, and two let in by the revoked one cannot hold each other up. **Not so for what is named ahead**: a word for what nobody was shown lets a revoked admin back in (issues/simplify-successions.md, 1).
- **A node speaks unasked** (`Perm::owed`): for what it received in time, and behind an actor for what somebody still in wrote, whenever it came. Receipt is local and cannot be proved. Words against a lowering are tried on a copy of the reading first, and left out for every revoke if one would open a fork.
- **That who wrote a commit is in is said only as its own author**: a node that is two actors would else show outsiders that these have somebody in common.
- **Not for what it counts by its side alone**: where a revoke rests on what a succession takes by its date, two stories look alike to a node (notes/perm.md, Two stories). A word would settle it for everybody by who heard what first.
- **For a succession too**, against a revoke of its actor by one who had not heard of it. Without it what the succession's date took turns good once its actor is out.
- **Not against what takes the vouch's own keys**: it would need a word itself, and so on without end. Nor, for who wrote it alone, for what is signed only with keys of an end the node does not come to: each side would speak for the other's words.
- **Nothing is let go of partway through an input**: what fell to a revoke just heard keeps its body and its entries for peers until this node had its say. An entry gone may not be made again while a rotation is due, and nobody would be served what the vouch keeps.
- **No second vouch** where one stands. If a voucher is revoked by somebody who had not heard, another who had the act vouches in turn.
- **Nobody undoes their own revoke**: a node vouches against no lowering of the grant its vouch rests on.
- **What no one still in had** falls, and nobody restores it: a grant is given anew, an edit written again.

## Answers
Once a word against a succession stands on a thing, by the actor or an admin there, nothing counts there any more by having come in time alone (spec/actors.md §5.3; for each level by itself). Else whoever had a commit that nobody may speak for would count it for good, and read otherwise than all others. So:
- An admin who meets a hidden role commit that it has nothing to say for answers by a vouch that names nothing.
- What is owed is worked out as if nobody had answered (`Perm::heeding_no_answer`): an answer stops what counts without a word, never the saying of one.
- An answer is a taking: one that rests on what it takes falls, or is a fork.

What this leaves open: issues/kept-where-had-in-time-alone.md.

## Giving way
**In a fork of grants**: a party leaves, by a list that lacks its own revoke in the fork. No side can then hold that revoke, so it falls at every node. It is tried on a copy of the reading first, and not written where the revoke would not fall: the choice is then the node's own, as any.
- **Three who each revoked both others**: one leave does not settle that. An admin outside the fork ends it, or each user chooses.
- **Who can**: any node that holds the admin key of the actor whose revoke it is (read in `Engine::give_way`, not run with two nodes). On an account each node is an actor of its own, so the choice of another of its nodes is local.

**In a fork of keys** (spec/actors.md §8, Handing over): who made a set and is out signs it over to the keys of those still in. Without it an outsider that had the set first takes nothing from anybody in until its user chooses.

## Known corners
- **Who had it reads on, who comes later does not**, where nobody who had it in time may speak any more and nobody answers. Counted in `core/perm/tests/it/honest.rs`.
- issues/a-vouch-dated-back-settles-a-fork.md, issues/vouches-open-forks-unasked.md.
