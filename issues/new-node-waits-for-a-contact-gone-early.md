# A node paired later cannot read a contact that went offline right after the contact was made
> Summary: Where a contact's node closed seconds after its contact link was redeemed, a node paired into the redeemer's account afterwards is stranded on the contact's profile until that contact's node is back; the older nodes read it.
> Priority: low
> Tags: sync, keys, accounts

Seen by hand: Alice (two nodes) redeemed the contact links of some 20 people, most of whose nodes were closed as soon as the command ended. A node of hers was revoked and another paired. The new one showed 5 of the profiles `Stranded`, by the contact's node. Starting one of those nodes healed its profile within 25 s.

Cause guessed: the single use link's finalization or the profile's rotation after it leaves Alice's account without a sealed key at the newest key, which only a writer of the profile adds, at the end of a pass (spec/keys.md §6 Re-seal). Alice's older nodes read on by the keys they had. No node of hers may write there, and she has nothing to hand the new node that opens it.

Not the cause of issues/stranded-after-lost-nodes.md: there a writer at hand holds the key and is slow to add the sealed key, here no writer is at hand.

Not reproduced in the sync harness: an account of two nodes redeems a single use read link to a contact's profile, the contact is powered off 0 to 59 deliveries after the join, one node is revoked and another paired. The new node opened the profile's key every time, so the guess above is unproven. Untried: many contacts, a real network's timing, a contact link as the CLI makes it.
