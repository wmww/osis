# Simplify actor successions and clear opaque-actors blockers
> Summary: Cut avoidable complexity from succession rules (lower vs read-only rotation, rival vouches, arrival-time persistence, outsider fetches of `told`) and clear the remaining bugs on this branch.
> Priority: normal
> Tags: perm, keys, engine, sync, security, spec

The succession and authorship rules in `spec/actors.md` are where almost every subtle bug on `plumb-opaque-actors` lives. Simplifying those rules before building further is cheaper and safer than patching around them.

## Simplifications to study and build
1. **Separate read-only rotation; evaluate dropping writer-made lower write+read successions.** Today a lower succession replaces write and read together, so reader churn triggers vouches everywhere (issues/readers-keys-cost-words.md) and two-tier write/whole DAGs drive most of `core/perm/src/unit.rs`'s complexity. A read-only succession hides no writes and needs no vouches; if only admins replace write/admin keys, the cross-tier `Family` machinery in `unit.rs` collapses. Check what liveness is lost when only a writer is online on a backing thing, and confirm with Tess if dropping writer-made write rotations changes a user-visible property.
2. **Stop vouching against rival successions this node does not go by.** Currently each whole succession from a revoked admin forces vouches across every thing the actor wrote (`core/engine/tests/it/attack.rs`, `whole_successions_by_replaced_keys_make_nobody_write`; issues/readers-keys-cost-words.md). A node that already goes by an honest succession should not amplify a rival's spam into vouches.
3. **Bound unvouched arrival-time persistence.** A node that cannot vouch should not keep counting an unvouched old commit forever (nor keep sealing keys for a role resting on it), closing the silent divergence and infinite rotation loops in issues/kept-where-had-in-time-alone.md.
4. **Bound what outsiders hold of `told`.** They cannot open it, but where a revoker reaches an outsider alone and is then lost, that copy is all by which those behind the actor get the new keys. So whoever follows the actor keeps it for the sets that are current, and drops it once they are replaced, in place of one for every succession ever (issues/actor-aspects-grow.md). Built with issues/actors-not-things.md.

## Existing blockers to clear alongside this
- Critical date holes (also on `main`): issues/who-left-revokes-dated-before-its-leave.md, issues/what-a-links-text-still-takes.md.
- Untraced bugs in `osis-perm`: issues/perm-and-model-differ-in-two-worlds.md, issues/a-node-alone-never-rests-in-a-loop.md.
- Newcomer safety: issues/a-revoked-founder-speaks-to-who-comes-after.md, issues/a-thing-counts-as-read-too-early.md.
- Blind-store room during a key fork: issues/a-rival-of-keys-lives-on-at-a-store.md (quota per key set, choice 4 beside 1).
