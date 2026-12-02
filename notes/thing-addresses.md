# Every thing has an address
> Summary: The design on branch `cleat-addresses` (spec rewritten, being built): every thing syncs among its readers under an address of its own for life; keys stay derived along the record chain; opens are per independent thing; stores keep today's bags (kept units) and nothing per thing; a holder is made independent before its first grant, as on main. Why each rule has its shape, what it fixes and leaves, its costs at millions of things, and the build plan.

The spec on the branch is the rules (spec/sync.md, spec/sync-set.md, spec/sync-store.md, spec/sync-opens.md, spec/crypto.md §4 Holders, spec/permissions.md §3-§4). This note says why, and what is left.

## The split
Today "independent" bundled four things: an address (a unit under its tid), secrets of its own, steps, and carriage (its unit carrying its readable closure). Every dependent-thing problem came from a dependent thing lacking the address; the costs that fail at millions of things are the secrets and steps (one rotation per thing per removal, Cost below). So:
- **Every thing has an address**, `kdf("address", tid)`, for life: a function of the tid alone, unchanged by promotion, rotation or a change of independent. Its readers sync it under that address with every peer reading it (its **thing unit**), whatever brought the thing to each.
- **Keys stay derived** along the record chain. A thing gets secrets of its own only when granted a role on itself (a grant other than the record grant): removal fan-out stays per independent thing.
- **Nodes keeping data unread keep bags, as today** (Tess's constraint): a node with sync on T keeps T's **kept unit**: T's readable closure under one ID, stamped by T's independent's writers, exactly what today's unit of T holds (no stubs). Stores never see an address, a thing count or a commit's things. Readers hold a kept unit only while they serve a keeper of it.

## Why each rule has its shape
### Two kinds of unit
A store must see no more than today, and today it sees one bag per thing it keeps. Readers need per-thing addresses for correctness. So a unit is either a thing unit (scope: one thing; held by readers; read class or stub class) or a kept unit (scope: a thing's readable closure; held by keepers and the readers serving them). The judgement rules are stated once over a unit's scope (spec/sync-judgement.md §1); a thing unit is the case whose scope is its thing, which never needs per-unit copies (its readers open every section of its body) or stamps (only readers hold it).

### Opens per independent thing, two levels
Filters, beacons and Hits per thing fail at millions (~100 MB of Hits per first contact at 10^6 things). They become per independent thing H: a connection opens H at **sync** (H's sync proof, or claim keys, as today) or at **read** (the **read proof**, `kdf("read proof", step secret)`: the step secret is readers' alone, spec/sync-store.md §3). An open of H **covers** a thing X when H's effective role on X (through holders and record grants) is at least the open's level, as each side judges it. Inside a read open the two sides find the addresses both hold among those it covers; inside any open, the kept units both hold and the role entries of H.
- Coverage by role, not "X's independent is H": promotion of a thing between X and H leaves H covering X while H's record grant stands, so two peers that disagree on whether the promotion happened still share X. A removed record grant ends coverage (and an adminless dependent is then held by nobody, as its independent twin would be: the "M's grant gone" face goes).
- Not by the record chain alone: where T2 holds read on T1 and D is minted with T1, T2's readers hold nothing T1 covers until they hold D, so they open nothing on D's record chain and never find D (held-model `addresses`, split units). T2's open covers D by T2's role there.
- Founding: a node judges its role on a thing it reaches from role entries it does not hold yet. So the thing a held strong reaches, and its record chain up to the first independent thing above it, are stubs whatever the role (a role given there later is learned the same way), and a stub-class thing unit is shared on the judgement of the side holding the thing alone, since the other can judge coverage only from the role entries that unit brings. A stub shows role entries alone, and only under an open of a credential the asker holds.
- Read open for addresses: a sync holder must not learn which things a reader holds. A peer's declared class is its own word, so it cannot gate this; the read proof does.
- Count: one filter entry per independent thing a node holds things of: today's unit count, smaller where many dependents share an independent.

### Wanted addresses, no hints
A strong to a thing whose record a node lacks names only a tid; the node cannot know which open covers it. It lists the target's address (and kept unit ID) as **wanted** in its opens; a peer holding the target and judging the open covers it shares it, and the thing unit's record blobs bring the record chain. Rejected: a domain hint under the referrer's unit (a reader of the referrer logging a false one blocks the target where no honest reader meets the node); the target's record under the referrer's unit (gives the referrer's readers the target's dedup secret, which keys its delta hashes in shared headers: Nothing guessable).

### Kept units only toward keepers
Readers cannot know whether T has keepers: a keeper's role on T may come through holders whose rosters T's readers do not hold, and which thing it keeps (its entry point) is decided by its own strongs. So a reader holds kept unit T exactly while one of its peer records holds T as a member with a keeper (store or stub class), founded by that keeper alone: no reader holds it because another reader does (that cycles). Two readers both serving keepers of T sync it with each other, so a writer's stamps reach the keepers either meets.
- Stamps stay per (kept unit, blob) under the head write key of the unit's independent, as today. Rejected: a stamp per (commit, independent) by the author, checked by every keeper of a bag holding the commit. A keeper would follow the heads of every independent its bag reaches, and any holder of sync on T that writes some thing T reads (any public thing, which it can mint) could fill T's bag at every store without bound.
- A store never files by address, so "what a writer of I can file under another domain's addresses" does not arise: a writer of I stamps only kept units whose thing's independent is I, which the store computes from records (self-authenticating by tid) and role entries it holds, not from the stamper.

### The public reads through holders
The public's grant on I opens I's secrets to everyone, and with them every box to I: its effective role reaches through holders like any holder's (spec/permissions.md §1). So a thing minted with a public thing stays public to strangers after promotion (I still holds it by the record grant), and a locator naming any thing that covers its target keeps working.

### Promotion
Keys only. The address does not move; coverage gains the thing's own opens. A kept unit of the promoted thing moves to the thing's own path (its head was its old independent's), stamps taken staying valid: the one sync consequence, met only by keepers of that thing.

## What it fixes
- Every case of issues/dependent-carriage.md: split units, the local part, locators, a sync-only referrer (kept unread as its own kept unit). Not a dependent holder: a holder is still made independent before its first grant (below).
- issues/public-read-through-holders.md; issues/sync-only-reference.md; the differential class "a dependent no reader of its unit can bridge" (no bridges).
- Behaviour faces: a weak to D (weaks bring no stub at all, as the model says), M's grant gone (coverage needs the role), the stub by the record (no stubs carried).
- Cost: Dependent entry over-fetching, attach and per-enclosing-unit entries between readers (issues/attach-pulls-unit-anew.md and issues/enclosing-unit-commit-cost.md shrink to keepers' kept units).

## What is left
- **A grant to a dependent holder** still promotes it first, needing an admin of it (issues/dependent-things.md). Sealing to it through its independent's keysets was built and dropped: its promotion would re-seal everything it holds (issues/dependent-things.md, Sealing through the independent).
- **Promotion needs an admin**: a may-grant writer is refused a grant on a dependent thing; a due promotion waits on an admin (issues/behaviour-depends-on-own-keys.md, issues/own-secrets-waits.md).
- **Grants without history through the mint admin** (issues/history-less-grant.md).
- **`Osis::keys`** answers differently; delete keys up the record chain; chain depth; the record naming the mint admin for good.
- **Keepers**: a kept unit gets stamped entries only through a writer of its independent that meets some keeper of it (or a reader that met one); before that, readers' entries go as deposits within the budget. Today readers relayed writers' stamps among themselves whatever the keepers.

## What each party learns
- **A node keeping data unread**: as today, a bag per kept thing (blobs, sizes, timing, overlaps between its kept units). New: the kept unit of a dependent thing, which today could not be kept at all, shows that thing's record chain (as a kept independent's record shows today). Unit IDs replace tids on the wire, so a peer no longer sees a kept thing's tid unless it knows it.
- **A reader of H**: inside a read open, which of H's covered things the peer holds (the smaller side lists its set) and which addresses it wants. Today it learned which units the peer synced.

## Cost per thing
Per node holding the thing [E: estimated; M: measured, notes/thing-cost.md]. "Today" is as built.

| per | today dep. | today indep. | addresses (built here) |
|---|---|---|---|
| thing, at rest, beyond content and record | ~0 [M] | ~10-18 KB [M] | address index ~40 B at readers; at keepers as today [E] |
| commit, per thing touched | an entry per unit carrying it: 177 B stored, ~260 B wire [M] | same | a ~40 B index row per address [E] |
| commit, per enclosing unit | 1 entry [M] | 1 entry | only per kept unit with a keeper met |
| connection, first contact | per unit: filter ~3.5 B, Hit ~100 B [C] | same | per independent thing; then ~16 B per address the smaller side holds [E] |
| connection, idle reconnect | flat | flat | flat: record digest per open |
| removal of a holder of its independent | 0 | one rotation ~8 KB, 4 KEM encaps [M/E] | 0 (derived) |
| attach to a container | O(size) retag: 83-146 KB [M] | same | between readers: one strong; toward keepers of the container: as today |
| grant to it as a holder | promotion first | none | promotion first |

At N = 10^6 dependents of one account, a removal costs one rotation of the account (15-130 KB [M]); secrets per thing would cost 0.7-10 GB and up to 4×10^6 KEM encaps (rejected for that reason: derivation is the only known way to make one key domain over many things cost O(1) per removal; Megolm, MLS and Beelay give nothing across groups).

Non-storage costs at millions, in order: removal fan-out (fixed by derivation); opens per unit (fixed: per independent); stamps per thing (none: thing units carry none); reconciling held sets (below); steps (one per independent); what a store learns (unchanged).

**Reconciliation**: first contact is O(shared things) anyway. With a record, a digest per open says whether the shared address set changed; on a difference the side holding fewer covered addresses lists them and the other answers which it holds: O(min) per reconnect, not O(difference), but never O(max). A phone holding 10^3 of a server's 10^6 things lists 10^3. Range-based reconciliation (negentropy) or rateless IBLTs would make a changed reconnect O(difference); not needed for correctness.

## Build plan (phase 2)
Pieces in order. Built so far:
- **Wire** (piece 1, done): `osis_blob::{Unit, UnitId, UnitKind}`; every message names units by ID; Hit/Shared carry a level; Digest and Members per open; `Units` (52); read proof kdf (`osis_crypto::kdf::read_proof`, unused yet). Locator's covering thing not done.
- **osis-sync on the new wire** (bridge to pieces 2-4): units stay keyed by their thing's tid inside sync; every built unit is an independent thing's unit carrying its readable closure, so it goes on the wire as that thing's kept unit ID (`types::unit_id`); `Store::unit_of` maps a synced unit's ID back, an unknown ID answering as a unit not held. An open of H is at sync only and covers H's unit alone; each side names it in `Units` at its opening and it is shared once the peer named it with its class (`Opens::opened`, `units`, `found`). Not built: the spec's "side syncing fewer lists" (each side names its one unit at its opening instead), per-open units' digests acted on, wanted, read opens. Engine untouched. Open failures: `first::a_first_sync_of_n_units_takes_the_same_round_trips` (each opening adds a `Units` push per side: 4 deliveries per unit where the test allows 2; goes once an open covers many units), `growth::a_lowered_writers_invalid_writes_leave_nothing_and_return_on_regrant` (one `M/` row more, one `X/` fewer at 10n; not diagnosed), and `deposits::stamps_under_a_step_that_stopped_counting_are_charged_at_a_store` (as on main, issues/store-stamp-revert-uncharged.md).
- **Model** (held-model `addresses`, `Rule::FIX`): the walk, opens with coverage by role, wanted, stubs of reached things, kept units toward keepers and release, against an oracle; hand worlds per dependent-carriage case; 2000 random histories agree. It is the walk's reference for piece 2 and the sync differential's oracle once `closure::entry` goes (with the engine walk it models).
- Next: piece 2 (walk) with thing units as a second key kind in sync (`Unit` in place of `Tid` as the unit key in core/sync and the engine facade's `s: &Tid` unit parameters), then read-level opens and coverage by role (piece 4), which replace "an open covers H's unit alone".
1. **Wire** (core/proto): unit ID (32 bytes) in place of the unit tid in every message; Step keeps the independent's tid; Hit/Shared per (independent, level); read proof; Open membership messages (units, wanted, digest per open); locator's covering thing.
2. **Walk** (core/engine sync/units.rs, held-model closure): node closure by the node's role (read: thing unit, walk on; sync: kept unit, stop); derivation-chain and chain-holder stubs as stub-class thing units; delete sync units as carriers, stubs carried, Carriers, bridges, Dependent entry, the local part's log, NotCarried's sync-unit form. held-model: replace `closure/entry.rs` and `spec_closure` with the new walk; differential-classes re-derived.
3. **Units and judgement** (core/sync read/, store/, engine per_unit/): thing units (scope one thing; no stamps, deposits or Deletes); kept units (today's unit rules, scope the kept thing's readable closure, held at a reader only while a record holds it with a keeper); retag only in kept units; per-unit copies only in kept units; kept unit of a dependent (head = its independent's; path moves at promotion).
4. **Opens** (core/sync opens, streams): filters per independent; read and sync levels; coverage; reconciliation per open with the record digest; wanted; joins per unit with one stream per peer.
5. **Tests**: delete `core/engine/tests/it/carriers.rs`, the bridge, retag-between-readers, Dependent entry and local-part cases in `core/sync/tests/it/holding.rs`, `read.rs`, `streams.rs`, `store.rs`, `growth.rs`; rewrite `public.rs` (strangers read a promoted dependent), `links.rs` (locator to a dependent), `keep.rs` (keeping a dependent unread); new: two readers of D from different referrers converge; sync-only referrer keeps D's closure; a sim of reconciliation at 10^3-10^5 held things.
6. **Notes and issues**: rewrite notes/stubs.md, notes/sync.md, notes/certificates.md, notes/sync-test-harness.md, notes/client-port.md and notes/tags.md to the built design; recheck issues/node-root-independent.md, issues/told-sync-grantee-never-reaches.md (the sync-only cut is gone), issues/differential-classes.md, issues/many-units-cost.md; delete dependent-carriage, public-read-through-holders, sync-only-reference once their tests pass. `tools/policy.py` lists every code comment and test anchor citing a removed spec rule (stray anchors): each goes with its code.
7. **Measure at the end** (debug counts, notes/principles.md): bytes and work per commit touching k things with and without a keeper; first contact and changed reconnect bytes at 10^3/10^5 held things (smaller side 10^3); removal cost at 10^5 dependents; the address index bytes per thing at a reader (the 40 B estimates); notes/thing-cost.md rows redone.
