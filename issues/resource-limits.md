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
- Keys that never counted but that a held write names, carried in honest history entries.
- Role commits no pass applies, held whole.
- The permissions unit of every actor that whoever may grant on a held thing names there (spec/sync-judgement.md, What judging costs): one grant write, of many in a role commit, has each holder sync role commits of any number, ahead of the thing's other entries. Removing the grant does not end it: only a lowering of its author that leaves the grant out of its list does.
- Whoever knows an actor's tid is served its permissions unit, without any role.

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
