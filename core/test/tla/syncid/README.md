# Steps under the tid (TLA+)
> Summary: TLC model of a thing's steps under its tid (spec/sync-ids.md §2, issues/sync-id-is-tid.md): no genesis, unsigned steps counted by the admin write recording them, every holder (stores included) judging them over the role entries it holds, the clock-free head rule, due steps, head reverts, concurrent promotions, a hostile fellow holder, a removed admin and its counter-removal, a history-less grantee under compaction. All properties pass; all seven controls fail.

Files: `SyncId.tla` (the model; constants straight from each `.cfg`).

## Run
`../run.sh syncid` runs the listed instances (about 2 min at one worker); the larger ones (`promo3`, `rmback`, `rmback1`, `counter`, `counter1`) by name through `tools/heavy` with `TLC_WORKERS=12`.

## What is modelled
- **Thing X, starting dependent** (no steps, no epochs). A rotation creates an epoch superseding every epoch its writer counts. The first rotation by an admin counting no step is a promotion.
- **Steps** are records `[prev, epoch]` recorded by one write. Counted at a node iff the recording write is valid there and `prev` is counted (or none). Head = deepest counted step, ties by lowest step ID (the write index stands in for the hash).
- **Due and issue**: an admin issues when it holds an epoch and the head is none or bears an epoch not current at it: a child of its head (a root if it counts none), bearing its lowest current epoch. Steps come only from this rule.
- **Every holder judges**: admins, stores and readers run the same counting over the role entries they hold. Delivery is causal gossip; a role commit is taken on its own signature, so a store moves a store.
- **The walk, simplified**: admin writes are valid. r acts for an admin account; a1 removes r (`rm`, a lowering on that account) with r's writes it holds as frontier; where rm applies, r's other writes are invalid, their steps uncount with every descendant and the head moves back. With `Counter`, r writes a backdated counter-removal `cr`; sides by Held first, one side per node, stores included.
- **Hostile non-admin h** (a sync holder or reader): holds every write at once, forges step writes with any prev and epoch, junk included. **Removed admin r**: the same, before or after its removal.
- **Junk step** (`MaxJunk`): an admin records a step bearing an epoch with no secret.
- **Grantee g**, granted without history: proves itself to a store judging its grant valid, gets Head, opens by its claim at a counted step not yet compacted (a compaction drops claims at every proper ancestor of the compactor's head).
- **Offline** (`catchup`): the admin may go offline for good.

## Properties
- `HeadFn`: two honest nodes with the same held commits and side have the same head.
- `NoCapture`: the head of a store or reader not on r's side never has on its path a step recorded by h, or by r outside the frontier of a removal the node holds.
- `NoStorm`: due steps ≤ Budget = |admins| × (rotations + junk steps + r's writes + removals). One below fails, so the bound is tight.
- `ClockFree`: the head equals the depth rule's head.
- `Converge`, `Settles`: eventually honest nodes on one side share one head, and no admin is due, for good. `StoresConverge`: eventually all stores share one head, the admin possibly gone. `Opened`: a grant leads to g opening.

Fairness: honest delivery, admins' due issues, g's Ask and Open. Rotations, removals, forgeries and going offline are unfair.

## Results
Distinct states; one worker unless noted. "Live" = Converge + Settles.

| cfg | scenario | checks | result |
|---|---|---|---|
| promo | a1, a2, s1; 2 rotations: concurrent promotions, stale promoter | safety, ClockFree, live | pass, 13,989 |
| promo3 | same, 3 rotations | safety, live | pass, 1,575,105 (12 workers) |
| junk | 1 promotion, 1 junk step | safety, live | pass, 7,077 |
| hostile | a1, s1, h; 2 rotations, 2 forgeries | safety, live | pass, 76,704 |
| catchup | a1, s1, s2; a1 may go offline | safety, StoresConverge | pass, 160 |
| grantee | a1, s1, g; 2 rotations, 2 compactions | safety, Opened | pass, 124 |
| grantee_rm | a1, r, s1, g; removal, 1 compaction | safety, Opened | pass, 46,787 |
| rmback1 | a1, r, s1; r writes 2, removal | safety, live | pass, 306,872 |
| rmback | a1, a2, r, s1; a2 builds on r's step, removal | safety | pass, 11,987,655 (12 workers) |
| counter1 | a1, r, s1, s2; removal, counter-removal | safety, live | pass, 2,890,528 (12 workers) |
| counter | a1, a2, r, s1; removal, counter-removal | safety | pass, 2,737,430 (12 workers) |

Two-admin removal configs check safety only (with liveness they ran past millions of states); one-admin ones cover liveness.

Controls (each must fail):
| cfg | variant | fails |
|---|---|---|
| C_subset | stores judge without rm (a part outside X's admin parts) | NoCapture: r's step concurrent with its removal captures the store |
| C_noroster | stores count any recorded step | NoCapture: h's root becomes the head |
| C_mono | a store's head never moves back | NoCapture: rm arrives, r's step stays head |
| C_ts | trees ranked by root ts, skewed clocks | ClockFree |
| C_ts_live | same, against the budget | NoStorm: a stale root with a later ts wins, both admins extend it |
| C_stamp | stores take role commits only from nodes able to stamp | StoresConverge: s1 never learns a1's last step once a1 is offline |
| C_link | g's credential is a step carried in the link | Opened: the link's step is compacted |

## Findings
- Honest concurrent promotions converge; a head moved back by an invalidated write converges again (the removal's own rotation makes the old epoch stale, so one due step follows). Stores move stores with the admin gone; a history-less grantee opens through Head under compaction.
- A stale promoter costs only its own root: shallower (or tied and losing by ID), with an epoch concurrent with the old ones and so current, no further step is due. A step is paid only when the new epoch supersedes the old ones.
- C_subset shows only that a subset missing one relevant part breaks capture, which is why every holder holds the full stub.

## Not modelled
Content entries, stamps and their recharge on a revert, Stops, Delete, deposits; holder removals and key leakage; the full walk (seeds, lists, keeps, may-grant, side switching); per-side store heads; dependent holders; the real step-ID order; link text and locators beyond C_link.
