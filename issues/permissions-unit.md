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

## To settle before the build
Read in the spec and the code, not modelled.
1. **A removal can be kept from most nodes through a thing that never was an actor.** Eve, admin of T, shares a private thing P, no actor, with Hal. By her own build she grants P admin on T, then signs a grant on T along P. Hal holds P, so his node finds that the commit could have applied, and applies it. Hal removes Eve, and his commit names hers (spec/commits.md §2 Basis). Vera holds T and not P. P has no permissions unit, so she never takes Eve's commit, and Hal's removal and all he writes on T after it pend there for good: Eve stays admin. Nothing in the walk asks whether a member of a path is an actor.
   - Fix: a part whose path has a member before the last with no held part writing its `actor.0` true that could have applied, applies nowhere and could not have applied (spec/validity.md §1.3, §1.9). Then Hal reads as Vera does, and more held still only adds. Where P has such a part and a removal cut it, the same holdup stays: issues/removal-undoes-grants-on-things-not-synced.md, which this makes usable on purpose.
2. **Purge requests in the open.** Two faults of one rule, that a commit with a purge request is a role entry (spec/sync-store.md §2, §3).
   - Bob wrote T once and was removed. Each commit of his with a purge request and any content beside it is taken by T's blind stores with no stamp, under no cap, sealed so that no store can tell. Readers judge it invalid, so never delete it there. That breaks "only a writer adds content at a store" and "a removed writer stops" (notes/promises.md, only-writers-add). With role commits alone he could push no hidden content.
   - Alice destroys team M in the commit that takes it out of her notebook D. The header goes in M's permissions unit, so any stranger with M's tid reads D's tid and aspects. A store of M reads them too.
   - Fix: a request on `created.0` goes in a commit that writes that thing's `purge.0` and nothing else, any other being bad input, as a role commit writes one thing. Only such a commit is a role entry, taken where it could have applied. Any other purge request is content: sealed, and stamped. Cost: a purge whose author was removed before a store or reader took it is lost if that removal later falls, as the author's content is.
3. **A spent key's record goes, and with it what the key rests on.** Rita removes Pat from team M, which makes M's key j; j2 follows and carries j. X's key K is sealed to j. Wes holds M's permissions unit and not X, so j is spent there and its record goes. Then Pat's removal of Rita arrives, a fork, and Wes takes Pat's side. Wes comes to write X and rotates it. K seems to rest on nothing, so the new key carries K, and is boxed to M, Pat in it: Pat reads what was written on Rita's side after the removal, against spec/keys.md §7. A copy of the record does not come back to Wes (engine `rests` in `keys/read.rs`; `DropFor::Spent` always stands).
   - Fix: a key with no record held that held headers supersede rests on every end that all the commits superseding it rest on. Each of their writers held the key's commit, so this is never too little, and it needs the headers alone. It goes beside the like rule for floors in spec/keys.md §8.

## Traps
- **A thing that never was an actor has no permissions unit**, whatever names it. Eve grants a role on her thing to the tid of Alice's private thing: a node of Alice's holding both must not serve its grants. A valid `actor.0` true of its own decides, never the roster naming it. Where a removal cut the only one the unit closes: a known loss, issues/removal-undoes-grants-on-things-not-synced.md. A node that does not hold the thing cannot know that before it has the unit, so it asks for the unit of whatever a held grant names.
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
5. core/osis and above. Then notes/sync-opens.md, notes/node-closure.md, notes/sync.md, notes/architecture.md, and every other note naming logs or followers.

## Where the build is
Step 1 is done and tested. Steps 2 and 3 are written in osis-engine for the most part and **nothing of it has been compiled through or run**: `cargo check -p osis-engine` still fails, in `sync/peers.rs`, `sync/presented.rs` and at `grant_wait` alone, and borrow errors may show once those are gone. Nothing in osis-sync, osis or above is touched. Engine tests are untouched and will not compile; `Engine::sign_role` lost its header arguments, and `sign_leave`, `path_ends` and `grant_secrets` are gone with what they tested.

In place in the engine: `closure/evidence.rs`, `judge_gives`, `Meta::kept`, box names, secrets and undecided are gone. Reach (`closure/units.rs`), what a permissions unit has (`State::permissions_parts`), keys as counted (`keys/read.rs`: `Rests::unheard`, `State::named`) are the end state.

Left in steps 2 and 3:
- **Intake.** `grant_wait` (apply/mod.rs, apply/pend.rs) becomes `osis_perm::Timeline::takes`, over the commit's parts as decoded, for role commits and purge requests. It gives the grants that lacked a write; `Changed::walk.could` names those that came. A refused one is not held or pending: its want keeps those grants.
- **Held whole.** A blob of a role commit without its `roles.0` or `actor.0` part, or with a bad one, is bad input; one waiting for a page makes the commit pend (spec/commits.md §2, §4).
- **Frozen.** `State::read_roles` reads what a pending commit says of keys from `Indexes::said`, but nothing puts it there yet: `keys::note` as a copy pends, once its parts are checked against its hashes, and `forget_commit` as it goes. Every other reader of `said` must then pass over commits not held.
- **Destruction.** A destroyed thing's role commits are held whatever their stamp (spec/history.md §11). `retention/needed.rs` and `retention/destroy.rs` have not been read against the spec.
- `BodyFacts::idle` is never set: it goes, with what osis-sync `read/judge.rs` makes of it.
- `sync/presented.rs`: a peer is the key actors it proved. `sync/peers.rs`: names, challenges, `shown_grants` and stamps' evidence go; what is left asks `roles` of those actors.
- A pass of an actor's permissions unit must count in `State::complete_pass` (keys.md §4 Due): check `thing_passed_after`.

## Tests owed
Each fails with its rule undone.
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
- Two admins destroy a thing, each unheard; the second request, arriving after the first, destroys it still once the first falls, at a holder and at a node with the permissions unit alone. The engine refuses it today (`thing_wait`, `kept_whole`).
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
