# The keys branch
> Summary: Where `ballast-simple-keys` stands before it lands: what is built, what is left, and what checks each thing main's engine tests checked. It goes when the branch lands.
> Priority: normal
> Tags: keys, perm, sync, tests

The design: spec/keys.md, spec/permissions.md, spec/sync-judgement.md §2, spec/sync-opens.md, spec/sync-store.md; why: notes/keys.md; models: core/test/tla/keys/README.md. What landing needs: notes/priorities.md. What it leaves open: issues/keys-after-the-build.md.

## 0. The branch `ballast-simple-keys`
Every crate is on the new design, with its tests. How each part is built: notes/engine-roles.md, notes/engine-lost-access.md, notes/node-closure.md, notes/sync.md and its index.

### Step 5: the API and above
**Done**: core/osis, libs/account, libs/chat, libs/kit, cli, app, app/android, core/bench and the fuzz targets, with their tests; every promise has one. By hand: two apps share, edit, remove and rejoin by a link; the dogfood rehearsal with both binaries and a shared node, restarts included.

### No statements, no "used": what is left
Built: statements, Used, Ended use and a log unit's wanted class are gone. Reach is `closure/units.rs` `seen_by` (reader, store, log); serving `opens/share.rs` `log_class`. A stamp's evidence is `By::Stamp`, fed from the store's entries (`store/follow.rs` `StampPaths`, `Engine::set_stamped`). A proof's and a delete's: `Engine::take_shown` holds the peer's own grants per connection (`shown_grants`, dropped by `shown_gone`), every hop of a path it signs (`Presented::signed_as`, `given_along`); `role_given_by` goes along the shortest path; a writer shows before its first delete on a connection (`read/live.rs`, `signature_shown`). A node names every actor it reads, held or followed, for key proof (`Engine::actors_read`). The ear's log oracle reads reach (`common/ear.rs` `reaches`).

Left:
- **Rings, ignored**: `hostile::a_ring_is_read_by_who_holds_one_of_it`. Node 1 holds X alone; the ring grant of X on M comes to it under X's units, but is taken only where its header is held by M's log (spec/sync-judgement.md §2 Evidence), and node 1 follows M only once reach includes M, which `seen_by` reads from the rosters held (`read_through`), so from the grant once taken. The spec's reach counts a grant the units carry "and the node opens": reach would have to read what is opened under T's units, not what is held. Checked by trace: the ring entry opens at node 1, M's record sits loose in a record blob, the commit is dropped. It passed before `actors_read` named followed actors, by an order that change moved.
- **`bent::two_bends_plain` seed 525983194075**, untouched: Reader (node 3), removed from the team, still wants it; Twin, lying, names the team's kept unit as a store; (Wanted, Store) fits, so Reader names Twin the logs the team reaches (Alice's account and node), which the ear calls serving a log Twin has no reading of. spec/sync-opens.md §4 Naming and Wanted allow it (a wanted thing is shared by any unit the peer names; logs are named as the peer's class reads it). Naming them only where the roster gives the peer a role (`may_show`) breaks a wanted thing's first pull, as its roster is judged by those logs. A question for the spec: what a node wanting a thing may tell a peer that only says it holds it.
- **A removed member's stamp refused at a store**: no test shows the store's stamp rule (`Engine::stamps`) alone; extending `a_member_is_shown_where_it_acts` so, the entry never reached the store with `stamp_taken` undone as well (untraced).
- **A stamp shown by a source** before it is held: not fed; evidence entries are kept while the pass they came in is under way.
- "Where the store holds no stamp of its own along that path" before a delete: not checked; shown once per connection.
- **Tests, by property**, still owed: a holder names nobody above an actor; Show names no actor held without; a proof's evidence goes with its connection; a lying store; cost at n and 10n. Each with its rule undone. Written: `hostile::a_member_that_signs_nothing_is_shown_to_nobody` (a member that never writes, its granter included).
- Notes that describe the code: notes/engine-roles.md, notes/test-harnesses.md, notes/sync.md.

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
