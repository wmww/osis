# The keys branch
> Summary: Where `ballast-simple-keys` stands before it lands: what is built, what is left, and what checks each thing main's engine tests checked. It goes when the branch lands.
> Priority: normal
> Tags: keys, perm, sync, tests

The design: spec/keys.md, spec/permissions.md, spec/sync-judgement.md §2, spec/sync-opens.md, spec/sync-store.md; why: notes/keys.md; models: core/test/tla/keys/README.md. What landing needs: notes/priorities.md. What it leaves open: issues/keys-after-the-build.md.

## 0. The branch `ballast-simple-keys`
Every crate is on the new design, with its tests. How each part is built: notes/engine-roles.md, notes/engine-lost-access.md, notes/node-closure.md, notes/sync.md and its index.

### Step 5: the API and above
**Done**: core/osis, libs/account, libs/chat, libs/kit, cli, app, app/android, core/bench and the fuzz targets, with their tests; every promise has one. By hand: two apps share, edit, remove and rejoin by a link; the dogfood rehearsal with both binaries and a shared node, restarts included.

### Before landing
- Run by hand: `forks::a_store_serves_every_side_of_a_fork_plain` (osis-sync) with OSIS_FULL=1.
- What each of main's sync tests was, and what checks its rule now, is in the commit messages by name.
- Not tested in the engine: `take_unresolved`; that a challenge set lacking a key is not sent.

### The engine's tests: what main's checked, and where it stands
From each deleted file of main's core/engine, the properties not about the old keys, each with where it is checked again. Files are under core/engine/tests/it. "Read off": not reached again, with why or what is owed.

| main's file | checked again | read off |
|---|---|---|
| crash, corrupt, failed_reads, apply/tests_failed_writes, tests_faults, tests_steps | `faults`, over one list of operations | owed: a fault at a step's own end, outside any unit's work |
| shred, resnapshot, retention/tests_carried, tests_forged, `retention::tests` | `history::erased`, every `check` (a search of the store), `history::kept`, the pairs "paged", "paged set" | owed: misnamed purge authors |
| destruction | `history::needed`, `history::paths` (a close), `history::removals` (one that falls), the pairs "destroyed" | |
| scale, thing_cost, caches' counts | `counts`, `pages` (a fill) | owed: absolute bytes of a thing and a small commit; memory held by ephemeral lists |
| step_time, memory, caches | - | by hand; owed: damaged caches rebuilt at an open |
| listing, notifications, edits | the listener in `check`, `history::signals`, `values` (pages of commits, when a thing changed, strongs not held) | owed: an own invalid write shown to its author, `final` |
| setting, expiry_model, covers | `history::kept`, `history::rules`, `history::holding`, `refusals`, the pairs | |
| `compact`, `freed` (unit tests) | `compaction` | judgements that wait for a tree node not held |
| write, encodings, tests_paged | `pages` (forged trees, waits, failed writes), `history::paged` (a history whole and in pages), `history::parts`, `values` (texts, lists and maps against plain ones, every kind written by two at once, repair of lost chunks) | |
| refs | `history::holding`, the listener's backlinks, `values::what_counts_as_a_reference` | |
| receive, waits, parts, carriers, outside, order | `waits`, `check`'s ways | a later build reading what it parked: no build here is older than another. `waits::redeliver`'s unit tests: what sync opens again is osis-sync's to check |
| closure, own_things, accounts | `history::needed`, `history::holding`, `keys::retained`, `keys`, `counts` | pulled anew: the harness fetches again what the engine names, and no history reads otherwise |
| sessions | `faults::two_live_copies_of_one_store_converge` | |
| validity, role_paths, evidence, apply/tests_validity | `history::paths`, `history::removals`, `history::hostile`, `keys::stated`, `keys::withheld`, `refusals`; osis-perm's `paths::` for verdicts | the old keys' roles; which evidence a unit carries, gone with the units of certificates (logs: `keys::used`, `keys::peers`) |
| forks, `sides` (unit tests) | `keys::sides`, `history::removals`; osis-perm | epochs resting on the other side's removals |
| apply/tests_addenda | `history::addenda`, `history::removals`, `keys::sides` | |
| flows, finalize, key_grants, facade, pairing | `keys::links`, `keys::finalize`, `keys::retained`, `history::paths` (may-grant, `until`), `refusals` (the last admin) | rotation, boxes and deposits of the old keys. Owed: a thing with several key actors signing as it |

**How the histories were driven**: a thrown-away generator of 1,000 random histories of grants, removals, lowerings, closes, destructions, strongs, purges, settings, snapshots and undos by three writers over a thing, a team and a box. No rule was found wrong by it. Two faults were found and fixed, both by hand-written tests: a destroyed actor had its roles again at a node holding it as a log alone, and a snapshot of a setting kept itself for good (main's too).

**Planted faults** (tools/plant_sites.py, at random; each run against the engine's tests but the pairs table and, on main, rotation's tests):

| where | planted | caught as the tests stood | with the tests added for what it showed |
|---|---|---|---|
| the engine outside `keys/` | 60 | 19 | 27 |
| of those, the 47 places main has too | 47 | branch 15, main 18 | branch 21 |
| `keys/` and engine/roles.rs | 20 | 4 | 7 |

- The last column is no new measure: those tests were written knowing the faults.
- Main alone still catches two: an answer kept from a later time given for an earlier one (`held.rs`, `Now::at`; a unit test of main's), and one that costs work alone.
- Of the rest missed on both, most skip or repeat work. Not checked by any engine test and worth a look: the entries sync asks the engine about (`per_unit/facts.rs` `holds_entry`, `unit_body`; `per_unit/own.rs`; whether an ask that ended stays so, `waits/missing.rs`), left to osis-sync's tests.
- In `keys/` the misses are guards another check repeats, or turn on a commit only a hostile writer signs: a key added at one that does not rest on its ends, a removal saying retain counted as a grant of read (`granted_by`). No engine test signs either.

## 2. To build before landing: whom a key is boxed for is shown only where it divides
The spec has it (spec/keys.md §1, §3; spec/sync-judgement.md Who is shown whom, §2 Reach, Evidence, Logs; spec/wire.md §7 `keys.0`, `seals.0`). The code does not. Closes issues/key-boxes-name-unused-actors.md and issues/fork-inside-an-unused-actor.md. Model: core/test/tla/keys/nested_fork.py.

**One rule**: what a key's boxes are sealed to is a part of its own, `seals.0`. Who holds a thing holds it. An actor's log shows it only where a key so sealed does not count, or is frozen, in a reading the node holds; the follower then follows the log of the thing named and counts as a holder does. Nothing is written for it.

**To change**
- osis-schema, osis-keys: `Keys.sealed_to` becomes the aspect `seals.0`; closed marks become `Keys.closed` (they were `sealed_to` entries with no key). `well_formed`, `Said::of`, `closed`, `needs_write`, `KeyWriter` (what it writes), `Ring::open` (reads seals beside secrets). A box with no seal, or a seal with no box, where both parts are held, is not there (it was bad input of one part).
- engine keys/mod.rs `Part`: the seals; `read_roles`, `rests`, `stranded_by` read them from there. A commit held without `seals.0` is read with no box.
- closure/units.rs `log_parts`: `seals.0` by the one test (a key it names does not count or is frozen in a reading held, any side of a held fork). Reach (`reached_by`, `key_world`) goes by seals held. A log named in a shown seal is served as the log that shows it.
- per_unit `carried`: under the units of a thing X that reads M and is read by it, M's unspent `seals.0` parts, sealed for X's readers.
- Drop: the property text and tests that say a follower sees the thing actors boxed at an actor's keys.

**What a follower or store reads the seals for today, and what replaces each**
| read for | after |
|---|---|
| whether a key of M counts or is frozen by what it is sealed to (keys §1) | the seals, shown exactly where that is so |
| Reach, and so which logs it follows | grants shown as evidence, and shown seals |
| leads back, when sealing X to M (keys §6) | only a writer of an X that itself reads M needs it; it reads M, and is given the seals under X's units |
| a rotation owed of M (keys §4) | nothing: only M's writers owe one, and they hold M |
| what is unspent of N's keys (keys §9) | per node, as today: a follower keeps what a seal it holds names |
| bad input of `keys.0` against `secrets.0` | judged where both parts are held; a follower never held `secrets.0` |
| a challenge to M's keys (sync-opens §2) | M's current keys, by `keys.0`; one set per side once the fork is held |

**Tests, by property** (each hostile case fails with its rule undone)
1. *Not named*: a thing actor boxed at M's keys that never acted is named in nothing a follower or a store of T holds; the world of `hostile::a_member_is_shown_where_it_acts`, asserting on bytes held.
2. *The fork inside* (the issue's engine world): N in M forked, M rotated on each side by its own writers; the writer of T above, once it met a holder of M that holds the fork, holds N's fork, counts its side's key of M alone, rotates T once, and whom its side removed opens no key of T made after. Before it met one it counts both, as a node that has not heard.
3. *A liar holding back* (hostile): one of two holders of M shows the keys and never the seals; the follower rests as in 2 through the other.
4. *A false seal* (hostile): a writer of M seals its key, by its word, to a key of a thing that does not count; holders and followers count alike (the part is shown), and one honest rotation of M ends it.
5. *A needless showing* (hostile): a holder of M offers `seals.0` of keys nothing divides; a follower does not take it, and no store does.
6. *A ring through a follower*: X reads M and M reads X, a writer of X that does not hold M; after a removal in M it leaves M out of X's new key until M has moved on (keys §6), as a holder of both does.
7. *Counts alike*, again: follower and holder of M hold the same current keys after every step, with seals hidden.

**Cost**: one aspect more in a rotation's commit (a header entry, about 50 bytes, and a section); no commit and no rotation more than today. `named` (a writer of M names N once it knows of the fork) costs a role commit of M per side and a third rotation of T in the worst order, and shows N to every follower for good.

**Argued, not modelled**: 4 to 6. nested_fork.py has one follower and fixed sides.

**Also found, not designed** (what else names or lets one test for a member that never acted):
- **Actor names at connection** (spec/sync-opens.md §2): a node sends, hashed with the peer's challenge, the name of every thing actor it reads. A peer that knows M's tid, as every follower of M does, learns that this node, whose node thing it was just shown, reads M. This is the largest hole left.
- **A removal names an ID** whether or not that ID ever held a grant: an admin can show any key or thing as "ended in M".
- **A leave opens its secrets**: followers then see which earlier headers granted the leaver, when and signed by whom.
- **A thing's creation record names its mint admin**, shown to every follower, acted or not.
- **A statement** is written unasked by one member that takes a thing up through an actor, and by a node that proves itself or stamps: it is shown without its user doing anything.
- **Marks** show how many grants a commit wrote; `floor` in a key record shows that a grant without history was made.
- Looked at and found to show only who signed: header author and path, stamps and deletes, Show, Ended. A wanted thing's address goes to every peer and means something only to who knows the tid. `carries`, `check` and `kem` name no one. `secrets.0` goes in no log.
