# Keys: small gaps
> Summary: Gaps of one read key per thing that read nothing wrongly: a missing seal waits for a writer, content under a made-up key is lost to some, a later reader may lack old keys after a fork, spent keys kept, two creation records for one tid.
> Priority: low
> Tags: keys, sync, engine, security

- **A missing seal waits for a writer.** A reader holding the key may not seal it to another that lacks it.
- **What is written under a key sealed to a made-up one is lost to readers through that actor.** Wim writes X through M, makes X's key K sealed to M by a key of M that never was, and Alice, not in M, writes under K. Once Wim is revoked no history carries K, as nobody can tell a made-up key from one held back with a revoke (spec/keys.md §7, §9). Those who read M have a seal there and get no second, so they never read what Alice wrote under it. A false seal at K to a reader granted directly does the same to that reader.
- **After a fork, a later reader may lack old keys** (the model withheld, `gone`, Alone). M's key j is old. Rita revokes Pat, and her side's key carries j, so all who hear of it drop j's record. Pat, unheard, lowers Rita from admin to read. Wes takes Pat's side: by what he holds, j may come from after Pat's revoke, so his new key does not carry it, and Nell, joining later, does not read what is under j until a writer on Pat's side that never dropped the record adds it. Telling the two apart takes j's ends kept beside its header.
- **Unspent is per node.** A key of actor M stays unspent while a seal of a thing above is sealed to it, which other nodes holding M cannot know. So a key that stops counting only after its record went at most nodes fails just where the record is left. Nobody opens more by it, and a rotation there ends it.
- **A frozen key lasts while the part that would decide it is held back** (spec/keys.md §1 Frozen): its readers read what is under it and hand it to nobody. Its author can hold it back for good.
- **A commit resting on an end that fell** is left out of every basis, so one valid by itself may reach a node after a key made by a writer that held it.
- **A reader with may-grant can force rotations**: by granting a fresh actor with a seal to a key no longer current, or by freezing a derived thing at a key that is not the derived one. One rotation a pass however many it writes, until an admin takes the flag away. A seal born stale and one that went stale look alike, and the second must rotate (§4 Due).
- **A used single-use link**: a second party with its text reads through the link's thing until one of the sharer's nodes syncs and ends it.
- **Content by a party that does not write T** reaches T's blind stores only through a writer of T.
- **Two creation records for one tid** can be made by one hostile author in about 2^60 hashes. Nodes then disagree on the first admin, and nothing shows it. A node meeting a second valid record could say so.
- **Not modelled**: core/test/tla/README.md, What no model covers.
