//! A writer that names what it likes: every ID in what it signs, put for every other ID of its kind in the world.
//! Nobody opens what it may not (the ears), whoever holds what it names judges it as one who does not, and the rest
//! read on.

use super::*;
use osis_base::{BlobId, KeyActorId};
use osis_commit::{AspectWrite, CommitBuilder, Path, Paths, PurgeItem};

/// The kinds of ID a writer names: of the keys, two of each thing, and of the commits, one of each kind on each thing
/// by each writer, and the last few.
struct Ids {
    keys: Vec<Vec<u8>>,
    commits: Vec<Vec<u8>>,
    things: Vec<Vec<u8>>,
    key_actors: Vec<Vec<u8>>,
}

/// `t`, read by `M`, that by `G`, is written by `H`, the hostile node 2, which may grant, and by node 3, an admin of
/// the other actors; node 5 reads by `G`, node 4 keeps `t` in a blind store. Node 1 was removed from `G`, and reads `u`. Nobody
/// but node 0 has `v`. So node 5 holds less than any name may be of, and node 0 all of it.
fn story(hostile: Role) -> World {
    let mut w = World::new(6);
    w.make(&["G", "M", "H", "t", "u", "v"]);
    w.given(&[("M", "G", Read), ("t", "M", Read), ("G", "#1", Read), ("G", "#5", Read), ("G", "#3", Admin), ("M", "#3", Admin), ("t", "#3", Write), ("t", "#4", Sync), ("u", "#1", Read), ("u", "#3", Write), ("H", "#2", Admin)]);
    let g = ct::Grant { may_grant: true, ..grant(hostile) };
    let (t, a) = (w.things["t"], w.actor("H"));
    let pass = w.nodes[0].engine.open_pass();
    w.show(0, a.thing().unwrap());
    w.nodes[0].engine.grant(&t, a, &g).unwrap();
    w.nodes[0].engine.close_pass(pass).unwrap();
    for on in ["u", "v"] {
        w.writes(0, on, "its own").unwrap();
    }
    w.tell();
    w.removes(0, "G", "#1");
    w.tell();
    w
}

impl World {
    fn ids(&self) -> Ids {
        let blobs: Vec<CommitBlob> = self.made.iter().map(|p| CommitBlob::decode(&p.bytes).unwrap()).collect();
        let mut keys = BTreeMap::new();
        for (i, b) in blobs.iter().enumerate() {
            let part = b.header.aspects.iter().position(|a| a.ak.as_str() == "keys.0").and_then(|ai| part(b, ai));
            keys.extend(part.into_iter().flat_map(|v| ct::KEYS.decode(&v).unwrap().records.into_keys()).map(|k| ((b.header.aspects[0].tid, i % 2), k.0.to_vec())));
        }
        Ids {
            keys: keys.into_values().collect(),
            commits: blobs.iter().map(|b| ((b.header.kind == osis_commit::Kind::Role, b.header.aspects[0].tid, b.header.author), b.id().0.to_vec())).collect::<BTreeMap<_, _>>().into_values().chain(blobs.iter().rev().take(2).map(|b| b.id().0.to_vec())).collect::<BTreeSet<_>>().into_iter().collect(),
            things: self.things.values().copied().chain((0..self.nodes.len()).map(|i| self.node(i))).map(|t| t.as_bytes().to_vec()).collect(),
            key_actors: self.nodes.iter().map(|p| p.engine.identity().actor().id().0.to_vec()).collect(),
        }
    }
}

/// `v` with `x` put for `y` wherever it is.
fn swap(v: &Value, x: &[u8], y: &[u8]) -> Value {
    let go = |v: &Value| swap(v, x, y);
    let tid = |t: &Tid| Tid::from_bytes(<[u8; 15]>::try_from(if t.as_bytes()[..] == *x { y } else { &t.as_bytes()[..] }).unwrap());
    match v {
        Value::Bytes(b) if b == x => Value::Bytes(y.to_vec()),
        Value::Strong(t) => Value::Strong(tid(t)),
        Value::Weak(t) => Value::Weak(tid(t)),
        Value::Enum(c, Some(p)) => Value::Enum(*c, Some(Box::new(go(p)))),
        Value::Map(m) => Value::Map(m.iter().map(|(k, v)| (go(k), go(v))).collect()),
        Value::List(l) => Value::List(l.iter().map(go).collect()),
        Value::Set(s) => Value::Set(s.iter().map(go).collect()),
        v => v.clone(),
    }
}

/// `b` signed again by `p`, its author, with `x` put for `y` wherever it names it; none where it names it nowhere.
fn swapped(p: &mut Peer, b: &CommitBlob, x: &[u8], y: &[u8]) -> Option<Package> {
    let h = &b.header;
    let Paths::One(path) = &h.path else { return None };
    let id = |i: [u8; 32]| if i[..] == *x { y.try_into().unwrap() } else { i };
    let tid = |t: Tid| if t.as_bytes()[..] == *x { Tid::from_bytes(y.try_into().unwrap()) } else { t };
    let actor = |a: Actor| match a {
        Actor::Thing(t) => Actor::Thing(tid(t)),
        Actor::Key(k) => Actor::Key(KeyActorId(id(k.0))),
    };
    let mut cb = CommitBuilder::new(h.kind, h.ts, h.author, Path { things: path.things.iter().map(|t| tid(*t)).collect(), ..path.clone() }, h.form);
    cb.frontier = h.frontier.as_ref().map(|f| f.iter().map(|c| CommitId(id(c.0))).collect::<BTreeSet<_>>().into_iter().collect());
    cb.undoes = h.undoes.map(|c| CommitId(id(c.0)));
    cb.purge = h.purge.iter().map(|i| match i {
        PurgeItem::Aspect { tid: t, ak } => PurgeItem::Aspect { tid: tid(*t), ak: ak.clone() },
        PurgeItem::Commit { tid: t, ak, ts, src } => PurgeItem::Commit { tid: tid(*t), ak: ak.clone(), ts: *ts, src: match src.kind() {
            osis_crdt::SourceKind::Commit(c) => osis_crdt::Source::commit(CommitId(id(c.0))),
            osis_crdt::SourceKind::Session(x) => osis_crdt::Source::session(osis_crdt::Session { node: tid(x.node), nonce: x.nonce }),
            _ => src.clone(),
        } },
    }).collect();
    for part in &b.parts {
        let a = &h.aspects[part.ai];
        let delta = osis_base::encode(&swap(&osis_base::decode(&part.delta, &osis_base::Limits::DEFAULT).ok()?, x, y));
        let mut w = AspectWrite::new(tid(a.tid), a.ak.clone(), a.lo, a.hi, delta);
        (w.purge_by, w.purge_on_replace, w.expires, w.original_floor) = (a.purge_by, a.purge_on_replace, a.expires, a.original_floor);
        w.replaces = a.replaces.map(|c| CommitId(id(c.0)));
        cb.aspects.push(w);
    }
    cb.role = h.role.clone().map(|mut r| {
        r.basis.iter_mut().chain(&mut r.beside).for_each(|c| c.0 = id(c.0));
        r.supersedes.iter_mut().for_each(|k| k.0 = id(k.0));
        r.ends.iter_mut().for_each(|a| *a = actor(*a));
        // a header marks the grants its part puts, under its own blind
        r.marks.clear();
        r.sort();
        r
    });
    let puts = b.parts.iter().filter(|p| h.aspects[p.ai].ak.as_str() == "roles.0").filter_map(|p| part(b, p.ai)).flat_map(|v| ct::ROLES.decode(&v).unwrap_or_default());
    cb.puts = puts.filter_map(|(a, g)| Some((actor(a), g.secret?))).collect();
    // a thing it writes whose record it lacks it cannot sign for
    if cb.aspects.iter().any(|a| !p.engine.closure_reads(&a.tid)) {
        return None;
    }
    let records: BTreeMap<Tid, osis_base::CreationRecord> = cb.aspects.iter().map(|a| (a.tid, p.engine.get_typed(&a.tid, &ct::CREATED).unwrap().unwrap())).collect();
    let dedup = |t: &Tid| records.get(t).map(|r| osis_crypto::dedup_secret(r.nonce()));
    let b2 = cb.build(p.engine.identity().actor().sign(), &dedup, &mut osis_commit::MemoryBlobs::default(), &mut osis_crypto::SeededRng::from_u64(0)).ok()?.commit;
    (b2.id() != b.id()).then(|| Package { id: b2.id(), bytes: b2.encode(), blobs: Vec::<(BlobId, Vec<u8>)>::new(), under: Default::default() })
}

impl World {
    /// What node `i` makes of `t`: its roster, its current keys, the commits on it that it hands on with which of their
    /// parts are valid and what undoes each, and what it reads and lists.
    fn makes_of(&mut self, i: usize, t: &Tid) -> Vec<String> {
        let e = &mut self.nodes[i].engine;
        let mut out = vec![format!("{:?}", e.roster(t)), format!("{:?}", e.challenge_keys(t).iter().flatten().map(|k| k.0).collect::<BTreeSet<_>>())];
        let pending: BTreeSet<CommitId> = e.pending().into_iter().map(|x| x.0).collect();
        for c in e.commit_ids().into_iter().filter(|c| !pending.contains(c)).collect::<BTreeSet<_>>() {
            let h = e.header(&c).unwrap();
            let on: Vec<_> = h.aspects.iter().enumerate().filter(|(_, a)| a.tid == *t).map(|(ai, a)| (a.ak.to_string(), e.part_valid(&c, ai))).collect();
            if !on.is_empty() && !e.unit_entries(&Unit::thing(*t), &c).unwrap().is_empty() {
                out.push(format!("{c:?} {on:?} undone by {:?}", e.reverters(&c)));
            }
        }
        for ak in [&REG.name(), &TAGS.name()] {
            out.push(format!("{:?}", e.get(t, ak).unwrap()));
        }
        let listed = e.places(&[(*t, REG.name()), (*t, ak("t:ping~0"))], osis_engine::engine::listing::CommitFrom::Oldest, usize::MAX);
        out.extend(listed.into_iter().filter_map(|p| e.commit_row(&p.id, &|_, _| true, usize::MAX).unwrap()).map(|r| format!("listed {:?} {:?}", r.id, r.parts)));
        out
    }
}

/// What node 2, of role `hostile` on `t`, signs last by `act`, then each ID in it swapped for each other of its kind.
fn names_every_id(hostile: Role, act: impl Fn(&mut World)) {
    let mut w = osis_base::copying::cached(&format!("swapped {hostile:?}"), || story(hostile), World::copy);
    w.ears.log.hostile.insert(w.node(2));
    act(&mut w);
    w.note();
    let made = CommitBlob::decode(&w.made.last().unwrap().bytes).unwrap();
    assert_eq!(made.header.author, w.node(2));
    let (ids, t) = (w.ids(), w.things["t"]);
    let mut taken = 0;
    let at = osis_base::Ts::make(osis_base::Clock::now_wall_ms(&*w.nodes[2].clock), 0).unwrap();
    for kind in [&ids.keys, &ids.commits, &ids.things, &ids.key_actors] {
        for (x, y) in kind.iter().flat_map(|x| kind.iter().filter(move |y| *y != x).map(move |y| (x, y))) {
            let Some(p) = swapped(&mut w.nodes[2], &made, x, y) else { continue };
            for n in [0, 2, 3, 4, 5] {
                let _ = w.nodes[n].receive(&p);
                if w.nodes[n].engine.header(&p.id).is_some() {
                    w.ears.log.gave(n, p.id, at);
                    taken += 1;
                }
            }
        }
    }
    assert!(taken > 20, "{taken} taken");
    w.tell();
    let all = w.makes_of(0, &t);
    // of those it did not remove
    for n in [(3, "#3"), (5, "M")].into_iter().filter(|x| w.role(0, "t", x.1) >= Some(Read)).map(|x| x.0).collect::<Vec<_>>() {
        let its = w.makes_of(n, &t);
        let (a, b): (Vec<_>, Vec<_>) = (all.iter().filter(|x| !its.contains(x)).collect(), its.iter().filter(|x| !all.contains(x)).collect());
        assert!(a.is_empty() && b.is_empty(), "node 0 makes of t\n{a:#?}\nand node {n}\n{b:#?}");
    }
    // an admin may have ended anyone
    if hostile == Admin {
        return;
    }
    w.removes(0, "t", "H");
    w.tell();
    for (by, on) in [(3, "t"), (3, "u"), (0, "v")] {
        w.writes(by, on, "three").unwrap();
    }
    w.tell();
    for (n, on) in [(0, "t"), (3, "t"), (5, "t"), (0, "u"), (1, "u"), (0, "v")] {
        assert_eq!(w.reads(n, on).as_deref(), Some("three"), "{on} at node {n}");
    }
}

/// The same of what it commits, past every rule of a writer.
fn names_every_id_in(of: impl Fn(&mut World, Tid, &mut Mutation)) {
    names_every_id(Write, |w| {
        let mut m = Mutation::new();
        of(w, w.things["t"], &mut m);
        w.nodes[2].engine.commit_hostile(m).unwrap().unwrap();
        w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    });
}

#[test]
fn in_a_key() {
    names_every_id(Write, |w| {
        let all = ["#0", "H", "#3", "M"].map(|a| w.actor(a));
        w.nodes[2].engine.rotate_boxing_only(&w.things["t"], &all).unwrap();
    });
}

#[test]
fn in_a_grant() {
    names_every_id(Write, |w| w.grants_with(2, "t", "#5", Read, History::All));
}

#[test]
fn in_a_removal() {
    names_every_id(Admin, |w| w.removes(2, "t", "#4"));
}

#[test]
fn in_a_value_holding_things() {
    names_every_id_in(|w, t, m| {
        let (u, refs) = (w.things["M"], ak("t:refs.0"));
        m.set(t, &REG, &s("hostile")).unwrap();
        m.op(t, &refs, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Add(Value::Strong(u)) }).unwrap();
    });
}

impl World {
    /// `t` keeps its whole history.
    fn keeps_all(&mut self) {
        let mut m = Mutation::new();
        let all = osis_schema::History::Forever.into();
        m.set(self.things["t"], &ct::RETENTION, &ct::RetentionSetting { default: Some(all), ..Default::default() }).unwrap();
        self.nodes[0].engine.commit(m).unwrap();
        self.nodes.iter().for_each(|p| p.clock.advance(1_000));
        self.tell();
    }
}

#[test]
fn in_an_undo() {
    names_every_id(Write, |w| {
        w.keeps_all();
        w.writes(2, "t", "first").unwrap();
        let c = w.writes(2, "t", "hostile").unwrap();
        w.nodes[2].engine.revert(&c).unwrap().unwrap();
        w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    });
}

#[test]
fn in_a_purge() {
    names_every_id(Write, |w| {
        let c = w.writes(2, "t", "hostile").unwrap();
        let (t, h) = (w.things["t"], w.nodes[2].engine.header(&c).unwrap());
        let mut m = Mutation::new();
        m.purge(PurgeItem::Commit { tid: t, ak: REG.name(), ts: h.ts, src: h.form.own_source(h.author, c) });
        w.nodes[2].engine.commit_hostile(m).unwrap().unwrap();
        w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    });
}

#[test]
fn in_an_edit_of_a_signal() {
    names_every_id(Write, |w| {
        w.keeps_all();
        let (t, ping) = (w.things["t"], ak("t:ping~0"));
        for (v, of) in [("one", false), ("two", true)] {
            let mut m = Mutation::new();
            m.set(t, &ping, &s(v)).unwrap();
            if of {
                let first = w.nodes[2].engine.commit_ids().into_iter().find(|c| w.nodes[2].engine.header(c).unwrap().aspects.iter().any(|a| a.ak == ping)).unwrap();
                m.replaces(t, &ping, first).unwrap();
            }
            w.nodes[2].engine.commit_hostile(m).unwrap().unwrap();
            w.nodes.iter().for_each(|p| p.clock.advance(1_000));
        }
    });
}

// spec/validity.md §2.3: what it says it had received before a removal.
#[test]
fn in_an_addendum() {
    names_every_id_in(|w, t, m| {
        use osis_schema::Codec;
        let g = w.things["G"];
        let of = |on: Tid, role: bool| w.made.iter().rev().map(|p| CommitBlob::decode(&p.bytes).unwrap()).find(|b| b.header.aspects[0].tid == on && (b.header.role.as_ref().is_some_and(osis_commit::RoleHead::is_end)) == role).unwrap().id();
        let list = ct::Frontier { commits: [of(t, false), of(g, false)].into() };
        let op = osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(Value::Bytes(of(g, true).0.to_vec()))], op: osis_crdt::Op::Put(list.to_value()) };
        m.op(t, &ct::ADDENDA, op).unwrap();
    });
}

// spec/sync-judgement.md §2 Logs: a statement is in its thing's log where one that gives names it, also where that one
// gives only as another names it, and leaves it with them. Whichever of them has the lower ID, who takes them is as one
// opened with them.
#[test]
fn a_statement_named_by_what_is_named() {
    let mut w = World::new(5);
    w.make(&["M"]);
    w.given(&[("M", "#1", Read), ("M", "#2", Read), ("M", "#3", Admin), ("M", "#4", Read)]);
    let m = w.things["M"];
    let stated = w.made.iter().find(|p| {
        let h = CommitBlob::decode(&p.bytes).unwrap().header;
        h.role.is_some() && h.aspects[0].tid == m && h.author == w.node(1)
    });
    let stated = stated.unwrap().id;
    let mut lower = BTreeSet::new();
    for n in 0..8 {
        let mut w = w.copy();
        w.nodes.iter().for_each(|p| p.clock.advance(1_000 * n));
        // a reader's key counts for nothing
        w.nodes[2].engine.rotate_naming(&m, stated).unwrap();
        let names = |p: &Peer, c: &CommitId| p.engine.header(c).unwrap().role.as_ref().is_some_and(|r| r.basis.contains(&stated));
        let idle = w.nodes[2].engine.commit_ids().into_iter().find(|c| names(&w.nodes[2], c)).unwrap();
        let p = w.nodes[2].engine.package(&idle).unwrap().unwrap();
        w.nodes[4].receive(&p).unwrap();
        assert!(!w.nodes[4].engine.gives(&idle));
        w.nodes.iter().for_each(|p| p.clock.advance(1_000));
        let mut before = w.copy();
        before.removes(0, "M", "#3");
        before.note();
        w.nodes.iter().for_each(|p| p.clock.advance(1_000));
        w.nodes[3].receive(&p).unwrap();
        w.removes(3, "M", "#2");
        w.note();
        let end = w.made.iter().map(|p| CommitBlob::decode(&p.bytes).unwrap()).find(|b| b.header.role.as_ref().is_some_and(|r| r.is_end())).unwrap();
        let p = swapped(&mut w.nodes[3], &end, &end.header.role.as_ref().unwrap().basis[0].0, &idle.0).unwrap();
        w.nodes[4].receive(&p).unwrap();
        assert!(w.nodes[4].engine.gives(&idle) && w.nodes[4].engine.gives(&stated));
        reopened(&mut w.nodes[4].copy().unwrap(), 5);
        // who signed it was removed before
        for p in &before.made {
            w.nodes[4].receive(p).unwrap();
        }
        assert!(!w.nodes[4].engine.gives(&p.id) && !w.nodes[4].engine.gives(&idle));
        reopened(&mut w.nodes[4].copy().unwrap(), 5);
        lower.insert(stated < idle);
    }
    assert_eq!(lower.len(), 2, "both orders");
}
