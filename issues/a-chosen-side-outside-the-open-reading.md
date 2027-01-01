# A user's choice can lead to a side that the open reading leaves out
> Summary: What falls with nothing trusted may stand on a side that a user chose, and what stands may fall there. So a blind store may refuse a party that has its role on such a side alone, and let go of keys that only it needs. Not known: the cause, who can bring it about and how, and whether the fault is in the rules or in the model alone.
> Priority: normal
> Tags: perm, sync, spec, tests

**To see it**: in core/test/roles-model, `FROM=234386 WORLDS=1 cargo test -p roles-model --test sides -- --nocapture`. It is a fault of the model's reading or of the rules; osis-perm was not asked about this world. That random worlds seldom reach it says nothing of who meets it: whether somebody revoked can bring it about at will is the first thing to find out, as a key let go of is not had back. There what surely gives a role gives none on that side; nothing that may be was left out.

Actors 1 and 2 revoke each other on one thing, by commits 13 and 14. With nothing trusted 13 stands and 14 falls. A node that trusts two earlier takings of 1's, 3 and 4, and hears the rest, has both undecided. Its user may choose 14. From then on 14 stands by trust alone, 1 has no role, and who is an admin differs from what the open reading calls sure.

**Where to start**: why trust in 4, which stands with nothing trusted too, leaves open what is settled without it (spec/validity.md §1.5, 2 and 3). Either the choice is not to be offered, or the open reading is to leave the two undecided.

Of the some 99,000 takings in the forks of these 60,000 worlds, 491 are of a succession by its date and 216 are answers: the 600 worlds of the default run have next to none of either.
