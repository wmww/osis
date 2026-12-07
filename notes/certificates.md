# Certificates and evidence
> Summary: Why signed role commits are the certificates and why evidence and copies (spec/permissions.md §4) are shaped as they are: what each party needs, what travels and leaks, the per-unit cut, how long a node keeps certificates, costs, privacy, rejected alternatives. The derivation as built: notes/evidence-derivation.md.

Principle: **signed role commits are the certificates** and travel under the units where they are needed: checking a write on N needs the role grants of N's record chain and of the things the author acts through, which only holders can read. No verify role, no certificate format, no extra key.

## What each party needs
A party judges a part along the path its commit states (spec/permissions.md §4 Evidence of a commit): every grant write on the path's hops and on the grants the part's own grant writes set, the records of the path's members, closed over each such write's own path. What it already holds depends on which secrets it holds.
- **Reader of X** (X's thing unit) judges every part on X. Its parts on X are bodies; hops on other things (an account between node and X, a chain holder) are role parts X's readers cannot open, so they come as copies, as do X's holders' public key records for those that seal to them.
- **Keeper of T** (kept unread) judges T's role entries alone and only signatures of the rest: it needs the walk's cut (the evidence of T's role entries, T's holders' key records, T's record chain), which T's thing unit serves it as a stub-class peer.
- **Stub holder of X**: with a sync secret it judges X's role entries (the walk's cut); with none it opens nothing until a claim lets it in.
- **Reader of T served by keepers alone**: role entries and the walk's cut from T's thing unit, everything else from T's kept unit.

## What travels
- Leaks: a reader of L learns, for every author under L, every path it stated to the things it writes there (every grant write on those grants, applied or not, each `created.0` record and hence its dedup secret), never whole rosters. Author identity is inherent anyway. Removal reach is eventual (L's readers accept a removed node until some holder of the removing thing syncs L).
- **Per unit, not per node**: a certificate delta already under the unit counts whoever logged it, so a joiner logs only what its own writes need. Sound because a copy counts only once this node checked every delta against the header's hash (else anyone able to deposit could post the header with garbage deltas and stop the real copy), only while held at the node and at every source, and for a rotation of the unit's thing only under the newest epoch. Older epochs otherwise count: counting only newest-epoch copies made every holder re-copy everything after each rotation (40 KB per holder per chat removal).
- A body's deltas are never copied; deltas on things outside the unit are, one copy per (commit, thing, cut). Every holder logs what S's required set lacks at once (none waits for the author); copies are idempotent.
- **Current `keys.0`** (`Engine::current_keys`): every held commit whose `keys.0` body has a write live in the state, so key records rebuild the state whole, step keys included (a narrower rule left a receiver with a rotated thing's keysets but no step). One more commit per thing whose newest `keys.0` carries no keyset.

## Why copies stay per carrying unit
Who may see A's grant writes on hop (N, A) is the readers of every thing a body states a path through it for: per carrying thing, not per A, so encryption is per carrying unit. The blob is shared; only the wrap (57 B) and the entry row (about 250 B per node at rest) are per unit.
- **The cut** (spec/permissions.md §4 Copies): a copy carries, of its commit on its thing, what the unit's readers read there and the evidence that judges it. The signed header binds each delta by hash, so a cut copy is judged part by part as the whole one.
- **No cut takes a `secrets.0` part** (a security invariant): a stub comes from its own thing unit and a claim opens the whole role section, so `secrets.0` is one delta per commit, judged whole; a junk box voids its commit's boxes, which only the author can do to its own commit. Rejected: pieces per holder (about 66 B per holder per reader, for a cut no unit takes).
- A `secrets.0` part's validity reads, for a may-grant grant, its commit's `roles.0` on the thing; that one cross-part read is why the cut adds the commit's grant-class parts beside a box, and beside a `keys.0` part they carry the rotation's own grant writes.
- **Outsiders judge by order**: a reader outside A holds A's keysets and none of its boxes, so judges A's epochs by keyset lists and order (notes/keys-holders.md, Foreign keysets).
- **Two cuts in thing units, one blob per distinct set of parts**: the walk's cut under a sync roles secret, S's cut where it holds more under a read one. One copy of both under sync would hand stores parts only readers read. A kept unit carries S's cut alone, only where it holds more than the thing unit's walk's cut: its keepers follow the thing unit as a stub (notes/stubs.md; if that rule ever goes, the bag needs its walk's cut back).
- Rejected: a subject's role entries as its own stub unit readable by those who need them (A's admins would box to every reader below A: the transitive verify role); under a key derived from its tid (anyone knowing A's tid reads A's whole role history, and tids travel in references); one cut for every unit (a `keys.0` part's box records name A's holders, shown to units meeting A only deeper); one copy per part (a header per part, about 290 B more per grant); a transitive "verify" role (outside collaborators learn full rosters; every rotation re-wraps to everyone below); per-commit certificate chains (hundreds of bytes per commit).
- Model: held-model `copy_cut` (whole copies and the cut agree on 3000 worlds; control: no evidence for a `keys.0` part).
- **Kept unread**: `Core::unread(X)` is the one derivation of what a node keeping X unread holds, from its applied role commits' sync secrets, kept only where X's head bears the sync key; X's record alone is no such word.

## Kept while needed (spec/history.md §12; `retention/needed.rs`)
Certificates a node took (records, `keys.0` commits, rotations) stay while a held thing needs them and go whole, as never received. No count of its own.
- **Needs**: strongs in current values or held history of a thing in the node closure (a weak keeps nothing); records naming it mint admin and grant writes naming it holder; pending commits signed by it or awaiting its record; held commits acting as it (the record judges them, so dropping it would leave an applied commit unjudgeable); a held commit on it with a part missing (that part may reference it).
- **Judged when the pass that brought it ends** (`Engine::settle_needs`), never per transaction: an ancestor's record arrives before what needs it, so per-transaction judging dropped it at once. So what a node holds outside its closure at quiet is a function of the commits it holds and its node closure. A thing whose record something pending awaits is held for itself.
- **Certificates alone outside the node closure**: a needed thing outside the closure keeps its record, role-class parts and secrets, never content. Rejected: a release keeping a still-needed thing whole (content of a thing it lost access to).
- **Content outside waits, never applies** (spec/commits.md §4 Outside the node closure): a content part on a thing not held waits and applies in the transaction the thing enters. Once the node holds the thing's minting and the thing is in no unit it syncs, the part counts as never received at the pass end; a later strong pulls anew (notes/node-closure.md, Fetched again). Judged on the held mintings, never on the commit being new (a re-minting would otherwise block a fetch). Rejected: keeping every waiting part while any entry holds it (the same commits end differently by arrival order); a durable mark per forgotten thing; pulling anew on every strong (O(unit) per mint at every reader).
- Keeping an account on purpose is holding something of it (a contact is a strong to its profile). Nothing is kept for whose it is: a node's own released things go as another's.

## Costs
- Per content commit no copies; evidence costs atoms per path hop. Per role commit units' evidence takes: a blob per distinct cut plus an entry per carrying unit per node.
- A thing minted with an account carries 4 copies with one writing node, 42 with 21 (notes/thing-cost.md). Per-unit entries for writers' paths grow as writing nodes × things; the lever is the store's entry layout (about 190 B of each row is bookkeeping), not evidence.

## Cost findings
- **Actor chain** (issues/actor-chain-depth-cost.md): a commit on an actor at depth d needs the d records of its descent, each bringing its witness as a header-only copy: at d = 64 about 5 KB of records and 64 entries per unit, O(d²) over a chain's sync. Lever, not designed: carry each record's witness header in the record blob.
- Kept-unit gap: issues/kept-unit-not-its-own.md.

## Privacy
- A keeper learns no structure beyond T's role-entry evidence and holders' key records; it never needs closure things' addresses, which is why the bag keeps copies of its own.
- A reader meeting X only on a path sees that path's grant writes and closure, never X's roster or key record. Known faces: issues/roster-shown-past-promise.md.
- Validity does not decide evidence: E1 takes every grant write on a stated path's grants whatever its validity (notes/evidence-derivation.md, The rule).
