# Forks design: a fork as a filter
> Summary: Design (being built on branch `forks-build`; Build state lists what is in and what is left): the simplest fork design that keeps the security property. A node's side selects which held commits exist for it, and every other rule runs unchanged over what exists; no rule outside the fork subsystem knows forks exist. Verdict, the subsystem's rules, what it deletes, candidates rejected with their outside-rule counts, what users see, what still leaks, build state.

Problem (Tess): an authority equivocating about its own past (two backdated handovers by one key; a thief's backdated removal of its remover) has no right answer from signed data alone (notes/disputes.md, What no conflict rule escapes). Forks answer it: each node keeps the story it held first. Property: a stolen or old key cannot take a thing over at nodes that held the honest history first, and nobody gets irrevocable control. Criterion: fork handling lives in one subsystem; count the rules outside it that must know forks exist (target zero).

## Verdict
**A fork is a filter on the held set.** The fork subsystem turns a node's sides into a set of held commits that do not exist for it. Validity, keys, re-seals, passing on, storage and sync run over what exists, as in a history with no fight. Tids never change.
- **Rules outside the subsystem that know forks: 0.** Two facts other rules produce without knowing why the subsystem reads them: a commit names, in its signed header, the read epoch it was written under (new field); a keyset carries every explicit lowering its rotator applied on its thing or below until raised (the built carrying, widened). One point to check at build: that a writer never deletes at a source a body the writer cannot judge (an absent commit is unjudged, as a body it cannot open).
- **Deletes from today's design**: the trust set inside the walk (seeds and voiding move into the subsystem, which runs the plain walk), "no order, no side" and open disputes without a side, the keep rule's clause for the other side's contested write (the subsystem keeps it), Foreign keysets and box records (done), storage under a fork (never built; done).
- **Kept**: detection, side records, choices, the listing API and CLI (engine `sides.rs`, osis `disputes.rs`, about 570 lines plus tests), moved off the walk's internals onto a wrapper around it. Against the rank branch (`binnacle-rank-build`, about 6,700 lines out), this keeps those and the stolen-node story's coverage; it deletes the Foreign code rank kept.
- **Model**: `core/test/tla/rotation/ForkFilter.tla` (README there, A fork as a filter): no cross-side leak, bounded rotations (3 per node), the pre-fork epoch in both sides' history, a grant to the forked holder after the fight, and switching pass (switching with X a holder from the start: no violation in 15.5M states, unfinished); each of five weakened rules fails a property.

## The subsystem
1. **Fights**: a dispute (spec/permissions.md §5.4 Dispute): a held explicit lowering R whose trust would change the reading. Trusting R is now a filter: drop R's seeds and read the plain walk; where R does not apply even so, R is void and its seeds come back. Detection runs the plain walk over filtered sets; the walk has no trust input.
2. **Always a side**: every fight a node holds has a recorded side: its own lowering, else held first, else (no order: both arrived together, or a new node) the lowering the plain walk applies, recorded. A node holding both stories with no side would hold both sides' epochs and re-key forever (`FF_noclosure_quiet` is that state).
3. **The filter**: what does not exist at the node is the seeds of each lowering it sides with, then the closure: a commit naming a commit that does not exist does not exist (a keyset or epoch carrying it, an epoch or box naming a keyset that does not exist, an epoch listing one, a write whose header names one). Only seeds start the closure, so honest histories drop nothing, and a fight reaches back only to its first lowering (not to every lowering a flip changes: a backdated lowering voids every later lowering by its target, honest pre-fork ones included, whose keysets would then drop on its side).
4. **Evidence**: the subsystem keeps the contested lowerings (and what reading them needs) outside the held set, to list fights and offer the switch.
5. **Switching**: a choice changes the record; the filter's output changes; the rest re-reads as when commits arrive or leave. What newly exists and is missing is fetched by the ordinary rules; a node's own writes on the old side no longer exist there (they come back on switching back). A node's own epochs must drop like any other (`FF_switch_own` fails otherwise).

Why the closure holds: an honest node that has a side and knows a departure from a holder rotates before writing (the old epoch misses the departure), so its later epochs carry its side's lowering and its writes name them. The other side never uses them: it never lists, carries, re-seals into or passes on what does not exist there.

## Candidates
| Candidate | Outside rules that know forks | Verdict |
|---|---|---|
| Today (trust set in the walk, sides, Foreign by box records, storage under a fork) | walk, keys (Foreign, box records), keep rule, storage delete check (designed), sync re-pull: 5 | leaks: Foreign carries the other side's epochs in history boxes |
| Side-bound writes (a rejected proposal: Foreign by carried contested lowering, grants naming a holder keyset, writes listing fight lowerings) | walk (stratified drop), keys (rules 2-4), write validity (rule 5), writer's check (rule 6), storage source rule, keep rule: 6 | rule 6 open; Foreign carve-outs |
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
- Carried lowerings grow with the writer and admin lowerings below a thing while unregained, and readers above see those removals in holders below them (a reader's removal stays hidden).

## Build state
Spec: spec/permissions.md §5.4 (the filter, always a side, void, keep, switch, listing), spec/wire.md §4 field 7 (a group's write epoch), spec/crypto.md §4 Carried lowerings (widened). Tess answered the three questions this note asked: always a side; a write under a shared pre-fork epoch counts on both sides; rank stays on hold.

**In** (branch `forks-build`):
- Foreign and box records gone: the Foreign and Box records rules of spec/crypto.md §4, `keys.0` field 8, keys foreign marks, the engine's foreign walk, box-record index and its tests. Models gone: core/test/tla/sides, ForkRot, ForkDepth, ForkCarry; the side-bound writes proposal.
- The write epoch: `Header::epochs`, written by `write::write_epochs` (the epoch `Core::seal_epoch` gives per thing written); read by nothing yet.
- Carried lowerings widened: `departures::carried` carries every applied explicit lowering of a writer or admin on the thing or below it, judged on the lowered grant's own target (before: on the rotated thing), not regained there. A reader's removal still travels nowhere (`reader_removal_stays_below_spec_crypto_4`).

- Model (roles-model `paths`): `View` carries sides (`with`, `against`, the held-first marks `first`) in place of the trust set; `judge` filters (`Filter::Commits`: seed commits whole; control `-parts`: seeds into the walk's drop set, as the trust set did), runs the plain walk over what exists, redoes void from scratch. `record` gives every dispute a side (own, held first, else against; the no-order nodes against alone); `choose` changes one record (control `-cascade`). Properties `no leak` and `switch`. The counter-removal (F5), "cannot stand beside" and the keys layer (`rotations`, `Withdraw`) went, with their controls and hand worlds. held-model passes; osis-perm's differentials fail until step 2 (its walk still seeds by part).

**Open** (the model's story fails under the rule; `-- 2000 paths`: liveness 9,561, quiet 476, alike 201, dispute 13, safety 12, removal 7, own path 6; `paths-parts` fails only `no leak` and alike 64 in worlds 221, 1694, unexplained):
- **Seed commits whole lose the collateral grantee** (cause checked, world 4): R's seeds include honest writes the remover never received (X's pre-theft pairing of N5). The plain walk drops them but counts them as re-grant points (notes/write-path.md §1 C2, first by right), so N5's writes before H re-grants it stand. Taken out whole, they do not exist on R's side: those writes are invalid at every node siding with R (liveness), and since that changes valid deltas, an honest removal is a dispute in an honest history (quiet: an own removal becomes one only through this loss). The assumption that failed: "only seeds start the closure, so honest histories drop nothing". Narrowing the seed commits to those the walk with no side applies made it worse (removal, safety). Needs a design answer before step 2: C2 under the filter, or seeds by part with the filter for keys alone.
- **Partial holders** (cause guessed, worlds 784, 834, 1949, node RD2): an honest removal sided with is void at RD2, which holds X's honestly stamped removal of H (`Setup::x_first`) without what makes it a dispute there; passes under `-parts`.
- Held first can side with another party's lowering whose seeds include the node's own writes; they stop existing there (`a_redundant_honest_lowering_is_what_takes_a_backdated_one`: N5's grant to B, unobserved).

**Left**, in order (the engine still runs the trust set in the walk, now with no Foreign: a fork on a holder leaks across sides and re-keys until the filter lands):
1. **Model first**: answer Open, then the story green under the rule with `-parts` and `-cascade` failing (`each_fix_is_needed_plain`), several nodes per side.
2. **perm**: the walk loses its trust input (`settle(trust, switched)`, `set_trust`, `trust`, `void_trusted`, D seeded by trusted writes). A query `seed_commits(R)` over the held parts stays. A fork module in osis-perm (inside the coherence rule's allowed sites) wraps `Timeline`: given sides and a `names` relation it computes the filtered set (seeds, against, closure, void to a fixpoint) and runs detection by taking seed commits out and back (`Paths::forget`/`add`), replacing the `set_trust` switch.
3. **engine names index**: per held commit, the commits it names: carried lowerings (`KeysetRec::lowerings`), the writing commit of each keyset a box names or a keyset lists (`ix.keysets`), the writing commit of each header write epoch; and its reverse, so a newly filtered commit finds what names it.
4. **engine sides.rs**: defaults own / held first / else against (no more "no side"); a durable filtered set (commit IDs and the epochs their keysets write), so a filtered commit dropped from the store still filters what names it; a filtered commit leaves the held set by the forget path (R kept as evidence), and one arriving is dropped at ingest without a fault; un-filtered ones are fetched by pulling anew the reach (`Held::reach`). Drop the counter-removal and "cannot stand beside" (the spec no longer has them).
5. **Check at build**: no Delete at a source of a body the node does not judge (an absent commit is unjudged, like one it cannot open): read osis-sync's delete path for entries `known` lists that this node never held.
6. **osis API**: `disputes` lists recorded sides (with/against); `choose_side` sets one.
7. **Tests**: the stolen-node story (engine `disputes.rs`) under the filter: no cross-side leak at Y, bounded rotations, pre-fork history at later holders on both sides, a grant to the forked holder after the fight; the oracles in notes/disputes.md Testing restated over sides.
8. Delete the remote branch `binnacle-rank-build` once the filter lands.
