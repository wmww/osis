# The wake of a stored late copy when a slot goes is reached by no test
> Summary: `Core::put_meta` wakes a commit's stored late copy whenever a slot of that commit loses its body (`waits.lists_moved`), so the copy is looked at again. With that block off, every osis-engine default test and `order::held_set_decides_plain` and `rotations_first_or_last_read_alike_plain` pass at gate seeds. Either the rule is now redundant (delete it) or it needs a focused test.
> Priority: normal
> Tags: engine, tests

The rule came with 74a2ca2dcc (seed 2388029967: a forged commit's part waiting for its write epoch while its slot was dropped as invalid; "applied by a full scan, missed by the wakes"). Since 9a715d5506 a part is not dropped as invalid while its epoch waits (`drops_invalid` reads the wait), so that history no longer reaches the wake; its shrunk test (`order::a_slot_going_under_a_waiting_copy_wakes_it`) passed with the block off and was deleted. Cause of the silence guessed, not traced.

Open: is there still a way for a slot of a commit with a stored late copy to lose its body (a covered drop, a leftover, an invalid drop of a part not waiting) such that the copy would wait without the wake? If yes, a focused test that fails with `self.ix.pending.contains_key(&id)` in `put_meta` set to `false`; if no, delete the block.
