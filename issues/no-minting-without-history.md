# A writer granted without history cannot write a thing minted beside content
> Summary: A thing minted in a commit that writes anything else, as nearly every thing is, comes to an actor granted write without history without its minting. A node writes only where it holds one, so every write and purge there is refused as on an unknown thing, though it reads the thing.
> Priority: critical
> Tags: engine, keys, perm

Test: osis-sync `retention::repro_one_granted_write_without_history_writes` (ignored on this): `UnknownThing`. The same grantee writes a thing minted as an actor (`retention::one_granted_without_history_purges_what_it_was_given`).

Cause, checked by those two runs and a look at what each node held: `Core::writable` asks for a held minting (spec/history.md §11 A minting). An actor is minted in a role commit, which goes in the open. Any other thing is minted in the content commit that writes the strong holding it: sealed under the key from before the grant, and passed on to nobody of a later floor (spec/keys.md §10). Its record alone comes.

Direction: a node that holds a thing's record writes it. A destruction is a role commit, which the roster tells of, and an expiry stands in the record, so nothing is left that only a minting says. See then whether mintings, their witness and the rules on them (spec/history.md §11) can go altogether. Rejected: minting in a role commit of its own always, a second commit for every new thing.

To build once the role walk is replaced (notes/priorities.md), which changes the same code.
