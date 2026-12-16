# A relay refuses what a joined member writes
> Summary: A blind store refuses the entries of a member who joined by a link with an account, as it holds no log of that account; and a connection the store closes to prove more comes back only at the next redial.
> Priority: critical
> Tags: sync, perm

Found by the dogfood rehearsal with both binaries (notes/dogfood.md): a shared node keeping a chat and its link's thing K in a blind store, an admin, and a member who joined by the link for their account.

**Refused writes.** The member reads the admin's messages, and the admin lists the member. A message the member posts reaches the store, which answers Refused for its stamp, stated along [the member's account]: it holds neither that account's log nor the member's node's, so it cannot judge the path. The logs came only with the Show after the member was removed. The message reads "not delivered" at the member, for good while the store is the only way. In process it passes (osis-chat `a_member_joins_through_a_relay_each_step_its_own_run`), so what differs is when the logs are named. Cause not traced past that. The naming rule being built (spec/sync-judgement.md §2 Logs: the thing shows its actor used) decides it: rehearse again once it is in.

**Half a minute apart.** A store that comes to hold a role through an actor it did not prove on a connection closes it and dials the peer (spec/sync-opens.md §1). A peer it cannot dial, as behind a NAT, dials again only `REDIAL_MS` after its own last dial: until then status says not connected and nothing syncs. The dialer could dial again at once where the close says why.
