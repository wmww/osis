# A sibling's thing reached only through a stub's content fetch
> Summary: `holding::a_reader_removed_as_a_sibling_*` fails since content under a unit held as a stub no longer counts missing (spec/sync-judgement.md §1): Bob's node 1 never comes to hold T0 (minted by his node 2), so its write `make_in(1, t0)` is refused. The timing moved; the cause is untraced.
> Priority: normal
> Tags: sync, tests

- Failing (checked, by run): holding.rs:461 (`make_in`'s commit), "Permission { tid: .., needs: Write }"; `why_role(1, t0)` before it: "node closure: class None".
- Before the change (traced, `OSIS_SYNC_TRACE=all`): Alice's node 0, holding Bob's account as a stub, asked for T0's minting (C e80fa3: Bob's account `holds.0`, T0's content and `created.0`) under the account's unit by ID from each peer at every connection; node 1 fetched T0's minting under T0's unit from node 2 after an open at read (d162) and read T0.
- After: node 0 asks nothing; node 0's HeadMoved for T0 reaches node 1 earlier (d96); node 1 holds T0's unit as a stub for a while, then judges its entries outside S's required set and drops them (d178), and never holds T0. Node 2 judges the minting under Bob's account covered by a held snapshot.
- Next: why node 1 lets T0 go (what strong reached it, and whether the stub ended by the found state or the snapshot) and why no open at read with node 2 forms.
