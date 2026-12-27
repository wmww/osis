# Judging a fork's keys costs more than the square of its role commits
> Summary: A removed admin who made a fork can sign role commits that cost every honest holder time growing faster than their square, where the same commits without a fork cost a few seconds.
> Priority: normal
> Tags: engine, keys, performance, security

Measured on one story of the sync `World` (`bent::one_bend_plain`, part `Fork`, `Sign::Swaps`: Eve and Alice removed each other from a thing and the actor that writes it; Eve signs her role commits again, each name in them put for one, two and three others), all six nodes together:

| bytes the hostile nodes sent | CPU-s |
|---|---|
| 5.0 MB | 48 |
| 7.3 MB | 181 |
| 12.9 MB | 689 |

The most signed, by one who was removed with no fork, took 28 CPU-s. The harness signs a few of them where things fork (`World::signs`): without that cut and with Eve repeating what she hears as well (`Lie::Repeats`), the story does not end in 700 CPU-s.

These figures are of the code that built the keys of every side of every thing. Now one reading answers for all sides (`State::keys_may`), so they are to be measured again. The story does not play yet: it stops at what a store serves (issues/store-serves-whom-one-side-granted-and-removed.md).

Of judging roles alone (osis-perm, parts read, `counts.rs`), with k removals by a removed admin beside n acts that hang on whom they strike: a batch's end costs nothing while no act moves; a grant about 2k; a choice, a listing of forks, or an act beside an open fork that a held one reads, about 2kn (889,709 at k 400, n 1,000). `State::forks` works out who would hold a role once for each of the up to 64 removals it lists, each at the cost of a choice.

Direction, where it still shows: ask `State::unspent` once a thing and transaction, and keep a thing's keys between role commits that do not touch it.
