# Switching sides of a fork tells the user they are stranded, for an instant
> Summary: Who takes the other side of a fork while connected only to nodes of the side left is told that somebody must let them in, just before the key comes. Harmless, but the world driver draws no switch of sides until it is mended.
> Priority: normal
> Tags: sync, keys, tests

Ann and Bob revoke each other. Cyd and Dee took Ann's side, and Cyd switches to Bob's while connected to Dee. Bob is dialed at once. Dee answers first, so Cyd's pass is complete with no key opened, and Cyd is told of being stranded; then Bob brings the key. Test: osis `promises::repro_a_switch_is_no_stranding`; the driver's `SWITCHES` is off.

**Cause**: one pass answers two questions. "Did I hear all that my sources have?" is right for replacing keys and dropping data. "Can nobody I know give me the key?" is another: Dee, on the other side, never can, and Bob is no source yet, as Cyd shared nothing with Bob on the side left (spec/sync-status.md §1, §4).

**Direction**: stranding only tells the user, so give it a rule of its own: no current key opened for some time after the pass. What time is the open question. Kept in memory, a long one is never told by a node that runs for less; a short one is a picked number that a slow dial outlasts. Waiting for every dial under way instead would hold up each pass for as long as some address does not answer.
