# Keys: what the new design leaves open
> Summary: Small gaps of one read key per thing that read nothing wrongly: old rotations kept too long, a missing box that waits for a writer, frozen keys, two creation records for one tid.
> Priority: low
> Tags: keys, sync, engine, security

- **A missing box waits for a writer.** A reader holding the key may not box another reader that lacks it, so with every writer away that one waits.
- **What is written under a key sealed to a made-up one is lost to readers through that actor.** Wim writes X through team M, makes X's key K sealed to M by a key of M that never was, and Alice, not in M, writes under K. Once Wim is removed no history carries K, as nobody can tell a made-up key from one held back with a removal (spec/keys.md §7, §9). Readers granted on X directly are boxed at K; M's members have a box there and get no second, so they never read what Alice wrote under it. A false box at K to a reader granted directly does the same to that reader. Where M really had the key, one of its members that writes X brings K along, and where none writes X the later members of M wait for good.
- **After a fork, a later member may lack old keys** (`withheld.py`, `gone`, Alone). M's key j is old. Rita removes Pat, and her side's key carries j, so all who hear of it drop j's record. Pat, unheard, lowers Rita from admin to read: that rotates nothing. Wes takes Pat's side. By what he holds, j may come from after Pat's removal, so his new key does not carry it, and Nell, joining later, does not read what is under j. Any writer on Pat's side that never dropped the record, Pat's node first, adds j. With none, Nell waits until no side of the fork has Rita's removal. Pat's own rotation, had he made one, would carry j. Whoever held j before loses nothing. Telling the two apart takes j's ends kept beside its header.
- **Unspent is per node.** A key of actor M stays unspent while a box of a thing above is sealed to it. M's other holders cannot know that, and a thing nobody writes keeps M's old rotation with its boxes. Storage only.
- **A frozen key lasts while the part that would decide it is held back** (spec/keys.md §1 Frozen): its readers read what is under it and hand it to nobody. Its author can hold it back for good.
- **A commit resting on an end that fell** is left out of every basis. One that is valid by itself may then reach a node after a key made by a writer that held it.
- **A used single-use link**: a second holder of its text reads through the link's thing until one of the sharer's nodes syncs and ends it.
- **Content by a party that does not write T** reaches T's blind stores only through a writer of T (`StoreStamps`, SSC_nodeposit_away).
- **Two creation records for one tid** can be made by one hostile author in about 2^60 hashes. Nodes then disagree on the first admin, and nothing shows it. A node meeting a second valid record could say so.
- **Not modelled**: core/test/tla/keys/README.md, What no model covers.
