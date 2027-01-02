# Nothing bounds what a party can make a node hold
> Summary: No bound on storage, memory or signing that others force on a node. What authors sign has a design waiting on Tess (notes/resource-limits-design.md). What peers bring has none, and where a fixed cap exists strangers win it.
> Priority: normal
> Tags: security, sync, engine, tess-call

Single inputs are bounded (notes/decode-bounds.md), totals are not. Tess's questions are at the end of the design note.

## What a peer can make a node hold
- **Records of strangers push out honest ones.** Past `RECORD_BUDGET` the least recently used record with no connection goes, whoever it is of, and that peer is a first contact again. Anybody may prove as many actors as they make. Fix: charge a record to who pays for it, so that one sharing nothing competes only with other strangers.
- Entries that never open, or that carry commits pending for good; a row for every ID a source lists or a peer asks for, made up or not; creation and actor records nobody needs, in memory (`waits::Loose`), by who has a role on a shared thing.
- A share of a relay's rate per connection: opening more takes more of it.

## What a stranger can make a node sign
- **A handshake from a forged address** (measured, 0.15 ms): the listener signs its answer to a dialer's first two datagrams, before the address is proved. QUIC's Retry (RFC 9000 §8.1.2) asks for that proof first at the cost of a round trip, so only while many handshakes are open; quinn has it, and nothing here uses it.

## What a party can sign
- **Keys that never counted** but that a held write names, carried in honest history entries, or each sealed to every reader granted later (spec/keys.md §9): a writer making k of them costs honest writers k seals per new reader, for good. It can make no more once revoked.
- **Successions of every actor that whoever may grant on a held thing names there** (spec/sync-judgement.md, What judging costs). Mallory, admin of a doc for a day, grants it to an actor of Mallory's own. The grant is dropped with Mallory's revoke, but it could have applied. All nodes holding the doc sync whatever successions Mallory goes on making of that actor, each at least 64 KiB, for as long as they hold the doc. So can anybody who may let others in, whoever has a link's text among them. Below the floor for a hostile writer (notes/principles.md).
- **Role commits of anyone who once had the power to write them**, ended or not (spec/validity.md §1.9): each is held whole, logged and served though it applies nothing, by readers and, under no cap, by blind stores (spec/sync-store.md §3). Taking only what gives would lose honest revokes.
- **Vouches others write** (spec/validity.md §1.8). Each revoke of one writer asks for its own word, so an admin who revokes and grants W again k times, not naming what W wrote, makes every writer who had it write k vouches, each naming all of it at 34 B a commit, for good (seen: 6 revokes over 40 writes, 6 vouches of 40). Writers online at once each write theirs.
- **A revoked admin's backdated ones**, any number, each lowering of the revoker a fork besides.
  - Storage: keeping only what applied is wrong, as one that fell may hold another down. The exact rule, "the reading without it differs", costs a walk per commit.
  - `Osis::forks` lists at most `LIST_MAX` open forks in ID order, so a flood pushes real ones off the list; they are counted, not shown. Direction: list those that flipped recently first.
  - Work: each makes a choice and a listing of forks cost more (issues/design-pass.md, What is wrong until it is built).

- **Links to another thing's pieces.** A store deletes no piece that does not bear the thing's own salt, so the row for such a link never leaves the freed set (spec/sync-compaction.md §1): one at each honest writer, while that piece is held. Direction: the row ends once every store that shows the piece has answered.

## What a design for peers must give
- One budget per resource, set by the operator, with every holding charged to someone and one rule for what goes first. Slow honest links and large honest organizations keep making progress however many strangers connect.
- **Every verdict stays a function of what is held.** A deleted peer budget broke this: it refused entries and guessed when to ask again, so nodes holding the same commits listed different forks. Shed only what no verdict can come to read, or a whole connection.
- Parked after three reviews: fair shares over a tree of payers. Slow links starved fast ones, and whoever could make payers cheaply took the share.
