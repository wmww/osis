# Forks: the principle
> Summary: Proposal (not built): a fork is two lowerings that each cut the other off, neither author having seen the other; a side is which one a node believes (main's trust set); what a side excludes follows from one general integrity rule (a commit signs what its meaning depends on and is taken in only with what it names) with the side's defeated lowerings counting as not held. Excluded parts wait like pending ones, and keys stay side-blind (Stale, the head), so stores keep and serve both sides with no storage rule. Fork-aware rules outside the subsystem: three, in four places. Model `ForkSeed.tla`; open items and trade-offs for Tess at the end.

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
4. **Keys are side-blind**: every box held at an epoch, and every history box giving it, counts for Stale whether its commit is excluded or not; the head (stamps, credentials) counts every valid rotation's epoch, applied or waiting (Storage). Exclusion decides what applies and what is encrypted under, never what a key opens or signs.
5. **Storage**: nothing beyond step 3. Nothing is deleted for being excluded.

Why it holds: an honest node with a side that knows a departure through a fight rotates before encrypting (its epochs then carry or record the lowering, or box at a keyset carrying it), and every grant it makes boxes or records likewise; each of those is excluded on the other side. What the other side boxes into an epoch this side holds makes it stale here (step 4).

## Stratification (finding 4a)
Step 2 reads every held part, so letting an excluded part go is the ordinary leaving of a held commit: the node then reads as one that never received it. Reading step 2 over what is held less what is excluded would be a fixpoint, and not a well-founded one: Q's backdated grant g making Z admin can box Z at a keyset carrying r2; at side p, g excluded would leave rp without its seed, rp no fight, r2 not defeated, g not excluded. Stratified, g counts for F and is then excluded. Only grant writes are ever excluded from the walk (lowerings name no keys); a node's reading after exclusion could apply a different set of fork lowerings than step 2 saw only where an excluded grant is on a fork lowering's path, which takes a role cycle through the forked thing. Argued, not checked: roles-model has no keys.

## Storage and nodes with no order (finding 5)
With no order the walk's side is the backdater's, and stores have sides like any node: a store that took both lowerings at once excludes the honest side's rotations, grants and writes. Waiting alone does not save them: a store's head moves only by the rotations it applies, and it checks stamps (spec/sync-store.md §6 Stamp), credentials (spec/sync-opens.md §4 Admissible, Opening) and ending entries against its head. So the honest side's stamps would be refused or charged to their bringer's unvouched budget, and its readers' opens there would end at the fork (notes/convergence-design.md, review finding 5).

So the head reads validity, not exclusion: **a node's head is its current epochs and every epoch a valid rotation it holds made, applied or waiting, that no such rotation supersedes** (what a rotation supersedes is read from its commit alone, spec/crypto.md §4, so the other side's later rotations retire its own earlier epochs, and an excluded rotation supersedes nothing of this side's). Only exclusion leaves a held rotation valid but unapplied (an unjudgeable or parked one is not valid), so this is step 4's statement again: exclusion decides what applies and what is encrypted under, never what a key opens or signs. A store on either side then takes the honest side's stamped entries uncharged, serves its readers whole, and keeps what it excludes as waiting parts, deleted by no verdict (`FS_store`; `FS_store_drop` drops or refuses them).

What it costs: a writer valid on the other side stamps entries this store keeps (on main the same, through Foreign epochs). An attacker gains nothing: its own rotations are invalid on the side it attacks, so they make no head epoch there, and what it brings unstamped counts against its own source, as today. No-order nodes still read the walk's side (the backdater's) for content; only what they keep and serve is side-blind.

## Rules outside the subsystem
The subsystem is the walk wrapper (trust set, probes, F, defeated) and the sides store.

| Rule | Where | Fork-aware |
|---|---|---|
| Excluded parts wait | spec/commits.md §4 | names exclusion |
| Exclusion never decides what a key opens or signs: Stale reads every held box and history box, and the head every valid rotation's epoch, applied or waiting | spec/crypto.md §4 Stale, spec/sync-store.md §3 Head | in effect only (only exclusion leaves a valid part unapplied); one rule, two places |
| Write-epoch header | spec/wire.md, spec/commits.md §4 | in effect only (only exclusion reads it) |

Three rules in four places: one names exclusion, two are general in wording but matter only under a fork. Storage has no rule of its own: the head clause is what keeps shared stores. General completions, not fork rules: left-out causes as names, grants recording left-out, left-out-with-nothing-recorded blocking. Goes: Foreign keysets, box records, main's keep clause for parked other-side bodies (main's keep of the contested write while telling it stays, inside).

## Candidates
| Candidate | Outside rules | Verdict |
|---|---|---|
| Main today (trust set, Foreign by box records, storage under a fork designed) | 5 | Foreign carries the other side's epochs in history boxes |
| Filter (notes/forks-audit.md) | 16 | not a function of held data; non-monotone fixpoint |
| Exact causal frontier (each commit carries its author's causal heads) | about 6 | breaks locality: a write on an unrelated thing after hearing of the fight vanishes on the other side; unbounded heads |
| Per-thing or per-hop exclusion | as below | per hop is the trust set itself; per thing loses honest third parties' writes; neither reaches keys |
| **This proposal** | 3 | one more walk per update while a fight is held |

## Model
`core/test/tla/rotation/ForkSeed.tla` (README there for the table and the world). Rule: `FS_post` (a grant after the fight) and `FS_rule_nofight` (the race alone) pass; `FS_rule`, `FS_preout` (the holder left out of the shared epoch, both sides re-sealing) and `FS_store` (through a no-order store) show no violation at 20-30M distinct states, unfinished. The store takes every upload, which is the head rule; its stamp and credential checks are not modelled. Each fix has a control that fails: F by main's probes (`FS_pernode`, `NoLeak`), left-out causes not names (`FS_reader`, `NoLeak`), a grant recording nothing (`FS_post_norec`, `NoTake`: the other side re-seals the thief), Stale ignoring excluded boxes (`FS_post_nostale`, `NoLeak`: the other side writes under a shared epoch this side's grant boxed the holder into), left-out-with-nothing-recorded not blocking (`FS_preout_noleft`, `NoLeak`), no header (`FS_open`, `Readable`), a store dropping what it excludes (`FS_store_drop`, `Served`); broader seeds lose shared history (`FS_contested`, `FS_unapplied`, `Shared`), only the seeds leak (`FS_seeds`).

## What leaks or stays open
- **Shared epochs**: a write under an epoch made before the fight that both sides' parties hold counts on both sides, and an admin of either side may give the holder that history.
- **Races**: a box or epoch of the other side that has not reached a writer does not stop its write (a box travels with the keyset it names): as main's race of a keyset made without knowing a removal.
- **A backdated lowering reaches back to its stamp on its own side**: the other party's lowerings of the fight's hops after that stamp are defeated there, and epochs made knowing them are excluded.
- **No-order nodes take the walk's side** (the backdater's), as main; for stores, see Storage.
- Stratification beyond role cycles: argued, not checked.
- Not modelled: switching, several nodes per side, depth past one holder, the walk.

## For Tess
- **Header** (about 40 bytes per thing per commit): required. Without it Passing on still stops the other side's writes from crossing (they are never under an established epoch here), but they count where their epoch's secret is held: a third party boxed on both sides holds content no co-reader can get from it, and cannot compact while it is live.
- **Head reads validity**: stores keep and serve both sides (Storage), so a writer valid on the other side fills a store's caps as much as one valid here. The alternative, a store keeping only its side, loses the honest side every no-order store a backdated fight takes.
- **Left out with nothing recorded blocks**: a node that knows a removal below a left-out holder rotates where it could have re-sealed. One more rotation per such removal, also without forks.

## Answered findings (second review)
1. Fights per node: F is the fight lowerings and what cannot stand beside them, per node.
2. Names complete: left-out causes are names; a grant leaving its holder out records why. Modelling the grant found a third gap (left out with nothing recorded), closed the same way.
3. Excluded epochs opened: Passing on already needs an established epoch, so the review's leak was the model's; the header stays required for readability and compaction.
4. (a) stratified, (b) a fight no longer told leaves F and what it excluded is taken in again as any waiting part, (c) acceptable.
5. Storage: excluded parts wait, and the head counts every valid rotation's epoch, applied or waiting, so a store on either side takes, keeps and serves the other side's stamped entries; no storage rule.

## Spec draft (replaces spec/permissions.md §5.1 Sides' keep of other-side bodies, spec/crypto.md §4 Foreign and Box records)
**Fork lowerings** at a node: its fight lowerings (recorded sides with seeds, disputes) and every held lowering that cannot stand beside one. **Defeated**: a fork lowering the reading does not apply, read over every held part. A defeated lowering counts as not held to every rule reading what names it (Held keyset, its left-out causes, Established, the keysets a grant's or re-seal's boxes name, a write's epoch); a part so not taken in waits (spec/commits.md §4). Stale reads every held box and history box, its commit waiting or not, and the head (spec/sync-store.md §3) is the current epochs and every epoch of a valid held rotation, applied or waiting, that no such rotation supersedes. A rotation or grant leaving a holder out records its keysets and causes; a holder left out with nothing recorded is, for Encrypting under, boxed at its keysets the node holds.
