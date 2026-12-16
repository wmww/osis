# A node that reads a thing through an actor it does not hold is told it was left out
> Summary: its role comes by the actor's log, its keys only with the actor's units; the notice blames the key's writer.
> Priority: normal
> Tags: engine, sync

Alice has a role on T0, T0 has one on T1, and she holds a strong to T1 alone. The log of T0 gives her the role on T1
(spec/sync-judgement.md §2 Logs), so she holds T1, but the boxes to T0 open with T0's keys, whose boxes to her lie in
T0's units, which she does not hold. She is stranded on T1 as spec/sync-status.md §4 has it, and is told that the
writer of T1's key left her out and that someone with access must come online. Neither is so: she reads T1 as soon as
she holds T0.

Direction: vision says Alice has the role (a role may be used through actors), so T1 should simply read, with nothing for her to
do. She has a role on T0, so T0's peers serve it to her: holding T1 can bring what she needs of T0, its role
entries and the keys boxed to her, without its content. Then no one is stranded and no notice is due. To settle: whether
that is following T0's log as a member rather than as an outsider, and what lets it go again.

`holding::a_thing_read_through_an_actor_not_held_is_read_once_it_is` (osis-sync) shows it.
