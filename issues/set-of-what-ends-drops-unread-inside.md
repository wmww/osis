# A `set` over an entry or item that ends drops what in it its writer could not read
> Summary: A lasting `set` writes a map entry or list item anew where its creation ends sooner, with what the writer read of it alone, so what a later revision of the schema wrote inside is gone at once.
> Priority: low
> Tags: crdt

By reading `diff` (osis-crdt, ops.rs, the map's `going`; seq_diff.rs, the list's). spec/crdt.md §9 View: what did not read is not removed. What lies in an entry goes with the entry's creation as that ends, so without the `set` it would be lost a little later all the same. An enum's case is no such thing: what it holds is kept as the case is written again.

Direction: say in the spec what becomes of it, or write again under the new creation the unread writes as they are.
