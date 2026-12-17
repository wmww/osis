# The keys branch
> Summary: Where `ballast-simple-keys` stands before it lands: what is built, what is left, and what checks each thing main's engine tests checked. It goes when the branch lands.
> Priority: normal
> Tags: keys, perm, sync, tests

The design: spec/keys.md, spec/permissions.md, spec/sync-judgement.md §2, spec/sync-opens.md, spec/sync-store.md; why: notes/keys.md; models: core/test/tla/keys/README.md. What landing needs: notes/priorities.md. What it leaves open: issues/keys-after-the-build.md.

## 0. The branch `ballast-simple-keys`
Every crate is on the new design, with its tests. How each part is built: notes/engine-roles.md, notes/engine-lost-access.md, notes/node-closure.md, notes/sync.md and its index.

### Step 5: the API and above
**Done**: core/osis, libs/account, libs/chat, libs/kit, cli, app, app/android, core/bench and the fuzz targets, with their tests; every promise has one. By hand: two apps share, edit, remove and rejoin by a link; the dogfood rehearsal with both binaries and a shared node, restarts included.

### No statements, no "used": to build
The spec has neither (spec/sync-judgement.md §2 Evidence, Logs; spec/sync-opens.md §4, §6; spec/sync-store.md §4); the code still has both. Model: `core/test/tla/keys/log_served.py` (a table of who is shown which fact, not the walk). One rule replaces them: evidence lasts as long as what it judges, a unit's entry or a connection; a log goes wherever a shared thing reaches its actor.

**Delete**
- `core/engine/src/closure/used.rs` whole: `uses`, `shows_used`, `use_ends`, `statement_owed`, `signature_owed`, `settle`, `wrote`, `STATEMENT_SPREAD_MS`; `Engine::signs_for`, `signs_on`, `duties.stated`, the `keys.uses` memo (`keys/read.rs` `follow_used`), the call in `keys/act.rs`.
- `Mutation::statement` and the empty `keys.0` part it writes (`engine/write.rs`, `engine/testing.rs`); a `keys.0` or `secrets.0` part that adds nothing is bad input (spec/commits.md §4), and "any role" goes from who may add (`keys/read.rs` near 679, osis-keys).
- `By::States`, `State::unlogged` and what reads a statement's place in a log (`closure/evidence.rs`, `engine/mod.rs` near 848, `closure/units.rs` `log_parts`).
- `Seen::Used`: `Seen` is named or not, per `SeenBy` (holders, log), which stays: it is what keeps a holder of an actor from naming its roster above it.
- The wanted class of a log unit (`SourceClass`, spec/wire.md §11.2 class 2 is a thing unit's alone), `Shows::unused`, `show_unused`, `used_on`, `shown_for` and the per-log record of things (`opens/share.rs`, `opens/show.rs`, `store/rows.rs`).
- Tests: `keys::used` whole; `keys::shown::a_key_that_names_a_statement`, `keys::swapped::a_statement_named_by_what_is_named`; `hostile::a_grant_on_a_trap_thing_brings_no_log`, `hostile::one_removed_is_served_no_log` (each asserts what the spec no longer gives; say so in the commit).

**Change**
- **Reach** (`closure/units.rs` `seen_by`, `reaches`): read from the thing's units and the logs alone: record chain, standing grants (`until` disregarded, every held side), the grants its evidence is on or names, boxes named by a held secret, then the same through each log as a follower holds it. A store reads role entries only.
- **Serving** (`opens/share.rs` near 264): a log is named as follower while a thing shared with the peer reaches its actor as the peer's class reads it. No other class of a log.
- **A stamp's evidence** (`closure/evidence.rs`): a `By` for a stamp borne by an entry held or shown under a kept unit, fed from the store's rows, open under the kept unit (`per_unit/units.rs` `judged_open`). `Engine::stamps` and `deletes` read it as they read any grant.
- **A proof's and a delete's evidence**: held per connection. `take_shown` takes a peer's own grant on an actor where a proof or delete of that peer on a connection up rests on it and the header is held by the log; it goes when the connection does. `role_given_by` shows the shortest path that gives the role, the log's commits of each actor on it, and the node's own grant only on a hop proved by signature; a writer shows the same before a delete where the store holds no stamp of its own along that path. Own grants are shown on each connection, T's role commits once per peer.
- Notes that describe the code: notes/engine-roles.md (lines on `divides` and "used"), notes/test-harnesses.md (the controls of the ears), notes/sync.md (classes).

**Tests, by property** (each hostile case fails with its rule undone; `tools/mutate.py`)
- **A member that signs nothing is shown to nobody outside its actor**: it takes a thing up through the actor, reads, restarts; the ears of every other holder, follower and store hear no grant of it and no role commit of its. Undone: put the statement back.
- **A granter is a follower and no more**: Eve, admin of a thing Al holds, grants M there. She is served M's log, and the ears hear of M's roster only who signed its role commits and the IDs ended. Undone: the log carries every `roles.0` part.
- **A holder names nobody of an actor's roster above it**: Al holds M whole and D; nothing of an actor on M's roster that M's log does not show is named or served for D. Undone: reach read from what the node holds of M.
- **Show names no actor the shower holds the thing without**: Eve refuses Al the thing; Al, a member of M with a grant of her own, shows nothing of M; one with sync on M that holds the thing by M alone shows its grant. Undone: every actor of the roster it has a role on.
- **A store judges a stamp through an actor as who holds it does**: a member's stamp is taken with its evidence and not without; the store learns nothing of who wrote a body another stamped. Undone: no evidence with a stamp (not taken); a body's evidence open under the kept unit.
- **A removed member's stamp, delete and proof are refused** once the log's header ending it is held, whatever grant it shows. Undone: judged by the part shown alone.
- **A proof's evidence goes with its connection**: after it closes, the verifier holds no grant of the prover, and no other holder of the thing was given one. Undone: kept under the unit.
- **A lying store**: it withholds a stamp's evidence, or a log; the entry reaches other stores by a writer stamping again, and readers judge by another source.
- **Followers three hops from a member** hold the log and judge a member's commit as a holder does (`hostile::a_log_goes_on_from_follower_to_follower`, kept).
- **Cost**, counted at n and 10n: a grant of an actor nobody uses costs each holder that actor's log once; removing it lets the log go; nothing is fetched without a new role commit.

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
