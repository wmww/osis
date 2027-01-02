# What an attack on the rules of counting left open
> Summary: The attack on the rules of issues/design-pass.md found three faults of structure and gaps in the wording. The model has them settled by rules written out anew. What is left: an answer falls with what it should end, a pass that a hostile peer calls complete, and two questions for Tess.
> Priority: critical
> Tags: perm, security, spec, tess-call

The rules as they are now, what each costs, and which went: core/test/actor-model/README.md, The rules. The stories of the attack: its `tests/attack.rs`. Keys between nested actors: issues/keys-between-nested-actors.md.

## What was settled, provisionally
- **A. An actor's word for its own commits takes no role**; what it ends does. Who hands a thing over, leaves, or is lowered by whom it let in, and changes keys later, leaves no fork, as long as somebody behind it had the thing and remembers what it signed there. Blind stores stop serving it again.
- **B. A grant is to the keys that its writer went by.** One act of an admin, to put an actor out and let it in anew, ends what old keys make up, now and later. That alone was not enough: who holds an old key made a rival of the new ones and signed the next leave by that. So it says also which of several ends are the actor's on that thing.
- **C. Each act of a fork is asked by itself**, and what may stand is worked out with no bound.
- **The wording**: a side begins with a role, after a complete pass; a store serves all ends; an admin closes who left; who makes a succession goes by its own order; history comes by an admin's grant, since the actor last had no role.

## What is left
1. **An answer falls with what it should end** (`an_answer_falls_with_what_puts_its_actor_out`). By F's old keys Mallory makes Dan an admin, and he puts F out, naming that, dated before the keys changed. The answer rests on F's role, so the two are a fork, and newcomers are asked though F answered. An admin whom Dan did not put out ends it by putting both out and letting F in anew (`an_admin_that_is_not_put_out_too_ends_it`). Where Dan puts out every admin, nobody does. No rule can tell it from F put out honestly (notes/convergence-design.md, What cannot all hold).
2. **A complete pass is as the peer says.** Who starts with a hostile peer begins on what that one shows, and the rest then comes late. An admin's grant that names the actor's keys bounds it: who has a role by it holds these keys.
3. **An admin who has heard only of a rival's keys lets in the rival**, for everybody (`who_is_let_in_by_a_rivals_keys_is_who_holds_these`). Before, only who had heard the rival first went by it. It is shown as a fork of keys once the honest ones come, and an admin mends it by one act.
4. **Joiners by a link**: a deputized grant gives no history. So who comes in by a link has none of their own. They hold the link's key, which may open what the link was given (argued, not modelled). Another rule that passes the same stories: an admin's grant decides, and where no admin has granted the actor anything since it last had no role, a deputized one's does.

## For Tess
1. May an actor that is out still say which commits were its own (A)? The design now says yes.
2. Is it enough that 1 ends by an admin's act, and not at all where every admin was put out?
