# An honest write under an epoch whose rotation a removal cuts is lost
> Summary: a writer or admin rotating while another admin removes it, neither seeing the other, makes an epoch whose rotation commit the removal's list does not name; every node holding the removal judges that commit invalid, so the epoch takes no write in (spec/keys.md §9 Taken in for writes), and every write a third node made under it before the removal reached it is refused at its author and waits for good elsewhere. Breaks offline-returns and hostile-writers (a removed party can do it on purpose). Reproducer: osis-engine `rotation::tests_reseal::repro_a_write_under_a_concurrently_removed_writers_epoch_is_kept`.
> Priority: normal
> Tags: keys, engine, spec

## Shape
A admin, W and Z writers of T. W rotates read (any due rotation: withdraws, re-key, low floor, a departure it knows; or a removal or grant without history it makes). A removes W without having received that rotation. Z takes W's rotation first, so W's epoch is Z's newest current read epoch, and writes under it. Once Z holds A's removal:
- W's rotation rests on W's hop, is ordered before the cut and is not named by its list, so it is invalid at every node holding the cut (spec/validity.md §2.1); an addendum vouches for plain content only (§2.3), so nothing keeps it.
- Z's write is valid by its path, but its write epoch has no valid rotation commit, so it is not taken in: refused at Z (spec/commits.md §4: an own part that turns unjudgeable counts as invalid; spec/history.md §10: its user is told and may write it again), pending for good at A.

Reproduced as stated (the test fails on main: neither A nor Z reads Z's write). Z offline for a month after taking W's epoch loses the month. A removed W can do it on purpose: it backdates a rotation before its removal and gets it to writers that have not heard of the removal; their writes until the removal reaches them are lost.

Same cause, read not tested: a grant without history (a read rotation) by a granter removed concurrently; an admin's removal of a third party (its rotation) cut by a concurrent removal of that admin; a writer's own content the cut's list names, under an epoch whose rotation the list does not (A received the content, not the rotation): named yet never taken in.

## Cause
The one door (an epoch takes writes in only by a valid held rotation commit) is right against an epoch made by a party a reading removed, or on another side, being written under by nodes that know that. But validity of a role-class part is decided afterwards by cuts, so the door also shuts on writes made under the epoch before its writer knew it would be cut. For forks this is accepted (notes/forks-principle.md, What leaks: Races); outside a fork nothing says so and no promise carries the exception.

## Direction (unchosen)
- The node re-writes its own content parts refused only for their write epoch, under its newest current epoch, as a new commit (what the user is told to do, made by the node). Open: dots and `ts` of the re-write (a later `ts` changes how it merges against what others wrote meanwhile).
- Or an epoch whose rotation commit is held whole and invalid only by a cut (no fork lowering named) takes in writes for good, while not being established or current anywhere the cut is held, so nobody writes under it after; W already holds the secret, so taking those writes in hands W nothing it did not have.
Either needs a world test: a writer rotating while removed, a third writer offline under its epoch, all converging with the writes kept.
