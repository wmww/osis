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

Read from a profile of the first: half the engine's time is `drops::judge` of each role commit of the thing, through `State::keys_spent` and `State::read_unspent`, which for a forked thing builds the keys of every side of every thing a key reaches (`keys_on`, `keys_by`, `read_roles`) again at each role commit taken. issues/write-costs-role-commits.md is the same verdict asked too often without a fork.

Direction: ask `unspent` once a thing and transaction, and keep a side's keys between role commits that do not touch it.
