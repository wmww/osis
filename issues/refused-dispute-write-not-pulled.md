# A role commit refused past the budget is not pulled again when it would become a dispute
> Summary: Past its bringers' budgets a node forgets another's role commit giving nothing and pulls it again once `Engine::role_moves` moves on its things (a role, a role commit coming to give or ceasing to, a side). A lowering forgotten so can later become a dispute's contested write (R), which gives (`Sides::names`), through arrivals that move none of those at a node lacking R: the node never pulls it back, so it reads and lists other disputes than a node holding the same commits it was sent. `disputes::refused_role_commits_come_back_large` fails at 5 of 400 seeds at full size.
> Priority: normal
> Tags: engine, sync, tests

## Traced (checked)
`OSIS_ORDERS_START=64 OSIS_ORDERS_SEEDS=1 cargo test -p osis-engine --test it -- --ignored --exact disputes::refused_role_commits_come_back_large` (also 59, 185, 260, 336, in `OSIS_FULL=1`'s range): disputes.rs "gives at reader 4; reader 3 holds other parts of it". The one commit reader 3 lacks is a lowering that is the R of a dispute at reader 4. Reader 3 forgot it while it gave nothing; the commits that later made it a dispute moved no role or giving there, since without R the dispute does not exist. At 59, 185, 260 and 336 reader 3 does not keep R even once every commit is sent again: whether R is kept rests on whether its dispute was told here (`Sides::told`), which a node forgetting R and taking it again does not reach as one holding it throughout (cause guessed).

Without forgetting, every arrival order reads alike (`disputes::orders_read_alike_large`, 400 seeds): the gap is only past the budget.

## Direction
Whether a lowering is a dispute is a function of the held commits with it added (spec/validity.md §5.3): no cheap trigger at a node lacking it is known. Options: keep a dispute candidate's header and judge disputes over headers; or accept that a node past its budget may miss a dispute until a source or a role move brings R back. Likewise unchecked: a valid keyset naming a lowering forgotten on a thing above the keyset's (its giving moves the stamps at and below its own thing only). Ties to the flood question (issues/dispute-writes-kept-uncharged.md) and to dispute told-ness following arrival order (issues/order-plain-fails-on-main.md, PartsAway).
