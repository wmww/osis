# A freeze after a salt rotation leaves D no current epoch
> Summary: A frozen epoch counts as of the zero salt (spec/crypto.md §4 Supersedes), and every salt rotation lists the zero salt (Lists). So once D's derived read or sync has had a salt rotation, the freezing grant's epoch is superseded on arrival at every node: D has no current epoch of the role. Further grants on D fail and a writer is stranded until M next rotates, which may be never. Salt rotations are also never due (a derived role is due nothing), so the salt machinery looks vestigial.
> Priority: normal
> Tags: keys, crypto, spec

Checked by a scratch engine test (not landed): D minted with actor M; `rotate_as` D's sync and read (a salt rotation, derived); grant peer 1 read on D. The freezing grant writes frozen keysets naming the salt's epoch at M's current epoch. At both peers `read.current()` and `sync.current()` are then empty. A second grant of read on D fails with `Keys(NoSecret(Sync))`. Writes still reach peer 1: the engine wraps them under the superseded frozen epoch, where the spec says such a node is stranded (spec/crypto.md §5 Who wraps under what). M's next rotation brings it back: the next write rotates D random first.

## Promises broken
- Every operation completes with no other node online (spec/overview.md No coordinator): grants on D fail until some node of M rotates M.
- Same thing, other cost (spec/permissions.md Properties): whether D had a salt rotation changes whether it can be shared.

## Why no test finds it
No test or model makes a salt rotation and then a freeze. `tests_derived` freezes only things nothing rotated. The freeze model leaves out the zero salt (core/test/tla/freeze/README.md). The engine only salt-rotates by hand (`rotate_as`): `rotation_due` asks nothing of a derived role.

## Cause
- "Counting as of the zero salt" is there so a random rotation supersedes a freeze, junk ones included (notes/epoch-derivation.md, Every freeze counts). Supersedes is read off each rotation commit alone. So a salt rotation made before the freeze, which listed the zero salt, supersedes the freeze too.
- A derived role is due no rotation: every holder holds it through M, so a departure from it either makes it boxed or is M's, which M's own rotation answers (engine `rotation_due`; spec/crypto.md §4 A derived role). The spec still defines salt rotations: Lists' live salts, salt floors, the salt in the write-key tweak, `MAX_CHAIN_DEPTH` for salt rotations, and the Who wraps exception for a salt's epochs. notes/epoch-derivation.md condition 1 (Salts, not counters) justifies salts by departures handled in a derived role, which the boxed design no longer has.

## Direction
Ask first whether anything needs a derived role to rotate. If nothing does, drop salt rotations: a derived role never rotates, only the zero salt exists, and Lists, Supersedes, Floors and the write key get simpler. If something does, a frozen epoch should be superseded only by rotations that list its own salt (a random rotation lists every live salt). Either way, add an engine test that makes a salt rotation and then a freeze, checked to fail first.
