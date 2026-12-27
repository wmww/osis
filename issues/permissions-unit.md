# An actor's grants in the open: the permissions unit
> Summary: The build that brings the code to the spec: an actor's log becomes its permissions unit, whole and open to whoever knows its tid (vision/permissions.md), and what hid grants goes. What the checks found, what to delete and where, the order, the tests owed.
> Priority: normal
> Tags: perm, keys, sync, engine

The model is vision/permissions.md. The spec is written as built: spec/permissions.md §2, spec/commits.md §2, §4, spec/keys.md, spec/validity.md §3, spec/sync-judgement.md §2, spec/sync-opens.md §2-§6, spec/wire.md §4, §7, §11.2. The code still hides grants. Until it follows, its comments cite spec sections that are gone, and `tools/policy.py` lists them: the build clears that list, no allow entry does.

## What the checks found
Models: core/test/tla/keys (`served.py`, `withheld.py`, `taken.py`; README.md there).
1. **Serving by signature loses nothing** (modelled). A verifier that holds a removal refuses the party, at any depth and with no new key made. A challenge served one that had left or run out until the next rotation, and locked out a member that was behind.
   - One case is wider: Bob is removed from N, N is in M, and the verifier has M's next key but not N's removal. A signature lets Bob in, a challenge did not. Whoever holds the removal back can hold the key back with it, and then a challenge let him in too; an honest source gives both in one pass. He is given entries, and opens only what is under keys he had.
   - A new member gets in by naming M's permissions unit. Offering it only to a peer it already *shares* a thing with would lock it out, as the two share nothing yet: a node offers it to a peer it **may name** a thing to that reaches M, also a thing the peer's list left out (spec/sync-opens.md §4 Naming, Finding).
2. **A role commit without its `roles.0` or `actor.0` part is as one not received** (modelled). The header then names no end. A removed party gains nothing and no writer is stopped. A part that waits for a page counts as missing too, or a peer would hold the pages back instead.
   - The retain bit stays in the header, as a list of actors (spec/wire.md §4 `Role`): the part of a removal is a plain reset, with nowhere to say it.
   - What the header said of each write now follows from the commit: one with a list lowers, a removal without one is a finalize, a path ending at the actor is a self-removal. So a commit with a list makes lowerings alone. Every writer in `flows/grants.rs` does so already.
   - A raise held back *inside an actor* that a removal's path goes through is not seen to be missing, today as then: issues/removed-party-reads-until-actors-rotate.md, 6.
3. **Frozen is only "a commit of it pends"** (modelled), but it stays a third state beside counting and failing, and what is sealed to a frozen key is frozen too. Read as failing, or as never come, the key is handed to the removed party.
   - Found on the way: a key sealed to one **not heard of at all** was carried in the next key's history, so a server that kept M's removal and key back had M's removed party handed a key of T. spec/keys.md §7 forbids it now. `State::rests` takes a key with no record held to rest on nothing; it must tell a spent one, which a held header supersedes, from one not heard of. Read in the code, not replayed.
   - What such a key kept from later readers comes back by a box (modelled, `tips` in `withheld.py`; spec/keys.md §9). Wim makes M's key j and X's key K sealed to it, Alice writes under K, and both keys fall with Wim. Alice, not in M, may not carry K, so she boxes it to whoever is granted X later. An actor boxed at K already gets no second box: M's box may be sealed to a key held back with a removal, and a new one would let the removed party in.
   - It does not help a reader through M: issues/keys-after-the-build.md.
4. **Junk from strangers** (modelled, `taken.py`): a role commit is taken where a part of it could have applied, applied or not (spec/validity.md §1.9, spec/sync-store.md §3). It is defined by what each part needs, not as the walk with nothing taken down: there a removed party still has its grant, and one granted again by a may-grant holder adds nothing, so an honest grant would be refused (roles-model `whatever_applies_could_have_plain`). A self-removal must be held to lowering, or a reader sets its own grant to admin and gets anything in. Taking only what gives loses an honest removal, at a node and at a blind store alike: Eve removes Bob; Bob, offline, removes Carol; his removal is refused, or dropped by the store that had it, and his node forgets M. Then Eve's removal falls, and nobody holds Bob's. What one who ever had a grant can still push: issues/resource-limits.md.

## Traps
- **A thing that never was an actor has no permissions unit**, whatever names it. Eve grants a role on her thing to the tid of Alice's private thing: a node of Alice's holding both must not serve its grants. A valid `actor.0` true of its own decides, never the roster naming it. Where a removal cut the only one the unit closes: a known loss, issues/removal-undoes-grants-on-things-not-synced.md. A node that does not hold the thing cannot know that before it has the unit, so it asks for the unit of whatever a held grant names.
- **A path through a thing that was never made an actor gives nothing** (spec/permissions.md §1.5), at a node that holds the thing too. Eve, admin of T, shares a private thing P with Hal, grants it admin on T by her own build, and signs a grant on T along it. Were that to apply at Hal, his removal of her would name it, and pend for good at all who hold T and not P, as nobody can serve them P's grants. A cut making leaves the same gap: issues/removal-undoes-grants-on-things-not-synced.md.
- **A destruction is a role commit of its own** (spec/history.md §11), so its open header names no other thing, and any other purge request is sealed and stamped as content. Taken unstamped, the purge requests of a writer long removed would bring any content beside them to blind stores, under no cap.
- **A key whose record went rests on what the keys carrying it rest on** (spec/keys.md §7), for carrying it alone. Rita removes Pat from M, whose key j comes after and is carried by j2; X's key is sealed to j. Wes, not on X, drops j's record. Pat's removal of Rita arrives, and Wes takes his side, comes to write X and rotates it. Were j to rest on nothing, Pat would read what Rita's side wrote (modelled, `gone` in `withheld.py`). The headers that supersede j do not tell enough: they say nothing of an end inside a thing that reads M, and Pat can make one that names j. Reading content under such a key waits for nothing (spec/keys.md §10), or all from before the fork would vanish at Wes.
- **Whoever asks holds nobody up** (spec/sync-opens.md §4 Answering). Rotations and drops wait for passes, so a stranger naming an actor's unit and then answering nothing would stop them if it counted as a source.
- **A node that wants a thing names the units of all the actors it acts through beside it, at any depth**, before it is known who lists. The actor its key is on is not enough: `served.py` refuses it (`near`). To the peer they count as asked for, and to the node itself too: a stranger it names them to holds up none of its passes.
- **A key that fell is boxed only where its own ends allow a history to carry it.** One made on the other side of a fork is no tip, or whom that side removed is boxed at it; a box somebody added there does not make it one.
- **A blind store sees no section's key**, so it keeps the parts of every key that fell until a tip carries it. Dropping them, it would lose the only copy a reader away until then can fetch, and refuse again and again what the readers hold it to lack.
- **Ended grants count for reach**, a thing's own history included, and so does every grant write that could have applied, applied or not. Eve removes Bob; Bob, not having heard, makes team N an admin of M; Nina, in N, removes Carol; Hal, an admin who has not heard either, removes Dave, and his commit names Nina's. Where Eve's removal is held Bob's grant applies nowhere. Were N not reached for that, Nina's commit is refused, and Hal's removal and all he writes after it pend for good (modelled, `nested` in `taken.py`).
- Reading by an actor is not holding it: a node that reads X only through M still wants M's own unit for its boxes.
- **What is taken is what is logged and served**, a thing's own roster and a permissions unit alike: every role commit that could have applied (spec/validity.md §1.9). Say Hal has since joined N, and heard that who granted Nina there had been removed before. Logged by what applies, his node would let Nina's grant go and still serve his removal of Dave, which rests on it: nobody could take that (modelled, `dropping` in `taken.py`).
- **What could have applied reads no side, list or clock**, so nodes that hold the same log the same, whatever fork they are on, and holding more never takes a commit out. `Meta::gives` and the walk's record of what some pass applied (osis-perm, roles-model `ever`) decide nothing any more: they go, but where a test uses them as an oracle.
- **A role commit's pages and list pieces travel with it**, in a permissions unit and to a blind store, without a stamp: some fifty grants to key actors page a `roles.0` part, and whoever lacks a page holds neither the commit nor any that names it.
- **A dialer reads what an asker brings before it closes.** Alice dials Bob, whose grant she lacks: they share M's unit by his asking alone, and it holds the grant.
- **A refused role commit is not held**, so its want keeps the grants it lacked: a grant write that comes wakes those waiting on that grant alone, and what it lets through wakes the next. Judging all refused ones again at each grant would let a stranger set the cost.

## What goes, and where
| What | Code |
|---|---|
| A grant's `secret`, marks, ends, `closes`, `Opens` | core/commit `header.rs` (`RoleHead`, `Opens`, `mark_secret`, `grant_mark`), `builder.rs`; schema/core.osis; engine `flows/grants.rs` (`opens`, `grant_secret`), `flows/mod.rs` (`secret_for`) |
| Box names | core/keys `names.rs` whole, `unnamed` in `held.rs` and `Why::Unnamed` in `judge.rs`; engine `keys/read.rs` (`box_secrets`, `names`) |
| Undecided parts and ends, leaves judged by headers | engine `apply/validity.rs` (`undecided`, `applies_undecided`, `turns_on`, `may_put`, `leaver`); core/perm `types.rs` (`End`: `No`, `Withheld`, `Gone`); `RoleLog::freeze` in core/keys `basis.rs`, frozen being "lacks what it names" |
| Evidence under units, rings among it, header-alone copies of a path that ends | engine `closure/evidence.rs` nearly whole, with `Acts`; `log_parts`, `divides`, `SeenBy`, `own_boxes`, `opened_on` in `closure/units.rs`; `per_unit/units.rs`, `per_unit/rows.rs` |
| Actor names, challenge, claimed paths | sync `opens/prove.rs` whole; core/crypto `proofs.rs` all but `proof_digest`; core/proto `msg.rs` (Actors, Challenge, Answer); engine `sync/presented.rs`: a peer is its key actors, and `counts_as` its walk along the grants held, every role in it |
| The shower's own grants, a Show of actors' commits | sync `opens/show.rs`; engine `shown_grants`, the second argument of `take_shown`, `own` in `sync/peers.rs` `shown` |
| A destruction as content, its header-only copies and the witness's | engine `per_unit/units.rs` (`role_entry`: role commits alone), `sync/mod.rs` (`purges`), `retention/destroy.rs` (`kept_whole`, `judged_destroyed`), `apply/mod.rs` (`thing_wait`); core/commit: the section of no part |
| Wanting an actor for grants not shown | `may_give` in `closure/units.rs` |

## What stays
Each looks part of the above and has another reason.
- **Sealed role commits inside a kept unit.** A blind store of T must not learn which other things T's closure holds, nor their actors, and a reader must open that closure from the store alone.
- **Ended and Show, for a thing that is no actor.** Bob is granted a role on T, and Alice's node, which holds T, has not heard. T's grants are not open, so Bob has to show her. `RosterServed` fails without it.
- **Wanting an actor for its boxes.** The permissions unit has no sealed keys.
- **Basis, held beside, what makes a key count, leads back, close marks.** These are for forks and for things that read each other, not for hiding.
- **Pending.** Units arrive apart, clocks run ahead, and newer builds write what this one cannot read.

## Build order
Delete first, each crate straight to its end state; main's gate is not run between.
1. schema, core/commit, core/keys, core/crypto, core/proto, core/perm: the formats and what reads them, with the vectors.
2. Engine, judging: a role commit is held whole or not at all; validity over grants as held; frozen; `rests`; tips that do not count (`ThingKeys::tips`, `unspent`, `Meta::parts_give`); what could have applied (a running answer beside the walk, by the hops of each part), and by it what is taken, at a store too; a destroyed thing's role commits, whatever their stamp. Then the notes' engine-roles.md.
3. Engine, units: reach as a plain walk over the grant writes that could have applied; a thing's roster as every role commit held of it, the permissions unit as copies of an actor's; nothing of it under other units but a kept one.
4. Sync: proofs, roles by the walk, Naming (what a wanted thing brings beside it too) and Answering, Ended and Show for things that are no actors. `UnitKind::Log` and class follower become the permissions unit and class open.
5. core/osis and above. Destroying a thing is a role commit, so it leaves `Write` and is a call of its own on the database, as `grant` is: a `Write` stays one commit, and never splits (notes/api.md). Then notes/sync-opens.md, notes/node-closure.md, notes/sync.md, notes/architecture.md, and every other note naming logs or followers.

## Where the build is
**Steps 1 to 3 are done**: schema, commit, keys, crypto, proto, perm and engine compile without warnings and their default tests pass. **Step 4 (osis-sync) is begun**: its library compiles, and **nothing of it has run**; its tests do not compile. Step 5 is untouched.

What the engine gives sync now:
- `Ingested::Refused(commit, grants)`: a role commit no part of which could have applied, held nowhere, with the grants (actor, thing) that lacked a write; a pair (M, M) is a missing making of M. One whose path's records are not here pends instead, as long as the pass.
- `Engine::provers` (key actors), `peer_actors`/`served`/`peer_role` over `Proved` (the key actors a peer proved), `roles_ended` and `role_given_by` (role commits of that thing alone, none of an actor's), `shown`, `take_shown`.
- `reached_through`, `permissions_of`, `syncs_permissions`; `Holding::Open`.
- `Engine::destroy` and `Mutation::destroy`: a role commit of its own.

In osis-sync, `opens/prove.rs` and the stamps' paths (store/follow.rs) are gone, `opens/share.rs` names permissions units by `log_class`, `reaches`. Left there:
- **Answering.** `Opens::counts` says whether a shared permissions unit counts. Only `serves` reads it. The sources a pass waits for (status/mod.rs `sources_of`, told by `moved`), `max_peers` and keep or close (driver), and the order of fetches (streams) must read it too, and move when it does.
- **Refused role commits.** The want of a row whose commit was refused keeps its grants and wakes as a write comes to one: `osis_perm::Changed::walk.could` names those, and the engine has no stamped read of them yet. Pull must not count a refusal as a bad source.
- **At a blind store** (spec/sync-store.md §3, §6): a delete of a role entry is refused with 1; the store strips and drops spent role commits itself, leaving a tombstone; only role commits and records go unstamped, so a purge request needs a stamp.
- Naming a permissions unit beside a wanted thing in `begin_round` is written and not run. Two sides that each named a unit for a thing, and have none any more, go on naming it for each other's sake: harmless, as it counts for nothing.
- The harness shares `common/ear.rs` and `common/forge.rs` with the engine's tests. The ear is brought over: `named`, `shown`, `served`; `asked` and `stamped` are gone.

In the engine, still to do: `retention/needed.rs` counts every held grant write as naming an actor, where spec/history.md §12 counts those that could have applied (it keeps a record too many, no more).

## Tests owed
Each fails with its rule undone. Those of the engine and perm are written (engine `keys/open.rs`, `keys/peers.rs`, `keys/withheld.rs`; perm `paths/making.rs`) and pass, but most were not run with their rule undone yet (`tools/mutate.py`). Seen to fail so: `making.rs`; `a_refused_role_commit_is_taken_once_its_grants_come` (a reader's boxes take no commit); `a_header_alone_stops_nobody`; `a_frozen_key_is_kept`; `a_key_whose_record_went_is_not_carried_across_a_fork`; `a_second_destruction_stands_once_the_first_falls`. **Too weak**: `a_key_sealed_to_one_not_heard_of_is_carried_once_that_comes` passes with `rests` never saying unheard. They are for a holder, a node with the permissions unit and a blind store as the engine tests have them; what is below of sync (units that travel, stamps, passes, pages, a store alone) is not written.
- A node that syncs an actor's permissions unit judges as one that holds the actor: keys, a fork inside it, a destruction.
- A stranger with the tid gets the permissions unit and nothing else of the actor; one removed from it is given what a stranger is.
- A thing that is no actor shows its grants to nobody without a role on it, also where a roster names it as an actor (the first trap).
- A stranger sharing a permissions unit by asking holds up no pass, connection or dial slot.
- A new member is served by a node that lacks its grant; a member behind on every key is served at once; one removed two actors down is refused with no new key made.
- A role commit handed without a grant part, or with one waiting for a page, is taken as never come, and the whole one is taken after it.
- A key sealed to one not heard of is carried nowhere, then is once that one comes.
- A commit whose header says retain of an actor it does not remove is bad input.
- A new member that wants a thing, two actors deep, is served by a node that has not heard of it, whichever of the two lists; a peer it names those units to is told of no other actor.
- A key that fell, sealed to one a writer has not heard of: a reader granted later reads what is under it, also through a blind store alone; an actor boxed there gets no second box; one the other side of a fork made is boxed to nobody.
- An admin's removal that names one signed through an actor, granted by one whose removal is held, lands at a node and at a blind store that hold that removal.
- A reader's grant is not held and its actor's unit not synced; a self-removal that sets more than the grant gave is not held.
- A stranger's role commit of an actor, a leave among them, is not held, by who holds the actor, its unit alone or a blind store; it is taken once a grant write that could have applied comes for its hop, last of several.
- An admin's removal that rests on a grant inside an actor lands at a node served by that admin alone, who holds the actor and has heard that the granter was removed there.
- Two nodes holding the same, on two sides of a fork, log the same role commits; none is logged by one and dropped by another at rest.
- A role commit stamped after its thing's destruction is held, and one that names it is not left pending.
- Two admins destroy a thing, each unheard; the second destruction, arriving after the first, still stands once the first falls, at a holder and at a node with the permissions unit alone.
- A write that destroys one thing and edits another is two commits in one transaction; a destruction with any other part or item is bad input, and so is an item on `created.0` elsewhere.
- A removed writer's purge request, content beside it, is refused at a blind store without a stamp.
- A grant write along a thing never made an actor applies nowhere and is not held, by who holds the thing too; so for a thing minted with one, a descent through one, a leave of one, and a commit before the making. Once made one, what it signs later counts.
- A key whose record went, made after a removal, is not carried to the removed party by who takes its side; one from before is added by a writer that holds the record.
- A blind store whose peer goes on showing a role commit with spent keys takes it once; readers that each strip one leave one blob of it there; a delete of a role commit is refused.
- A role commit whose grant was dropped is shown to nobody without a role on a thing that is no actor, the party it named among them.
- A removal made by one removed before it, unheard, is held and stands again once that one's removal falls, though its author's node forgot it: at a holder, and at a blind store alone.
- Two nodes find what they share where the one that lacks the other's grant lists, and where it answers.
- A stranger that shows an entry of a permissions unit and never gives it delays no fetch of it from another source.
- A role commit with a paged `roles.0` part, or a list by link, reaches a node that holds only the permissions unit, and a blind store.
- Work at n and 10n: a change inside an actor over the things it reads; `rotation::a_removed_device_costs_the_others_the_same_at_n_and_10n` (osis-sync) runs again.

The tests of hiding go with it: most of engine `keys/shown.rs`; in `keys/peers.rs`, `keys/boxes.rs`, `keys/withheld.rs` and osis-sync's opens.rs and hostile.rs, those on challenges, signed paths, box names, marks and what a follower is shown.

## Done when
- Code, tests and notes read as if built so: no log, follower, mark or grant secret in the old sense.
- Closed with it: issues/rotation-renames-shared-things.md, issues/marks-read-again-per-secret.md, issues/keys-design-review.md. Read again: issues/roster-not-shown-reads-empty.md, issues/blind-store-learns-past-promise.md, issues/side-judgement-work.md, issues/keys-rules-audit.md, issues/vision-inconsistencies.md, and the `roster` line of notes/promises.md.
- The models `served.py`, `withheld.py` and `taken.py` go once these tests carry their controls.
