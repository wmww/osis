# A node paired later cannot read a contact that went offline right after the contact was made
> Summary: Where a contact's node closed seconds after its contact link was redeemed, a node paired into the redeemer's account afterwards is stranded on the contact's profile until that contact's node is back; the older nodes read it.
> Priority: low
> Tags: sync, keys, accounts

Seen by hand: Alice (two nodes) redeemed the contact links of some 20 people, most of whose nodes were closed as soon as the command ended. A node of hers was removed and another paired. The new one showed 5 of the profiles `Stranded`, by the contact's node. Starting one of those nodes healed its profile within 25 s.

Cause guessed: the single use link's finalization or the profile's rotation after it leaves Alice's account without a box at the newest key, which only a writer of the profile adds, at the end of a pass (spec/keys.md §6 Re-seal). Alice's older nodes read on by the keys they had. No node of hers may write there, and she has nothing to hand the new node that opens it.
