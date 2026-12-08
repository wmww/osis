# Engine: receiving and writing commits
> Summary: How the engine examines, pends, applies and re-examines commits (`apply/`): sessions and the HLC, parts waiting alone, evidence missing, junk, faults set aside, carriers, what the writer refuses, costs. Rules: spec/commits.md §2-§4.

## Principle
What applies is a function of the parts held and everything else held, never of arrival order or which parts came together (`order::held_set_decides`). A header or signature fault refuses the commit; each part is judged alone from the signed header, its bytes and held data. What cannot be judged yet waits in one place.

## Standing judgements (spec/commits.md §4 Apply)
Every check letting a part in is judged again whenever an input moves, unknown to known included, and no part counts toward letting itself in. The checks and what follows each:
- **Unjudgeable** (records, record chain, path grants): an unknown input waits; arrivals wake the commit (`waits::wakes_of`, `Wake::Record`). A grant write falling behind a part: `atomic::pend_again`. A record leaves only with its thing (`retention::needed`), so a part never turns unjudgeable for a record.
- **Outside the node closure**: `Wake::Enters`; leaving is retention's (`retention::leaving`).
- **Epoch wait** (`apply::epoch_waits`): an epoch not known waits for nothing; one turning waiting moves its joined parts to the pending copy (`atomic::wait_again`, each named epoch followed by `Waits::named_due`), one turning established wakes them (`Waits::epochs_due`).
- **The epoch's own wait** (`members::set_waiting`, `Core::named_held`, `keyset_names_held`): a memo over held role data, so always current. A keyset of a holder with no older keyset held counts as taken in: absent is the answer there (a holder's earlier keysets may never reach this node).
- **Validity**: `validity::rejudge_all` over stale commits.
- **No self-support**: what an epoch's wait reads (role parts, records, the walk's defeated set) is never gated by an epoch wait. A `created.0` part never waits for its epoch, so a record never follows the epoch its minting's content waits on: records and role parts first, then epochs, then content.
- Drift and pages only end, never start again; parked waits for an open.

## Sessions, counters and the HLC
- **Counters** (spec/crdt.md §2.1): content commits write under this open's session (a random nonce per create or open); expiring memory commits under a second one, so an expired commit forgotten with its counters leaves no gap a snapshot frontier could not pass. Counters per (aspect, session) are memory overlay rows, never on disk.
- A restored or cloned store is a new session, so nothing it writes overlaps what the other copy wrote: no restore gate, no counter adoption. Two live copies still share a dialable key and LAN tag: a connectivity flap, not a correctness problem. Rejected: counters per (aspect, node) with a restore gate (a frontier entry per node that ever wrote, two live copies void each other, a lying frontier can push a restored copy to commit form for good).
- When an own write turns invalid, later writes go under a fresh session past the hole (`Core::fresh_session`), with an `OwnWriteInvalid` diagnostic.
- **HLC**: a writer exhausting `logical` within one ms moves to the next ms. Own dots are written under a zero commit ID placeholder, so the writer's own source sorts above foreign dots (spec/crdt.md §3.3).
- **Clock**: every node runs on its own wall clock and nothing a peer sends moves it, so a wrong clock harms only its holder (spec/overview.md, Clocks). Own commits are never refused for drift. A peer's offset feeds only the `ClockSkew` diagnostic. Rejected: correcting the clock from peers (any correction lets other nodes move this one, and each bound needs picked numbers).

## Examining a commit (`apply::examine`)
- A commit pends whole only for drift, its author's epoch or an unresolved header list (the author's signature checked first), or when its author's record or one on its path is unknown or every held part is unjudgeable.
- **A part waits alone** (for its pages, parked, or unjudgeable) in the applied commit's pending copy, parked under every record it awaits; the other parts apply. So whether a commit applies does not hang on which copy came first. A part the blob does not hold makes nothing wait and joins late if it comes. Nothing in apply reads what the node syncs. Cost (notes/whole-commits.md): a node syncing two units fresh may show one thing's part before the other thing's record arrives.
- **Evidence missing** (`MissingChain`): the author's or a chain's `created.0` is missing, or a grant of the one path the commit states for the part's thing has not arrived (`validity::unreached`: the hops as the walk reads them, set by held grant writes of any validity ordered before the part). A held write's own wait is judged recursively, each grant's writes in order up to the first judgeable one, so a part's wait is linear in the writes it reaches. A grant ordered after a part is no evidence its writer relied on (counting it judged an honest part invalid before its own earlier grant came). No other path is read (spec/permissions.md §1.4 Path). Removed authors keep their grants' writes, so their commits apply, judged invalid; a re-grant re-merges. A node's own commit goes through the same wait: one stating a grant nobody granted is refused as `Error::Permission`.
- **Junk and bad parts**: a part not hashing to its header entry, or of the wrong storage class, is dropped alone and the commit applies without it. Hashes are checked before a pending copy is stored where they can be; where they cannot yet, the first copy of each slot is kept unchecked and a later copy proving itself replaces it, so junk sent first never holds a commit back. When a copy proves junk the commit is named for redelivery (`Core::redeliver`). A part that hashes but is bad by itself (the author signed garbage) is dropped alone: only those bytes can ever hash there.
  - A slot counting as never received is brought back only by a new copy, or a restart would change what a node reads. A copy with a junk part is no source even for its true parts. Keeping junk-replaced copies while the commit pends would let one sender grow a commit's copies by flood-and-delete.
- **`created.0` minting** (spec/commits.md §2): a durable commit's `created.0` part must be exactly one minting; `created.0` is refused in a durable snapshot, so no junk enters a state kept forever.
- Role-class content rules are writer-side only: a received commit breaking them is applied, and perm judges each grant write at its point.

### Faults set aside (spec/commits.md §4 No local error from peer bytes)
- A fault (`Error::is_fault`: local, not a store failure) is a broken invariant of this build, so the unit of work it arose in is left until the next open (an upgrade may do it), told (`DiagnosticKind::Fault`), and the node goes on. Units (`Engine::take_units`): a commit taken, a tick's finding, each due timer or leaving aspect, a loose record. A transaction failing with a fault takes each unit again alone; a unit whose own transaction faults is set aside: a commit pends as `Reason::Fault` (woken only by an open), a timer waits in `Core::ticks_aside`.
- One mechanism: a set-aside commit is a pending commit, so nothing reads it, sync keeps its entry as carrier and no peer is blamed. Rejected: a step around every arrival (no store spill while a savepoint is open, so a large streamed apply would grow in memory).
- A store failure still fails the transaction. Units sharing a fault are all set aside: the rule's outcome, since a fault is never a judgement of what a peer sent.
- Which local errors peer bytes can reach: none known. Forged copies once reached dating and reference counts; closed by a write's identity never being its payload (spec/crdt.md §4.8) and no wire form for a write at an element's or embedding's stamp (`retention::tests_forged`). The other local errors read the node's own store back: store damage only.

## Late parts (`atomic::join_late`)
A part of an applied commit arriving later: one that waits is kept pending under the commit's ID; an invalid one joins and un-merges as on apply. Late `created.0` and `roles.0` parts reach perm as on apply (grant writes re-added from every held part: a certificate copy may bring `roles.0` after `created.0`). A snapshot part arriving invalid gives nothing.

## Unjudgeable commits and parts (`apply/waits.rs`, `apply/carriers.rs`)
- **One parking place** (notes/sync.md Arriving early): what cannot be judged yet, a whole commit or a part of an applied one, is kept in the commit's pending copy while a carrier holds it (spec/commits.md §4 Pending storage) and examined again when what it awaits arrives. A waiting part is never thrown out to be fetched again.
- **Pending again** (`atomic::pend_again`): an applied commit, not this node's own, with no valid part and every held part unjudgeable is forgotten as never received and named for redelivery, so it pends with sync's entries as carriers, as if it arrived then. Who triggers it: whoever can make a held write fall; each costs one redelivery per commit.
- **Carriers** (rows `pc/`; the module doc has who supplies each): an entry in the sync store, or the newest stranded report on a unit whose holder keys carry it. At every durable transaction's end a commit pends only while it has a carrier; with the last gone its parts count as never received.
- `reexamine` skips a commit whose awaited record is still unknown, so a first sync examines each once more only when its record comes.
- Reading-only secrets a pending commit's boxes gave are sourced from it and go with it.
- Tests with no sync layer keep carriers and fetch through `local_peer::Peer` (`receive`, `tick`, `reexamine`), never the engine's own `tick()`/`reexamine()` (`tools/policy.py`).

## Writer side
- **Role rules**: at most one `roles.0` grant per role commit (except a redemption's grant plus self-removal, and an explicit removal of several grants on one target); a frontier only on a commit lowering a grant; a removal or lowering of another holder on a thing with a keyset carries its rotation, a self-removal none. A remove + put of one grant counts as its new grant, so a raise carries no rotation. A local commit breaking them, or with any delta invalid here, fails before it leaves.
- **Commit form encoding**: own writes are re-sourced to a commit placeholder before encoding, so entries order as a reader decoding with the real commit source orders them (spec/crdt.md §3.2).

## Costs
- A commit's parts are read once (`apply::PartsRead`): keysets and perm's reading of `roles.0` are shared by everything an apply, late join or rebuild notes.
- A grant does the same work with n and 10n content commits held; a first sync is linear, each pending commit examined again a fixed number of times (notes/test-scale.md).
- **What a hostile peer can cost** (spec/commits.md §4 Examined again, Pending storage): an insider can exhaust the reading-only budget and delay honest grants until its entries leave; a writer with a k-aspect blob can cause k examinations by publishing k records one at a time; a commit awaiting a hop or an epoch is examined again at each change of role inputs. What a peer makes pend is bounded per source, never by evicting another source's.
