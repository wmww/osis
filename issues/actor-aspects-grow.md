# What a thing keeps of its actors only grows
> Summary: `actor.0`, `seeds.0` and `succession.0` are only added to, and nothing drops what is spent: a thing behind an actor keeps every seal ever made of each key, and everybody who knows the actor every succession.
> Priority: normal
> Tags: engine, keys

- **`succession.0`** is in the key unit, held by everybody who shares a thing with the actor. Each carries its `told`, 64 KiB at least, of use only to those behind the actor who have not opened it. None can go while a node that goes by an earlier set may come back: the line of successions is what tells it the current keys, and what judges commits by replaced keys (spec/actors.md §4.2).
- **`seeds.0`** on the thing: the seals of a replaced key open nothing that its entry under the read key (`earlier`) does not give, but for the levels above read, which are worth nothing once replaced. They still say whom a key was sealed to, which `Behind::leads_back` reads for keys that are current somewhere.
- **`actor.0`** gets one entry for each actor made: small.

A direction, not modelled: `told` as a part of its own that goes once a later succession is current on every line; the seals of a key replaced on every line go as spent, as read keys' do (spec/keys.md §9). What a node back after several successions opens by has to stay: each `told` is sealed under a read key from before its causes, and gives the seal of the next.
