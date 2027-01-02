# A client let in later reads what was kept before it came
> Summary: A node that lost a thing may keep a copy, hanging on the actor by which it read. Any client of that node that may act as that actor reads the copy, one let in long after the loss too. A node let in so late would get nothing.
> Priority: normal
> Tags: security, engine, osis

By reading, not run. `State::copy_readable_by` (osis-engine, keys/lost.rs) asks whether the client reads the thing behind that actor now, and not whether it did when the thing was lost.

**What the spec wants**: a copy is for who read the thing by that actor just before the end (spec/keys.md §13 Retain), and is shared with nobody. A client is an actor with the roles it has (spec/sync-transport.md §6). That line leaves open which copies a client reads; held against §13 it is those that a node with the same roles would have kept. So whoever revoked the role with leave to keep a copy gave it to those who read then, and the node hands it to others. vision/ does not speak of kept copies (issues/api-and-the-model.md, 4).

**Direction**: the node alone knows which of its clients read the thing at the loss, so the copy has to record them, or the client's role has to be older than the loss. Say in the spec which. Test: a client let in to the thing behind the actor after the loss reads nothing of the copy, and one from before reads on.
