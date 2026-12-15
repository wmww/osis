# Sync: deposits, stranded reports, redeems
> Summary: osis-sync's deposits (why a non-writer's entries wait for a writer, clearing, promotion, what a deposit-key holder can do), and traps of the stranded and redeem modules.

Spec: spec/sync-deposits.md. Rules, work and bounds: the module docs of core/sync/src/deposits/, stranded.rs and redeem.rs.

**Principle**: a deposit is the one way a non-writer adds an entry: unstamped, within one budget per unit, readable at once by other readers, stamped once by a writer that judged its author's role.

## Deposits
- **What readers deposit**: copies of certificates, a may-grant grant, a self-removal, an added history box, and content that the source lost.
- A reader also deposits an entry whose stamp the source's head no longer verifies. With no writer about that is the only way back. Taking old stamps instead would let a removed writer fill the unit.
- **The budget is local policy.** Deposits cannot be linked to a depositor, so there is no limit per reader. A store serving many readers of one thing should raise it.

## Clearing
Any writer clears past a bound, oldest first, whatever it is. There is no verdict of "junk": a blob under a key this node lacks yet looks the same. The cost: an honest deposit still pending may go and is then made again. Letting deposits age out was rejected: no age is right.

## Promotion
- Once per delta, by a writer checking the author's role, not the depositor's. Every duplicate stamped would be kept for good.
- Certificate copies are never promoted. A writer logs its own, and the deposited ones are cleared.
- A forged blob of a real commit can take the place of the genuine deposit until a writer that can open the forged section promotes the right one.

## What a deposit-key holder can do
A violation of the strict model (spec/sync.md §2 Unread data). The deposit key derives from the sync secret, so a removed holder has it until the rotation reaches a store. Such a party can fill the budget while no writer is online, and flood without pause, as no rate limit is built. Past the bound, real deposits go with the junk.

## Delivery
- Nothing is sent in a set order: a receiver joins the rest of a role commit as it comes. So it may see a grant before its boxes.
- **A copy is never judged by its author's present standing.** That moves after the copy was made, and copies of a settled grant would be deleted for good.

## Stranded and redeem
- A Stranded report is answered by a re-seal at the end of the next complete pass, only for a current holder, and once per key.
- Links being redeemed and the dial hints of joined ones are durable, and shredded, as they hold the link's secret.

Not built: clearing at stores (issues/sync-unbuilt.md).
