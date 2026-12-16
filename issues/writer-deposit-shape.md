# The writer-deposit test has no depositor left
> Summary: `deposits::a_writer_promotes_a_deposit` (core/sync/tests/it/deposits.rs) builds its deposit from a writer left out of write; such a writer now rotates write at its next step (spec/keys.md §13 Before encrypting, stranded), so it stamps and deposits nothing. The test is ignored until it gets a depositor whose write must go as a deposit.
> Priority: normal
> Tags: tests, sync, keys-rethink

Cause checked: run with the rule, `node 2 stands at the new head` fails (deposits.rs:474): node 2's head is its own write rotation's.

A writer still deposits a content write in the window between learning a rotation that left it out of write and its next step, and after it lost read access (spec/sync-deposits.md §1 Sending); promotion of a reader's deposited grant stays covered (`holding::a_reader_opens_a_deposit_it_takes`). Direction: rebuild the test on one of those shapes (a harness hook writing on a node before its step runs), keeping its checks: junk past the bound cleared, the deposit promoted, promotion waiting for the commit's evidence under S.
