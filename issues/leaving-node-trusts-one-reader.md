# A leaving node drops its writes on one reader's word
> Summary: a node whose own self-removal is out, or whose role ended by an `until`, drops its own writes once a reading source shows or reports holding them (spec/sync-status.md §2); a hostile reader can say so falsely, or take them and discard them, and the writes are lost. No rule over one reader's evidence closes it; the options change a promise. Found by the adversarial review (d7d3beb921), by reading.
> Priority: normal
> Tags: sync, security, tess-call

## Where
Held elsewhere (spec/sync-status.md §2) is `status::held_at` / `holds_entry`: the source's stream shows the entry (`known`) or a reader reports a position at or past it. Both are the reader's own word. The drops that read it:
- Own self-removal out (spec/keys.md §15 Own self-removal; `status::removal_done`): no timeout, so a lie there is the whole loss.
- An `until` passing (spec/keys.md §15; `leave::own_elsewhere` via `life`): it drops anyway after `LOST_HEARD_WAIT_MS`, so a lie only makes the loss earlier.
Lost access by a role commit waits for a pass, not for held elsewhere: unsynced own writes go there with no lie needed (spec/keys.md §15 "losing access deletes").

## Why no simple rule closes it
- **Proof of possession** (fetch the entry back from the reader, or a challenge over its bytes): stops the lie, but a hostile reader just takes the bytes, as any reader does, and discards them after. It costs a fetch-back per own write on the drop paths and closes nothing a hostile reader cares about.
- **A signed statement** from the reader: the same lie, signed.
- **Two independent holders** (by proven identity): never met where the thing has one other reader identity, so those leaves hang (or need a timeout, which brings the loss back), and a party with two identities defeats it.
- **Keep the writes until they are safe**: the node cannot know a holder is honest, and keeping them breaks "losing access deletes".

## Proposal
Change the promise rather than build a mechanism: a write whose only other holder is a hostile reader is at that reader's mercy, whatever it reports. notes/promises.md (hostile-readers) lists this as an exception until Tess decides. If she wants the bar raised anyway, fetch-back on the self-removal path is the cheapest step (an `elsewhere` mark set only when a reader served the entry's bytes), and it does not change the promise line.
