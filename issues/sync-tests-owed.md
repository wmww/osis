# Sync tests still owed
> Summary: What sync promises or handles that no test runs: security on a recording world, scenarios from the old sync's bugs, cases built but never run end to end, API behaviours, and work counted at two sizes. Drop a line when its test lands.
> Priority: normal
> Tags: sync, tests

How sync is tested: notes/sync-test-harness.md. The old sync's issues and tests are in git before e1bafb8ca (issues) and e499872aa (metadata and shred modules).

## Security, on a recording world
- A node keeping a thing in a blind store never holds in clear a secret or a writer's identity, or an overwritten value (a value, map key and aspect name: `retention::a_purge_reaches_one_away_for_long`).
- After a purge, or a dropped blob, the forensic attack finds nothing after a crash at any write of the forgetting.
- After a node is revoked from an account, outside readers keep its writes, and a stamp it makes after is taken by no store.

## Scenarios
Convergence:
- A judgement staged while a fetch is out: a body is not deleted by a node still fetching what covers it, and one killed by a write the node holding it lacks stays until the cover is there.
- The node deleting a part and one holding it judge a part differently: no endless loop of delete and log again.
- A body held only by readers comes back with its chunks, tree nodes and pages.
- A delete on partial evidence would lose a write (a lowering not yet arrived): only tested on a fake ground.

Hostile parties:
- A blind store that says it is full through a revoke, a rotation and a new grant. (One that refuses role entries, holds back or forgets: `bent::one_bend_plain`.)
- A forged copy with junk in a section writers cannot open, planted at a blind store with a lower blob id.
- A writer framing one thing's node over another thing's chunks.
- A peer sending junk copies again and again.

Restarts and failures:
- A restart forgets no chunk repair and no source a revoke's wait counts.
- A refusal lost with its connection is learned again.
- A device failing inside a call (`grant`, `write`, `set_role`): the call may have applied, so the harness must read after the restart what really happened.

Other:
- A thing synced again after its release reads what a node syncing it for the first time reads, its forks' sides included.
- A node keeping a thing in a blind store logs a revoke before the content announced after it.
- A superseded ephemeral part whose superseder is purged; a dead expiring write covered before its expiry.
- A record whose creation is invalid at a sweep and valid again later.
- A refreshed ephemeral value read through a node whose clock is behind.
- A LAN route replaces a relayed connection at the first announcement.
- The whole feature list with nodes that only sometimes reach each other and no relay.

## API behaviours
- Chat between synced nodes: a deletion reaching a new node; a participant kicked while offline has its late post refused, and gets it back when added again.
- Revoking a node while a link stands: the list returned is not empty, the revoked node can still join by it, and no longer after `end_link`.
- Redeeming after a joiner left, after a node was revoked, with a wrong target, with a stalled pull, with one peer refusing.
- Tracked reads of `role_on`, `holders`, `backlinks` and `stream` at a connected node.

## Work at n and 10n
- A write's judgement and cover work flat in history; a chat post flat in history and participants.
- A role change judges only the units it touches; role entries grow with changes, not with the actors each one seals to.
- A first sync into a blind store linear; a reader many rotations behind catches up in few steps.
- Many idle units cost nothing.
- Dropping entries faster than a source deletes sends each once. One connection's flood barely delays another.
- Connections and shared-set work at a hundred and a thousand LAN nodes.
- What a revoke's copy costs a unit per listed commit, and that it leaves with the last write it judges.
