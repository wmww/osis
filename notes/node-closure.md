# The node closure (engine)
> Summary: How the engine holds spec/sync-set.md §1-§2: the node thing, the closure as one spanning tree, how a grant is learned, the minting rule, work counts.

Spec: spec/sync-set.md. Checked against its own walk afresh (engine `closure::`). Code: core/engine/src/sync/units.rs (module doc: the structure and its costs), flows/node.rs, sync/set.rs, retention/release.rs, apply/carriers.rs (module doc: the carrier invariant). Deposits and Stranded: notes/sync-deposits.md.

**Principle:** a node holds exactly what its node thing reaches by strongs, sync unit by sync unit; the structure is kept by edits, each costing what it changed.

## Design rules
- **A strong grants nothing.** It says the target belongs to this closure; anyone knowing a tid may write one. Permission is a separate act by someone who may grant, and removing a reference removes nothing.
- **A thing goes when its last reference goes** (spec/sync-set.md §3). That is the intended result, never a risk to design around: nothing is kept because a release might be a mistake.
- **Core holds only what cannot be built correctly on top of it.** Home (the account, a schema-level realm: notes/realms.md), which offers to act on, contact lists and "what is on my other nodes" are built above it.
- **Lean on osis for storing data.** Node and account state are ordinary things and aspects. No aspect is exempt from sync; what is local is local by where it sits.
- **A weak keeps nothing.** What a node keeps outside its closure is only what held things need (spec/history.md §12 What a held thing needs). A contact is a strong to its profile.
- **Nothing grows only.** No set of everything ever seen or granted. Every stored row has an owner (Storage owners, below).

Why a sync unit stops where its root has no read access: a closure granted read on a large thing carries just what it references of it, so one row of a table syncs without the table and without keys per cell (no unit is synced whole). So A, admin of T, references T; R, a reader of A, adds a strong to T from its thing B; A's strong goes: B never carried T (R reads T, B does not), so T is gone for both, unless A's admins shared T with R or with B (sync `holding::a_strong_grants_nothing_and_its_removal_removes_nothing`).

In a fork the sides differ on what is valid, and so on what belongs.

Kept, each following from a rule above (don't simplify them away): release's one wait (an own self-removal); the retained copy (an option keeping its property); fetching again at a new strong (rare-path brute force).

## Storage owners
Tess: every stored row is attributable to what the node holds, and releasing everything drops storage to the node's own things. A row lives exactly while its last owner does and goes in the transaction that owner goes; nothing waits for a release's writes to be held elsewhere (spec/sync-set.md §3). Owners:
- **Whole things**: the node closure. Such a thing keeps all it holds: content, role-class aspects, secrets, derived rows; a thing outside it is kept only while a held thing needs it (`retention/needed.rs`).
- **Store entries** of each unit in the sync set (or leaving it), limited by the required-set judgement (spec/sync-judgement.md §3): unit bodies, lasting headers, certificate copies, deposits. Engine data taken from an entry about no whole thing is owned by the entries carrying it.
- **Peer records**: what a connection proved, owned by the record, the record by its members (the units both share), bounded by `RECORD_BUDGET`.
- **The node's identity rows** (`seed`, `hlc`, `u/`, `d/`), held unconditionally.
- **Derived rows, stored or in memory, by what they derive from**, followed as it moves, never swept: a stranded report's `S/` row by its S being read (`stranded`, an `Effects` per S); `Indexes::untaken` by its thing's `secrets.0` state (a whole read replaces the entry; dropping an aspect observes the emptied state: `retention::forget`, `destroy`); a timed-loss `T/` by its thing's secrets (`sync::held::forget_thing`, every way they go); a fork's side (`sides`) by its removal commit (`Core::take_meta`; the record goes once none is left).
- A retained copy is no closure member: it stays, whatever strongs go, while a holder it retains through does, until its user erases it (spec/keys.md §16 Retain; `Engine::forget_lost(LostScope::Kept)`).

Links between owners are counts over acyclic structure (entry → blob `X/`; blob → commit `bp/`, `cb/`; commit → thing; thing or commit → derived rows keyed owner-first), so no walk beyond the closure is needed. Releasing everything also leaves, each bounded: a link's unit while redeemed, role changes under a former grantee's unit for `ROLE_KEEP`, tombstones for `TOMBSTONE_LIFETIME`. Until they go, a declined or removed grant's unit stays read at the grantee (stranded), so work per operation must not walk them (issues/many-units-cost.md). Checked by osis-sync `growth::` (storage after releasing equals a fresh node's).

## Roots
- The node thing N, the walk's start: minted at the first start (`flows::node::first_start`), holding the node's strongs. Its writes beside another thing's go in a commit of their own (`engine::write::commit_in`), so no reader of a shared thing sees N's header group; no thing holds a role on N, so other nodes follow it as a stub (its role entries) and its strongs reach no other node (osis-sync `holding::a_node_things_strongs_reach_no_other_node`). Minting an account (osis-account) adds N's strong to the account A.
- **The walk** (`units::given_by`, `class_of`): one vertex per thing reached by a strong of a thing held read (`Kind::Reach`) or followed as a stub (`Kind::Stub`); a reached thing's class is the node's role there with the secret it gives (`Class`: read, kept in a blind store, stub). Every vertex gives, by its own thing, its mint admin's stub unless the thing is a sharing point (`chain_stub`, `Core::sharing_point`), so stubs chain up the record chain to the first sharing point, and its roster's holders (`holder_stubs`). Own things are followed as stubs like any holder. No contexts, local part, Dependent entry or carriage: a thing is held by its own role, whatever brought it.

## The structure (`Closure`: an index, built again by an open)
The vertices and out-lists are units.rs's module doc and `given_by`; the rule is spec/sync-set.md §2. Beside it:
- A unit's scope (`Engine::scope`): its thing for a thing unit, its thing's readable closure (`Engine::sync_unit`, a memo walk) for a kept unit; a commit's bodies go under the thing units of the things it touches (`sync::bodies::body_things`).
- Followed per grant by an `Effects` key; strong rows appearing or going come from the reference index (`refs::note` → `Closure::note_row`), since store table reads stamp a whole table. A row is judged in the contexts its source was held in as the rows were taken: a vertex held after was walked whole by the growth holding it.
- Two trees over the same out-lists (`Tree`): the node closure's and the sync set's (`Closure::synced`), where a grant on a thing sourced elsewhere (`cut`, spec/sync-set.md §4, set by `Engine::set_sourced`, kept by a reload) leads nowhere; it follows `moved` grants at each settle's end. `in_sync_things`/`things_entered` read it per thing and by feed; `sync_things` is the whole, for listings.
- A thing out of the node closure at a settle's end is noted in `left` with every context it left that transaction, until `released` (notes/sync-leave.md).
- Work counts: removing a non-tree referrer, a tree grant with referrers outside, or one with an alternative path of any depth costs the same at both sizes; releasing a subtree of n costs 3n; with A sourced elsewhere, a thing entering or leaving is constant, moving A away constant in the closure's size and linear in what is below A.
- Checked: `units::check_whole` (`Engine::check_closure`, inside `check_index`; the closure tests run it after every edit). It shares `given_by`, so `given_by`'s own rules need behaviour tests (`not_held`, stubs).

## The node's role
spec/sync-set.md §2 The node's role. Checked by engine `closure::` hand worlds.
- `rotation::node_role` (`Engine::role_on`, which reads read where a write is refused for want of an epoch the node may not rotate to make, `write::write_refused`; `why_role`'s first line): the role a write is checked by (the commit checks its author's `Core::role_now` at its `ts`, as a judgement of any other party does): the best effective role the node thing and the public hold by the thing's grants as the node holds them, where those grants count (`rotation::lost::grants_count`: the node syncs the thing or holds its stub), keyless grants counting (spec/keys.md §2 Key access), and a held link key's at most read (spec/links.md §1 Bearer use: the node writes nothing as L). Where the node does not hold the thing for reading by keys it writes nothing there (spec/sync-set.md §2 Writing), so it reports `rotation::role_here`'s role. `role_here` is the best role its own things (the node thing, a link key it redeems by) and the public hold by paths with key access only (spec/keys.md §2 Holds): what the node holds secrets of, reads and keeps (the closure, lost access); never a write's check.
- A role that grew opens the boxes kept out for want of it (`flows::retake`): after every re-judge and as an opener is taken up. The closure reads the role and the role reads the closure, so `units::settle` loops with `retake` until no box is due.
- Lost access keeps what that same role reads (`retention::forget::read_path`). An ended grant's holder (`lost::was_ours`, read by `loss_seen`) is an own thing or one an own thing reads by the held grants, read without `grants_count`: once the grant naming a holder ended nothing finds it from below, its own secrets go, and a rule asking whether it still counts would never see the loss.
- Load order: `apply::load` derives which things are actors (`keys::refresh_actor`) and each held keyset's state (`keys::refresh_keys_state`) before any box opens, since a holder shown to be no actor holds nothing for keys; opened first, a rebuild would hold secrets the live index does not (`Engine::checked_index` fails on it).
- A role read moves with the grant writes on the things on its way (`Timelines`' `Held(thing)` stamp, `osis_perm::Changed::held`), never with its author's other commits.
- Core tells a grantee nothing: a holder thing granted a role by another party's admin learns of it only by being told or by what it already syncs (the grant stands on its target either way).

## Learning a grant
- **By syncing the target**: a grant is the target's own data.
- **Before the target syncs, by being told**: a locator, by hand or written into a thing the grantee reads (notes/keys-holders.md); optional, a grant nobody is told of is a valid state.
- **Openers**: a holder that can open more (`flows::take_up_opener`, `reopen_from`) opens the boxes keyed to it and, in turn, to what they give; boxes the node's roles kept out are taken where the roles now give them (`flows::retake`).
- **S's thing** (`Engine::unit_thing`): a unit has one thing, its own. Per-S rules read it as `read_thing`/`opening_thing` (opening, credentials, bodies joined by `join_body`, lists, records), `body_thing` (sealing, logging, promotion); rules reading its keys at its head use `read_head` (an established head, `UnitHead::established`).

## Writing and making a thing
- **A node writes only what it holds** (spec/sync-set.md §2 Writing): `Core::wrote_on`, `units::check_written` after the settle, `Error::NotHeld` (osis `Invalid`). Checked as written, so holding and writing in one transaction, or a write that releases its thing, passes. Without it a node could write a thing it was granted but never held and read its own write there for good, out of every closure, never released.
- Owed writes follow it: an owed addendum is decided only on a thing the node closure holds (`flows::addenda::decide`). Without it an owed addendum on an unheld thing would fail every ingest transaction.
- Making the next thing costs what it changed: no per-thing or per-unit memo reads a whole unit, a whole permission component (`Timelines::on`/`role`, `Core::bound_to_horizon`), a whole store table, or every unit's body of a commit (`Engine::sync_body`; `Live::may_log` tries S's own entries first). Certificate records are followed per record (`CertRecords`, `Engine::cert_carriers`), and a new leaf's record judges no component's key access. What a thing costs: notes/thing-cost.md. Things an app keeps account-wide and dependent are minted with the account as admin.
- A peer handed a thing's role commits by `LocalPeer::deliver` alone, tells held (`hold_tells`), neither syncs the thing nor holds an offer, and counts nothing.
- Test peers enter as real nodes do: a grant tells nobody, so fixtures reach it by a reference (`LocalPeer::refer`, `grant_through`) or a redeemed locator, and `LocalPeer::hold` writes a strong from the receiving node thing, so a peer keeps another's thing only held, opened and needed. An observer is given its access before what it reads, since content a node cannot yet open goes at the next need-judgement.

## Not carried
The write path's warning reads the strongs the write's ops name (`osis_engine::strongs_in`, `Engine::not_held_among`): O(the write). `Engine::not_held` lists the whole node closure's, O(its strongs).

## Fetched again
- At a new read-unit grant to a thing the node did not hold when the transaction began (`units::refetch`, its doc gives the conditions): the commits minting the thing lose their own tombstones and the thing's own units are pulled anew from every source through the ciphertext door (`Cipher::refetch`: the sync store's `N/` mark), so a thing released and reached again, or a creation opened before its strong, is fetched. A thing re-entering is pulled from the start anyway.
- The exception: a thing a minting of arrived in the pass in flight, nothing of it forgotten since (`Core::brought`, emptied at each pass end; a thing leaves it in the steps content leaves by, `Core::unreceived_on`, a pending copy leaving the store at two chokepoints, policy `pending_removals`), pulls nothing anew, so a thing another node mints pulls nothing anew at a reader whichever came first. Content outside the node closure counts as never received only once the passes in flight as it came or its thing's minting arrived end (`carriers::pend_over`), so a thing with no minting held when the pass began has had nothing dropped. Rejected: a durable per-thing mark of something forgotten (new state; the pass bound is the reason itself). In memory: an open starts it empty, so a strong then pulls anew.
- Forgetting as never received (`apply::unindex_unreceived`, `retention::forget::unreceive`) ends the node's own tombstones of the commit's blobs: a forgotten body leaves nothing keeping it out.
- Cost: a pull anew lists the unit's units whole at each source, once per such new grant, also where nothing comes of it (a strong to a gone thing). Rare-path brute force by intent; if it shows in counts, narrow the trigger.

## Pending carriers (spec/commits.md §4 Pending storage)
The invariant, who adds and who removes, and the bound: carriers.rs's module doc. One persisted set per pending commit (`Indexes::carriers`, rows `pc/`), settled at the end of every durable transaction after the closure and before the needs loop.
- Paths adding nothing: `ingest_valid(_, None)`, so what they leave pending goes in their transaction. A memory commit's copy is the memory lane's.
- **Handed again** (`apply::rearrival`, arrival paths only): a copy that brings nothing (each part held, or byte for byte the stored pending copy under its signatures, its pend verdict where its last examination left it) returns what an examination would at a lookup's cost; its carrier is still noted. Bytes decide, not the part's header hash: a pending commit may await the record its dedup secret comes from, and a differing part (forged, or true after junk) is judged (`with_pending`). Parked copies and memory commits take the full path. A re-arrival is never a retry: every ground change moves the pend verdict of what it frees (`apply::pend`), so a copy whose verdict moved (a `ts` come within reach before a tick) takes the full path.
- **Restart**: rows reload (`carriers::load`); a fire or report carrier goes in the transaction its fire or holder goes; an entry gone while down is released by sync's start sweep.

What a node holds of a part on thing T, by what it holds of T (each row the same in every arrival order, `closure::every_order_of_a_commit_its_record_and_its_minting_ends_alike`):

| T | certificate part (record, role-class, secrets) | content part | header of a commit missing a part on T |
| --- | --- | --- | --- |
| held whole (closure, leaving, retained copy) | applies | applies | kept, part fetched |
| outside, minting commit held | applies; kept while needed | waits, carried by nothing; never received at the pass end (`apply::carriers`, `Carried::Outside`) | kept while a part on a thing in the closure is missing, else goes with T |
| outside, minting commit not held (record from a record blob or fire, or none) | applies once the record is known | waits while carried, rooting T | kept while carried |

A commit whose every held part is unjudgeable pends whole (spec/commits.md §4 Unjudgeable; `Exam::Awaits`): its header counts nowhere (removal lists, receipt) until its thing enters or its record comes. Applying the header alone would count a commit on aspects of things nothing here judges.
