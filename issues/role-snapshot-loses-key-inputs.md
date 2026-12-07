# A role snapshot drops what key judgements read from the bodies it covers
> Summary: Three key judgements read held role-class bodies, not the state: the rotator departure (spec/keys.md §10 Departure) needs a current epoch's rotation commit, Stale reads boxes from held valid `secrets.0` bodies (`Indexes::boxed`), and a standing for keys reads the keyset a grant's box names (spec/keys.md §12 Standing for keys). A node keying from a `keys.0`/`secrets.0` compaction snapshot only (or after `retention::uncover`, or once a snapshot covers the putting body) lacks them, so it may encrypt under an epoch a departed rotator holds, not see an epoch stale, or seal a holder at an older keyset.
> Priority: low
> Tags: security, engine, keys

A snapshot's keyset body records the compactor, not the rotator, and carries the state's boxes, from which a foreign rotation may already have stripped the box Stale needs. Related: issues/role-class-live-bodies-kept.md (serving copies from snapshots would widen this).

## Rotator unknown
The rotator departure closes the leak of a rotator whose role ran through a keyless grant (such a rotator holds the target only by another way: a keyless grant carries nothing, spec/sync-set.md §2); it reopens at a node that joined after the rotation commit's `keys.0` part was compacted away, until a node holding the commit rotates and that reaches it. Only a dishonest rotator reaches it (`may_rotate` counts keyed grants only).

## Stale evidence lost
Once a role snapshot covers the body that put a box (or a node gets only the snapshot) and a foreign rotation already stripped that box from the state, no held body shows the epoch stale. Needs a hand world first: a foreign rotation strips a box, a snapshot covers the putting body, a writer then encrypts.

## A waiting standing for keys counts once its grant's boxes are compacted away
spec/keys.md §12 Standing for keys: "a part the node does not hold names nothing there" (engine `rotation::members::write_taken`). A `secrets.0` part is kept while a box it put is live, so this needs, all before the named keyset arrives: the node rotates A while the standing waits (the rotation leaves the holder out and removes the grant's box), then compacts past `ROLE_KEEP`. The keyset travels with the grant (Carried), so it stays missing that long only where it can never arrive (issues/role-commit-let-go-needed.md: a name arriving after the named was let go); then the older keyset may be one a removed party opens. Direction: a dropped `secrets.0` part's record keeps the keysets each box to a holder named, as a dropped `keys.0` part's record keeps its keysets, and `write_taken` reads it. Test: the shape above, the named keyset withheld, a compaction past `ROLE_KEEP`, then the node's rotation must not box the holder.

## Options
- Keep a current epoch's rotation commit whole while it is current (its rotator is a judgement input), and the bodies whose boxes Stale reads while their epochs are current.
- Make the snapshot carry what the judgements read: the rotator in its keyset, the boxes its covered bodies put at epochs still current.
- Rejected: judging Stale from the state with foreign rotations' removals not applied (notes/keys-holders.md, Foreign keysets).
