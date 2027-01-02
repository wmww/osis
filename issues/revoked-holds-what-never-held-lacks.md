# A node that lost a role keeps the thing's role commits
> Summary: Breaks *Revoked is never held* (notes/principles.md). While a node that lost its role on a thing still has a strong to it, it keeps every role commit it had. One that left keeps with them the thing's data key, sealed to itself.
> Priority: normal
> Tags: security, sync, keys, spec, tests

**The story.** Ann lets Bob read T. Bob leaves, or Ann revokes him. His node root still holds a strong to T. His node drops T's content and opened keys, and keeps T's creation record, its first commit, the grants it had, and the write that ended his role. Somebody with the same strong who never had a role holds nothing of T.

**The cause** is one rule for all of them, and the code follows it: the node closure holds a thing while a strong reaches it and its record is held, whatever the node's role there (`retention::needed::rooted`, `Root::Held`). What is lost with the role is keys and content alone (spec/keys.md §12), and role commits are always kept (spec/history.md §12 Kept). Nothing in the spec says that they go, so the principle and the spec disagree. Once Bob's strong goes, all of it goes (seen for both stories).

**What it does:**
- Bob goes on seeing who had which role up to his end. He knew that.
- **The data key is not gone.** Where Bob left, he hears of no later key, so the newest one he had stays unspent, and with it `secrets.0` with its seal to his own actor. His node opens no seal of a thing it does not read, but whoever gets his device can, with the keys of his actor, and reads what of T they have from a store up to the next rotation. Where Ann revoked him, the revoke brings the next key, and the seals of the old one go as spent.
- Behind an actor (Bob reads T through P, and is revoked from P) he keeps the seal to P's actor, whose seeds go from his node.

**Of these, one has a purpose**: the write that ended the role, which the node passes on (spec/sync-opens.md §6), and its side of a fork.

**What a fix has to settle**: whether a thing with no role here, reached by the node's own strong, is held or only wanted, as at one who never had it. Forgetting everything failed before: a peer that had not heard of the revoke served the old grant again, without end. Now a peer serves by its own grants and is shown the revoke first; check that with two peers, one behind. Dropping `secrets.0` at the loss would mend the worst by itself.

The rebuild adds to what stays: a node that lets go of a thing is to remember which role commits its actor signed there (core/test/actor-model/README.md, An actor that has no role there), which waits for Tess (issues/attack-on-the-rules.md). If it is taken, the principle has to allow it.

**Tests**: `World::revoked_never_held` (core/osis/tests/it/world/never_held.rs; `driver::NEVER_HELD`, off) compares a node that lost a role with a twin that never had it. Four are ignored on this issue, and all fail by this rule: `a_revoked_reader_holds_what_a_node_never_granted_does`, `a_reader_that_left_holds_what_a_node_never_granted_does`, `an_actor_of_a_thing_revoked_holds_what_one_never_granted_does`, `a_reader_of_an_actor_revoked_holds_of_its_thing_what_one_never_granted_does`. `Engine::why_kept` says what keeps a thing.
