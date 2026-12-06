#![allow(clippy::unwrap_used)]
use crate::local_peer::LocalPeer;
use crate::Mutation;
use osis_base::{Tid, Value};

/// A thing whose mint admin is `admin`, made and committed by peer 0, its four roles rotated
/// random: these tests judge box writes, and a random epoch is boxed to the mint admin.
fn thing(lp: &mut LocalPeer, admin: Tid) -> Tid {
    let mut m = Mutation::new();
    let t = lp.peers[0].engine.new_thing(&mut m, admin);
    m.set(t, &osis_base::Ak::new("x:a.0").unwrap(), &Value::Int(1)).unwrap();
    lp.peers[0].commit(m).unwrap();
    lp.hold(t);
    crate::rotation::tests::rotate_random(lp, 0, t, &osis_keys::ROLES.into_iter().collect());
    t
}

mod tests {
    #![allow(clippy::unwrap_used)]
    use super::thing;

    // spec/wire.md §4 field 2: the split form judges as the clear form does for the same write:
    // a node writing its own thing, a thing minted with it as admin and a thing of another account it
    // writes, once in each form (`engine::write::FORCE_SPLIT`), every other node reading what it
    // reads ends with the same values and the same verdicts on the parts of the things it reads
    // (a split entry it cannot open leaves that thing's parts unjudged there); reopened, the same.
    #[test]
    fn split_and_clear_forms_apply_alike_spec_wire_4() {
        let run = |split: bool| {
            let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
            lp.sync_all().unwrap();
            let (me, b) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid());
            let (t, g) = (thing(&mut lp, me), thing(&mut lp, me));
            let grant = ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None };
            lp.peers[0].engine.grant(&g, &b, &grant).unwrap();
            let o = {
                let mut m = Mutation::new();
                let o = lp.peers[1].engine.new_actor_in(&mut m, b);
                m.set(o, &osis_base::Ak::new("x:a.0").unwrap(), &Value::Int(2)).unwrap();
                lp.peers[1].commit(m).unwrap();
                lp.hold(o);
                o
            };
            lp.sync_all().unwrap();
            let a = osis_base::Ak::new("x:a.0").unwrap();
            let mut m = Mutation::new();
            let x = lp.peers[1].engine.new_thing(&mut m, o);
            for (n, y) in [g, o, x].into_iter().enumerate() {
                m.set(y, &a, &Value::Int(10 + n as i64)).unwrap();
            }
            crate::engine::write::FORCE_SPLIT.with(|f| f.set(split));
            let id = lp.peers[1].commit(m).unwrap().unwrap();
            crate::engine::write::FORCE_SPLIT.with(|f| f.set(false));
            assert_eq!(lp.peers[1].engine.header(&id).unwrap().is_split(), split);
            lp.hold(x);
            lp.sync_all().unwrap();
            for i in 0..3 {
                lp.peers[i].restart(1).unwrap();
            }
            (0..3).map(|i| {
                let e = &mut lp.peers[i].engine;
                let vals: Vec<_> = [t, g, o, x].iter().map(|y| e.get(y, &a).unwrap()).collect();
                let h = e.header(&id);
                let read: Vec<bool> = h.map(|h| h.aspects.iter().map(|x| e.closure_reads(&x.tid)).collect()).unwrap_or_default();
                (vals, e.core.ix.commits.get(&id).map(|m| m.valid().iter().zip(&read).map(|(v, r)| r.then_some(*v)).collect::<Vec<_>>()))
            }).collect::<Vec<_>>()
        };
        let clear = run(false);
        assert!(clear[1].0[1..].iter().all(Option::is_some) && clear[0].0[..2].iter().all(Option::is_some) && clear.iter().all(|(_, v)| v.as_ref().is_some_and(|v| v.iter().flatten().all(|x| *x))), "{clear:?}");
        assert_eq!(run(true), clear);
    }
    use crate::local_peer::LocalPeer;
    use crate::Mutation;
    use osis_base::{Role, Value, Time};
    use osis_schema::core_types as ct;
    use std::collections::BTreeSet;

    // spec/permissions.md §1, §2: the role-class aspects are written only by admins, except
    // may-grant grants, which "carry the grantee's boxes for those roles". A grant's `secrets.0` part
    // that writes another holder's box is not the grantee's: it gets no may-grant exemption.
    #[test]
    fn may_grant_grant_secrets_limited_to_grantee_spec_perm_2() {
        let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let me = lp.peers[0].engine.tid();
        let (b, c) = (lp.peers[1].engine.tid(), lp.peers[2].engine.tid());
        let t = thing(&mut lp, me);
        let value = ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None };
        let done = lp.peers[0].engine.grant(&t, &b, &value).unwrap();
        let grant = *done.commits.last().unwrap();
        let h = lp.peers[0].engine.header(&grant).unwrap();
        let ai = h.aspects.iter().position(|a| a.ak.as_str() == "secrets.0").unwrap();
        // an admin's grant writes remove + put (no exemption needed): valid as the admin's
        assert!(lp.peers[0].engine.core.ix.commits.get(&grant).unwrap().valid()[ai], "an honest grant");
        // a grant of c that also writes a box keyed to b
        let s = lp.peers[0].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap();
        let (bk, bx) = s.boxes.iter().find(|(k, _)| k.holder == osis_base::Weak(b)).map(|(k, v)| (k.clone(), v.clone())).unwrap();
        let mut m = Mutation::new();
        crate::flows::put_grant(&mut m, t, c, &value).unwrap();
        let w = osis_keys::SecretsWrite { boxes: [(bk, bx)].into_iter().collect(), ..Default::default() };
        crate::flows::put_secrets(&mut m, t, &w, true).unwrap();
        lp.peers[0].engine.core.skip_writer_rules = true;
        let id = lp.peers[0].commit(m).unwrap().unwrap();
        let h = lp.peers[0].engine.header(&id).unwrap();
        let ai = h.aspects.iter().position(|a| a.ak.as_str() == "secrets.0").unwrap();
        assert!(lp.peers[0].engine.core.ix.overreach.contains(&(id, ai)));
    }
    // spec/permissions.md §2, §3: a may-grant holder's grant boxing its grantee and, beside it, a
    // junk box keyed to the admin: the commit's `secrets.0` delta is judged whole, so the junk is
    // an overreach that voids the grantee's box with it (fails with a delta judged per holder's
    // boxes: the grantee's standing alone).
    #[test]
    fn a_junk_box_voids_its_commits_whole_secrets_delta_spec_permissions_3() {
        let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (a, b, c) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid(), lp.peers[2].engine.tid());
        let t = thing(&mut lp, a);
        let read = ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &b, &ct::Grant { may_grant: true, ..read.clone() }).unwrap();
        lp.sync_all().unwrap();
        let s = lp.peers[1].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap();
        let (ak, ab) = s.boxes.iter().find(|(k, _)| k.holder == osis_base::Weak(a)).map(|(k, v)| (k.clone(), v.clone())).unwrap();
        lp.peers[1].engine.core.junk_boxes = Some(osis_keys::SecretsWrite { boxes: [(ak, ab)].into_iter().collect(), ..Default::default() });
        lp.peers[1].engine.core.skip_writer_rules = true;
        let id = *lp.peers[1].engine.grant(&t, &c, &read).unwrap().commits.last().unwrap();
        lp.peers[1].engine.core.skip_writer_rules = false;
        lp.sync_all().unwrap();
        let h = lp.peers[2].engine.header(&id).unwrap();
        let ai = h.aspect_index(&t, "secrets.0").unwrap();
        let named = lp.peers[2].engine.holders_named(&id);
        assert_eq!(named.get(&ai), Some(&BTreeSet::from([a, c])), "one delta boxes both");
        for i in 0..3 {
            let m = lp.peers[i].engine.core.ix.commits.get(&id).unwrap().clone();
            assert!(!m.valid_at(ai), "peer {i}: the whole `secrets.0` delta is invalid");
        }
    }
    // spec/commits.md §5 Covered: a hostile admin's `secrets.0` snapshot leaving c's box out while
    // its tables state c's grant absorbed (they over-claim) does not cover that grant: covering is
    // judged by the join with the snapshot's body, not its tables. Every node keeps the grant and
    // c's box, through a day's ticks and a restart.
    #[test]
    fn a_snapshot_over_claiming_covers_nothing_spec_commits_5() {
        let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (a, b, c) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid(), lp.peers[2].engine.tid());
        let t = thing(&mut lp, a);
        let secrets = osis_base::Ak::new("secrets.0").unwrap();
        let read = ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None };
        let gb = *lp.peers[0].engine.grant(&t, &b, &read).unwrap().commits.last().unwrap();
        // the state before c's grant: b's box, not c's
        let k = secrets.clone();
        let before = lp.peers[0].engine.run(|tx| Ok(tx.state(&t, &k)?.cloned().unwrap())).unwrap();
        let gc = *lp.peers[0].engine.grant(&t, &c, &read).unwrap().commits.last().unwrap();
        lp.sync_all().unwrap();
        let s = lp.peers[0]
            .engine
            .run(|tx| {
                let st = before;
                let absorbed = [(gb, a), (gc, a)].into_iter().collect();
                let (ts, node) = (tx.core.hlc.next(), tx.core.tid());
                crate::retention::snapshot::build_snapshot(tx, t, k.clone(), st.into(), ts, node, Default::default(), absorbed, None, false)
            })
            .unwrap();
        let abs = &lp.peers[0].engine.core.ix.snapshots[&(t, secrets.clone())].iter().find(|x| x.1 == s).unwrap().3;
        assert!(abs.iter().any(|x| x.0 == gc), "the tables claim c's grant: {abs:?}");
        lp.sync_all().unwrap();
        let has_c = |lp: &mut LocalPeer, i: usize| lp.peers[i].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap().boxes.keys().any(|k| k.holder == osis_base::Weak(c));
        let sai = lp.peers[0].engine.header(&s).unwrap().aspect_index(&t, "secrets.0").unwrap();
        assert!(!lp.peers[0].engine.read(|tx| crate::apply::held_fragment(tx, &s, sai)).unwrap().is_some_and(|f| f.field_keys(0).into_iter().any(|k| osis_commit::box_holder(k) == Some(c))), "the snapshot leaves c's box out");
        for i in 0..3 {
            assert!(crate::retention::bounds::valid_snapshot_held(&lp.peers[i].engine.core, &s, &t, &secrets), "peer {i} holds the snapshot, valid");
            assert_eq!(lp.peers[i].engine.covered(&s, &gb, &t, &secrets).unwrap(), Some(true), "peer {i}: b's grant covered");
            assert_eq!(lp.peers[i].engine.covered(&s, &gc, &t, &secrets).unwrap(), Some(false), "peer {i}: c's grant not covered");
        }
        lp.advance(86_400_000);
        for i in 0..3 {
            lp.peers[i].tick().unwrap();
            lp.peers[i].restart(i as u64).unwrap();
        }
        for i in 0..3 {
            let m = &lp.peers[i].engine.core.ix.commits[&gc];
            assert!(m.aspect(&t, &secrets).is_some_and(|ai| m.holds(ai)), "peer {i} keeps c's grant");
            assert!(has_c(&mut lp, i), "peer {i} keeps c's box");
        }
    }
    // spec/permissions.md §3 Who rotates: a reader rotating read (a hostile node) makes no
    // rotation: its boxes need write, and so does its keyset. Were it counted, the reader's epoch
    // would supersede the one every holder reads under.
    #[test]
    fn a_readers_rotation_rotates_nothing_spec_permissions_3() {
        let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (a, b, c) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid(), lp.peers[2].engine.tid());
        let t = thing(&mut lp, a);
        let read = ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &b, &read).unwrap();
        lp.peers[0].engine.grant(&t, &c, &read).unwrap();
        lp.sync_all().unwrap();
        let before = lp.peers[0].engine.epochs(&t).unwrap().read.current();
        lp.peers[1].engine.core.skip_writer_rules = true;
        let id = lp.peers[1]
            .engine
            .run(|tx| {
                let held = tx.core.epochs(&t).unwrap();
                let holders = crate::rotation::recipients(tx, &b, &t, &[])?;
                let mut m = Mutation::new();
                m.unchecked();
                let rot = crate::rotation::rotation_into(tx, &mut m, t, &[Role::Read].into_iter().collect(), &held, &holders, crate::rotation::Departs::No)?;
                let c = crate::Engine::commit_tx(tx, m)?;
                crate::rotation::record(tx, t, &rot)?;
                Ok(c)
            })
            .unwrap()
            .unwrap();
        lp.peers[1].engine.core.skip_writer_rules = false;
        lp.sync_all().unwrap();
        for fresh in [false, true] {
            for i in [0, 2] {
                if fresh {
                    lp.peers[i].restart(1).unwrap();
                }
                let e = lp.peers[i].engine.epochs(&t).unwrap();
                assert!(e.read.epochs().all(|(_, x)| !x.rotations.contains_key(&id)), "peer {i} (fresh load {fresh}): the reader's commit makes no rotation");
                assert_eq!(e.read.current(), before, "peer {i} (fresh load {fresh}): the current read epoch stays");
            }
        }
        // control: the admin's rotation, the same commit shape, counts
        let mine = lp.peers[0].engine.rotate_boxing_only(&[t], &[Role::Read], &[a, b, c]).unwrap().unwrap();
        lp.sync_all().unwrap();
        let e = lp.peers[2].engine.epochs(&t).unwrap();
        assert!(e.read.epochs().any(|(_, x)| x.rotations.contains_key(&mine)), "the admin's rotation counts");
        assert_ne!(e.read.current(), before);
    }
    // spec/permissions.md §2 (may-grant grant: no `keys.0`), spec/crypto.md §4 (Box records: a
    // rotation's alone): a may-grant holder granting an organization writes nothing in `keys.0`.
    // One also recording its grantee's box there gets no may-grant exemption: a record needs at
    // least write, which a reader lacks.
    #[test]
    fn may_grant_grant_writes_no_keys_spec_perm_2() {
        let mut lp = LocalPeer::fresh(4, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (a, b, c) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid(), lp.peers[2].engine.tid());
        let t = thing(&mut lp, a);
        let read = ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &b, &ct::Grant { may_grant: true, ..read.clone() }).unwrap();
        let mut m = Mutation::new();
        let holder = lp.peers[2].engine.new_thing(&mut m, c);
        lp.peers[2].commit(m).unwrap();
        lp.hold(holder);
        lp.sealable(2, holder);
        lp.peers[2].engine.set_actor(&holder, true).unwrap();
        lp.sync_all().unwrap();
        let done = lp.peers[1].engine.grant(&t, &holder, &read).unwrap();
        let id = *done.commits.last().unwrap();
        lp.sync_all().unwrap();
        let h = lp.peers[3].engine.header(&id).unwrap();
        assert!(h.aspect_index(&t, "keys.0").is_none(), "the may-grant grant writes no keys.0");
        assert!(lp.peers[3].engine.core.ix.commits.get(&id).unwrap().valid().iter().all(|v| *v), "the may-grant grant is valid");
        // the may-grant holder grants c and records c's box in keys.0 as well
        let s = lp.peers[1].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap();
        let e = s.boxes.keys().find(|k| k.holder == osis_base::Weak(a) && k.role == Role::Read).unwrap().epoch.clone();
        let mut m = Mutation::new();
        crate::flows::put_grant(&mut m, t, c, &read).unwrap();
        let ck = ct::BoxKey { holder: osis_base::Weak(c), role: Role::Read, epoch: e };
        let w = osis_keys::KeysWrite { sealed: [(ck, Default::default())].into_iter().collect(), ..Default::default() };
        crate::flows::put_keysets(&mut m, t, &w).unwrap();
        m.unchecked = true;
        lp.peers[1].engine.core.skip_writer_rules = true;
        let id = lp.peers[1].commit(m).unwrap().unwrap();
        lp.sync_all().unwrap();
        let h = lp.peers[3].engine.header(&id).unwrap();
        let ki = h.aspects.iter().position(|x| x.ak.as_str() == "keys.0").unwrap();
        assert!(!lp.peers[3].engine.core.ix.commits.get(&id).unwrap().valid()[ki], "a may-grant grant's record is invalid");
    }
    // spec/permissions.md §3 (A `keys.0` delta needs write), §4 (Current key commits): a
    // `keys.0` delta's box records ride with the keysets of their roles: a writer recording boxes in `keys.0` without
    // rotating is judged as admin, so its records never become current and every holder
    // keys and public key record carrying the thing's keys stays at its rotations, whatever a
    // writer writes. Failed when a bare record needed write: each one a current commit more.
    #[test]
    fn bare_box_records_need_admin_and_stay_out_of_the_current_keys_spec_perm_3() {
        let mut lp = LocalPeer::fresh(4, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (a, b) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid());
        let t = thing(&mut lp, a);
        let write = ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &b, &write).unwrap();
        lp.sync_all().unwrap();
        let before = lp.peers[0].engine.current_keys(&t).unwrap();
        let e = lp.peers[1].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap().boxes.keys().find(|k| k.role == Role::Read).unwrap().epoch.clone();
        let mut junk = Vec::new();
        for i in 1..4 {
            let holder = lp.peers[i].engine.tid();
            let k = ct::BoxKey { holder: osis_base::Weak(holder), role: Role::Read, epoch: e.clone() };
            let w = osis_keys::KeysWrite { sealed: [(k, Default::default())].into_iter().collect(), ..Default::default() };
            let mut m = Mutation::new();
            crate::flows::put_keysets(&mut m, t, &w).unwrap();
            m.unchecked = true;
            lp.peers[1].engine.core.skip_writer_rules = true;
            junk.push(lp.peers[1].commit(m).unwrap().unwrap());
        }
        lp.sync_all().unwrap();
        for id in &junk {
            let h = lp.peers[0].engine.header(id).unwrap();
            let ki = h.aspect_index(&t, "keys.0").unwrap();
            assert!(!lp.peers[0].engine.core.ix.commits.get(id).unwrap().valid()[ki], "a bare record by a writer is invalid");
        }
        assert_eq!(lp.peers[0].engine.current_keys(&t).unwrap(), before, "the current keys stay at the rotations");
    }
    // spec/permissions.md §3 (A `keys.0` delta writing frozen keysets and `steps` puts alone):
    // r for a frozen keyset of r, read for a step entry. A sync holder's frozen sync keyset is
    // valid (so a sync holder with may-grant freezes), its frozen read keyset or step entry is
    // not; a reader's step entry is; one beside the admin keyset needs admin. Failed when frozen
    // keysets alone needed read, and when they needed write as any keyset.
    #[test]
    fn frozen_keysets_and_steps_alone_need_their_role_spec_perm_3() {
        let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (a, b, c) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid(), lp.peers[2].engine.tid());
        let m = lp.peers[0].engine.new_actor(a).unwrap();
        let t = thing(&mut lp, m);
        let g = |role: Role| ct::Grant { role, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &b, &g(Role::Sync)).unwrap();
        lp.peers[0].engine.grant(&t, &c, &g(Role::Read)).unwrap();
        lp.sync_all().unwrap();
        let ep = |n: u8| osis_crypto::Epoch::new(1 << 40, [n; 32]).unwrap();
        let frozen = |r: Role| osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Field(osis_keys::aspects::keyset_field(r))], op: osis_crdt::Op::Replace(osis_schema::Codec::to_value(&Some(osis_keys::aspects::frozen_keyset(&ep(1), &ep(2))))) };
        let step = || {
            let k = ct::StepKey { epoch: osis_keys::aspects::to_schema(&ep(1)), key: [7; 32] };
            osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Field(crate::flows::STEPS), osis_crdt::PathSeg::Key(osis_schema::Codec::to_value(&k))], op: osis_crdt::Op::Put(osis_schema::Codec::to_value(&osis_keys::aspects::to_schema(&ep(3)))) }
        };
        let write = |lp: &mut LocalPeer, by: usize, ops: Vec<osis_crdt::PathOp>| {
            let mut mu = Mutation::new();
            for o in ops {
                mu.op(t, &ct::KEYS, o).unwrap();
            }
            mu.unchecked = true;
            lp.peers[by].engine.core.skip_writer_rules = true;
            lp.peers[by].commit(mu).unwrap().unwrap()
        };
        let read = write(&mut lp, 2, vec![frozen(Role::Read)]);
        let steps = write(&mut lp, 2, vec![frozen(Role::Sync), step()]);
        let by_sync = write(&mut lp, 1, vec![frozen(Role::Sync)]);
        let above = write(&mut lp, 1, vec![frozen(Role::Read)]);
        let step_by_sync = write(&mut lp, 1, vec![step()]);
        let marked = write(&mut lp, 2, vec![frozen(Role::Read), osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Field(2)], op: osis_crdt::Op::Set(osis_schema::Codec::to_value(&None::<ct::Keyset>)) }]);
        lp.sync_all().unwrap();
        for (id, valid, what) in [
            (read, true, "a reader's frozen read keyset"),
            (steps, true, "a reader's frozen sync keyset and step entry"),
            (by_sync, true, "a sync holder's frozen sync keyset"),
            (above, false, "a sync holder's frozen read keyset"),
            (step_by_sync, false, "a sync holder's step entry"),
            (marked, false, "beside the admin keyset"),
        ] {
            let h = lp.peers[0].engine.header(&id).unwrap();
            let ki = h.aspect_index(&t, "keys.0").unwrap();
            assert_eq!(lp.peers[0].engine.core.ix.commits.get(&id).unwrap().valid()[ki], valid, "{what}");
        }
    }
    // spec/permissions.md §1 (The role-class aspects of a thing), spec/crypto.md
    // §3 Actors: an `actor.0` write by a writer is invalid and makes nothing an actor; an
    // admin's is valid. Failed when `actor.0` needed write, as other aspects do.
    #[test]
    fn actor_writes_need_admin_spec_perm_1() {
        let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (a, b) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid());
        let t = thing(&mut lp, a);
        let write = ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &b, &write).unwrap();
        lp.sync_all().unwrap();
        let mark = |lp: &mut LocalPeer, by: usize| {
            let mut m = Mutation::new();
            m.op(t, &ct::ACTOR, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Set(Value::Bool(true)) }).unwrap();
            m.unchecked = true;
            lp.peers[by].engine.core.skip_writer_rules = true;
            let c = lp.peers[by].commit(m).unwrap().unwrap();
            lp.sync_all().unwrap();
            let h = lp.peers[2].engine.header(&c).unwrap();
            lp.peers[2].engine.core.ix.commits.get(&c).unwrap().valid()[h.aspect_index(&t, "actor.0").unwrap()]
        };
        assert!(!mark(&mut lp, 1), "a writer's actor.0 write is invalid");
        assert!(!lp.peers[2].engine.core.is_actor(&t), "and makes nothing an actor");
        assert!(mark(&mut lp, 0), "an admin's is valid");
        assert!(lp.peers[2].engine.core.is_actor(&t));
    }
    // spec/permissions.md §2 (writing inside an entry it does not create is bad input; a new entry holding the whole grant): a received `roles.0` delta
    // writing inside an entry it did not create is bad input, whoever signed it.
    #[test]
    fn nested_holders_write_is_bad_input_spec_perm_2() {
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (a, b) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid());
        let t = thing(&mut lp, a);
        let mut m = Mutation::new();
        crate::flows::put_grant(&mut m, t, b, &ct::Grant { role: Role::Write, until: Some(Time(1_700_000_100_000)), may_grant: false, retain: false, floor: None }).unwrap();
        lp.peers[0].commit(m).unwrap();
        lp.sync_all().unwrap();
        // the role field alone, into the grant's entry: admin, with the `until` left behind
        let mut m = Mutation::new();
        let path = vec![osis_crdt::PathSeg::Key(Value::Weak(b)), osis_crdt::PathSeg::Field(0)];
        m.op(t, &ct::ROLES, osis_crdt::PathOp { path, op: osis_crdt::Op::Set(Value::Enum(2, None)) }).unwrap();
        lp.peers[0].engine.core.skip_writer_rules = true;
        let id = lp.peers[0].commit(m).unwrap().unwrap();
        let pk = lp.peers[0].engine.package(&id).unwrap().unwrap();
        assert!(matches!(lp.peers[1].receive(&pk.bytes, pk.blobs), Err(crate::Error::BadInput(_))));
        assert_eq!(lp.peers[1].engine.roster(&t).get(&b).map(|e| e.role), Some(Role::Write));
    }
    // spec/permissions.md §2, spec/commits.md §4 (is joined on arrival): an may-grant holder's grant whose
    // `secrets.0` part boxes beyond its grantee is invalid whatever the arrival order; here the
    // `roles.0` part arrives first and the overreaching `secrets.0` part joins late.
    #[test]
    fn overreaching_grant_late_secrets_invalid_spec_perm_2() {
        let mut lp = LocalPeer::fresh(4, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let tid = |lp: &mut LocalPeer, i: usize| lp.peers[i].engine.tid();
        let (a, b, c) = (tid(&mut lp, 0), tid(&mut lp, 1), tid(&mut lp, 2));
        let t = thing(&mut lp, a);
        let read = ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &b, &ct::Grant { may_grant: true, ..read.clone() }).unwrap();
        lp.sync_all().unwrap();
        // the may-grant holder grants c and also writes a box keyed to the admin
        let s = lp.peers[1].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap();
        let (ak, ab) = s.boxes.iter().find(|(k, _)| k.holder == osis_base::Weak(a)).map(|(k, v)| (k.clone(), v.clone())).unwrap();
        let mut m = Mutation::new();
        crate::flows::put_grant(&mut m, t, c, &read).unwrap();
        let w = osis_keys::SecretsWrite { boxes: [(ak, ab)].into_iter().collect(), ..Default::default() };
        crate::flows::put_secrets(&mut m, t, &w, true).unwrap();
        m.unchecked = true;
        lp.peers[1].engine.core.skip_writer_rules = true;
        let id = lp.peers[1].commit(m).unwrap().unwrap();
        let pk = lp.peers[1].engine.package(&id).unwrap().unwrap();
        let blob = osis_commit::CommitBlob::decode(&pk.bytes).unwrap();
        let si = blob.header.aspects.iter().position(|x| x.ak.as_str() == "secrets.0").unwrap();
        let first = osis_commit::rewrite(&blob, |ai| ai == si);
        lp.peers[3].receive(&first.encode(), pk.blobs.clone()).unwrap();
        assert!(lp.peers[3].engine.header(&id).is_some() && !lp.peers[3].engine.core.ix.pending.contains_key(&id), "applied without its secrets.0 part");
        lp.deliver(3, &pk).unwrap();
        let m = lp.peers[3].engine.core.ix.commits.get(&id).unwrap();
        assert!(!m.valid()[si], "the late overreaching part is invalid");
        assert!(lp.peers[3].engine.core.ix.overreach.contains(&(id, si)));
    }
    // spec/permissions.md §2: a may-grant grant's `secrets.0` delta carries only puts of its
    // grantees' boxes. One that also resets a box entry (here one the receiver has not seen yet)
    // or a history box is un-merged at every node whatever the arrival order: validity depends on
    // the delta alone.
    #[test]
    fn may_grant_grant_resets_unmerged_any_order_spec_perm_2() {
        use osis_crdt::{Op, PathOp, PathSeg};
        use osis_schema::Codec;
        let mut lp = LocalPeer::fresh(6, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        // 0 admin, 1 may-grant holder, 2 grantee, 3 and 4 receivers, 5 a holder whose box is reset
        let tid = |lp: &mut LocalPeer, i: usize| lp.peers[i].engine.tid();
        let (a, c, e) = (tid(&mut lp, 0), tid(&mut lp, 2), tid(&mut lp, 5));
        let b = tid(&mut lp, 1);
        let t = thing(&mut lp, a);
        let read = ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &b, &ct::Grant { may_grant: true, ..read.clone() }).unwrap();
        lp.sync_all().unwrap();
        // a grant of e the receivers have not seen yet
        let ge = *lp.peers[0].engine.grant(&t, &e, &read).unwrap().commits.last().unwrap();
        let ge = lp.peers[0].engine.package(&ge).unwrap().unwrap();
        lp.deliver(1, &ge).unwrap();
        let s = lp.peers[1].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap();
        let ek = s.boxes.keys().find(|k| k.holder == osis_base::Weak(e)).unwrap().clone();
        let hk = s.history.keys().next().unwrap().clone();
        let mut m = Mutation::new();
        crate::flows::put_grant(&mut m, t, c, &read).unwrap();
        m.op(t, &ct::SECRETS, PathOp { path: vec![PathSeg::Field(0)], op: Op::Remove(ek.to_value()) }).unwrap();
        m.op(t, &ct::SECRETS, PathOp { path: vec![PathSeg::Field(1)], op: Op::Remove(hk.to_value()) }).unwrap();
        m.unchecked = true;
        lp.peers[1].engine.core.skip_writer_rules = true;
        let bad = lp.peers[1].commit(m).unwrap().unwrap();
        let bad = lp.peers[1].engine.package(&bad).unwrap().unwrap();
        // receiver 3 gets the bad grant first, receiver 4 after the grant of e
        lp.deliver(3, &bad).unwrap();
        lp.deliver(3, &ge).unwrap();
        lp.deliver(4, &ge).unwrap();
        lp.deliver(4, &bad).unwrap();
        let want = lp.peers[0].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap();
        assert!(want.boxes.contains_key(&ek) && want.history.contains_key(&hk));
        for r in [3, 4] {
            assert_eq!(lp.peers[r].engine.roster(&t).get(&c).map(|x| x.role), Some(Role::Read), "the grant itself is a valid may-grant grant");
            assert_eq!(lp.peers[r].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap(), want, "receiver {r}");
        }
    }
    // spec/permissions.md §2, §5.2: an earlier grant on the same grant, arriving late, leaves an
    // may-grant grant unapplied, its boxes with no exemption: judged again though its author's roles
    // did not move, as where they came in the other order.
    #[test]
    fn may_grant_grant_overtaken_on_its_grant_any_order_spec_perm_2() {
        let mut lp = LocalPeer::fresh(5, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        // 0 admin, 1 may-grant holder, 2 grantee, 3 and 4 receivers
        let (a, b, e) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid(), lp.peers[2].engine.tid());
        let t = thing(&mut lp, a);
        let read = ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &b, &ct::Grant { may_grant: true, ..read.clone() }).unwrap();
        lp.sync_all().unwrap();
        let by_admin = *lp.peers[0].engine.grant(&t, &e, &read).unwrap().commits.last().unwrap();
        let by_admin = lp.peers[0].engine.package(&by_admin).unwrap().unwrap();
        lp.advance(1000);
        let id = *lp.peers[1].engine.grant(&t, &e, &read).unwrap().commits.last().unwrap();
        let by_may_grant = lp.peers[1].engine.package(&id).unwrap().unwrap();
        lp.deliver(3, &by_may_grant).unwrap();
        assert!(lp.peers[3].engine.grant_write_applied(&t, &id), "applied while alone");
        lp.deliver(3, &by_admin).unwrap();
        lp.deliver(4, &by_admin).unwrap();
        lp.deliver(4, &by_may_grant).unwrap();
        let secrets = osis_base::Ak::new("secrets.0").unwrap();
        for r in [3, 4] {
            assert!(!lp.peers[r].engine.grant_write_applied(&t, &id), "receiver {r}");
        }
        assert_eq!(lp.peers[3].engine.body_valid(&id, &t, &secrets), lp.peers[4].engine.body_valid(&id, &t, &secrets));
        assert_eq!(lp.peers[3].engine.get_typed(&t, &ct::SECRETS).unwrap(), lp.peers[4].engine.get_typed(&t, &ct::SECRETS).unwrap());
    }
    // spec/permissions.md §2, §5.1 step 4: a late grant makes an may-grant holder an admin earlier,
    // so its write on another's grant turns from a may-grant grant (no audit) into an audited write
    // (restores what the holder gave up, lowers): the grant's value is the same, the holder's
    // write falls, as where the grant came first.
    #[test]
    fn may_grant_grant_turned_audited_any_order_spec_perm_5_1() {
        let mut lp = LocalPeer::fresh(5, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        // 0 admin, 1 may-grant holder, 2 holder, 3 and 4 readers receiving
        let (a, b, h) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid(), lp.peers[2].engine.tid());
        let ak = osis_base::Ak::new("x:a.0").unwrap();
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, a);
        m.set(t, &ak, &Value::Int(1)).unwrap();
        lp.peers[0].commit(m).unwrap();
        lp.hold(t);
        // random epochs: the grant of admin below rotates nothing beside its grant write
        crate::rotation::tests::rotate_random(&mut lp, 0, t, &osis_keys::ROLES.into_iter().collect());
        let read = ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &b, &ct::Grant { may_grant: true, ..read.clone() }).unwrap();
        lp.peers[0].engine.grant(&t, &h, &ct::Grant { role: Role::Write, ..read.clone() }).unwrap();
        for r in [3, 4] {
            let who = lp.peers[r].engine.tid();
            lp.peers[0].engine.grant(&t, &who, &read).unwrap();
        }
        lp.hold(t);
        lp.sync_all().unwrap();
        // the holder writes (no one hears yet), then gives its grant up
        lp.advance(1000);
        let mut m = Mutation::new();
        m.set(t, &ak, &Value::Int(2)).unwrap();
        let write = lp.peers[2].commit(m).unwrap().unwrap();
        let write = lp.peers[2].engine.package(&write).unwrap().unwrap();
        lp.advance(1000);
        let left = crate::flows::Lowering { holder: h, new: None, retain: None };
        let left = *lp.peers[2].engine.lower(&t, &left).unwrap().commits.last().unwrap();
        let left = lp.peers[2].engine.package(&left).unwrap().unwrap();
        lp.deliver(1, &left).unwrap();
        lp.advance(1000);
        let to_admin = *lp.peers[0].engine.grant(&t, &b, &ct::Grant { role: Role::Admin, ..read.clone() }).unwrap().commits.last().unwrap();
        let to_admin = lp.peers[0].engine.package(&to_admin).unwrap().unwrap();
        lp.advance(1000);
        // a may-grant grant at its author, which has heard neither the write nor the rise
        // (by hand: an honest writer waits for the rotation; the walk does not care)
        let mut m = Mutation::new();
        crate::flows::put_grant(&mut m, t, h, &read).unwrap();
        m.unchecked = true;
        lp.peers[1].engine.core.skip_writer_rules = true;
        let again = lp.peers[1].commit(m).unwrap().unwrap();
        lp.peers[1].engine.core.skip_writer_rules = false;
        let again = lp.peers[1].engine.package(&again).unwrap().unwrap();
        let id = write.id;
        for pk in [&write, &left, &again] {
            lp.deliver(3, pk).unwrap();
        }
        assert_eq!(lp.peers[3].engine.body_valid(&id, &t, &ak), Some(true), "no audit yet");
        lp.deliver(3, &to_admin).unwrap();
        for pk in [&to_admin, &write, &left, &again] {
            lp.deliver(4, pk).unwrap();
        }
        for r in [3, 4] {
            assert_eq!(lp.peers[r].engine.body_valid(&id, &t, &ak), Some(false), "receiver {r}");
        }
    }
    // spec/permissions.md §2: a may-grant grant's `secrets.0` entries are new, created by its own
    // delta. A record claiming the grantee's key at another holder's entry dot would merge into
    // that entry (the stored key wins), overwriting its box: not a put, no may-grant exemption.
    #[test]
    fn may_grant_grant_foreign_entry_dot_rejected_spec_perm_2() {
        use osis_crdt::{DeltaBuilder, Dot, Encoding, SlotRef, Op, PathOp, PathSeg, Source, Writer};
        use osis_schema::Codec;
        fn box_entries(f: &osis_crdt::Fragment) -> Vec<(Dot, Option<Value>)> {
            let Some(SlotRef::Frag(osis_crdt::Fragment::Struct(st))) = f.slot(Encoding::Struct) else { return Vec::new() };
            let Some(SlotRef::Frag(osis_crdt::Fragment::Map(m))) = st.field(0).and_then(|x| x.slot(Encoding::Map)) else { return Vec::new() };
            m.entries().map(|(d, _, k, _)| (d.clone(), k.cloned())).collect()
        }
        let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (a, b, g) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid(), lp.peers[2].engine.tid());
        let t = thing(&mut lp, a);
        let read = ct::Grant { role: Role::Read, until: None, may_grant: true, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &b, &read).unwrap();
        let ak = osis_base::Ak::new("secrets.0").unwrap();
        let st = lp.peers[0].engine.state(&t, &ak).unwrap().unwrap();
        let s = lp.peers[0].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap();
        // the admin's own box entry
        let (a_dot, a_key) = box_entries(&st).into_iter().find_map(|(d, k)| Some((d, ct::BoxKey::from_value(&k?).ok().filter(|k| k.holder == osis_base::Weak(a))?))).unwrap();
        let bx = s.boxes.get(&a_key).unwrap().clone();
        let g_key = ct::BoxKey { holder: osis_base::Weak(g), role: Role::Read, epoch: a_key.epoch.clone() };
        let schema = osis_schema::core_schema();
        let view = schema.view("secrets.0").unwrap();
        let ts = osis_base::Ts::make(Time(1_700_000_000_100), 0).unwrap();
        let mut builder = DeltaBuilder::new(&st, Writer::new(ts, Source::session(osis_crdt::Session { node: b, nonce: [0; osis_crdt::SESSION_NONCE_LEN] }), 1));
        builder.apply(&PathOp { path: vec![PathSeg::Field(0), PathSeg::Key(g_key.to_value())], op: Op::Put(bx.to_value()) }, &view).unwrap();
        let (d, range) = builder.finish().unwrap();
        let own = crate::engine::Owned::Range { src: Source::session(osis_crdt::Session { node: b, nonce: [0; osis_crdt::SESSION_NONCE_LEN] }), lo: range.lo, hi: range.hi };
        let granted = std::collections::BTreeMap::from([((t, g), Role::Read)]);
        assert!(super::super::validity::grantee_boxes_only(&t, &d, &granted, None, &own), "an honest put");
        // the same put written at the admin's entry dot
        let mut builder = DeltaBuilder::new(&st, Writer::new(ts, a_dot.src.clone(), a_dot.ctr));
        builder.apply(&PathOp { path: vec![PathSeg::Field(0), PathSeg::Key(g_key.to_value())], op: Op::Put(bx.to_value()) }, &view).unwrap();
        let (forged, _) = builder.finish().unwrap();
        assert_eq!(box_entries(&forged).remove(0).0, a_dot);
        assert!(!super::super::validity::grantee_boxes_only(&t, &forged, &granted, None, &own), "a write into the admin's entry");
    }
    // spec/permissions.md §2: the may-grant exemption is for an applied may-grant grant's boxes. A
    // reader pairing its own removal (which always applies) with a put that fails gets no
    // exemption: its boxes for the failed grantee and its history boxes are judged as its own
    // `secrets.0` write (admin), invalid. A redemption-shaped grant by an may-grant holder stays valid.
    #[test]
    fn self_removal_beside_failing_grant_no_exemption_spec_perm_2() {
        use osis_base::Tid;
        use osis_crdt::{Op, PathOp};
        let mut lp = LocalPeer::fresh(4, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let tid = |lp: &mut LocalPeer, i: usize| lp.peers[i].engine.tid();
        let (a, r, z, g) = (tid(&mut lp, 0), tid(&mut lp, 1), tid(&mut lp, 2), tid(&mut lp, 3));
        let t = thing(&mut lp, a);
        let read = ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &r, &read).unwrap();
        lp.sync_all().unwrap();
        let before = lp.peers[0].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap();
        let (rk, rb) = before.boxes.iter().find(|(k, _)| k.holder == osis_base::Weak(r)).map(|(k, v)| (k.clone(), v.clone())).unwrap();
        let zk = ct::BoxKey { holder: osis_base::Weak(z), role: Role::Admin, epoch: rk.epoch.clone() };
        let hk = ct::HistoryKey { role: Role::Admin, epoch: rk.epoch.clone() };
        let commit = |lp: &mut LocalPeer, who: Tid, grant: ct::Grant, i: usize| {
            let mut m = Mutation::new();
            m.op(t, &ct::ROLES, PathOp { path: Vec::new(), op: Op::Remove(Value::Weak(lp.peers[i].engine.tid())) }).unwrap();
            crate::flows::put_grant(&mut m, t, who, &grant).unwrap();
            let k = ct::BoxKey { holder: osis_base::Weak(who), role: grant.role, ..zk.clone() };
            let h = ct::HistoryKey { role: grant.role, ..hk.clone() };
            let w = osis_keys::SecretsWrite { boxes: [(k, rb.clone())].into_iter().collect(), history: [(h, vec![0; 48])].into_iter().collect(), ..Default::default() };
            crate::flows::put_secrets(&mut m, t, &w, true).unwrap();
            m.unchecked = true;
            lp.peers[i].engine.core.skip_writer_rules = true;
            let id = lp.peers[i].commit(m).unwrap().unwrap();
            lp.peers[i].engine.core.skip_writer_rules = false;
            let pk = lp.peers[i].engine.package(&id).unwrap().unwrap();
            lp.deliver(0, &pk).unwrap();
            let h = lp.peers[0].engine.header(&id).unwrap();
            let si = h.aspects.iter().position(|x| x.ak.as_str() == "secrets.0").unwrap();
            lp.peers[0].engine.core.ix.commits.get(&id).unwrap().valid()[si]
        };
        // the reader's self-removal plus a put of z at admin (no authority: fails)
        assert!(!commit(&mut lp, z, ct::Grant { role: Role::Admin, ..read.clone() }, 1), "no exemption beside a failing put");
        assert_eq!(lp.peers[0].engine.roster(&t).get(&z), None);
        assert!(!lp.peers[0].engine.roster(&t).contains_key(&r), "the self-removal applies");
        let s = lp.peers[0].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap();
        assert!(!s.boxes.contains_key(&zk) && s.history.get(&hk) != Some(&vec![0; 48]));
        // honest shape: an may-grant holder's grant of g plus its own removal (a redemption)
        lp.peers[0].engine.grant(&t, &z, &ct::Grant { may_grant: true, ..read.clone() }).unwrap();
        lp.sync_all().unwrap();
        assert!(commit(&mut lp, g, ct::Grant { role: Role::Read, ..read.clone() }, 2), "an applied may-grant grant's boxes");
        assert_eq!(lp.peers[0].engine.roster(&t).get(&g).map(|e| e.role), Some(Role::Read));
    }
}

mod keys_tests {
    #![allow(clippy::unwrap_used)]
    use super::thing;
    use crate::local_peer::LocalPeer;
    use crate::Mutation;
    use osis_base::{Role, Value, Time};
    use osis_crdt::{Op, PathOp, PathSeg};
    use osis_schema::core_types as ct;
    use osis_schema::Codec;

    // spec/permissions.md §1 (role-class by admins), §3: a `keys.0` field other than the read,
    // write and sync keysets and box records is an admin's to write. A writer's write of the admin keyset is invalid.
    #[test]
    fn writer_cannot_write_admin_keys_fields_spec_crypto_3() {
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let me = lp.peers[0].engine.tid();
        let w = lp.peers[1].engine.tid();
        let t = thing(&mut lp, me);
        lp.peers[0].engine.grant(&t, &w, &ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        lp.sync_all().unwrap();
        assert_eq!(lp.peers[1].engine.role_on(&t), Some(Role::Write));
        let before = lp.peers[0].engine.get_typed(&t, &ct::KEYS).unwrap().unwrap();
        let mut m = Mutation::new();
        m.op(t, &ct::KEYS, PathOp { path: vec![PathSeg::Field(2)], op: Op::Set(None::<ct::Keyset>.to_value()) }).unwrap();
        assert!(lp.peers[1].commit(m.clone()).is_err(), "refused writer-side");
        lp.peers[1].engine.core.skip_writer_rules = true;
        lp.peers[1].commit(m).unwrap().unwrap();
        lp.peers[1].engine.core.skip_writer_rules = false;
        lp.sync_all().unwrap();
        assert_eq!(lp.peers[0].engine.get_typed(&t, &ct::KEYS).unwrap().unwrap(), before);
        // spec/permissions.md §3: a writer rotates read and write only; an admin history box is
        // an admin's write
        let e = lp.peers[0].engine.epochs(&t).unwrap().admin.newest().unwrap();
        let hk = ct::HistoryKey { role: Role::Admin, epoch: osis_keys::aspects::to_schema(&e) };
        let mut m = Mutation::new();
        m.op(t, &ct::SECRETS, PathOp { path: vec![PathSeg::Field(1), PathSeg::Key(hk.to_value())], op: Op::Set(Value::Bytes(vec![0; 48])) }).unwrap();
        assert!(lp.peers[1].commit(m.clone()).is_err(), "refused writer-side");
        lp.peers[1].engine.core.skip_writer_rules = true;
        lp.peers[1].commit(m).unwrap().unwrap();
        lp.peers[1].engine.core.skip_writer_rules = false;
        lp.sync_all().unwrap();
        let s = lp.peers[0].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap();
        assert_ne!(s.history.get(&hk), Some(&vec![0; 48]));
    }

    /// Peer 1 commits `m` past the writer-side rules (they refuse it first).
    fn force(lp: &mut LocalPeer, i: usize, mut m: Mutation) {
        assert!(lp.peers[i].commit(m.clone()).is_err(), "refused writer-side");
        m.unchecked();
        lp.peers[i].engine.core.skip_writer_rules = true;
        lp.peers[i].commit(m).unwrap().unwrap();
        lp.peers[i].engine.core.skip_writer_rules = false;
    }

    // spec/permissions.md §3 (who rotates; a write or reset of the whole value),
    // spec/crypto.md §3: a write or reset of the whole `keys.0` or `secrets.0` value replaces the
    // admin fields and every box: an admin's write, invalid from a writer
    #[test]
    fn writer_cannot_replace_keys_or_secrets_spec_perm_3() {
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let me = lp.peers[0].engine.tid();
        let w = lp.peers[1].engine.tid();
        let t = thing(&mut lp, me);
        lp.peers[0].engine.grant(&t, &w, &ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        lp.sync_all().unwrap();
        let keys = lp.peers[0].engine.get_typed(&t, &ct::KEYS).unwrap().unwrap();
        let secrets = lp.peers[0].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap();
        for ak in ["keys.0", "secrets.0"] {
            let mut m = Mutation::new();
            m.set(t, &osis_base::Ak::new(ak).unwrap(), &Value::Int(1)).unwrap();
            force(&mut lp, 1, m);
        }
        // a root reset with writer fields only
        let mut k = keys.clone();
        k.admin = None;
        let mut m = Mutation::new();
        m.replace(t, &ct::KEYS, &k).unwrap();
        force(&mut lp, 1, m);
        lp.sync_all().unwrap();
        assert_eq!(lp.peers[0].engine.get_typed(&t, &ct::KEYS).unwrap().unwrap(), keys);
        assert_eq!(lp.peers[0].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap(), secrets);
    }

    // spec/permissions.md §5.2: a compaction snapshot of `keys.0` or `secrets.0` needs admin (the
    // strictest role a write it carries could need). Else a writer's `keys.0` snapshot carrying a
    // forged admin keyset under a dot nobody holds joined at every receiver, and later admin
    // secrets were sealed to the writer.
    #[test]
    fn writer_snapshot_of_keys_invalid_spec_perm_5_2() {
        use osis_crdt::{DeltaBuilder, Source, Writer};
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let me = lp.peers[0].engine.tid();
        let w = lp.peers[1].engine.tid();
        let t = thing(&mut lp, me);
        lp.peers[0].engine.grant(&t, &w, &ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        lp.sync_all().unwrap();
        let keys_ak = osis_base::Ak::new("keys.0").unwrap();
        let before = lp.peers[0].engine.get_typed(&t, &ct::KEYS).unwrap().unwrap();
        assert!(matches!(lp.peers[1].engine.snapshot(&t, &keys_ak), Err(crate::Error::Permission { .. })), "refused writer-side");
        // the writer's state with a forged admin keyset (its write keyset, no write key) under a
        // dot nobody holds
        let mut forged = before.write.clone().unwrap();
        forged.key = None;
        assert_ne!(Some(&forged), before.admin.as_ref());
        let st = lp.peers[1].engine.state(&t, &keys_ak).unwrap().unwrap();
        let ts = lp.peers[1].engine.core.hlc.next();
        let view = osis_schema::core_schema().view("keys.0").unwrap();
        let mut builder = DeltaBuilder::new(&st, Writer::new(ts, Source::commit(osis_base::CommitId([7; 32])), 1));
        builder.apply(&PathOp { path: vec![PathSeg::Field(2)], op: Op::Set(Some(forged.clone()).to_value()) }, &view).unwrap();
        let (d, _) = builder.finish().unwrap();
        let mut st = st.clone();
        st.join(d);
        // a state no held body gives (`apply::check_rebuilt` would refuse it)
        let snap = lp.peers[1]
            .engine
            .run(|tx| {
                tx.core.unchecked_tx = true;
                tx.core.skip_writer_rules = true;
                tx.core.states.insert((t, keys_ak.clone()), Some(st));
                let snap = crate::retention::write_snapshot(tx, &t, &keys_ak, false);
                tx.core.skip_writer_rules = false;
                snap
            })
            .unwrap()
            .unwrap();
        let pk = lp.peers[1].engine.package(&snap).unwrap().unwrap();
        lp.deliver(0, &pk).unwrap();
        assert!(!lp.peers[0].engine.core.ix.commits.get(&snap).unwrap().valid()[0], "a writer's keys.0 snapshot is invalid");
        assert_eq!(lp.peers[0].engine.get_typed(&t, &ct::KEYS).unwrap().unwrap(), before);
    }

    // spec/permissions.md §3, spec/crdt.md §5.6: writers W1 and W2 both remove read box X; the
    // admin compacts after W1, drops X's creation and W1's body, then gets W2. A removal carries
    // X's key, so W2 needs the read role wherever it is judged: valid at open, after a rebuild
    // and at every node.
    #[test]
    fn secrets_removal_dropped_creation_open_equals_rebuild() {
        let mut lp = LocalPeer::fresh(4, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let tid = |lp: &mut LocalPeer, i: usize| lp.peers[i].engine.tid();
        let (me, w1, w2, r) = (tid(&mut lp, 0), tid(&mut lp, 1), tid(&mut lp, 2), tid(&mut lp, 3));
        let t = thing(&mut lp, me);
        let we = ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &w1, &we).unwrap();
        lp.peers[0].engine.grant(&t, &w2, &we).unwrap();
        let g = *lp.peers[0].engine.grant(&t, &r, &ct::Grant { role: Role::Read, ..we.clone() }).unwrap().commits.last().unwrap();
        lp.sync_all().unwrap();
        let rk = lp.peers[0].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap().boxes.keys().find(|k| k.holder == osis_base::Weak(r)).unwrap().clone();
        let rm = |lp: &mut LocalPeer, i: usize| {
            let mut m = Mutation::new();
            m.op(t, &ct::SECRETS, PathOp { path: vec![PathSeg::Field(0)], op: Op::Remove(rk.to_value()) }).unwrap();
            let id = lp.peers[i].commit(m).unwrap().unwrap();
            (id, lp.peers[i].engine.package(&id).unwrap().unwrap())
        };
        let (c1, p1) = rm(&mut lp, 1);
        let (c2, p2) = rm(&mut lp, 2);
        lp.deliver(0, &p1).unwrap();
        let secrets = osis_base::Ak::new("secrets.0").unwrap();
        lp.peers[0].engine.snapshot(&t, &secrets).unwrap().unwrap();
        lp.peers[0].engine.drop_body(&g, &t, &secrets).unwrap();
        lp.peers[0].engine.drop_body(&c1, &t, &secrets).unwrap();
        lp.deliver(0, &p2).unwrap();
        let v = |lp: &LocalPeer| lp.peers[0].engine.core.ix.commits.get(&c2).unwrap().valid()[0];
        assert!(v(&lp), "a writer's removal of a read box");
        let d0 = lp.peers[0].engine.index_digest();
        lp.peers[0].engine.rebuild_index().unwrap();
        assert!(v(&lp), "rebuilt alike");
        // the whole index alike: what dropped bodies noted went with them, or is in their records
        assert_eq!(d0.first_diff(&lp.peers[0].engine.index_digest()), None);
        lp.sync_all().unwrap();
        let want = lp.peers[0].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap();
        assert!(!want.boxes.contains_key(&rk));
        for i in 0..4 {
            assert!(lp.peers[i].engine.core.ix.commits.get(&c2).unwrap().valid()[0], "peer {i}");
            assert_eq!(lp.peers[i].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap(), want, "peer {i}");
        }
    }

    // spec/crypto.md §4 (Carried: a keyset's rotation commit; held keyset), spec/commits.md §5:
    // admin P rotates read (removing R); the mint admin grants X at that epoch, compacts and drops P's
    // rotation bodies. The epoch's introducer stays P's rotation (not the later grant), at open and
    // after a rebuild; the keyset stays held.
    #[test]
    fn dropped_rotation_keeps_its_epoch_intro_spec_crypto_4() {
        let mut lp = LocalPeer::fresh(4, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let tid = |lp: &mut LocalPeer, i: usize| lp.peers[i].engine.tid();
        let (me, p, r, x) = (tid(&mut lp, 0), tid(&mut lp, 1), tid(&mut lp, 2), tid(&mut lp, 3));
        let t = thing(&mut lp, me);
        let e = |role| ct::Grant { role, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &p, &e(Role::Admin)).unwrap();
        lp.peers[0].engine.grant(&t, &r, &e(Role::Read)).unwrap();
        lp.sync_all().unwrap();
        let rot = lp.peers[1].engine.lower(&t, &crate::flows::Lowering { holder: r, new: None, retain: None }).unwrap().commits;
        lp.sync_all().unwrap();
        let ep = lp.peers[0].engine.core.epochs(&t).unwrap().role(Role::Read).newest().unwrap();
        let intro = |lp: &LocalPeer| lp.peers[0].engine.core.ix.epoch_intro.get(&(t, Role::Read, ep)).map(|v| v.1);
        let p = rot.iter().copied().find(|c| lp.peers[0].engine.core.ix.commits.contains_key(c));
        assert!(p.is_some());
        assert_eq!(intro(&lp), p);
        lp.peers[0].engine.grant(&t, &x, &e(Role::Read)).unwrap();
        for k in ["secrets.0", "keys.0"] {
            let k = osis_base::Ak::new(k).unwrap();
            lp.peers[0].engine.snapshot(&t, &k).unwrap().unwrap();
            for c in &rot {
                if lp.peers[0].engine.body_not_dropped(c, &t, &k) {
                    lp.peers[0].engine.drop_body(c, &t, &k).unwrap();
                }
            }
        }
        assert!(rot.iter().any(|c| !lp.peers[0].engine.body_not_dropped(c, &t, &osis_base::Ak::new("secrets.0").unwrap())), "rotation body dropped");
        assert_eq!(intro(&lp), p, "the rotation, not the later grant");
        let d0 = lp.peers[0].engine.index_digest();
        lp.peers[0].engine.rebuild_index().unwrap();
        assert_eq!(intro(&lp), p, "rebuilt");
        assert_eq!(d0.first_diff(&lp.peers[0].engine.index_digest()), None);
        assert!(lp.peers[0].engine.core.ix.keysets.contains_key(&(t, Role::Read, ep)), "held keyset kept");
    }

    // spec/permissions.md §3, spec/crypto.md §4: a writer rotates read and write only. A removal
    // carries its entry's key and acts only on the entry of that key (spec/crdt.md §5.6), so it
    // needs the role its key names: a writer's removal of admin boxes and admin history boxes is
    // invalid; its removal of a read box is valid, also where it arrives before the box, which
    // it then removes on arrival.
    #[test]
    fn writer_cannot_remove_admin_boxes_spec_perm_3() {
        let mut lp = LocalPeer::fresh(4, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let tid = |lp: &mut LocalPeer, i: usize| lp.peers[i].engine.tid();
        let (me, w, r) = (tid(&mut lp, 0), tid(&mut lp, 1), tid(&mut lp, 3));
        let t = thing(&mut lp, me);
        lp.peers[0].engine.grant(&t, &w, &ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        lp.sync_all().unwrap();
        let before = lp.peers[0].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap();
        let mut m = Mutation::new();
        let admin: Vec<_> = before.boxes.keys().filter(|k| k.role == Role::Admin).cloned().collect();
        let hist: Vec<_> = before.history.keys().filter(|k| k.role == Role::Admin).cloned().collect();
        assert!(!admin.is_empty() && !hist.is_empty());
        for k in &admin {
            m.op(t, &ct::SECRETS, PathOp { path: vec![PathSeg::Field(0)], op: Op::Remove(k.to_value()) }).unwrap();
        }
        for k in &hist {
            m.op(t, &ct::SECRETS, PathOp { path: vec![PathSeg::Field(1)], op: Op::Remove(k.to_value()) }).unwrap();
        }
        force(&mut lp, 1, m);
        lp.sync_all().unwrap();
        for i in [0, 2] {
            assert_eq!(lp.peers[i].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap(), before, "peer {i}");
        }
        // a read box: the writer may remove it, judged alike before and after its grant arrives
        let grant = *lp.peers[0].engine.grant(&t, &r, &ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None }).unwrap().commits.last().unwrap();
        let grant = lp.peers[0].engine.package(&grant).unwrap().unwrap();
        lp.deliver(1, &grant).unwrap();
        let rk = lp.peers[1].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap().boxes.keys().find(|k| k.holder == osis_base::Weak(r)).unwrap().clone();
        let mut m = Mutation::new();
        m.op(t, &ct::SECRETS, PathOp { path: vec![PathSeg::Field(0)], op: Op::Remove(rk.to_value()) }).unwrap();
        let id = lp.peers[1].commit(m).unwrap().unwrap();
        let rm = lp.peers[1].engine.package(&id).unwrap().unwrap();
        lp.deliver(2, &rm).unwrap();
        assert!(lp.peers[2].engine.core.ix.commits.get(&id).unwrap().valid()[0], "a read box's removal, before the box");
        lp.deliver(2, &grant).unwrap();
        assert!(lp.peers[2].engine.core.ix.commits.get(&id).unwrap().valid()[0], "and after it");
        lp.deliver(0, &rm).unwrap();
        for i in [0, 1, 2] {
            assert!(!lp.peers[i].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap().boxes.contains_key(&rk), "peer {i}");
        }
    }

    // spec/permissions.md §3, spec/crdt.md §5.6: a `secrets.0` removal's role is its record's
    // key's, whatever entry holds its dot (an equivocated or forged key acts only on the entry
    // of that key); a key-erased removal resets every record of its dot: admin
    #[test]
    fn secrets_removal_role_from_its_key_spec_perm_3() {
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let me = lp.peers[0].engine.tid();
        let t = thing(&mut lp, me);
        let wt = lp.peers[1].engine.tid();
        lp.peers[0].engine.grant(&t, &wt, &ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        let s = lp.peers[0].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap();
        let admin = s.boxes.keys().find(|k| k.role == Role::Admin).unwrap().clone();
        let read = ct::BoxKey { role: Role::Read, ..admin.clone() };
        let src = osis_crdt::Source::session(osis_crdt::Session { node: lp.peers[1].engine.tid(), nonce: [0; osis_crdt::SESSION_NONCE_LEN] });
        let w = osis_crdt::Writer::new(osis_base::Ts::make(Time(1_700_000_000_000), 0).unwrap(), src.clone(), 1).keyed_removals(true);
        let dot = osis_crdt::Dot::new(osis_crdt::Source::session(osis_crdt::Session { node: me, nonce: [0; osis_crdt::SESSION_NONCE_LEN] }), 3);
        let rm = |k: Option<&ct::BoxKey>| {
            let f = match k {
                Some(k) => osis_crdt::reset_entries(&w, &[(dot.clone(), k.to_value())]),
                None => osis_crdt::reset_entries(&w.clone().keyed_removals(false), &[(dot.clone(), Value::Int(0))]),
            };
            osis_crdt::Fragment::wrap(&[(osis_crdt::Step::Field(0), None, None)], f)
        };
        assert_eq!(super::super::validity::secrets_role(&rm(Some(&read))), Role::Write, "a read box's removal: at least write");
        assert_eq!(super::super::validity::secrets_role(&rm(Some(&admin))), Role::Admin);
        assert_eq!(super::super::validity::secrets_role(&rm(None)), Role::Admin, "key-erased");
        // the decoded-secrets fast path never reads a reset key as gone: it may have another
        // live entry on a page the join did not load (a box read as gone that the state held)
        let state = rm(Some(&read));
        assert!(!super::super::keys::secrets_patch(&mut ct::Secrets::default(), &rm(Some(&read)), &state), "a removal reading as gone is decoded, not patched");
    }

    // spec/permissions.md §2: a may-grant grant carries the grantee's boxes only; a write of the
    // whole `secrets.0` value is no grantee's box
    #[test]
    fn may_grant_grant_cannot_replace_secrets_spec_perm_2() {
        let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let me = lp.peers[0].engine.tid();
        let (b, c) = (lp.peers[1].engine.tid(), lp.peers[2].engine.tid());
        let t = thing(&mut lp, me);
        lp.peers[0].engine.grant(&t, &b, &ct::Grant { role: Role::Read, until: None, may_grant: true, retain: false, floor: None }).unwrap();
        lp.sync_all().unwrap();
        let secrets = lp.peers[0].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap();
        let mut m = Mutation::new();
        crate::flows::put_grant(&mut m, t, c, &ct::Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        m.set(t, &osis_base::Ak::new("secrets.0").unwrap(), &Value::Int(1)).unwrap();
        force(&mut lp, 1, m);
        lp.sync_all().unwrap();
        assert_eq!(lp.peers[0].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap(), secrets);
    }

    // spec/permissions.md §3: a writer judges its own `keys.0` and `secrets.0` deltas by the
    // role its receivers judge them by (`rotation_required`), refused before anything applies,
    // naming that role
    #[test]
    fn writer_refuses_rotation_receivers_hold_invalid_spec_perm_3() {
        let mut lp = LocalPeer::fresh(2, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let me = lp.peers[0].engine.tid();
        let t = thing(&mut lp, me);
        let wt = lp.peers[1].engine.tid();
        lp.peers[0].engine.grant(&t, &wt, &ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None }).unwrap();
        lp.sync_all().unwrap();
        let secrets = osis_base::Ak::new("secrets.0").unwrap();
        let keys = osis_base::Ak::new("keys.0").unwrap();
        let before = (lp.peers[1].engine.get(&t, &secrets).unwrap(), lp.peers[1].engine.get(&t, &keys).unwrap());
        // a removal of the admin's box; a reset of `keys.0`'s box records (field 8)
        let s = lp.peers[1].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap();
        let admin = s.boxes.keys().find(|k| k.role == Role::Admin).unwrap().to_value();
        let unbox = PathOp { path: vec![osis_crdt::PathSeg::Field(0)], op: osis_crdt::Op::Remove(admin) };
        let reset = PathOp { path: vec![osis_crdt::PathSeg::Field(crate::flows::SEALED)], op: osis_crdt::Op::Set(Value::Map(Default::default())) };
        for (ak, op) in [(&secrets, unbox), (&keys, reset)] {
            let mut m = Mutation::new();
            m.op(t, ak, op).unwrap();
            let r = lp.peers[1].engine.write(m);
            assert!(matches!(r, Err(crate::Error::Permission { needs: Role::Admin, .. })), "{ak}: {r:?}");
        }
        assert_eq!((lp.peers[1].engine.get(&t, &secrets).unwrap(), lp.peers[1].engine.get(&t, &keys).unwrap()), before, "nothing applied");
    }
}

mod close_tests {
    #![allow(clippy::unwrap_used)]
    use super::thing;
    use crate::local_peer::LocalPeer;
    use crate::Mutation;
    use osis_base::{CommitId, Role, Tid, Time, Value};
    use osis_schema::core_types as ct;

    /// Peer 0 makes X and the actor G, grants G write on X (`via`: on the actor H holding write
    /// on X) and peer 1 write on G, so peer 1 writes X only through G, and peer 2 read on X;
    /// synced. Peer 1 writes X before G's close and after it (peer 0 closing G by `close`, unseen
    /// by peer 1, its write stamped later); synced. X, G, the write before, the close, the write
    /// after.
    fn writes_around_close(via: bool, close: impl FnOnce(&mut LocalPeer, Tid) -> CommitId) -> (LocalPeer, Tid, Tid, [CommitId; 3]) {
        let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (a, b, c) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid(), lp.peers[2].engine.tid());
        let (x, g) = (thing(&mut lp, a), thing(&mut lp, a));
        lp.peers[0].engine.set_actor(&g, true).unwrap();
        let write = ct::Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None };
        let on = match via {
            true => {
                let h = thing(&mut lp, a);
                lp.peers[0].engine.set_actor(&h, true).unwrap();
                lp.peers[0].engine.grant(&x, &h, &write).unwrap();
                h
            }
            false => x,
        };
        lp.peers[0].engine.grant(&on, &g, &write).unwrap();
        lp.peers[0].engine.grant(&g, &b, &write).unwrap();
        lp.peers[0].engine.grant(&x, &c, &ct::Grant { role: Role::Read, ..write }).unwrap();
        lp.sync_all().unwrap();
        let before = put(&mut lp, 1, x, 2);
        lp.sync_all().unwrap();
        let closing = close(&mut lp, g);
        lp.advance(1_000);
        let after = put(&mut lp, 1, x, 3);
        lp.sync_all().unwrap();
        (lp, x, g, [before, closing, after])
    }

    fn unmake(lp: &mut LocalPeer, g: Tid) -> CommitId {
        lp.peers[0].engine.set_actor(&g, false).unwrap().commits[0]
    }

    fn put(lp: &mut LocalPeer, i: usize, x: Tid, v: i64) -> CommitId {
        let mut m = Mutation::new();
        m.set(x, &osis_base::Ak::new("x:a.0").unwrap(), &Value::Int(v)).unwrap();
        lp.peers[i].commit(m).unwrap().unwrap()
    }

    fn valid(lp: &LocalPeer, i: usize, c: &CommitId) -> bool {
        lp.peers[i].engine.core.ix.commits.get(c).unwrap_or_else(|| panic!("peer {i} holds {c:?}")).valid().iter().all(|v| *v)
    }

    // spec/permissions.md §1 Close, spec/crypto.md §3 Actors: an un-making closes its thing: a
    // write through it stamped after the close is invalid at every node, one stamped before stands,
    // and the un-making applies. Failed when the walk read no `actor.0` part as a closing part.
    #[test]
    fn a_write_through_an_unmade_holder_after_its_close_is_invalid_spec_perm_1() {
        let (lp, _, g, [before, unmaking, after]) = writes_around_close(false, unmake);
        for i in 0..3 {
            assert!(valid(&lp, i, &before), "peer {i}: the write before the close stands");
            assert!(valid(&lp, i, &unmaking), "peer {i}: the un-making applies");
            assert!(!valid(&lp, i, &after), "peer {i}: the write after the close is invalid");
            assert!(!lp.peers[i].engine.core.is_actor(&g), "peer {i}: G is no actor");
        }
    }

    // spec/permissions.md §1 Close, §4 (Evidence of a commit: closing parts), §6: a destruction
    // by request closes its thing as an un-making does: a write through it stamped after the close
    // is invalid at every node, peer 2 (reading X alone) by the request X's unit carries with the
    // destroyed G (`send_certificates`: the harness's sync sends the request as G's commit, which
    // peer 2, holding G outside its node closure, does not keep).
    #[test]
    fn a_write_through_a_destroyed_holder_after_its_close_is_invalid_spec_perm_1() {
        let (mut lp, x, g, [before, _, after]) = writes_around_close(false, |lp, g| {
            let e = &mut lp.peers[0].engine;
            let mut m = Mutation::new();
            let now = e.now();
            m.set(g, &ct::PURGE, &now).unwrap();
            m.purge(osis_commit::PurgeItem::Aspect { tid: g, ak: ct::CREATED.name() });
            e.commit(m).unwrap().unwrap()
        });
        lp.send_certificates(0, 2, &x).unwrap();
        lp.peers[2].engine.settle_needs().unwrap();
        assert!(lp.peers[0].engine.core.destroyed(&g), "G destroyed");
        for i in 0..3 {
            assert!(valid(&lp, i, &before), "peer {i}: the write before the close stands");
            assert!(!valid(&lp, i, &after), "peer {i}: the write after the close is invalid");
        }
    }

    // spec/permissions.md §1 Close (effective roles read a grant held by a closed thing as nothing
    // after the close only): read at a point before G's un-making, peer 1 holds write on X through
    // G; just before the write after it, and now, it holds nothing. Failed when the grants at a
    // point left out a thing closed later.
    #[test]
    fn roles_before_a_close_keep_the_closed_holders_grants_spec_perm_1() {
        let (lp, x, _, [before, _, after]) = writes_around_close(false, unmake);
        let core = &lp.peers[0].engine.core;
        let b = lp.peers[1].engine.tid();
        let point = |c: &CommitId| core.ix.commits.get(c).map(|m| osis_perm::Point { ts: m.header.ts, node: m.header.signer, commit: *c }).unwrap();
        let tl = core.timelines().get(&x).unwrap();
        assert_eq!(tl.role(&b, &x, osis_perm::At::before(point(&before))), Some(Role::Write), "before the close");
        assert_eq!(tl.role(&b, &x, osis_perm::At::before(point(&after))), None, "after the close");
        assert_eq!(tl.role(&b, &x, osis_perm::At { point: None, ts: None }), None, "now");
    }

    // spec/crypto.md §3 Actors (a node writes `actor.0` true only on a thing not closed; a closed
    // thing is no actor whatever its `actor.0` says): un-making is final. Failed when the writer
    // made a closed thing an actor again and readers took its `actor.0` alone.
    #[test]
    fn unmaking_is_final_spec_crypto_3() {
        let (mut lp, _, g, _) = writes_around_close(false, unmake);
        assert!(lp.peers[0].engine.set_actor(&g, true).is_err(), "the writer refuses to make a closed thing an actor");
        // a node skipping the writer's rule: its `actor.0` true applies, and G stays closed
        let mut m = Mutation::new();
        m.op(g, &ct::ACTOR, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Set(Value::Bool(true)) }).unwrap();
        m.unchecked = true;
        lp.peers[0].engine.core.skip_writer_rules = true;
        lp.peers[0].commit(m).unwrap().unwrap();
        lp.sync_all().unwrap();
        assert_eq!(lp.peers[2].engine.core.ix.actors.get(&g), Some(&true), "G's actor.0 says true");
        assert!(!lp.peers[2].engine.core.is_actor(&g), "G is no actor");
    }

    // spec/permissions.md §1 Close (final: a closed thing is no actor whatever its `actor.0`
    // says): a close applying on its own moves what read whether G is an actor. Peer 1's
    // un-making reaches peers 0 and 2 before peer 2 holds the grant giving peer 1 admin on G
    // (dropped there till then); peer 0's later `actor.0` true keeps G's `actor.0` true at peer 2, so when the grant
    // arrives the close alone moves. Failed when the walk's closes stamped nothing (`Timelines`' closed reads).
    #[test]
    fn a_close_applying_alone_moves_what_read_it_spec_perm_1() {
        let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (a, b) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid());
        let g = thing(&mut lp, a);
        lp.peers[0].engine.set_actor(&g, true).unwrap();
        lp.sync_all().unwrap();
        let admin = ct::Grant { role: Role::Admin, until: None, may_grant: false, retain: false, floor: None };
        let grant = lp.peers[0].engine.grant(&g, &b, &admin).unwrap().commits[0];
        let pk = lp.peers[0].engine.package(&grant).unwrap().unwrap();
        lp.deliver(1, &pk).unwrap();
        let unmaking = unmake_at(&mut lp, 1, g);
        let pk = lp.peers[1].engine.package(&unmaking).unwrap().unwrap();
        lp.deliver(0, &pk).unwrap();
        lp.deliver(2, &pk).unwrap();
        lp.advance(1_000);
        let mut m = Mutation::new();
        m.op(g, &ct::ACTOR, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Set(Value::Bool(true)) }).unwrap();
        m.unchecked = true;
        lp.peers[0].engine.core.skip_writer_rules = true;
        let remade = lp.peers[0].commit(m).unwrap().unwrap();
        let pk = lp.peers[0].engine.package(&remade).unwrap().unwrap();
        lp.deliver(2, &pk).unwrap();
        let kept = crate::engine::Kept::<(), bool>::new("test: is_actor");
        let is_actor = |e: &mut crate::Engine| e.memo(&kept, &(), |e| Ok(e.core.is_actor(&g))).unwrap();
        assert!(is_actor(&mut lp.peers[2].engine), "the un-making dropped: G is an actor");
        let pk = lp.peers[0].engine.package(&grant).unwrap().unwrap();
        lp.deliver(2, &pk).unwrap();
        assert_eq!(lp.peers[2].engine.core.ix.actors.get(&g), Some(&true), "G's actor.0 says true");
        assert!(lp.peers[2].engine.core.closed(&g), "the close applies");
        assert!(!is_actor(&mut lp.peers[2].engine), "G is no actor");
    }

    fn unmake_at(lp: &mut LocalPeer, i: usize, g: Tid) -> CommitId {
        lp.peers[i].engine.set_actor(&g, false).unwrap().commits[0]
    }

    // spec/permissions.md §4 (Evidence of a commit: every closing part on the holder of each grant
    // of its path; Copies: S's cut, its grant-class parts): X's unit carries G's un-making, G
    // holding write on X through H (no holder of X, so no public key record of it goes under X):
    // peer 2, reading X alone, judges the write through G after its close invalid. Failed when no
    // closing part was evidence, and when the evidence cut left it out.
    #[test]
    fn evidence_carries_a_holders_closing_parts_spec_perm_4() {
        let (mut lp, x, g, [before, unmaking, after]) = writes_around_close(true, unmake);
        let ev = lp.peers[0].engine.evidence(&[(x, vec![x])]).unwrap();
        assert!(ev.required(&x).unwrap().contains_key(&(unmaking, g)), "the un-making of G is evidence of X's unit");
        let certs = lp.peers[0].engine.certificates(&crate::sync::Unit::thing(x)).unwrap();
        let ai = lp.peers[0].engine.header(&unmaking).unwrap().aspect_index(&g, "actor.0").unwrap();
        assert!(certs.commits.get(&unmaking).is_some_and(|p| p.contains(&ai)), "X's unit carries its actor.0 part");
        assert!(valid(&lp, 2, &before), "the write before the close stands");
        assert!(!valid(&lp, 2, &after), "the write after the close is invalid");
    }
}
