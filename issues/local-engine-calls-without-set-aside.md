# A fault in peer data at the end of a local sync write closes the node
> Summary: Work at a transaction's end, over data that peers wrote, mostly does not set aside an item that faults. So one such item closes the node or has every later write fail, and it may not open again. A damaged row does the same. No trigger by a peer is known.
> Priority: normal
> Tags: security, engine, sync

`close_pass`, `note_complete_pass`, `shredding`, `released`, `revoke_done` and `tick` are `local` calls: an error fails the step (notes/sync-driver.md, Failures). The fault is not theirs but of an act at the transaction's end. The drop table takes one as the item's own (`drops::act_steps`), and vouches, covers, re-snapshots and keys do in steps of their own; the other acts of `end_flows`, `end_drops` and `end_settle` do not.

**Who could cause it**: a peer that writes what this build takes as good and an act then fails on. Each such input is a bug of its own (`Error::is_fault`); this is about how far one reaches.

**Taking the error at the call does not mend it** (run, a fault planted in `leaving::settle`): a table's key stays due, so the end of every later transaction faults on it too. A write of the app on another thing fails, and so does an arrival and the transaction that is to set it aside (`Engine::set_aside_arrival`, read). The node would be up and store nothing. Only an act driven by what its own transaction changed (`Work`) is not asked for again.

**A restart does not end it** where the fault is of stored data: an open judges every key again in its first transaction, so `Engine::open` fails too (run). It ends one of something wrong in memory alone.

**To decide**, per act: what is left undone while its key is aside, until the next open, and whether that is safe.

**Direction**: the end sets the faulting key aside and tells. That needs each act to take one key and its verdict, where most settle a whole table in one call (issues/verdict-remnants.md, No one driver). A thing not let go of or a history row not dated is a leftover. A validity flip or the node closure not followed is not: content of somebody revoked would stand.

**A damaged row** is the same from below (read from code): a store read that fails in the work after a commit closes the node (`Engine::after_commit`; notes/local-store.md, Failed reads), and a row damaged for good closes it again after each open. First say what a node does with one: tell it, and refuse what reads it. No test fails a read under the client port, as the store's cache answers before the disk does.
