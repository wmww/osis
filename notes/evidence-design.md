# Evidence and certificate copies
> Summary: Why spec/permissions.md §4 Evidence and Copies are shaped as they are with thing units and bags: what readers, keepers and stub holders each need to judge a commit; why copies stay cut and wrapped per carrying unit (no thing's own unit can serve them without a verify role or a roster leak); why a kept unit carries no walk's cut and no copy carries a box; costs, privacy, the actor-chain cost, the kept-unit gap, risks.

## In short
- **Copies stay per (commit, thing, cut)**: one blob serves every unit with the same cut, wrapped once per unit. A copy cannot come from its subject's own unit (Why copies stay per carrying unit).
- **A kept unit carries no walk's cut**: its only consumer, T's keeper, follows T's thing unit as a stub, whose walk's cut (scope {T}) is a superset of the bag's. Every peer sharing the bag with the keeper shares T's thing unit too (spec/sync-opens.md §4 The shared set). Same audience, same parts, one unit.
- **No copy carries a `secrets.0` part**: a stub comes from its own thing unit and a claim opens the whole role section, so `secrets.0` is one delta per commit, judged whole. A commit carrying a box its author may not write loses its whole `secrets.0` delta; only the author can do that to its own commit, and validity reads the author's role, never the holder's standing (spec/permissions.md §3).
- **Not simplified**: E1's leaks and junk copies (spec/sync-hostile.md §2), the certificate epoch's leak to removed holders (issues/cert-epoch-walks-per-change.md), two cuts in thing units, records and witnesses per unit, holders' key records per unit, carried lowerings. Each has a reason that still stands.

## What each party needs
A party judges a part along the path its commit states (spec/permissions.md §4 Evidence of a commit). It needs every grant write on the path's hops and on the grants the part's own grant writes set, the records of the path's members and their descents, and that closed over each such write's own path. Which of these it already holds depends on which secrets it holds.
- **Reader of X** (X's thing unit). It judges every part on X, content and role. Its parts on X are bodies. Hops on other things (an account A between node N and X, N's `signers.0` key hop, a chain holder) are role parts of those things, which X's readers cannot open, so they come as copies. A writer, admin or may-grant reader also seals to X's holders: their public key records, which are copies for the same reason. Its own role on X comes from X's role entries, which are bodies.
- **Keeper of T** (kept unread: T's kept unit, the bag, and T's thing unit in the stub class). It judges T's role entries alone (heads, stamps, claims, deposits; spec/sync-judgement.md §6) and only signatures of the rest. It needs the evidence of T's role entries, T's holders' public key records and T's record chain, which together are the walk's cut. T's thing unit serves all of it to stub-class peers (spec/permissions.md §4 Stub). The bag's other copies are under a read roles secret and are not for the keeper. They serve readers of T that are served by stores alone.
- **Stub holder of X**, holding nothing but the stub (a roster holder or chain thing it reads through). With a sync secret of X it judges X's role entries, so it needs the walk's cut, from X's thing unit. With no secret of X it opens nothing until a claim lets it in, and needs nothing more.
- **Reader of T served by keepers alone.** T's role entries and the walk's cut come from T's thing unit, which the keeper serves (it follows it as a stub). Everything else under T's readable closure comes from the bag: bodies, per-unit copies, and S's cut for every body's evidence.

## Why copies stay per carrying unit
Who may see A's grant writes on the hop (N, A) is the set of readers of every thing a body states a path through (N, A) for. That set is per carrying thing, not per A, so the encryption has to be per carrying unit. The blob is already shared. Only the wrap (57 B on the wire) and the entry row (about 250 B per node at rest, notes/sync-store.md Entry rows) are per unit.

Alternatives, rejected:
- **Subject's role entries as its own stub unit, readable by the readers who need them.** A's admins would have to box a key to every reader of every thing below A, and re-box at each rotation of any of them. That is the transitive verify role (notes/certificates.md, Rejected).
- **Subject's role entries under a key derived from its tid.** Anyone who knows A's tid reads A's whole role history: every grant and lowering, box records and carried lowerings. A tid travels in references, so a chat message naming an account would show its devices and removals to every chat reader. That breaks Who sees the roster (spec/permissions.md, Properties) outright. It would save one entry row and one wrap per (copy, unit), and no copy bytes, since those are deduplicated already. Not worth asking for.
- **One cut for every unit** (the commit's grant-class, `keys.0` and `actor.0` parts on the thing). This deduplicates fully and drops the cut reasons. But a `keys.0` part's box records name A's holders. Under it, a unit whose readers meet A only on a deeper path (N → A → B → X) would learn A's roster beyond what keys need. The two cut reasons (evidence: grant-class parts; keys: `keys.0` and `actor.0`, with grant-class parts beside `keys.0`) stay for that reason.
- **Two cuts in thing units.** They stay. X's keepers follow X's thing unit in the stub class, and may open the evidence of X's role entries but not writers' paths into X's content (spec/sync-store.md §2 What a sync holder learns).

## The design
Evidence of a commit (E1), Evidence of a unit, records and witnesses with their evidence, Public key record, Carried lowerings, Logging certificates, a copy's identity (commit, thing, cut), one blob per distinct set of parts with one wrap per unit, and the rules for when a copy counts are as spec/permissions.md §4 states them.
- **Thing unit of X**: X's bodies; per thing outside X, the walk's cut (the evidence of X's role entries and X's holders' public key records) under a sync roles secret, and S's cut where it holds more, under a read one. Served to stub-class peers: role entries, the walk's cut and record blobs.
- **Kept unit of T**: the bodies of T's readable closure (per-unit copies where its readers cannot open a section), and per thing outside the closure S's cut where it holds a part T's thing unit's walk's cut does not, under a read roles secret. Nothing under a sync roles secret but T's role entries as bodies. A keeper judges T's role entries from T's thing unit's walk's cut.
- **`secrets.0`** is one delta per commit, judged whole, like every other aspect.

## Costs
- **Per content commit:** no copies. Evidence costs atoms per path hop (notes/evidence-derivation.md Counts). Unchanged.
- **Per role commit on A that units' evidence takes:** one blob per distinct cut, plus one entry per carrying unit at each node holding that unit (about 250 B at rest, a 57 B wrap on the wire). Unchanged in thing units. In bags, minus the walk's cut entries.
- **At rest, per thing:** a thing minted with an account carries 4 copies with one writing node and 42 with 21 writing nodes (notes/thing-cost.md, Evidence per unit; measured before bags dropped the walk's cut, which repeated A's key record copies and the minting node's path, about 4 to 7 entries, 1 to 2 KB per bag per holder [E]).
- **Per-unit entries for writers' paths** grow as writing nodes × things (2 per writer: its node thing's minting as a `sync.0` copy and its grant on A). They are inherent to per-unit wraps. The lever is the store's layout, not evidence: about 190 B of each entry row is bookkeeping (key, stamp, `M/`) that a copy entry might not need.

## Privacy
- **A keeper learns no structure.** It sees T's role-entry evidence and T's holders' key records, as today. It never needs the addresses of closure things, which is why the bag keeps copies of its own and cannot borrow D's thing unit.
- **A reader of a unit meeting X only on a path** sees the grant writes on that path's hops and their closure, never X's roster or key record. X's key record goes only to units whose thing X holds a role on. That is unchanged, including the known faces of issues/roster-shown-past-promise.md (E1 hostile paths, the certificate epoch to removed holders, sync-only cuts naming chain holders). The design neither widens nor fixes them.
- A whole `secrets.0` delta shows nobody anything new: every party that opens one is a sync holder of its thing, which opens every role part.

## Cost findings touching evidence
- **Actor chain** (issues/actor-chain-depth-cost.md). A commit on an actor at depth d, written along a descent of record grants, legitimately needs the d records of the descent. Each record that goes as evidence also brings its witness as a header-only copy with its evidence (spec/commits.md §5, A thing's mintings travel with its record). So a new actor's unit carries one record blob of d records (about 80 B each) and d header-only copies, each its own entry: at d = 64 about 5 KB of records and 64 entries, about 16 KB of rows per node [E]. This is O(d) per unit and O(d²) over a chain's sync. It is not the d^2.7 factor, which is memo reads carried up the chain. The peer applying again what it already holds (`certificates: a record's` 6 → 42) is engine work on immutable records and witnesses, and is fixable there. Lever, not designed: carry each record's witness header in the record blob, one entry per rank in place of d. Needs: how a purged witness replaces its blob (the beating rule already orders record blobs), and that header-only copies stay deletable on their own.
- **Kept-unit gap** (issues/kept-unit-evidence-only-its-thing.md).

## Risks
- A kept unit without the walk's cut rests on keepers following T's thing unit as a stub. Today that rule exists to serve wanted things (notes/stubs.md). If it ever goes for cost, the bag needs its walk's cut back (spec/sync-set.md §2 Stubs says what rests on it).
- Nothing here is modelled: neither change added a rule. Control for the kept unit: with keepers not following T as a stub, osis-sync `keep::a_keeper_judges_role_entries_*` fails.

## Open
- The witness-in-record-blob lever for the actor chain (Cost findings).
