# A path a link key opened, once the key is dropped: untested
> Summary: `paths::open` tries a held link key's epochs (`Core::link_key_epochs`) up a thing's record chain; dropping the key (`Engine::drop_link_key`, `unfollow_link`, outside a transaction) should decide such an entry waiting again, as a fresh load does. Believed fixed by the paths table, never tested.
> Priority: low
> Tags: engine, tests

- The paths table (`apply::paths::Table`) reads `State::link_keys`, a stamped container, so a key dropped between transactions makes the table due and `Engine::moved_between` runs a transaction that decides the entry again. Cause of the old fault (a hand wake list with no link key input) is gone; nothing exercises it.
- Wanted: a focused test: a split commit whose entry for a thing under link key L opens only by L's epochs; drop L; the entry waits, as after a reopen. If no held split commit can need a link key's epochs, `open` should stop reading them instead.
