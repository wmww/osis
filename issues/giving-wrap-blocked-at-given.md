# A giving commit's wrap is judged blocked at the epoch it is wrapped under
> Summary: spec/crypto.md §4 Encrypting under excepts a rotation's own wrap from the blocked rule; judging a giving commit's wrap by the epochs it gives instead removes that exception and the stall it leaves for grants and re-seals after a departure.
> Priority: low
> Tags: crypto, spec

Checked (spec reading and `Engine::epoch_under`, core/engine/src/per_unit/blobs.rs).

A commit giving epochs is wrapped under an epoch they supersede (spec/crypto.md §5 Who wraps under what). Read literally, that epoch is blocked wherever a departure it does not cover is known, which is exactly when a rotation is made, so Encrypting under adds "Exception: the wrap of a rotation commit itself". The exception covers rotations only: a grant or re-seal made after a departure is wrapped under the newest superseded epoch, the one before the rotation covering it, which is still blocked by the spec's words, so no node may log it. The code does not stall: `epoch_under` skips the check for a rotation's own wrap and otherwise asks `wrap_blocked` of the role's current epochs, not of the epoch wrapped under.

Proposed rule: a giving commit's wrap and sections are judged blocked by the epochs the commit gives (Encrypting under, as at any epoch), not by the superseded epoch they go under; that wrap is delivery to the recipients of what it gives, its role parts readable by the superseded epoch's holders (the accepted leak: issues/removed-node-reads-later-grants.md).

Deletes: the rotation-wrap Exception in Encrypting under. A rotation's epochs cover the departures it was made for, so it needs nothing else. Behaviour: as the code is now; the spec stops forbidding grants and re-seals after a departure.
