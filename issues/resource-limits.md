# Nothing bounds what a party can make a node hold
> Summary: No bound on storage or memory that others force on a node. What authors sign has a design waiting on Tess (notes/resource-limits-design.md). What peers bring has none, and where a fixed cap exists strangers win it: fresh node things past `RECORD_BUDGET` evict honest peers' records.
> Priority: normal
> Tags: security, sync, engine, tess-call

Single inputs are bounded (notes/decode-bounds.md), totals are not. Tess's questions are at the end of the design note.

## Stranger records evict honest ones
Past `RECORD_BUDGET` the least recently used record with no connection goes, whoever it belongs to. A few dozen strangers with the largest filters fill the default. Honest peers then become first contacts, and what was waited for on them, or owed to them, is gone.

Fix: charge a record to who pays for it, so that one sharing nothing competes only with other strangers.

## What a peer can make a node hold
- Entries that never open, or that carry commits pending for good.
- Records nobody needs, in memory (`waits::Loose`).
- A row for every id a source lists, made up or not.
- A row for every name a record's peer asks for or names a log by, made up or not; the actor names its signed proofs claim, in memory.
- A share of a relay's rate per connection: opening more takes more of it.
- Keys that never counted but that a held write names, carried in honest history entries, or, where sealed to a key nobody else has heard of, each boxed to every reader granted later (spec/keys.md §9): a writer making k of them costs honest writers k boxes a new reader, for good, also after its removal. It can make no more once removed.
- Role commits no pass applies, held whole.
- The permissions unit of every actor that whoever may grant on a held thing names there (spec/sync-judgement.md, What judging costs): one grant write, of many in a role commit, has each holder sync role commits of any number, ahead of the thing's other entries. Whoever once had the power to grant there can name one, though the grant never applies (spec/validity.md §1.9). Nothing ends it. Mallory, admin of a doc for a day, grants it to an actor of Mallory's own. Alice removes Mallory with a list that leaves the grant out: the grant is dropped, but the first pass applied it, so it still gives (spec/validity.md §4 What gives; roles-model `what_some_pass_applied_gives`) at every node that had it before the removal. All of them sync whatever Mallory goes on writing into that actor, for as long as they hold the doc. Any holder of the may-grant flag, a link's text included, can do the same. This is below the floor for a hostile writer (notes/principles.md). Reach by the grants the settled walk applied alone is wrong as it stands: a removal made through the dropped grant can keep its verdict, and is judged by that actor's grants. Direction: of an actor reached by dropped grants alone, sync only the evidence (spec/validity.md §3) of the role commits T holds.
- Whoever knows an actor's tid is served its permissions unit, without any role.
- Role commits of anyone who once had the power to write them, ended or not (spec/validity.md §1.9): grants of whoever could grant, a link's text included, rotations and finalizes of a writer, and leaves of anyone who ever had a grant, any number of them. Each is held whole though it gives nothing, by readers, by who syncs the actor's unit and, under no cap, by blind stores (spec/sync-store.md §3). One who never had a grant can push none. Taking only what gives would lose honest removals (`taken.py`).

## A removed admin's backdated role commits
It can sign any number dated before its removal. Every one the remover did not list is applied by some pass, so each reader logs it whole, and nothing after the removal stops the flood. Each lowering of the remover among them is also a fork.
- **Storage**: what some pass applied is kept, though leaving all of it out would mostly read the same. Keeping only what the final passes applied is wrong (roles-model `what_some_pass_applied_gives`, `what_an_earlier_round_or_a_void_check_applied_gives`). The exact rule, "the reading without it differs", costs a walk per commit.
- **Listing**: `Osis::forks` lists at most `LIST_MAX` open forks in id order, so a flood pushes real ones off the list. They are counted, not shown. Recorded sides always show. Direction: list those that flipped recently first.
- **Work**: finding forks costs a walk per contestable removal, and telling k recorded sides up to k² switches per update.

## What a design for peers must give
- One budget per resource, set by the operator, with every holding charged to someone and one rule for what goes first.
- Slow honest links and large honest groups keep making progress however many strangers connect.
- **Every verdict stays a function of what is held.** A deleted peer budget broke this: it refused entries and guessed when to ask again, so nodes holding the same commits listed different forks. Shed only what no verdict can come to read, or a whole connection.
- A design with fair shares over a tree of payers was parked after three reviews. Slow links starved fast ones, the shares cost more than the change, and whoever could make payers cheaply took the share.
