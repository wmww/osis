# A store granted again after its path fell behind never re-enters
> Summary: a node keeping S unread that stopped past its keys (removed) and was passed by a further step never learns a later sync grant: the grant's claim is bound to an epoch whose step its path lacks, so its claim keys at its head miss it, it shows no proof, no reader opens S with it, and no Register moves it. It keeps S unread forever at a stale step. Its test, osis-sync `differential::a_store_granted_again_two_steps_past_its_head_reenters`, passes on main since b361ea5 (wanted holders), why unchecked: confirm the cause and delete this issue.
> Priority: normal
> Tags: sync

A face of issues/diverged-while-held.md and issues/waits-on-a-designated-node.md.

spec/sync-judgement.md §6 Stops says a stopped node shows "the sync proofs of the secrets it holds that no step of its path bears (a re-grant past its head, which a reader holding it registers it onward to)", but names no way for it to come to hold such a secret. It learns secrets by claims alone: it tests claim keys at its head (spec/sync-store.md §3 Taking a claim), and a claim block is bound to the writer's current sync epoch. A grant at its head's epoch is found (one removal then a grant again works); a grant one step or more later is bound past its head, and computing that claim key needs the step key of a step it never got.

In the reproducer node 2 ends holding only the epoch of its removal step (store path 3 deep, readers 4 deep), with no S member at any reader. The world it plays: sync to node 2's account, its removal, a reader's removal, sync to node 2's account again.

Directions, none checked: a reader registers its recorded steps at a peer it knows holds a grant past that peer's head (it reads the roster; the peer shows its head through its record); the grant to a stranded holder carries the claim bound to each epoch from the holder's head on. Whichever it is, the stopped node's rule in §6 Stops says how the secret arrives.

Once fixed, this world is also the test the store key in the register's `judge` lacks (issues/strip-rule-gaps.md): a store past its keys showing a later secret is registered on at once.
