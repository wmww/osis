# What is a map entry: its key, or the act of putting it?
> Summary: A question for Tess. As built an entry is the act of putting it, so a key may have several entries, and a newer value put into somebody's entry goes with it: as that ends, is purged, or was removed unseen. A way out is that the key is the entry, as a field of a struct is.
> Priority: normal
> Tags: crdt, engine, security, purge, tess-call

## Why there are several
An entry is known by its dot, the write that created it (spec/crdt.md §5.6).
- **A key has several records** where two put at it and neither knew of the other. Each put made an entry. A reader sees one value, the join of both. Later writes go into each of them, so that a removal takes what its writer saw and no more.
- **A dot stands under several keys** only where somebody lies. Every write into an entry names dot and key, so a false one can name another key. Nobody can refuse it: the true one may come later, or never.

**Vision** says that two edits at once merge, recursively, that for some types the most recent wins, and that once a delta expires a value is what it would be had that delta never been made. It says nothing of entries, nor of what a removal does to an edit its writer had not seen.

## What is wrong with it
The first four run in engine histories, where every node agrees. The fifth runs by its seed.

| what | reads |
|---|---|
| two put at a key at once | merged: maps and lists hold what both put, of two registers the later |
| a lasting value set at a key whose entry expires, or is purged, later | **nothing**: it was written into that entry |
| a value set at a key after somebody removed it, by who had not heard | **nothing**: the same |
| an undo of a `set` that wrote into one of two records and took the other out | a list's items twice (issues/undo-of-two-writes-at-a-key.md) |
| a false copy of an entry under another key, its text in pages | what memory and store hold differs (issues/a-false-copy-unsettled-in-pages.md) |
| ten thousand records of one nested dot | seconds of work for a megabyte (by reading) |

The second and third lose a newer value, against vision.

## Ways out
**1. The key is the entry.** A key holds one value, as a struct's field does, and beside it the latest put or removal there. It shows while the latest is a put.
- *Mends* all rows. An edit inside an entry removed since still shows nothing, and a put after the removal shows.
- *Costs*: two promises change (notes/crdt.md, What the rule fixes). A removal stamped later also takes a put its writer never saw: the most recent wins. And a removal must name its key for good, where today the key goes with the content: as it is, or hashed with a secret of the thing, which whoever reads the thing can still test a guess against. Grants need entries of their own each, so `roles.0` becomes a set or has the grant in its key.
- *Goes*: settling the records of a dot (`state::settle_dot`, `Fragment::filter_by`), writes sent into each record (`ops::key_writes`), records without a key, making an entry anew where one ends, and what undo and pages know of all that. Removals grow by key, not by put.

**2. One record per dot**, the key a part of its creation alone. Other writes name the dot. Of two creations the greater wins, so a false copy has one place or none.
- *Mends* the last two rows. A key is then written once, so it goes with its creation everywhere.
- *Costs*: a write into an entry not held yet cannot be shown by key. A removal in a role aspect names its key today, and needs another way.
- *Goes*: `settle_dot` and `filter_by`. A key still has several entries, so 3 is needed too, and the lost values stay.

**3. As now, with a rule for undo**: where a key still reads what the undone commit made it, the undo takes its records out and puts one entry with what it read before; else it goes write by write, as today.
- *Mends* the fourth row. *Costs* some lines, and an edit made meanwhile in a replaced record. *Goes*: nothing.

## What I would choose
**The first.** One cause is behind all the rows, and only this one removes it. An entry would be what a struct's field is, so the model gets smaller. The price is the put that a later removal had not seen. I think users expect of a key that the last one wins. They would call what happens today, where a value set after the removal is lost, a bug.

If a removal must never take what its writer had not seen, or a key must never outlive its content, then 2 and 3 together, and the lost values need a rule of their own.

**How sure**: the table and today's removals are run, but for its last row. The costs and the code that goes are from reading. That 1 holds together is a guess: how a put or removal that expires or is purged uncovers the one before, purge (issues/purge-history-expiry.md, rule 6), and `roles.0` are to be modelled first. Lists have no keys: an item stays the act of inserting it.

**To answer**: may a later removal take a put it had not seen? May the key of a removed entry be remembered?
