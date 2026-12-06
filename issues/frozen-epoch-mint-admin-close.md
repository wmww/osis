# A frozen epoch stops being current when the mint admin leaves, a random one does not
> Summary: spec/crypto.md §4 Current makes a frozen epoch current only while D's record grant stands, so the mint admin's close (or a lowering written without its rotation) ends it at once, while an epoch boxed to any other closed or removed admin stays current, blocked, until a rotation. A grant in that window boxes nothing at the frozen epoch (the grantee waits for a writer's rotation to read what was written under it) and outside readers are stranded. A difference between the mint admin and another admin.
> Priority: low
> Tags: keys, crypto, spec

## Scenario
D minted with M; g granted read outside M, so read is boxed and its current epoch f frozen, boxed to M and g. M is destroyed (or un-made).
- f: "a derived one [is current] only while D's record grant stands" applies to frozen epochs too. f is current nowhere from M's close. A grant of h before a writer rotates boxes h nothing at f (a grant boxes current epochs; f is not dropped either), so h reads nothing written under f until a rotation's history box carries it. g holds no current read epoch: stranded (spec/permissions.md §4), Stranded messages and all.
- The same thing with f random, or with M an ordinary admin A boxed at f: A's close is a departure nothing covers (§4 Holders, Closed); f stays current, blocked for encrypting. A grant of h boxes h at f, h reads at once; g is not stranded.

## Promise broken
Tess's rule: no observable difference between the mint admin and another admin. A frozen epoch is to be "judged at every node as a random epoch boxed to M" (Derived epochs, Freezing).

## Direction
Read the record grant only for derived epochs of a derived role. A frozen epoch then takes M's departure as a box departure from it, like any holder's (uncovered, so blocked and rotated), which gives the same safety. Check the lowering written alone (spec/permissions.md §3, a removal that cannot carry its rotation) the same way.
