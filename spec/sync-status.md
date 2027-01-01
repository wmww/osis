# Sync: status
> Summary: When a source is caught up on a unit, the complete pass that decisions wait for, when a node's own commit is held elsewhere, what `status` says, and when a node is stranded.

**Principle:** status says only what is true now, of the sources connected now. Nothing is synced with nobody connected, and no peer counts as holding something until this node knows it does (spec/sync-judgement.md §4 `known`).

## 1. Sources and caught up
- The **sources** of S are the peers sharing S on a connection up now (spec/sync-opens.md §4). One sharing it by Answering alone counts for nothing here.
- A source is **caught up** on S when, on its connection, each side has read the other's log of S to its end since S was shared there (spec/sync-streams.md §4), and nothing of S is on its way:
  - this node applied what it read, and has fetched, or been refused, all it wants of S there;
  - the source reported applied every message that carried an event of S.

  Traffic of other units does not matter. A source **lacks** an entry only where it would take it.
- S is **heard out** when at least one source is caught up, and every other is too or is full or refusing (spec/sync-streams.md §4 Full, Refused). Full and refusing ones are named and not waited for.
- A **complete pass** of S is what a decision waits for that would be wrong if something more were still to come. It ends once, since it began:
  - S was heard out by streams read to their end from Pulls sent after it began;
  - each connected peer named S has said whether it shares it;
  - each peer whose record holds S as shared (spec/sync-opens.md §5) has connected and had its log of S read to its end, or `PASS_WAIT_MS` (local policy, spec/wire.md §2) has passed.

  With no source and nobody to be waited for on S (spec/sync-set.md §3 To be waited for) it ends at once. But where the node reads S's thing and opens no current key of it (§4), it waits for a source.
  - "Begun after" is an order of events at the node (role commits applied, passes begun, Pulls sent), never a comparison of clocks. After a restart a pass begins again, less what it had waited.
  - `PASS_WAIT_MS` is the only wait on others being alive. At 0 a decision may miss what only an away peer holds, and is healed later; at infinity one peer gone for good would hold every decision.

## 2. Held elsewhere
- A commit the node made is **held elsewhere** when, under each unit the node syncs of the things it touches, some source holds each body of it that S must hold (spec/sync-judgement.md §3), by `known`, or holds a snapshot there covering it. An entry counting as lacking there does not count (spec/sync-store.md §6 Wraps of one blob).
- Where no other node may hold a body, as none but the node acts as any actor with read on the thing, it waits for none, and records nothing.
- The node records it durably per entry, once, whatever it judges of the commit later. Copies under other units are not waited for.
- **A self-revoke** the node holds, by an actor it acts as (spec/permissions.md §2.3), is judged alike, but a peer counts only where its side (spec/sync-opens.md §3) still has a role on the thing with that self-revoke applied. One that answered what follows its Show (spec/sync-opens.md §6 Passing it on) holds it. Each peer with such a role that is connected or has a record is to be waited for, whether or not it shares the thing. A loss of read (spec/keys.md §12) counts own commits held elsewhere only as recorded.

## 3. Status
- **`status`** says of a thing how it stands by the units carrying it that another node may hold (§2), and whether a source of them is full or refusing. Of several, the first:
  - stranded (§4), with who stranded it;
  - synced: there is no such unit, or one of them has a source, each that has one is heard out with each own commit under it held elsewhere, and each own commit on the thing is held elsewhere under one of them;
  - no source: none of them has one;
  - syncing: any other.
- **Of everything** it says the same of all that the node holds: stranded where anything is, synced where each is. Waiting for it to say synced is how a node waits until others hold what it wrote.
- **History complete** for a thing: a complete pass of every unit carrying it has ended.

## 4. Stranded
- A node is **stranded** on a thing when its role there is read or above, it opens no current key of it (spec/keys.md §4), and a complete pass of the thing's units begun since it found so has ended. It may still read what its earlier keys open. On a destroyed thing it is not.
- It asks nobody: every writer sees which actor lacks the seal and adds it (spec/keys.md §6), and a stranded node that may rotate does (spec/keys.md §4 Due). It is reported to the node's user once per stranding.
- **Who stranded** it: at each current key it cannot open, who sealed that key to an actor the node reads the thing through and holds the named keys of; with no such seal, the key's rotator. It is what the node sees, not a verdict.
