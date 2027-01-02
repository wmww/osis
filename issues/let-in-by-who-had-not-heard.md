# What an honest list or vouch lets in, its writer not having heard
> Summary: A lowering or a vouch written before its writer heard that an actor's keys changed, or that somebody is out, can keep a commit that should not count. It stays for everybody, and no fork shows it. For Tess: is it enough that nodes which can see it tell the admins?
> Priority: normal
> Tags: perm, security, tess-call

Found by core/test/actor-model in the rules of issues/design-pass.md, which keep it. `F` is an actor with the thing `A` behind it.

1. **A lowering's list.** Somebody with replaced admin keys of `F` makes `D` admin of `T`. Olga, an admin of `T` who has not heard that the keys changed, lowers `F` and lists that grant among what stays. `D` is admin for everybody. (`a_list_lets_in_for_good_what_old_keys_made_up`)
2. **A vouch for an author who is in.** Ben, who reads `A`, sees that who wrote a commit as `F` is still in, and vouches for it on `T`. Later a vouch on `A` puts that one out. Ben's vouch stands. (`a_vouch_for_who_is_in_outlives_her_being_in`)

Each told the truth as they knew it, and nobody on `T` can look behind `F`. So no rule on `T` tells these from honest commits.

**Why the first is kept**: a list's word is also what keeps somebody put out of `A` from taking back, by new keys with an early date, all that they ever did as `F`. The commits are the same (core/test/actor-model/README.md, Kept, though tried without).

**What can be done**: any admin of `T` revokes `D`. But `D` can revoke them back, and where neither has heard of the other that is a fork. What is missing is that they are told. A node that holds the list and the new keys can see that the one was written without the other, and say so, with no new rule and nothing on the wire. In the second case only nodes behind `F` can see it.

Turned down: a fork between a list and every succession it does not name. `F` is lowered, so nobody could settle it against the commit, and who was put out could open one at will.

**For Tess**: is telling the admins enough?

## When honest people alone have somebody new asked
`F`'s keys changed, and nobody has spoken yet for a role commit by the old ones. Who comes new to `T`, or was away and hears both at once, is asked whether it stands, until somebody speaks: one behind `F` who had `T`, or an admin who had the commit before the new keys (`a_grant_by_replaced_keys_asks_until_the_actor_or_an_admin_who_had_it_speaks`). It is for good only where none of these is left. Any admin ends it by lowering `F` with a list of what is to stay. How the word of an actor that has left `T` gets there: issues/attack-on-the-rules.md.

**A made-up leave** asks everybody new though `F` answers it, as it strikes the answer, until an admin revokes `F` and grants it again (`a_made_up_leave_asks_everybody_new_though_it_is_answered`). Where `F` is the only admin, nobody can. An answer that ended a leave would silently bring back an actor that did leave.
