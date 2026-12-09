# Forks: the principle
> Summary: How osis reads a fork (two lowerings each cutting the other off, neither author having seen the other): roles by the node's trust set (the walk, untouched); keys and content by one general integrity rule, a defeated lowering counting as not held, so what names it waits; a node keeping a unit unread has no side and judges by every side. A box put later adds no name. Built: exclusion, switching as one input move, stores by every side through a trial switch per side. Models `ForkSeed`, `ForkStore`, `ForkWalk`, `ForkGrant`, `ForkSides`.

Rules: spec/validity.md §5 (trust set, sides, disputes, exclusion), spec/keys.md §5 Stale and §12 (a box put later, taken in for keys), spec/commits.md §4 (excluded parts wait). How sides are detected, defaulted and chosen: notes/disputes.md.

## The idea
A lowering spends its holder's authority: its list is its author's cut of what that holder did on the hop. Stamps are the author's to choose, so where two lowerings each cut the other off and neither author saw the other, the signed data admits two role timelines and nothing signed orders them (notes/disputes.md, Why no top authority). Each node orders them by what it alone knows (its own acts, what it held first, its user's choice): that is its **side**, a reader's answer to "whose roles do I believe". It decides three things, in layers that never feed back:
1. **Roles**: the walk with the node's trust set, over every held grant write. Nothing below changes it.
2. **Keys and content**: a commit depends on the fork only through what it names. A part naming a lowering the side defeats, directly or through what it names, is **excluded**: it waits like a pending part. A part naming none means the same on every side: it is **shared**.
3. **Stores**: a node keeping a unit unread reads and writes nothing in it. Everything it does there (take a stamp, admit an open, honour a delete) it does for a holder, and each holder has a side of its own. So it has no side there: it judges each operation by every side.

## The integrity rule
**Every commit signs what its meaning depends on, and is taken in only with what it names.** No fork words: exclusion is this rule with defeated lowerings counting as not held. Its clauses, all in the spec: a commit acts only along the path it states; a keyset is held only with the lowerings it carries and the left-out causes it records (spec/keys.md §5 Held keyset); a grant leaving its holder out records why, as a rotation does (§12 Left out); an epoch that left a holder out with nothing recorded covers no departure below that holder that the node knows of, so a node knowing one rotates (§11); an epoch is established only with what it supersedes, its history names and the keysets its rotation commit's boxes seal at; a grant gives key access only once its boxes, its records and the grants its path rests on are taken in (§12 Taken in for keys); a write names its epoch (spec/wire.md §4 field 7), the one use of an epoch that signs nothing otherwise; a box put later adds no name (below).

**Names of an epoch**: the lowerings its keyset carries and the causes its records name, those of each keyset a box of its rotation commit at it seals at, and the names of each epoch it lists. An epoch naming a fork lowering is of the side that applies it; one naming none is shared.

**Sides of a node's fights**: spec/validity.md §5.2 Sides of its fights. A node reads by one of them; what it keeps unread it judges by all of them.

## Properties
1. **No take-over at honest-first nodes**: a node that made, held first or chose a lowering reads it applied, whatever the stamps.
2. **No irrevocable control**: every side is a local answer; switching re-reads.
3. **No cross-side keys**: a write made on a side under an epoch that reaches the forked holder at its writer (an epoch with a box to it there, or one below it) is read by no party that side removed. A write under an epoch that does not reach the fork at its writer is shared: it counts on both sides, and each side's admins hand it to that side's holders as any content.
4. **Convergence**: same held commits and same trust set read alike.
5. **Locality**: a side changes nothing outside what names a defeated lowering.
6. **Stores serve every side**: a node keeping a unit unread takes, keeps and serves for each side what that side's own head admits, and no side removes what only another takes.
7. **No gain by a fight**: a party a side removed reads nothing of a thing by a grant that side made knowing the removal, until a holder of the thing on the party's own side writes that grant again (Roles and keys). A fight keeps a removed party what it had, at the nodes siding with it, and gives it nothing new to read.

## Why it holds
The walk runs with the trust set over every held grant write; exclusion never removes a part from it. Fork lowerings and the defeated come from that reading; exclusion is then one pass over fixed inputs, the least set closed under naming, read by neither step before it. Keys are side-blind: every box held at an epoch counts for Stale whether its commit waits or not, so exclusion decides what applies and what is encrypted under, never what a key opens.

An honest node holding a fight encrypts under an epoch that reaches the forked holder only where the epoch's rotation commit carries or records the lowering, or boxes at a keyset carrying it; each of those is excluded on the other side, so no history there ever carries it. Any other box to the forked holder is a box put later, stale on both sides.

Code: osis-perm `Paths::forks` (F and the defeated); engine `sides::defeat` into `Indexes::forks` and `Indexes::defeated` after each update, choice and open; `Core::keyset_names_held`, `cause_held`, `named_held` (a defeated name counts as not held; the other side's keysets of the forked holder are held invalid here, `Indexes::keysets_invalid_names`); `members::late_keysets`, `late_stale`, `left_out`. Tests: engine `rotation::tests_forks` (a randomized fork-story differential: no cross-side key leak, a grant's role on every side and its keys on none other, observers on one side reading alike with or without junk; fails with exclusion disabled or `late_stale` finding nothing) and its focused tests, `disputes::a_side_takes_in_nothing_naming_the_lowering_it_defeats`, `sides::tests::junk_signed_with_no_authority_joins_no_fight`.

## A box put later
A box at an epoch written by a commit other than the epoch's rotation commit: a grant's, a re-seal's, a tip add's, a reader box, a write over a box's key. **An epoch is of a side by its rotation commit alone.** A write names its epoch and nothing else of its readers, so the epoch's names are all a reader of the write can be sorted by. A box put later gives the epoch a reader none of its writes names: where it seals at a keyset naming a fork lowering, writes that follow under the epoch are one side's yet read as shared, and the other side's own grant of the forked holder hands them to the party the first side removed (`FG_waits`). Only the writer could part them again, by rotating.

So **a box put later naming a keyset that names a fork lowering its epoch does not name is stale**, at every node holding the fight, whichever side it reads (spec/keys.md §5 Stale):
- A node holding the fight puts none. Where it would (granting the forked holder, re-sealing it into an epoch made without it) the epoch leaves the holder out with nothing recorded, which is judged as a box at each of the holder's keysets: stale, so the role is rotated and the rotation commit boxes the holder. A grant makes that rotation in its own commit. The new epoch names the lowering and is excluded where it is defeated; its history hands the holder the shared epochs before it.
- A box put before its author held the fight, or by a hostile writer, blocks the epoch at every node once it holds the fight: each side rotates once, and neither writes under the epoch again (`FG_rule_ign`).
- A shared epoch stays shared: each side's rotations carry it, and each side's grant gives that side's party the shared writes and its own side's.
- The other side's epochs made without the forked holder are merged by a rotation, never re-sealed into. A rotation that cannot box the forked holder records it left out at each held keyset blocked at the rotator, its causes that side's lowering, so the other side never re-seals into them (`FG_waits_churn`).

Stale reads an epoch's own boxes, not those of epochs whose history gives it (reading through histories churns nowhere either, `FG_reach`). Who writes what the rule reads: the box, a writer of the thing or a holder of the epoch, either of which can already force one rotation with a box at a superseded keyset; the names, their rotators. A party the node's reading removed writes none validly, and the rule moves no exclusion, so a hostile box takes no epoch from either side.

## Roles and keys
A grant's role part ("X holds admin on T") names no lowering, its granter is valid on both sides, and X is one thing on both, so it stands everywhere. Its boxes seal at a keyset of X, which is one side's membership of X: it names that side and waits on the other. So on the other side X holds the role and no keys by this grant: nobody there seals X for it, and nothing done through the role gives keys either (Through the role, below). What that side's members of X can do there is what a role does without keys: lower holders of T, at nodes of their side.

**What it protects** (property 7). P removes Q from X, and Q backdates a removal of P. Every node with no order between the two (it first held both together) reads by Q's side until its user chooses (What leaks). Bob, who held P's removal first, grants X a role on Y. Were the grant to give keys on both sides, each such node holding Y's keys would seal X at Q's keyset in its next rotation or re-seal, with history: Q reads what was written on Y before Bob's grant and what those nodes write after, on a thing it never held, by backdating alone and with no user's act. As it is Q gets the role there and nothing to read until a holder of Y on its side writes X's grant again (any write of the tenure that is taken in, a lowering too, gives keys at the role it leaves). An app can warn a user granting to an account it holds a dispute on.

It protects nothing else. What Bob's side writes after the grant is kept from Q by exclusion alone; a node whose user sides with Q and grants gives Q what any admin of a side may give (What leaks, Shared epochs); and at nodes siding with it Q holds every role X holds, this one included.

Model: with the other side sealing its own keyset for the role (`Seal="reseal"`), `FG_reseal` fails `NoGain` (Bob writes and grants; Carol's next rotation boxes Q's keyset with history; Q reads Bob's write) and `FG_reseal_rest` passes every other invariant (`NoLeak`, `Quiet`, `LiveW`, `Kept`, `Readable`).

**The role stands** because taking it out with the box makes the walk read exclusion and exclusion read the walk: with two fights and one switch a node applies a lowering it also treats as defeated (`FW_two_strat`), and iterating the two to a fixpoint has none where a grant names the lowering it enables (`FW_self_fix`).

**Through the role**: a commit rests on the grants its stated path runs through, each as it stood when the commit applied, and gives keys only where they did.
- A grant write through a grant not taken in for keys is not taken in for keys (Build plan, The path clause).
- An epoch whose rotation commit's path runs through such a grant is not established: it waits, superseding nothing, and no node counts the role to rotate over such a grant (`FG_rot`). Not built (issues/forks-rotation-through-cross-side-grant.md). Without it Q rotates through the role, since rotating needs no secret; that side's nodes take the epoch in, write under it and add the earlier epochs to its history; Q, holding the secret it made, reads all of it (`FG_rot_take`).
- Nothing else gives keys by a role alone: a box, re-seal, reader box or history add hands on a secret its writer holds, and a writer holding one otherwise is any holder handing on a secret.

Cost: a thing whose only rotators on a side reach it through a grant made on the other side is not rotated on that side until a holder there grants again. Granting again is safe: the grant rotates, and the new epoch's history holds the shared epochs and that side's own.

## The store
A store on a side fails: in a direct fight the sides differ in validity before they differ in exclusion, so at a store on the removed party's side every rotation of the honest party is invalid and no head rule reading the store's side serves the honest side (`FT_text`). No user stands behind a store to notice and choose. So **a node keeping a unit unread judges each operation by every side of the fights it holds that keeps it a holder, and takes it where one side takes it whole**:
- **Head**: the head epochs of every side, each side's by its own reading and exclusion.
- **Stamp, open**: taken where the key is of some side's head. Role commits give where they give on some side.
- **Delete**: one side must have the signing key at its head and take the entry, by what admitted it: a stamp's or deposit's epoch, a role entry's commit (a record blob every side takes). An entry no side takes either may delete. A party deletes what its side stamped or inherited, never what only the other side takes. Either may delete entries stamped before the fight; the other side's readers log what they must hold again under their own stamps, so each side ends with its own copy and nothing loops.
- **Excluded parts** are pending for storage, deleted by no verdict; at a store a part waits only where every side excludes it.
- **Opens**: a member opened by any head sync key is of the head, so each side's readers open S there by their own side's head (sync's `Creds::heads`). An outdated open is served its epoch's superseding entries on every side, so a reader behind its side's head catches up there even where the store's own reading excludes its epoch.
- **Roles on the thing**: a peer holds a role on S's thing where it holds one on some side: it is answered Head and HeadMoved, and its outdated open is never served out while the fight stands.

A side exists only for a party that held the role before the fight, so each party keeps at a store what it had before being removed and no more: sync-level access (ciphertext, sizes, timing), stamped entries counting against the unit's caps, and deletes of what its side takes, for as long as the fight stands. Narrowing that by the store owner's choice is the fallback if the access proves a problem.

A side that removed the store's holder is not served there: the store's readings are the sides that give its things sync, and it keeps the unit and its sync secrets while one does.

Built: one view of each thing's readings (engine `sides::Readings`; notes/store-sides-design.md, One view): roles on a walk per side (`State::side_walks`, read in transactions by `rotation::role_here`), heads, keys taken in, lineage and gives by a trial switch per side (`Engine::trial_sides`), both over the trust assignments of the fights reaching the thing (`State::fights_reaching`), at most `SIDES_MAX` (64) per thing, those trusting fewest fights first (notes/arbitrary-values-table.md). Test: osis-sync `disputes::a_store_serves_every_side_of_a_fight_plain` (each side's readers served through the store, one of them caught up from three rotations behind, no cross-side key, a removed party's Delete of the other side's entries refused, and a store whose holder one side removed serving the other; fails with the store on its own reading, with any head key deleting, with one head sync key of the head, with a reader behind its side's head left unserved, or with the store's role read on its own reading alone).

Readers stay on their side: a reader serves and takes by its own head and keeps what it excludes like any waiting part. Convergence across a fork runs through nodes of one side and through stores (notes/convergence-design.md, Forks).

## Rules outside the subsystem
The subsystem is the walk wrapper (trust set, probes, F, defeated, the sides of a fight) and the sides store. It answers three questions: is this lowering a fork lowering here; is it defeated here; the readings of a thing. Outside it, five rules, three naming forks: excluded parts wait (spec/commits.md §4, names exclusion); Stale reads held boxes waiting or not and a box put later (spec/keys.md §5, names fork lowerings); every judgement of a unit made over its readings (spec/sync-store.md §3 Readings, names sides); taken in for keys (spec/keys.md §12) and the write-epoch header (spec/wire.md §4), both general. The walk has none.

## Rejected alternatives
- **Forks as a filter** (a node's sides pick a subset of held commits that reads as a history with no fight, every other rule running over it): which side a commit is on is its writer's local view, which nothing signed records, so the filter guessed it from names with a rule per naming path (16 fork-only rules outside the subsystem against 5 here). It also deleted its own inputs (dropping a filtered commit changed the filter, so readings depended on release history), and its fixpoint was not monotone (none or several).
- **An exact causal frontier** (each commit carries its author's causal heads): breaks locality; heads unbounded.
- **Per-thing or per-hop exclusion**: per hop is the trust set itself; per thing loses honest third parties' writes; neither reaches keys.
- **Stores on a side**: the honest side loses every store an arrival order or the removed party's first move takes (The store).
- **Excluding an epoch for a box at a keyset not taken in, or carrying it in no history**: takes the shared epoch, and what was written under it before the fight, from a side at a hostile writer's wish (`FG_exclude`, `FG_nocarry`).
- **A box put later stale by any name its epoch lacks** (no fork words; would close the race of a writer not yet holding the fight): most grants with history would rotate every role granted, boxing every holder, for a leak only a fight opens.
- **Reading the rule at sealing only**: leaks (`FG_sealer`).
- **A grant across sides giving keys on both** (each side sealing its own keyset of the holder; no path clause, no waiting rotation): no write made on a side since the fight leaks, but property 7 goes (Roles and keys, What it protects). Its worth rests on nodes reading by a side their user never chose: were a node with no order to read by neither side, the property would bind only users who chose, and this would be the simpler design.

## What leaks or stays open
- **Shared epochs**: a write under an epoch naming no fork lowering, made before the fight or after, counts on both sides, and an admin of either side may give its side's forked holder that history, including writes made on one side after the other side's rotation listed the epoch.
- **Races**: a box or epoch of the other side that has not reached a writer does not stop its write, as main's race of a keyset made without knowing a removal. A writer not holding the fight writes under an epoch holding a box put later, and the other side's history hands those writes on.
- **A backdated lowering reaches back to its stamp on its own side.**
- **No-order readers take the walk's side** (the backdater's); a node paired after the fight reads itself no member until its user chooses.
- **At a store**: each party keeps its pre-fight access while the fight stands, and a flood from either side can push the unit to its cap, where its oldest entries go whichever side stamped them. Past `SIDES_MAX` assignments of the fights reaching one thing (those the walk cannot apply whole count too) the sides trusting most fights are not served: their readers find that store refusing their stamps and their head, as at a store on the other side; a removed admin's backdated lowerings each add a fight, so its own side goes first. A side's rotator whose rotations a store holds unapplied past the reading-only per-author cap (`MAX_READING_PER_AUTHOR`, 64) leaves that side's head behind there.
- **Forced rotations**: a hostile writer, or one not holding the fight, may box the forked holder into a shared epoch, making it stale on both sides: one rotation per side per such box.
- **Costs carried**: the write-epoch header (about 40 bytes per thing per commit); one more rotation where a node knows a removal below a holder left out with nothing recorded; the one-side stall under Roles and keys.

## Models
core/test/tla/forks (README there: settings, results and controls), `../run.sh forkseed|forkstore|forkwalk|forkgrant|forksides`.
- `ForkSeed`: what a side excludes. Passes with a grant after the fight and with the race alone; three instances unfinished at 20-30M states. It predates A box put later (reads Stale through histories, rotates only when every current epoch is blocked) and needs bringing in line before those run again.
- `ForkStore`: a direct fight at a store; the every-side rule passes, every narrower head or delete rule fails (`FT_union_lineage`, deletes by lineage, passes too: the side rule less sibling heads).
- `ForkWalk`: exclusion never feeding the walk passes both worlds; the stratified reading and the fixpoint each fail one.
- `ForkGrant`: each side granting the forked holder, re-seals, a side learning of the fight late, a grant and a rotation through a grant across sides; the rule passes, the alternatives above fail.
- `ForkSides`: which sides a store serves under two fights, enumerated or stated by rotations (issues/store-sides-found.md).
Not modelled: the walk and its sides, switching, several nodes per side, depth past one holder, tip adds and reader boxes as boxes put later, caps and floods at a store.

## Build plan
The store after piece 5 (one view, holding blind to sides, entries of their epoch, the bound): notes/store-sides-design.md.

Left: a rotation through a grant not taken in for keys waits (Roles and keys, Through the role; issues/forks-rotation-through-cross-side-grant.md).

**Tip adds** need no rule of their own (checked against the code): Stale reads every box put by a commit other than the epoch's rotation commit, and every reader box counting there (`members::late_keysets`), so a tip add's box is judged wherever its epoch is current. A tip add boxes a dropped epoch, current at the adder only where its superseding rotation is excluded there; on the other side, where it may be current, a box naming the adder's side's keyset is stale, so that side rotates once and writes no more under it. What the box hands is the epoch's history, a shared epoch's being the leak already stated (What leaks, Shared epochs). Cost: one rotation on the other side per such tip add.

**The path clause**: a grant write is taken in for keys only where each grant its stated path runs through is as each stood when the write applied (spec/keys.md §12 Taken in for keys; `members::write_keyed`). Without it a member of X on the other side, holding the role by a grant made across sides, grants a third party Z, and that side's honest re-sealers seal Z with history (`FG_path_vacuous`). Each hop is read just before the write, so a later write on a hop, hostile or across sides, takes nothing from grants already made through it, and a holder's own rewrite of its grant rests on the grant before it. Model: `FG_path`, `FG_path_ign` pass (no honest side stalls: `ZLive`). Tests: engine `rotation::tests_forks::a_grant_through_a_grant_across_sides_gives_no_keys` (fails with the path not read), `a_grant_after_its_granter_rewrote_its_own_grant_gives_keys` (fails with a hop read at its newest write).

