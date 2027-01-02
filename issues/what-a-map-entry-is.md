# What is a map entry: its key, or the act of putting it?
> Summary: A question for Tess. As built an entry is the act of putting it, so a key may have several, and a newer value put into somebody's entry goes with it. If the key is the entry, as a field of a struct is, that ends. A model shows that it holds, and its three prices.
> Priority: normal
> Tags: crdt, engine, security, purge, tess-call

## As built
An entry is known by its dot, the write that created it (spec/crdt.md §5.6). Two who put at a key at once make two entries, which read as one. Who lies can put one dot under two keys.

| what | today | the key is the entry |
|---|---|---|
| two put at a key at once | merged: maps and lists hold both, of plain values the later | the same |
| a lasting value set at a key whose entry expires later | **nothing** | the value |
| the same, and the entry is purged later | **nothing** | the value if plain, else nothing |
| a value set at a key after somebody removed it, by who had not heard | **nothing** | the value if plain, else nothing |
| an undo of a `set` that wrote into one of two entries and took the other out | a list's items twice (below) | as before |
| a false copy of an entry under another key, its text in pages | what memory and store hold differs (below) | two keys, each with its value |
| ten thousand records of one nested dot | seconds of work for a megabyte (by reading) | no such records (by reading) |

Plain: a number, a string, a reference. A struct, map or list set over another writes only what changed, so that edits at once merge. That makes it an edit inside the entry, which goes with the entry.

## The choice
**The key is the entry**: a key holds one value, and the latest put or removal decides whether it shows. It holds together: notes/studies/map-entries.md has the rules, what was run and what is only argued. It asks three things of you:

1. **A removal may take a put that its writer had not seen, if that is older than what they did see.** Alice puts a list at a key; Bob, not having heard, puts one later; Carol sees only Bob's and removes the key. Alice's list goes too. Today it stays. A put newer than what Carol saw always stays.
2. **The name of a removed key leaves a trace for good**, also once it is purged. Whoever reads the thing can test a guess: was "Bob" ever a key here? A blind store cannot. Today no trace of the name stays.
3. **A late edit may show up in the next value.** Alice removes the contact "Bob" and puts a new one. Dave had changed the old Bob's phone number, and neither had heard of the other. The new Bob may get that number. Today it is dropped.

What goes: some 470 lines of code and the rules for entries that share a key or a dot. Grants in `roles.0` need nothing of their own.

## If not
- **If 2 is a no**: a plain put makes a new entry and takes out those it saw. Lost values are mended as in the table, and 1 and 3 stay as today. But each value written over leaves some bytes for good, against the rule that writing again grows nothing (notes/growth.md), and a key still has several entries, so the next two are needed too.
- **One record per dot**, other writes naming the dot alone: mends false copies and no more.
- **A rule for undo**: where a key still reads what the undone commit made it, take its entries out and put one with what it read before. Mends undo and no more.

## What I would choose
**The key is the entry.** One cause is behind all the rows, and this alone removes it. What stays lost is a changed struct, map or list whose entry was removed unseen, or purged. An entry would be what an aspect of a thing already is in vision: a key with one value. 1 and 3 need two or three people who write at one key and have not heard of one another. 2 is the one to think about: it is a promise about privacy that gets weaker.

Lists stay as they are, as an item has no name. Sets could follow later, a question of their own (the study, Lists, texts, sets).

**To answer**: 1, 2 and 3, each yes or no.

## The faults that wait for it
No mend at the place was found for the first two: each makes one record say something of another.
- **An undo reads a list twice.** Two put at a key at once, so it has two records, and one of them ends sooner. A lasting `set` writes into the lasting one and takes the other out. Its undo gives the first what the key read before, the join of both, and makes the second again beside it. One honest `set` makes such a commit. Seen for a list under an enum's case. Engine `an_undo_at_a_key_one_of_whose_records_ends`, ignored on this; the properties `what_is_undone_reads_as_before_large` and `tests_undo::a_value_of_another_shape_comes_back` pass over it.
- **A false copy of an entry, its text in pages.** One dot under two keys has its records settled together, and a page put in from the store knows nothing of the other record. So a char can have again a place that moves in the other record had beaten, and nodes may show a text in two orders (by reading). Only a hostile writer makes it, and no text is lost. Two checks of debug builds stop on it: `OSIS_PAGED_START=70654 OSIS_PAGED_SEEDS=1`, `what_is_undone_reads_as_before_large`.
- **What a later revision of a schema wrote inside an entry goes unread** (by reading): a lasting `set` writes the entry anew where its creation ends sooner, with what its writer could read of it alone. It would be lost a little later all the same. A list's items have this too.
