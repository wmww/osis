# Carriage under the epoch direction
> Summary: Design assessment (not built): "an address per thing among readers, bags toward keepers" under Tess's decisions (no promotion, epochs derived or random, explicit actors, bags, near-zero cost for unshared things). Verdict: viable, nothing found that makes it unworkable, with four changes to branch `cleat-addresses`: opens per sharing point, a per-peer change log for finding, holders on a roster followed as stubs, and past derived epochs for a new holder. What the branch's 139 osis-sync failures say, what lands now (models only), and the recommendation: restart from main after the epoch design, reusing the branch's walk.

Inputs: notes/dependence-proposal.md (cause 1, Tess's answers), notes/thing-sync-study.md (costs), branch `cleat-addresses` (its note thing-addresses and spec), issues/dependent-carriage.md. Models: held-model `addresses` (`Rule::CRED`) and `reconcile` (core/test/held-model/README.md).

## Verdict
Viable. Every thing syncs among its readers under its address; nodes keeping data unread keep one bag per kept thing. Nothing in the carriage half conflicts with the decisions in force. The branch's design needs four changes, the first three checked in a model:
1. **Opens per sharing point**, not per independent thing (there is none).
2. **Finding shared things by a per-peer change log**: the branch's rule is O(smaller held set) per changed reconnect, not O(change).
3. **Holders on a held thing's roster followed as stubs**: the branch dropped how a reader learns a role through a holder, and its replacement (a grant travelling under the holder's unit) does not work.
4. **A new holder gets past derived epochs**: content written under derived secrets before a grant is unreadable to the grantee once per-unit copies go. A key question, for worker `epochs`.

Costs left above O(change), each stated plainly: first contact is O(smaller shared set); a rotation of a thing re-shows one credential per sharing point deriving from it, per peer; finding which holder gives a role is O(holders on the roster) in the worst case (Holders).

## Opens per sharing point
A **sharing point** is a thing minted with a key, or a thing with any grant other than its record grant, as the node's role entries show. It is a function of role entries, not a state: no promotion, nothing to make or invalidate.
- A node shows a credential (the proof of the current sync or read epoch secret, derived or random) of each sharing point it follows (read, kept unread or stub) whose secret it holds. An open of sharing point P covers thing X when P's effective role on X, through holders and record grants, is the open's level (the branch's coverage by role, unchanged).
- Why it suffices: every holder of X gets its role through a grant on X, or through X's record grant from X's mint admin M. If X has a grant other than its record grant, X is a sharing point and every holder follows it. If not, every holder's role comes through M; recurse. The walk ends at a sharing point (a key-minted thing at the latest). So all holders of X share one sharing point on X's record chain, the first one up, at each level.
- Cost: one filter entry per sharing point followed. A thing nothing has shared costs no open. Under one account with 10^6 unshared things a node shows one credential.
- Disagreement: two readers that disagree on whether X has a grant still share the sharing point above it, which covers X by its record grant at both. A lowered record grant ends that coverage only where the holder's role really went.
- A rotation re-shows a credential per sharing point whose epoch changed: a removal from M, deriving k shared things' epochs, re-shows k credentials per peer. That is the size of the change in secrets, but not O(1).
- Model: held-model `Rule::CRED` (no promotion; opens per sharing point; holder stubs): split units, a grant one reader missed then removed, a holder chain nobody was told of, and 300 random histories told and untold agree with the oracle. Controls, of 600 histories: opens per key-minted thing fail 4, no wanted things 547, no holder stubs 8, coverage by record chain alone 4. With claim keys only from holders read (the wire today), untold histories fail (seed 89: a holder reached through a holder kept at sync; Holders, Gap).

## Finding shared things
Within an open the two sides find the addresses both hold. Measured by held-model `reconcile` (a server holding n things under one credential, a peer holding p of them, 20 changes a side, then a reconnect):

| n | p | first contact | reconnect, smaller side lists (branch) | reconnect, change log | reconnect, range-based |
|---|---|---|---|---|---|
| 10^3..10^6 | 100 | 1.7 KB | 1.7 KB | 0.7 KB | 2.1 KB |
| 10^4..10^6 | 1000 | 16 KB | 16 KB | 0.7 KB | 18 KB |
| 10^6 | 5×10^5 | 8 MB | 8 MB | 0.7 KB | 11 MB |

- **Change log**: each node keeps a log of its held-set changes (address held, address gone, wanted, stub); a peer record keeps how far the peer acknowledged it, per sharing point. A reconnect sends the changes since, under the opens they fall in; the other answers which it holds. O(changes on both sides since they last met), flat in n. A change at one side the peer does not hold costs one entry anyway: proportional to change, not to relevance. With no record (first contact, record dropped), the smaller side lists. Log entries the slowest record has acknowledged compact away; a record older than the compaction falls back to listing.
- Range-based reconciliation (negentropy, rateless IBLTs) saves nothing here: a peer holding part of a server's set differs from it for good, so ranges never stop differing. It helps only between near-identical replicas meeting without a record.
- The branch names stubs and wanted things in every open, every contact: O(opens × (stubs + wanted)). In the change log they are entries like any other, sent once per peer. A strong to a thing no peer covering it will share (a reference to something the node may not open) stays wanted at one entry per peer, once.

## The wanted chain
A node holding a strong to X with no record of X names X's address as wanted; a peer holding X and judging an open both hold covers it answers, naming X's record chain up to the first sharing point, on its own word. Under Tess's answer (readers may learn what a thing was minted with; the mint admin keeps no authority) this is sound:
- The chain is used only to pick which secrets to try on X's record blobs; the record is self-authenticating by tid, so a false chain costs a stub followed until the record arrives.
- The peer judges coverage, so a node with no role on X learns nothing: no open covers X for it.
- Under epochs the chain ends at the first sharing point (not "the independent thing"), and the record blob opens by the epoch it was wrapped under; worker `epochs` fixes which.

## Holders
A reader of U whose role on X comes through holder R (R holds read on X, U holds read on R) must hold R's grant to U, which is R's role entry. Main carries it under U's unit as a certificate. The branch carries nothing between units, and its two- and three-hop chain tests fail (osis-sync `stubs`).
- Carrying the grant under U's thing unit too does not work: the granter need not read U, so it cannot put it there; only a node reading both could. That is a bridge again.
- What works (model `holder_stubs`): each holder with sync or above on a thing the node holds or reaches is followed as a stub (wanted if its record is unknown), opened by the claim keys of each thing the node holds a role on, and the public's. The holder chain is found from the reached thing's roster down.
- Cost: O(distinct holders on the rosters of held things). Usually small (accounts, groups, shared across many things). A thing granted to 10^4 accounts one by one makes each reader follow 10^4 stubs. Candidate bound: follow a roster's holders only while some holder there gives a higher role than the node holds already. Not modelled.
- Gap: a chain whose first hop the node holds at sync only. A claim key derives from the holder's KEM secret, which only its readers hold, so a sync holder of R cannot open what R holds a role on. The model assumes a claim key a sync secret derives. Without one, such chains need a node reading R. With actors (dependence-proposal, Questions 1) holders are actors with KEM keys, which does not remove this: the secret is still readers' only.

## Kept units at readers
Bags (Tess's answer). A reader holds T's kept unit only while a keeper it meets names it; between readers it carries nothing a thing unit lacks. Sound, with three points:
- **One ID**: the branch names the kept unit `kdf("kept", tid)`, apart from the address, so a reader needs a second index to recognise a keeper's naming. A keeper holds T's record (its role entries), so it knows the tid: a separate ID hides nothing. Use the address with a kind byte.
- **Stamps**: on the branch a writer stamps a kept unit only if it serves a keeper. A writer that never meets a node serving one leaves its writes as deposits at the keeper, within the budget. Tess's "a commit going to every sync unit it affects is fine" allows stamping every enclosing kept unit at write time. Who stamps under epochs is worker `authority`'s question (stamps, steps).
- **Attach**: attaching a thing still costs work in its size toward keepers of the enclosing unit (issues/attach-pulls-unit-anew.md); between readers, one strong.

## Past derived epochs for a new holder
On the branch thing units carry no per-unit copies, so a holder granted X after content was written under X's derived epochs cannot open it (osis-sync `a_reader_of_a_thing_reads_what_it_is_granted`). Under epochs the grant must give the new holder the past epochs it may read (derived ones included), as X's history setting promises. For worker `epochs`.

## The branch's osis-sync failures
139 of 657, sampled by panic message, a few traced. Counts are approximate.

| class | tests | cause |
|---|---|---|
| keeper never fed: a node keeping data unread holds nothing (`keeps S unread`: None or Stub), so stores, deletes, deposits, retention, pieces fail after it | ~60 | a sync-only grantee never takes the sync secret or never gets a kept unit founded; not traced to a design flaw. Most suites test keepers through it |
| reading through holders, past derived content | ~20 | Holders; Past derived epochs |
| storms (fetch and delete loops) | 11 | not traced |
| obsolete premises: units carrying records or chains, the differential's reference walk still main's, a strong to an unshared thing holding nothing (now wanted) | ~12 | tests to rewrite or delete |
| work grows with held state: idle reconnect bytes, a head move testing every shared unit, units pulled anew, memory reads per commit | ~9 | finding by listing (Finding shared things) and per-thing derivation copied per commit |
| a removed reader still served after its removal (`opens::a_removal_*`, `an_until_passing_*`) | ~5 | ending per open and per member; security, not traced |
| other | ~20 | mixed |

## What lands where
- **On main now**: the held-model `addresses` model (with `Rule::CRED`) and the `reconcile` model. Models only: the branch's spec is written around independent things and promotion, both gone, and its code does not split into pieces that work on main.
- **Reusable from the branch, as reference**: the per-thing walk (`sync::units::Closure`, `class_of`), `osis_blob::Unit` keying, thing units without stamps or copies, wanted things in the sync set, O(k) commit cost (`may_log` per section, read's wait per (unit, body)), the header pass once per commit.
- **Redo**: opens (per sharing point), finding (change log, stubs and wanted things as entries), holder stubs, kept units (one ID, stamps by `authority`), every rule that names an independent thing or promotion (spec/sync-opens.md §4-§5, spec/sync-set.md §2, spec/sync-store.md §6 heads).
- **Recommendation: restart from main**, after the epoch design is fixed (credentials are its epochs; coverage reads its role entries). Order: the walk and thing units with wanted things; opens per sharing point with the change log; holder stubs; kept units with `authority`'s stamps. Continuing the branch means rewriting its opens, kept units and spec anyway, on top of 139 failures in exactly those paths.

## Questions for Tess
1. **Sync-level claim keys**: should a holder's sync secret derive a claim key, so a node holding R at sync can open what R holds a role on? Without it, a role through a holder held at sync only is found only by a node reading R.
2. **Holder stubs**: is O(holders on a roster) per reader acceptable as the worst case of finding a role through a holder, with the bound above?
3. **A change at one side costs one log entry at every peer sharing the open**, relevant or not (a server minting under an account tells each phone of the account). Acceptable as O(change)?
