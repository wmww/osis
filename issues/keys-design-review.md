# Keys branch: what it adds beyond the proposal and vision
> Summary: For Tess's review before ballast-simple-keys lands: each mechanism the branch has that neither her proposal (`git show a6769d40a1` of the design issue) nor vision/ asked for, why it came, its size, and where users would notice a difference.
> Priority: normal
> Tags: tess-call, keys, spec

Parts 1, 2, 3, 7 and 9 and the undecided half of 8 leave with issues/permissions-unit.md: the spec no longer has them.

Sizes are rough: spec lines (long lines) and non-test source lines. "Main" is origin/main's spec. Ordered by size.

## Mechanisms nobody asked for

**1. Actors' logs** (as built; the spec has permissions units instead). Each thing actor's role commits sync as a unit of their own, its **log**. A node follows the log of every actor that a thing it holds reaches. A blind store follows them too.
- Why: on main, each unit carried its actors' keys and removals ("Carried"). With 10^7 things under one account, one device change wrote 10^7 rows, and a node above an actor could not tell which of the actor's keys count (1474938c8b).
- Without it: Alice removes Bob's laptop from her account. Every thing the account reads must take a new row, or the things above never learn of the removal.
- Size: spec ~40, code ~1,000 (closure/units.rs, sync opens/streams naming).
- Main: in another form, carried under every unit.

**2. Grant secrets, marks and leaves by Opens** (permissions.md §2.2 `secret`; commits.md §2 Marks, Opens; §4 Undecided; sync-judgement.md §2 Evidence). Each grant has a random secret. A role commit's header carries a mark per grant it writes, made from that secret. A leave (a self-removal) carries the secrets that open the marks of the commits that granted the leaver. A grant's part is shown only where the grant is used.
- Why: followers of a log would otherwise see every member of a team. With marks, a member is shown only once it acts on your thing. A follower holding a header without its part still knows whom it may grant, so "undecided" is exact (f729309eba, fda94d3a6d).
- Without it: Carol holds a doc that Alice's team reads. Carol sees the whole team, Bob included, though Bob never touches her doc.
- Size: spec ~20, code ~1,300.
- Main: no. Main showed grants as evidence under every unit.
- Simpler: rosters in the clear to followers, as the proposal had. The cost is team membership privacy.

**3. Blinded box names** (keys.md §3 Box names). A box is filed under a hash of its actor's grant secret, so only those holding that grant see whom a key is boxed for. A follower sees only how many boxes there are.
- Why: same privacy as 2. It replaced `seals.0`, which named every actor boxed at a key to every follower (d7b297fa91, fb7f382fb0, 8c1b30f820).
- Without it: a follower reads the member list off the boxes.
- Size: spec ~5, code ~500.
- Main: no.
- Simpler: drop it together with 2.

**4. What counts across forks: held beside, and keys counting by what they seal to** (commits.md §2 Held beside; keys.md §1 makes it count, least set). A role commit names besides its basis the applied commits its basis may not reach. A key counts only where its commit's ends stand and the keys its own boxes seal to count.
- Why: without held beside, a writer's rotation travelled without the removal it held, and a node re-sealed the removed party (408c5ff8c2). Without counting by sealed-to keys, a thing written through a forked actor rotates for ever (2c43797faa, 039fe21f76).
- Size: spec ~10, code ~250.
- Main: no (main had no basis). The basis itself was in the proposal.
- Simpler: none found (issues/keys-rules-audit.md: held_beside.py fails with one list).

**5. Leads back, close marks and ring grants** (keys.md §6 Left out; §6 Who boxes whom; sync-judgement.md §2 Evidence, rings). An actor whose current keys lead back to an old key of X is left out of X's new key, and the rotation marks it closed. A thing's units carry the grants on every ring through it, so a writer can see a ring of any length.
- Why: Doc and Team read each other. Without it, each seals to the other's current key, they rotate against each other without end, and a party removed from one gets every key made (ee5e83c652). Close marks stop a loop when an actor is un-made on one side of a fork (9da5ae22a3). Ring grants were added because only rings of two were seen (22e56b6453).
- Cost: after a rotation in a ring, the others wait one round.
- Size: spec ~6, code ~200.
- Main: no. Main had "left-out records" with causes, a different thing.
- Simpler: none seen. Refusing rings at grant time fails for concurrent grants.

**6. Retained copies and the retain bit** (keys.md §13; permissions.md §2.2; header `retains`). A node that loses read keeps a read-only copy where the ending says retain. A removal says it by a bit in the header beside the ended actor.
- Why: copies were on main. The bit replaced a grant rewritten with `until` 0, which holders and followers read differently (25902edd2a).
- Size: spec ~12, code ~250 (keys/lost.rs, flows/grants.rs).
- Main: copies yes, the bit no.
- Simpler: always erase, and leave copies to apps. Vision does not ask for copies.

**7. Ends in the header** (commits.md §2 Its ends are in its header). A role commit's header names each actor it may take down and whether it closes its thing.
- Why: anyone with a role could hand out a role commit's header without its part. Nobody could tell whom it ended, so nobody rotated, for good (f18a37cdda, 8cc6ff8812).
- Size: spec ~6, code ~90.
- Main: no.
- Simpler: none; it is small.

**8. Frozen keys, and undecided parts** (keys.md §1 Frozen; commits.md §4 Undecided). A key whose commit cannot be judged yet (its evidence held back) neither counts nor fails. It opens what was written under it, but nobody is boxed at it and nothing rotates for it.
- Why: a writer could withhold a part to give a removed party a key, or to stop everyone else (f18a37cdda).
- Size: spec ~10, code ~100.
- Main: "undecided" existed in another form (a role undecided until a pass ends). Frozen is new.
- Simpler: none seen. issues/keys-after-the-build.md: its author can keep a key frozen for good.

**9. Actor names in the key proof** (sync-opens.md §2). After the signed proofs, each side names every thing actor it reads, hashed with the peer's challenge, so the peer knows what to challenge.
- Why: the proposal's challenge needs the verifier to know which actor to challenge (ee5e83c652).
- Cost: a peer that knows an actor's tid learns that this node reads it.
- Size: spec ~4, code ~100.
- Main: no (main proved by signature only).

**10. Another side's content waits** (keys.md §10). Content opened only under keys from the losing side of a fork is held, read by nobody and passed to nobody (d33f6b11eb).
- Size: spec 1, code ~50.
- Main: no.

**11. A bound on a key's `n`** (keys.md §1). A record's `n` may be at most one more than the role commits its basis reaches.
- Why: a hostile writer signing the greatest `n` gave every later key the same floor, so grants without history protected nothing (8319b69198).
- Size: spec 1, code ~20.

**12. Every key has a public half** (keys.md §1 `kem`). Vision gives one only to thing actors. A writer that had not heard a thing became an actor must still be able to box to its next key (notes/keys.md). It is small; listed in issues/vision-inconsistencies.md.

Smaller rules kept from main, in neither source: the loss waits (`LOST_HEARD_WAIT_MS`, a self-removal waits until it is "out", keys.md §12) and spent keys and tips (keys.md §9).

**Removed** from the spec in 4c7149fe27, code to follow: statements and the "used" rule (engine closure/used.rs, 258 lines).

## Where users would notice a difference from the proposal
- **Who sees whom.** Proposal: T's holders see T's roster, the grant chains of whoever writes T, and removals inside actors for parties already seen. Branch: T's readers and blind stores follow the log of every actor T reaches. From it they see each role commit's header: when, signed by whom, how many grants, and how many actors each key is boxed for. They see a member only once it acts on T or signs a change to the actor. A peer also learns which actors a node reads (9). A leave shows which commits granted the leaver.
- **What a removed party keeps.** The proposal said only that old content stays readable if obtained. On the branch a node that loses read drops the thing's keys and content, its own writes included (keys.md §12). It keeps a read-only copy only where the ending says retain: the remover's choice, else the thing's `retention^.0` default, which erases when unset.
- **When keys rotate.** Mostly as proposed: in the removing commit, actors at the end of a sync pass, other things before their next write. New: a rotation is also due whenever a box is there that the roster does not ask for, or a writer cannot open a current key. So a false box costs a rotation, not a lockout. Things in a ring wait a round. A self-removal carries no rotation; the next writer makes it. A key whose evidence is held back is frozen.
- **What a blind store does.** As proposed, it checks stamps and deletes by the writer's path against the roster it holds. It does not have the proposal's deposit bucket: a non-writer's content reaches it only through a writer of the thing. It has no per-actor budget: role commits are taken on their signature and count toward no cap (issues/resource-limits.md). There is no batched re-stamping. It follows actors' logs, so it learns more than the thing's own roster. It serves every side of a fork.
- **The public** can be granted at most read, without may-grant (permissions.md §2.4). The proposal allowed any role (issues/public-as-normal-actor.md).
- **Granting an actor makes you its follower** (sync-judgement.md, Whom a log is served). Anyone who may grant on a thing shared with a node that has M's log can follow M just by granting M a role there. Story: Bob was in Alice's team M, kept his old grant parts, and was removed. Bob grants M a role on a thing of his that Alice's node holds. He now gets M's log, and through the blinded box names reads which of the members he already knew are still boxed at M's keys, so he sees who is still on the team.
- **Evidence for a delete or a signed proof lasts only for the connection** (sync-judgement.md §2 Evidence; sync-opens.md §6 Show). No unit carries it. Whoever signs it shows it, and the receiver holds it only while that connection is up. This is a holding rule, not a new commit or message. Story: Dave writes Alice's doc through his team and deletes an old entry at Carol's blind store. Dave shows Carol the grants of his path. Carol judges the delete by them, then drops them when Dave disconnects.
- **Following outlasts the grant** (sync-judgement.md §2 Logs). D's holders keep following M after M's grant on D ends, for as long as D still carries a commit or stamp signed through M. Story: Alice removes team M from her doc D. Carol, who holds D, keeps receiving M's log, so she keeps seeing M's role changes until the last thing in D that a member of M signed is gone.
