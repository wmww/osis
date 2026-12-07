# Forks: the principle
> Summary: Proposal (not built): a fork is two lowerings that each cut the other off, neither author having seen the other; a side is which one a node believes (main's trust set); what a side excludes follows from one general integrity rule (a commit signs what its meaning depends on and is taken in only with what it names) with the side's defeated lowerings counting as not held. Excluded parts wait like pending ones, so storage needs no fork rule. Fork-aware rules outside the subsystem: three. Model `ForkSeed.tla`; open items and trade-offs for Tess at the end.

## The philosophy
A lowering spends its holder's authority: its list (frontier) is its author's cut of what that holder did on the hop. Stamps are the signer's to choose, so where two lowerings each cut the other off and neither author saw the other, the signed data admits two role timelines and nothing signed orders them (notes/disputes.md, What no conflict rule escapes). Each node orders them by what it alone knows (its own acts, what it held first, its user's choice): that is its side. A side changes nothing but what depends on the fork, and a commit depends on it only through what it names. A commit naming no defeated lowering, directly or through what it names, means the same on both sides and has no side.

## The integrity rule (general, not fork-aware)
**Every commit signs what its meaning depends on, and is taken in only with what it names.** Most of it is main's: a keyset carries the lowerings it was made knowing and is held only with them (spec/crypto.md §4 Held keyset, Carried lowerings); an epoch names what it supersedes and its history names, and is established only with them met; a box names the keyset it seals at, and a grant or re-seal applies only with the keysets its boxes name. Three gaps close it, each needed with or without forks unless said:
- **Left-out causes are names.** A keyset recording a holder left out is held only with the causes it records (they travel with it: spec/crypto.md §4 Carried). Main reads such a record as standing without its cause; waiting is just as fail-closed.
- **A grant leaving its holder out records why**, keysets and causes, as a rotation does (issues/left-out-unrecorded.md). Without it, on main with no fork, a node not told of a removal below the holder re-seals it at the keyset the granter knew was blocked, into epochs the granter wrote under knowing the removal.
- **An epoch that left a holder out with nothing recorded covers no departure below that holder that the node knows of** (Encrypting under: blocked by a departure), so a node knowing one rotates rather than writes or re-seals there. Same race on main as the grant's, through an epoch made while the holder had no keyset to seal at.
- **A write names its epoch** (a header field per thing written). General in form: a write is the one use of an epoch that signs nothing. But only exclusion reads it: it exists for forks.

## Definitions
- **Lowering, list, hop, trust set, seeds, dispute, cannot stand beside**: spec/permissions.md §5.1.
- **Fights** at a node: its recorded sides that have seeds, and its disputes.
- **Fork lowerings F** at a node: its fight lowerings, and every held lowering that cannot stand beside one (main's relation: one's seeds take the other, or one is ordered before the other and lowers a hop the other rests on). So F is per node and covers the hops a fight rests on as well as the hop it lowers.
- **Defeated**: the lowerings of F the node's reading does not apply.
- **Excluded**: a part that names a defeated lowering, directly or through what it names (a keyset carrying one or recording one as a cause; an epoch, grant or re-seal naming such a keyset, or listing such an epoch; a write naming such an epoch). A grant write is linked to the boxes and records of its own holder; a lowering names no keys and is never excluded.
- **Excluded parts wait** (spec/commits.md §4, a part's waits): they apply nothing and count as not received, and are kept, served, bounded and examined again exactly as waiting parts are. Choosing another side moves the held role inputs, which examines them again.

## Properties
1. **No take-over at honest-first nodes**: a node that made, held first or chose a lowering reads it applied, whatever the stamps (main).
2. **No irrevocable control**: every side is a local answer; switching re-reads.
3. **No cross-side key leak**: a write whose epoch reaches the forked holder, made on a side, is read by no party that side removed; a grant made on a side gives nothing on the other. A write whose keys do not reach the fork has the same readers on both sides, and what they do with it is theirs (an admin of the other side granting the holder history included).
4. **Convergence**: same held commits and same trust set read alike.
5. **Locality**: a side changes nothing outside what names a defeated lowering.

## The mechanism
1. **Walk** with the trust set, as main.
2. **F and defeated** from the walk over every held part, excluded ones included (stratified: exclusion never feeds back into F).
3. **Exclude**: the integrity rule with defeated lowerings counting as not held; the reading is the walk over what is held less what waits.
4. **Stale reads what opens**: every box held at an epoch, and every history box giving it, counts for Stale whether its commit is excluded or not. Exclusion decides meaning, never who can open a key.
5. **Storage**: nothing beyond step 3. Nothing is deleted for being excluded.

Why it holds: an honest node with a side that knows a departure through a fight rotates before encrypting (its epochs then carry or record the lowering, or box at a keyset carrying it), and every grant it makes boxes or records likewise; each of those is excluded on the other side. What the other side boxes into an epoch this side holds makes it stale here (step 4).

## Stratification (finding 4a)
Step 2 reads every held part, so letting an excluded part go is the ordinary leaving of a held commit: the node then reads as one that never received it. Reading step 2 over what is held less what is excluded would be a fixpoint, and not a well-founded one: Q's backdated grant g making Z admin can box Z at a keyset carrying r2; at side p, g excluded would leave rp without its seed, rp no fight, r2 not defeated, g not excluded. Stratified, g counts for F and is then excluded. Only grant writes are ever excluded from the walk (lowerings name no keys); a node's reading after exclusion could apply a different set of fork lowerings than step 2 saw only where an excluded grant is on a fork lowering's path, which takes a role cycle through the forked thing. Argued, not checked: roles-model has no keys.

## Storage (finding 5)
With no order the walk's side is the backdater's, so stores that took both lowerings at once exclude the honest side's rotations, grants and writes. They wait and are kept while a store entry carries them (spec/commits.md §4 Pending storage), and are served like any held entry: nothing is lost by verdict, and the honest side's readers sync through such a store (`FS_store`). The cost: such entries are not stamped under the store's head, so they count against its bounds on unvouched input per source; past them the store drops them and reports it. An attacker gains nothing: what it brings counts against its own source, never evicting another's, as today. But a backdated fight puts every no-order store on the thief's side, so the honest side's capacity there is the unvouched budget.

## Rules outside the subsystem
The subsystem is the walk wrapper (trust set, probes, F, defeated) and the sides store.

| Rule | Where | Fork-aware |
|---|---|---|
| Excluded parts wait | spec/commits.md §4 | names exclusion |
| Stale reads what opens, excluded or not | spec/crypto.md §4 Stale | in effect only (no other waiting part has a readable box) |
| Write-epoch header | spec/wire.md, spec/commits.md §4 | in effect only (only exclusion reads it) |

Three, as the review counted, but the storage rule is now one bullet reusing waiting parts. General completions, not fork rules: left-out causes as names, grants recording left-out, left-out-with-nothing-recorded blocking. Goes: Foreign keysets, box records, main's keep clause for parked other-side bodies (main's keep of the contested write while telling it stays, inside).

## Candidates
| Candidate | Outside rules | Verdict |
|---|---|---|
| Main today (trust set, Foreign by box records, storage under a fork designed) | 5 | Foreign carries the other side's epochs in history boxes |
| Filter (notes/forks-audit.md) | 16 | not a function of held data; non-monotone fixpoint |
| Exact causal frontier (each commit carries its author's causal heads) | about 6 | breaks locality: a write on an unrelated thing after hearing of the fight vanishes on the other side; unbounded heads |
| Per-thing or per-hop exclusion | as below | per hop is the trust set itself; per thing loses honest third parties' writes; neither reaches keys |
| **This proposal** | 3 | one more walk per update while a fight is held |

## Model
`core/test/tla/rotation/ForkSeed.tla` (README there for the table and the world). Rule: `FS_rule`, `FS_post` (a grant after the fight), `FS_preout` (the holder left out of the shared epoch, both sides re-sealing), `FS_store` (through a no-order store). Each fix has a control that fails: F by main's probes (`FS_pernode`, `NoLeak`), left-out causes not names (`FS_reader`, `NoLeak`), a grant recording nothing (`FS_post_norec`, `NoTake`: the other side re-seals the thief), Stale ignoring excluded boxes (`FS_post_nostale`, `NoLeak`: the other side writes under a shared epoch this side's grant boxed the holder into), left-out-with-nothing-recorded not blocking (`FS_preout_noleft`, `NoLeak`), no header (`FS_open`, `Readable`), a store dropping what it excludes (`FS_store_drop`, `Served`); broader seeds lose shared history (`FS_contested`, `FS_unapplied`, `Shared`), only the seeds leak (`FS_seeds`).

## What leaks or stays open
- **Shared epochs**: a write under an epoch made before the fight that both sides' parties hold counts on both sides, and an admin of either side may give the holder that history.
- **Races**: a box or epoch of the other side that has not reached a writer does not stop its write (a box travels with the keyset it names): as main's race of a keyset made without knowing a removal.
- **A backdated lowering reaches back to its stamp on its own side**: the other party's lowerings of the fight's hops after that stamp are defeated there, and epochs made knowing them are excluded.
- **No-order nodes take the walk's side** (the backdater's), as main; for stores, see Storage.
- Stratification beyond role cycles: argued, not checked.
- Not modelled: switching, several nodes per side, depth past one holder, the walk.

## For Tess
- **Header** (about 40 bytes per thing per commit): required. Without it Passing on still stops the other side's writes from crossing (they are never under an established epoch here), but they count where their epoch's secret is held: a third party boxed on both sides holds content no co-reader can get from it, and cannot compact while it is live.
- **Storage at no-order stores**: the honest side's data there is bounded by the unvouched budget (Storage). The alternative, counting excluded entries signed by a writer valid here as vouched, is a fourth rule (not attacker-fillable: the attacker's own writes are invalid on the side it attacks, its allies' are valid anyway).
- **Left out with nothing recorded blocks**: a node that knows a removal below a left-out holder rotates where it could have re-sealed. One more rotation per such removal, also without forks.

## Answered findings (second review)
1. Fights per node: F is the fight lowerings and what cannot stand beside them, per node.
2. Names complete: left-out causes are names; a grant leaving its holder out records why. Modelling the grant found a third gap (left out with nothing recorded), closed the same way.
3. Excluded epochs opened: Passing on already needs an established epoch, so the review's leak was the model's; the header stays required for readability and compaction.
4. (a) stratified, (b) a fight no longer told leaves F and what it excluded is taken in again as any waiting part, (c) acceptable.
5. Storage: excluded parts wait; no storage rule; capacity cost above.

## Spec draft (replaces spec/permissions.md §5.1 Sides' keep of other-side bodies, spec/crypto.md §4 Foreign and Box records)
**Fork lowerings** at a node: its fight lowerings (recorded sides with seeds, disputes) and every held lowering that cannot stand beside one. **Defeated**: a fork lowering the reading does not apply, read over every held part. A defeated lowering counts as not held to every rule reading what names it (Held keyset, its left-out causes, Established, the keysets a grant's or re-seal's boxes name, a write's epoch); a part so not taken in waits (spec/commits.md §4). Stale reads every held box and history box, its commit waiting or not. A rotation or grant leaving a holder out records its keysets and causes; a holder left out with nothing recorded is, for Encrypting under, boxed at its keysets the node holds.
