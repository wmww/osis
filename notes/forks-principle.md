# Forks: the principle
> Summary: Proposal (not built): a fork is two lowerings that each cut the other off, neither author having seen the other. Three layers, each feeding the next and never back: the trust set orders roles (main's walk, untouched); one general integrity rule (a commit signs what its meaning depends on and is taken in only with what it names) sorts keys and content, a defeated lowering counting as not held; a node keeping a unit unread reads nothing, so it has no side there and judges every operation by every side. Excluded parts wait like pending ones. Five rules outside the subsystem, two naming forks. Models `ForkSeed`, `ForkStore`, `ForkWalk`, `ForkGrant`; three questions for Tess; build plan.

## The philosophy
A lowering spends its holder's authority: its list is its author's cut of what that holder did on the hop. Stamps are the signer's to choose, so where two lowerings each cut the other off and neither author saw the other, the signed data admits two role timelines and nothing signed orders them (notes/disputes.md, What no conflict rule escapes). Each node orders them by what it alone knows (its own acts, what it held first, its user's choice): that is its **side**.

A side is a reader's answer to "whose roles do I believe". It decides three things, in layers that never feed back:
1. **Roles**: the walk with the node's trust set, over every held grant write. Nothing below changes it.
2. **Keys and content**: a commit depends on the fork only through what it names. A part naming a lowering the side defeats, directly or through what it names, is not taken in; it waits. A part naming none means the same on every side.
3. **Stores**: a node keeping a unit unread reads and writes nothing in it. Everything it does there (take a stamp, admit an open, honour a delete) it does for a holder, and each holder has a side of its own. So it has no side there: it judges each operation by every side, and takes it where one side takes it whole.

## The integrity rule (general, not fork-aware)
**Every commit signs what its meaning depends on, and is taken in only with what it names.** Most of it is main's: a commit acts only along the path it states; a keyset carries the lowerings it was made knowing and is held only with them (spec/crypto.md §4 Held keyset, Carried lowerings); an epoch names what it supersedes and its history names, and is established only with them met; a box names the keyset it seals at. Five gaps close it, each needed with or without forks unless said:
- **Left-out causes are names.** A keyset recording a holder left out is held only with the causes it records. Main reads such a record as standing without its cause; waiting is just as fail-closed.
- **A grant leaving its holder out records why**, keysets and causes, as a rotation does (built: spec/crypto.md §4 Left out).
- **An epoch that left a holder out with nothing recorded covers no departure below that holder that the node knows of**, so a node knowing one rotates rather than writes there (built: spec/crypto.md §4 Encrypting under; re-seals go on, Seal deciding the keyset).
- **A grant gives key access only with its boxes.** A holder's standing counts for keys from a grant write whose boxes and records for that holder, in its commit, are taken in; until then nobody seals the holder on the grant's strength, and a rotation, box or re-seal stating a path through a grant with no such grant write waits. On main this closes a stated race (spec/crypto.md §4 Carried: a node holding a grant's box without the keyset it names seals the holder at an older keyset, which a removed party may open).
- **A write names its epoch** (a header field per thing written). General in form: a write is the one use of an epoch that signs nothing. Only exclusion reads it.

## Definitions
- **Lowering, list, hop, trust set, seeds, dispute, cannot stand beside**: spec/permissions.md §5.1.
- **Fights** at a node: its recorded sides that have seeds, and its disputes.
- **Fork lowerings F** at a node: its fight lowerings, and every held lowering that cannot stand beside one. F is per node and covers the hops a fight rests on as well as the hop it lowers.
- **Defeated**: the lowerings of F the node's reading does not apply.
- **Excluded**: a key or content part that names a defeated lowering, directly or through what it names: a keyset carrying one or recording one as a cause; an epoch, box, record or re-seal naming such a keyset, or an epoch listing such an epoch; a rotation, box or re-seal stating a path through a grant none of whose grant writes is taken in for keys; a write naming such an epoch. Grant writes and lowerings (the `roles.0` parts) name no keys and are never excluded.
- **Excluded parts wait** (spec/commits.md §4, a part's waits), the node's own included: they apply nothing and count as not received, and are kept, served, bounded and examined again exactly as waiting parts are. A node makes no part it would not take in.
- **Sides of a node's fights**: its readings under each set of its fight lowerings that can stand beside one another, trusted on top of what its user chose. A node reads by one of them (its trust set); what it keeps unread it judges by all of them.

## Properties
1. **No take-over at honest-first nodes**: a node that made, held first or chose a lowering reads it applied, whatever the stamps (main).
2. **No irrevocable control**: every side is a local answer; switching re-reads.
3. **No cross-side keys**: a write whose epoch reaches the forked holder, made on a side, is read by no party that side removed. A grant made on a side gives no keys on the other: nobody there seals for it, and nothing signed for keys through it counts there. Its role stands there, as a role of that side's holder (For Tess, 2). A write whose keys do not reach the fork has the same readers on both sides, and what they do with it is theirs.
4. **Convergence**: same held commits and same trust set read alike.
5. **Locality**: a side changes nothing outside what names a defeated lowering.
6. **Stores serve every side**: a node keeping a unit unread takes, keeps and serves for each side what that side's own head admits, and no side removes what only another takes. Until its user chooses, each party of a fight keeps there what a holder of its role had before the fight (For Tess, 1).

## The mechanism
1. **Walk** with the trust set over every held grant write, as main. Exclusion never removes a part from the walk.
2. **F and defeated** from that reading.
3. **Exclude**: the integrity rule with defeated lowerings counting as not held, the least set closed under naming. One pass over fixed inputs: nothing it decides is read by steps 1 or 2.
4. **Keys are side-blind**: every box held at an epoch, and every history box giving it, counts for Stale whether its commit waits or not, and a box at a keyset whose body is held but waits is stale. Exclusion decides what applies and what is encrypted under, never what a key opens.
5. **Stores**: a unit kept unread is judged by every side (The store).

Why it holds: an honest node with a side that knows a departure through a fight rotates before encrypting (its epochs then carry or record the lowering, or box at a keyset carrying it), and every grant it makes boxes or records likewise; each of those is excluded on the other side. What the other side boxes into an epoch this side holds makes it stale here (step 4).

## Roles and keys (what a grant made on one side means on the other)
A grant has two parts. Its role part says "X holds admin on T": it names no lowering, its granter is valid on both sides, and X is one thing on both, so it means the same everywhere and stands everywhere. Its boxes seal T's secrets at a keyset of X, which is one side's membership of X: it names that side and waits on the other. So on the other side X holds the role and no keys by this grant. Nobody there seals X for it (the fourth completion above), and a rotation, grant or re-seal acting through it waits, so that side's members of X cannot hand themselves keys through the role. What they can do there is what a role does without keys: lower holders of T, at nodes of their own side.

This is what keeps the walk whole. Taking the role out with the box makes the walk read exclusion and exclusion read the walk:
- With two fights and one switch a node applies a lowering it also treats as defeated, and excludes its own rotations for good (`FW_two_strat`: `Agree`, `Quiet`).
- Iterating the two to a fixpoint settles that world and has none where a grant names the lowering it enables (`FW_self_fix`), the filter's failure again (notes/forks-audit.md, c).

Sealing that side's own keysets for the role instead (the other way to read "the role stands") lets an honest node of the wrong side hand the granter's side's writes to the party it removed through its next rotation's history (`FG_reseal`, `FG_reseal_leak`).

Cost: a thing whose only rotators on a side reach it through a grant made on the other side is not rotated on that side until an admin of that side grants again (a new grant write, taken in there, starts the standing for keys).

## The store
A store on a side fails. In a direct fight the sides differ in validity before they differ in exclusion: at a store on the thief's side every rotation of the honest party is invalid, so no head rule that reads the store's own side serves the honest side (`FT_text`). Whichever side a store took, some honest reader whose only route it is would be cut off by an arrival order, and no user stands behind a store to notice and choose.

**A node keeping a unit unread judges each operation by every side of the fights it holds, and takes it where one side takes it whole.**
- **Head**: the head epochs of every side. Each side's head is that side's current epochs, by that side's reading and exclusion.
- **Stamp, open**: taken where the key is of some side's head. Entries stamped under either side's epochs are kept uncharged; role commits give where they give on some side.
- **Delete**: one side must have the signing key at its head and take the entry's stamp. A party deletes what its own side stamped or inherited, and nothing only the other side takes. Either side may delete entries stamped before the fight; the other side's readers hold what they judge must-hold and log it again under their own stamps, which the first cannot delete, so each side ends with its own copy and nothing loops.
- **Excluded parts** are pending for storage, deleted by no verdict; at a store a part waits only where every side excludes it.

What bounds hostile use: a side exists only for a party that held the role before the fight, so each party has at a store what it had before being removed and no more: sync-level access (ciphertext, sizes, timing), stamped entries counting against the unit's caps, and deletes of what its side takes. Its own later grants give others the same on its side only. The owner of a store ends it by choosing a side there, which narrows the store's sides to the readings that extend the choice.

Cost: one walk of the fight's component per side. Sides that read alike are one; a party signing many lowerings against one opponent makes two readings, not many. The worst case grows with the sets of fights that stand beside one another (issues/dispute-scan-cost.md is the same bound for probes).

Readers stay on their side: a reader serves and takes by its own head, and keeps what it excludes within the bringer's budget like any waiting part. Convergence across a fork runs through nodes of one side and through stores (notes/convergence-design.md, Forks).

## Rules outside the subsystem
The subsystem is the walk wrapper (trust set, probes, F, defeated, the sides of a fight) and the sides store. It answers three questions for the rest: is this lowering defeated here; the heads of every side; does one side take both these epochs.

| Rule | Where | Fork-aware |
|---|---|---|
| Excluded parts wait, own included | spec/commits.md §4 | names exclusion |
| Stale reads boxes and keyset bodies as held, waiting or not; a box at a waiting keyset is stale | spec/crypto.md §4 Stale | general wording, matters under a fork |
| A grant gives key access only with its boxes; a rotation, box or re-seal through a grant with none waits | spec/crypto.md §4 Key access | general wording, also closes main's race |
| Write-epoch header | spec/wire.md, spec/commits.md §4 | general wording, only exclusion reads it |
| A unit kept unread is judged by every side | spec/sync-store.md §3 Head, §6 | names sides |

Five rules, two naming forks. The walk has none. General completions, not fork rules: left-out causes as names, grants recording left-out, left-out-with-nothing-recorded blocking. Goes: Foreign keysets, box records, main's keep clause for parked other-side bodies, "Forks: every head epoch counts", the designed delete check of notes/disputes.md (Storage under a fork).

## Candidates
| Candidate | Outside rules | Verdict |
|---|---|---|
| Main today (trust set, Foreign by box records, storage under a fork designed) | 5 | Foreign carries the other side's epochs in history boxes; a store on the wrong side cuts a side off |
| Filter (notes/forks-audit.md) | 16 | not a function of held data; non-monotone fixpoint |
| Exact causal frontier (each commit carries its author's causal heads) | about 6 | breaks locality; unbounded heads |
| Per-thing or per-hop exclusion | as below | per hop is the trust set itself; per thing loses honest third parties' writes; neither reaches keys |
| This proposal with stores on a side | 4 | the honest side loses every store an arrival order or the thief's first move takes |
| **This proposal** | 5 | one more walk per update while a fight is held, one per side at a store |

## Models
core/test/tla/rotation (README there), `../run.sh forkseed|forkstore|forkwalk|forkgrant`.
- `ForkSeed` (what a side excludes): the rule passes with a grant after the fight (`FS_post`) and with the race alone (`FS_rule_nofight`); `FS_rule`, `FS_preout` and `FS_store` show no violation at 20-30M distinct states, unfinished. Controls that fail: F by main's probes, left-out causes not names, a grant recording nothing, Stale ignoring excluded boxes, left-out-with-nothing-recorded not blocking, no header, a store dropping what it excludes, narrower and broader seeds.
- `ForkStore` (a direct fight at a store, a third party sided either way, a hostile party forging lists, stamping and deleting): the rule passes (`FT_rule`, `FT_rule_wp`). Fail: the head by validity at the store's side (`FT_text`, `Served`); any head key deleting, at a sided store and under every side's head (`FT_text_p`, `FT_union_head`, `NoTheft`); deletes by lineage where every valid epoch is a head (`FT_valid_lineage`: a forged list descends from the other side's epoch); a Delete needing every side (`FT_all`: nobody compacts shared entries). Lineage under every side's head is safe (`FT_union_lineage`): it is the side rule less sibling heads.
- `ForkWalk` (does exclusion feed the walk; the walk given, not modelled): the rule passes both worlds; today's stratified text and the fixpoint each fail one (Roles and keys).
- `ForkGrant` (a grant made on side p held on side z, a rotator of X valid on both): the rule passes; an excluded keyset read as not held leaks through its box (`FG_text`, `NoLeak`); the other side sealing for the role fails `NoTake` and `NoLeak`.

Not modelled: the walk and its sides, switching, several nodes per side, depth past one holder, caps and floods at a store, the path clause of the fourth completion (a rotation, box or re-seal through a grant with no key standing).

## What leaks or stays open
- **Shared epochs**: a write under an epoch made before the fight that both sides' parties hold counts on both sides, and an admin of either side may give the holder that history.
- **Races**: a box or epoch of the other side that has not reached a writer does not stop its write, as main's race of a keyset made without knowing a removal.
- **A backdated lowering reaches back to its stamp on its own side.**
- **No-order readers take the walk's side** (the backdater's), as main; a device invited after the fight reads itself no member until its user chooses.
- **At a store**: Property 6's last sentence, and a flood from either side can push the unit to its cap, where its oldest entries go whichever side stamped them.
- **Forced rotations**: a writer of the other side may box the forked holder at its keyset into an epoch this side holds, making it stale here; one rotation per such box.

## For Tess
1. **Stores under a fight.** (a) *Every side until the owner chooses* (recommended): nobody loses a store to a fight; a removed admin that fights back keeps sync-level access and a writer's room at each store until that store's owner picks a side. (b) *Every side, no choosing*: one clause fewer; that access never ends. (c) *Stores take a side like readers*: an honest-first store cuts the thief off at once, but a store the thief reached first, or that got both removals together, refuses the honest side until someone chooses there, and convergence through stores holds per side only.
2. **A grant made on one side, read on the other** (changes property 3). (a) *The role stands, no keys* (recommended): on nodes of the other side the account shows as holder, cannot read by this grant, and its members there can remove the thing's holders at those nodes. The walk stays main's. (b) *The role stands and that side seals its own members*: a node on the wrong side hands the thing's history to the party the granter removed. (c) *The grant gives nothing there* (the old text): no sound definition found; it needs exclusion to feed the walk. Under (a) an app can warn a user granting to an account it holds a dispute on.
3. **Costs to accept**: the header (about 40 bytes per thing per commit); one more rotation where a node knows a removal below a holder left out with nothing recorded, also without forks; the one-side stall under Roles and keys.

## Answered findings
- First and second reviews: fights per node (F); names complete (the completions); excluded epochs opened (Passing on needs an established epoch; the header stays for readability and compaction); a fight no longer told leaves F and what it excluded is taken in again as any waiting part.
- **R1** (a wrong-side store holds the honest side invalid): stores have no side.
- **R2** (the other side's head keys delete): an operation is taken where one side takes it whole; lineage is implied but for sibling heads.
- **R3** (a box at an excluded keyset not stale): Stale reads bodies as held, waiting or not.
- **R4** (excluded grants in the walk): grant writes are never excluded; the stratification is gone.
- **R5** (own commits): own excluded parts wait. **R6** (supersedes wording): the head clause it sat in is gone. **R7** (a fresh device): stated.

## Build plan
Each piece lands on its own and names the tests it deletes.
1. **Clear the ground**: delete branch `Binnacle-filter-design` from GitHub, notes/forks-design.md and `ForkFilter.tla` with its instances (notes/forks-audit.md keeps the verdict).
2. **Integrity completions** (no fork words; spec/crypto.md §4, engine keys). Built: grants recording left-out (`keys.0` `out`), left-out-with-nothing-recorded blocking (engine `rotation::tests_left_out`). Left, one change since each needs the others: left-out causes as names and key access only with the boxes. A grant's record whose causes are not held can be neither counted void (LeftOut `LO_voidunheld`) nor copied by a rotation (its own keyset would then wait on what its rotator lacks: the churn of `LO_wait`), so causes become names only once the grant's key standing waits for its records' causes and its boxes' keysets; then copies carry only records taken in, an epoch is established only with its keyset held (carried lowerings and causes), and the "or one the node does not hold" clause of Left out goes. The standing must wait without the grant counting as keyless (a box past key access taints and re-keys) and without its box reading as a box departure (Holds counts the holder's own grant). The rotation's boxes alike (an epoch established only with the keysets its boxes name): the Carried race reaches rotations too, not grants only. Deletes the Carried race text.
3. **Write-epoch header** (spec/wire.md, spec/commits.md §4).
4. **Exclusion** (osis-perm wrapper: F, defeated; engine: excluded parts wait, own included; the Stale clause). Deletes Foreign keysets and box records (spec/crypto.md §4 Foreign, Box records, `sealed` in spec/wire.md §7, the engine's foreign paths), `ForkRot`, `ForkDepth` and `ForkCarry`, main's keep clause for parked other-side bodies, issues/forks.md.
5. **Stores by every side** (the sides of a fight and the two store queries; spec/sync-store.md §3, §6). Deletes "Forks: every head epoch counts", notes/disputes.md's Storage under a fork with core/test/tla/sides, and the coherence rule's third item.
6. **Switching**: once convergence's rows and re-judgement are built (notes/convergence-design.md, piece 2), a choice is an input move; delete the pull anew of the reach.
Pieces 2 and 3 are independent; 4 needs both; 5 needs 4.

## Spec draft (replaces spec/permissions.md §5.1 Sides' keep of other-side bodies, spec/crypto.md §4 Foreign and Box records, spec/sync-store.md §3 "Forks: every head epoch counts")
**Fork lowerings** at a node: its fight lowerings (recorded sides with seeds, disputes) and every held lowering that cannot stand beside one. **Defeated**: a fork lowering the node's reading does not apply. A defeated lowering counts as not held to every rule reading what names it (Held keyset, its left-out causes, Established, the keysets a box, record or re-seal names, Key access's grant write, a write's epoch); a key or content part so not taken in waits (spec/commits.md §4), the node's own included, and the walk reads every held grant write regardless. Stale reads every held box and history box, its commit waiting or not, and a box at a keyset whose body is held and waits is stale. A rotation or grant leaving a holder out records its keysets and causes; a holder left out with nothing recorded is, for Encrypting under, boxed at its keysets the node holds. A holder's standing counts for keys from a grant write whose boxes and records for it are taken in; a rotation, box or re-seal stating a path through a grant with none waits.

**Sides** of a node's fights: its readings under each set of its fight lowerings that can stand beside one another, trusted with its user's choices. A node keeping S unread takes an operation where one side takes it whole: its head is the head epochs of every side; a stamp or credential counts under a key of some side's head; a Delete item removes an entry where one side has the signing key at its head and takes the entry's stamp.
