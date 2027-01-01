# Whose commit is it, once an actor's keys have changed
> Summary: Study under way, not a design: whether arrival may decide only what a node vouches for. It may for content. For role commits it may not: a revoke hidden until its vouch gives the revoked admin its role back. What may hold instead is what the node last read, which is its trust set. What is not worked out yet.

**Modelled** = a story by hand, run in roles-model on the branch `whose-commit` (not landed). **Argued** or **guess** = not run.

## The question
vision/permissions.md (Vouches) has arrival decide whether a node may vouch for a commit. Read literally, it decides nothing else: after a succession each commit by the replaced keys is hidden until a vouch for it is held, at every node. What counts is then a function of the commits held and the trust set.

## Content: it holds
A text of F's is hidden from when the succession comes until the vouch does, then counts again (modelled). No role rests on content, so the gap leaves nothing behind (argued; purge requests not looked at).
- **Price**: where the revoker syncs the thing and vouches at once, the gap is as long as the vouch takes to follow the succession. The two travel apart, as an actor's keys sync by themselves and name no thing. Where the revoker does not sync it, all of F's texts are gone from view at every node until somebody who may vouch is up. A channel that F alone writes waits for a node behind F.

## Role commits: it breaks
**Hiding a text shows less. Hiding a revoke gives a role back.**

Mallory minted T and let in F, Ann's account. Ann, as F, revoked Mallory; Rita, a reader, has that. Later Ann revokes an old laptop from her account: F gets new keys, and Ann's node vouches on T at once for all F did.
1. Rita gets the keys before the vouch. F's revoke of Mallory is hidden, so Mallory is an admin again.
2. Mallory revokes F, with today's date. That stands at Rita, and she trusts it.
3. The vouch comes. It rests on F's role, which Mallory's revoke took. Rita stays on Mallory's side, with no fork shown.

All of it modelled. Without step 2 the vouch mends the reading, but what a node sealed to Mallory meanwhile stays sealed (argued). No luck is needed: whoever knows F may sync its keys for ever, so Mallory can bring them to Rita, with the revoke (argued, not run in the engine). Sending the vouch in one batch with the keys mends only what Ann's node sends.

Givings are no better: where F made Olga an admin and Olga revoked Mallory, F's grant is hidden, and the revoke falls with it (modelled).

## Today's rules break by the same thing
Ben, also behind F, had made the revoke of Mallory, and Ann had not heard of it. Her vouch names what she had, and so answers the succession (spec/actors.md §5.3). That ends that the revoke counts at Rita for having come in time. Mallory revokes F and Olga, another admin. Olga's word for the revoke comes too late: Rita stays on Mallory's side, unshown (modelled).

So no vouch may end by its silence a revoke that a node had read.

## What may hold
**A node reads as their author's the role commits that stood in its last reading.** That is trust (spec/validity.md §5.1), widened from takings to every role commit that stands. Arrival then enters by the trust set alone, and content goes by vouches alone.
- All three stories come out right (modelled). With only takings trusted, the one of Olga's grant fails (modelled).
- "In time" and answers would go from the rules (guess). What a succession takes by its date is not looked at.
- One who comes new to all of it has an open fork to settle wherever Mallory revokes F, as by today's rules (modelled).

**What it leaves**: a role commit that one node had and nobody vouches for counts there and nowhere else. An answer was to end that, and may not. Direction (guess): it is a side of a fork as any, shown to the user, and a node seals no key by what stands on its trust alone.

## Not worked out
Named ahead; an honest end left open; who replaces keys, and rest; path keys; several authors; a node new to a thing. No search has been run.
