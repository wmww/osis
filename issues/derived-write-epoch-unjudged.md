# A write named through a derivation list is unjudged where its root epoch is not known
> Summary: spec/keys.md §9 takes a write named through a derivation list in where its root epoch, or the epoch derived from or frozen at it on a thing down the list, is taken in for writes; the engine judges only the root and, where the node knows nothing of the root epoch, lets the write in unjudged, so a writer can name a made-up root and box the derived secret to readers it picks.
> Priority: normal
> Tags: engine, security

Cause checked: `apply::epoch_waits` skips the wait for a non-empty `WriteEpoch::chain` whose root epoch is absent from the root's view. A reader that holds a thing's frozen epoch and none of its mint admin's epochs (a contact reading another node's home; osis-sync `holding::an_ended_keyed_grant_keeps_a_copy`, Alice reading T1's minting write after T1 rotated) has no other link: the frozen epoch's epoch of M lives only in the view's `Listed::frozen`, recorded from the freezing grant (`SecretsWrite::rotated`), and is gone from the record there once a later rotation supersedes it (T1's frozen n2 shows `unrecorded`, no rotation). Judging the root alone made those writes wait for good (world promises, `holding::`, `stubs::` failed).

Untested path: a writer names a root epoch no rotation made with its thing's derivation list and boxes the epoch derived from it on the thing to readers it picks; those that know nothing of the root read the write, the rest never open it.

Direction: keep each held valid frozen keyset's epoch of M with the keyset (`HeldKeyset`, from valid bodies, a dropped one's record included), and judge a derived write down its list: the root taken in, or a thing's epoch frozen at (or derived from) the one above taken in (spec/keys.md §9 Taken in for writes). Then an unknown root waits like any epoch not known.
