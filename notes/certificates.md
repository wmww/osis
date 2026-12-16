# Certificates and evidence
> Summary: Why signed role commits are the certificates, what each party needs to judge a part, why copies travel per unit and are excerpted so, how the engine derives them (`osis_engine::per_unit::evidence`), how long a node keeps them, privacy, rejected alternatives.

**Principle**: signed role commits are the certificates, and they travel under the units where they are needed (spec/sync-judgement.md §2 Evidence of a unit). Checking a write needs the grants of the path it states, which only holders of those things can read. There is no verify role, no certificate format and no extra key.

## What each party needs
A party judges a part along the path its commit states: every grant write on the path's hops, the records of its things, and the same again for each such write's own path.
- **A reader of X** cannot open role parts of other things on the path, so they come to it as copies. So do the public keys of X's holders, for those that seal to them.
- **A blind store of T** judges T's role parts alone, and only the signatures of the rest.
- **A stub holder** with the sync secret judges the thing's role parts. With none it opens nothing until a claim lets it in.

## What travels
- A reader of a thing learns, for every author writing there, each path it stated and every grant write on those grants, but not whole rosters.
- **Per unit, not per node**: a copy already under the unit counts whoever logged it. That is sound because a copy counts only once this node checked every part against the header's hash.
- Copies under older epochs count, except a rotation of the unit's own thing. Counting only copies under the newest epoch made every holder copy everything again after each rotation.
- Content is never copied. Every holder logs what is missing at once, without waiting for the author.
- **Readable excerpts**: notes/convergence-design.md.

### The excerpt
A copy carries, of its commit on its thing, what the unit's readers read there and the evidence that judges it. The header binds each part by hash, so an excerpt is judged part by part like the whole.
- **No excerpt takes a `secrets.0` part.** This is a security rule: boxes are judged whole, and junk among them voids only their author's own commit.
- A thing unit carries two excerpts where needed: what stubs and stores may read under the sync role, and the rest under read. One copy of both would hand stores parts that only readers read.

### Rejected
- Copies once per thing instead of per unit: who may see a grant on a path is the readers of what was written through it, not the holders of the thing.
- A thing's role entries readable by everyone below it, or under a key derived from its tid: either shows the whole role history to anyone who meets the tid.
- A transitive verify role, or a certificate chain in each commit.

## The derivation
**A unit's evidence is the least set the spec's rules close over the held copies and the unit's things.** Nothing is logged once and remembered.
- **The rule**: the seeds are the path hops of the unit's bodies. A hop brings every held grant write on it, and each of those brings its own path's hops.
- **Validity does not decide it.** Taking only grants that could take effect left writes through unjoined paths waiting for good. The cost: an unjoined path shows a roster's grants to readers it gives nothing, and junk grants grow every unit resting on them.
- Carried lowerings (spec/keys.md §5) are added beside the derivation's output (issues/stated-path-certificates.md).
- **Incremental** (`per_unit::evidence::kept`): growth extends the closure; anything that may shrink it closes the unit again from its seeds. Debug builds compare with a derivation from scratch, and `Engine::check_evidence` checks that a reader with exactly the required copies judges as a node holding everything.

## Kept while needed
A certificate stays at a node while a held thing needs it, and then goes whole, as never received (spec/history.md §12; `retention/needed.rs`).
- Judged when the passes in flight as it came have ended, never per transaction: an ancestor's record arrives before what needs it.
- A thing outside the closure keeps its record, role parts and secrets, never content.
- Nothing is kept for whose it is. Keeping an account on purpose is holding something of it, as a contact does.

## Cost findings
- A content commit brings no copies. A role commit costs one blob per distinct excerpt, and an entry per unit that carries it.
- Evidence entries grow as writing nodes times things (notes/thing-cost.md).
- A commit on a thing at depth d of a record chain needs d records, so a chain's sync is quadratic in its depth (issues/record-chain-depth-cost.md).

## Privacy
A blind store learns no structure beyond the thing's role entries and its holders' keys. A reader meeting a thing only on a path sees that path's grants, never its roster. Where this falls short: issues/roster-shown-past-promise.md.
