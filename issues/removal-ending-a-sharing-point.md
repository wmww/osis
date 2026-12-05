# A removal that leaves a thing no sharing point is never served to the removed reader
> Summary: removing the last holder but the mint admin makes the thing no sharing point at the remover, so the removed reader's open of it (by its older proof) is refused there and no other open covers the thing for it: it keeps reading the old state and never takes the removal (spec/sync-opens.md §6 promises a removed holder its removal's rotation).
> Priority: normal
> Tags: sync, spec

Cause checked by trace. `public::removing_the_public_ends_what_a_reader_of_the_referrer_reads_spec_sync_set_2` fails at core/sync/tests/it/public.rs:81 (`and at the reader, once the removal reaches it`) since kept units carry their scope's commits (T's kept unit at node 1 now carries P's commits, so node 2 holds and reads P). Node 0 removes the public from P (minted with node 0's account A): P's roster at node 0 is A alone, so P is no sharing point there (spec/sync.md §1) and `Engine::covering(P)` is {A}. Node 2 still holds the public's grant, so it covers P by P and shows P's older read proof; node 0 follows no credential of P, and node 2 holds none of A. No open covers P between them, the removal (P's role entry, under P's thing unit only: after it P leaves T's readable closure at node 0, so it does not go under T's kept unit) never reaches node 2, and node 2 reads P as of before.

Spec gap: the one open rule serves an older epoch's proof up to its end only where the point is still a sharing point at the source. A fix needs a rule for opening a thing that was a sharing point by a superseded credential (or for carrying the removal under the kept units that held the thing before it).

Direction (Binnacle): no model question. Whether a thing is a sharing point is judged for an open at the epoch of the credential shown: a source serves a proof of a superseded epoch of P while P was a sharing point at that epoch, up to the rotation that superseded it (spec/sync-opens.md §6), whatever P is now.
