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

## 2. To build before landing: a box names nobody but to who holds its actor's grant
The spec has it (spec/keys.md §1, §3 Box names; spec/commits.md §2 Marks, Opens; spec/sync-judgement.md Who is shown whom, What is shown of a party that never acted, §2 Reach, Evidence, Logs; spec/wire.md §7). The code does not. Closes issues/key-boxes-name-unused-actors.md and issues/fork-inside-an-unused-actor.md. Model: core/test/tla/keys/nested_fork.py (`divides`).

**One rule**: a box is filed under a name, and names the keys it is sealed to, by hashes that the secret of its actor's grant opens. Who holds the thing holds every grant, so nothing changes for it. A follower reads none, until a key's counting turns on a box: then that actor's grant is evidence of the key's commit, shown by the rule that shows any grant.

**To change**
- osis-crypto, osis-keys: `box name`, `box key`, `box secret`, `mark secret`, `record grant` derivations. `BoxKey.actor` is the 32-byte name; `sealed_to` holds blinded key IDs. `KeyWriter::boxed` writes them; `Said::of` and `Ring::open` are given the secrets held of each actor and the keys known of it, and name what they can; `well_formed` no longer judges whom a box is for. A box no reading actor's secret names is not asked for (`judge::asked`).
- osis-commit, apply: a mark is made of `kdf("mark secret", secret)`, and a leave's `Opens` carries that, not the secret.
- engine keys/read.rs: `read_roles` builds `Said` with the secrets of the grant parts held; `rests`, `stranded_by`, `key_world` read named boxes only.
- evidence.rs: of a commit that makes a key, the grant of each actor whose box there is sealed to a key that does not count or is frozen, or which it marks closed and is not, in a reading held.
- per_unit `carried`: under X's units, sealed for its readers, the grants X holds on the actors it reads.

**What each case does**
- *Closed actors*: the mark is named as a box is; a follower reads it once that actor's grant is shown, which is where it is not closed in some reading.
- *The public*: its box is the key itself, in `secrets.0`, which no log carries; unchanged.
- *Two secrets for one actor*: a box is its actor's where any of its secrets names it; a writer names by the one it holds.
- *A grant removed and given again*: the new grant repeats the secret, so old and new boxes read alike.
- *A grant in the same commit as the key, or later*: the secret is the grant's, held by the writer either way; a later box is named at the key it is added to.
- *A removed actor's box at an old key*: unread by followers, as before its removal; its leave opens marks, not boxes.
- *A mint admin*: named by a secret from the creation record, which every follower holds: it is shown, as its record shows it.

**Liars**
- A name no secret opens (a box for nobody, or for a removed party under a junk secret): holders read a box not asked for, and one honest rotation ends it; followers read no names, so the two do not differ.
- A box said sealed to a key that does not count: holders read the key as not counting, show the actor's grant, and followers agree; one honest rotation.
- A box named with another member's secret: that member finds a box it cannot open, reads it as not there, and waits for the next writer, as today.
- A holder that holds the grant back: the follower is as one that has not heard, until any honest holder. One that shows a grant nothing divides tells who reads the actor, which a member always can.
- None makes a holder and a follower differ for good.

**Tests, by property** (each hostile case fails with its rule undone)
1. *Not named*: a thing actor boxed at M's keys that never acted is named in nothing a follower or a store of T holds (the world of `hostile::a_member_is_shown_where_it_acts`, on bytes held), and its names at two keys differ.
2. *The fork inside* (the issue's engine world): the writer of T above, once it met a holder of M that holds N's fork, holds N's grant on M and N's fork, counts its side's key of M alone, rotates T once, and whom its side removed opens no key of T made after. No other member of M is shown by it.
3. *Held back* (hostile): one of two holders of M never shows the grant; the follower rests as in 2 through the other.
4. *Junk names and false keys* (hostile): each liar above; holder and follower count the same keys after every step, and one rotation ends each.
5. *A leave opens no box*: after a thing actor leaves, a follower names none of its boxes and follows no log of it.
6. *A ring through a writer that holds no M*: X reads M and M reads X; after a removal in M the writer leaves M out of X's new key until M has moved on (keys §6), as a holder of both does.
7. *Counts alike*: follower and holder of M hold the same current keys after every step.

**Against `seals.0`** (what the boxes are sealed to as a part of its own, shown where it divides; the form this replaced)
| | blinded names | `seals.0` |
|---|---|---|
| rules added | names by the grant's secret; a key's evidence where it divides; a thing's units carry its grants | a part of its own; a log rule for it; a thing's units carry an actor's seals; closed marks moved |
| wire | two fields become hashes; no aspect | a role aspect more; `keys.0` changes shape |
| lines, guessed from the code read | about +250/-60 | about +400/-150 |
| a follower learns, always | how many thing actors each key is boxed for, and to how many keys of each | nothing |
| a follower learns, where a fork divides | the forked actor's grant | every thing actor boxed at that key |
| unmodelled | the ring; the liars; a holder lacking a grant part | the ring; the liars |

Blinded names win on the second leak: `seals.0` shows a team's whole list of accounts to every follower the first time an actor inside it forks.

**Argued, not modelled**: everything here but test 2's shape. nested_fork.py has one follower and fixed sides.
