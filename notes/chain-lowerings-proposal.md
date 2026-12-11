# Chain-anchored admin lowerings (proposal)
> Summary: Unscheduled proposal (no immediate plans to build): eliminating admin forks and double-spend by publishing admin lowerings on an existing public chain, with replaceable relayer/indexer services and no per-thing service coupling.

**Status:** Proposal only. There are no immediate plans to implement this; it is recorded in case osis later decides to trade offline admin removals for fork-free ownership transfers.

## Target requirements
This design assumes relaxing osis's current no-internet, no-chain model for admin removals specifically:
- Internet access is required to remove `admin` (of another holder or oneself) on a thing, and to confirm a transfer is final.
- A node may rely on a service to submit or query locked-in admin lowerings.
- Multiple independent services can exist, and any user can run their own.
- A thing is not coupled to a particular service.
- Running a service stays cheap: at most `min(cents per transaction, tens of dollars per day)`.
- Uses an existing public chain, not a new chain or token.

## Why opaque Merkle batching fails
The obvious cheap design—services batch lowering hashes into a Merkle tree and post only a 32-byte root on-chain—**breaks** whenever anyone can run a service and things are not tied to one service:
1. A current admin H runs its own service, grants `admin` to a second identity C off-chain, has C sign a lowering removing H, and anchors only its hash in block 90 without sharing the commit body.
2. At block 100, H transfers the thing to a new admin B (granting B and letting B lower H). B queries its own indexer, sees no prior lowering, and treats the transfer as final.
3. At block 101, H reveals C's block-90 lowering with a valid Merkle proof. Block 90 precedes block 100, voiding B's transfer.

To prevent secret pre-anchoring without locking each thing to one trusted service, **every valid admin lowering must be publicly readable on-chain and indexed by the thing**, so a reader can verify no earlier lowering exists.

## The design
Only **admin lowerings** (writes lowering a hop that gave `admin`) go on-chain. Plain content, reads, syncing, grants, and lowering non-admin roles remain offline and peer-to-peer.

### On-chain payload
One tiny, immutable, ownerless logging contract (or tagged blob/calldata format) on an existing low-fee chain (e.g. an Ethereum L2 using blob space, or Solana). Each admin lowering publishes ~200–400 bytes:
- **Thing tag:** `hash(tid)` so indexers can look up lowerings for a thing without exposing plain `tid`s to outsiders who do not already know them.
- **Lowering header and signature:** the lowered hop, new role, author signature, and the hash of the full content frontier (the bulk content frontier stays off-chain in osis).
- **Authorizing grant path:** the small chain of signed grants authorizing the lowering's author (typically 1–3 grants).
- **Kept grant IDs:** the commit IDs of the grant-class commits the lowering's frontier keeps (usually a handful of IDs, never plain content).

Why the last two fields are required:
- **Outsider spam rejection:** Anyone can post junk tagged with `hash(tid)`, so readers must distinguish real lowerings from spam without trusting anyone. With the authorizing grant path included on-chain, a reader verifies the path from the thing's mint admin and discards invalid payloads immediately.
- **No hidden co-admins:** Every thing begins with one mint admin, and an explicit lowering drops every unlisted grant resting on the lowered hop (spec/validity.md §1.4). Including the kept grant-class commit IDs on-chain lets a buyer trace every surviving admin by induction: any unlisted admin granted by a removed holder is dropped, and any surviving admin must either be still active (so the buyer lowers it too) or appear in a prior lowering's kept-grants list (so withholding its grant commit is immediately visible). Per spec/validity.md §1.4, an explicit lowering on a hop that self-removed or expired still drops unlisted grants from it, closing self-removal and `until` loopholes.
- **Re-grants after a lowering:** An off-chain grant re-adding a previously lowered holder names the on-chain lowering it follows, so the earlier lowering does not drop it.

### Canonical order
An admin lowering takes effect only once published on-chain, ordered by block height and transaction position rather than an author-chosen `ts`. Finality follows the underlying chain's finality. Offline nodes operate on their last synced chain view and converge without forks once back online.

### Services
- **Relayers (write):** Accept admin lowerings from nodes, optionally batch them into one chain transaction, and submit them. Untrusted for safety: a node checks that its lowering landed on-chain, or retries via another relayer.
- **Indexers (read):** Follow the chain, index payloads by `hash(tid)`, and answer "all lowerings for these `hash(tid)` values up to block B."
- **Trust model:** An indexer cannot forge a lowering (commits are signed) or fake inclusion (checked against chain headers/proofs). It can only lie by **omission** (hiding an earlier lowering). A node can rely on one indexer it trusts, cross-check 2–3 independent indexers (any single honest indexer exposes an omission), or run its own.
- **No per-thing coupling:** Every service reads and writes the same public chain. One party can submit via service A while another reads from service B.

### Cost
- On an Ethereum L2 (blob space or batched calldata) or Solana, ~200–400 bytes per lowering is fractions of a cent per transaction, and batching tens of thousands of lowerings per day stays in the pennies-to-dollars-per-day range.
- Bitcoin L1 and Ethereum L1 directly do not meet the cost bound under load for per-lowering data publication.

## What this removes and what it costs
**Removes:** Admin disputes and forks (notes/disputes.md, notes/forks-principle.md): trust sets, per-node sides, `choose_side`, fork exclusion rules, and per-side store readings.

**Costs and open risks:**
- **Chain coupling:** Things are decoupled from services, but coupled to the chosen chain. A long-lived system needs a migration path if that chain stalls, forks, or becomes expensive.
- **On-chain metadata:** Outsiders cannot read content or recover unknown `tid`s, but anyone who knows a thing's `tid` can observe when its admins are lowered, and keys reused across things in grant paths become linkable on-chain.
- **Mempool front-running:** Forks disappear, but simultaneous fights between co-admins still race. A hostile co-admin watching a public mempool can try to land its counter-lowering first by paying higher fees. (This does not break ownership transfers—the recipient waits for on-chain finality before paying—and private submission or first-come-first-served L2 sequencers reduce it.)
- **Indirect path checks:** Verifying an admin acting through a chain of holders (`Key -> Account -> Realm -> Thing`) requires querying the indexer for each holder thing along the path, not only the target thing.

## Why other L2 patterns do not fit these requirements
- **Payment channels (Lightning):** Rely on fungible balances (for routing), long-lived two-party channels (for amortizing chain fees), and locked collateral (to slash cheaters). None of those hold for one-off transfers of a unique thing with no locked money.
- **Blind witnesses (statechains):** Avoid a chain by having a witness countersign each transfer and delete the departing holder's share, but couple each thing to a specific witness (option E in notes/disputes.md) and trust that witness not to collude with a removed admin.
- **Equivocation bonds (fraud proofs):** Signed conflicting commits already prove equivocation without touching osis core, so an external escrow or bond could punish a cheating admin financially—but this does not prevent forks, requires locked collateral, and fails to deter a party acting with a compromised key.
