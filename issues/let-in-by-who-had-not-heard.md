# What an honest list or vouch let in before its writer had heard stays, unshown
> Summary: A lowering or a vouch written before its writer heard that an actor's keys changed, or that somebody is out, can keep a commit that should not count. It stays for everybody, and no fork shows it. Also: a made-up leave that asks every newcomer.
> Priority: normal
> Tags: perm, security, tess-call

Found by core/test/actor-model in the rules of issues/design-pass.md. The rules are kept as they are, and the model goes on with them.

## Two cases, one cause
1. **A lowering's list.** Who holds replaced admin keys of `F` makes `D` admin of `T`. Olga, an admin of `T` who has not heard of the succession `S`, lowers `F` and lists that grant among what she keeps. `D` is admin for everybody. (`a_list_lets_in_for_good_what_old_keys_made_up`)
2. **A vouch for an author who is in.** Ben reads in `A`, the thing behind `F`, that a commit's inner author is still in, and vouches for the commit on `T`. Later a vouch on `A` puts that author out. Ben's vouch stands on `T`. (`a_vouch_for_who_is_in_outlives_her_being_in`)

Each writer told the truth as they knew it. A commit counts by the role of who speaks for it, not by what they knew, and nodes of `T` cannot look into `A`. So no rule on `T` can tell these from honest commits.

**What can be done about it**: any admin of `T` takes back what was let in, by revoking `D`. What is missing is that they are told.

**Turned down for now**: a fork between what a list names and every succession it does not name. A list and a succession that did not know of each other would then open one among honest people, and nobody could settle it against the commit: `F` is lowered, so it cannot answer.

**Direction**: a node that holds both can see that a list or vouch kept a commit by replaced keys without having heard of `S`. It could tell the admins so, with no new rule and nothing on the wire. That covers the first case; in the second only nodes behind `F` can see it.

## A made-up leave asks every newcomer
Who holds a replaced admin key of `F` signs a self-revoke of `F` on `T`. `F` answers, but a self-revoke strikes the answer, so every newcomer finds `T` pending until an admin revokes `F` and grants it again. Where `F` is the only admin, nobody can. (`a_made_up_leave_asks_everybody_new_though_it_is_answered`)

The other way, an answer that ends the leave, would silently bring back an actor that did leave, where the node answering had not heard of it. A fork that is shown is the better of the two.

## For Tess
Is it enough to tell the admins in the first case, and to leave the rest as it is?
