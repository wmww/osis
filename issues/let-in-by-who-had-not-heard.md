# What an honest list or vouch let in before its writer had heard stays, unshown
> Summary: A lowering or a vouch written before its writer heard that an actor's keys changed, or that somebody is out, can keep a commit that should not count. It stays for everybody, and no fork shows it. Also: when who comes new to a thing is asked to pick a side though everybody was honest, who settles it, and for how long.
> Priority: normal
> Tags: perm, security, tess-call

Found by core/test/actor-model in the rules of issues/design-pass.md. The rules are kept as they are, and the model goes on with them.

## Two cases, one cause
1. **A lowering's list.** Who holds replaced admin keys of `F` makes `D` admin of `T`. Olga, an admin of `T` who has not heard of the succession `S`, lowers `F` and lists that grant among what she keeps. `D` is admin for everybody. (`a_list_lets_in_for_good_what_old_keys_made_up`)
2. **A vouch for an author who is in.** Ben reads in `A`, the thing behind `F`, that a commit's inner author is still in, and vouches for the commit on `T`. Later a vouch on `A` puts that author out. Ben's vouch stands on `T`. (`a_vouch_for_who_is_in_outlives_her_being_in`)

Each writer told the truth as they knew it. A commit counts by the role of who speaks for it, not by what they knew, and nodes of `T` cannot look into `A`. So no rule on `T` can tell these from honest commits.

**What can be done about it**: any admin of `T` takes back what was let in, by revoking `D`. But `D` is an admin too and can revoke them back, and where neither has heard of the other that is a fork. What is missing is that they are told.

**Turned down for now**: a fork between what a list names and every succession it does not name. A list and a succession that did not know of each other would then open one among honest people, and nobody could settle it against the commit: `F` is lowered, so it cannot answer.

**Direction**: a node that holds both can see that a list or vouch kept a commit by replaced keys without having heard of `S`. It could tell the admins so, with no new rule and nothing on the wire. That covers the first case; in the second only nodes behind `F` can see it.

## When who comes new is asked
Honest people alone lead to it in the three cases below, each a story in the model. Each has a hostile twin of the same commits, which is why no rule can tell. In all of them `F`'s keys changed, and a role commit by the old ones has nobody who spoke for it. Who was away and hears of both at once is in the place of a newcomer. An existing member who had the commit before the new keys is never asked.

| what is in question | who settles it, unasked | how long it is asked |
|---|---|---|
| **A grant or revoke by `F`** (`a_grant_by_replaced_keys_asks_until_the_actor_or_an_admin_who_had_it_speaks`) | a node of `F`'s that had `T` before; or any other admin who had the commit before the new keys | until the first of these hears of the new keys. For good if none is left |
| **`F` left `T`**, and its keys changed later (`an_honest_leave_asks_for_good_where_no_admin_had_it_in_time`) | another admin who had the leave before the new keys. Never `F`: it has no role to speak by | until that admin hears of the new keys. **For good** where every other admin hears of both at once, or there is none |
| **Olga, let in by `F`, lowers `F`** without having heard of its new keys and its answer (`who_is_let_in_by_one_who_lowered_who_let_them_in_is_asked_where_all_rests_on_that`) | an admin whose own role does not rest on `F`'s grants, and who had `F`'s grant of Olga in time. Never Olga, nor whoever else `F` let in | until that admin hears of the new keys. **For good** where all roles come from `F`, as where it minted `T` |

- **`F` being the only admin is not needed** for any of them. What counts is whether some admin whose ground is not itself in question had the commit in time. One is enough.
- **An admin can always end it by an act of their own**: lowering `F`, by a list with what is to stay, settles a leave and whatever else of `F`'s is open for everybody. Nobody tells them to.
- So the first is a matter of who is online. The second is the one that matters: whoever leaves a thing and later changes keys, for any reason at all, leaves the question behind, unless another admin was up in between.

**A made-up leave** is the hostile twin of the second. Who holds a replaced admin key of `F` signs a self-revoke of `F` on `T`. `F` answers, but the self-revoke strikes the answer, so every newcomer finds `T` pending until an admin revokes `F` and grants it again. That settles this leave and not the next one made up (issues/attack-on-the-rules.md, B). Where `F` is the only admin, nobody can. (`a_made_up_leave_asks_everybody_new_though_it_is_answered`)

The other way, an answer that ends the leave, would silently bring back an actor that did leave, where the node answering had not heard of it. A fork that is shown is the better of the two.

**Directions, not tried**, for the second: a node that leaves `T` stays until another admin has vouched for its leave, where there is one; or who changes `F`'s keys knows of its leaves and has them vouched for first.

## For Tess
1. Is it enough to tell the admins in the first of the two cases, and to leave the rest as it is?
2. Is it bearable that newcomers are asked for good after an honest leave, where no other admin was up before the next change of keys?
