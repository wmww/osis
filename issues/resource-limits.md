# Nothing bounds what a party can make a node hold
> Summary: No bound on storage, memory or signing that others force on a node. What authors sign has a design waiting on Tess (notes/resource-limits-design.md). What peers bring has none, and where a fixed cap exists strangers win it.
> Priority: normal
> Tags: security, sync, engine, tess-call

Single inputs are bounded (notes/decode-bounds.md), totals are not. Tess's questions are at the end of the design note.

## What a peer can make a node hold
- **Stranger records evict honest ones.** Past `RECORD_BUDGET` the least recently used record with no connection goes, whoever it belongs to. A few dozen strangers with the largest filters fill the default, and honest peers become first contacts. Fix: charge a record to who pays for it, so that one sharing nothing competes only with other strangers.
- Entries that never open, or that carry commits pending for good; a row for every ID a source lists or a peer asks for, made up or not; records nobody needs, in memory (`waits::Loose`).
- A share of a relay's rate per connection: opening more takes more of it.

## What a stranger can make a node sign
- **A proof for each link it redeemed, per connection** (seen: an empty Prove is answered with all). A listener answers a dialer's first Prove with a proof by every key actor it has, whatever the dialer proved (osis-sync `session.rs`, `proved_to`): 0.36 ms and 5.3 KB each, up to `MAX_PROOFS`, so 90 ms and 1.4 MB at most. A node with few links pays little beside the handshake.
- **A handshake from a forged address** (measured, 0.15 ms): the listener signs its answer to a dialer's first two datagrams, before the address is proved. QUIC's Retry (RFC 9000 §8.1.2) asks for that proof first at the cost of a round trip, so only while many handshakes are open; quinn has it, and nothing here uses it.

## What a party can sign
- **Keys that never counted** but that a held write names, carried in honest history entries, or each sealed to every reader granted later (spec/keys.md §9): a writer making k of them costs honest writers k seals per new reader, for good. It can make no more once revoked.
- **The permissions unit of every actor that whoever may grant on a held thing names there** (spec/sync-judgement.md, What judging costs). Mallory, admin of a doc for a day, grants it to an actor of Mallory's own. Alice revokes Mallory with a list that leaves the grant out: it is dropped, but it could have applied. All nodes holding the doc sync whatever Mallory goes on writing into that actor, for as long as they hold the doc. Anyone with the may-grant flag, by a link's text included, can do the same. Below the floor for a hostile writer (notes/principles.md). Going by the grants applied alone is wrong as it stands: a revoke made through the dropped grant can keep its verdict, and is judged by that actor's grants. Direction: of an actor reached by dropped grants alone, sync only the evidence (spec/validity.md §3) of the role commits T holds.
- **Role commits of anyone who once had the power to write them**, ended or not (spec/validity.md §1.9): each is held whole, logged and served though it applies nothing, by readers, by who syncs the actor's unit and, under no cap, by blind stores (spec/sync-store.md §3). Taking only what gives would lose honest revokes (the model taken).
- **Vouches others write** (spec/validity.md §1.8). Each revoke of one writer asks for its own word, so an admin who revokes and grants W again k times, not naming what W wrote, makes every writer who had it write k vouches, each naming all of it at 34 B a commit, for good (seen: 6 revokes over 40 writes, 6 vouches of 40). Writers online at once each write theirs.
- **A revoked admin's backdated ones**, any number, each lowering of the revoker a fork besides.
  - Storage: keeping only what applied is wrong, as one that fell may hold another down. The exact rule, "the reading without it differs", costs a walk per commit.
  - `Osis::forks` lists at most `LIST_MAX` open forks in ID order, so a flood pushes real ones off the list; they are counted, not shown. Direction: list those that flipped recently first.
  - Work: issues/side-judgement-work.md.

## What a design for peers must give
- One budget per resource, set by the operator, with every holding charged to someone and one rule for what goes first. Slow honest links and large honest organizations keep making progress however many strangers connect.
- **Every verdict stays a function of what is held.** A deleted peer budget broke this: it refused entries and guessed when to ask again, so nodes holding the same commits listed different forks. Shed only what no verdict can come to read, or a whole connection.
- Parked after three reviews: fair shares over a tree of payers. Slow links starved fast ones, and whoever could make payers cheaply took the share.
