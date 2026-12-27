# A made-up act holds up a trusted removal
> Summary: Where a removed admin's made-up act is in one loop with a removal a node trusts, that removal goes on standing though an honest one, come later, takes its author out. Without the made-up act it falls. So a removed party changes a reading, against spec/validity.md Properties; the fork is listed as settled by trust, never asked.
> Priority: critical
> Tags: perm, security

Found building the judgement; the same in osis-perm and in roles-model `Judging::Spec`. World and control: `what_a_removed_one_made_up_holds_up_a_trusted_removal` (roles-model `paths/loops/tests/features.rs`), which asserts today's outcome.

1. Alice made Frank, Carol, Dave and Erin admins, and Frank made Bob one.
2. Carol removes Bob. Dave then removes Frank. A node holds and trusts both.
3. Bob makes up a removal of Alice, dated back, naming the two grants he rests on. It falls, and nothing moves.
4. Erin's removal of Dave comes, dated before his of Frank. His should fall and Frank be back, as it is without step 3. With step 3 Frank stays out.

**Cause** (checked): Bob's act waits on Dave's removal, which waits on Erin's, which waits on Bob's act by Alice's grant of Erin. So all are one loop, and step 2 of spec/validity.md §1.5 has every trusted taking of a loop stand at once, whatever strikes it, Dave's too. The proof in notes/studies/removal-judgement.md covers adding acts that fall. It does not cover adding an honest act afterwards beside one that fell.

**Direction**, not modelled: what fell by the reading before could be read as fallen until something it waits on moves. osis-perm would do so by leaving out `Reading::stale`, which exists only to follow the rule as it is.
