# A write's epoch header is the writer's claim
> Summary: Nothing checks a content commit's write epoch (spec/wire.md §4 field 7) against the epochs its sections open under: a hostile writer's part may name an epoch other than the one it is sealed under.
> Priority: low
> Tags: engine, keys, security

Honest writers name the epoch their own encryptions go under (spec/keys.md §11 Writing). A hostile writer may name any epoch: a false name (an unknown epoch, or one established at the reader) lets its part apply while the epoch its sections are under waits, no worse than before the header existed. At an honest reader a part naming an unknown epoch joins, and waits again once that epoch does (`atomic::wait_again`).

Ways to weigh: a reader gates on the epochs its sections opened under, the header only where none did (copies). Forks piece 4 (exclusion reads the header) should settle it.
