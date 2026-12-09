# Store units written by a kept overwrite cross the flatness bound by layout
> Summary: `scale::kept_overwrite_dates_what_it_replaces` checks that the backend rows one overwrite of a kept register writes are flat from n to 10n (`flat`: at most 2x+2). They are not flat: 13 at n against 25 at 10n on main before the history redesign, 30 after it, with the bytes handed to the store identical. The count follows how the store's pages happen to split (record sizes moved by a byte), so the test sits on its bound. Cause guessed: the store's page writes per commit grow with its depth (log n), which `flat` does not allow.
> Priority: low
> Tags: tests, store

Run: `cargo test -p osis-engine --test it -- scale::kept_overwrite_dates_what_it_replaces --nocapture` (the line `store units written`).

Directions: check the store's page writes against `linear`/a log bound instead of `flat`, or count the store's own row writes (bytes handed already are flat), after checking the depth is what grows.
