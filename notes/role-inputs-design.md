# Role inputs: key judgements read the state, not bodies
> Summary: Design (pieces 0-3 built: the model, role write epochs, current keysets in `keys.0`, Stale from the state) for issues/role-inputs-in-bodies.md: every key and certificate judgement reads the `keys.0` and `secrets.0` state (as held valid bodies and snapshots join it) or the role commit's header, never a role-class body as such; where the state cannot show an input, the judgement fails closed (the epoch is not usable, so a node that may rotate rotates). Then live role-class bodies drop under covers like content and storage follows the state. Inputs, representation, properties checked, build pieces, deletions, answers.

**Principle:** a key judgement reads the role-class state and role commit headers alone; an input the state does not show makes the epoch unusable, never usable.

Builds on today's spec/keys.md (carve-outs 14 and 15 are not being built: left-out records and Stale by boxes stay). Fits notes/verdicts-design.md: each judgement below is a function of stamped containers (the aspect states, the commits index, headers); the one body read left (taken in for keys) is a reason in the drop table.

## 1. What reads role-class bodies today
| Judgement or path | Reads | Where |
|---|---|---|
| Rotator departure (spec/keys.md §10) | the author of the held rotation commit of each current epoch | `departures::direct_departures` via `epoch_intro` (earliest valid held commit writing the keyset; a snapshot is none) and the header |
| Rotator's floor (§8), left-out causes (§12 Left out), Established's box clause (§9) | which commit is e's rotation commit; the boxes that commit put at e | `epoch_intro`, `Indexes::sealed`; fallbacks "the keyset's earliest held valid body" |
| Stale (§5), left out with nothing recorded (§11) | built: the boxes of the `secrets.0` state | `Indexes::boxed` (from the state) |
| Taken in for keys (§12) | the keysets the boxes of the grant commit's own `secrets.0` part name | `members::write_taken` |
| Certificate epochs and the giving wrap (spec/crypto.md §4) | built: the role commit's header | `Engine::role_commit_epoch`, `cert_epochs` |
| Carried copies (§12 Carried; spec/sync-judgement.md §2 Copies) | the held rotation commits' `keys.0` parts of the keysets boxes name | `per_unit::certs` |
| Holders' keysets (§5 Held keyset, Descends) | every keyset any held or dropped `keys.0` body wrote | `Indexes::keysets`, `Dropped::keysets` (kept with the header) |

Public key records, Stranded holder keys and stubs already read current key commits, snapshots included (spec/sync-judgement.md §2 Current key commits); evidence reads grant-class parts, which are never compacted. A role compaction snapshot already carries its boxed holders' claims (spec/sync-store.md §3 Claim block), so a holder away past `ROLE_KEEP` opens its boxes there by claim.

## 2. Representation
Each input, and what carries it once bodies drop.

**Rotation commit and rotator: the keyset's write in the state.**
- Change: `keys.0`'s per-role field becomes the role's current keysets, `map<epoch, keyset>`; a rotation removes the entries of the epochs it lists and puts its own (a frozen keyset is an entry). Today the field is one keyset, so a fork's other keyset is a dead write: past `ROLE_KEEP` a node keying from the snapshot never learns it, nor its rotator.
- The **rotation commit of e** is the commit that wrote e's record in the `keys.0` state, live or removed: a role-class removal keeps the record as a tombstone `(dot, e, R)` (spec/crdt.md §5.6), and its dot's source is `Commit(id)`, so a rotation removing e (or a snapshot carrying the removal) loses e's keyset but not who wrote it. `Absorbed` gives a snapshot copy's author (spec/crdt.md §8). The **rotator** is that commit's author. One definition replaces `epoch_intro`'s "earliest valid held commit" and the fallbacks in §8 (rotator's floor) and §12 (causes: "the keyset's earliest held valid body").
- A snapshot's attribution is its writer's word. That writer is an admin (role-class snapshots need admin, spec/validity.md §2.6), already trusted with the key state: it could box the departed party outright.
- **Established reads the record**: e is established only where the `keys.0` state holds e's record (spec/keys.md §9 today also takes a `secrets.0` snapshot keying e with no keyset). So every established random epoch has a known rotation commit: no "unknown rotator" exists, and a keyset lost with a fallen role cover (below) leaves its epoch waiting, not current with no rotator.
- Cost: a tombstone per superseded keyset (about 50 B per rotation per role), the class of growth row 3 (map tombstones, kept until the field is reset), as `secrets.0`'s box tombstones already are. Neither is bounded by what is current.

**Stale: the boxes the `secrets.0` state holds.**
- Stale, and §11's "left out with nothing recorded", read the boxes (and reader boxes) of the `secrets.0` state, not every box a held body put.
- What the state loses: a box at a current epoch removed by a write that does not supersede the epoch here. Honest writes do that only through a rotation whose epoch waits here (another side's, or one whose names have not arrived). A grant re-writing a box re-writes it at the same keyset, or its writer would have found the box stale and rotated first.
- **Fails closed** with an existing rule: a holder still holding r with no box at e in the state and no record naming it is "left out with nothing recorded", judged as boxed at each of its held valid keysets, each a box put later (§11). Any superseded one makes e stale, so the side rotates. The fork test `forged_keyset_invalid_where_removal_arrived` must still pass this way: its box is gone from the state, so the clause fires.
- A fallen role cover (below) is caught the same way.

**Established's box clause: the rotation commit's part, kept while its epoch is unsuperseded.**
- e waits for the keysets its rotation commit's boxes at e name (spec/keys.md §9). Read from the state, that input is lost the same way: a later rotation whose epoch waits here removes those boxes, e stops waiting and is established without the lowerings its keysets carry, and a re-seal at e at an older keyset hands e to a removed party (`tests_left_out::an_invalid_write_waits_with_its_epoch` fails so). Failing closed has no answer here (a tombstone keeps the box key, not the keysets it named; e waiting on the remover's epoch deadlocks with that epoch listing e).
- So `Indexes::sealed` stays fed by held valid bodies, read for the rotation commit alone (`members::waiting`, `epoch_forks`), and piece 4's drop table keeps a rotation commit's `secrets.0` part while its epoch is not superseded here (current or waiting): one part per unsuperseded epoch, so bounded by current state (notes/growth.md row 58). Once e is superseded, the clause no longer moves anything a node uses.

**Taken in for keys: the grant's part, kept while the wait lasts.**
- `write_taken` reads the boxes the grant commit puts, from its held part or as the `secrets.0` state holds them by their dots.
- The drop table gets one reason: a role-class part is not dropped while a grant write of its commit is not taken in for keys because a box of that part names a keyset not taken in. The window ends when the keyset arrives: storage follows a wait, not history.
- This closes the issue's case (a rotation leaves H out while the grant waits, then a compaction past `ROLE_KEEP`). A node that never held the part (keying from the snapshot) never saw the newer keyset named, so it seals H at the keysets it holds. That is the stated property (spec/keys.md §12: a keyset made without knowledge of a removal is sealed to until one made knowing it arrives), not a new gap.
- Rejected: a record of each dropped `secrets.0` part's named keysets kept with the header (a marker kept for good, where the body is needed only for the wait); making the grant's `secrets.0` part wait as an apply wait (its boxes would leave the state and the holder's own view would change).

**Certificate epochs: the role commit's header names its write epoch** (built).
- A role commit's group, for each thing it writes a role-class part on, names a **write epoch**: the epoch its own section of those parts is sealed under, a sync epoch, as a content commit's names its read epoch (spec/wire.md §4 field 7: one meaning, the epoch the group's section is sealed under). Its author names, where it gives sync epochs, the newest it holds of those they supersede (else the newest of them; where they supersede nothing, the newest given); otherwise its newest current sync epoch held, else its newest current one (`write::role_epoch`). Named as itself with an empty derivation list: readers wrap under it, never derive it, and a reader holding a derived epoch only from a history box knows no derivation. Compaction snapshots too. No part waits on it (spec/commits.md §4 Apply): rotating needs no secret.
- Every node wraps a role commit writing the thing's `keys.0` or `secrets.0` under that epoch (`Engine::role_commit_epoch`), so the giving wrap is a fact of the commit. Other role commits take the plain rule at other nodes, as other nodes' encryptions of content do.
- A write E's **certificate epoch** is the least such named epoch whose roles secret the node holds, among held role commits writing `keys.0` or `secrets.0` on the thing whose evidence holds E, read from headers (kept for good: spec/history.md §12 Kept) and grant-class parts (never compacted). The set is a little wider than the givers (history adds, record-only writes), which only lowers the least epoch, and every holder holds every earlier sync epoch on its side (spec/keys.md §7 Roles secrets).
- So a holder away for any time is told its end, at no cost beyond headers (`rotation::tests_readable::a_removal_past_role_keep_reaches_its_holder`, failing where the named epoch depends on held parts).
- Cost: a write epoch per role-class group, about 40 bytes per thing per role commit.

**Serving.** Carried copies (§12 Carried) become: the holder's current key commits writing the keysets the boxes and records name (a compaction snapshot among them), excerpted to keys, with the `roles.0` parts of the lowerings they carry, as public key records already are. Causes are current keysets' rotation commits or grant writes, so they come the same way. Stubs serve role entries (role commits as their bodies now hold them, and role snapshots) and the public key record: nothing changes.

**Retention.** spec/history.md §3 Kept while live loses "a live role-class delta is kept for good". A role-class delta, live or replaced, is kept at least `ROLE_KEEP` (live: from its own `ts`; replaced: from its replacement, as now), then drops under any held valid covering snapshot, unless the taken-in reason above holds it. Bodies then follow the state: `growth::rotations_keep_keysets_flat` extends to `secrets.0`. The state's own growth (history boxes O(R²), box and keyset tombstones, names) stays in notes/growth.md rows 59 and 61.

## 3. Properties checked
- **No designated node**: every input is the joined state, a header or a node's own held part; any holder serves the snapshot, its claims and the headers. The one wait is the taken-in keep, judged by each node alone.
- **Convergence**: nodes holding the same commits and covers read the same state, so they judge alike. Fail-closed rules add rotations, never hide one.
- **Offline across `ROLE_KEEP`**: the holder's boxes at current epochs are in the state; the role snapshot carries its claims (spec/sync-store.md §3 Claim block), so it opens them whatever epochs it holds; epochs it missed come through the history box of an epoch it is boxed at. Where no snapshot boxes it, it is stranded and re-sealed by any holder, as today when "a rotation compacted strands it" (spec/keys.md §13).
- **The cover risk** (a role snapshot whose writer a removal not listing it removes; spec/validity.md §2.6): bodies dropped under it count as never received, and a write only it carried is lost where no node holds its body. Then:
  - a lost box at a current epoch, its holder still holding the role, is "left out with nothing recorded": the epoch is stale wherever the holder has a superseded keyset, and rotated; the holder is re-sealed;
  - a lost history entry is put again by a holder's history add;
  - a lost keyset leaves its epoch with no record in the state, so not established (Established reads the record): it waits, superseding nothing, as if its rotation's `keys.0` part had not arrived;
  - where the removal takes the writer below every role (the usual removal), its rotation supersedes every epoch the lost writes boxed at, and nothing above matters.
- **Forks**: a rotation another side applies removes, here, boxes at epochs it does not supersede (its `secrets.0` part names nothing this side defeats while its keyset does). Fail closed: the epoch leaves the holder out with nothing recorded, and the side's first node that may rotate rotates once. Today Stale reads the removed box from the held body and rotates only where it is stale. Bounded (`ForkRemoval`, core/test/tla/forks/README.md): a rotation lists only its rotator's current epochs, so only an epoch current on both sides (made before the fight, or by a node holding neither lowering) is ever blocked this way; each blocks a node at most once (the forced rotation supersedes it), and a rotation of another side costs a node at most one rotation. A rotation listing every keyset in the state ping-pongs (`FR_state`).
- **Arrival order**: a rotation of this side applied while its epoch waits (its names or keysets not yet arrived) removes boxes at an epoch still current, so a node writing in that window rotates once (`FR_waits`: once per epoch, never looping). The same race as a box put later at a keyset not yet arrived: failing closed costs a rotation, never a leak.

## 4. Build pieces, in order
0. **Model** (built: `ForkRemoval`, §3 Forks): bounded, no ping-pong; concurrent rotations keep every keyset record in the map (`FR_register` fails with one keyset per role).
1. **Role write epochs** (built, §2 Certificate epochs): spec/wire.md §4 field 7, spec/crypto.md §4, spec/commits.md §4 Apply. The per-node giving wrap read from held parts went.
2. **Current keysets in `keys.0`**: schema/core.osis, spec/data-model.md §9, spec/keys.md §1 (rotation removes listed entries), §8, §9, §10, §12 (the one rotation-commit definition, from the record live or removed; Established needs the record), spec/wire.md §7. Engine: `epoch_intro` from the state's records (snapshot copies by dot and `Absorbed`); the departure reads it. Tests: a node keying from a snapshot sees a rotator departure, also where another side's rotation removed the keyset; an epoch with no keyset record in the state is not established.
3. **Stale from the state** (built): spec/keys.md §5 Stale, §11 Blocked read A's boxes. Engine: `Indexes::boxed` from the state (`apply::keys::note_boxed`: per box key, every live record of the `boxes` map by the commits its dot and writes name), at the keys a join touched and whole on a state change or `rebuild_keysets`; `late_keysets`, `box_blocked`, `unrecorded_out` and `role_boxed`'s box clause read it. `Indexes::sealed` stays body-fed for Established (above). Test `tests_members::a_box_a_waiting_rotation_strips_counts_as_none`: fails on the old code (W reads the stripped box from the body and writes under the epoch). Left with it: issues/void-grant-secret-status.md (held for a role exactly while a box of the state in an applied valid commit gives the secret and the node's roles give the role; else for opening), settling §15's lost-access pass first.
4. **Bodies drop**: spec/history.md §3 (role-class bound above), the drop table's taken-in reason, Carried from current key commits (spec/keys.md §12, spec/sync-judgement.md §2). Tests: the issue's taken-in shape (named keyset withheld, compaction past `ROLE_KEEP`, the node's rotation must not box the holder); `growth` rotations flat in `secrets.0` too. notes/growth.md rows 58 (closed), 63, the tombstone row.
5. Delete issues/role-inputs-in-bodies.md and this note's design status once built (move what stays true into notes/keys-holders.md and notes/certificates.md).

Pieces 1-3 each land alone; piece 4 needs 1-3 (else dropping loses inputs). Piece 4 adds the keep reason of Established's box clause (§2).

## 5. What goes
- spec/history.md §3: "A live role-class delta is kept for good".
- spec/keys.md §5 Stale's "reads every box a held valid `secrets.0` body puts there, its commit waiting or not, whatever later bodies write at its key"; §8's and §12's fallbacks for a rotation commit not held; §9's separate snapshot wording where the state reading covers it.
- Engine: `epoch_intro`'s earliest-held-commit rule, Carried's reads of rotation commits' `keys.0` parts.
- notes/growth.md row 58's live-bodies growth.
- Not in this design: `Dropped::keysets` (records of every keyset ever written, row 63). With current keysets in the state, Stale could read "below M's newest current keyset and not among them" instead of list chains, and the records could go; that also closes a gap a snapshot leaves (a box naming M's keyset two rotations back is stale only through the middle keyset's list). A follow-on.

## 6. Answers
1. **Fork cost**: bounded, no ping-pong (§3 Forks; `ForkRemoval`).
2. **Write epoch field**: one field per group, one meaning: the epoch the commit's section on its thing is sealed under. A content commit's is its write epoch (a read epoch); a role commit's the sync epoch the giving rule picks (spec/wire.md §4).
3. **Weaker property**: closed, by Established reading e's record in the `keys.0` state (§2): no body read, no special case.
4. **Fork rule pending Tess** (issues/forks-rotation-through-cross-side-grant.md): its Established condition reads grants and taken in for keys, both covered here; no conflict either way.
5. **Keyset tombstones**: the same rule as box tombstones (map tombstones kept until the field is reset, growth row 3), but that rule does not bound state by what is current: both grow per rotation (about 50 B per keyset, about 40 B per box removed). Stated in notes/growth.md.
