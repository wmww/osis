# A revoked founder that is an account decides what those let in later read
> Summary: Everybody's role on T rests on what its founder granted. The founder, the actor of an account, revoked, replaces its keys and says one word against that succession. For who is let in later its grants are hidden and nobody else is an admin, so its word ends the question whether they matter: they read T as the founder's alone, and are asked nothing.
> Priority: normal
> Tags: security, perm

Found by random runs of osis-perm in which who mints T can replace its keys, 3 of 17,650. It needs no date made up. Mallory mints T as the actor of an account, lets in Ann and is revoked by her. Mallory then replaces the keys of that actor. Who had read T keeps its reading. To Ben, let in after that, the grant to Ann came after the succession: it is hidden, and Ann's word for it stands by that grant alone. So T should be pending at Ben's node (spec/actors.md §5.3). It is not once Mallory, an admin there by the record, has a word against the succession.

Without that word Ben holds T pending, though every admin still in has spoken: he has to choose.

Direction, a design question: that a succession's own actor has spoken could count for nothing in §5.3. But where that actor is an account and the only admin of T, its word is what keeps a leave made up by somebody it revoked from holding T pending for all who come later (`attack.rs`, `a_made_up_leave_keeps_nobody_from_reading`). The two look alike to Ben.
