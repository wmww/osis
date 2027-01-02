# A made-up fork hides text that was read
> Summary: Text that an honest writer wrote under a key made with a revoke by somebody since revoked is read by all, until that one shows a revoke of its revoker. From then on it waits at every node on the revoker's side, its writer's among them, for as long as the fork stands.
> Priority: normal
> Tags: security, keys, engine, spec

**The case**: Mallory, an admin, revokes Pat, which makes a new key of T. Ben writes under it. Alice revokes Mallory, not having heard of that. Pat's revoke falls, and Ben's text is read. Then Mallory shows a revoke of Alice it had kept to itself. Alice's revoke goes on standing, and Ben's text is gone at Alice's node and at Ben's. Engine `keys::sides::a_made_up_fork_hides_no_text`.

It comes back once the fork ends. But spec/validity.md, Properties (A revoked party gains nothing) says that nothing Mallory makes up changes a reading there.

**Cause**: with no fork the key rests on an end that is void, and with one on an end that may stand on another side (`State::ground`). What came under such a key alone waits (spec/keys.md §10 Another side's). It is no matter of how wide "may" is (spec/validity.md §5.3): on Mallory's side the end does stand. The wider it is, the more ends are taken for another side's.

**Direction**, not tried: a key's side says to whom a part may be handed on, and whose a part is says whether it is read. So a part whose author has the role here would be read, and passed on under no other key. What stands against it: the nodes of one side are to read alike, whoever of them opens the other side's keys (`State::waits_for_side`).

**The mend**, in core/test/actor-model (`a_made_up_fork_hides_no_text`, `who_is_on_one_side_reads_the_same`) and not built: a part counts by who wrote it, whatever became of the key that it is under. That nodes of one side read alike takes one rule more: who opens a key under which something counts here tells it to those who read here and were not told, but to who has no history only keys made since they were let in. New content goes under a key of one's own side only, as now.
- **What it gives**: somebody who is out on the other side and in on this one opens what that side wrote under that key. They could have it from anybody who is on both.
