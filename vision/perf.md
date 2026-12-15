# Performance 
In scaling and performance characteristics, osis generally prioritizes sad path reasonableness over happy path peak performance. osis is a highly generalized system. People, agents and organizations will use it in many different ways, many of which we have never foreseen. Nevertheless, it behaves reliably and-if not optimally-at least *predictably*.

## Scale
Runtime, memory, storage, etc gotchas are kept to a minimum. Some things that work reasonably well on a reasonably specced system (very much non-exhaustive) include:
- Multi-GB single values
- Sets/maps with millions of keys
- Tens of millions of things on a node
- A thing with references to millions of things
- A thing with hundreds of role changes

## Zero growth
Rewriting values doesn't lead to permanent storage growth, beyond what's required by preserved history. TODO: specify more in-depth cases that may or may not lead to permanent growth.
