# The permissions unit: an actor's grants in the open
> Summary: Why an actor's role commits sync as one open unit, whole and to whoever knows its tid, the cases that shaped its rules, what looks like hiding and is not, and what sync does with one that a stranger asks for.

The model is vision/permissions.md; the rules: spec/permissions.md §2, spec/commits.md §2, §4, spec/keys.md, spec/validity.md §3, spec/sync-judgement.md §2, spec/sync-opens.md §2-§6. The models named here (served, withheld, taken) are in git (notes/testing.md, Models); tests carry their controls.

**Principle**: whatever judges by an actor holds all of the actor's role commits, and nobody hides one. So a node judges a path from what it holds, and a part it lacks makes the commit one not received.

## Why it is safe
- **Serving by signature loses nothing** against a challenge to the actor's keys. A verifier that holds a revoke refuses the party, at any depth and with no new key made. A challenge served one that had left until the next rotation, and locked out an actor that was behind.
- **A role commit without its `roles.0` or `actor.0` part, or a page of it, is as one not received**, or a peer would hold the parts back. Open: a raise held back on an actor that a revoke's path goes through (issues/revoked-party-reads-until-actors-rotate.md, 6).
- **Frozen is "a commit of it pends"**, a third state beside counting and failing, and what is sealed to a frozen key is frozen too. Read as failing, or as never come, the key is handed to the revoked party.
- **What a key held back kept from later readers comes back by a seal** (spec/keys.md §9). Wim makes M's key j and X's key K sealed to it, Alice writes under K, and both keys fall with Wim. Alice, without a role on M, may not carry K, so she seals it to whoever is granted X later. An actor with a seal at K gets no second one: its seal may be sealed to a key held back with a revoke.
- **Junk from strangers**: a role commit is taken where a part of it could have applied, applied or not (spec/validity.md §1.9, spec/sync-store.md §3). Taking only what gives loses an honest revoke: Eve revokes Bob; Bob, offline, revokes Carol; his revoke is refused, and his node forgets M. Then Eve's revoke falls, and nobody holds Bob's. What one who ever had a grant can still push: issues/resource-limits.md.

## Cases that shaped the rules
- **A thing that never was an actor has no permissions unit**, whatever names it. Eve grants a role on her thing to the tid of Alice's private thing: a node of Alice's holding both must not serve its grants. A valid `actor.0` true of its own decides. Where a revoke cut the only one the unit closes: issues/revoke-undoes-grants-on-things-not-synced.md. A node that does not hold the thing cannot know that before it has the unit, so it asks for the unit of whatever a held grant names.
- **A path through a thing that was never made an actor gives nothing** (spec/permissions.md §1.5), at a node that holds the thing too. Eve, admin of T, shares a private thing P with Hal, grants it admin on T by her own build, and signs a grant on T along it. Were that to apply at Hal, his revoke of her would name it, and pend for good at all who hold T and not P.
- **A destruction is a role commit of its own** (spec/history.md §11), so its open header names no other thing, and any other purge request is sealed and stamped as content. Taken unstamped, the purge requests of a writer long revoked would bring any content beside them to blind stores.
- **A key whose record went rests on what the keys carrying it rest on** (spec/keys.md §7), for carrying it alone. Rita revokes Pat from M, whose key j comes after and is carried by j2; X's key is sealed to j. Wes, not on X, drops j's record, takes Pat's side when his revoke of Rita arrives, and rotates X. Were j to rest on nothing, Pat would read what Rita's side wrote. Reading content under such a key waits for nothing (spec/keys.md §10), or all from before the fork would vanish at Wes.
- **A key that fell is sealed only where its own ends allow a history to carry it.** One made on the other side of a fork is no tip, or whom that side revoked has a seal at it.
- **A blind store sees no section's key**, so it keeps the parts of every key that fell until a tip carries it, or it would lose the only copy a reader away until then can fetch.
- **Ended grants count for reach**, a thing's own history included, and so does every grant write that could have applied. Eve revokes Bob; Bob, not having heard, makes N an admin of M; Nina, with a role on N, revokes Carol; Hal, who has not heard either, revokes Dave, and his commit names Nina's. Were N not reached for Bob's grant, Nina's commit is refused, and Hal's revoke and all he writes after it pend for good.
- **What is taken is what is logged and served**, a thing's own grants and a permissions unit alike. Logged by what applies, Hal's node could let Nina's grant go and still serve his revoke, which rests on it. "Could have applied" reads no side, list or clock, so nodes that hold the same log the same, and holding more never takes a commit out.
- **A node that wants a thing names the units of all the actors it acts through beside it, at any depth**, before it is known who lists. To the peer they count as asked for, and to the node itself too.
- **Whoever asks holds nobody up** (spec/sync-opens.md §4 Answering): a stranger naming an actor's unit and then answering nothing would stop rotations and drops if it counted as a source.
- **A role commit's pages and list pieces travel with it as role entries**, their keys in the clear (`PieceLink::open_wrap`). With a wrap that says nothing, a node that reads no content could not tell a page it needs from junk, and a store would ask for a stamp.
- **A dialer reads what an asker brings before it closes.** Alice dials Bob, whose grant she lacks: they share M's unit by his asking alone, and it holds the grant.
- **A refused role commit is not held**, so its want keeps the grants it lacked (`Wants::refused`), and a grant write wakes those waiting on that grant alone (`Engine::could_feed`). Judging all refused ones again at each grant would let a stranger set the cost.

## What stays
Each looks part of the above and has another reason.
- **Sealed role commits inside a kept unit.** A blind store of T must not learn which other things T's closure holds, nor their actors, and a reader must open that closure from the store alone.
- **Ended and Show, for a thing that is no actor.** Bob is granted a role on T, and Alice's node, which holds T, has not heard. T's grants are not open, so Bob has to show her. An end on an actor is told so too: a party that has not heard that the thing became an actor asks for no unit of it.
- **Wanting an actor for its seals.** The permissions unit has no seals.
- **Basis, held beside, what makes a key count, leads back, close marks.** These are for forks and for things that read each other, not for hiding.

## How sync does it
- **What counts for nothing** is `Record::asides`, asked by `Opens::counts`: no source for status, so no pass waits; no place in `max_peers`; it goes from the record with the connection.
- **A unit named only as the peer names it** is said in the answer alone. Stated besides, two sides that stop naming it at once name it to each other and take it back without end (`opens::two_naming_a_unit_for_each_others_sake_come_to_rest`).
- **Rotations wait for the units of every actor a thing reaches**, not of its reading actors: one whose making is not held yet is no reading actor, and its seal would call for a rotation that leaves it out (`State::complete_pass`, `Roster::coming`).
