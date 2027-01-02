# A thing whose mint admin is gone ends up forked for good
> Summary: Global key-unit tracking causes nearly every thing whose mint admin lost its role to fork permanently on the next succession; fix by scoping tracked successions per thing, stopping once an actor has no role on the thing, and letting re-grants act going forward without reopening earlier ended grants.
> Priority: critical
> Tags: perm, keys, security, spec, sync

Modelled stories showing the old failure: `core/test/actor-model/tests/mint_admin.rs`.

## The problem and motivation
Every grant on a thing T descends from its mint admin F. Under global key-unit tracking, every node holding T follows F's key unit forever—even after F leaves T or is revoked from T.
1. F (an owned actor) mints T, grants Olga admin and Dan write, and Olga grants New read.
2. F's role on T ends (self-revoke or revoked by Olga).
3. Later, F's keys change by a succession S for reasons unrelated to T.
4. Because S is evaluated globally against T, F's earlier grants are put in question. F has no role on T to vouch, and Olga's role rests on F's grant (so her vouch is circular).
5. Result with everyone honest: nodes that held T show a permanent fork, new nodes of Dan go pending, and blind stores serve F again. No act of Olga's ends it.

Keeping F responsible for vouching after its role ends (`Rule::Mine`, issues/attack-on-the-rules.md) fails on two counts: F's nodes would have to remember every thing F gave away and push vouches to them on every key change (against *Revoked is never held*), and it still breaks whenever those nodes are gone.

At root, **an actor whose role on T has ended should stop affecting T** during normal operation.

### Why "read T without S" eviction is ruled out
Evicting S whenever T holds no commit signed with S's keys and F has no role on T *when read without S* breaks security against an active hijack:
- Suppose F is still admin of T and replaces its keys (S) on a node that does not sync T, so T holds no commit signed with S's keys yet. Olga, Dan and T's blind store receive S on Day 1.
- On Day 2, a hostile party holding F's old keys forges a grant to another hostile party and a revoke of F, and sends both to Olga, Dan and the blind store.
- Reading T without S gives F no role on T, so Olga, Dan and the blind store all silently evict S, accept the hijack with no fork shown, and seal new data keys to the hostile party—even though they already held S before the hijack existed.
- Worse, a surviving node of F that holds T and receives S together with the hijack reads T without S, sees F as revoked, drops T, and never writes an answer.

## Target design: per-thing succession tracking
Scope which successions apply to T to T's own unit instead of evaluating a node's global set of key units against T:

1. **Per-thing succession set.** T's role entries include references to the successions that apply to T (32-byte references to deduplicated succession blobs). Judging T reads *only* T's commits and T's tracked successions—never successions the node happens to hold because of another thing. Lowerings and vouches on T name only successions already tracked in T, and naming S in a lowering or vouch does not pull S into T.
2. **While F has a role on T:** nodes holding T (including blind stores) watch F's key unit and bring F's new successions into T immediately. So revoking a party behind F still takes effect on T even if the revoker's node does not sync T.
3. **Once F has no role on T:** nodes stop watching F's key unit for T and refuse bare successions of F on T:
   - **Readers and writers** (which have a trust set) check their own reading: they refuse bare S when F has no role in their reading, and drop an already-held bare S (not backed by an answer from F) if F ends up with no role in their reading. This heals the offline-reader race (had Olga's grant, then S, then Olga's revoke of F), while keeping S in a Day-2 hijack (had S before the hijack's grant, so F keeps admin in their reading).
   - **Blind stores** (which use the open reading and have no trust set) refuse bare S when F has no role on any side (so in an honest hand-over, S never enters), and keep any S they already took in (they cannot tell a mid-rotation revoke from a Day-2 hijack).
4. **Contesting a hijack (answers pull S in).** Even when F has no role on T at a node (for example, a hijack reached that node before S did), that node accepts S when it arrives with an **answer** for S on T signed with S's new keys. That turns the hijack into a visible fork once any surviving node of F opens T and answers, while preventing readers or outsiders (who lack S's new keys) from weaponizing F's public key unit against T.
5. **Re-granting F later acts going forward only.** If Olga later grants a departed actor F a role on T again naming F's newer keys, neither that grant nor ordinary commits made under it pull S in to question F's commits from before F lost its role (otherwise re-granting a departed mint admin forks T again and F's vouch is circular through Olga's grant). Only an explicit answer for S by F, or S having entered T while F still held a role under the old keys, puts the old keys' commits in question.
6. **Drop `Rule::Mine` and "the road of an actor's own word".** An actor whose role on T has ended keeps nothing of T and owes no vouches on T when its keys change later.

## What this gives, and remaining trade-offs
- **Honest hand-overs never fork:** once F has no role on T, F's future successions never enter T—even if Olga or Dan share other things with F. Blind stores stop following F's key unit for T and never resume serving F.
- **No bystander weaponization:** a reader or peer on T who sees F's public key unit cannot push a bare succession of F into T after F's role ended, because they cannot sign an answer with S's new keys.
- **Hijack split before F answers:** if Node 1 received S before a hijack and Node 2 received the hijack before S, Node 1 stays protected and shows the fork while Node 2 temporarily accepts the hijack (having refused bare S). Node 2 finds out as soon as a surviving node of F opens T and writes an answer signed with S's new keys. If no node of F ever opens T again, Node 1 staying safe while Node 2 stays on the hijack is still strictly better than both nodes and blind stores silently surrendering to the hijack.
- **Revoked mid-rotation (narrow race):** if S entered T while F still had admin and Olga revokes F *before* F answers S, S stays unanswered on T at blind stores and newcomers—the unavoidable cost of blocking the Day-2 hijack, which produces the same commits.
- **Offline non-admin race heals; offline admin race (residual):** a reader or writer that picked up bare S locally before receiving Olga's revoke drops bare S once Olga's revoke arrives. An admin that was offline for Olga's revoke and writes a vouch naming S before syncing T does not pull S into T by naming it alone, unless S is already tracked on T.
- **Leave-before-sync race (residual):** if F leaves T and replaces its keys before the leave reaches a node, that node sees S before the leave and sees a local fork without pushing bare S to nodes that heard the leave first.
- **Re-granting a departed mint admin:** works cleanly with no fork and no circular vouch, since the new grant and commits under it act going forward only.
- **Hostile departed mint admin:** can still actively push an answer + S (or a backdated revoke under old keys, `any_ex_admin_forks_a_thing_by_an_earlier_date`) to fork T for newcomers. This is mathematically unavoidable without an external witness or chain (notes/impossible.md).

## Next steps (model and attack first)
Model and independently attack this design in `core/test/actor-model` before updating spec or code:
1. Remove `Rule::Mine`, add per-thing succession tracking (reader/writer own-reading refusal + dropping bare S; blind-store open-reading refusal + keeping already-held S; accepting S with an explicit answer for S), scope lists/vouches to T's tracked successions, and make re-grants + ordinary commits under them act going forward only.
2. Verify all stories in `core/test/actor-model/tests/mint_admin.rs` pass with `FINE` (no fork, no pending, blind store does not serve F), including when Olga or Dan also hold S from another thing.
3. Model and attack the hard cases:
   - Day-2 hijack after S reached Olga, Dan and the blind store (verifying all three block the hijack and F's late-syncing node still answers);
   - hijack split (Node 1 had S first, Node 2 had hijack first, then F answers and Node 2 sees the fork);
   - offline reader/writer dropping bare S after receiving Olga's revoke;
   - re-granting a departed mint admin at newer keys and writing ordinary commits under the new grant (verifying no fork and no circularity);
   - hostile rival successions after F left T vs. while F still has a role on T.
