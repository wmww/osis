# A node that lost a role holds what a never-held node lacks
> Summary: Breaks Removed is never held (notes/principles.md): what a removed node still keeps, the designs that failed and why, and where the paused build of the modelled rule stands (notes/never-held.md).
> Priority: normal
> Tags: security, sync, keys, tests, tess-call, keys-rethink

Paused: whether to go on with this rule is part of Tess's rethink (issues/keys-permissions-rethink.md).

## What differs
`World::removed_never_held` (core/osis/tests/it/world/never_held.rs, `driver::NEVER_HELD`, off) compares a node that lost a role with a twin given its present roles and never more. Four tests are ignored on this issue: `a_removed_reader_holds_what_a_node_never_granted_does`, `a_reader_that_left_holds_what_a_node_never_granted_does`, `a_holder_of_a_thing_removed_holds_what_one_never_granted_does`, `a_reader_of_a_holder_removed_holds_of_its_thing_what_one_never_granted_does`.
- **Removed or left**: the node keeps the thing's record and role commits, and its stub's entries, since a strong reference still brings a stub and the source serves whoever was ever covered (`Core::stub_covering_now`).
- **It read through a holder**: it also keeps the thing's sync secrets, under a rule meant for claims (spec/keys.md §15).
- **Invalid boxes** (`bs/` rows, notes/growth.md): a drop marks each invalid box held, so that it never again gives what the drop took. Without the mark: drop, forget, take again, drop, without end. It is a marker a never-held node lacks, and it grows under a flood of invalid role commits.
- **Presence rows** of the thing's units from its days as a reader.

A node only lowered, or still reading, also differs from a newcomer in history it read early. The twin is the wrong comparison there.

## Designs that failed
- **Forget the thing whole at the loss, and cover by present roles only.** Serving whoever was ever covered carries weight: without it a party with no open of its own is never served its removal (a reader through the mint admin's record grant, or one whose only path was a holder's grant). With it, the forgotten node is served the record again and derives the secrets from a mint admin it still reads, before the lowering arrives. It reads, loses, drops, and is served again, for ever (two world seeds stormed so at afee39c26b, 518402525865 and 518402525853; both pass now, and whether the loop went or only the generated history is not checked). A claim does the same from its old box.
- **A stub trimmed to the present role state**: role commits are never compacted, and a grant commit's old box stays in it beside live history.
- **Derive and claim only after a pass, without reading the entries**: the node holds no secret that opens the role entries, so it judges on the record alone.
- **Two passes, sync first and read after**: the second is not needed, a claim's stored sync secret still loops, and a node removed under an epoch it never reached is missed.
- **Take at once where any earlier pass judged**: fails in the model (`NHC_first4`).

What all of them need: nothing derived or claimed counts for a role while the entries deciding the role may still be missing. A never-held node follows the same rule, so there is no marker.

## Where the build stands
The rule is notes/never-held.md, checked by core/test/tla/keys/NeverHeld.tla. Branch `never-held-2` (wt23, a4f97c0de9, local) holds the taking of secrets at a pass's end, with 17 tests failing under real sync and one hanging. Learned there:
- **A box opens under its holder's undecided secrets too.** Else a reader of H opens none of T's entries, and the stub is never judged whole.
- **A held role is not yet a usable one.** `redeem` returned before a pass took the secrets, and the next write failed.
- **A pass that timed out must decide nothing** (shown by the model on the branch). And the decision must not wait for peers that are away, as a complete pass does, or every first read could wait an hour. So a pass "hears the unit out": its sources are caught up and the opens settled.
- **An undecided reader counts as holding the secret** when judging who is stranded.
- **Cost**: commits waiting on the record are examined twice, once as it comes and once as the pass takes the secrets. Setting them aside is not simple, since such a commit may carry role parts that must apply at once.
- **Failing, untraced**: the single-use link races (the sharer never opens the link's thing to the redeemer), first-sync costs, the fork promises, some sharing and undo tests.

Not covered by the rule yet: invalid boxes. An invalid box would give secrets for reading only while the role is undecided, and the pass end would keep none, so the marks could go. Model first that an invalid rotation taken again cannot make the role undecided over and over.
