#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! spec/versioning.md §4, §5: what one revision of a schema wrote, the next reads and edits.

use crate::common::*;
use osis::internals::schema::{Schema, Type, check, parse, typed_read, value_at};
use osis::{Path, Step, Value};

/// Each change a revision may make of a type `x`: its text before and after.
const CHANGES: [(&str, &str); 11] = [
    ("string", "string"),
    ("int", "counter<int>"),
    ("float", "max<float>"),
    ("int", "min<int>"),
    ("struct { a 0: int, b 1: string }", "struct { a 0: int, b 1: string, c 2: int = 7 }"),
    ("struct { b 1: string }", "struct { b 1: string, c 2: option<string>, d 3: in = { p: 1, q: \"q\" } }"),
    ("struct { a 0: int, b 1: string, gone 2: string }", "struct { a 0: int, b 1: string, reserved 2 }"),
    ("struct { a 0: in }", "struct { renamed 0: in }"),
    ("enum { none 0, text 1 (string) }", "enum { none 0, text 1 (string), more 2 (in) }"),
    ("any", "any"),
    ("struct { b 1: string }", "struct { b 1: string, l 2: list<int> = [1, 2], t 3: text = \"abc\", n 4: counter<int> = 5, m 5: map<int, int> = { 1: 2 } }"),
];
/// Where `x` is. The last two are atomic: no wrapper goes there.
const PLACES: [&str; 8] = ["x", "struct { f 0: x, g 1: string }", "list<x>", "map<string, x>", "option<x>", "map<int, list<x>>", "set<x>", "map<x, string>"];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Size {
    Small,
    /// Every string is stored apart, as a link (spec/data-model.md §6).
    Large,
    /// The state is stored in pages (past 3 KiB).
    Paged,
}

/// A text of a field that goes: kept in the state, shown to nobody.
const GONE: &str = "gone";

/// The `i`th value of `ty`, of every field and with `n` of whatever it collects.
fn value(s: &Schema, ty: &Type, i: i64, size: Size) -> Value {
    let n = if size == Size::Paged { 60 } else { 2 };
    let inner = |ty: &Type, j: i64| value(s, ty, i * 1000 + j, if size == Size::Paged { Size::Small } else { size });
    match s.expand(ty).unwrap().as_ref() {
        Type::Counter(t) | Type::Max(t) | Type::Min(t) => value(s, t, i, size),
        Type::Int | Type::Any => Value::Int(i),
        Type::Float => Value::float(i as f64 + 0.5),
        // (every other one: a collection holds both kinds)
        Type::String | Type::Text => Value::Str(format!("text {i:08} {}", if size == Size::Large && i % 2 == 1 { "x".repeat(140_000) } else { "y".repeat(20) })),
        Type::List(e) => Value::List((0..n).map(|j| inner(e, j)).collect()),
        Type::Set(e) => Value::Set((0..n).map(|j| inner(e, j)).collect()),
        Type::Map(k, v) => Value::Map((0..n).map(|j| (inner(k, j), inner(v, j))).collect()),
        Type::Struct(st) => {
            let field = |id: &u64, f: &osis::internals::schema::Field| (Value::Int(*id as i64), if f.name == GONE { Value::Str(format!("{GONE}{i}")) } else { value(s, &f.ty, i, size) });
            Value::Map(st.fields.iter().map(|(id, f)| field(id, f)).collect())
        }
        Type::Enum(en) => {
            let (id, c) = en.cases.iter().next_back().unwrap();
            Value::Enum(*id, c.payload.as_ref().map(|p| Box::new(value(s, p, i, size))))
        }
        t => panic!("{t:?}"),
    }
}

/// `v` with one thing in it changed, each way its type `ty` can be: and which part of its elements that takes away whole,
/// one in so many (0: none).
fn edits(s: &Schema, ty: &Type, v: &Value) -> Vec<(Value, usize)> {
    let fresh = |ty: &Type| value(s, ty, 99, Size::Small);
    let mut out = Vec::new();
    match (s.expand(ty).unwrap().as_ref(), v) {
        (Type::Counter(_) | Type::Max(_) | Type::Int | Type::Any, Value::Int(i)) => out.push((Value::Int(i + 1), 0)),
        (Type::Min(_), Value::Int(i)) => out.push((Value::Int(i - 1), 0)),
        (Type::Max(_) | Type::Float, Value::Float(f)) => out.push((Value::float(f.get() + 1.0), 0)),
        (Type::String | Type::Text, Value::Str(x)) => out.push((Value::Str(format!("{x}!")), 0)),
        (Type::List(e), Value::List(l)) => {
            let at = l.len() - 1;
            let put = |f: &dyn Fn(&mut Vec<Value>)| {
                let mut l = l.clone();
                f(&mut l);
                Value::List(l)
            };
            out.push((put(&|l| l.insert(1, fresh(e))), 0));
            out.push((put(&|l| drop(l.remove(at))), l.len()));
            out.extend(edits(s, e, &l[at]).into_iter().map(|(x, d)| (put(&|l| l[at] = x.clone()), d * l.len())));
        }
        (Type::Set(e), Value::Set(l)) => {
            // the last: where sizes differ, the large one
            let last = l.iter().next_back().unwrap();
            out.push((Value::Set(l.iter().cloned().chain([fresh(e)]).collect()), 0));
            out.push((Value::Set(l.iter().filter(|x| *x != last).cloned().collect()), l.len()));
        }
        (Type::Map(k, e), Value::Map(m)) => {
            let (key, x) = m.iter().next_back().unwrap();
            let put = |k: Value, x: Value| Value::Map(m.iter().map(|(a, b)| (a.clone(), b.clone())).filter(|(a, _)| *a != k).chain([(k.clone(), x)]).collect());
            out.push((put(fresh(k), fresh(e)), 0));
            out.push((Value::Map(m.iter().filter(|(a, _)| *a != key).map(|(a, b)| (a.clone(), b.clone())).collect()), m.len()));
            out.extend(edits(s, e, x).into_iter().map(|(x, d)| (put(key.clone(), x), d * m.len())));
        }
        (Type::Struct(st), Value::Map(m)) => {
            for (id, f) in &st.fields {
                let k = Value::Int(*id as i64);
                out.extend(edits(s, &f.ty, m.get(&k).unwrap()).into_iter().map(|(x, d)| {
                    let mut m = m.clone();
                    m.insert(k.clone(), x);
                    (Value::Map(m), d)
                }));
            }
        }
        (Type::Enum(en), Value::Enum(id, p)) => {
            for (i, c) in en.cases.iter().filter(|(i, _)| *i != id) {
                out.push((Value::Enum(*i, c.payload.as_ref().map(|p| Box::new(fresh(p)))), 1));
            }
            if let (Some(t), Some(p)) = (&en.cases[id].payload, p) {
                out.extend(edits(s, t, p).into_iter().map(|(x, d)| (Value::Enum(*id, Some(Box::new(x))), d)));
            }
        }
        (t, v) => panic!("{t:?} {v:?}"),
    }
    out
}

/// Each struct field of `v`, and each position above it, by way of the first of what collects it.
fn paths(s: &Schema, ty: &Type, v: &Value) -> Vec<Path> {
    let under = |step: Step, ty: &Type, v: &Value| paths(s, ty, v).into_iter().map(move |p| Path([vec![step.clone()], p.0].concat()));
    let mut out = vec![Path::root()];
    match (s.expand(ty).unwrap().as_ref(), v) {
        (Type::List(e), Value::List(l)) => out.extend(under(Step::Index(0), e, &l[0])),
        (Type::Map(_, e), Value::Map(m)) => m.iter().take(1).for_each(|(k, x)| out.extend(under(Step::Key(k.clone()), e, x))),
        (Type::Struct(st), Value::Map(m)) => st.fields.iter().for_each(|(id, f)| out.extend(under(Step::Field(*id), &f.ty, m.get(&Value::Int(*id as i64)).unwrap()))),
        (Type::Enum(en), Value::Enum(id, Some(x))) => out.extend(under(Step::Case(*id), en.cases[id].payload.as_ref().unwrap(), x)),
        _ => {}
    }
    out
}

/// How many texts of a field that went `v` holds.
fn gone(v: &Value) -> usize {
    match v {
        Value::Str(s) => usize::from(s.starts_with(GONE)),
        Value::List(l) => l.iter().map(gone).sum(),
        Value::Set(l) => l.iter().map(gone).sum(),
        Value::Map(m) => m.iter().map(|(k, x)| gone(k) + gone(x)).sum(),
        Value::Enum(_, Some(p)) => gone(p),
        _ => 0,
    }
}

// spec/versioning.md §4, §5: whatever change `check` allows, wherever the type is and however its value is stored, the new
// revision reads what the old one wrote as its own reading of that value, an edit makes it read what the user made of it,
// and what the new revision does not show is still there.
fn every_allowed_change_keeps_the_data(size: Size) {
    let mut wrong = Vec::new();
    for (from, to) in CHANGES {
        let atomic = !["counter<", "max<", "min<", "text ="].iter().any(|w| to.contains(w));
        let places = if atomic { &PLACES[..] } else { &PLACES[..6] };
        let src = [(1, from), (2, to)].map(|(r, x)| {
            let aspects: String = places.iter().enumerate().map(|(i, p)| format!("aspect e:p{i}.0: {p};\n")).collect();
            format!("revision {r};\ntype in = struct {{ p 0: int, q 1: string }};\ntype x = {x};\n{aspects}")
        });
        let [old, new] = src.each_ref().map(|s| parse("e.osis", s).unwrap());
        assert_eq!(check(&old, &new), vec![]);
        let db = db(0);
        let keys = src.each_ref().map(|s| {
            db.register_schema("e.osis", s).unwrap();
            old.aspects.keys().map(|a| db.aspect_key(a).unwrap()).collect::<Vec<_>>()
        });
        // per place: what is written, how the new revision shows it, and its edits, each by parts and as a whole value
        let cases: Vec<_> = old.aspects.iter().map(|(a, was)| {
            let v = value(&old, &was.ty, 1, size);
            let shown = typed_read(&new, &v, &new.aspects[a].ty).unwrap();
            let made: Vec<_> = edits(&new, &new.aspects[a].ty, &shown).into_iter().flat_map(|e| [(e.clone(), false), (e, true)]).enumerate()
                // (sizes differ in how a value is stored alone: there each edit is made one way: a first as a whole value, a removal and a change inside by parts)
                .filter(|(i, _)| size == Size::Small || v != value(&old, &was.ty, 1, Size::Small) && matches!(i % 6, 1 | 2 | 4)).map(|(_, e)| e).collect();
            (a, v, shown, made)
        }).collect();
        // the nth edit at every place on the nth thing, all in one commit
        let things = db.commit_with(|w| (0..cases.iter().map(|c| c.3.len()).max().unwrap()).map(|n| {
            let t = w.create_held()?;
            for ((_, v, _, made), k) in cases.iter().zip(&keys[0]) {
                if n < made.len() {
                    w.at(t, k.clone()).set(v)?;
                }
            }
            Ok(t)
        }).collect::<osis::Result<Vec<_>>>()).unwrap();
        let mut bad = |a: &str, what: String| wrong.push(format!("{from} to {to}, {a}, {size:?}: {what}"));
        for ((a, _, shown, _), k) in cases.iter().zip(&keys[1]).filter(|(c, _)| !c.3.is_empty()) {
            let here = db.at(things[0], k.clone());
            if here.get().unwrap().as_ref() != Some(shown) {
                bad(a, "read".into());
            }
            for p in paths(&new, &new.aspects[*a].ty, shown) {
                if here.path(p.clone()).get::<Value>().unwrap().as_ref() != value_at(shown, &p) {
                    bad(a, format!("read at {p}"));
                }
            }
        }
        db.commit_with(|w| {
            for ((_, _, shown, made), k) in cases.iter().zip(&keys[1]) {
                for (((made, _), whole), t) in made.iter().zip(&things) {
                    let at = w.at(*t, k.clone());
                    if *whole { at.set(made)? } else { at.edit(shown, made)? }
                }
            }
            Ok(())
        }).unwrap();
        for ((a, v, _, made), k) in cases.iter().zip(&keys[1]) {
            for (n, (((made, takes), whole), t)) in made.iter().zip(&things).enumerate() {
                if db.at(*t, k.clone()).get().unwrap().as_ref() != Some(made) {
                    bad(a, format!("edit {n}, whole {whole}"));
                }
                let left = gone(&db.at(*t, untyped(a)).get().unwrap().unwrap());
                if left != gone(v) - gone(v).checked_div(*takes).unwrap_or(0) {
                    bad(a, format!("edit {n}, whole {whole}: {left} of {} fields that went are left", gone(v)));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn every_allowed_change_keeps_small_data() {
    every_allowed_change_keeps_the_data(Size::Small);
}

#[test]
fn every_allowed_change_keeps_large_data() {
    every_allowed_change_keeps_the_data(Size::Large);
}

#[test]
fn every_allowed_change_keeps_paged_data() {
    every_allowed_change_keeps_the_data(Size::Paged);
}

// spec/crdt.md §7 Ops: a schema that types a value otherwise than it was written, which `check` refuses, reads it as
// absent; an edit made on that says so and hides nothing, and a whole `set` replaces it.
#[test]
fn an_edit_under_another_type_is_refused() {
    let db = db(0);
    let key = |ty: &str| {
        db.register_schema("e.osis", &format!("revision 1;\naspect e:a.0: {ty};")).unwrap();
        db.aspect_key("e:a.0").unwrap()
    };
    let big = Value::Str("x".repeat(140_000));
    let list = Value::List(vec![Value::Int(1)]);
    for (was, v, now, whole) in [("string", &big, "text", s("new")), ("list<int>", &list, "set<int>", Value::Set([Value::Int(2)].into())), ("list<int>", &list, "struct { a 0: list<int> }", Value::Map([(Value::Int(0), list.clone())].into()))] {
        let was = key(was);
        let now = key(now);
        let t = db.commit_with(|w| {
            let t = w.create_held()?;
            w.at(t, was.clone()).set(v)?;
            Ok(t)
        }).unwrap();
        assert_eq!(db.at(t, now.clone()).get().unwrap(), None);
        let edit = db.commit_with(|w| match &whole {
            Value::Str(_) => w.at(t, now.clone()).splice(0..0, &s("hi")),
            Value::Set(_) => w.at(t, now.clone()).add(&Value::Int(2)),
            _ => w.at(t, now.clone()).path::<Value>(osis::p![osis::FieldId(0)]).splice(0..0, &list),
        });
        assert!(matches!(&edit, Err(osis::Error::Invalid(m)) if m.contains("another type")), "{edit:?}");
        assert_eq!(db.at(t, was).get().unwrap().as_ref(), Some(v));
        db.commit_set(t, now.clone(), &whole).unwrap();
        assert_eq!(db.at(t, now).get().unwrap(), Some(whole));
    }
}
