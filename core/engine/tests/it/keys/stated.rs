//! The path a commit states is its writer's word (spec/permissions.md §1.4, spec/wire.md §4 `Path`, `Split`): what each
//! way to state one wrong comes to at whoever reads the thing.

use super::*;
use osis_commit::{AspectWrite, CommitBuilder, Form, Kind, Path, SplitWrite, writer_ctx};
use osis_engine::Reason;

/// Node 1 writes `G`, the mint admin of `t`, and so `t` and `u`; node 2 reads all three. `N` is an actor nothing grants
/// anything, `D` a thing three mintings under `G` (`E` between), and `G` writes `D` by a grant of its own too.
fn world() -> World {
    let mut w = World::new(4);
    w.make(&["G", "N"]);
    w.given(&[("G", "#1", Write), ("G", "#2", Read)]);
    for (name, admin, actor) in [("t", "G", false), ("u", "G", false), ("E", "G", true), ("D", "E", false)] {
        let admin = w.things[admin];
        let e = &mut w.nodes[0].engine;
        let mut m = Mutation::new();
        let t = if actor { e.new_actor_in(&mut m, admin) } else { e.new_thing(&mut m, admin) };
        e.commit(m).unwrap();
        w.things.insert(name, t);
        for i in [1, 2] {
            w.nodes[i].engine.hold(Strong(t)).unwrap();
        }
    }
    w.tell();
    w.grants(0, "D", "G", Write);
    w.grants(0, "D", "#2", Read);
    w
}

impl World {
    /// Node `by` signs a write of `v` on each of `on` along `path`, or along `split`'s.
    fn states(&mut self, by: usize, on: &[&str], path: Path, split: Option<SplitWrite>) -> Result<Package, osis_base::ErrorClass> {
        let p = &mut self.nodes[by];
        let ts = osis_base::Ts::make(p.engine.wall(), 0).unwrap();
        let form = Form::Session([on.len() as u8; 16]);
        let mut cb = CommitBuilder::new(Kind::Content, ts, p.engine.tid(), path, form);
        cb.split = split;
        for t in on {
            let empty = osis_crdt::Fragment::default();
            let mut b = osis_crdt::DeltaBuilder::new(&empty, osis_crdt::Writer::new(ts, form.own_source(cb.author, CommitId([0; 32])), 1));
            b.apply(&osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Set(s("stated")) }, &osis_crdt::AnyView).unwrap();
            let (fragment, r) = b.finish().unwrap();
            let delta = osis_crdt::encode_delta(&osis_crdt::Delta { nonce: [7; 16], fragment }, &writer_ctx(form, cb.kind, ts, cb.author, 1, r.hi), None).unwrap();
            let mut a = AspectWrite::new(self.things[t], REG.name(), 1, r.hi, delta);
            a.purge_by = osis_base::PurgeBy::Writer;
            cb.aspects.push(a);
        }
        let b = sign(p, cb);
        self.nodes.iter().for_each(|p| p.clock.advance(1_000));
        let bytes = b.encode();
        CommitBlob::decode(&bytes).map_err(|_| osis_base::ErrorClass::BadInput)?;
        Ok(Package { id: b.id(), bytes, blobs: Vec::new(), under: Default::default() })
    }

    fn path(&self, things: &[&str], direct: &[u32], purge: usize) -> Path {
        let of = |n: &&str| if let Actor::Thing(t) = self.actor(n) { t } else { unreachable!() };
        Path { purge, things: things.iter().map(of).collect(), direct: direct.iter().map(|j| 1 << j).sum() }
    }
}

#[derive(Debug, PartialEq)]
enum Comes {
    Reads,
    /// Judged, and nothing.
    Invalid,
    /// For a grant that may come.
    Waits,
}

#[test]
fn a_path_is_judged_as_it_is_stated() {
    use Comes::*;
    let mut w = world();
    // what it writes, along what, the hops marked direct
    for (what, on, along, marks, want) in [
        ("through the actor it writes", "t", &["G"][..], &[][..], Reads),
        ("as itself", "t", &[], &[], Waits),
        ("through an actor that gives nothing", "t", &["N"], &[], Waits),
        ("through one it has no role on", "t", &["#0", "G"], &[], Waits),
        ("with one more between", "t", &["G", "N"], &[], Waits),
        ("a descent of two", "D", &["G"], &[], Reads),
        ("the grant beside it, marked", "D", &["G"], &[1], Reads),
        ("a mark on no such hop", "t", &["G"], &[1], Invalid),
        ("a mark on the first", "D", &["G"], &[0], Invalid),
        ("the descent in steps", "D", &["G", "E"], &[], Reads),
    ] {
        let path = w.path(along, marks, 0);
        let pk = w.states(1, &[on], path, None).unwrap();
        let t = w.things[on];
        let mut p = w.nodes[2].copy().unwrap();
        p.receive(&pk).unwrap();
        for opened in [false, true] {
            if opened {
                p.restart(1).unwrap();
            }
            let waits = p.engine.pending().iter().any(|x| x.0 == pk.id && matches!(x.1, Reason::MissingChain(_) | Reason::UnknownCreated(_)));
            let comes = match (p.engine.get(&t, &REG.name()).unwrap(), waits) {
                (Some(v), false) if v == s("stated") => Reads,
                (None, true) => Waits,
                (None, false) => Invalid,
                x => panic!("{what}: {x:?}"),
            };
            assert_eq!(comes, want, "{what}, opened {opened}");
        }
    }
}

// spec/wire.md §4 `Split`: a thing's path opens by the key that comes with its parts, whoever it was sealed
// to. One that lies takes its own thing's part with it, whichever comes first, and no other's.
#[test]
fn a_forged_entry_of_a_split_path_harms_its_own_thing() {
    let mut w = world();
    let secret = |w: &World, t: &str| w.nodes[1].engine.path_secret(&w.things[t]).expect("node 1 writes it");
    let good = |w: &World, t: &str| ((vec![w.things["G"]], 0), secret(w, t));
    let none = osis_crypto::Secret32::from_bytes([9; 32]);
    for (what, of_u, reads) in [
        ("both true", good(&w, "u"), true),
        ("sealed to nobody, its key beside it", ((vec![w.things["G"]], 0), none), true),
        ("to another thing's readers", ((vec![w.things["G"]], 0), secret(&w, "t")), true),
        ("through what gives nothing", ((vec![w.things["N"]], 0), secret(&w, "u")), false),
    ] {
        let things = [(w.things["t"], good(&w, "t")), (w.things["u"], of_u)].into();
        let pk = w.states(1, &["t", "u"], Path::default(), Some(SplitWrite { author: None, things })).unwrap();
        for first in ["t", "u"] {
            let mut p = w.nodes[2].copy().unwrap();
            let mut half = CommitBlob::decode(&pk.bytes).unwrap();
            let h = half.header.clone();
            half.parts.retain(|x| h.aspects[x.ai].tid == w.things[first]);
            for bytes in [half.encode(), pk.bytes.clone()] {
                _ = p.receive(&Package { bytes, ..pk.clone() });
            }
            let read = |p: &mut Peer, t: &str| p.engine.get(&w.things[t], &REG.name()).unwrap().is_some();
            assert_eq!((read(&mut p, "t"), read(&mut p, "u")), (true, reads), "{what}, {first} first");
        }
    }
}

// spec/commits.md §4 Unjudgeable: a path is judged, and waited for, no further than the first grant that gives nothing
// there. #2 knows of #1's removal from X and not that it was granted again, nor of X's grant on M: what #1 signs along
// both gives nothing, and waits for nothing. The second grant come, it waits for the rest of the path; that come, it gives.
#[test]
fn a_path_that_ends_is_judged_again() {
    let mut w = World::new(3);
    w.make(&["X", "M", "t", "U"]);
    let (m, t) = (w.things["M"], w.things["t"]);
    w.nodes[2].engine.unhold(Strong(m)).unwrap();
    w.given(&[("X", "#1", Admin), ("X", "#2", Read), ("t", "M", Admin), ("t", "#2", Read)]);
    w.removes(0, "X", "#1");
    w.tell();
    w.gone.insert(2);
    let before = w.made.len();
    w.grants(0, "X", "#1", Admin);
    w.grants(0, "M", "X", Admin);
    w.grants_with(1, "t", "U", Read, History::All);
    w.note();
    let along = osis_commit::Paths::One(w.path(&["X", "M"], &[], 0));
    let on_t = |p: &&Package| CommitBlob::decode(&p.bytes).is_ok_and(|b| b.header.aspects[0].tid == t && b.header.path == along);
    let stated = w.made[before..].iter().find(on_t).expect("a role commit of t along X and M").id;
    let of = |w: &World, on: &str| w.made[before..].iter().filter(|p| CommitBlob::decode(&p.bytes).unwrap().header.aspects[0].tid == w.things[on]).cloned().collect::<Vec<_>>();
    let stands = |w: &mut World| (w.nodes[2].engine.holds_commit(&stated), w.nodes[2].engine.pends(&stated), w.nodes[2].engine.gives(&stated));
    let serves = |w: &mut World, on: &str, only: Option<CommitId>| {
        let pass = w.nodes[2].engine.open_pass();
        for p in of(w, on).into_iter().filter(|p| only.is_none_or(|c| p.id == c)) {
            let _ = w.serves(2, &p);
        }
        w.nodes[2].engine.close_pass(pass).unwrap();
    };
    serves(&mut w, "t", None);
    assert_eq!(stands(&mut w), (true, false, false), "its path ends at X");
    assert!(w.nodes[2].engine.pending().is_empty());
    serves(&mut w, "X", None);
    serves(&mut w, "t", Some(stated));
    assert!(!stands(&mut w).2, "it waits for X's grant on M");
    w.gone.clear();
    w.tell();
    assert_eq!(stands(&mut w), (true, false, true));
}
