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

## 1. To build before landing: a grant is shown where it is used
The spec has it (spec/sync-judgement.md Who is shown whom, §2 Evidence and Logs; spec/commits.md §2 Marks and Opens, §4 Unjudgeable and Undecided; spec/permissions.md §2.2 `secret`; spec/validity.md §3; spec/wire.md §4 `Role`). The code does not. Model: core/test/tla/keys/log_counts.py (`used`, `held back`, `tag shown`, `opened` pass; `untold`, `false tag`, `any leave` fail).

**One rule**: a grant's `roles.0` part goes under a unit exactly where it is evidence (spec/validity.md §3) of something that unit carries, or its header carries a mark of an actor shown so; everywhere else its commit is a header. An actor's log shows so who signed its role commits; a thing's units show who acted on the thing.

**Goes**: the header's `raises` (osis-commit header, validate, vectors; engine `Mutation`; `may_hide` in apply/validity.rs; roles-model paths); the plain-reader test in `State::log_parts` (closure/units.rs); issues/held-back-grant-lets-a-may-grant-apply.md, once its test passes.

**To change**
- osis-schema, osis-perm: a grant's `secret`; a writer repeats the secret of the last applied write on the grant it holds, else draws one (flows/grants.rs `grant_history`, `lower_in`, links).
- osis-commit: `Role` carries marks and, for a self-removal, `Opens`; header faults; a part putting a grant whose mark the header lacks puts nothing.
- apply: a leave (a self-removal that removes its grant) is judged by what its header opens against the marks of held headers, at holders too, and gives where no end of the actor lies between; a self-lowering that leaves a grant is judged by its parts; a commit is unjudgeable while no grant part of its key hop is held; `undecided` reads marks of the actor concerned, and takes a may-grant grant that applies and a finalize.
- per_unit/units.rs `State::carried`: under every unit, the evidence of what it carries as role entries with their `roles.0` part, and the marked commits of actors shown so; a log's own `roles.0` parts by the same test. `retention::needed` keeps a part for as long. One function says what a commit's evidence is, for carrying, keeping and judging.
- Intake: an evidence copy is taken only where its header is held by the thing's log and something the unit carries rests on it; else it waits as a record blob's other records do (spec/commits.md §4 Records). **Not traced**: whether osis-sync and a blind store take a role entry of another thing under a thing unit today (`carried` gives none there, so nothing has asked them to). Trace this first.
- A statement by a node that proves itself by signature (closure/units.rs, beside the statement that shows an actor used).

**Tests, by property** (engine keys World unless said; each hostile case fails with its rule undone)
1. *Shown where used*: a member of M that writes T is shown to T's holders and stores, not to those of T2; one that signs nothing is shown to nobody; one that signs M's role commits to every follower.
2. *Counts alike*: a follower and a holder of M hold the same current keys after every step of a history with grants nobody used, a fork among them (keys/used.rs).
3. *A stranger's leave* (hostile): a key never granted on M signs a leave, once with no secret and once, as a reader of M, with another member's; a writer names it in a key's basis. It pends at holder, follower and store, is taken into no log and fills no store past what a pending commit may; nobody rotates. With a granter's header marking the stranger and granting another: the leave stands at holder, follower and store alike, and a second one gives nothing anywhere. A removed member's second leave gives nothing; one after a re-grant that repeats the secret gives once. A party lowered by an admin, then leaving: the leave gives. A party that lowers itself, then leaves: the lowering is judged by its parts and shows the party, the leave gives. A chain of self-lowerings that lower nothing, and a header with both marks and `Opens`: no follower logs them and no store takes them.
4. *A thing's leave*: signed by a member of the thing; followers of M judge it, shown that member's grants inside the thing and no other member's. Hostile: a stranger signs it; it stands nowhere.
5. *Two hops* (key, M1, M2, T): T's units carry a copy for each hop; T's holders hold no grant part of M1 or M2 beside those. Hostile: one copy held back; the act pends, is never refused, and applies when it comes.
6. *No growth*: once the act is compacted, purged or superseded its copies leave T's units at every holder and store. Hostile: a peer offers copies of real grants of M that nothing under T rests on; none is taken, at a reader or a store, and no cap moves.
7. *Held back* (keys/withheld.rs): a raise held back leaves the party's write undecided; an earlier grant held back leaves a later may-grant grant to the party undecided (the issue's case); a commit with no mark of the party leaves nothing undecided, however many unused grants are held as headers.
8. *A false mark* (hostile): a granter marks its own grant with another member's secret; that part is shown, and the member's writes are decided.
9. *Two secrets*: two admins grant a party apart; both parts are shown once it signs, and a third grant repeats one of them.
10. osis-sync: two real nodes, one following M for T only, meet a member that acted on T2: nothing of it is served; then it acts on T.

**Argued, not modelled**: a thing's leave, two hops, growth, a copy not arrived, what a store takes: the model has one actor and no units. Marks of two secrets under a server that holds one part back read as `untold` until any source hands it over.
