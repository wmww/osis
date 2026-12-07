# A first sync stopped after its listing's end never ends
> Summary: S's first sync ends at a source once its listing from the start was read to its end and nothing of S is to fetch there (`Pulling::first_due`, memory only, per connection). A restart or lost connection after the listing's end but before the fetches finish loses that: the stored cursor means no relisting, so the first sync never ends there. spec/sync-streams.md §5 says a node that stopped part way goes on without listing again.
> Priority: normal
> Tags: sync

Since convergence piece 2's streams half (1bd0a91cfc): messages apply at once, so the listing's cursor is stored before its bodies come; before, the listing's end waited for them, and the first sync ended with it. What waits on the first sync (spec/sync-judgement.md §3 logging another's body; read's missing check) then waits for a complete pass instead.

Fix direction: keep the "listing ended, first sync due" mark durably per S (beside `F/`), ended once nothing of S is wanted from a source showing it (the rows and wants are durable already), not per connection. Wanted: a test (listing read to its end, a body's fetch held back, restart; the first sync ends once the body comes).
