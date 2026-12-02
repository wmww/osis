# Every thing syncing on its own: a cost study
> Summary: Design study (not built): can every thing sync on its own at 50 B, 500 B or 5 KB per thing, and which per-thing costs fail at millions of things. Answer: an address of its own per thing costs tens of bytes and fixes the dependent-thing problems; keys of its own per thing are what fails at millions, through removal fan-out, not bytes at rest. Direction: split "has an address" from "has secrets of its own"; every thing gets the first, keys stay derived. Open for Tess: what a node keeping data unread may learn, and sealing to a dependent holder.

Inputs: the dependent-thing problems (issues/dependent-carriage.md; issues/public-read-through-holders.md; issues/behaviour-depends-on-own-keys.md; notes/sync-unit-scope.md), measured costs (notes/thing-cost.md). Figures are **[M]** measured there, **[C]** computed from spec/wire.md, **[E]** estimated here. Nothing below has been prototyped; the open points at the end say what would settle each.

## The finding
Today "independent" bundles four things that need not go together:
1. **An address**: a store files and syncs the thing's entries under its tid (spec/sync-store.md §2).
2. **Secrets of its own**: four role secrets per epoch, boxed to each holder; KEM keys once something seals to it (spec/crypto.md §3).
3. **Steps**: the role keys a node keeping data unread checks stamps and sync proofs against (spec/sync-store.md §3).
4. **Carriage**: its unit carries its readable closure, so other things travel under its tid (spec/sync-set.md §2).

Every dependent-thing problem comes from a dependent thing lacking (1): it has no address, so it travels only under units that happen to reach it. None comes from it lacking (2) or (3). And at millions of things the expensive parts are (2) and (3): one rotation per thing per removal, with KEM boxes, claims and a new step each. (1) is cheap: a fixed address and a few index rows.

So the question "can every thing sync on its own at 50 B / 500 B / 5 KB" splits in two:
- **An address for every thing**: about 50-100 B per thing per node [E], well within 500 B. It fixes the problems, given the conditions in Design.
- **Secrets of its own for every thing**: does not hold up at millions at any of the three sizes. At 5 KB (sealed boxes) a removal costs gigabytes and millions of KEM operations. At 500 B (symmetric boxes, below) a removal still costs a rotation, a signature share and a new step per thing. Storage is not what breaks.

## Design: an address per thing, derived keys
### Rules
- **Every thing has an address for life**: a function of its tid alone (the tid, or a hash of it). It never changes: not at promotion, not at a rotation, not because its independent changes. Its entries are filed under that address at every store, and any two nodes holding the thing sync it directly, whatever brought it to each.
- **Keys stay derived** along the record chain (spec/crypto.md §3) unless the thing needs holders its independent's chain does not give. A thing's sync, read and write roles are its independent's, so:
  - **Opens are per credential, not per thing.** A peer proves a sync secret of an independent thing I once per connection; that covers every thing whose sync role it gives (I's dependents, and things I holds sync or above on). Inside an opened credential, the two sides reconcile which addresses they hold and which entries differ (below).
  - **Stamps are per (commit, independent)**: one stamp by I's write key over the commit's blob ID and the list of addresses it touches in I's domain. A store checks it against I's head. A thing whose independent changes (promotion) is stamped by its own key from then on; the store learns this from the thing's role entries under its address.
  - **Removal from I rotates I alone.** Every dependent's next epoch derives from I's. No per-thing step, box or claim.
- **Secrets of its own** only where the holders demand them (a grant on the thing other than by the record chain). These things pay today's per-thing key cost and removal fan-out, as now; promotion changes keys only. The thing keeps its address, so promotion changes nothing anyone observes.
- **Unread keeping** (a node with sync on T, reading none of it, keeping T's readable closure as the model says): needs some sync-visible form of what that closure is. See Unread keeping: this is the real trade.

### What it fixes
Against issues/dependent-carriage.md:
- **Split units** (case 1): no units carry D, so none split. Every holder of D syncs D's address with every peer holding D. A write reaches every holder linked by any chain of nodes holding D, not by nodes reading two units.
- **The local part** (case 2): D held from a node root syncs under its address like any other.
- **Locators** (case 3): the redeemer syncs D's address; it fetches neither I's unit nor anything else.
- **A sync-only referrer** (case 4): D is kept unread under its address. Its closure: Unread keeping.
- **A dependent holder** (case 5): needs a holder's role data current. B's role entries are under B's address. The grant itself: Sealing to a dependent holder.
- **Promotion strands content** (notes/sync-unit-scope.md, problem 5): the address does not move.
- **The public's read** (issues/public-read-through-holders.md): carriage no longer reads roles. The stranger opens D's address by the public's credential of D's independent, before and after promotion alike.
- **Over-fetching** (Dependent entry brings I's whole unit): only D's address is fetched.
- **Behaviour depends on own keys**: carriage no longer depends on keys, so the carriage half of the issue goes. The mint-admin points listed there are untouched.

### Sealing to a dependent holder
A grant on C to holder B, with B dependent on I: the box is keyed with B and sealed to I's keyset (or symmetric under I's secret where the granter holds it). While B is dependent, B's readers are exactly the holders of I's secrets, so this boxes exactly B's readers. If B is promoted, I is still B's admin by the record grant, so the box gives nothing B's readers lack. If I is lowered on B, that is a departure from B that needs a rotation of C, as for any holder. No promotion is needed, so neither is an admin of B. This deletes "a thing that is to be granted a role on anything becomes independent first" (spec/permissions.md §3). To check: Carried lowerings and the stale-box rules (spec/crypto.md §4) applied through a box keyed with a holder other than its keyset's thing.

### What it deletes
- Units as carriers: what a unit carries beyond its own thing, carriers and bridges, retag, an entry per enclosing unit per commit, nesting deposits into enclosing units, Dependent entry, "T's keys open" as a carriage rule, the public's carriage clause, the local part's log. Probably most certificate copies under units too, since a holder's role entries are under its own address (to check against spec/permissions.md §4).
- Promotion as a sync event, and the admin pass that promotes a dependent holder.
- Per-unit filters, beacons and Hits: these become per credential.
- Issues, once built: dependent-carriage, public-read-through-holders, enclosing-unit-commit-cost, attach-pulls-unit-anew, sync-only-reference, the carriage half of behaviour-depends-on-own-keys. many-units-cost changes into a per-address index cost.

## Cost per thing
Per node holding the thing. "Today dep." and "today indep." are as built [M, notes/thing-cost.md]. The tiers are the minimal designs that fit each size.
- **A**: address per thing, derived keys, as above (the 50 B tier).
- **S**: A plus secrets of its own per thing, boxed symmetrically under the one holder's secret, with its own step (the 500 B tier).
- **K**: A plus secrets of its own with sealed KEM boxes, about today's independent key cost (the 5 KB tier).

| per | today dep. | today indep. | A (50 B) | S (500 B) | K (5 KB) |
|---|---|---|---|---|---|
| thing, at rest, beyond content and record | ~0 [M] | ~10-18 KB [M] | address index ~40 B; unread keepers ~40 B more per strong (edges) or per unit listing it [E] | A + boxes 4 × ~90, keyset ~150, step ~190: ~700 B [E] | A + ~5-10 KB [M-ish] |
| commit, per thing touched | an entry per unit carrying it: 177 B stored, ~260 B wire each [M] | same | 16 B address in the stamped list; a ~40 B index row while live [E] | same, plus its own stamp if its writers differ | same |
| commit, per enclosing unit | 1 entry [M] | 1 entry | none | none | none |
| connection, first contact | per unit: filter ~3.5 B, Hit ~100 B, a credential test [C] | same | per credential; ~20-30 B per shared thing in reconciliation [E] | per own-keyed thing as per unit today, unless opened by its holder's credential | same as S |
| connection, idle reconnect | flat (core/sync/tests/it/idle.rs) | flat | flat with a per-peer cursor or held set (below) | flat | flat |
| removal of a holder of its independent | 0 | one rotation: ~8 KB, 4 hybrid KEM encaps, claims, a step [M/E] | 0 | ~700 B + a step verify, at next write [E] | ~5-10 KB, 4 KEM encaps |
| attach to a container | O(size of thing) retag: 83-146 KB measured [M] | same | one strong (~20 B) and its edge | same | same |
| promotion | n/a | n/a | one rotation from derived; address unchanged | n/a | n/a |

At N = 10^6 things in one account, one removal:
- A: one rotation of the account, about 15-130 KB [M].
- S: ~0.7 GB written and synced to every holder and keeper, 10^6 step checks at each store. Batching saves signatures, not bytes.
- K: 5-10 GB and 4×10^6 hybrid encaps (~0.1 ms each [E]: ~7 CPU-minutes) at the remover; each holder decapsulates its share.

The required rotations are lazy (made before the next encrypt, spec/permissions.md §3). With things written constantly, that only spreads the same total over the next round of writes. Matrix shows the same shape: a Megolm session is per room and rotates when membership changes, so leaving costs O(rooms). MLS (RFC 9420) makes removal O(log members) inside one group, but gives nothing across groups. Derivation is the only known way to make "one key domain, many things" cost O(1) per removal.

## Non-storage costs at millions
Ordered by how badly each fails if built per thing:
1. **Removal fan-out** (above): O(things with secrets of their own) rotations, KEM work, claims (at least 2.5 KB per encryption even with no holder [M]) and steps. Fixed only by keeping secrets shared: derived.
2. **Opens per unit**: today a filter entry, a beacon, a Hit and a credential test per shared unit at first contact and at each credential change; filters are capped (2^22 entries per record, spec/sync-opens.md §5). With 10^6 addresses that is ~100 MB of Hits per first contact [E]. Must be per credential: the number of independent things a node has roles through, which this use case keeps small.
3. **Stamps and entries per thing**: a stamp per (commit, address) would be 10^3 signatures for a commit touching 10^3 things. One stamp per (commit, independent) over the address list costs 16 B per thing touched.
4. **Reconciling held sets**: nodes hold different subsets of a domain (their closures differ). Known techniques make it cost the difference, not the set:
   - range-based set reconciliation (Meyer, SRDS 2023; negentropy; Willow's sync): O(d log n);
   - rateless IBLTs (Yang et al., SIGCOMM 2024): ~1.35 d cells;
   - Merkle search trees (Auvolat & Taïani, SRDS 2019).

   Automerge's Beelay reconciles a collection of documents with RIBLT, then syncs each document that differs: the same two stages.

   The catch is lasting differences: a phone holding 10^3 of a server's 10^6 things shows 999,000 differences on every compare. The way out is per-peer state: today's node-log cursor plus the peer's held set, compressed over address order (near zero bits when a peer holds all or none of a domain, ~1-2 B per thing at worst [E]). Or the smaller side lists its set each time (O(min) per reconnect). First contact is O(shared things) either way.
5. **Steps at stores**: per own-keyed thing, a step per sync rotation. With derived keys, one per independent.
6. **Unread keeping**: the cost depends on the form chosen (below).
7. **What a store learns**: privacy, not cost (below).

Inherent and acceptable: release and GC are O(things released); a first sync is O(shared entries); a commit touching k things lists k addresses.

## Unread keeping
The model has a node with sync on T keep T with the part of T's closure that T reads. It cannot read strongs, so something sync-visible must say which addresses that is. Three forms:
- **U1, bags**: as today, readers log every entry of T's readable closure under T's address, but only for unread keepers. Correctness no longer depends on it: every reader of T holds T's whole readable closure by address, so every reader is a bridge, and a missing bag entry only delays a backup. It keeps today's per-commit-per-enclosing-unit entry and O(size) attach. Most private: the keeper sees blobs, not things.
- **U2, membership lists**: readers of T log the addresses in T's readable closure, one small entry per change. O(1) per strong change. It leaks the address set and per-thing activity. Lists nest, so cost sums closure sizes over the things that have lists. Fine if only independent things have lists, but then a dependent entered kept unread (case 4) brings itself alone, not its closure, which the model does not allow. Quadratic if every thing has a list (a chain of 10^6 things: ~5×10^11 rows).
- **U3, edges**: each strong is mirrored as a sync-visible (referrer address → target address) item, written in the same commit and stamped with it. Keepers walk the edges, judging "T's keys open X" from role entries they already read (spec/sync.md §3: role entries open under sync secrets). One walk rule for readers and keepers, linear in strongs (~20 B wire, ~40 B stored per strong [E]), and case 4 works. Leaks the strong graph among addresses. A writer giving false edges misleads keepers only: bounded like any malicious writer. Close to "handles in the clear", which Tess turned down for the rejected unit (notes/sync-unit-scope.md). The difference: what made handles fail there is gone here, since every thing has an address.

**Privacy delta**, for a node keeping data unread, against today (spec/sync-store.md §2):
- Today it sees blobs, sizes, timing, and overlaps with other units it keeps. Overlaps already show which independent thing sits inside which (notes/sync-unit-scope.md).
- With addresses it also sees how many things a closure holds, which commits touch which things, and per-thing activity; with U3, the strong graph. Tids stay unread if the address is a hash of the tid.
- Probing by anyone who knows a tid is gated: a store answers an address only on an opened credential covering it.
- The promise to trade is spec/sync-store.md §2's "the tids of what its sync unit holds stay unread", widened to the structure. issues/sync-units-linked-at-rest.md already gives up linking units by writer.

## Open
For Tess:
1. **What may a node keeping data unread learn?** If per-thing structure (count, co-touching commits, per-thing activity) is acceptable: A with U3 if the strong graph is too, else U2 with lists on independent things only, and a weaker rule for a dependent entered kept unread. If not: A with U1, which keeps today's per-enclosing-unit cost only toward unread keepers.
2. **Sealing to a dependent holder through its independent**, as above, in place of promoting the holder first. It keeps the grant a granter-only act and deletes a promotion rule.

To settle by work:
- U3 against the spec's kept-unread rules: can a keeper judge "T's keys open X" from role entries alone for every chain (notes/sync-unit-scope.md, problem 3, was the failure of the rejected unit's version)?
- A small simulation of reconciliation over overlapping closures (held-set sizes 10^3 to 10^6, churn, lasting differences): bytes and round trips per reconnect, with and without per-peer held sets.
- Stamps over address lists: how a store checks an address belongs to the stamping domain before it holds the thing's record, and what a malicious writer of I can file under addresses of another domain.
- The per-address index at a store, measured once a prototype exists: the 40 B figures are estimates.
