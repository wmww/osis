# A node that switches sides is told it is stranded
> Summary: Who switches to the other side of a fork while connected to a node of the side it left, and not yet to one of its new side, is told it is stranded an instant before the key comes. Cause traced; the rule for when a pass says enough is at fault. The world driver draws no switch until this closes.
> Priority: normal
> Tags: sync, keys, tests

Ann and Bob, both admins, revoke each other. Cyd and Dee took Ann's side. Cyd switches to Bob's. Bob is dialed at once, but Dee is connected already.

Replay: osis `promises::repro_a_switch_is_no_stranding`. The world driver's `SWITCHES` is off meanwhile, so its histories test no switch; the hand-written fork tests in `promises.rs` do.

**Cause**: a node is stranded once it opens no current key and a complete pass begun since has ended (spec/sync-status.md §4). A pass waits for the peers sharing the unit now and those whose record holds it as shared (§1). Bob is neither: Cyd shared nothing with him on Ann's side, so his record holds none of it and he counts only once found. Dee shares the unit, so the pass is over at her answer. She is a reader of the side Cyd left and never has Bob's key. The code does what the spec says; the harness expects no notice, as Bob is in reach (`World::reached_on`).

**The awkward design**: one pass answers two questions. "Did I hear all my sources have?" is right for rotations and drops. "Can nobody I know give me the key?" is another, and §1 has a special clause for it already: with no source at all, a pass of a thing whose key is not opened waits for one. Dee is that same case with a source that cannot help. Another clause, for sources of the other side, would be the second patch.

**Direction**: take that clause out of the pass, and let stranding, which only tells the user, have a rule of its own: no current key opened for a set time after the pass ended, connected or not. Price: a true stranding is told that much later. It is no simplification by itself, and needs a choice: what time. In memory alone a long one is never told by a node that runs for less (a phone, one command), and a wait there ends by its timeout in place of `Stranded`; a durable start is a row more; a short one is a picked number, wrong at 0 and at infinity, that a slow dial outlasts. Waiting for each dial under way instead would hold up every pass for as long as some address answers nothing.
