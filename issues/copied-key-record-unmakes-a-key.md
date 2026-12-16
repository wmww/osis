# A copy of a key's record makes an honest key count for nothing
> Summary: Key records are in the clear, so a removed writer can sign a role commit that repeats the record of an honest key. An honest writer then treats that key as not counting and makes another that neither supersedes nor carries it.
> Priority: normal
> Tags: security, keys, engine, spec

Seen in the engine's `World` (core/engine/tests/it/keys.rs, `forges`): `t` has writers #1 and #3 and a reader #2. Node 0 removes #1 (the removal makes key K). #1, which has not heard of it, signs a role commit on `t` whose `keys.0` holds K's record alone. Everyone gets both. Node 3's next write makes a new key with `n` 1, superseding nothing, whose history carries K's predecessor and not K. The same story without the copy makes no key. A copy by a reader, by a writer who stays, or by a writer removed afterwards did nothing.

In that story everyone reads on and #1 is boxed nowhere, so the cost is a rotation per copy and a second current key. Not tried: many copies, a thing above, a fork, a grant without history.

Cause by reading, not traced: `State::read_roles` (engine `keys/read.rs`) files a key as void, or frozen, by its ID for every held commit that shows its record and is invalid, pending or rests on a fallen end. It does not ask whether another commit that counts shows it too, and `osis_keys::world` lets void win.

spec/keys.md §1 does not decide it: "the commit of a key is the role commit that wrote its record" names one commit where two may hold the record.

Direction: a key counts where some commit holding its record counts. Check first what a copy in a commit that does count may change (its header's `supersedes`, its boxes), and whether a frozen copy may freeze a key.
