# What an honest list or vouch let in before its writer had heard stays, unshown
> Summary: A lowering or a vouch written before its writer heard that an actor's keys changed, or that somebody is out, can keep a commit that should not count. It stays for everybody, and no fork shows it. Also: when who comes new to a thing is asked what stands, who settles it, and for how long.
> Priority: normal
> Tags: perm, security, tess-call

Found by core/test/actor-model in the rules of issues/design-pass.md. The rules are kept as they are, and the model goes on with them.

## Two cases, one cause
1. **A lowering's list.** Who holds replaced admin keys of `F` makes `D` admin of `T`. Olga, an admin of `T` who has not heard of the succession `S`, lowers `F` and lists that grant among what she keeps. `D` is admin for everybody. (`a_list_lets_in_for_good_what_old_keys_made_up`) Whoever holds the old keys can have her node do it unasked, by a made-up leave: issues/attack-on-the-rules.md, 1.
2. **A vouch for an author who is in.** Ben reads in `A`, the thing behind `F`, that a commit's inner author is still in, and vouches for the commit on `T`. Later a vouch on `A` puts that author out. Ben's vouch stands on `T`. (`a_vouch_for_who_is_in_outlives_her_being_in`)

Each writer told the truth as they knew it. A commit counts by the role of who speaks for it, not by what they knew, and nodes of `T` cannot look into `A`. So no rule on `T` can tell these from honest commits.

**What can be done about it**: any admin of `T` takes back what was let in, by revoking `D`. But `D` is an admin too and can revoke them back, and where neither has heard of the other that is a fork. What is missing is that they are told.

**Turned down**: a fork between what a list names and every succession it does not name. Nobody could settle it against the commit: `F` is lowered, so it cannot answer. And who was put out could open one at will.

**Direction**: a node that holds both can see that a list or vouch kept a commit by replaced keys without having heard of `S`. It could tell the admins so, with no new rule and nothing on the wire. That covers the first case; in the second only nodes behind `F` can see it.

**What lets in the first is kept on purpose**: the word of a list is also what keeps somebody who was put out from taking back, by a succession with an early date, all that they ever granted and wrote. The commits are the same (core/test/actor-model/README.md, Kept, though tried without).

## When who comes new is asked
`F`'s keys changed, and a role commit by the old ones has nobody who spoke for it. Who was away and hears of both at once is in the place of a newcomer. An existing member who had the commit before the new keys is never asked.

- **Who ends it, unasked**: somebody behind `F` who had `T` and knows the commit to be `F`'s, whether `F` has a role on `T` or not; or an admin who had the commit before the new keys, and whose own role is not in question. It is asked until the first of these hears of the new keys (`a_grant_by_replaced_keys_asks_until_the_actor_or_an_admin_who_had_it_speaks`).
- **For good** only where none of these is left: nobody behind `F` who had `T` comes back, or nobody of them had the commit in time and who wrote it is out.
- So a leave, or a founder put out by whom it let in, leaves no question behind (`an_honest_leave_asks_nobody`, `who_is_let_in_by_one_who_lowered_who_let_them_in_is_not_asked`).
- **An admin can always end it**: lowering `F` by a list with what is to stay.

**A made-up leave**: who holds a replaced admin key of `F` signs a self-revoke of `F` on `T`. `F` answers, but the self-revoke strikes the answer, so every newcomer finds `T` pending until an admin revokes `F` and grants it again (`a_made_up_leave_asks_everybody_new_though_it_is_answered`). That settles all that old keys make up later too. Where `F` is the only admin, nobody can.

The other way, an answer that ends the leave, would silently bring back an actor that did leave, where the node answering had not heard of it. A fork that is shown is the better of the two.

## For Tess
Is it enough to tell the admins in the two cases above, and to leave the rest as it is?
