# osis-perm and the model differ on what is hidden, in two of 200,000 worlds
> Summary: Beside rival and lower successions osis-perm does not take for hidden a vouch or grant write that the model does.
> Priority: normal
> Tags: perm, tests

`cargo test -p osis-perm --test it -- --ignored kept_as_the_model_reads_it_large` fails. By hand: `WORLD=1174842`, or `WORLD=1007307`, with `kept_in_world`.

World 1174842: "came [(2, 14), (10, 14), (7, 14)] gone []: hidden: the model {7}, perm {}". Commit 7 is a vouch by actor 1, signed with the keys of two rivals (one gives a whole set, the other replaces the first set and a lower one), and comes in one batch with a grant write and a succession of another actor. World 1007307: the model has {0, 4, 5, 10}, osis-perm {0, 5, 10}.

Which of the two is right is not traced. The public is not in world 1174842. That its rule has no part in this is read from the code, not run: the draw that puts the public in some worlds also changed the order commits come in, and so reached these.
