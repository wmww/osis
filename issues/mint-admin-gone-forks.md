# A thing whose mint admin is gone ends up forked for good
> Summary: Global key-unit tracking causes nearly every thing whose mint admin lost its role to fork permanently on the next succession; fix by scoping tracked successions per thing and stopping once an actor has no role on the thing.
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

At root, **an actor whose role on T has ended should stop affecting T** during normal operation. A naive validity rule ("ignore S if F has no role on T without S") fails: a hostile party holding F's old keys could forge a grant to another hostile party and a revoke of F, making F appear gone and causing honest nodes (even F's own) to ignore S.

## Target design: per-thing succession tracking
Scope which successions apply to T to T's own unit instead of evaluating every node's global set of key units against T:

1. **Per-thing succession set.** T's role entries include references to the successions that apply to T (32-byte references to deduplicated succession blobs). Judging T reads *only* T's commits and T's tracked successions—never successions the node happens to hold because of some other thing. Convergence stays exact: two nodes holding T's commits and tracked successions (with the same trust) read T alike.
2. **While F has a role on T (on any side):** nodes holding T (including blind stores) watch F's key unit and bring F's new successions into T immediately. So revoking a party behind F still takes effect on T even if the revoker's node does not sync T.
3. **Once F has no role on T (on any side):** nodes holding T (including blind stores) stop watching F's key unit for T and **refuse bare successions of F** on T. A new succession of F can enter T after that only alongside:
   - a role commit on T signed with those new keys (such as F's answer contesting a hijack, which requires F's new keys so readers and outsiders cannot forge it), or
   - a new admin grant on T naming those new keys (re-granting F).
4. **Drop `Rule::Mine` and "the road of an actor's own word".** An actor whose role on T has ended keeps nothing of T and owes no vouches on T when its keys change later.

## What this gives, and remaining trade-offs
- **Honest hand-overs never fork:** once F has no role on T, F's future successions never enter T—even if Olga or Dan share other things with F. Blind stores stop following F's key unit for T and never resume serving F.
- **No bystander weaponization:** a reader or peer on T who sees F's public key unit cannot push a bare succession of F into T after F's role ended, because they cannot sign a role commit on T with F's new keys.
- **Active hijacks still caught:** while F has a role on T, S enters T immediately. If a hijack signed by old keys raced ahead of S, F contests it by pushing an answer signed with the new keys alongside S (forming the unavoidable fork of notes/impossible.md).
- **Offline non-admin race heals:** if a reader or writer was offline for Olga's revoke of F, picked up bare S locally from F's key unit, and then syncs T with Olga or a store, they refuse bare S and deliver the revoke; once F has no role on T and no commit on T references S, the node drops bare S from T.
- **Offline admin race (residual):** if an admin of T was offline for Olga's revoke of F, receives S via another thing, and writes a vouch naming S *before* syncing T with anyone holding the revoke, that vouch pulls S into T.
- **Leave-before-sync race (residual):** if F leaves T and rotates keys before the leave reaches a node, that node sees S before the leave and sees a local fork (without pushing bare S to nodes that heard the leave first).
- **Re-granting a departed mint admin:** if Olga later grants F a role on T again after F rotated keys, the grant brings F's new keys into T; since F is now back on T, F's nodes sync T and vouch for F's earlier commits with the new keys.
- **Hostile departed mint admin:** can still actively push an answer + S (or a backdated revoke under old keys, `any_ex_admin_forks_a_thing_by_an_earlier_date`) to fork T for newcomers. This is mathematically unavoidable without an external witness or chain (notes/impossible.md).

## Next steps (model and attack first)
Before updating spec or code, model and independently attack per-thing succession tracking in `core/test/actor-model`:
1. Remove `Rule::Mine` and add per-thing succession tracking (refusing bare S when F has no role on T on any side; accepting S with a role commit signed by S's new keys or an admin grant naming S).
2. Verify all stories in `core/test/actor-model/tests/mint_admin.rs` pass with `FINE` (no fork, no pending, blind store does not serve F), including when Olga or Dan also hold S from another thing.
3. Model and attack the tricky cases:
   - offline reader/writer dropping bare S after receiving Olga's revoke (and checking interaction with sync / judging-again);
   - offline admin race (and whether waiting a complete pass before vouching against bare S narrows it safely);
   - re-granting a departed mint admin after key rotation;
   - a succession that entered T *before* F was revoked while still unanswered;
   - hostile rival successions after F left T vs. while F still has a role on T;
   - blind store refusal of bare S vs. acceptance of S + F's answer in an active hijack.
