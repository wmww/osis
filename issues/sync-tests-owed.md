# Sync tests still owed
> Summary: What sync promises or handles that no test runs: security on a recording world, scenarios from the old sync's bugs, cases built but never run end to end, API behaviours, and work counted at two sizes. Drop a line when its test lands.
> Priority: normal
> Tags: sync, tests

How sync is tested: notes/sync-test-harness.md. The old sync's issues and tests are in git before e1bafb8ca (issues) and e499872aa (metadata and shred modules).

## Security, on a recording world
- A node keeping a thing in a blind store never holds in clear a value, key, secret or writer's identity, live or overwritten.
- After a purge, or a dropped blob, the forensic attack finds nothing at a reader that was away, nor after a crash at any write of the forgetting.
- After a node is removed from an account, outside readers keep its writes, and its deposit under the old head is refused.

## Scenarios
Convergence:
- A judgement staged while a fetch is out: a body is not deleted by a node still fetching what covers it, and one killed by a write the holder lacks stays until the cover is there.
- Deleter and holder judge a part differently: no endless loop of delete and log again.
- A body held only by readers comes back with its chunks, tree nodes and pages.
- A deposit whose parts a held snapshot carries is not promoted.
- Wanted-blob handover (`Engine::take_wanted`): the chunk arrives before the node above it. Without the handover the commit waits for good, and no test builds that order on purpose.
- A delete or promotion on partial evidence would lose a write (a lowering not yet arrived): only tested on a fake ground.

Hostile parties:
- A blind store that refuses every role entry, says it is full, or lies in its own log, through a removal, a rotation and a new grant.
- A forged copy with junk in a section writers cannot open, planted at a blind store with a lower blob id.
- A writer framing one thing's node over another thing's chunks.
- A peer sending junk copies again and again.

Restarts and failures:
- A restart forgets no chunk repair and no source a removal's wait counts.
- A refusal lost with its connection is learned again.
- A device failing inside a call (`grant`, `write`, `set_role`): the call may have applied, so the harness must read after the restart what really happened.

Other:
- A thing synced again after its release reads what a node syncing it for the first time reads, its forks' sides included.
- A node keeping a thing in a blind store logs a removal before the content announced after it.
- A node at sync only sends stranded reports and re-seals with no keyset it does not follow.
- A superseded ephemeral part whose superseder is purged; a dead expiring write covered before its expiry.
- A record whose creation is invalid at a sweep and valid again later.
- A refreshed ephemeral value read through a node whose clock is behind.
- A LAN route replaces a relayed connection at the first announcement.
- The whole feature list with nodes that only sometimes reach each other and no relay.

## API behaviours
- Chat between synced nodes: a deletion reaching a new node; a participant kicked while offline has its late post refused, and gets it back when added again.
- Removing a node while a link stands: the list returned is not empty, the removed node can still join by it, and no longer after `end_link`.
- Redeeming after a joiner left, after a node removal, with a wrong target, with a stalled pull, with one peer refusing.
- Tracked reads of `role_on`, `holders`, `backlinks` and `stream` at a connected node.

## Work at n and 10n
- A write's judgement and cover work flat in history; a chat post flat in history and members.
- A role change judges only the units it touches; role entries grow with changes, not with the members each one boxes.
- A first sync into a blind store linear; a reader many rotations behind catches up in few steps.
- Many idle units cost nothing.
- Dropping entries faster than a source deletes sends each once. One connection's flood barely delays another.
- Connections and shared-set work at a hundred and a thousand LAN nodes.
- What a removal's copy costs a unit per listed commit, and that it leaves with the last write it judges.
