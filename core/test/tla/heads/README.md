# Heads without steps (TLA+)
> Summary: TLC model of a unit's head as its thing's current write epochs, moved by each valid rotation commit, a writer's included, with no admin-issued step (notes/write-authority.md §2): a writer's lowering of x, x's junk key and forgeries, concurrent writers; a store takes a stamp only under a current epoch covering every lowering it holds. Design passes; today's admin-step rule and three weakened rules fail.

Files: `Heads.tla`, one `.cfg` per instance. Run: `../run.sh heads` (about 12 s at one worker). With junk and forgery beside two writers the search passes a million states without finishing.

## What is modelled
- Write epochs only. Epoch 1 is the admin's; the admin never acts again (offline throughout).
- Honest writers rotate (bounded) and rotate fairly while a current epoch is one they hold no secret of or that does not cover a lowering they hold. w1 lowers x with a write rotation (one commit). A rotation supersedes every epoch its writer counts and boxes the writers it knows.
- x: before its lowering a writer that may rotate with a junk key (secret boxed to nobody else); after it, forges rotations. Its writes are invalid where the lowering is held, but those w1 held (frontier).
- The store s takes role writes from anyone on their own signature, judges them as writers do, and takes a stamp iff its epoch is accepted (below).

## Properties
- `NoStale`: s, holding the lowering, takes no stamp of x.
- `HeadFn`: honest nodes holding the same role writes count the same current epochs.
- `Follow`: eventually s counts what every writer counts and accepts an epoch each writer holds, the admin never acting.

## Results
| cfg | rule | result |
|---|---|---|
| H_epoch | design; w1, 1 rotation, x junk and forgery | pass, 468 |
| H_fork | design; w1, w2, 2 rotations | pass, 6,691 |
| HC_step | today: only admin steps move the head | fails `NoStale`: x stamps under epoch 1 after its lowering |
| HC_placed | stamps under any valid epoch | fails `NoStale` |
| HC_noroster | rotations counted unjudged | fails `NoStale`: x's forgery is current |
| HC_nocover | any current epoch, covering or not | fails `NoStale`: w2's rotation concurrent with the lowering boxed x |

## Not modelled
Sync epochs (opens, Stops), deletes (one key with stamps), head moving back on a lost recording write beyond x's invalidation, several stores, derived epochs.
