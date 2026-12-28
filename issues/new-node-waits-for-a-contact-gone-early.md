# A node paired later cannot read a contact that went offline early
> Summary: Where a contact's node closed seconds after its contact link was redeemed, a node paired into the redeemer's account afterwards is stranded on the contact's profile until that node is back; the older nodes read it.
> Priority: low
> Tags: sync, keys, accounts

Seen by hand with some 20 contacts: a newly paired node showed 5 profiles `Stranded`, and starting one of those contacts' nodes healed its profile within 25 s.

Guess: the single-use link's end or the profile's rotation after it leaves the account without a seal at the newest key, which only a writer of the profile adds, at the end of a pass (spec/keys.md §6 Re-seal). Unlike issues/stranded-after-lost-nodes.md, no writer is at hand.

Not reproduced in the sync harness with one contact powered off 0 to 59 deliveries after the join. Untried: many contacts, a real network's timing, a contact link as the CLI makes it.
