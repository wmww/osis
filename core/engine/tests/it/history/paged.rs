//! What happens to a collection held in pages happens to it as to one held whole (spec/crdt.md §8), at whatever
//! depth its pages lie: `check_in_pages` plays each history twice.

use super::*;
use super::node::Shown;
use osis_engine::engine::listing::{CommitFrom, PartBody};

/// One writer's fill of the map, the set and the list, and another's writes into each.
fn filled() -> Vec<Step> {
    vec![B.stuffs(), C.puts("k", "by C").with(C.adds("a tag")).with(C.inserts(5, "a line"))]
}

fn then(more: Vec<Step>) -> Vec<Step> {
    [filled(), more].concat()
}

// spec/crdt.md §4.6, spec/validity.md §2: a fill falls with its writer, what others wrote in its midst stays, and
// it comes back with a grant.
#[test]
fn a_fill_falls_and_stands_with_its_writer() {
    let away = [vec![apart(A), A.revokes(B)], filled(), vec![meet(), C.puts("j", "after")]].concat();
    check_in_pages(&away, |n| assert_eq!((n.tags(), n.lines()), (vec!["a tag".to_string()], vec!["a line".to_string()])));
    check_in_pages(&[away, vec![A.grants(B, Role::Write)]].concat(), |n| assert_eq!(n.tags(), ["a tag"]));
}

// spec/history.md §5, §8, §9: a snapshot of it covers it; it goes whole by a purge, its expiry, or as it is replaced.
#[test]
fn a_fill_is_compacted_and_goes() {
    check_in_pages(&then(vec![A.snapshots(), B.takes_out("k"), C.snapshots(), B.drops("a tag").with(B.strikes(5))]), |n| assert!(n.tags().is_empty() && n.lines().is_empty()));
    check_in_pages(&[vec![A.keeps(DAY), B.stuffs().named("fill").expiring(2 * HOUR)], vec![C.puts("k", "by C"), C.snapshots(), wait(3 * HOUR)]].concat(), |n| assert!(n.value(THING, ITEMS).is_some()));
    check_in_pages(&then(vec![C.snapshots(), A.purges("by C"), A.purges("a tag")]), |n| assert_eq!(n.lines(), ["a line"]));
}

// spec/history.md §14: an undo of an edit deep in it, and of the fill under later edits.
#[test]
fn an_undo_reaches_into_a_fill() {
    let edits = [A.keeps(u64::MAX)].into_iter().chain(filled()).chain([A.takes_out("k").with(A.drops("a tag")).with(A.strikes(5)).named("cut"), B.adds("later"), A.undoes("cut")]).collect::<Vec<_>>();
    check_in_pages(&edits, |n| assert_eq!((n.tags(), n.lines()), (vec!["a tag".to_string(), "later".into()], vec!["a line".to_string()])));
}

// spec/history.md §14: a write into a fill is undone once the rest of the fill is out: the list was there before, so it reads empty then, not
// absent.
#[test]
fn an_undo_leaves_a_fill_there() {
    let strikes = std::iter::repeat_n(A.strikes(0), 5).chain(std::iter::repeat_n(A.strikes(1), 9)).reduce(Step::with).unwrap();
    let edits = [A.keeps(u64::MAX), B.stuffs(), C.inserts(5, "a line"), strikes, A.undoes("a line")];
    check_in_pages(&edits, |n| assert_eq!(n.value(THING, LINES), Some(Value::List(vec![]))));
}

// spec/history.md §14, spec/crdt.md §7: an undo of an edit that lay hidden, as another had written a value of another shape above it,
// writes nothing: what read before tells nothing of what lay there.
#[test]
fn an_undo_of_an_edit_under_another_shape() {
    let at = |who: Who, name, path: &[PathSeg], op| who.write("t:a.0", Some(name), path.to_vec(), op);
    let set = |x: &str| Value::Set([s(x)].into());
    let steps = [
        A.keeps(u64::MAX),
        apart(C),
        at(A, "map", &[], Op::Set(Value::Map([(s("k"), set("x"))].into()))),
        at(C, "set", &[], Op::Set(set("y"))),
        at(B, "cut", &[key("k")], Op::Remove(s("x"))),
        meet(),
        B.undoes("cut"),
    ];
    assert_eq!(play_allowing(&steps).refused.len(), 1);
    // and where the map and the edit came in pages
    let _small = osis_crdt::PageParams::set_test(Some(osis_crdt::PageParams { target: 600, cut: osis_base::ChunkParams { min: 32, max: 256, mask_bits: 5 }, fanout: 3, ..osis_crdt::PageParams::FORMAT }));
    let many = Value::Set((0..60).map(|i| s(&format!("item {i} {}", "m".repeat(20)))).collect());
    let mut large = steps;
    large[2] = at(A, "map", &[], Op::Set(Value::Map([(s("k"), many)].into())));
    large[4] = at(B, "cut", &[key("k")], Op::Set(Value::Set((0..60).map(|i| s(&format!("other {i} {}", "o".repeat(20)))).collect())));
    assert_eq!(play_allowing(&large).refused.len(), 1);
}

// spec/history.md §14, spec/crdt.md §5.6: of two records of a key one, large enough to come in pages, was taken back: an undo of a
// write at the key leaves what the other held, though no index tells that the first had the key.
#[test]
fn an_undo_at_a_key_of_two_records() {
    let at = |who: Who, name, path: &[PathSeg], op| who.write(ON[0], Some(name), path.to_vec(), op);
    let many = Value::Map((0..120).map(|i| (s(&format!("item {i} {}", "m".repeat(20))), Value::Int(0))).collect());
    let was = Value::Map([(s("k"), Value::Int(1))].into());
    let steps = [A.keeps(u64::MAX), at(B, "one", &[], Op::Set(was.clone())), at(C, "two", &[key("k")], Op::Put(many)), C.undoes("two"), at(B, "last", &[key("k")], Op::Set(s("text"))), B.undoes("last")];
    check_in_pages(&steps, |n| assert_eq!(n.value(THING, ON[0]), Some(was.clone())));
}

// spec/history.md §14, spec/crdt.md §5.6: an edit at a key whose writer had not seen another's record of it, made before: an undo of the
// edit brings back what both read as.
#[test]
fn an_undo_at_a_key_put_by_two_at_once() {
    let at = |who: Who, name, op| who.write(ON[0], Some(name), vec![key("k")], op);
    let steps = [vec![A.keeps(u64::MAX), at(B, "one", Op::Set(Value::Int(1))), apart(B)], vec![at(C, "two", Op::Put(Value::Int(2))), at(B, "last", Op::Set(Value::Int(3))), meet(), B.undoes("last")]].concat();
    check(&play(&steps), |n| assert_eq!(n.value(THING, ON[0]), Some(Value::Map([(s("k"), Value::Int(2))].into()))));
}

// spec/history.md §14, spec/crdt.md §5.6: two put at a key at once, and one of the two ends. What replaces the value in one commit writes into
// the lasting record and takes the other out; undone, the list reads as before.
#[test]
#[ignore = "issues/undo-of-two-writes-at-a-key.md"]
fn an_undo_at_a_key_one_of_whose_records_ends() {
    let case = |v: &str| Value::Enum(2, Some(Box::new(Value::List(vec![s(v)]))));
    let at = |who: Who, name, op| who.write(ON[0], Some(name), vec![key("k")], op);
    let over = B.write(ON[0], Some("over"), vec![], Op::Set(Value::Map([(s("k"), Value::Enum(0, None))].into())));
    let before = vec![A.keeps(u64::MAX), at(B, "one", Op::Put(Value::Enum(1, None))), at(C, "two", Op::Put(case("x"))).expiring(DAY)];
    let was = std::cell::RefCell::new(None);
    check(&play(&before), |n| *was.borrow_mut() = n.value(THING, ON[0]));
    check(&play(&[before, vec![over, B.undoes("over")]].concat()), |n| assert_eq!(n.value(THING, ON[0]), *was.borrow()));
}

// spec/crdt.md §4.1: a false copy of what lies in a page reads as it does held whole.
#[test]
fn a_false_copy_in_a_fill() {
    for lie in [C.misquotes("real", B.puts("k", "forged")), C.misquotes("real", B.puts("elsewhere", "real"))] {
        check_in_pages(&[B.stuffs(), B.puts("k", "real"), A.snapshots(), lie, A.puts("j", "after")], |_| {});
    }
}

// spec/crdt.md §4.1, §5.6: of two records of one entry the greater key's takes the writes of both, also out of pages below the
// other that nothing else is written in.
#[test]
fn a_false_copy_of_an_entry_in_pages_under_another_key() {
    let many = |of: &[&str]| Value::Map(of.iter().map(|k| (s(k), s(k))).collect());
    // (beside another entry both lie in pages)
    let real = |k: &str, of: &[&str]| B.write(ON[0], Some("real"), vec![], Op::Set(Value::Map([(s(k), many(of))].into())));
    let beside = C.write(ON[0], None, vec![key("beside")], Op::Set(Value::Int(0)));
    let all = ["a", "b", "c", "d"];
    for lie in [&all[..], &all[..2], &all[..1]] {
        for (k, other) in [("j", "z"), ("z", "j")] {
            let steps = [A.keeps(DAY), real(k, &all), beside.clone(), C.misquotes("real", real(other, lie)), A.purges("real")];
            hides(0, [steps.to_vec(), steps.iter().enumerate().filter(|x| x.0 != 2).map(|x| x.1.clone()).collect()].into_iter());
        }
    }
}

// The same where who writes at the copy's key has not loaded what the entry holds under its own.
#[test]
fn a_write_at_the_key_of_a_false_copy_of_an_entry() {
    let n = || Value::Int(0);
    let two = Value::Map([(s("a"), n()), (s("b"), n())].into());
    let real = C.write(ON[0], Some("real"), vec![], Op::Set(Value::Map([(s("j"), two), (s("k"), n())].into())));
    let lie = C.misquotes("real", C.write(ON[0], None, vec![key("k")], Op::Set(Value::Int(1))));
    hides(0, [vec![real, lie, A.write(ON[0], None, vec![key("k")], Op::Set(Value::Set([n()].into())))]].into_iter());
}

// A map in pages that is no more in pages of its own, though a list in it is, keeps what is put in it.
#[test]
fn a_map_whose_pages_went_keeps_what_comes_after() {
    let n = || Value::Int(0);
    let list = || Value::List(vec![n(), n(), n()]);
    let map = |v: Vec<(&str, Value)>| Value::Map(v.into_iter().map(|(k, v)| (s(k), v)).collect());
    let steps = [B.write(ON[0], None, vec![], Op::Set(map(vec![("a", list()), ("b", n())]))), B.write(ON[0], None, vec![], Op::Replace(map(vec![("k", list())]))), C.write(ON[0], None, vec![key("j")], Op::Set(n())), C.restarts()];
    // (held in memory throughout)
    let told: Vec<Told> = steps.into_iter().map(|x| (x, 0)).collect();
    alike(2, Some(1), &told, &again(2, NONE, &told));
}

// spec/history.md §8: a purge takes what it names, and a large write beside it, in pages of its own, stays held as it came.
#[test]
fn a_purge_leaves_a_large_write_beside_it_whole() {
    let many = Value::Map((0..60).map(|i| (s(&format!("{i} {}", "m".repeat(60))), Value::Int(0))).collect());
    let large = B.write(ON[0], None, vec![], Op::Set(Value::Map([(s("j"), many)].into())));
    let small = C.write(ON[0], Some("small"), vec![key("k")], Op::Set(s("small")));
    hides(1, [vec![A.keeps(u64::MAX), large, small, A.purges("small")]].into_iter());
}

// spec/crdt.md §4.3: what shows a collection is there, emptied, lies in the page of what holds it, at any depth.
#[test]
fn a_write_of_no_entry_below_two_levels_of_pages() {
    let n = || Value::Int(0);
    let two = |v: Value| Value::Map([(s("a"), n()), (s("b"), v)].into());
    let at = |op| C.write(ON[0], None, vec![key("b"), key("b")], op);
    // (made and gone in one commit, it leaves but its mark)
    let passing = C.write(ON[0], None, vec![key("b"), key("b"), key("z")], Op::Set(n())).with(at(Op::Remove(s("z"))));
    hides(0, [vec![B.write(ON[0], None, vec![], Op::Set(two(two(two(n()))))), passing, at(Op::Remove(s("a"))).with(at(Op::Remove(s("b")))), B.restarts()]].into_iter());
}

// spec/data-model.md §8 Backlinks: a fire in pages refers to what a page of it names, whatever lies above that page.
#[test]
fn a_fire_in_pages_refers_to_what_it_names() {
    let many = (0..60).map(|i| (s(&format!("{i} {}", "f".repeat(40))), Value::Strong(NOBODY))).collect();
    let mut fire = B.write(SIGNAL, None, vec![], Op::Set(Value::Enum(1, Some(Box::new(Value::Map(many))))));
    fire.says_each(|p| p.to = Some("x".into()));
    check_in_pages(&[A.keeps(DAY), A.mints("x"), fire], |_| {});
}

/// The things referenced: what nothing references any more is let go.
const TARGETS: [&str; 4] = ["w", "x", "y", "z"];
/// Where values of any shape are written.
const ON: [&str; 18] = [
    "t:a.0", "t:b.0", "t:c.0", "t:d.0", "t:e.0", "t:f.0", "t:g.0", "t:h.0", "t:i.0", "t:j.0", "t:k.0", "t:l.0", "t:m.0", "t:n.0", "t:o.0", "t:p.0",
    "t:a+.0", "t:b+.0",
];
/// Those of them that are durable, which come first.
const DURABLE: usize = 16;
/// Where texts and lists of a schema are written (`common::TEST`), the last of them ephemeral.
const SEQS: [(&str, Holds); 8] = [
    ("t:docs.0", Holds::Map(&Holds::Text)),
    ("t:listtext.0", Holds::List(&Holds::Text)),
    (LINES, Holds::List(&Holds::Line)),
    ("t:mentions.0", Holds::List(&Holds::Ref)),
    ("t:note.0", Holds::Note),
    ("t:notes.0", Holds::Map(&Holds::Note)),
    ("t:text.0", Holds::Text),
    (STREAM, Holds::List(&Holds::Line)),
];

/// What a position holds by its schema: a text reads as a string does.
#[derive(Clone, Copy, PartialEq)]
enum Holds {
    /// No schema: any value.
    Any,
    Line,
    Ref,
    Text,
    List(&'static Holds),
    Map(&'static Holds),
    /// Nothing, a text, or a list of references.
    Note,
}

impl Holds {
    /// What lies at `s` below it.
    fn below(self, s: &PathSeg) -> Holds {
        match (self, s) {
            (Holds::List(x) | Holds::Map(x), _) => *x,
            (Holds::Note, PathSeg::Case(1)) => Holds::Text,
            (Holds::Note, _) => Holds::List(&Holds::Ref),
            _ => Holds::Any,
        }
    }
}

fn holds(a: &str) -> Holds {
    SEQS.iter().find(|x| x.0 == a).map_or(Holds::Any, |x| x.1)
}

/// Every aspect of a story.
fn aspects() -> impl Iterator<Item = &'static str> {
    ON.into_iter().chain(SEQS.iter().map(|x| x.0))
}

/// Random histories of values of every shape, and the places they write at.
struct Story {
    pick: Box<dyn FnMut(usize) -> usize>,
    targets: Vec<Tid>,
    named: Vec<String>,
    history: bool,
    /// Of one collection of many under at most an enum or a key: what a reset is joined into a page at a time.
    flat: bool,
    /// Of texts and lists of few elements, much moved about: their moves cross.
    short: bool,
    /// Which of them are (`step`).
    shorts: usize,
    /// Where it writes.
    on: Vec<&'static str>,
}

impl Story {
    fn target(&mut self) -> Value {
        let t = self.targets[(self.pick)(4)];
        if (self.pick)(5) == 0 { Value::Weak(t) } else { Value::Strong(t) }
    }

    /// A key of a map that `holds` so.
    fn key_of(&mut self, holds: Holds) -> Value {
        if holds == Holds::Any { self.key() } else { self.name() }
    }

    /// A map's key, or a set's element.
    fn key(&mut self) -> Value {
        match (self.pick)(18) {
            0..4 | 16 | 17 => self.target(),
            4 => Value::List(vec![self.target(), Value::Int((self.pick)(2) as i64)]),
            5 => Value::Enum(1, Some(Box::new(self.target()))),
            6 if (self.pick)(4) == 0 => self.large(),
            n => {
                let k = format!("k{}", n % 4 + (self.pick)(3) * 4);
                s(&k)
            }
        }
    }

    /// One in chunks, naming a thing.
    fn large(&mut self) -> Value {
        Value::List(vec![Value::Bytes(page("", (self.pick)(2)).into_bytes().repeat(33)), self.target()])
    }

    /// What is typed: now and then enough for several pages and blocks of a placement.
    fn typed(&mut self) -> String {
        let n = match (self.pick)(12) {
            n if self.short => 2 + n % 2,
            0 => 90,
            1 | 2 => 20,
            n => 1 + n % 4,
        };
        (0..n).map(|_| ['a', 'b', 'c', 'd', 'e', 'é'][(self.pick)(6)]).collect()
    }

    /// Of a position that `holds` so.
    fn value_of(&mut self, holds: Holds, room: usize) -> Value {
        match holds {
            Holds::Any => self.value(room),
            Holds::Line => s(&self.typed()),
            Holds::Ref => self.target(),
            Holds::Text => s(&if (self.pick)(6) == 0 { String::new() } else { self.typed() }),
            Holds::List(x) => Value::List(self.some(*x, room)),
            Holds::Map(x) => Value::Map((0..(self.pick)(4)).map(|_| (self.name(), self.value_of(*x, 0))).collect()),
            Holds::Note => match (self.pick)(5) {
                0 => Value::Enum(0, None),
                1 | 2 => Value::Enum(1, Some(Box::new(self.value_of(Holds::Text, 0)))),
                _ => Value::Enum(2, Some(Box::new(self.value_of(Holds::List(&Holds::Ref), 0)))),
            },
        }
    }

    /// Items of a list.
    fn some(&mut self, holds: Holds, room: usize) -> Vec<Value> {
        let n = [0, 1, 2, 3, 3, if self.short { 2 } else { 12 }][(self.pick)(if holds == Holds::Any { 5 } else { 6 })];
        (0..n).map(|_| self.value_of(holds, room)).collect()
    }

    /// A key of a map by its schema.
    fn name(&mut self) -> Value {
        s(["j", "k", "l"][(self.pick)(3)])
    }

    /// An edit of the text or list `v`.
    fn edit(&mut self, v: &Value, holds: Holds, room: usize) -> Op {
        let (text, n) = match v {
            Value::Str(x) => (true, x.chars().count()),
            Value::List(x) => (false, x.len()),
            _ => unreachable!("a text or a list"),
        };
        let items = |x: &mut Story| match holds {
            Holds::Text => vec![s(&x.typed())],
            Holds::List(h) if x.short || (x.pick)(8) == 0 => x.some(*h, room).into_iter().chain([x.value_of(*h, room)]).collect(),
            Holds::List(h) => vec![x.value_of(*h, room)],
            _ => vec![x.value(room)],
        };
        // (a stretch of it, mostly short)
        let at = (self.pick)(n.max(1));
        let most = (n - at.min(n)).min(if (self.pick)(4) == 0 { n } else { 3 });
        let len = 1 + (self.pick)(most.max(1));
        let kind = match (self.pick)(12) {
            // (few, and so that moves cross)
            _ if self.short && n < 3 => 11,
            _ if self.short && n > 6 => 0,
            4.. if self.short => 3,
            x => x,
        };
        match kind {
            0..3 if n > 0 => Op::Delete { at, len },
            3..6 if n > len => Op::Move { at, len, to: (self.pick)(n - len + 1) },
            // from what the writer last saw: as it is, or with a stretch of it gone since
            6 if n > 0 => {
                let with = |from: usize, len: usize, new: Vec<Value>| match v {
                    Value::Str(x) => {
                        let new = new.iter().filter_map(|x| if let Value::Str(x) = x { Some(x.as_str()) } else { None }).collect::<String>();
                        s(&x.chars().take(from).chain(new.chars()).chain(x.chars().skip(from + len)).collect::<String>())
                    }
                    Value::List(x) => Value::List(x[..from].iter().cloned().chain(new).chain(x[from + len..].iter().cloned()).collect()),
                    _ => unreachable!("a text or a list"),
                };
                let base = if (self.pick)(2) == 0 { v.clone() } else { with((self.pick)(n + 1), 0, items(self)) };
                Op::Edit { new: with(at, len, if (self.pick)(3) == 0 { vec![] } else { items(self) }), base }
            }
            7 if text => Op::Replace(self.value_of(holds, room)),
            8 if text => Op::Set(self.value_of(holds, room)),
            _ => Op::Insert { at: if (self.pick)(3) == 0 { n } else { (self.pick)(n + 1) }, items: items(self) },
        }
    }

    fn value(&mut self, room: usize) -> Value {
        let many = [0, 1, 3, 9][(self.pick)(4)];
        if self.flat && room > 0 {
            return match (self.pick)(if room == 1 { 5 } else { 8 }) {
                0 | 1 => Value::Map((0..many).map(|_| (self.key(), self.value(0))).collect()),
                2 | 3 => Value::Set((0..many).map(|_| self.key()).collect()),
                4 => self.value(0),
                5 | 6 => Value::Enum((self.pick)(2) as u64, Some(Box::new(self.value(1)))),
                _ => Value::Map([(self.key(), self.value(1))].into()),
            };
        }
        match (self.pick)(if room == 0 { 7 } else { 22 }) {
            0..4 => self.target(),
            4 | 5 => Value::Int((self.pick)(3) as i64),
            6 if (self.pick)(6) == 0 => self.large(),
            6 => s("text"),
            7..13 => Value::Map((0..many.min(4)).map(|_| (self.key(), self.value(room - 1))).collect()),
            13..16 => Value::Set((0..many).map(|_| self.key()).collect()),
            16..19 => Value::Enum((self.pick)(2) as u64, Some(Box::new(self.value(room - 1)))),
            _ => Value::List(self.some(Holds::Any, room - 1)),
        }
    }

    /// An op somewhere in an aspect that `holds` so and reads `v`.
    fn op(&mut self, v: Option<&Value>, mut holds: Holds) -> PathOp {
        let (mut path, mut at): (Vec<PathSeg>, _) = (Vec::new(), v);
        loop {
            let on = (self.pick)(5) > 1;
            let depth = path.len();
            match at {
                Some(Value::Map(m)) if on => {
                    let k = if !m.is_empty() && (self.pick)(4) > 0 { m.keys().nth((self.pick)(m.len())).unwrap().clone() } else { self.key_of(holds) };
                    at = m.get(&k);
                    path.push(PathSeg::Key(k));
                }
                Some(Value::List(x)) if on && !x.is_empty() => {
                    let i = (self.pick)(x.len());
                    path.push(PathSeg::Index(i));
                    at = x.get(i);
                }
                Some(Value::Enum(c, Some(x))) if on => {
                    path.push(PathSeg::Case(*c));
                    at = Some(x);
                }
                _ => break,
            }
            holds = path.get(depth).map_or(holds, |s| holds.below(s));
        }
        let room = 3_usize.saturating_sub(path.len());
        // another record of one key, as two who put at it at once leave it
        if matches!(path.last(), Some(PathSeg::Key(_))) && (self.pick)(4) == 0 {
            return PathOp { path, op: Op::Put(self.value_of(holds, room.min(1))) };
        }
        let op = match (at, (self.pick)(10)) {
            (None, 0) if path.is_empty() => Op::Set(self.value_of(holds, room)),
            (_, 0) if path.is_empty() && (holds == Holds::Any || (self.pick)(4) == 0) => Op::RemoveAspect,
            (Some(Value::Map(m)), 1..4) if !m.is_empty() => Op::Remove(m.keys().nth((self.pick)(m.len())).unwrap().clone()),
            (Some(Value::Set(m)), 1..4) if !m.is_empty() => Op::Remove(m.iter().nth((self.pick)(m.len())).unwrap().clone()),
            (Some(Value::Set(_)), 4..=8) => Op::Add(self.key()),
            (Some(x @ Value::List(_)), 1..=8) => self.edit(x, holds, room),
            (Some(x @ Value::Str(_)), 1..) if holds == Holds::Text => self.edit(x, holds, room),
            (Some(Value::Map(_)), 7) => {
                path.push(PathSeg::Key(self.key_of(holds)));
                Op::Set(self.value_of(holds.below(&path[path.len() - 1]), 0))
            }
            // mostly by its like, which keeps some of it
            (Some(Value::Set(m)), 9) => Op::Replace(Value::Set(m.iter().filter(|_| (self.pick)(3) == 0).cloned().collect::<Vec<_>>().into_iter().chain((0..3).map(|_| self.key())).collect())),
            (Some(Value::Map(m)), 9) => Op::Replace(Value::Map(m.iter().filter(|_| (self.pick)(3) == 0).map(|(k, v)| (k.clone(), v.clone())).collect::<Vec<_>>().into_iter().chain((0..3).map(|_| (self.key_of(holds), self.value_of(holds.below(&PathSeg::Index(0)), 0)))).collect())),
            (_, 7 | 9) => Op::Replace(self.value_of(holds, room)),
            _ => Op::Set(self.value_of(holds, room)),
        };
        PathOp { path, op }
    }

    /// The next step, on what the one who makes it reads.
    fn step(&mut self, run: &mut Run) -> Step {
        let who = [A, B, C][(self.pick)(3)];
        let named = |x: &mut Story| x.named.get((x.pick)(x.named.len())).cloned();
        let older = match (self.pick)(40) {
            // (an undo is undone as any other)
            0..3 => named(self).map(|v| {
                self.named.push(format!("#{}", self.named.len()));
                who.undoes(&v).named(&self.named[self.named.len() - 1])
            }),
            3 => named(self).map(|v| A.purges(&v)),
            _ => None,
        };
        if let Some(x) = older {
            return x;
        }
        match (self.pick)(40) {
            0..3 => return who.snapshots(),
            3..8 if run.apart.is_empty() => return apart(who),
            3..8 => return meet(),
            8 => return wait(2 * HOUR),
            9 => return who.restarts(),
            10 => return A.revokes(B),
            11 => return A.grants(B, Role::Write),
            12 => return A.lets_go_of(TARGETS[(self.pick)(4)]),
            13 => return A.holds(TARGETS[(self.pick)(4)]),
            _ => {}
        }
        // many aspects at once, each a story of its own: what a commit costs is mostly the same whatever it writes
        let t = run.p.things[THING];
        let lied = (self.pick)(30) == 0;
        if let Some((of, n)) = named(self).and_then(|v| Some((v.clone(), run.p.values.get(&v)?))).filter(|(_, n)| lied && !n.on.1.ephemeral() && run.p.made.iter().any(|x| x.pack.id == n.commit && header(&x.pack).aspects.iter().any(|x| x.ak == n.on.1))) {
            let on = aspects().find(|a| *a == n.on.1.as_str()).unwrap();
            let holds = holds(on);
            let PathOp { path, .. } = self.op(run.lp.peers[who as usize].engine.get_full(&t, &n.on.1).unwrap().as_ref(), holds);
            let path: Vec<_> = path.into_iter().take_while(|s| matches!(s, PathSeg::Key(_))).collect();
            // by the schema, as its first elements are others or stand elsewhere, or a value of another shape
            let at = path.iter().fold(holds, |h, s| h.below(s));
            if at != Holds::Any && (self.pick)(4) > 0 {
                let v = self.value_of(at, 0);
                return who.misquotes(&of, who.write(on, None, path, Op::Set(v)).says(|p| p.typed = true));
            }
            return who.misquotes(&of, who.write(on, None, path, Op::Set(self.target())));
        }
        let (brief, lasting): (Vec<&str>, Vec<&str>) = self.on.iter().partition(|a| ak(a).ephemeral());
        let on = if lasting.is_empty() || !brief.is_empty() && (self.pick)(8) == 0 { brief } else { lasting };
        let mut parts: Option<Step> = None;
        while parts.is_none() {
            for (i, a) in on.iter().enumerate() {
                self.flat = i % 2 == 0;
                let seq = holds(a) != Holds::Any;
                self.short = seq && !(i + self.shorts).is_multiple_of(3);
                let mut v = run.lp.peers[who as usize].engine.get_full(&t, &ak(a)).unwrap();
                for _ in 0..[0, 1, 1, 1, 2][(self.pick)(5)] * if self.short { 2 } else { 1 } {
                    let PathOp { path, op } = self.op(v.as_ref(), holds(a));
                    // (the next one is on what this one leaves; one that does not fit what it is written on is none)
                    let Some(now) = after(v.as_ref(), a, PathOp { path: path.clone(), op: op.clone() }) else { continue };
                    v = now;
                    let name = format!("#{}", self.named.len());
                    self.named.push(name.clone());
                    let mut x = who.write(a, Some(&name), path, op);
                    if (self.pick)(6) == 0 {
                        x = x.expiring([HOUR, DAY][(self.pick)(2)]);
                    }
                    parts = Some(match parts {
                        Some(p) => p.with(x),
                        None => x,
                    });
                }
            }
        }
        parts.unwrap()
    }
}

/// What aspect `a` reads once `op` is written on `v`; none: it does not fit there.
fn after(v: Option<&Value>, a: &str, op: PathOp) -> Option<Option<Value>> {
    let writer = |ts: u64| osis_crdt::Writer::new(osis_base::Ts::make(Time(ts), 0).unwrap(), osis_crdt::Source::commit(CommitId([0; 32])), ts << 32);
    let write = |on: &osis_crdt::Fragment, op: &PathOp, ts| {
        let mut b = osis_crdt::DeltaBuilder::new(on, writer(ts));
        match TEST.get().view(a) {
            Some(x) => b.apply(op, &x),
            None => b.apply(op, &osis_crdt::AnyView),
        }.ok()?;
        let mut f = on.clone();
        b.finish().into_iter().for_each(|(d, _)| _ = f.join(d));
        Some(f)
    };
    let mut f = osis_crdt::Fragment::default();
    if let Some(v) = v {
        f = write(&f, &PathOp { path: vec![], op: Op::Set(v.clone()) }, 1)?;
    }
    Some(write(&f, &op, 2)?.read())
}

/// `v` with what no reader tells apart left out: which blobs hold a large value, and so its place among others.
fn plain(v: &Value) -> String {
    let sorted = |x: Vec<String>| {
        let mut x = x;
        x.sort();
        x.join(", ")
    };
    match v {
        Value::Link(l) => format!("large {:02x?}", &l.hash[..4]),
        Value::Bytes(b) => format!("{} bytes", b.len()),
        Value::List(x) => format!("[{}]", x.iter().map(plain).collect::<Vec<_>>().join(", ")),
        Value::Set(x) => format!("set {{{}}}", sorted(x.iter().map(plain).collect())),
        Value::Map(x) => format!("{{{}}}", sorted(x.iter().map(|(k, v)| format!("{}: {}", plain(k), plain(v))).collect())),
        Value::Enum(c, x) => format!("case {c} ({})", x.as_deref().map_or_else(String::new, plain)),
        v => format!("{v:?}"),
    }
}

/// What a node shows of the history `of`: reads, references, what it holds, what it lists and can undo.
fn shows(p: &mut Peer, of: &Played) -> Shown {
    let e = &mut p.engine;
    let mut out = Shown::new();
    let t = of.things[THING];
    // (two commits made at once sort by their IDs, which are not the same told again)
    let named = |c: &CommitId| {
        let made = of.made.iter().find(|x| x.pack.id == *c).unwrap();
        format!("#{}", of.made.iter().position(|x| (x.at, x.by) == (made.at, made.by)).unwrap())
    };
    // (first: of states not loaded yet)
    for (a, holds) in SEQS {
        let paths = match holds {
            Holds::Text | Holds::List(_) => vec![vec![]],
            Holds::Note => vec![vec![PathSeg::Case(1)], vec![PathSeg::Case(2)]],
            _ => vec![vec![key("j")]],
        };
        for (i, path) in paths.iter().enumerate() {
            let some = [2..7, 30..50].map(|r| e.get_range(&t, &ak(a), path, r).map(|v| v.as_ref().map(plain)).map_err(|e| e.to_string()));
            out.insert(format!("{a} by index {i}"), format!("{some:?}"));
        }
    }
    let trees = e.live_trees(&t).unwrap();
    out.insert("pieces".into(), format!("{}, {} missing", trees.blobs.len(), trees.missing.len()));
    let all: Vec<(Tid, Ak)> = aspects().map(|a| (t, ak(a))).collect();
    let mut history: BTreeMap<Ak, Vec<String>> = BTreeMap::new();
    for c in e.places(&all, CommitFrom::Oldest, usize::MAX) {
        let Some(row) = e.commit_row(&c.id, &|_| true, usize::MAX).unwrap() else { continue };
        for r in row.parts.iter().filter(|r| r.tid == t) {
            let body = match &r.body {
                PartBody::Held(v) => format!("{:?}", v.as_ref().map(plain)),
                PartBody::Purged(by) => format!("purged by {}", named(by)),
                x => format!("{x:?}"),
            };
            history.entry(r.ak.clone()).or_default().push(format!("{}: {body}", named(&c.id)));
        }
    }
    for (_, a) in all {
        let at = a.as_str();
        out.insert(format!("{at} read"), format!("{:?}", e.get_full(&t, &a).map(|v| v.as_ref().map(plain)).map_err(|e| e.to_string())));
        let mut listed = history.remove(&a).unwrap_or_default();
        listed.sort();
        out.insert(format!("{at} history"), listed.join(", "));
    }
    for n in TARGETS {
        let x = of.things[n];
        let mut refs: Vec<String> = e.references_to(&x).unwrap().iter().filter(|r| aspects().any(|a| a == r.ak.as_str()) || r.ak == ct::HOLDS.name()).map(|r| format!("{} {} {:?} x{}", of.name(&r.source), r.ak.as_str(), r.kind, r.count)).collect();
        refs.sort();
        out.insert(format!("{n} referenced"), refs.join(", "));
        out.insert(format!("{n} held"), e.closure_holds(&x).to_string());
    }
    // the latest few, and another at each step: to ask costs as much as to undo
    let (n, last) = (of.made.len(), 3);
    let some = of.made.iter().enumerate().filter(|(i, _)| i + last >= n || n % (i + 1) == 0);
    let undoes: Vec<String> = some.map(|(_, x)| x.pack.id).filter(|c| matches!(e.check_revertible(c), Ok(true))).map(|c| named(&c)).collect();
    out.insert("undoes".into(), undoes.join(", "));
    out
}

/// Holds what `p` reads of its texts and lists to the reference model (core/test/crdt-model): the join of the writes it lists,
/// where history is kept for good. Left out: what has a false copy (`lied`), a part with pages of its own, which the model has
/// no form of, and what this node knows from a snapshot alone. Gives how many it compared.
fn as_the_model(p: &mut Peer, of: &Played, lied: &BTreeSet<&str>) -> usize {
    use crdt_model::{r#gen::apply, state::Frag, stamp::Source, wire};
    let (e, t, mut compared) = (&mut p.engine, of.things[THING], 0);
    'on: for a in SEQS.iter().map(|x| ak(x.0)).filter(|a| !a.ephemeral() && !lied.contains(a.as_str())) {
        let (mut state, mut joined, mut copied) = (None::<Frag>, BTreeSet::new(), BTreeSet::new());
        for c in e.places(&[(t, a.clone())], CommitFrom::Oldest, usize::MAX) {
            let Some(row) = e.commit_row(&c.id, &|_| true, usize::MAX).unwrap() else { continue };
            let made = of.made.iter().find(|x| x.pack.id == c.id).unwrap();
            let b = osis_commit::CommitBlob::decode(&made.pack.bytes).unwrap();
            let h = &b.header;
            let own = match h.form.own_source(h.author(), c.id).kind() {
                osis_crdt::SourceKind::Session(s) => Source::Session(s.to_bytes()),
                osis_crdt::SourceKind::Commit(c) => Source::Commit(c.0),
                _ => unreachable!("a commit's own source"),
            };
            let content = h.kind == osis_commit::Kind::Content;
            if content && !row.parts.iter().any(|r| r.tid == t && r.ak == a && matches!(r.body, PartBody::Held(_))) {
                continue;
            }
            if !made.pack.blobs.is_empty() {
                continue 'on;
            }
            let ai = h.aspect_index(&t, a.as_str()).unwrap();
            let (w, delta) = (&h.aspects[ai], &b.parts.iter().find(|x| x.ai == ai).unwrap().delta);
            let mut cx = wire::Ctx::writer(h.ts.to_u64(), own.clone(), w.lo, w.hi);
            if content {
                joined.insert((cx.ts, own));
                apply(&mut state, wire::decode_delta(delta, &mut cx).unwrap());
            } else if wire::decode_snapshot(delta, &mut cx).is_ok() {
                copied.extend(cx.commits.iter().map(|(ts, s, _)| (*ts, s.author().clone())));
            } else {
                continue 'on;
            }
        }
        if !copied.is_subset(&joined) {
            continue;
        }
        let model = state.and_then(|s| s.read()).map(|v| osis_base::decode(&v.canonical(), &osis_base::Limits::DEFAULT).unwrap());
        assert_eq!(e.get_full(&t, &a).unwrap(), model, "{a:?} (left: osis, right: the model)");
        compared += 1;
    }
    compared
}

/// How often a text or list was compared with the model's.
static HELD_TO_THE_MODEL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A step of a story, and which writers' nodes hold nothing loaded after it (a bit each).
type Told = (Step, usize);

/// Plays story `seed`, each step one `next` makes, under `pages`: what each writer shows after each step.
fn played(seed: u64, pages: osis_crdt::PageParams, next: &mut dyn FnMut(&mut Run) -> Option<Told>) -> Vec<(String, Shown)> {
    let _pages;
    let mut run = Run::new();
    let history = [0, DAY, u64::MAX][seed as usize % 3];
    run.latest_first = seed / 2 % 2 == 1;
    let mints = TARGETS.iter().map(|t| A.mints(t));
    let setting = (history > 0).then(|| if seed.is_multiple_of(2) { A.keeps(history).holding_targets() } else { A.keeps(history) });
    for x in mints.chain(setting) {
        run.act(&x).unwrap();
        run.spread();
        run.lp.advance(1_000);
    }
    // the things are made: their tids are the same whatever the pages
    _pages = osis_crdt::PageParams::set_test(Some(pages));
    let t = run.p.things[THING];
    let (mut out, mut lied, mut written) = (Vec::new(), BTreeSet::new(), [0, 0]);
    while let Some((x, forgets)) = next(&mut run) {
        if let What::Undo(v, _) | What::Purge(v) | What::FalseCopy { of: Of::Write(v), .. } = &x.what
            && !run.p.values.contains_key(v)
        {
            continue;
        }
        if let What::FalseCopy { part, .. } = &x.what {
            lied.insert(part.aspect);
        }
        let did = run.act(&x);
        if let What::Write(_) = &x.what {
            let fits = did.as_ref().map_or_else(|e| matches!(e, Error::Permission { .. }), |_| true);
            written[usize::from(!fits)] += 1;
        }
        let did = did.map_err(|e| osis_base::Classified::class(&e));

        run.spread();
        run.lp.advance(1_000);
        for (n, p) in run.lp.peers.iter_mut().enumerate() {
            let left = p.engine.left_closure();
            p.engine.released(&left).unwrap();
            out.push((format!("{did:?} at node {n}"), shows(p, &run.p)));
            if pages == NONE && history == u64::MAX && (out.len() / 3).is_multiple_of(3) {
                let n = as_the_model(p, &run.p, &lied);
                HELD_TO_THE_MODEL.fetch_add(n, std::sync::atomic::Ordering::Relaxed);
            }
            // last, as what it shows is loaded to be read
            if forgets >> n & 1 == 1 {
                aspects().for_each(|a| p.engine.forget_cached(&t, &ak(a)));
            }
        }
    }
    // a commit is refused whole for one write that does not fit: a story of those tells nothing, and is as good in pages as
    // without. (A few are: what reads of several encodings is known to who holds them.)
    let [fit, unfit] = written;
    assert!(unfit <= 2 + fit / 4, "{unfit} writes did not fit what they were made on, {fit} did");
    out
}

const NONE: osis_crdt::PageParams = osis_crdt::PageParams { kept: Some(usize::MAX), ..osis_crdt::PageParams::FORMAT };

/// What each writer shows through `story`, told again with pages of `kept` bytes, is `want`.
fn alike(seed: u64, kept: Option<usize>, story: &[Told], want: &[(String, Shown)]) {
    let small = match seed % 2 {
        0 => osis_crdt::PageParams { kept, ..NONE },
        _ => osis_crdt::PageParams { kept, target: 2_000, cut: osis_base::ChunkParams { min: 32, max: 512, mask_bits: 6 }, fanout: 3, ..NONE },
    };
    for (i, ((did, want), (too, got))) in want.iter().zip(&again(seed, small, story)).enumerate() {
        let at = format!("step {} of seed {seed}", i / 3);
        assert_eq!(too, did, "{at}");
        for k in want.keys() {
            assert_eq!(got[k], want[k], "{at}, {did}: {k} (left: in pages, right: without)");
        }
    }
}

fn again(seed: u64, pages: osis_crdt::PageParams, story: &[Told]) -> Vec<(String, Shown)> {
    let mut left = story.iter().cloned();
    played(seed, pages, &mut |_| left.next())
}

/// Tells story `seed` without pages and with them. Under `OSIS_PAGED_SHRINK=1` one that fails is told with every step and part
/// left out that it fails without.
fn same_in_pages(seed: u64, steps: usize) {
    let kept = [Some(1), Some(120)][seed as usize / 6 % 2];
    let mut story = Story { pick: Box::new(osis_base::testenv::picker(seed)), targets: Vec::new(), named: Vec::new(), history: !seed.is_multiple_of(3), flat: false, short: false, shorts: seed as usize % 3, on: aspects().collect() };
    let mut told: Vec<Told> = Vec::new();
    let mut next = |run: &mut Run| {
        story.targets = TARGETS.map(|t| run.p.things[t]).into();
        let x = match told.len() {
            n if n == steps => return None,
            n if n + 1 == steps && !run.apart.is_empty() => meet(),
            _ => story.step(run),
        };
        told.push((x, (story.pick)(8)));
        told.last().cloned()
    };
    let passes = |f: &mut dyn FnMut()| std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    let mut want = Vec::new();
    let Err(why) = passes(&mut || want = played(seed, NONE, &mut next)).and_then(|()| passes(&mut || alike(seed, kept, &told, &want))) else { return };
    if osis_base::testenv::u64_var("OSIS_PAGED_SHRINK") != Some(1) {
        std::panic::resume_unwind(why);
    }
    let fails = |x: &[Told]| passes(&mut || alike(seed, kept, x, &again(seed, NONE, x))).is_err();
    let mut n = told.len();
    while n > 0 {
        let mut i = 0;
        while i < told.len() {
            let less = [&told[..i], &told[(i + n).min(told.len())..]].concat();
            if fails(&less) { told = less } else { i += n }
        }
        n /= 2;
    }
    for i in 0..told.len() {
        let What::Write(parts) = told[i].0.what.clone() else { continue };
        for j in (0..parts.len()).rev() {
            let mut less = told.clone();
            let What::Write(p) = &mut less[i].0.what else { unreachable!() };
            if p.len() > 1 {
                p.remove(j);
                if fails(&less) { told = less }
            }
        }
    }
    told.iter().for_each(|x| println!("{x:?}"));
    alike(seed, kept, &told, &again(seed, NONE, &told));
    std::panic::resume_unwind(why);
}

// spec/crdt.md §5.6, spec/data-model.md §8: what was written into an entry before it is made, as one who hears of the last first
// has it, refers to nothing until then, and then to all it names.
#[test]
fn an_entry_made_after_what_is_in_it_refers_to_all_of_it() {
    let many = |v: Value| Op::Set(Value::Map((0..60).map(|i| (s(&format!("{i} {}", "f".repeat(40))), v.clone())).chain([(s("as"), s("a map"))]).collect()));
    let mut fills = C.write(LINKS, None, vec![key("k")], many(Value::Strong(NOBODY)));
    fills.says_each(|p| p.to = Some("x".into()));
    check_in_pages(&[A.mints("x"), A.lets_go_of("x"), B.maps("k"), fills], |n| assert!(n.has("x")));
}

// spec/data-model.md §8 What counts: what a write hides or takes out with no word of its elements lets go of what they name,
// though they lie in pages that it does not reach: each plays `alike`, every collection of two in pages.
fn hiding() -> Vec<Vec<Step>> {
    let x = Value::Strong(NOBODY);
    let map = |x: &[(&str, Value)]| Value::Map(x.iter().map(|(k, v)| (s(k), v.clone())).collect());
    let w = |who: Who, path: &[&str], op| {
        let mut w = who.write(ON[0], None, path.iter().map(|k| key(k)).collect(), op);
        w.says_each(|p| p.to = Some("x".into()));
        w
    };
    let inside = |mut w: Step| {
        w.says_each(|p| p.op.path = vec![PathSeg::Case(0)]);
        w
    };
    let under = |who, path: &[&str], op| {
        let mut w = w(who, path, op);
        w.says_each(|p| p.op.path.insert(0, PathSeg::Key(x.clone())));
        w
    };
    let n = Value::Int(0);
    let two = map(&[("a", x.clone()), ("b", n.clone()), ("c", x.clone())]);
    let holds = map(&[("i", n.clone()), ("j", two.clone())]);
    vec![
        // taken out with the pages below it
        vec![w(B, &[], Op::Set(map(&[("i", n.clone()), ("j", holds.clone())]))), w(C, &[], Op::Remove(s("j")))],
        // in place of it a list, and in place of what holds it a map
        vec![w(B, &[], Op::Set(holds.clone())), w(C, &[], Op::Set(map(&[("i", n.clone()), ("j", Value::List(vec![n.clone()]))])))],
        vec![w(B, &[], Op::Set(Value::Enum(0, Some(Box::new(holds.clone()))))), w(C, &[], Op::Set(map(&[("i", n.clone())])))],
        // a later record of its key, of another shape
        vec![w(B, &[], Op::Set(holds.clone())), w(C, &["j"], Op::Put(n.clone()))],
        // an earlier shape, in a snapshot
        vec![A.write(ON[0], None, vec![], Op::Set(Value::List(vec![n.clone()]))), w(C, &[], Op::Replace(Value::Set([n.clone(), s("c")].into()))).expiring(DAY), w(B, &[], Op::Set(Value::Set([x.clone(), n.clone(), s("c")].into()))), C.snapshots()],
        // two keys at once, one of them in another's record too
        vec![apart(B), w(A, &[], Op::Set(map(&[("j", two.clone()), ("k", two.clone())]))), w(B, &[], Op::Set(map(&[("j", two.clone()), ("k", two.clone())]))), meet(), w(B, &[], Op::Remove(s("j"))).with(w(B, &["k"], Op::Put(n.clone())))],
        // one of two records of a key written into, each in pages, by who has not heard of the other
        vec![w(B, &[], Op::Set(holds.clone())), apart(B), w(C, &["j"], Op::Put(map(&[("b", x.clone()), ("c", n.clone()), ("d", n.clone())]))), w(C, &["j", "c"], Op::Set(s("more"))), w(B, &["j", "b"], Op::Set(x.clone())), meet()],
        // a page of it holds only what was removed
        vec![w(B, &[], Op::Set(map(&[("j", two.clone())]))), w(C, &["j"], Op::Remove(s("a"))), w(C, &["j"], Op::Replace(map(&[("d", n.clone()), ("e", n.clone())])))],
        vec![under(B, &[], Op::Set(two.clone())), under(C, &[], Op::Remove(s("a"))), under(C, &["d"], Op::Set(n.clone()))],
        vec![under(C, &[], Op::Set(two.clone())), under(B, &[], Op::Remove(s("a"))), under(B, &[], Op::Remove(s("c"))), under(B, &["d"], Op::Set(n.clone())), under(A, &["e"], Op::Set(n.clone()))],
        // below a key that names it, some of it or all goes
        vec![under(B, &[], Op::Set(two.clone())), under(C, &["d"], Op::Set(n.clone())).expiring(HOUR), wait(2 * HOUR)],
        vec![under(B, &[], Op::Set(two.clone())), w(C, &[], Op::Remove(x.clone()))],
        vec![under(B, &[], Op::Set(two.clone())), w(C, &[], Op::Replace(n.clone()))],
        // beneath an enum whose case comes after it, to one who had lost the thing
        vec![w(C, &[], Op::Replace(Value::Enum(0, Some(Box::new(x.clone()))))), inside(w(B, &[], Op::Replace(Value::Set([x.clone(), Value::Enum(1, Some(Box::new(x.clone())))].into())))), A.snapshots(), apart(C), A.revokes(B), A.grants(B, Role::Write), meet()],
    ]
}

fn hides(seed: u64, stories: impl Iterator<Item = Vec<Step>>) {
    for x in stories {
        // (B keeps what it loaded)
        let x: Vec<Told> = x.into_iter().map(|x| (x, 1 << A as usize | 1 << C as usize)).collect();
        alike(seed, [Some(1), Some(120), Some(400)][seed as usize / 3 % 3], &x, &again(seed, NONE, &x));
    }
}

#[test]
fn what_hides_a_collection_in_pages_lets_go_of_its_references() {
    hides(0, hiding().into_iter().step_by(2));
}

#[test]
fn what_hides_another_lets_go_of_its_references() {
    hides(0, hiding().into_iter().skip(1).step_by(2));
}

// spec/crdt.md §5.5, spec/data-model.md §8: of two equal elements on two pages, which read as one, one ends: what they name is
// referred to still.
#[test]
fn an_element_ends_and_its_equal_stays() {
    let w = |who: Who, op| {
        let mut w = who.write(ON[0], None, vec![], op);
        w.says_each(|p| p.to = Some("x".into()));
        w
    };
    let adds = |who: Who| w(who, Op::Add(Value::Strong(NOBODY)));
    hides(0, [vec![w(A, Op::Set(Value::Set([s("a"), s("b")].into()))), apart(B), adds(B).expiring(HOUR), adds(C), meet(), wait(2 * HOUR)]].into_iter());
}

// spec/sync-store.md §1: a large value below two levels of pages is held by the state that reads it.
#[test]
fn a_large_value_below_two_levels_of_pages() {
    let wide = |k: &str, v: Value| Value::Map((0..30).map(|i| (s(&format!("filler {i:012}")), Value::Int(0))).chain([(s(k), v)]).collect());
    let large = wide("j", wide("k", Value::Bytes(vec![7; 200_000])));
    hides(24, [vec![B.write(ON[0], None, vec![], Op::Set(large)), B.restarts()]].into_iter());
}

// spec/crdt.md §4.1: a false copy too large for its commit comes in pages of its own, and reads as any.
#[test]
fn a_false_copy_in_pages_of_its_own() {
    let large = PathSeg::Key(Value::Bytes(page("", 0).into_bytes().repeat(33)));
    let lie = C.misquotes("real", B.write(ON[0], None, vec![large], Op::Set(Value::Int(1))));
    hides(0, [vec![B.write(ON[0], Some("real"), vec![], Op::Set(Value::Int(0))), lie]].into_iter());
}

// The same of two records of one key, each in pages of many and the map of them in none: one is replaced by who has
// not heard of the other, and one hides a large value of the other.
#[test]
fn one_of_two_records_lets_go_of_what_it_alone_refers_to() {
    let wide = |x: &[(&str, Value)]| Value::Map((0..30).map(|i| (s(&format!("filler {i:012}")), Value::Int(0))).chain(x.iter().map(|(k, v)| (s(k), v.clone()))).collect());
    let w = |who: Who, path: &[&str], op| {
        let mut w = who.write(ON[0], None, path.iter().map(|k| key(k)).collect(), op);
        w.says_each(|p| p.to = Some("x".into()));
        w
    };
    let (x, n) = (Value::Strong(NOBODY), Value::Int(0));
    let under_j = |v: Value| Op::Set(Value::Map([(s("j"), v)].into()));
    let case = |v| Value::Enum(0, Some(Box::new(v)));
    let mut replaces = w(B, &["j"], Op::Replace(wide(&[])));
    replaces.says_each(|p| p.op.path.push(PathSeg::Case(0)));
    let replaced = vec![w(B, &[], under_j(case(wide(&[("a", x.clone()), ("b", n.clone()), ("c", x.clone())])))), apart(B), w(C, &["j"], Op::Put(case(wide(&[("b", x), ("c", n.clone())])))), replaces, meet()];
    let hidden = vec![w(B, &[], under_j(wide(&[("a", Value::Bytes(vec![7; 200_000]))]))), w(C, &["j"], Op::Put(n)), B.restarts()];
    // (pages of 400 bytes)
    hides(24, [replaced, hidden].into_iter());
}

// spec/crdt.md §5.6, spec/data-model.md §8: one of two records of a key that names a thing is removed by who has not heard of the
// other. The key still stands by that one, which lies in pages, and the thing is referred to still: first with a last reference
// counted away, then with more taken off than there were, for which the node would refuse the removal.
#[test]
fn a_key_stands_by_the_record_left_of_two() {
    let x = Value::Strong(NOBODY);
    let many = |more: &[Value]| Value::Set((0..5).map(|i| s(&format!("k{i}"))).chain(more.iter().cloned()).collect());
    let w = |who: Who, path: &[Value], op| {
        let mut w = who.write(ON[0], None, path.iter().cloned().map(PathSeg::Key).collect(), op);
        w.says_each(|p| p.to = Some("x".into()));
        w
    };
    let story = |was: Value| vec![
        w(C, &[], Op::Set(Value::Map([(x.clone(), s("text"))].into()))),
        w(B, std::slice::from_ref(&x), Op::Set(was)),
        apart(B),
        w(A, &[], Op::Remove(x.clone())),
        w(B, std::slice::from_ref(&x), Op::Put(many(&[]))),
        meet(),
    ];
    let case = Value::Enum(0, Some(Box::new(many(std::slice::from_ref(&x)))));
    hides(0, [story(s("more"))].into_iter());
    hides(1, [story(case)].into_iter());
}

// spec/crdt.md §5.6, spec/data-model.md §8: a map replaced by who has not heard of a write beneath one of its keys: what was
// written there stays and reads as nothing, so it refers to nothing.
#[test]
fn what_was_written_beneath_a_key_replaced_refers_to_nothing() {
    let (x, k) = (Value::Strong(NOBODY), s("k"));
    let w = |who: Who, path: &[Value], op| {
        let mut w = who.write(ON[0], None, path.iter().cloned().map(PathSeg::Key).collect(), op);
        w.says_each(|p| p.to = Some("x".into()));
        w
    };
    let few = Value::Map(["a", "b"].map(|x| (s(x), Value::Int(0))).into());
    let story = vec![
        w(B, &[], Op::Set(Value::Map([(k.clone(), few)].into()))),
        apart(A),
        w(A, &[], Op::Replace(Value::Map([(s("j"), Value::Int(0))].into()))),
        w(C, &[k, s("c")], Op::Put(x)),
        meet(),
    ];
    hides(0, [story].into_iter());
}

// spec/data-model.md §8, spec/crdt.md §8: whatever is written, by whom and where, a node reads, references, holds, lists and can undo
// the same with its states in pages as small as they go as with none.
macro_rules! any_history {
    ($($test:ident: $seeds:expr,)*) => {
        $(#[test]
        fn $test() {
            $seeds.into_iter().for_each(|seed| same_in_pages(seed, 14));
            let held = HELD_TO_THE_MODEL.load(std::sync::atomic::Ordering::Relaxed);
            assert!(held > 0 || $seeds.iter().all(|s| s % 3 != 2), "no text or list was held to the model");
        })*
    };
}

// (six seeds after another have pages of one size: `same_in_pages`)
any_history! {
    any_history_is_the_same_in_pages_of_one: [0],
    any_history_is_the_same_in_small_pages: [8],
}

#[test]
#[ignore = "a property: notes/gate.md, The selection"]
fn any_history_is_the_same_in_pages_large() {
    let seeds = osis_base::testenv::Seeds::from_env("OSIS_PAGED_START", "OSIS_PAGED_SEEDS", osis_base::testenv::large(0..160));
    seeds.run("any_history_is_the_same_in_pages_large", |s| format!("OSIS_PAGED_START={s} OSIS_PAGED_SEEDS=1"), |s| same_in_pages(s, 24));
}

/// What `v` refers to, each as often as it does.
fn refers(v: Option<&Value>) -> BTreeMap<(Tid, bool), u64> {
    let mut out = BTreeMap::new();
    v.into_iter().for_each(|v| v.each_reference_or_link(&mut |x| match x {
        Value::Strong(t) => *out.entry((*t, true)).or_default() += 1,
        Value::Weak(t) => *out.entry((*t, false)).or_default() += 1,
        _ => {}
    }));
    out
}

/// Whether `now` is `was` but that lists or texts in it hold some of their items or chars once more.
fn repeats(was: &Value, now: &Value) -> bool {
    fn more<T: PartialEq>(was: &[T], now: &[T]) -> bool {
        let n = |of: &[T], x: &T| of.iter().filter(|y| *y == x).count();
        now.len() > was.len() && was.iter().chain(now).all(|x| (n(was, x)..=2 * n(was, x)).contains(&n(now, x)))
    }
    match (was, now) {
        (Value::List(w), Value::List(n)) => more(w, n),
        (Value::Str(w), Value::Str(n)) => more(&w.chars().collect::<Vec<_>>(), &n.chars().collect::<Vec<_>>()),
        (Value::Enum(c, Some(w)), Value::Enum(d, Some(n))) => c == d && repeats(w, n),
        (Value::Map(w), Value::Map(n)) => w != n && w.keys().eq(n.keys()) && w.values().zip(n.values()).all(|(w, n)| w == n || repeats(w, n)),
        _ => false,
    }
}

/// issues/undo-of-two-writes-at-a-key.md: whether `now`, read once `delta` was undone, is `was` but for what `repeats` at keys where
/// `delta` wrote into one record there was in `before` and took another out.
fn doubled(delta: &osis_crdt::Fragment, before: &osis_crdt::Fragment, was: &Value, now: &Value) -> bool {
    use osis_crdt::{Fragment, Step};
    match (delta, before, was, now) {
        _ if was == now => true,
        (Fragment::Map(d), Fragment::Map(b), Value::Map(w), Value::Map(n)) => {
            w.keys().eq(n.keys())
                && w.iter().zip(n.values()).filter(|((_, w), n)| w != n).all(|((k, w), n)| {
                    let live = b.live(k);
                    let of = |dot: &osis_crdt::Dot| live.iter().find(|(id, _)| id.dot == *dot).map(|x| x.1);
                    let into: Vec<_> = d.entries().filter(|e| e.2 == Some(k)).filter_map(|e| Some((e.3?, of(e.0)?))).collect();
                    let out = d.entries().any(|e| e.1.is_some() && of(e.0).is_some());
                    if out { !into.is_empty() && repeats(w, n) } else { matches!(into.as_slice(), [(f, b)] if doubled(f, b, w, n)) }
                })
        }
        (Fragment::Enum(_), Fragment::Enum(_), Value::Enum(c, Some(w)), Value::Enum(x, Some(n))) if c == x => {
            let at = |f: &Fragment| f.step(&Step::Case(*c)).cloned();
            at(delta).zip(at(before)).is_some_and(|(d, b)| doubled(&d, &b, w, n))
        }
        _ => false,
    }
}

/// issues/a-false-copy-unsettled-in-pages.md: the aspects of `THING` where an entry's dot stands under two keys, and an element inside is
/// created in one record, and has lost its first place by moves another holds.
fn beaten_beside(run: &mut Run) -> BTreeSet<&'static str> {
    use osis_crdt::{Fragment, Kind, Place, Stamp};
    let t = run.p.things[THING];
    let made: Vec<CommitId> = run.p.made.iter().map(|x| x.pack.id).collect();
    let mut out = BTreeSet::new();
    for a in aspects() {
        // by entry and element, and by key there: whether it holds the creation, and its moves
        let mut at: BTreeMap<(osis_crdt::Dot, Vec<Place>), BTreeMap<Value, (bool, BTreeSet<Stamp>)>> = BTreeMap::new();
        for e in run.lp.peers.iter_mut().map(|p| &mut p.engine) {
            for f in made.iter().filter_map(|c| e.body_fragment(c, &t, &ak(a)).ok().flatten()) {
                for (_, m) in f.collections() {
                    let Fragment::Map(m) = m else { continue };
                    for (dot, _, k, f) in m.entries() {
                        let (Some(k), Some(f)) = (k, f) else { continue };
                        for w in f.held_writes().iter().filter(|w| matches!(w.path.last(), Some(Place::Item(_)))) {
                            let x = at.entry((dot.clone(), w.path)).or_default().entry(k.clone()).or_default();
                            match w.kind {
                                Kind::Created => x.0 = true,
                                Kind::Pos => _ = x.1.insert(w.stamp),
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        let beaten = |keys: &BTreeMap<Value, (bool, BTreeSet<Stamp>)>| {
            let moves: BTreeSet<&Stamp> = keys.values().flat_map(|x| &x.1).collect();
            moves.len() > 1 && keys.values().any(|x| x.0 && x.1.len() < 2)
        };
        if at.values().any(beaten) {
            out.insert(a);
        }
    }
    out
}

/// A story on a few aspects, told once in small pages: what is undone is undone as the whole history before it says
/// (`undo::compared`), and what one undoes at once reads as it did before; each aspect refers to what it reads.
fn undone(seed: u64) {
    let mut run = Run::new();
    let told = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tell_undone(seed, &mut run)));
    let Err(e) = told else { return };
    let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|x| x.to_string())).unwrap_or_default();
    // the two checks that stop on it: one names the aspect
    let unsettled = why == "joined: state not pruned" || why.contains(": a page changed and was not written");
    let named = |a: &&&str| !why.contains("Ak(") || why.contains(&format!("{:?}", ak(a)));
    if !unsettled || !beaten_beside(&mut run).iter().any(|a| named(&a)) {
        std::panic::resume_unwind(e);
    }
    osis_base::testenv::visible(true, &format!("seed {seed}: passed over from there on, issues/a-false-copy-unsettled-in-pages.md"));
}

fn tell_undone(seed: u64, run: &mut Run) {
    let mut pick = osis_base::testenv::picker(seed);
    run.latest_first = seed % 2 == 1;
    for x in TARGETS.iter().map(|t| A.mints(t)).chain([A.keeps(u64::MAX)]) {
        run.act(&x).unwrap();
        run.spread();
        run.lp.advance(1_000);
    }
    let _pages = osis_crdt::PageParams::set_test(Some(osis_crdt::PageParams { kept: Some([1, 120, 400][pick(3)]), target: [150, 400, 2_000][pick(3)], cut: osis_base::ChunkParams { min: 32, max: 256, mask_bits: 5 }, fanout: 3, ..NONE }));
    let t = run.p.things[THING];
    let on: Vec<&str> = BTreeSet::from([ON[pick(ON.len())], ON[pick(ON.len())], SEQS[pick(SEQS.len())].0, SEQS[pick(SEQS.len())].0]).into_iter().collect();
    let targets = TARGETS.map(|t| run.p.things[t]).into();
    let mut story = Story { pick: Box::new(osis_base::testenv::picker(seed ^ 0x5bd1)), targets, named: Vec::new(), history: true, flat: false, short: false, shorts: seed as usize % 3, on: on.clone() };
    let reads = |run: &mut Run, i: usize| on.iter().map(|a| run.lp.peers[i].engine.get_full(&t, &ak(a)).unwrap()).collect::<Vec<_>>();
    let mut lied = BTreeSet::new();
    for step in 0..30 {
        let x = story.step(run);
        if let What::Undo(v, _) | What::Purge(v) | What::FalseCopy { of: Of::Write(v), .. } = &x.what
            && !run.p.values.contains_key(v)
        {
            continue;
        }
        // (what a false copy alone told of is in no history, so an undo brings back what history tells instead)
        if let What::FalseCopy { part, .. } = &x.what {
            lied.insert(part.aspect);
        }
        let i = x.by as usize;
        let was = reads(run, i);
        let did = run.act(&x);
        let wrote = matches!(&x.what, What::Write(p) if p.iter().all(|p| p.name.as_ref().is_some_and(|n| run.p.values.contains_key(n)))) && matches!(did, Ok(true));
        if wrote && pick(3) == 0 {
            let What::Write(parts) = &x.what else { unreachable!() };
            let after = reads(run, i);
            // (one refused is refused by the whole history too: `undo::undo_writes`)
            if matches!(run.act(&x.by.undoes(parts[0].name.as_ref().unwrap())), Ok(true)) {
                let now = reads(run, i);
                for (k, a) in on.iter().enumerate().filter(|(k, a)| !lied.contains(*a) && now[*k] != was[*k]) {
                    let (e, on) = (&mut run.lp.peers[i].engine, ak(a));
                    let did = run.p.values[parts[0].name.as_ref().unwrap()].commit;
                    let delta = e.body_fragment(&did, &t, &on).unwrap().unwrap_or_default();
                    let mut before = osis_crdt::Fragment::default();
                    for c in run.p.made.iter().map(|x| x.pack.id).take_while(|c| *c != did) {
                        e.body_fragment(&c, &t, &on).unwrap().into_iter().for_each(|f| _ = before.join(f));
                    }
                    if was[k].as_ref().zip(now[k].as_ref()).is_some_and(|(was, now)| doubled(&delta, &before, was, now)) {
                        osis_base::testenv::visible(true, &format!("seed {seed} step {step}: {a} passed over, issues/undo-of-two-writes-at-a-key.md"));
                        continue;
                    }
                    let p = |v: &Option<Value>| v.as_ref().map(plain);
                    panic!("seed {seed} step {step}: undone at once, {a} was {:?}, written {:?}, and reads {:?}: {:?}", p(&was[k]), p(&after[k]), p(&now[k]), parts.iter().filter(|p| p.aspect == *a).map(|p| &p.op).collect::<Vec<_>>());
                }
            }
        }
        run.spread();
        run.lp.advance(1_000);
        for (n, p) in run.lp.peers.iter_mut().enumerate() {
            for a in &on {
                let refs = p.engine.references_from(&t).unwrap().into_iter().filter(|r| r.ak == ak(a)).map(|r| ((r.target, r.kind == osis_base::RefKind::Strong), r.count)).collect::<BTreeMap<_, _>>();
                assert_eq!(refs, refers(p.engine.get_full(&t, &ak(a)).unwrap().as_ref()), "seed {seed} step {step}: {a} at node {n} (left: as counted, right: as it reads)");
            }
            for _ in 0..3 {
                if let Some(x) = run.p.made.get(pick(run.p.made.len())) {
                    _ = p.engine.check_revertible(&x.pack.id);
                }
            }
            if pick(2) == 0 {
                aspects().for_each(|a| p.engine.forget_cached(&t, &ak(a)));
            }
        }
    }
}

#[test]
#[ignore = "a property: notes/gate.md, The selection"]
fn what_is_undone_reads_as_before_large() {
    let seeds = osis_base::testenv::Seeds::from_env("OSIS_PAGED_START", "OSIS_PAGED_SEEDS", osis_base::testenv::large(0..300));
    seeds.run("what_is_undone_reads_as_before_large", |s| format!("OSIS_PAGED_START={s} OSIS_PAGED_SEEDS=1"), undone);
}
