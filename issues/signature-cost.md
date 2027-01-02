# What ML-DSA-65 signatures cost, and what could be saved
> Summary: A signature is 3.3 KB and a small commit is hardly anything else (notes/thing-cost.md). The savings open to us, cheapest first: not sending a stamp a peer has, one Delete for many entries, expanded keys kept, a stamp over a set, a compact signature later.
> Priority: normal
> Tags: crypto, sync, spec

Numbers: `growth::today_table` (notes/thing-cost.md, Over real sync).

1. **A stamp travels up to three times** between a writer and a blind store: in the Stream event, again in the FetchReply that brings the blob, and back to the writer in the store's own stream. The last two tell the receiver nothing it lacks. About 6 KB of the 22 KB a small commit moves. `Opt(stamp)` is in both layouts, but leaving it out is not enough, as none there means that no writer stamped the entry:
   - **FetchReply**: the receiver has the wrap and stamp in the announced row, but not where a reader asks again for a body it dropped (`Act::Fetch`): that row keeps neither. So a Fetch would say per item whether it needs them.
   - **Shown back**: a store keeps no mark of which stamp a peer gave, and a peer that has dropped the entry since would want it by an announcement with no stamp, and take it with none.
2. **One Delete message per entry**, each with a signature of its own (`Ground::delete`), nearly one per small commit once its value is compacted. Signed once over all items of the message, a writer's deletes at a store in one step would cost one signature. About 3 KB a small commit, and far more where a thing goes. It changes the layout (`DeleteItem`, spec/wire.md §9), and what read owes a source (`read::owed`), where each act has a request of its own: one answer would settle many, each by its code.
3. **A check expands the public key each time**: 0.07 of its 0.13 ms. A few expanded keys kept, about 40 KB each, would halve what checking a long history costs. Only time.
4. **A writer checks its own signature** before anything leaves (`CommitBuilder::build`): 0.13 ms a commit, against a fault in signing.
5. **One stamp over a set of entries** logged together (the pieces of a large value, a first sync to a new store): a signed root and a path of hashes per entry, so that each still stands alone once its siblings are deleted. 3.3 KB an entry becomes some 200 B. A new layout and a rule for who keeps the root.
6. **A compact signature** (FN-DSA, FIPS 206, once it is final): about 0.7 KB, as a new case of `signing_key`. It signs with floating-point arithmetic, which is hard to do in constant time.

Aside from signatures: a LINK's 16-byte salt repeats what its key and thing give (spec/crypto.md §5) and could go, 17 B a link.
