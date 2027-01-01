# Sync: opens
> Summary: osis-sync's `opens` module: one actor a side, who is told of a role that ended and by what, records and the first connection that keeps none, whom a duty waits for, and why each is so.

Spec: spec/sync-opens.md. State: the module docs of core/sync/src/opens/. It asks the engine through `opens::Holds` alone, so its tests run on plain facts (core/sync/tests/it/opens.rs).

**Principle**: a peer is served as the one actor it showed on this connection, by the grants held here now, judged again as either moves. No word of the peer's decides it, and no record does: a record only saves saying again what both know.

## What each part follows
What can be worked out is not kept, and what cannot be is not expressible. Each part is one statement:
- **Who** (`Conn`): a connection is in one `Phase`, which alone says what record it holds, and the peer's proof in one `Standing`. Who either side is, is read from the proofs given.
- **Naming** (`Opens::own`): what this side names a peer is worked out from the grants held now and the two sides, whenever asked. What the two share is that and the peer's last word (`Record::members`), and whether it counts is part of it (`Member::counts`).
- **Statements** (`Opens::state_due`): a record keeps what the peer was told and what it has not answered. `Sharing::due` says only where to look: each name in it is judged by what this side names now against what the peer was told. So whoever may have moved something adds a name, and none has to know what follows.
- **Finding** (`Find`): once, and then over. A record says what its peer was told only from then on (`Record::told`).
- **Show** (`show`): a write goes once on a connection, and has arrived once the page after it is answered.

## What others are told
Each connection is of one actor a side, and a key, a name and a tag of one are none of another's. What who is not meant to be known to, or nobody in particular, gets all the same:

| what goes out | to whom | what it tells |
|---|---|---|
| LAN announcement | the LAN | that some node is there |
| LAN answer | who announces there | to who knows the dialable key, that the node is there; to others that some node is |
| a dial to a LAN address | who answered as a node known here: one that knows its dialable key, or passes this node's key to that one and its answer back while both are up | that the node at this IP address knows that node |
| TLS, Hello | whoever connects or is dialed | the listener's one key for all its actors (on the LAN a fresh one); a dialer's is new each time. The wall clock |
| Seek | whoever is dialed | nothing, but to who knows the name sought |
| Found | who sought a name of the listener's | its actor and the name's key; none says no more than that the name is not there |
| Prove | who was found by a name | the dialer's actor: one that has met the listener's proved one, or whom a link or locator names there. A name is of one actor, so nobody but that actor's nodes is taken for who was sought |
| how a proof is taken | who showed an actor, as its own or falsely | whether a thing of the listener's side names it |
| wanted things, as addresses | every peer, of the side it met | to who knows the thing, that this actor wants it |
| a cursor | who pulls | nothing: opened with the pair key of the connection it was given on alone |
| Full, `inline_limit`, and which bodies are asked for | who shares the unit | that the node's store is full, that another connected peer shares some unit, and, to who gives two of its peers one blob, that one store has both |
| size, and units named | every peer | of what its side has a role on alone |

**The line**: no message ties two actors of a node, but for the `ts` of what they write (issues/one-clock-ties-a-nodes-actors.md). What does is one IP address, one dialable key (the `dial.0` entries of two actors carry the same), one clock, one store, by what it asks for no more once it has it from another peer, and when things happen: two actors that come, go and answer together. Hiding those takes a key, a route, a store and a schedule per actor (issues/privacy.md).

## Sides and roles
- **Each side of a connection is one actor**, and things whose actor both sides reach join (spec/sync-opens.md §3). Nothing said rests on an actor of another side, or two connections would tell that one node is behind them.
- **Each side of a fork is judged whole by itself.** A reader serves by its own side, a blind store by what may be on any (spec/validity.md §5.3). What a side of a connection is by one of the two counts for nothing by the other.
- **A party must hear that it lost a role**, or it reads on what it has.
  - So whoever had a role on a thing while the other did is met still (`Engine::meets_as`), though they share nothing. One granted later is not shown: the party never saw it.
  - With a record, the end is told as the thing is taken back. With none, neither can tell whether the other heard, so each tells as they find what they share (`ends_between`).
  - One's own end is told too, to whoever the thing's grants name, shared or not: two who revoked each other share nothing, and what ends their fork is one's self-revoke. `Passing` holds these, all kept records are loaded where one is owed (a record that shares nothing leaves memory else), and an answered page is the proof that it went.
- **A proof that ends as keys are replaced** says nothing yet of who the peer is: a sibling that has not heard is as likely as one revoked. So the connection stands still for one round trip (`Standing::Replaced`): `agreed` is false, by which every module serves, asks and states nothing, and the peer is told of the succession. What decides is its answer, no clock; one that gives none stalls. Taking all back at once would name and pull again all a sibling shares.
- **Show** is the other way round: whoever is refused by a peer that lacks its newer grant shows it. A peer that shows what gave it a role that ended is told what ended it.
- **A key unit** goes beside a thing whose grants name its actor, one step. One named in answer alone counts for nothing: nobody waits for it (`Member::counts`).

## Records
- **A first connection may keep none**: the listener lacks the keys of an actor it was just granted, so its proof cannot stand yet. Once the two share a thing by a role of each the dialer asks for a record on the same connection (`Opens::asks_record`), and the two find again under it. A pair with no record forgets on a disconnect all it shared, and with it whom an own self-revoke waits for.
- **Held-set log**: how a node finds what changed since a peer was last told. It keeps, at positions of its own, one entry per unit it may name, at the latest change of how or to whom. A unit named no more leaves a mark until every record was told. A record whose position is below a dropped entry finds again.
- What is stated and not answered is owed again on the next connection as it stands then. Where the unit is no longer shared here, the statement ends it first: the peer would else read on from its old place in a log that went on without it.
- Both sides name the latest position of the other's they hold. A store restored from a copy names one too old, and the pair finds again from the start.

## Waiting
`waited` says whether some peer may still bring something of a unit: one sharing it, by a connection or a record, that the grants give a role; one connected that did not state yet all it shares, which its answer to this side's first page once they found that says (`Sharing::heard`); one named the unit and not heard. Each of the last two owes an answer, so its stall ends the wait. One never met is waited for by nobody.
