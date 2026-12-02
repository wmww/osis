# Reference models of paths, evidence and the readable closure
> Summary: The reference models behind the permission and sync-unit design: roles-model `paths` (the walk along stated paths, sides, keys, may-grant, purge authors), held-model `evidence` (evidence per unit, lazy delivery, the gap), held-model `closure` (sync units, carrying, release, removing a strong) and held-model `addresses` (thing addresses: coverage, reached stubs); what each checks, how to run it, and the numbered findings that still constrain the design, each as a rule with its reason. Numbers are labels cited from model and test code.

All three are oracles written from spec/ and notes/write-path.md, never from code, never patched to match it (notes/test-properties.md, Models). osis-perm and osis-engine dev-depend on them for their differentials. A finding's hand world is in the model's tests under the name given or cited beside the number in code; each rule was removed once as a control and failed. Gaps in the numbering are findings whose rule no longer exists.

## roles-model `paths`
core/test/roles-model/src/paths.rs, `src/paths/story.rs`, tests `src/paths/tests.rs`; modes, sizes, controls and latest counts: core/test/roles-model/README.md (Paths).
- **What it is**: `judge(world, rules, view)`, the reading of a node (validity, roles, purges, disputes) as a function of its held commits and trust set, under one rule set `Rules::fixed` (spec/permissions.md §5-§6). Each control is `fixed` with one rule undone.
- **Worlds**: the **story** (an account A with nodes, a collaborator account A2, shared things; a stolen node X whose thief makes backdated, equivocating and remover-aimed moves; its remover H; honest nodes recording sides by first received, users choosing at a step), as random worlds (13,000 at the gate size) and an exhaustive family; **`tiny`** worlds (1,000,000 small random histories per kind: plain, `-flags` for may-grant, `-detached`, `-keys`, each optionally with honest lists or honest writers); the **purge worlds** (`paths-purge`, notes/purge-model.md).
- **Properties** at each honest node: safety (no party without a legitimate role keeps or gains one), liveness (honest writes stand), the remover's own path, removal kept, alike (readers holding only their things' evidence read as members), one reading (any input order, any relabelling), every reading unlike the honest side's shown as a dispute, no dispute in an honest history (`quiet`), no gain by a party that never legitimately held the role (`illegit gains`), purge rights. Counted, not failing: stray drops, the cover window, idle writes' effects.
- **Running**: hand worlds are default tests; `cargo test -p roles-model -- --ignored _plain _large` after changing the model; full searches by `cargo run --bin roles-model -- <samples> <mode>` through `tools/heavy`. osis-perm's `paths::` differentials compare the built walk with it (notes/perm-paths.md, The differential).

### Findings (paths)
Rules of notes/write-path.md §1, each with what fails without it.
1. A role write the removal's list does not name falls, whoever else received it: no rule over the held set tells the stolen key's world from the honest one (notes/removal.md, Nothing vouches for a role write). The user redoes it as their own.
4, 7, 12, 15. **A removal's authority against its own audit** (W4, L3): a removal whose drops take its own standing is void (else a thief's empty-list removal drops grants and then does not apply); its writer leaves out, in the order received, what would unmake it (else listing everything blesses the thief's removal of the remover); no reader reads an entry as absent (every such reader rule is circular or lets junk grants strike entries); nothing on the removal's own chain is exempt (else a backdated grant to a made-up key survives).
5. A reader must see a removal's whole list, not one thing's part of it (E4).
6. Both sides of a standing dispute stop rotating: an epoch covering a departure the node's walk does not apply is the other side's, read but never current (`Withdraw::SideOnly`).
9, 56. Re-grant counts from each hop's first write made by right, applied or dropped (C1, C2): counting any first write lets an idle grant by a party without the role move a first point back; counting only applied ones loses the collateral grantee.
10. No addendum counts for a commit of its own author: else a removed node vouches for its own backdated writes through another path.
11. A node paired after a fight starts from its pairer's sides and reads as its pairer.
14. A self-removal rests on the grant it gives up, so a removal puts it in question: else a removed party's backdated leave undoes its own earlier honest writes.
16. **Each lowering is judged once** (W1-W8): every non-monotone rule that undoes a void write's effects (rounds, consistent void sets, re-resolving) was circular, let the thief bring back a party removed earlier, or cost a walk per self-voiding write. Cost of the monotone walk: stray drops, shown as disputes where nothing is trusted.
17. Cost bound: a void lowering costs its `keeps` check along its own grant chain (k² setters for k void lowerings down a chain of k grants, all the party's own writes); an applying one its drops and one restart.
18. The audit puts the held writes in question, not only the applied ones, as a trusted write's seeds do: else a removal misses writes its own drops free, and both parties end removed.
19. A thief heard before the removal can lower the remover and re-grant it, dropping a co-admin's grant: no worse than removing the co-admin while heard. What the removal's result should name: issues/removal-result.md.
21. A dispute is a lowering whose trust changes the reading, whatever it lowers: a trusted removal that ends up lowering nothing still changes what applies.
23. A lowering is judged where it takes its grant down in role or flag, not only from admin (G5): else a removed writer's may-grant grant stands where nothing is trusted.
24. No removal's authority rests on a may-grant grant: one gives below admin, so `keeps` never meets it. A finalize audits nothing; the next explicit removal audits the grants made by flag.
25. Every explicit write, a re-grant included, carries its writer's list: a grant below admin is a lowering and a dispute candidate, and without a list an honest re-grant shows as a dispute.
26. **The cover window** (accepted): a cover by a writer not yet holding a removal carries the removed party's late write for good, until that writer receives the removal. Rejected: judging carried writes by their own facts, which closes it but makes every snapshot state each carried commit's facts.
27. A lowering applied by its verdict raises its grant only by admin, like any write: else it sets a grant where its author's standing fell.
28, 37, 57. A commit's parts take effect one at a time, those on its own path's hops last, the key hop included (W7): else a link redemption applies nowhere, a commit removing two granters of its own path keeps both removals, or a key replacing itself works in one key order only.
31. Dispute candidates are explicit lowerings of another holder's grant: a holder's honest leave carries no list, so as a candidate it shows in honest histories.
32. A trusted write's seeds are the unlisted writes whose least need its value does not meet: else a trusted lowering to write drops the grants made by the flag that its audit keeps.
33. Properties compare what users observe, never which grant writes show as applied.
34, 35, 36. **Idle writes decide fights** (accepted, counted): a write that applies nowhere can give a later lowering its verdict, or a lowering's drops let an earlier write take its authority, deciding a fight among parties that each held the role at their write, unshown, even with honest lists and honest writers. Required properties still hold. issues/idle-write-decides-removal.md.
38. An end (an `until` on a standing admin) is a grant, not a lowering: judged at its key it lets a made-up key end the remover's admin; with forward drops it takes more than a removal and its drops outlive it.
41. **Open**: no addendum vouches for a purge request (spec/permissions.md §6), so a request only a witness received in time falls with its writer's removal (`purge witnessed` fails). The fix is modelled but off in `fixed` (`Rules::purge_addenda`: an addendum by a holder of the class's role vouches for a request as for content): issues/addenda-gaps.md.
43. A self-removal lowers, so `keeps` reads through it only where it gives what is asked: else rewriting its own grant unchanged shields a removal whose drops take that grant.
44. A cut's list answers for that cut alone: else any later remover of a writer of A revives what A wrote through a thing it had lost (purge safety fails).
45, 46. The remover keeps its own path against an end the removed party put on it by leaving that write out (L3); so no last-admin rule every node judges is needed, and two admins leaving at once leave a thing adminless.
47. Reach-back candidates are tried together (W10): two removed keys' backdated lowerings of one admin mask each other, and tried alone neither removal is shown.
48. Sides need its own (F1), held first (F2), a choice that drops what cannot stand beside it (F4), the counter-removal told (F5) and one side per fight: each control fails safety, liveness or dispute. Its own are commits it made, not those its key signed.
49. **Open**: in rare `tiny` worlds an idle write of a party that held its role in no reading decides whether a removal applies (`illegit gains N`): issues/idle-write-decides-removal.md.
50. An honest node on the thief's side acts for that side until its user chooses: the cover window widened to "a writer whose walk does not apply the removal" (26).
51. A recorded lowering's seeds can take its own authority; void trusted lowerings go together and the node reads by the plain walk. Honest trusted lowerings are never void.
52. A lowering that applied taking nothing is still a side: an honest removal applying behind a thief's twin is what takes a backdated lowering.
53. Held first is by each node's own holdings, and evidence arrives when first needed: an old honest grant arriving after a held lowering that leaves it out falls there, as under that lowering's audit anywhere.
54. May-grant is a flag; a lower level is an arrangement (G1-G5): without reading every hop before the last, a party removed from a holder still grants through it. The grant as restored reads an ended value's flag as its role.
55. Keys are a grant like any, the key hop first on every path (K1-K5): without the key hop, a lowered key's commits stand unaudited.
58. A lowered holder's write can stand where nothing is trusted; the lowering is then shown as a dispute.

## held-model `evidence`
core/test/held-model/src/evidence.rs, tests `tests/it/spec_evidence.rs`, `spec_delivery.rs`, `spec_gaps.rs`, `spec_grants.rs`, `spec_story.rs`; sizes and counts: core/test/held-model/README.md (Evidence per unit). Judging is roles-model `paths` under `Rules::fixed`.
- **What it is**: per unit, the required set over a node's holdings (E1), logged by every honest node syncing it as a function of current holdings (E2), delivered lazily (D1-D4), with each reader judged against a **reference**: a node holding everything but the grant writes the unit lacks that no honest node syncing it holds. Where the reference and the node holding everything differ is the **gap**, counted, never a failure; delivery rules are compared by their gap, which may only shrink.
- **Properties**: P1 a one-unit reader's verdicts equal its reference's; P4 every honest entry is required and forgetting a body leaves no copy only it needed; P5 locality (a reader missing part of the evidence judges as the reference without it); P8 promotions agree; P11 keysets carry their lowerings.
- **Worlds**: the family (30,720 shapes of route, unit timeline, thief, re-grant, mint chains), random worlds, `wide` (five things with random roles, second routes, split commits, late path entries, sparse bridges, per-reader trust), and the roles-model story under six unit crossings.
- Out of scope: a unit whose only writers are the thief; deletes at stores; records that change.

### Findings (evidence)
1, 17, 18, 20, 23, 38. **The gap**: lazy delivery reaches no further than an honest node holding the removal (or the grant) and syncing the unit; a removed writer's other route, a read hop, or a grant nobody syncing S holds all land there: issues/removed-key-writes-show-far.md.
2, 3. Copies are a function of current holdings, never placed once: placed at logging, a reader pends for good when a thing leaves the unit, a removal no body needed never arrives, and copies outlive what needed them.
4. A copy carries its lowering's list whole (E4): a reader seeing only its unit's part of a list drops listed grants.
5, 7. A verdict on partial evidence is provisional: no rule over the held set tells partial from complete evidence, so verdicts are final only after a complete pass, and promotion and store deletes wait for one.
6. A lowering is evidence of every commit its verdict reads, not only those it lists: kept only with what it names, an unnamed invalid commit pends for good once the named one is forgotten.
8. A split commit brings each thing's evidence only to that thing's unit.
9. A commit's grant writes on one thing apply together, so evidence of one brings every grant write on each grant the commit sets, creations included: else a removal of two holders waits for good.
11, 15. The closure takes grant writes of any validity on used grants and trusts stated paths: a non-admin's junk grows dependents' copies, and an unjoined stated path copies a roster to readers it gives no role to (spec/sync-hostile.md §2). Taking only what could apply leaves such writes pending for good.
12, 33. A body judged invalid is dropped at once and can be lost though a node holding everything shows it; waiting for a complete pass would only narrow this, since an earlier-ordered removal arriving late moves a verdict after a complete pass too.
19. A removal on a hop reaches the units reading through the removed-from thing by chain-holder stubs (notes/stubs.md).
21. Keys open through record grants: a record grant is an admin grant from the mint admin, standing from the thing's creation.
24. A list entry is read as naming its commit's parts on every thing; the lists in the models are still per-thing leaves (issues/models-read-list-leaves.md).
25. Only a removal waits for the creation of the entry it resets; waiting on every reset fails P1.
26. A cut's list answers for itself alone (paths 44).
39. In the model the thief reads its closure as if what it withholds were never written.
40. Keysets carry whole lowerings; in the model they close no gap, since a rotating writer already syncs the thing.
41. The reader's deposit on sight (D4) closes the gap where some node reading the unit holds the removal; it needs no mechanism of its own only in its promoted form, where a writer logs the deposit and readers judge only what is logged.
42, 43. A write's key hop brings the grant writes on it; a key hop no held write puts pends, never judges invalid.

## held-model `addresses`
core/test/held-model/src/addresses.rs (core/test/held-model/README.md): the thing-address design (notes/thing-addresses.md) against an oracle holding every commit a node could receive. Findings, each a rule of `Rule::FIX` that `Rule::SPEC` lacked, each failing the split-units hand world when taken away:
- **Coverage by role**: an open of H covers X by H's effective role on X through any holders. By the record chain alone a referrer's readers, reaching X through a holder off X's record chain, open nothing covering X and never find it.
- **Reached stubs**: the thing a held strong reaches, and its record chain up to the first independent thing above it, are stubs whatever the role: a node's role on a thing is judged from role entries it would otherwise follow only once it held the thing.
- **Stub units judged by the holder**: a stub-class thing unit is shared on the judgement of the side holding the thing; the asker can judge coverage only from what that unit brings.
- A node finds a thing only through an open it shares with a holder that covers it, or a locator: the random histories write strongs only to tids the writer learned of and tell grantees their grants; a grantee through holders it holds no role entries of is told by nothing (as on main).

## held-model `closure`
core/test/held-model/src/closure.rs, tests `tests/it/spec_closure.rs` (24 tests, about a second); first entry by stubs and signals is `closure::entry` (`spec_entry`, the sync differential's oracle: notes/stubs.md, notes/test-properties.md). `closure` walks by the own things' roles over the world's grants, with no stubs; it leaves out validity, disputes, rotation, the wire, sealing, purge and storage rows.
- **Model**: strongs as an OR-set of edges; a thing's keys are the independent things it holds read on, transitively (a chain gives its lowest role, the best chain counts); a sync unit walks from T by strongs through things T's keys open; nodes sync each independent thing their own things hold a role on and every one those units hold; `Net` is a pass between connected peers; `Tree` a spanning tree for removing a strong.
- **P1 Sync units agree**: every reader of T computes the same unit, and reading more changes nothing. Walking by the reader's keys instead of T's flips a shared store every round.
- **P2 Carrying settles** in any delivery order; deletes are per holder (a node's view decides), so a concurrent re-add survives.
- **P3 Holding**: a strong never changes what a node holding no role holds; everything held is carried by an entered unit (the walk goes unit by unit, never following every strong it can open).
- **P4 Release**: a pass ends once neither side has anything the other's closure wants; the node then drops what its closure does not reach.
- **P5 Removing a strong cheaply**: the spanning tree with re-attaching equals from-scratch reachability after every edit.
- **P6 Ephemeral strongs**: a thing held only by an ephemeral strong survives a restart while a connected peer holds it.
- **The Hole**: without a rule carrying it, a removal never reaches a node syncing only the grantee, for a dependent target or a chained grant: that node keeps the thing and logs it again for good. The model's rule carries a role commit naming a holder under that holder's unit and every thing whose keys reach it; the spec carries it by the stubs of the holders on a unit's chains (spec/sync-set.md §2 Stubs).
- A dependent thing in two sync units reaches across only through a node syncing both; an independent thing has no such limit.

### P5 counts
Work is edges examined plus parent-chain steps, at n = 50 / 500. The ancestor step tries the target's other referrers first, each by walking its parent chain.

| edit | with ancestor step | subtree only |
|---|---|---|
| remove a non-tree referrer of a target with fan-in n | 1 / 1 | 1 / 1 |
| remove that target's tree edge (other referrers outside) | 4 / 4 | 2 / 2 |
| remove a tree edge whose target's other referrers are its own children, one outside | 154 / 1504 | 252 / 2502 |
| remove a tree edge with a shallow alternative, subtree of n | 4 / 4 | 152 / 1502 |
| remove a tree edge whose alternative is n deep, no subtree | 53 / 503 | 2 / 2 |
| release a subtree of n | 101 / 1001 | 101 / 1001 |
| add a strong reaching a subtree of n | 51 / 501 | 51 / 501 |

Each variant grows with the wrong thing in one shape: the ancestor step with the alternative's depth, subtree marking with the subtree kept. Running both in lockstep, stopping at the first answer, costs at most twice the smaller (not modelled). Nothing simpler meets the counts: a reference count releases no cycle, and a from-scratch walk per pass costs the held set.
