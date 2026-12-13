# Forks: the principle
> Summary: How osis reads a fork (two lowerings each cutting the other off, neither author having seen the other): roles by the node's trust set (the walk, untouched); keys and content by one general integrity rule, a defeated lowering counting as not held, so what names it waits; a node keeping a unit in a blind store has no side and judges by every side. A box put later adds no name. Built: exclusion, switching as one input move, stores by every side, keys through a grant across sides. Models: core/test/tla/forks/README.md.

Rules: spec/validity.md §5 (trust set, sides, forks, exclusion), spec/keys.md §5 Stale and §12 (a box put later, taken in for keys), spec/commits.md §4 (excluded parts wait). How sides are detected, defaulted and chosen: notes/forks.md.

## The idea
A lowering spends its holder's authority: its list is its author's cut of what that holder did on the hop. Stamps are the author's to choose, so where two lowerings each cut the other off and neither author saw the other, the signed data admits two role timelines and nothing signed orders them (notes/forks.md, Why no top authority). Each node orders them by what it alone knows (its own acts, what it held first, its user's choice): that is its **side**, a reader's answer to "whose roles do I believe". It decides three things, in layers that never feed back:
1. **Roles**: the walk with the node's trust set, over every held grant write. Nothing below changes it.
2. **Keys and content**: a commit depends on the fork only through what it names. A valid part naming a lowering the side defeats, directly or through what it names, is **excluded**: it waits like a pending part. A part naming none means the same on every side: it is **shared**. A part step 1 judges invalid (its author removed on this side) is invalid, whatever it names: it is dropped as a removed writer's is, and judged again on a switch.
3. **Stores**: a node keeping a unit in a blind store reads and writes nothing in it. Everything it does there (take a stamp, admit an open, honour a delete) it does for a holder, and each holder has a side of its own. So it has no side there: it judges each operation by every side.

## The integrity rule
**Every commit signs what its meaning depends on, and is taken in only with what it names.** No fork words: exclusion is this rule with defeated lowerings counting as not held. Its clauses, all in the spec:
- a commit acts only along the path it states;
- a keyset is held only with the lowerings it carries and the left-out causes it records (spec/keys.md §5 Held keyset);
- a grant leaving its holder out records why, as a rotation does (spec/keys.md §12 Left out); an epoch leaving a holder out with nothing recorded is judged as boxing it at each of its keysets, so a node knowing a departure below that holder rotates (§11);
- an epoch is established only with its rotation commit, what that commit's path rests on, the epochs it lists, its history names and the keysets its boxes seal at (§9 Established);
- a grant gives keys only once its boxes, its records and the grants its path rests on are taken in (§12 Taken in for keys);
- a write names its epoch (spec/wire.md §4 field 7), the one use of an epoch that signs nothing else, and is taken in only under an epoch a held rotation commit takes in (a derived write: the mint admin's epoch it derives from), an invalid one too where nothing it names, by its keyset or the keysets its boxes seal at, is defeated (unbacked: never current, so nobody holding what made it invalid writes under it). A list, history box, box or snapshot's record, which anyone holding a secret may write, takes nothing in; the rotation commit is kept while a write names its epoch, so it can always be fetched (§9 Taken in for writes, spec/history.md §4 Kept for keys);
- a box put later adds no name (below).

**Names of an epoch**: the lowerings its keyset carries and the causes its records name, those of each keyset a box of its rotation commit at it seals at, and the names of each epoch it lists. An epoch naming a fork lowering is of the side that applies it; one naming none is shared.

**Sides of a node's forks**: spec/validity.md §5.2 Sides of its forks. A node reads by one of them; what it keeps in a blind store it judges by all of them.

## Properties
1. **No take-over at honest-first nodes**: a node that made, held first or chose a lowering reads it applied, whatever the stamps.
2. **No irrevocable control**: every side is a local answer; switching re-reads.
3. **No cross-side keys**: a write made on a side under an epoch that reaches the forked holder at its writer (an epoch with a box to it there, or one below it) is read by no party that side removed. A write under an epoch that does not reach the fork at its writer is shared: it counts on both sides, and each side's admins hand it to that side's holders as any content.
4. **Convergence**: same held commits and same trust set read alike.
5. **Locality**: a side changes nothing outside what names a defeated lowering.
6. **Stores serve every side**: a node keeping a unit in a blind store takes, keeps and serves for each side what that side's own head admits, and no side removes what only another takes.
7. **No gain by a fork**: a party a side removed reads nothing of a thing by a grant that side made knowing the removal, until a holder of the thing on the party's own side writes that grant again (Roles and keys). A fork keeps a removed party what it had, at the nodes siding with it, and gives it nothing new to read.

## Why it holds
The walk runs with the trust set over every held grant write; exclusion never removes a part from it. Fork lowerings and the defeated come from that reading; exclusion is then one pass over fixed inputs, the least set closed under naming, read by neither step before it. Keys are side-blind: every box held at an epoch counts for Stale whether its commit waits or not, so exclusion decides what applies and what is encrypted under, never what a key opens.

An honest node holding a fork encrypts under an epoch that reaches the forked holder only where the epoch's rotation commit carries or records the lowering, or boxes at a keyset carrying it; each of those is excluded on the other side, so no history there ever carries it. Any other box to the forked holder is a box put later, stale on both sides.

The other side's epoch (naming a lowering this side defeats), its rotation commit invalid here or not held, takes in no write, whether this node holds its secret or not and whatever lists or history entries name it. A part whose author this reading removed is invalid whatever its epoch.

Code:
- osis-perm `Paths::fork_lowerings` (F and the defeated); engine `sides::defeat` into `Indexes::forks` and `Indexes::defeated` after each update, choice and open.
- `Core::keyset_names_held`, `cause_held`, `named_held`: a defeated name counts as not held. A holder's keyset held only invalid is not taken in where its invalid bodies name a defeated lowering (`Core::keyset_excluded`, `Indexes::keysets_invalid_names`; spec/keys.md §5 Taken in).
- Taken in for writes: `RoleEpochs::settle_taken`, `apply::named_waits`, unbacked epochs `members::unbacked_taken` (`Indexes::sealed_invalid`: the keysets an invalid rotation commit's boxes name); invalid parts: `retention::drops_invalid`.
- `members::late_keysets`, `late_stale`, `left_out`.

Tests:
- engine `rotation::tests_forks`, one rule each: `a_box_at_the_other_sides_keyset_makes_its_epoch_stale` (fails with exclusion off); `a_box_put_before_the_fork_was_held_is_stale_once_it_is` and its neighbours (fail with `late_stale` finding nothing).
- `forks::a_side_takes_in_nothing_naming_the_lowering_it_defeats`, `sides::tests::junk_signed_with_no_authority_joins_no_fork`, `forks::late_choice_brings_back_what_the_default_dropped` (fails with exclusion judged before validity: the removed party's write waits instead of dropping).
- Taken in for writes (spec/keys.md §9; model `ForkIntake` `FI_rc*`, `FD_*`): osis `promises::a_write_on_one_side_reaches_that_side_alone`; engine `rotation::tests_forks::the_other_sides_epoch_takes_in_no_write` (fails with the names of the keyset or of its boxes' keysets not read), `the_other_sides_epoch_in_a_valid_snapshot_waits` (fails with an epoch lacking a rotation commit taken in), `a_made_up_derived_epoch_lets_no_write_in`, `a_reader_naming_the_other_sides_epoch_in_a_history_box_takes_nothing_in`, `a_write_waits_for_its_epochs_rotation_commit`, `a_write_two_rotations_back_keeps_its_epochs_rotation_commit`, `rotation::tests_derived::a_reader_granted_outside_the_mint_admin_reads_what_was_written_under_an_older_epoch_of_it`.
- The world's `sides_read_alike` checks properties 3 and 4 in the named fork tests and the random driver (`driver::FORKS`).

## A box put later
A box at an epoch written by a commit other than the epoch's rotation commit: a grant's, a re-seal's, a tip add's, a reader box, a write over a box's key. **An epoch is of a side by its rotation commit alone.** A write names its epoch and nothing else of its readers, so the epoch's names are all a reader of the write can be sorted by. A box put later gives the epoch a reader none of its writes names: where it seals at a keyset naming a fork lowering, writes that follow under the epoch are one side's yet read as shared, and the other side's own grant of the forked holder hands them to the party the first side removed (`FG_waits`). Only the writer could part them again, by rotating.

So **a box put later naming a keyset that names a fork lowering its epoch does not name is stale**, at every node holding the fork, whichever side it reads (spec/keys.md §5 Stale):
- A node holding the fork puts none. Where it would (granting the forked holder, re-sealing it into an epoch made without it) the epoch leaves the holder out with nothing recorded, which is judged as a box at each of the holder's keysets: stale, so the role is rotated and the rotation commit boxes the holder. A grant makes that rotation in its own commit. The new epoch names the lowering and is excluded where it is defeated; its history hands the holder the shared epochs before it.
- A box put before its author held the fork, or by a hostile writer, blocks the epoch at every node once it holds the fork: each side rotates once, and neither writes under the epoch again (`FG_rule_ign`).
- A shared epoch stays shared: each side's rotations carry it, and each side's grant gives that side's party the shared writes and its own side's.
- The other side's epochs made without the forked holder are merged by a rotation, never re-sealed into. A rotation that cannot box the forked holder records it left out at each held keyset blocked at the rotator, its causes that side's lowering, so the other side never re-seals into them (`FG_waits_churn`).

Stale reads an epoch's own boxes, not those of epochs whose history gives it (reading through histories churns nowhere either, `FG_reach`). Who writes what the rule reads: the box, a writer of the thing or a holder of the epoch, either of which can already force one rotation with a box at a superseded keyset; the names, their rotators. A party the node's reading removed writes none validly, and the rule moves no exclusion, so a hostile box takes no epoch from either side.

## Roles and keys
A grant's role part ("X holds admin on T") names no lowering, its granter is valid on both sides, and X is one thing on both, so it stands everywhere. Its boxes seal at a keyset of X, which is one side's membership of X: it names that side and waits on the other. So on the other side X holds the role and no keys by this grant: nobody there seals X for it, and nothing done through the role gives keys either (Through the role, below). What that side's members of X can do there is what a role does without keys: lower holders of T, at nodes of their side.

**What it protects** (property 7). P removes Q from X, and Q backdates a removal of P. Every node with no order between the two (it first held both together) holds X pending and reads nothing of it (notes/forks.md, Pending and ending). Bob, who held P's removal first, grants X a role on Y. Were the grant to give keys on both sides, each such node holding Y's keys would seal X at Q's keyset in its next rotation or re-seal, with history: Q reads what was written on Y before Bob's grant and what those nodes write after, on a thing it never held, by backdating alone and with no user's act. As it is Q gets the role there and nothing to read until a holder of Y on its side writes X's grant again (any write of the tenure that is taken in, a lowering too, gives keys at the role it leaves). An app can warn a user granting to an account it holds a fork on.

It protects nothing else. What Bob's side writes after the grant is kept from Q by exclusion alone; a node whose user sides with Q and grants gives Q what any admin of a side may give (What leaks, Shared epochs); and at nodes siding with it Q holds every role X holds, this one included.

Model: with the other side sealing its own keyset for the role (`Seal="reseal"`), `FG_reseal` fails `NoGain` (Bob writes and grants; Carol's next rotation boxes Q's keyset with history; Q reads Bob's write) and `FG_reseal_rest` passes every other invariant (`NoLeak`, `Quiet`, `LiveW`, `Kept`, `Readable`).

**It stays** whatever nodes with no order do. A removed party reading a thing granted after the fork is a bug (notes/principles.md), and held first can be gamed: a removed party gets its counter-removal, stamped after the honest removal and not listing it, to third nodes first (withholding stretches the window: notes/forks.md), so honest nodes side with it unknowingly. Making held-first nodes pending too would let any removed party pause the thing at every honest node for good. Model: `ForkUndecided` `U_reseal_gain` fails `NoGain` through such a node as `FG_reseal` does.

**The role stands** because taking it out with the box makes the walk read exclusion and exclusion read the walk: with two forks and one switch a node applies a lowering it also treats as defeated (`FW_two_strat`), and iterating the two to a fixpoint has none where a grant names the lowering it enables (`FW_self_fix`).

**Through the role**: a commit rests on the grants its stated path runs through, each as it stood when the commit applied, and gives keys only where they did.
- A grant write through a grant not taken in for keys is not taken in for keys (The path rules, below).
- An epoch whose rotation commit's path runs through such a grant is not established: it waits, superseding nothing, and no node counts the role to rotate over such a grant beyond what it takes in for keys of it (`FG_rot`; The path rules, below). Without it Q rotates through the role, since rotating needs no secret; that side's nodes take the epoch in, write under it and add the earlier epochs to its history; Q, holding the secret it made, reads all of it (`FG_rot_take`).
- Nothing else gives keys by a role alone: a box, re-seal, reader box or history add hands on a secret its writer holds, and a writer holding one otherwise is any holder handing on a secret.

Cost: a thing whose only rotators on a side reach it through a grant made on the other side is not rotated on that side until a holder there grants again. Granting again is safe: the grant rotates, and the new epoch's history holds the shared epochs and that side's own.

## The store
A store on a side fails: in a direct fork the sides differ in validity before they differ in exclusion, so at a store on the removed party's side every rotation of the honest party is invalid and no head rule reading the store's side serves the honest side (`FT_text`). No user stands behind a store to notice and choose. So **a node keeping a unit in a blind store judges each operation by every side of the forks it holds that keeps it a holder, and takes it where one side takes it whole**:
- **Head**: the head epochs of every side, each side's by its own reading and exclusion.
- **Stamp, open**: taken where the key is of some side's head. Role commits give where they give on some side.
- **Delete**: one side must have the signing key at its head and take the entry, by what admitted it: a stamp's or deposit's epoch, a role entry's commit (a record blob every side takes). An entry no side takes either may delete. A party deletes what its side stamped or inherited, never what only the other side takes. Either may delete entries stamped before the fork; the other side's readers log what they must hold again under their own stamps, so each side ends with its own copy and nothing loops.
- **Excluded parts** are pending for storage, deleted by no verdict; at a store a part waits only where every side excludes it.
- **Opens**: a member opened by any head sync key is of the head, so each side's readers open S there by their own side's head (sync's `Creds::heads`). An outdated open is served its epoch's superseding entries on every side, so a reader behind its side's head catches up there even where the store's own reading excludes its epoch.
- **Roles on the thing**: a peer holds a role on S's thing where it holds one on some side: it is answered Head and HeadMoved, and its outdated open is never served out while the fork stands.

A side exists only for a party that held the role before the fork, so each party keeps at a store what it had before being removed and no more: sync-level access (ciphertext, sizes, timing), stamped entries counting against the unit's caps, and deletes of what its side takes, for as long as the fork stands. Narrowing that by the store owner's choice is the fallback if the access proves a problem.

A side that removed the store's holder is not served there: the store's readings are the sides that give its things sync, and it keeps the unit and its sync secrets while one does.

A node holding a thing pending (spec/validity.md §5.2 Pending) judges it the same way. Built through one view of each thing's readings: notes/forks-store.md.

Readers stay on their side: a reader serves and takes by its own head and keeps what it excludes like any waiting part. Convergence across a fork runs through nodes of one side and through stores (notes/convergence-design.md, Forks).

## Rules outside the subsystem
The subsystem is the walk wrapper (trust set, probes, F, defeated, the sides of a fork) and the sides store. It answers three questions: is this lowering a fork lowering here; is it defeated here; the readings of a thing. Outside it, five rules, three naming forks: excluded parts wait (spec/commits.md §4, names exclusion); Stale reads held boxes waiting or not and a box put later (spec/keys.md §5, names fork lowerings); every judgement of a unit made over its readings (spec/sync-store.md §3 Readings, names sides); taken in for keys (spec/keys.md §12) and the write-epoch header (spec/wire.md §4), both general. The walk has none.

## Rejected alternatives
- **Forks as a filter** (a node's sides pick a subset of held commits that reads as a history with no fork, every other rule running over it): which side a commit is on is its writer's local view, which nothing signed records, so the filter guessed it from names with a rule per naming path (16 fork-only rules outside the subsystem against 5 here). It also deleted its own inputs (dropping a filtered commit changed the filter, so readings depended on release history), and its fixpoint was not monotone (none or several).
- **An exact causal frontier** (each commit carries its author's causal heads): breaks locality; heads unbounded.
- **Per-thing or per-hop exclusion**: per hop is the trust set itself; per thing loses honest third parties' writes; neither reaches keys.
- **Stores on a side**: the honest side loses every store an arrival order or the removed party's first move takes (The store).
- **Excluding an epoch for a box at a keyset not taken in, or carrying it in no history**: takes the shared epoch, and what was written under it before the fork, from a side at a hostile writer's wish (`FG_exclude`, `FG_nocarry`).
- **A box put later stale by any name its epoch lacks** (no fork words; would close the race of a writer not yet holding the fork): most grants with history would rotate every role granted, boxing every holder, for a leak only a fork opens.
- **Reading the rule at sealing only**: leaks (`FG_sealer`).
- **A grant across sides giving keys on both** (each side sealing its own keyset of the holder; no path clause, no waiting rotation): no write made on a side since the fork leaks, but property 7 goes (Roles and keys, What it protects). Its worth rests on nodes reading by a side their user never chose, which held first allows whatever a node with no order does (Roles and keys, It stays).

## What leaks or stays open
- **Shared epochs**: a write under an epoch naming no fork lowering, made before the fork or after, counts on both sides, and an admin of either side may give its side's forked holder that history, including writes made on one side after the other side's rotation listed the epoch.
- **Races**: a box or epoch of the other side that has not reached a writer does not stop its write, as main's race of a keyset made without knowing a removal. A write under the rotation of a party this side removed, made before its writer held the removal, is taken in here (the epoch is unbacked, spec/keys.md §9) unless the epoch names a lowering this side defeats (a rotation by the other party of a thing the forked holder holds boxes it at that party's side's keyset, so names it), and its rotator reads it as before. A writer not holding the fork writes under an epoch holding a box put later, and the other side's history hands those writes on.
- **A backdated lowering reaches back to its stamp on its own side.**
- **No-order readers read nothing** of the forked thing and what it holds roles on until their users choose (notes/forks.md, Pending and ending); a node paired after the fork reads itself no member until its user chooses.
- **At a store**: each party keeps its pre-fork access while the fork stands, and a flood from either side can push the unit to its cap, where its oldest entries go whichever side stamped them. Sides past `SIDES_MAX`, and a side's head held back by the reading-only per-author cap, go unserved there (notes/forks-store.md; issues/store-sides-found.md).
- **Forced rotations**: a hostile writer, or one not holding the fork, may box the forked holder into a shared epoch, making it stale on both sides: one rotation per side per such box.
- **A backdated re-write**: a holder of admin with no keys on a side may re-write an epoch of that side stamped before its rotation commit, becoming its rotation commit there: the epoch waits on that side (issues/backdated-rewrite-takes-an-epoch.md).
- **Costs carried**: the write-epoch header (about 40 bytes per thing per commit); one more rotation where a node knows a removal below a holder left out with nothing recorded; the one-side stall under Roles and keys; where every admin of a thing on a side reaches it only through a grant across sides, its rotations there above the cap wait until a holder grants again.

## Models
core/test/tla/forks/README.md: each model's settings, results, controls and what it leaves out. Not modelled anywhere: the walk and its sides, switching, several nodes per side, depth past one holder, caps and floods at a store.

## The path rules
**Tip adds** need no rule of their own: Stale reads every box put by a commit other than the epoch's rotation commit, and every reader box counting there (`members::late_keysets`), so a tip add's box is judged wherever its epoch is current. A tip add boxes a dropped epoch, current at the adder only where its superseding rotation is excluded there; on the other side, where it may be current, a box naming the adder's side's keyset is stale, so that side rotates once and writes no more under it. What the box hands is the epoch's history, a shared epoch's being the leak already stated (What leaks, Shared epochs). Cost: one rotation on the other side per such tip add.

**The path clause**: a grant write is taken in for keys only where each grant its stated path runs through is as each stood when the write applied (spec/keys.md §12 Taken in for keys; `members::write_keyed`). Without it a member of X on the other side, holding the role by a grant made across sides, grants a third party Z, and that side's honest re-sealers seal Z with history (`FG_path_vacuous`). Each hop is read just before the write, so a later write on a hop, hostile or across sides, takes nothing from grants already made through it, and a holder's own rewrite of its grant rests on the grant before it. Model: `FG_path`, `FG_path_ign` pass (no honest side stalls: `ZLive`). Tests: engine `rotation::tests_forks::a_grant_through_a_grant_across_sides_gives_no_keys` (fails with the path not read), `a_grant_after_its_granter_rewrote_its_own_grant_gives_keys` (fails with a hop read at its newest write).

**The rotation path**: an epoch is judged by its rotation commit alone, and waits where that commit's stated path is not taken in for keys as it stood when the commit applied (spec/keys.md §1 The rotation commit of, §9 Established).
- "May rotate" counts each grant at most at its seal cap, and a keys-only role commit states its path over the capped grants, so an honest rotator's epoch never waits for its own path.
- Nothing stands in for the rotation commit. A snapshot's record names a commit by a dot its writer chose, so it names only what to fetch. Judging a snapshot or re-write in its stead leaves a reader on a side its writer never held waiting for good, and reading the rotation commit off a record's dot lets a keyless admin take its own epoch in (`ForkIntake`). So a current epoch's rotation commit stays kept and must-hold (spec/history.md §4 Kept for keys).
- Code: `apply::keys::refresh_intro`, `HeldKeyset::rotations`, `members::commit_rests`; caps `members::caps_into`, `departures::may_rotate`, `write::keys_path`; kept `retention::rotation_keeps`. The judgement reads indexes alone (`Indexes::sealed`, `Indexes::out_causes`), so it runs inside the epochs view.
- Tests (engine `rotation::tests_forks`): `a_rotation_through_a_grant_across_sides_gives_no_keys` (fails with the path not read: Carol takes a's write epoch in and history-adds to it), `a_grant_across_sides_counts_for_rotating_at_its_keys` (fails with may-rotate uncapped), `a_rotation_states_a_path_taken_in_for_keys` (fails with the path stated for the full role), `a_grant_raised_across_sides_rotates_at_its_keys` (fails with the path read at each grant's full role: the rotator's own epoch waits and its every upkeep rotates again), `a_snapshot_through_a_grant_across_sides_keys_nothing` (a hostile snapshot keys nothing without the rotation commit), `a_snapshot_dot_names_no_rotation_commit` (fails with the rotation commit read off the earliest record's dot), `a_rewritten_epoch_through_a_grant_across_sides_keys_nothing` (a re-write held without the rotation commit is judged as one), `an_epoch_keyed_by_a_snapshot_alone_holds_up_nothing` (fails with a snapshot's path judged in the rotation commit's stead: a reader whose view its writer lacked waits for good).
