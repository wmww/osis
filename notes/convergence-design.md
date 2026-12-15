# Convergence: one principle for judging again
> Summary: Why nodes come to hold alike: every refusal is a verdict judged again when an input moves, against a row for every entry a source shows. What Convergence promises, when a drop is final, what rows and positions must remember, how an ended holder learns what ends it, costs, models.

## The principle
**What a node holds of a unit is a function of what it holds and what its sources show now.** Every refusal (an entry declined, a body dropped, a section left sealed, a stamp refused) is a verdict, never an event. When an input moves it is judged again, against every entry a source still shows. So a refusal is final only while its inputs stand, and data is gone only when no honest node in reach shows it.

It rests on five things:
1. **What to take is a function of the held set**: commits, trust set, node closure, secrets, clock. A covered drop keeps the date it was judged by, so a setting heard late is an input like any other.
2. **Holders show what they hold.** A store keeps every stamped entry and never deletes for invalidity.
3. **Inputs first.** A node deletes or logs again at a source only after judging every entry that source shows and it wants (spec/sync-judgement.md §4). And any move of a holder's inputs is a reason to log again (§5). Each half alone fails in the model.
4. **A row for every entry shown**, taken or not, while the source shows it. A row not kept is an input the node would have to guess when to ask for again.
5. **Every verdict is judged again** by the memo system (notes/engine-verdicts.md).

A drop whose reason cannot be checked again without the body (a stripped cover, a fallen purge) counts the body as missing. It is fetched and judged before anything reads it. One that no source and no reader answers within a complete pass is forgotten as never received.

## What Convergence promises
- **Who**: honest nodes holding a unit, linked by a chain of honest nodes holding it, stores included. No pair needs to meet.
- **What**: each comes to hold what its role entitles it to, of everything any node of the chain holds and judges wanted.
- **When**: once no new commit is written and every link has synced since. Where only a writer can make data reachable, once a writer has synced.
- **Allowed loss**: what no honest node in reach shows is gone at every node alike.

## Drops
- Expiry is final everywhere. Every other drop is final while its inputs stand, and in effect once nobody shows the body. No marker records that.
- A purge is exactly as final as its author's role at the time. When it falls, the body comes back from any holder.
- Purge on replace reclaims storage, so it may come back (notes/deletion.md).

## Incarnations
A stored position counts only against the incarnation it was taken under: of the peer record, of the source's log, and of the class the node syncs the unit as. A restored store, a source that dropped a unit and kept it again, or a stub turning reader makes a new one, and the unit is then read from the start: the node cannot judge again what it will never be shown again. A plain restart forces nothing.

## Routes
A holder whose grant or credential ended must stop and converge. What it needs is the signed writes that decide its grant, or the rotation superseding its epoch, with their evidence. Its own walk over them decides; no node's word counts.
- **Served** (spec/sync-opens.md §6): a member told outdated is still served the rotations superseding its epoch and the certificate blobs they need. It is told again whenever that set grows.

### Readable excerpts
A write that decides a holder's grant may lie under an epoch the holder never had. So where a role commit's body is wrapped under an epoch its certificate epoch does not reach, its grant-class parts also go out as a copy at the certificate epoch (`Engine::readable_excerpt`). That epoch is one the holder had. Copying at the newest epoch boxed to the holder fails for the winner of a race.
- Cost to privacy: everyone who held that epoch, however long gone, opens those parts (issues/roster-shown-past-promise.md).

## Forks
A part excluded by a fork side is pending, never invalid, so its entries and rows stay and a change of side brings it back with nothing pulled anew. A store has no side and judges by every side, so the chain of honest holders runs across a fork (notes/forks-principle.md).

## Costs
- A row per entry shown and not held, gone when the source stops showing it. Nothing bounds a source that lists made-up IDs (issues/resource-limits.md).
- Every role commit brought is held whole, whatever it gives: it may count later.
- Lost rows cost one pull from the start.

## What is open
Faces still diverging: issues/diverged-while-held.md, issues/covered-drop-final.md, issues/sync-unbuilt.md.

## Models
Retired but for `Unjudged` (notes/testing.md, Retired models): `Converge` (rows and judging again, against the old final refusals, each of which diverges), `Incarnation`, `Routes`, and `Unjudged` (notes/pending.md). Not modelled: several bodies or stores, asks by ID, forks.
