# Sync tests still owed
> Summary: What sync promises or handles that no test runs, by what a fault there would cost. Drop a line when its test lands.
> Priority: normal
> Tags: sync, tests

How sync is tested: notes/sync-test-harness.md. Not checked line by line against today's tests.

**Secrets and deletion**
- After a purge, or a dropped blob, the forensic attack finds nothing after a crash at any write of the forgetting.
- A node keeping a thing in a blind store never holds in clear an overwritten value (a value, map key and aspect name: `retention::a_purge_reaches_one_away_for_long`), a secret or a writer's identity.

**Losing a write**
- A judgement staged while a fetch is out: a body is not deleted by a node still fetching what covers it, and one killed by a write the node holding it lacks stays until the cover is there.
- The node deleting a part and one holding it judge it differently: no endless loop of delete and log again.
- A delete on partial evidence (a lowering not yet arrived): only tested on a fake ground.
- A body held only by readers comes back with its chunks, tree nodes and pages.
- A superseded ephemeral part whose superseder is purged.

**Hostile peers**
- A blind store that says it is full through a revoke, a rotation and a new grant.
- A forged copy with junk in a section writers cannot open, planted at a store with a lower blob ID.
- A writer framing one thing's node over another thing's chunks.

**Restarts and returns**
- A device failing inside a call (`write`, `set_role`): the harness must read after the restart what really happened.
- A thing synced again after its release reads what a node syncing it for the first time reads, its forks' sides included.

**What people do**
- A participant kicked while offline has its late post refused, and gets it back when added again.
- Revoking a node while a link stands: the revoked node can still join by it, and no longer once the link's role is revoked.

**Work at n and 10n**: a chat post, in history and participants; a first sync into a blind store; a reader many rotations behind; hundreds of LAN nodes; what a revoke's copy costs a unit per listed commit.

**The harness**: a whole world is checked as it is dropped only if it still stands where its last run left it (`World::must_holds`, `harness/quiet.rs`). About twenty default tests end on a commit, a clock jump or a disconnect, so what the per-unit check misses there goes unseen. Running on at the drop raises notifications those tests never expect.
