# A role snapshot drops what key judgements read from the bodies it covers
> Summary: Two key judgements read held role-class bodies, not the state: the rotator departure (spec/crypto.md §4 Departure) needs a current epoch's rotation commit, and Stale reads boxes from held valid `secrets.0` bodies (`Indexes::boxed`). A node keying from a `keys.0`/`secrets.0` compaction snapshot only (or after `retention::uncover`, or once a snapshot covers the putting body) lacks them, so it may encrypt under an epoch a departed rotator holds, or not see an epoch stale.
> Priority: low
> Tags: security, engine, keys

A snapshot's keyset body records the compactor, not the rotator, and carries the state's boxes, from which a foreign rotation may already have stripped the box Stale needs. Related: issues/role-class-live-bodies-kept.md (serving copies from snapshots would widen this).

## Rotator unknown
The rotator departure closes the leak of a rotator whose role ran through a keyless grant (such a rotator holds the target only by another way: a keyless grant carries nothing, spec/sync-set.md §2); it reopens at a node that joined after the rotation commit's `keys.0` part was compacted away, until a node holding the commit rotates and that reaches it. Only a dishonest rotator reaches it (`may_rotate` counts keyed grants only).

## Stale evidence lost
Once a role snapshot covers the body that put a box (or a node gets only the snapshot) and a foreign rotation already stripped that box from the state, no held body shows the epoch stale. Needs a hand world first: a foreign rotation strips a box, a snapshot covers the putting body, a writer then encrypts.

## Options
- Keep a current epoch's rotation commit whole while it is current (its rotator is a judgement input), and the bodies whose boxes Stale reads while their epochs are current.
- Make the snapshot carry what the judgements read: the rotator in its keyset, the boxes its covered bodies put at epochs still current.
- Rejected: judging Stale from the state with foreign rotations' removals not applied (notes/keys-holders.md, Foreign keysets).
