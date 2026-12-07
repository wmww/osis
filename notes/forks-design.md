# Forks design: a fork as a filter
> Summary: Design study (modelled, not built): the simplest fork design that keeps the security property. A node's side selects which held commits exist for it, and every other rule runs unchanged over what exists; no rule outside the fork subsystem knows forks exist. Verdict, the subsystem's rules, what it deletes from today's design and from issues/forks.md, candidates rejected with their outside-rule counts, what users see, what still leaks, decisions for Tess.

Problem (Tess): an authority equivocating about its own past (two backdated handovers by one key; a thief's backdated removal of its remover) has no right answer from signed data alone (notes/disputes.md, What no conflict rule escapes). Forks answer it: each node keeps the story it held first. Property: a stolen or old key cannot take a thing over at nodes that held the honest history first, and nobody gets irrevocable control. Criterion: fork handling lives in one subsystem; count the rules outside it that must know forks exist (target zero).

## Verdict
**A fork is a filter on the held set.** The fork subsystem turns a node's sides into a set of held commits that do not exist for it. Validity, keys, re-seals, passing on, storage and sync run over what exists, as in a history with no fight. Tids never change.
- **Rules outside the subsystem that know forks: 0.** Two facts other rules produce without knowing why the subsystem reads them: a commit names, in its signed header, the read epoch it was written under (new field); a keyset carries every explicit lowering its rotator applied on its thing or below until raised (the built carrying, widened). One point to check at build: that a writer never deletes at a source a body the writer cannot judge (an absent commit is unjudged, as a body it cannot open).
- **Deletes from today's design**: the trust set inside the walk (§5.1 Trust set as a walk input: seeds and voiding move into the subsystem, which runs the plain walk), "no order, no side" and open disputes without a side, the keep rule's clause for the other side's contested write (the subsystem keeps it), spec/validity.md §5.4 Foreign and Box records (`keys.0` field 8 `sealed`; engine `rotation/members.rs` foreign paths, `rotation/tests_foreign.rs`, the foreign parts of `keys/src/epoch.rs`), notes/disputes.md Storage under a fork (never built) with core/test/tla/sides, ForkRot and ForkDepth.
- **Deletes from the proposal (issues/forks.md)**: Foreign as a status with its carve-outs (rule 4: established for reading, never current, newest, listed, superseding, due-making, encrypted under, boxed into, carried): a dropped epoch simply does not exist. Rule 5's separate grant field (a grant's box already names the keyset). Rule 6 (writes list fight lowerings). The walk's stratified grant drop. The source-head storage rule.
- **Kept**: detection, side records, choices, the listing API and CLI (engine `sides.rs`, osis `disputes.rs`, about 570 lines plus tests), moved off the walk's internals onto a wrapper around it. Against the rank branch (`binnacle-rank-build`, about 6,700 lines out), this keeps those and the stolen-node story's coverage; it deletes the Foreign code rank kept.
- **Model**: `core/test/tla/rotation/ForkFilter.tla` (README there, A fork as a filter): no cross-side leak, bounded rotations (3 per node), the pre-fork epoch in both sides' history, a grant to the forked holder after the fight, and switching pass (switching with X a holder from the start: no violation in 15.5M states, unfinished); each of five weakened rules fails a property.

## The subsystem
1. **Fights**: a dispute as today (spec/validity.md §5.3, Dispute): a held explicit lowering R whose trust would change the reading. Trusting R is now a filter: drop R's seeds and read the plain walk; where R does not apply even so, R is void and its seeds come back. Detection runs the plain walk over filtered sets; the walk has no trust input.
2. **Always a side**: every fight a node holds has a recorded side: its own lowering, else held first, else (no order: both arrived together, or a new node) the lowering the plain walk applies, recorded. A node holding both stories with no side would hold both sides' epochs and re-key forever (`FF_noclosure_quiet` is that state).
3. **The filter**: what does not exist at the node is the seeds of each lowering it sides with, then the closure: a commit naming a commit that does not exist does not exist (a keyset or epoch carrying it, an epoch or box naming a keyset that does not exist, an epoch listing one, a write whose header names one). Only seeds start the closure, so honest histories drop nothing, and a fight reaches back only to its first lowering (issues/forks.md rule 1 explains why not every lowering a flip changes).
4. **Evidence**: the subsystem keeps the contested lowerings (and what reading them needs) outside the held set, to list fights and offer the switch.
5. **Switching**: a choice changes the record; the filter's output changes; the rest re-reads as when commits arrive or leave. What newly exists and is missing is fetched by the ordinary rules; a node's own writes on the old side no longer exist there (they come back on switching back). A node's own epochs must drop like any other (`FF_switch_own` fails otherwise).

Why the closure holds: an honest node that has a side and knows a departure from a holder rotates before writing (the old epoch misses the departure), so its later epochs carry its side's lowering and its writes name them. The other side never uses them: it never lists, carries, re-seals into or passes on what does not exist there.

## Candidates
| Candidate | Outside rules that know forks | Verdict |
|---|---|---|
| Today (trust set in the walk, sides, Foreign by box records, storage under a fork) | walk, keys (Foreign, box records), keep rule, storage delete check (designed), sync re-pull: 5 | leaks: Foreign carries the other side's epochs in history boxes (issues/forks.md, What failed) |
| issues/forks.md proposal | walk (stratified drop), keys (rules 2-4), write validity (rule 5), writer's check (rule 6), storage source rule, keep rule: 6 | rule 6 open; Foreign carve-outs |
| Blunt sides (peers declare sides, no sync of the reach across) | sync, the reach computation, plus Foreign or a leak: 2 or more | an unaware relay carries one side's writes to the other; the filter gives this behaviour without a rule (the other side's commits do not exist, so they are neither kept nor served) |
| Freeze on dispute | walk or grant writes, every non-interactive node: 2 or more | rejected: a thief freezes every role change in the reach (its own removal from other things included), and stores never choose |
| Rank on top | 0 for forks, but 5 walk rules and account shapes | orthogonal: makes fights between different admins deterministic and leaves one key's self-equivocation as the only fight, but equal ranks cannot remove each other (irrevocable among peers) and each account needs a senior recovery holder. The filter does not need it. |
| Two things per fork | identity, references, units, inherited history | dropped (Tess: breaks every reference) |
| **Filter** | **0** | chosen |

## What users see
- Each node sees one version of each thing the fight reaches: its side's. Pre-fork content and history stay on both.
- A collaborator on the other side: their writes made after their side's first rotation vanish, and the user's own vanish for them. Their nodes still exchange bytes, but neither keeps nor serves the other's.
- A store keeps its own side's version of reached things; the other side syncs among its own nodes and stores. Things outside the reach are unaffected.
- A thief whose backdated removal arrives after the honest one: every node that held the honest one stays honest, and the thief keeps only what its own side writes.
- Switching shows the other version once it is fetched, and hides what the user wrote on the old side. Switching back restores it.

## What still leaks (each a violation of the strict model if built so)
- **A write under a shared epoch counts on both sides**: one whose writer never had to rotate (granting a holder into an existing epoch, then writing under it), or a hostile writer naming an old epoch. It shows no side. Only that epoch's existing holders read it, plus holders the other side grants explicitly; no automatic re-seal, since the closure drops the box. This is the proposal's "writer hiding its side" hole, now bounded to content readable by pre-fork co-holders. The model's `Clean` excludes these writes.
- The race: writes made before their writer held its side's lowering.
- A wrong default seals keys to the attacker (ground rule).
- A cover by one side at a shared store may delete a pre-fork body only the other side's readers need; their own nodes keep it. Purges and deletes by one side never reach the other.

## Cost
- Each filter change walks the component from scratch. A detection probe is a plain walk per candidate per update, against today's in-place switch. The listing cap stays (notes/disputes.md, Scan bound).
- Carried lowerings grow with the history below a thing while unraised, and readers above see the removals in holders below them (issues/forks.md, Costs seen).

## For Tess
1. **The filter shape and always a side** (a new node or no-order arrival takes the walk's reading, recorded). Alternative: no side until the user chooses. Then such a node must not rotate or write in the reach until it chooses, which is a writer rule outside the subsystem (count 1).
2. **Writes under a shared epoch count on both sides** (above). Alternative: a node with a side rotates before writing or granting anywhere in the reach, which is a writer rule (count 1) but makes "one side per party" hold for honest writers. Recommended: accept, and restate one side per party as "a write made under its side's epoch counts on that side only".
3. **Rank** stays on hold: forks do not need it, and it would bring irrevocability between equal ranks.

## Before building
Model the filter over the walk's detection (roles-model `paths`: the plain walk wrapped, the switching properties unchanged), several nodes per side, and stores (the unjudged-body check above). Then: the header epoch field (spec/wire.md §4), widened carrying (spec/crypto.md §4 Carried), the filter module in osis-perm's caller, and deleting the pieces listed in the verdict.
