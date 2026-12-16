# A derived write's epoch judged by the mint admin's keysets is not counted
> Summary: `apply::keyed_taken` judges a write named through a derivation list by the mint admin's held keysets where this node holds no view of it (`State::keyset_view`, memoized), but no test reaches that path while counting its work, so its cost at n and 10n rotations of the mint admin is unchecked.
> Priority: low
> Tags: engine, keys, tests, keys-rethink

`State::taken_roots` (a memo per view: where each taken read epoch ends up its derivation list) made the derivation walk a lookup (`scale::a_derived_write_epoch_is_looked_up`: 28 and 118 epochs walked per write without it, 0 with). The other half, `keyed_taken`'s view over the mint admin's keysets, is memoized the same way (`State::keyset_view`), but in that test's world the reader finds the root among its taken roots and never asks it (0 views judged with or without the memo).

Direction: a world where a reader holds the thing's view frozen and no view of its mint admin (spec/keys.md §9: a reader granted at a freeze), its mint admin rotated n and 10n times, counting `epochs: keyset view judged` per write.

Not checked since 479f8c3131.
