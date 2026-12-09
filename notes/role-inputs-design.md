# Role inputs: key judgements read the state, not bodies
> Summary: Design (not built) for issues/role-inputs-in-bodies.md: every key and certificate judgement reads the `keys.0` and `secrets.0` state (as held valid bodies and snapshots join it) or the role commit's header, never a role-class body as such; where the state cannot show an input, the judgement fails closed (the epoch is not usable, so a node that may rotate rotates). Then live role-class bodies drop under covers like content and storage follows the state. Inputs, representation, properties checked, build pieces, deletions, open questions.

**Principle:** a key judgement reads the role-class state and role commit headers alone; an input the state does not show makes the epoch unusable, never usable.

Builds on today's spec/keys.md (carve-outs 14 and 15 are not being built: left-out records and Stale by boxes stay). Fits notes/verdicts-design.md: each judgement below is a function of stamped containers (the aspect states, the commits index, headers); the one body read left (taken in for keys) is a reason in the drop table.

## 1. What reads role-class bodies today
| Judgement or path | Reads | Where |
|---|---|---|
| Rotator departure (spec/keys.md §10) | the author of the held rotation commit of each current epoch | `departures::direct_departures` via `epoch_intro` (earliest valid held commit writing the keyset; a snapshot is none) and the header |
| Rotator's floor (§8), left-out causes (§12 Left out), Established's box clause (§9) | which commit is e's rotation commit; the boxes that commit put at e | `epoch_intro`, `Indexes::sealed`; fallbacks "the keyset's earliest held valid body" |
| Stale (§5), left out with nothing recorded (§11) | every box a held valid `secrets.0` body put at an epoch, whatever later writes did at its key | `Indexes::boxed` (fed by held bodies) |
| Taken in for keys (§12) | the keysets the boxes of the grant commit's own `secrets.0` part name | `members::write_taken` |
| Certificate epochs and the giving wrap (spec/crypto.md §4) | which epochs each role commit gives, from its held `keys.0`/`secrets.0` parts; then its wrap epoch, chosen per node | `giving_wrap_epoch`, `cert_epochs` |
| Carried copies (§12 Carried; spec/sync-judgement.md §2 Copies) | the held rotation commits' `keys.0` parts of the keysets boxes name | `per_unit::certs` |
| Holders' keysets (§5 Held keyset, Descends) | every keyset any held or dropped `keys.0` body wrote | `Indexes::keysets`, `Dropped::keysets` (kept with the header) |

Public key records, Stranded holder keys and stubs already read current key commits, snapshots included (spec/sync-judgement.md §2 Current key commits); evidence reads grant-class parts, which are never compacted. A role compaction snapshot already carries its boxed holders' claims (spec/sync-store.md §3 Claim block), so a holder away past `ROLE_KEEP` opens its boxes there by claim.

## 2. Representation
Each input, and what carries it once bodies drop.

**Rotation commit and rotator: the keyset's write in the state.**
- Change: `keys.0`'s per-role field becomes the role's current keysets, `map<epoch, keyset>`; a rotation removes the entries of the epochs it lists and puts its own (a frozen keyset is an entry). Today the field is one keyset, so a fork's other keyset is a dead write: past `ROLE_KEEP` a node keying from the snapshot never learns it, nor its rotator.
- The **rotation commit of e** is the commit whose write of e's entry the `keys.0` state holds: a delta's own commit, or a snapshot copy's commit by its stamp (the copy's dot names `Commit(id)`, and `Absorbed` gives that commit's author; spec/crdt.md §8). The **rotator** is that commit's author. One definition replaces `epoch_intro`'s "earliest valid held commit" and the fallbacks in §8 (rotator's floor) and §12 (causes: "the keyset's earliest held valid body").
- A snapshot's attribution is its writer's word. That writer is an admin (role-class snapshots need admin, spec/validity.md §2.6), already trusted with the key state: it could box the departed party outright.
- **Fails closed**: a current epoch whose entry the `keys.0` state holds removed (a keyed tombstone at e: a rotation not superseding e here removed it, e.g. one another side applies) has an **unknown rotator**, which counts as a rotator departure: e is blocked until a rotation supersedes it. Absence alone (an entry not yet arrived) is not removal, so arrival order rotates nothing.
- Cost: a keyed tombstone per superseded keyset in the state (about 50 B per rotation per role), the same class as `secrets.0`'s box tombstones; a growth row.

**Stale: the boxes the `secrets.0` state holds.**
- Stale, and §11's "left out with nothing recorded", read the boxes (and reader boxes) of the `secrets.0` state, not every box a held body put.
- What the state loses: a box at a current epoch removed by a write that does not supersede the epoch here. Honest writes do that only through a rotation whose epoch waits here (another side's, or one whose names have not arrived). A grant re-writing a box re-writes it at the same keyset, or its writer would have found the box stale and rotated first.
- **Fails closed** with an existing rule: a holder still holding r with no box at e in the state and no record naming it is "left out with nothing recorded", judged as boxed at each of its held valid keysets, each a box put later (§11). Any superseded one makes e stale, so the side rotates. The fork test `forged_keyset_invalid_where_removal_arrived` must still pass this way: its box is gone from the state, so the clause fires.
- A fallen role cover (below) is caught the same way.

**Taken in for keys: the grant's part, kept while the wait lasts.**
- `write_taken` reads the boxes the grant commit puts, from its held part or as the `secrets.0` state holds them by their dots.
- The drop table gets one reason: a role-class part is not dropped while a grant write of its commit is not taken in for keys because a box of that part names a keyset not taken in. The window ends when the keyset arrives: storage follows a wait, not history.
- This closes the issue's case (a rotation leaves H out while the grant waits, then a compaction past `ROLE_KEEP`). A node that never held the part (keying from the snapshot) never saw the newer keyset named, so it seals H at the keysets it holds. That is the stated property (spec/keys.md §12: a keyset made without knowledge of a removal is sealed to until one made knowing it arrives), not a new gap.
- Rejected: a record of each dropped `secrets.0` part's named keysets kept with the header (a marker kept for good, where the body is needed only for the wait); making the grant's `secrets.0` part wait as an apply wait (its boxes would leave the state and the holder's own view would change).

**Certificate epochs: the role commit's header names its write epoch.**
- Change: a role commit's group, for each thing whose `keys.0` or `secrets.0` it writes, names a **write epoch**, a sync epoch, as a content commit's names its read epoch (spec/wire.md §4 `Group`; today role commits name none). Its author names one that every epoch it gives supersedes (the giving rule of spec/crypto.md §4), or its newest current sync epoch where it gives none. Role compaction snapshots too. No part waits on it: rotating needs no secret.
- Every node wraps such a commit under its write epoch, so the giving wrap is a fact of the commit, not each node's reading of the parts it holds. `giving_wrap_epoch`'s part reads and `GivingWrap::Lacking` go.
- A write E's **certificate epoch** is the least write epoch among held role commits writing `keys.0` or `secrets.0` on the thing whose evidence holds E, read from headers (kept for good: spec/history.md §12 Kept) and grant-class parts (never compacted). The set is a little wider than today's givers (history adds, record-only writes), which only lowers the least epoch, and every holder holds every earlier sync epoch on its side (spec/keys.md §7 Roles secrets).
- So a holder away for any time is told its end, at no cost beyond headers: issue question "is a holder away past `ROLE_KEEP` owed its end" needs no bound (spec/overview.md Convergence names none). `repro_a_removal_past_role_keep_reaches_its_holder` is the test.

**Serving.** Carried copies (§12 Carried) become: the holder's current key commits writing the keysets the boxes and records name (a compaction snapshot among them), excerpted to keys, with the `roles.0` parts of the lowerings they carry, as public key records already are. Causes are current keysets' rotation commits or grant writes, so they come the same way. Stubs serve role entries (role commits as their bodies now hold them, and role snapshots) and the public key record: nothing changes.

**Retention.** spec/history.md §3 Kept while live loses "a live role-class delta is kept for good". A role-class delta, live or replaced, is kept at least `ROLE_KEEP` (live: from its own `ts`; replaced: from its replacement, as now), then drops under any held valid covering snapshot, unless the taken-in reason above holds it. Bodies then follow the state: `growth::rotations_keep_keysets_flat` extends to `secrets.0`. The state's own growth (history boxes O(R²), box and keyset tombstones, names) stays in notes/growth.md rows 59 and 61.

## 3. Properties checked
- **No designated node**: every input is the joined state, a header or a node's own held part; any holder serves the snapshot, its claims and the headers. The one wait is the taken-in keep, judged by each node alone.
- **Convergence**: nodes holding the same commits and covers read the same state, so they judge alike. Fail-closed rules add rotations, never hide one.
- **Offline across `ROLE_KEEP`**: the holder's boxes at current epochs are in the state; the role snapshot carries its claims (spec/sync-store.md §3 Claim block), so it opens them whatever epochs it holds; epochs it missed come through the history box of an epoch it is boxed at. Where no snapshot boxes it, it is stranded and re-sealed by any holder, as today when "a rotation compacted strands it" (spec/keys.md §13).
- **The cover risk** (a role snapshot whose writer a removal not listing it removes; spec/validity.md §2.6): bodies dropped under it count as never received, and a write only it carried is lost where no node holds its body. Then:
  - a lost box at a current epoch, its holder still holding the role, is "left out with nothing recorded": the epoch is stale wherever the holder has a superseded keyset, and rotated; the holder is re-sealed;
  - a lost history entry is put again by a holder's history add;
  - a lost keyset leaves its epoch with no rotation commit: absent, not removed, so no rotator departure. Where that rotator's role ran through a keyless grant (only a dishonest rotator), its departure goes unseen until the next rotation of the role: a weaker property to state (question 3);
  - where the removal takes the writer below every role (the usual removal), its rotation supersedes every epoch the lost writes boxed at, and nothing above matters.
- **Forks**: a rotation another side applies removes, here, boxes and keyset entries at epochs it does not supersede. Fail closed: the epoch is blocked (unknown rotator, or left out with nothing recorded) and the side's first node that may rotate rotates once. Today Stale reads the removed box from the held body and rotates only where it is stale.

## 4. Build pieces, in order
0. **Model** (cheap, before piece 2): ForkGrant or a small TLA spec: a cross-side rotation removes a box and a keyset entry at an epoch current on this side. Check no leak (safety holds by fail-closed construction) and that rotations stay bounded: no ping-pong of each side listing the other's newest epoch. Also roles-model: concurrent rotations with `keys.0` as a map stay one fork, then merge.
1. **Role write epochs**: spec/wire.md §4 `Group` (a role commit names a sync write epoch per thing whose `keys.0` or `secrets.0` it writes), spec/crypto.md §4 (the giving exception wraps under the header's epoch; certificate epoch over headers), spec/sync-judgement.md §2 Readable excerpt (unchanged rule, new input). Engine: writers name it; `giving_wrap_epoch` reads the header; `cert_epochs` reads headers and evidence. Un-ignore `repro_a_removal_past_role_keep_reaches_its_holder`.
2. **Current keysets in `keys.0`**: schema/core.osis, spec/data-model.md §9, spec/keys.md §1 (rotation removes listed entries), §8, §9, §10, §12 (the one rotation-commit definition, unknown rotator), spec/wire.md §7. Engine: `epoch_intro` from the state's writes (snapshot copies by stamp and `Absorbed`); the departure reads it. Tests: a node keying from a snapshot sees a rotator departure; a removed entry at a current epoch blocks it.
3. **Stale from the state**: spec/keys.md §5 Stale, §11 Blocked, §9 Established's box clause read the `secrets.0` state. Engine: `Indexes::boxed` and `sealed` fed from the state (dots), not held bodies. Test (the issue's hand world): a rotation another side applies strips a box, a snapshot covers the putting body, a writer then encrypts: it must rotate first.
4. **Bodies drop**: spec/history.md §3 (role-class bound above), the drop table's taken-in reason, Carried from current key commits (spec/keys.md §12, spec/sync-judgement.md §2). Tests: the issue's taken-in shape (named keyset withheld, compaction past `ROLE_KEEP`, the node's rotation must not box the holder); `growth` rotations flat in `secrets.0` too. notes/growth.md rows 58 (closed), 63, the tombstone row.
5. Delete issues/role-inputs-in-bodies.md and this note's design status once built (move what stays true into notes/keys-holders.md and notes/certificates.md).

Pieces 1-3 each land alone; piece 4 needs 1-3 (else dropping loses inputs).

## 5. What goes
- spec/history.md §3: "A live role-class delta is kept for good".
- spec/keys.md §5 Stale's "reads every box a held valid `secrets.0` body puts there, its commit waiting or not, whatever later bodies write at its key"; §8's and §12's fallbacks for a rotation commit not held; §9's separate snapshot wording where the state reading covers it.
- spec/crypto.md §4: the per-node choice of a giving commit's wrap epoch.
- Engine: `Indexes::boxed`/`sealed` fed by bodies, `epoch_intro`'s earliest-held-commit rule, `giving_wrap_epoch`'s part reads and `GivingWrap::Lacking`, `cert_epochs`' giver walk over held parts, Carried's reads of rotation commits' `keys.0` parts.
- notes/growth.md row 58's live-bodies growth.
- Not in this design: `Dropped::keysets` (records of every keyset ever written, row 63). With current keysets in the state, Stale could read "below M's newest current keyset and not among them" instead of list chains, and the records could go; that also closes a gap a snapshot leaves (a box naming M's keyset two rotations back is stale only through the middle keyset's list). A follow-on.

## 6. Open questions
1. **Fork cost** (model, piece 0): each rotation another side applies that lists this side's current epoch costs this side one rotation. Bounded, or does it ping-pong?
2. **Write epoch field**: a role commit names a sync epoch where a content commit names a read epoch; one field, read by commit kind. Fine, or a separate field?
3. **Weaker property** (cover risk): a dishonest rotator's departure through a keyless grant is unseen where a fallen role cover lost its keyset, until the next rotation of the role. State it in spec/keys.md, or close it (e.g. an absent keyset at a current epoch whose rotation commit's header is held counts as an unknown rotator)?
4. **Fork rule pending Tess** (issues/forks-rotation-through-cross-side-grant.md): its Established condition reads grants and taken in for keys, both covered here; no conflict either way.
