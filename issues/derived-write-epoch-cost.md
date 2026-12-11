# Judging a derived write's epoch walks every epoch, and re-settles the mint admin's view
> Summary: `apply::epoch_waits` on a write named through a derivation list costs O(the thing's taken read epochs) (`taken_naming`), and at a node holding no view of the mint admin a full unmemoized view settle over its keysets (`Core::keyset_epochs`), per part per judgement. Read from code, not measured.
> Priority: normal
> Tags: engine, keys, performance

`taken_naming` scans every taken read epoch of the part's thing and walks each one's derivation, to find one ending at the epoch the header names. A derived role has one derived epoch per epoch of the mint admin the view holds, so this grows with the mint admin's rotations. Where it finds none (every node outside the mint admin, so every reader granted at a freeze), `keyed_taken` runs `keyset_epochs`: `keysets_noted`, `set_waiting`, `establish`, floors over the mint admin's keysets, recomputed on each call. `epoch_waits` runs on apply, in `retention::cover_waits` and in `atomic::wait_again`, so each part pays this several times.

Direction: index the derived epochs of a view by the epoch they end at (the lookup becomes O(log)), and memoize the keyset view beside `epochs_of`, or fold it into `view_epochs` so a stub's view is the one memoized view. Count the work in a debug test (notes/principles.md).
