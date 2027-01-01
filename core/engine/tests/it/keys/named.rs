//! A writer that names what it likes: every ID in what it signs, put for every other ID of its kind in the world. Nobody opens what it
//! may not (the ear), whoever holds what it names judges it as one who does not, and the rest read on.

use super::*;
use crate::common::forge::swapped;
use osis_base::Value;
use osis_commit::{CommitBlob, Kind, PurgeItem};
use osis_crdt::{Op, PathOp};
use osis_engine::sync::Unit;
use osis_schema::RawKey;
use std::collections::{BTreeMap, BTreeSet};

/// `t`, read by F, whose thing A nodes 3 and 5 are behind, is written by node 2, which is hostile, and by node 3; node 4 keeps `t` in a
/// blind store. Node 1 was revoked from A, and reads `u`. Nobody but node 0 has `v`.
fn story(hostile: Role) -> World {
    let mut w = World::new(6);
    w.make(0, "A", "#0", &[1, 3, 5]);
    [("#1", Read), ("#5", Read), ("#3", Admin)].into_iter().for_each(|(a, r)| w.grants(0, "A", a, r));
    w.actor(0, "F", "A");
    w.make(0, "t", "#0", &[1, 2, 3, 4, 5]);
    w.make(0, "u", "#0", &[1, 3]);
    w.make(0, "v", "#0", &[]);
    w.tell();
    w.given(&[("t", "F", Read), ("t", "#3", Write), ("t", "#4", Sync), ("u", "#1", Read), ("u", "#3", Write)]);
    w.grants_with(0, "t", "#2", &ct::Grant { may_grant: hostile < Admin, ..grant(hostile) }, History::All);
    ["u", "v"].iter().for_each(|on| _ = w.writes(0, on, "its own").unwrap());
    w.tell();
    w.revokes(0, "A", "#1").unwrap();
    w.tell();
    w
}

impl World {
    /// Each kind of ID a writer names: of the keys, two of each thing; of the commits, one of each kind on each thing by each writer, and
    /// the last few.
    fn ids(&self) -> [Vec<Vec<u8>>; 4] {
        let blobs: Vec<&CommitBlob> = self.ear.all().collect();
        let mut keys = BTreeMap::new();
        for (i, b) in blobs.iter().enumerate() {
            let part = b.header.aspects.iter().position(|a| a.ak.as_str() == "keys.0").and_then(|ai| read(b, ai));
            keys.extend(part.into_iter().flat_map(|v| ct::KEYS.decode(&v).unwrap().records.into_keys()).map(|k| ((b.header.aspects[0].tid, i % 2), k.0.to_vec())));
        }
        let commits: BTreeMap<_, _> = blobs.iter().map(|b| ((b.header.kind == Kind::Role, b.header.aspects[0].tid, b.header.author()), b.id().0.to_vec())).collect();
        let mut last: Vec<_> = blobs.iter().map(|b| (b.header.ts, b.id().0.to_vec())).collect();
        last.sort();
        let commits: BTreeSet<Vec<u8>> = commits.into_values().chain(last.into_iter().rev().take(2).map(|x| x.1)).collect();
        let things = self.things.values().copied().chain(self.nodes.iter().map(|p| p.engine.root()));
        [keys.into_values().collect(), commits.into_iter().collect(), things.map(|t| t.as_bytes().to_vec()).collect(), self.everybody().iter().map(|a| a.as_bytes().to_vec()).collect()]
    }

    /// What node `i` makes of `t`: its grants, its current keys, the commits on it that it hands on with which of their parts are valid
    /// and what undoes each, and what it reads and lists.
    fn makes_of(&mut self, i: usize, t: &Tid) -> Vec<String> {
        let e = &mut self.nodes[i].engine;
        let mut out = vec![format!("{:?}", e.grants(t)), format!("{:?}", e.current_keys(t))];
        let pending: BTreeSet<CommitId> = e.pending().into_iter().map(|x| x.0).collect();
        for c in e.commit_ids().into_iter().filter(|c| !pending.contains(c)).collect::<BTreeSet<_>>() {
            let h = e.header(&c).unwrap();
            let on: Vec<_> = h.aspects.iter().enumerate().filter(|(_, a)| a.tid == *t).map(|(ai, a)| (a.ak.to_string(), e.part_valid(&c, ai))).collect();
            if !on.is_empty() && !e.unit_entries(&Unit::Thing(*t), &c).unwrap().is_empty() {
                out.push(format!("{c:?} {on:?} undone by {:?}", e.reverters(&c)));
            }
        }
        for ak in [&REG.name(), &TAGS.name()] {
            out.push(format!("{:?}", e.get(t, ak).unwrap()));
        }
        let listed = e.places(&[(*t, REG.name()), (*t, ak("t:ping~0"))], osis_engine::engine::listing::CommitFrom::Oldest, usize::MAX);
        out.extend(listed.into_iter().filter_map(|p| e.commit_row(&p.id, &|_| true, usize::MAX).unwrap()).map(|r| format!("listed {:?} {:?}", r.id, r.parts)));
        out
    }

    /// `t` keeps its whole history.
    fn keeps_all(&mut self) {
        let mut m = Mutation::new();
        m.set(self.is("t"), &ct::RETENTION, &ct::RetentionSetting { default: Some(osis_schema::History::Forever.into()), ..Default::default() }).unwrap();
        self.nodes[0].engine.commit(m).unwrap();
        self.tick();
        self.tell();
    }
}

/// What node 2, of role `hostile` on `t`, signs last by `act`, then each ID in it swapped for each other of its kind.
fn names_every_id(hostile: Role, act: impl Fn(&mut World)) {
    let mut w = osis_base::copying::cached(&format!("named {hostile:?}"), || story(hostile), World::copy);
    let made = w.made_by(2, |w| act(w)).pop().unwrap();
    let made = CommitBlob::decode(&w.nodes[2].engine.take_forged(&made.id).unwrap_or(made).bytes).unwrap();
    assert_eq!(made.header.author(), w.who("#2"));
    let t = w.is("t");
    let mut taken = 0;
    for kind in &w.ids() {
        for (x, y) in kind.iter().flat_map(|x| kind.iter().filter(move |y| *y != x).map(move |y| (x, y))) {
            let Some(b) = swapped(&mut w.nodes[2].engine, &made, x, y) else { continue };
            let p = Package { id: b.id(), bytes: b.encode(), blobs: Vec::new(), under: Default::default() };
            for n in [0, 2, 3, 4, 5] {
                w.hears_some(n, std::slice::from_ref(&p));
                taken += usize::from(w.nodes[n].engine.header(&p.id).is_some());
            }
        }
    }
    assert!(taken > 20, "{taken} taken");
    w.tell();
    assert!(hostile == Admin || w.nodes[0].engine.header(&made.id()).is_some(), "the one it signed first is taken too");
    let all = w.makes_of(0, &t);
    // of those it did not revoke
    let still = |w: &World, a: &str| w.nodes[0].engine.core.role_now(&w.who(a), &t) >= Some(Read);
    for n in [(3, "#3"), (5, "F")].into_iter().filter(|x| still(&w, x.1)).map(|x| x.0).collect::<Vec<_>>() {
        let its = w.makes_of(n, &t);
        let (a, b): (Vec<_>, Vec<_>) = (all.iter().filter(|x| !its.contains(x)).collect(), its.iter().filter(|x| !all.contains(x)).collect());
        assert!(a.is_empty() && b.is_empty(), "node 0 makes of t\n{a:#?}\nand node {n}\n{b:#?}");
    }
    // (whom it granted by a name put for another's, it did grant)
    for (a, g) in w.nodes[0].engine.grants(&t) {
        w.did(2, crate::common::ear::Act::Role(t, a, Some(g.role)));
    }
    // an admin may have ended anyone
    if hostile == Admin {
        return;
    }
    w.revokes(0, "t", "#2").unwrap();
    w.tell();
    for (by, on) in [(3, "t"), (3, "u"), (0, "v")] {
        w.writes(by, on, "three").unwrap();
    }
    w.tell();
    w.all_read("t", &[0, 3, 5], "three");
    w.all_read("u", &[0, 1], "three");
    w.all_read("v", &[0], "three");
    w.shut();
}

/// The same of what it commits, past every rule of a writer.
fn names_every_id_in(of: impl Fn(&mut World, Tid, &mut Mutation)) {
    names_every_id(Write, |w| {
        let mut m = Mutation::new();
        of(w, w.is("t"), &mut m);
        w.nodes[2].engine.commit_hostile(m).unwrap().unwrap();
        w.tick();
    });
}

#[test]
fn in_a_key() {
    names_every_id(Write, |w| w.rotates_to(2, "t", &["#0", "#2", "#3", "F"]));
}

#[test]
fn in_a_grant() {
    names_every_id(Write, |w| w.grants(2, "t", "#5", Read));
}

#[test]
fn in_a_revoke() {
    names_every_id(Admin, |w| w.revokes(2, "t", "#4").unwrap());
}

#[test]
fn in_a_value_holding_things() {
    names_every_id_in(|w, t, m| {
        m.set(t, &REG, &s("hostile")).unwrap();
        m.op(t, &ak("t:refs.0"), PathOp { path: vec![], op: Op::Add(Value::Strong(w.is("A"))) }).unwrap();
    });
}

#[test]
fn in_an_undo() {
    names_every_id(Write, |w| {
        w.keeps_all();
        w.writes(2, "t", "first").unwrap();
        let c = w.writes(2, "t", "hostile").unwrap();
        w.nodes[2].engine.revert(&c).unwrap().unwrap();
        w.tick();
    });
}

#[test]
fn in_a_purge() {
    names_every_id(Write, |w| {
        let c = w.writes(2, "t", "hostile").unwrap();
        let (t, h) = (w.is("t"), w.nodes[2].engine.header(&c).unwrap());
        let mut m = Mutation::new();
        m.purge(PurgeItem::Commit { tid: t, ak: REG.name(), ts: h.ts, src: h.form.own_source(h.author(), c) });
        w.nodes[2].engine.commit_hostile(m).unwrap().unwrap();
        w.tick();
    });
}

// spec/validity.md §1.7, spec/actors.md §5: what it says it had received before a lowering, or a succession
#[test]
fn in_a_vouch() {
    names_every_id(Write, |w| {
        let (t, all) = (w.is("t"), w.ids()[1].clone());
        let id = |b: &Vec<u8>| CommitId(b[..].try_into().unwrap());
        w.nodes[2].engine.sign_words(&t, &[id(&all[0]), id(&all[1])], &[id(&all[2])]).unwrap().unwrap();
        w.tick();
    });
}
