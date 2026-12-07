# Evidence derivation
> Summary: `osis_engine::evidence` as built: the copies a unit requires (spec/sync-judgement.md §2 Evidence of a unit), input and rule, incremental upkeep, the kept derivation and certificate follow, checks and the differential against held-model, counts. Why: notes/certificates.md.

Principle: **a unit's evidence is a function of the copies the node holds and the unit's things: the least set the spec's rules close over them.** Nothing is logged once and remembered; a change re-derives exactly what it can move, and the incremental answer is the from-scratch answer by construction (same closure step, same seeds).

## Input and output
- Per held **copy** (commit ID, thing; a role commit on two things is two copies), its parts on that thing: content or a grant write (its holder, and `gives_read`: read or above, applied in the walk here), and the hops of the path its commit states (`None` while a split entry is unopened, notes/path-form.md). Per unit: its thing and its unit's things.
- No validity, no order: E1 takes every held write whatever its validity. The one verdict read is `gives_read` (an invalid or pending write opens no keys).
- Output: `required(sid)`, every copy on a thing outside the unit in S's evidence, with a reason each. Records are taken by `per_unit/certs.rs` from the paths, not output.

## The rule (spec/sync-judgement.md §2 Evidence of a unit; under E1)
S's evidence is the least set of copies holding: seeds, the bodies' known path edges; closure, an edge brings every held copy with a grant write on it and its holder's close, and a member copy brings its parts' path edges and the edge each of its grant writes sets (a removal applies only once the creations of the entries it resets are held).
- E1 takes every held grant write on a stated path's edges, whatever its validity, and a part pends on any. Taking only grants that could take effect along joined paths would leave writes through unjoined paths waiting for good. Its costs are what spec/sync-judgement.md Evidence is not judged states: the roster leak and junk copies.
- Copies are keyed per thing, so a thing's record reaches a reader only by the record rule or an account's public record, never by a copy made for another reason.

## Incremental
State per unit: atoms (per edge, the bodies bringing it) and the closure. Monotone changes extend the closure from what they add; a change that can shrink it (a forget, a body's last atom gone, a thing leaving) marks the unit dirty and closes it again from its seeds: O(its closure), never O(its bodies). Memory per unit: O(edges its bodies use + copies). Lookups are stamped per row, so a value derived from them is due exactly when a row it read moved.

## Carried lowerings
A removal reaches another thing by the evidence closure and by carried lowerings (spec/keys.md §5 Holders' keysets): `per_unit/certs.rs` adds the `roles.0` parts of the lowerings a placed keyset carries beside the derivation's output; the derivation does not seed its closure with them, as held-model's `Rule::keysets` does (issues/engine-evidence-trails-model.md).

## The engine's input
`evidence::held` reads every held commit (any validity) into copies, from the index, nothing kept: a `roles.0` aspect is one part per grant write along its one path, every other aspect and purge item a content part.

## The kept derivation (`evidence::kept`)
- The engine keeps one derivation (`Core::evidence`) over every held commit's copies, held records' mint admins and each opened unit (`SyncRows::read`: a thing unit read or held as a stub, a kept unit read here) with its scope (a kept unit's: its thing's readable closure). Each input is followed per key by a `memo::Effects`, so an ask gives the derivation only the differences since the last; a commit's copies change without the commit (a record arriving up a chain, a split entry opening) and are followed through their stamped reads with nothing naming those cases.
- `sync/certified.rs` follows each opened unit's certificates by what deriving them read and writes their rows' differences; each record's contribution is a memo per record, so a make derives the new record's alone.
- Every copy a certificate carries is excerpted (`Engine::excerpt_parts`) and closed over the derivation, whatever put it there.
- Oracles: `Engine::kept_differs` and `certified_differs` against derivations from scratch, run by `check_evidence` and at the 1st, 2nd, 4th... follow in debug builds. `Engine::check_evidence` also checks a reader holding a thing's parts plus exactly the required copies judges every part as the node holding everything.

## The differential
Against held-model `evidence` under `Rule::fixed` at every held set of its worlds (plain and large properties), less chain stubs (stubs follow their own thing units). Hand worlds name each model finding and rule (`hand.rs`); `walk.rs` checks a reader with exactly the required copies judges every body as the writer, and less any copy a verdict reads, not alike.

## Counts (at n and 10n)
A body appended on k edges: k + 1 atoms, no closure work. A role commit on an edge m bodies use: no body read, at most 2 copies visited. A thing entering a unit with b bodies: b + 1 bodies read. A body forgotten: no close while another body uses its edges. A write in one of n read things derives the same certificates at n and 10n.
