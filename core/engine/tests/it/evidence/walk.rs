//! The derivation against the real walk (osis-perm `paths`), not the model: a reader holding a
//! unit's bodies plus exactly the copies `Evidence` says it requires judges each body as the node
//! holding everything (spec/permissions.md §4; spec/sync-judgement.md §1). Commits
//! are built by hand with real stated paths, the walk's plain input, with a minimal adapter (`Node`) from it to the derivation's `Part`s.
use osis_base::{Ak, CommitId, Holder, PurgeBy, Role, SignKey, Tid, Ts, Time};
use osis_engine::evidence::{CopyId, Evidence, Kind, Part, Write};
use osis_perm::paths::{Commit, Content, Delta, DeltaClass, GrantWrite, List, Part as PPart, PartKind, Paths, Sides, Source};
use osis_perm::{Grant, WriteId};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const X: u8 = 1;
const Y: u8 = 2;
const K: u8 = 3;
const Q: u8 = 4;
const Z: u8 = 5;
const A: u8 = 10;
const B: u8 = 11;
const D: u8 = 12;
const E: u8 = 13;

fn tid(t: u8) -> Tid {
    let mut b = [0u8; 15];
    b[0] = t;
    Tid::from_bytes(b)
}
fn cid(i: u32) -> CommitId {
    let mut b = [0u8; 32];
    b[..4].copy_from_slice(&i.to_be_bytes());
    CommitId(b)
}
fn ts(t: u64) -> Ts {
    Ts::make(Time(t), 0).unwrap()
}

/// A world: records (thing → mint admin) and commits in writing order.
struct World {
    records: BTreeMap<Tid, Tid>,
    commits: Vec<Commit>,
}

impl World {
    fn new(records: &[(u8, u8)]) -> World {
        World { records: records.iter().map(|&(m, t)| (tid(t), tid(m))).collect(), commits: vec![] }
    }
    fn push(&mut self, t: u64, signer: u8, parts: Vec<PPart>) -> CommitId {
        let id = cid(self.commits.len() as u32 + 1);
        self.commits.push(Commit { id, ts: ts(t), signer: tid(signer), key: own(tid(signer)), parts });
        id
    }
    /// A grant write along the empty path (the signer the target's mint admin, or holding admin
    /// on it directly).
    fn set(&mut self, t: u64, signer: u8, on: u8, holder: u8, role: Option<Role>, frontier: &[CommitId]) -> CommitId {
        let value = role.map(Grant::new);
        // A1's single list: each commit in the leaf of every thing it writes
        let entries = frontier.iter().flat_map(|x| self.commits.iter().filter(move |c| c.id == *x).flat_map(|c| c.parts.iter().map(|p| (p.on, c.id))));
        let frontier = Some(Arc::new(List::new(entries.collect::<Vec<_>>())));
        self.push(t, signer, vec![grant_part(&[], on, holder, value, frontier)])
    }
    fn content(&mut self, t: u64, signer: u8, path: &[u8], on: u8) -> CommitId {
        self.push(t, signer, vec![content_part(path, on)])
    }
    /// The walk's records: each mint admin's, and each signer naming none holding its own key.
    fn holders(&self) -> BTreeMap<Tid, Holder> {
        let mut r: BTreeMap<Tid, Holder> = self.records.iter().map(|(t, m)| (*t, Holder::Thing(*m))).collect();
        for c in &self.commits {
            r.entry(c.signer).or_insert(Holder::Key(own(c.signer)));
        }
        r
    }
}

/// The key `t`'s record holds where it names no mint admin.
fn own(t: Tid) -> SignKey {
    let mut b = [0xee; 32];
    b[..15].copy_from_slice(t.as_bytes());
    SignKey(b)
}

fn grant_part(path: &[u8], on: u8, holder: u8, value: Option<Grant>, frontier: Option<Arc<List>>) -> PPart {
    PPart { on: tid(on), path: path.iter().map(|&t| tid(t)).collect(), direct: 0, kind: PartKind::Grant(GrantWrite { holder: Holder::Thing(tid(holder)), value, frontier }) }
}
fn content_part(path: &[u8], on: u8) -> PPart {
    let delta = Delta { aspect: Ak::new("doc.0").unwrap(), needs: Role::Write, purge_author: 0, purge_by: PurgeBy::AuthorOrAdmin, class: DeltaClass::Plain };
    PPart { on: tid(on), path: path.iter().map(|&t| tid(t)).collect(), direct: 0, kind: PartKind::Delta(delta) }
}

/// The grants joining path members (draft §1 Hops): record grants down a mint chain, else direct.
fn joins(records: &BTreeMap<Tid, Tid>, p: Tid, q: Tid) -> Vec<(Tid, Tid)> {
    let mut down = vec![];
    let mut t = q;
    while let Some(&m) = records.get(&t) {
        down.push((m, t));
        if m == p {
            down.reverse();
            return down;
        }
        t = m;
    }
    vec![(p, q)]
}

/// A part's hops: members [signer, path.., on] (a self-removal ends at its holder).
fn hops(records: &BTreeMap<Tid, Tid>, c: &Commit, p: &PPart) -> Vec<(Tid, Tid)> {
    let ak = *p.path.last().unwrap_or(&c.signer);
    let leave = matches!(&p.kind, PartKind::Grant(w) if w.holder == Holder::Thing(ak));
    let mut members = vec![c.signer];
    members.extend(&p.path);
    if !leave {
        members.push(p.on);
    }
    if !(p.on == c.signer && p.path.is_empty() && matches!(p.kind, PartKind::Delta(_))) {
        return members.windows(2).flat_map(|w| joins(records, w[0], w[1])).collect();
    }
    vec![]
}

/// A held set given whole: no commit names another.
struct Src<'a>(&'a [Commit]);

impl Source for Src<'_> {
    fn commit(&self, id: &CommitId) -> Option<(Commit, Vec<WriteId>)> {
        self.0.iter().find(|c| c.id == *id).map(|c| (c.clone(), vec![]))
    }
    fn naming(&self, _: &CommitId, _: &std::collections::BTreeSet<CommitId>) -> Vec<CommitId> {
        vec![]
    }
}

/// The node holding `held` and what the derivation takes of it: one copy per (commit, thing).
struct Node {
    paths: Paths,
    ev: Evidence<CommitId, Tid>,
}

impl Node {
    fn new(w: &World, held: &[Commit], with: BTreeSet<WriteId>, unit: &[u8]) -> Node {
        let mut paths = Paths::evaluate(&w.holders(), held);
        let f = paths.filter(&BTreeSet::new(), &Sides { with, ..Sides::default() }, &Src(held));
        paths.forget(&f.commits.into_iter().collect::<Vec<_>>());
        let mut ev = Evidence::new();
        ev.add_sid(tid(D));
        for &t in unit {
            ev.join(&tid(D), tid(t));
        }
        for c in held {
            let mut by: BTreeMap<Tid, Vec<Part<Tid>>> = BTreeMap::new();
            for p in &c.parts {
                let kind = match &p.kind {
                    PartKind::Grant(e) => {
                        let Holder::Thing(holder) = e.holder else { continue };
                        Kind::Write(Write { holder })
                    }
                    PartKind::Delta(_) => Kind::Content,
                    // (these worlds close nothing)
                    PartKind::None | PartKind::Close => continue,
                };
                by.entry(p.on).or_default().push(Part::new(kind, Some(hops(&w.records, c, p))));
            }
            for (t, parts) in by {
                ev.add((c.id, t), parts);
            }
        }
        Node { paths, ev }
    }

    fn required(&self) -> BTreeSet<CopyId<CommitId, Tid>> {
        self.ev.check().unwrap();
        self.ev.required(&tid(D)).unwrap().keys().copied().collect()
    }
}

/// The reader's held commits: every part on a unit thing, and each required copy's parts on its
/// thing; with each kept part's index in its full commit.
fn reader_set(w: &World, unit: &[u8], copies: &BTreeSet<CopyId<CommitId, Tid>>) -> (Vec<Commit>, BTreeMap<WriteId, WriteId>) {
    let mut out = vec![];
    let mut ids = BTreeMap::new();
    for c in &w.commits {
        let keep: Vec<usize> = (0..c.parts.len()).filter(|&i| unit.iter().any(|&t| tid(t) == c.parts[i].on) || copies.contains(&(c.id, c.parts[i].on))).collect();
        if keep.is_empty() {
            continue;
        }
        for (n, &i) in keep.iter().enumerate() {
            ids.insert(WriteId(c.id, i as u32), WriteId(c.id, n as u32));
        }
        out.push(Commit { parts: keep.iter().map(|&i| c.parts[i].clone()).collect(), ..c.clone() });
    }
    (out, ids)
}

/// Verdicts on the unit's parts: content and grant-class statuses, keyed by full `WriteId`.
fn verdicts(w: &World, p: &Paths, unit: &[u8], ids: Option<&BTreeMap<WriteId, WriteId>>) -> BTreeMap<WriteId, String> {
    let mut out = BTreeMap::new();
    for c in &w.commits {
        for (i, part) in c.parts.iter().enumerate() {
            if !unit.iter().any(|&t| tid(t) == part.on) {
                continue;
            }
            let full = WriteId(c.id, i as u32);
            let id = ids.map_or(full, |m| m[&full]);
            let v = match part.kind {
                PartKind::Delta(_) => format!("{:?}", p.content(&id)),
                _ => format!("{:?}", p.status(&id)),
            };
            out.insert(full, v);
        }
    }
    out
}

/// The writer holds everything; D's reader holds D's bodies and the copies the writer's derivation
/// requires: each body judged alike. Returns the required copies and the writer's verdicts.
fn reader_agrees(w: &World, unit: &[u8], trust: &[WriteId]) -> (BTreeSet<CopyId<CommitId, Tid>>, BTreeMap<WriteId, String>) {
    let trust: BTreeSet<WriteId> = trust.iter().copied().collect();
    let writer = Node::new(w, &w.commits, trust.clone(), unit);
    let req = writer.required();
    let (held, ids) = reader_set(w, unit, &req);
    let rtrust = trust.iter().filter_map(|t| ids.get(t).copied()).collect();
    let reader = Node::new(w, &held, rtrust, unit);
    let wv = verdicts(w, &writer.paths, unit, None);
    let rv = verdicts(w, &reader.paths, unit, Some(&ids));
    assert_eq!(wv, rv, "required {req:?}");
    // the reader's own derivation over what it holds requires no more than it holds
    let rreq = reader.required();
    assert!(rreq.is_subset(&req), "reader requires {rreq:?}, writer {req:?}");
    (req, wv)
}

/// Verdicts of a reader holding D's bodies and `copies`.
fn reader_verdicts(w: &World, unit: &[u8], copies: &BTreeSet<CopyId<CommitId, Tid>>) -> BTreeMap<WriteId, String> {
    let (held, ids) = reader_set(w, unit, copies);
    verdicts(w, &Paths::evaluate(&w.holders(), &held), unit, Some(&ids))
}

fn valid() -> String {
    format!("{:?}", Some(Content::Valid(osis_perm::paths::By::Held)))
}

/// Z writes D through A on K's grant; X removes K keeping K's own write and K's grant to Z; X
/// re-grants K, who writes again; Z's junk grant on A. D's reader
/// holding D's bodies and the required copies judges every body of D as the writer; less any one
/// of the copies a verdict reads, it does not.
#[test]
fn a_reader_holding_the_bodies_and_the_required_copies_judges_as_the_writer_spec_permissions_4() {
    let mut w = World::new(&[(X, A), (Y, D)]);
    w.set(1, Y, D, A, Some(Role::Write), &[]);
    let gk = w.set(1, X, A, K, Some(Role::Admin), &[]);
    w.set(1, X, A, Q, Some(Role::Admin), &[]);
    let gz = w.set(2, K, A, Z, Some(Role::Write), &[]);
    let cz = w.content(3, Z, &[A], D);
    let ck = w.content(3, K, &[A], D);
    let junk = w.set(4, Z, A, Q, Some(Role::Admin), &[]);
    let rm = w.set(5, X, A, K, None, &[ck, gz]);
    let rg = w.set(7, X, A, K, Some(Role::Write), &[]);
    let ck2 = w.content(8, K, &[A], D);
    let (req, wv) = reader_agrees(&w, &[D], &[]);
    let a = tid(A);
    let want: BTreeSet<_> = [gk, gz, rm, rg].into_iter().map(|c| (c, a)).collect();
    assert_eq!(req, want);
    assert!(!req.contains(&(junk, a)));
    // Z's write and K's first valid by the removal's list, K's second by the re-grant
    for c in [cz, ck, ck2] {
        assert!(wv[&WriteId(c, 0)].contains("Valid"), "{c:?}: {wv:?}");
    }
    // each copy the verdicts read: a reader without it judges some body of D otherwise
    for c in [gk, gz, rm, rg] {
        let less: BTreeSet<_> = req.iter().copied().filter(|x| x.0 != c).collect();
        assert_ne!(reader_verdicts(&w, &[D], &less), wv, "without {c:?}");
    }
}

/// The same world under sides (the node trusts K's grant to Z, which the removal drops): the
/// derivation reads no side (evidence is a function of the held commits), and a reader siding with
/// the same write and holding D's bodies and the copies judges D as the writer; the copies are the
/// same as with no sides.
#[test]
fn sides_move_no_evidence_and_the_reader_under_it_judges_as_the_writer_spec_permissions_4() {
    let mut w = World::new(&[(X, A), (Y, D)]);
    w.set(1, Y, D, A, Some(Role::Write), &[]);
    w.set(1, X, A, K, Some(Role::Admin), &[]);
    let gz = w.set(2, K, A, Z, Some(Role::Write), &[]);
    let cz = w.content(3, Z, &[A], D);
    w.set(5, X, A, K, None, &[]);
    let (plain, pv) = reader_agrees(&w, &[D], &[]);
    let (sided, tv) = reader_agrees(&w, &[D], &[WriteId(gz, 0)]);
    assert_eq!(plain, sided);
    assert!(pv.contains_key(&WriteId(cz, 0)) && tv.contains_key(&WriteId(cz, 0)));
}

/// A path of three hops with churn: Z writes D along [B, A] (Z on B, B on A, A on D); Y lowers A on
/// D (to read) and grants it write again, X removes B on A and grants it again, between Z's writes:
/// the writes on A's and B's grants are required, and the reader judges as the writer.
#[test]
fn a_longer_path_with_churn_on_each_grant_spec_permissions_4() {
    let mut w = World::new(&[(X, A), (Y, D), (X, B)]);
    w.set(1, Y, D, A, Some(Role::Write), &[]);
    w.set(1, X, A, B, Some(Role::Write), &[]);
    w.set(1, X, B, Z, Some(Role::Write), &[]);
    w.content(2, Z, &[B, A], D);
    w.set(3, X, A, B, None, &[]);
    w.content(4, Z, &[B, A], D);
    w.set(5, X, A, B, Some(Role::Write), &[]);
    w.set(5, Y, D, A, Some(Role::Read), &[]);
    w.content(6, Z, &[B, A], D);
    w.set(7, Y, D, A, Some(Role::Write), &[]);
    w.content(8, Z, &[B, A], D);
    let (req, wv) = reader_agrees(&w, &[D], &[]);
    let things: BTreeSet<Tid> = req.iter().map(|c| c.1).collect();
    assert_eq!(things, BTreeSet::from([tid(A), tid(B)]));
    assert_eq!(req.len(), 4);
    // the later writes are valid by the re-grant rule, which reads the churn on the path's grants
    assert!(wv.values().filter(|v| v.contains("Regranted")).count() >= 2, "{wv:?}");
}

/// The split form: K writes D along [A] and E along [B] in one commit; D's reader holds the D part
/// and A's copies, never anything on B or the E part, and judges as the writer; E's reader the
/// reverse.
#[test]
fn a_split_commits_part_on_another_thing_is_neither_held_nor_required_spec_permissions_4() {
    let mut w = World::new(&[(X, A), (Y, D), (Y, B), (X, E)]);
    w.set(1, Y, D, A, Some(Role::Write), &[]);
    w.set(1, X, E, B, Some(Role::Write), &[]);
    let ga = w.set(1, X, A, K, Some(Role::Write), &[]);
    let gb = w.set(1, Y, B, K, Some(Role::Write), &[]);
    let split = w.push(2, K, vec![content_part(&[A], D), content_part(&[B], E)]);
    w.set(3, Y, B, K, None, &[]);
    let (req, wv) = reader_agrees(&w, &[D], &[]);
    assert_eq!(req, BTreeSet::from([(ga, tid(A))]));
    assert_eq!(wv[&WriteId(split, 0)], valid());
    // E's reader: the derivation for E's unit (sid D's actor reused, unit E)
    let (req_e, ve) = reader_agrees(&w, &[E], &[]);
    assert!(req_e.contains(&(gb, tid(B))) && !req_e.contains(&(ga, tid(A))), "{req_e:?}");
    assert!(ve[&WriteId(split, 1)].contains("Invalid"), "{ve:?}");
}

/// A node siding with a write no chain gives authority (Z, a writer, removing K on A): the walk leaves
/// it void, so it moves no verdict. Under E1 it is a copy (a grant write on K's path grant, whatever
/// its validity), with its own evidence (X's grant to Z), and the reader holding them, siding with it
/// too, judges as the writer: a side never reaches evidence.
#[test]
fn a_void_sided_write_on_a_path_grant_is_a_copy_and_moves_no_verdict_spec_permissions_4() {
    let mut w = World::new(&[(X, A), (Y, D)]);
    w.set(1, Y, D, A, Some(Role::Write), &[]);
    let gk = w.set(1, X, A, K, Some(Role::Write), &[]);
    let gz = w.set(1, X, A, Z, Some(Role::Write), &[]);
    let junk = w.set(2, Z, A, K, None, &[]);
    let ck = w.content(3, K, &[A], D);
    let (req, wv) = reader_agrees(&w, &[D], &[WriteId(junk, 0)]);
    assert_eq!(req, BTreeSet::from([(gk, tid(A)), (gz, tid(A)), (junk, tid(A))]));
    assert_eq!(wv[&WriteId(ck, 0)], valid());
    let mut p = Paths::evaluate(&w.holders(), &w.commits);
    let f = p.filter(&BTreeSet::new(), &Sides { with: BTreeSet::from([WriteId(junk, 0)]), ..Sides::default() }, &Src(&w.commits));
    assert!(f.void.contains(&WriteId(junk, 0)));
}

/// Finding 9 under the walk: X removes K and Q from A in one commit; K writes D through [A]. D's
/// evidence holds the removal (on K's grant) and every write on the grants it writes, the creation
/// of Q's entry its other part resets among them (X's grant to Q, on no stated path); the reader holding them judges as the writer. The wait
/// itself (a removal applies only once each reset entry's creation is held, spec/permissions.md §2)
/// is the engine's (`apply::validity`), not the walk's: its engine test is
/// `f9_a_removal_of_two_holders_waits_for_both_creations_at_a_reader_spec_permissions_2`.
#[test]
fn f9_a_removal_of_two_holders_brings_both_creations_under_the_walk_spec_permissions_2() {
    let mut w = World::new(&[(X, A), (Y, D)]);
    w.set(1, Y, D, A, Some(Role::Write), &[]);
    let gk = w.set(1, X, A, K, Some(Role::Write), &[]);
    let gq = w.set(1, X, A, Q, Some(Role::Write), &[]);
    let ck = w.content(2, K, &[A], D);
    let fr = Some(Arc::new(List::new([(tid(D), ck)])));
    let rm = w.push(5, X, vec![grant_part(&[], A, K, None, fr.clone()), grant_part(&[], A, Q, None, fr)]);
    let ck2 = w.content(6, K, &[A], D);
    let (req, wv) = reader_agrees(&w, &[D], &[]);
    let a = tid(A);
    assert_eq!(req, BTreeSet::from([(gk, a), (gq, a), (rm, a)]));
    assert_eq!(wv[&WriteId(ck, 0)], format!("{:?}", Some(Content::Valid(osis_perm::paths::By::Listed))));
    assert!(wv[&WriteId(ck2, 0)].contains("Invalid"), "{wv:?}");
}
