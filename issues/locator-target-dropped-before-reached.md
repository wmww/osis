# A locator's target is never opened once found
> Summary: osis-sync `public::a_locator_naming_no_sharing_point_finds_its_target_by_wanting_it_*` (ignored) fails at public.rs:364 `read by the locator` None: node 1, found D within X, applies D's minting commit (carried under X's unit) in the same batch that brings X's read secret, D's section left sealed, and nothing opens it again once the secret is held, so D's record never arrives and the locator gives up at its follow time.
> Priority: normal
> Tags: sync, engine, tests

Cause checked (`OSIS_SYNC_TRACE=1`, stepping the world): from the batch bringing C6ed4a7 (D's minting) and X's commits on, node 1 holds X's read epoch with its secret, yet `created(D)` stays none and D's derived epochs show none current (`record_grant_gives` is false without D's record, so `add_derived` marks them lapsed). D's unit entries are held but unopened. A pass end no longer drops X or the target (both kept while the locator is redeemed, spec/commits.md §5; `retention::needed::Root::Located`, test `outside::a_locators_found_chain_stays_while_it_is_redeemed_spec_sync_set_5`), and D stays wanted after its record arrives (spec/sync-set.md §5).

Guessed: the store's reopening of an entry left sealed when a secret it needs is learned (spec/sync-judgement.md §1 Sealed sections; `LocalPeer::deliver_sealed` loops for this) does not cover secrets derived through a found chain, and the lapsed derived epochs of a thing whose record is not held may keep `epochs(D)` from offering X-derived secrets at all.

Once it passes, it is the positive half for opens' `the_public_finds_a_wanted_thing_by_its_role_on_the_thing_*` (the public's role judged on the thing, not on its sharing point) in a real world.
