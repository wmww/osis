# Sync: deposits
> Summary: Deposits and Stranded messages, osis-sync `inbox` module (core/sync/src/inbox/): why the deposit budget, readers' deposits, clearing and promotion are as they are, what a party holding a deposit seed can still do, no placement order; what the module's parts add to their docs, its owed state and bounds, what is durable, seams, and what is not built.

Spec: spec/sync-deposits.md, spec/sync-judgement.md §1, §3, spec/wire.md §10. Parts: the module doc of core/sync/src/inbox/mod.rs and each part's (the rules, work and bounds). How a node learns a grant: notes/stubs.md; whose keys a node holds: notes/key-holding.md. Neighbours: notes/sync.md (index), notes/sync-access.md (re-seal, claims), notes/certificates.md.

**Principle:** a deposit is the one way a non-writer adds an entry: unstamped, within one budget per sync ID, readable at once by co-readers, stamped once by a writer judging its author's role, and cleared past a bound by any delete-key holder. Everything owed a peer is its record's and goes on each of its connections once the digests agree there.

## Deposits
- **A reader's deposits** (certificate copies it logs, its may-grant grant, self-removal, history add) sit deposited in its own store until a writer promotes them or logs them as its own certificate copies; co-readers pull and read them meanwhile. A reader opens every deposit it takes, a Deposit item included (a peer judging it a source keeping S unread offers one): its bytes are then held, so the writer's stamp on the same blob, arriving later, fetches nothing and would open nothing.
- **An entry under a stamp the source's head does not verify** goes there as a Deposit item of itself (same blob and wrap, signed for that head: `offers::Target::On`), a reader's or a writer's: a reader's copy under a superseded stamp (any author's, ephemeral or durable) after a write-key rotation, with that source's copy gone (an ephemeral entry at each of its restarts; a durable one on a new or wiped node) and no writer holding it, is the only way back; a writer's role commit pinned under a step's parent reaches a store moved past that parent only so (notes/sync-read.md Deposits). A reader deposits a body only while it judges it valid: a lowered writer's writes refused under the rotated key are invalid there too, and deposited they would sit in the budget until cleared. It costs no new room: any deposit-key holder could fill the one budget already. Rejected: taking stamps under a superseded write key on relay (refused, code 9): a removed writer keeps the old write key and could fill S's room. Not built after a head move: issues/sync-unbuilt.md.
- **The budget is local policy**, not a format constant: senders never compute it, they see refusals (code 5). The recommended minimum (spec/wire.md §2) is sized per read *holder*, while deposits come per *node*: a dependent thing whose mint admin is a shared space has one read holder, and thirty reader nodes' certificate copies can approach it, so a node keeping S unread for a large read-only audience raises it (`caps^.0` policy `deposit_entries`, `deposit_bytes`). Deposits are unlinkable by design, so per-reader limits are impossible; the peer budget (spec/sync-ids.md §5) charges only entries that give nothing held.
- A node keeps offering its own deposit after losing read access: other nodes may hold parts of that commit from elsewhere and wait for the rest.
- Relay-only blobs are refused as deposits (code 14): held by nobody, a reader's would be a write of its own, and readers write no ephemeral data.

## Clearing (spec/sync-deposits.md §2 Clearing deposits)
- **One rule, every sync ID**, for all a deposit-key holder can put in the budget: junk, commits that open but are invalid, pending or parked commits, record blobs, far or no expiry. No "this is junk" verdict: a blob under a key this node lacks yet looks like junk and stays while under the bound, and what stays blocks nothing, half the recommended budget being free.
- Cost: under a validity fork (permanent) a clearing node may clear what a writer on the other side would promote, only past the bound; so too an honest deposit pending at the clearing node. A reader's own must-hold body is not lost: it deposits afresh at each judgement finding the source lacks it, so past the bound it cycles until judged.
- Rejected: **age-out** of unstamped entries: at 0 nothing waits for a writer, at infinity the hole stays.

## Promotion (spec/sync-deposits.md §2 Promotion)
- **Once per delta**: any reader can seal any commit it holds again, and role commits outside the closure are may-hold (a writer cannot tell which of them another node's chain needs), so every duplicate stamped would be kept for good. Certificate copies are logged as the promoter's own, so a reader's deposited ones are duplicates left to clearing. Rejected: promoting certificate-class deltas on anything upstream of the closure: the reader's own account is upstream, so every grant it writes there and every thing it mints and grants there would be stamped.
- The writer checks the author's write role (`Engine::promotable`), not the depositor's: honest readers deposit others' content.
- Never an entry whose bytes the writer dropped: shredding cleared its stamp, and promoting it would bring back a destroyed thing's record for a newcomer to read.
- **Bytes-only promotion** is one per commit while it stands: promoting every byte variant would let a depositor move unbounded variants off the deposit budget onto S's caps. A forger holding the slot starves the genuine deposit only until a writer that opens the forged section promotes it by its delta; a junk section opens nowhere (not Bad, just unopened), so no reader deletes a forgery and nothing else frees the slot.

## What a deposit-key holder can still do (a violation of the strict model: spec/requirements.md, Data a node cannot read)
Anyone holding a thing's deposit seed (its readers; anyone holding its public key record: issues/deposit-seed-outside.md) can sign Deposit items under its sync ID.
- Fill the budget while no delete-key holder of the thing is online.
- Flood without pause: no deposit rate limit is built (spec/sync-ids.md §6 allows one, code 4), so slots go as they free, an honest deposit races the flood, and each junk blob costs the node its bytes until it stops.
- Past the bound, flood or not, what goes may be real: a reader's deposited linked blob or record blob (a promoter lacking it logs its own), or a commit still pending here. A node holding the head's read epoch holds its history, so readers' valid commits open and never count.
- A new deposit seed needs a new `keys.0` and step.

## Delivery
- **No placement order** (Tess): projections of a node's own commit go at once. A receiver holding any part of a role commit applies it and joins the rest on arrival (spec/commits.md §4), so nobody waits for a body that never reaches K's sync ID; copies waiting for the full commit would need a timeout, and receivers would still wait forever past it. Accepted cost: a K-syncer may see a grant before its boxes (an admin may re-seal needlessly).
- **A copy is never judged by its author's standing**: that moves after a copy (the granter's grant lowered, his node's key changed), so copies of a settled grant would be deleted for good, and a judge cannot tell evidence that will not come from evidence on its way. Promotion completes the evidence; duplicates logged concurrently by two writers are may-hold.

## Deposit seed
- **A removed node holds no deposit seed past the next sync rotation**: every rotation of the sync role writes a fresh seed (`rotation::refreshes_deposit`), and a node's removal makes the boxes to its account stale, so what the account holds rotates.

## The module's parts: beyond their docs
- `offers`: `Moved::Until` readies S's offers again after a member's end.
- `held`: a refused peer deposit (applying invalid or with a part waiting) is opened again only when what its rolled-back ingest read moves (`memo::Undoable`, notes/engine.md Stamps). One taken (opened to a commit) is never opened there again: its commit forgotten since, it waits for read secrets as any entry of a read S (`store::Follow`); opened again there, retention and the judgement would take and forget it every settle round. Promotion is read's to act on (it stamps in place, notes/sync-read.md Own store); the commit's evidence counts under S only from stamped or own entries, never a deposit (`evidence_under`); record blobs are read's certificate blobs, not waited for. A forged section a writer cannot open never covers the genuine deposit (`adds_delta`).
- `serve`: a store failure answers refused, for Stranded as for Delete.
- `stranded`, receiver side (engine): taken only for a sync ID it reads, a current holder of S's actor and a role it may rotate at or below the holder's; the holder keys go in along the holder's authority chain only, each commit kept only if valid (`ingest_valid`); then one ask per (S's actor, holder) keyed by the holder's current keys, met at the end of S's actor's next complete pass (`Reseal::Asked`: written only where a box differs from what Seal gives). A refused re-seal leaves the ask open; an ask goes once its holder is not current, or with S's actor. Sender bound: one `I/x/` row per read S ever reported; a node re-sealed and later stranded at the same key does not report again, which the spec's once-per-key allows.
- `links`: following needs K unknown here or no other thing owning its sync ID (`sync_ids::actors::followable`). Redeem's osis future fails `Network` ("no holder answered") when given up, `Invalid` when ended (`share.rs` `redeem_over`, read off `Node::redeeming`). `dial_hints` (links being redeemed, joined links' and taken offers' peers, all durable rows) are the driver's dial candidates; `may_deposit(conn)` keeps a dialed connection open while a deposit to it may land.

## State
What is owed a peer is its record's, named by no connection, and goes on each of the record's connections once the digests agree there (`Net::agreed_on`): an offer until moot. It is not done for the record by an answer: a store may lose a deposit it took. What is the connection's (one item out, back-offs, a refusal parked until the next filter) stays the connection's. Keys: P a peer, E the engine or opens, N this node.

| State | Keys | Per | Bound (flood test) | Goes |
|---|---|---|---|---|
| `offers.items` | N's own deposits; entries read gives on a connection (`Target::On`) | node | own deposited entries; read's `Act::Deposit`s carried on connections up | stamped, dropped, sealed again; an `On` offer taken on, or the end of, each of its connections (read owns it across connections) |
| `offers.conns`, `agreed`, `active`, `wakes`, `parked` | a proven connection (E) | connection | connections × offers (`inbox::a_peer_never_answering_holds_nothing_across_reconnects_spec_sync_deposits_1`) | the connection's end |
| `register` plans, progress | (record, S) of a store member (E) | record | store members | S leaving the record, `record_gone` |
| `held`, `links`, `reports` | E, N's store | node | the parts' docs | the parts' docs |

Messages: what a peer controls reaches the owed tables only by answering N's offers (0 marks done only what it was asked, on the connection it was asked on; a refusal costs one item per connection, as one never answering); a removed peer's members close or end in the step of the change, so nothing more goes there (`inbox::a_deposit_after_a_removal_while_away_goes_nowhere_spec_sync_deposits_1`); an unproven peer has no record and nothing goes before agreement. Clocks: monotonic for back-offs (`next_wake`), wall for a link's follow time. A restart changes nothing a user sees: the owed tables are in memory, so a start owes every offer again at each record's next agreed connection, as any reconnect does (a duplicate deposit is taken).

## Durable
Store rows `I/x/` (whom each stranded report went to), `I/r/` (links being redeemed, shredded: they hold the seed) and `I/p/` (joined links' dial hints). Everything else is followed again from the engine and the store at a start.

## Seams
mod.rs's module doc: the facade, the store and `inbox::Net`; each rule's decision a plain-value function the tests drive.

## Not built
issues/sync-unbuilt.md (inbox): clearing at sources keeping S unread (needs streams' `known` to carry each entry's deposited flag and blob size). issues/sync-link-first-contact.md: K's commits do not apply at a redeemer.
