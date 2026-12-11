# A removed holder is served out once per older proof after each rotation
> Summary: With every held sync proof shown and spent kept per credential, a removed peer holding N older sync proofs of P is opened outdated and served out N times in turn, one round each, after every rotation of P (each rotation moves every spent credential's superseding mark, so all go from the record). O(N) rounds and O(N²) superseding entries named per rotation per removed peer connected. Found by reading, not measured.
> Priority: normal
> Tags: sync

Rules (spec/sync-opens.md): §4 Admissible shows each held sync epoch's proof; §5 Testing Hits strongest first, skipping spent credentials; §6 Served out keeps each spent credential until what decides its superseding entries moves. A rotation of P moves that for every older epoch, so `Opens::judge_spent` drops the whole list and re-marks P. Each later round opens by the newest credential not yet spent, serves it out and spends it (`opens::each_credential_served_out_stays_spent` shows two such rounds).

Likely redundant: an older epoch's superseding entries are a newer one's plus the rotations up to that newer epoch, which a peer proving the newer epoch likely holds. Direction: decide in the spec what an older proof is served once a newer one of the same peer is served out (treat older credentials as spent with it, or stop testing them), then check the removed-holder properties (spec/sync-opens.md, Properties) still hold.

notes/opens-verdict-design.md removes the rounds (one service over every proven epoch, one served mark); built by issues/opens-as-a-verdict.md, which settles the spec question above.
