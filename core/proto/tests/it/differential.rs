//! A second decoder of spec/wire.md §11.2, written from the spec's layouts alone, against
//! `Msg::decode` on the examples mutated (values replaced, items dropped, duplicated, wrapped,
//! bytes flipped or cut). Property: the two accept the same bodies, and whatever is accepted
//! re-encodes to its bytes (spec/wire.md §1, §12). Embedded structures of other subsystems
//! (creation records, `box` values, AKs, value depth) are read by their own crates' rules.

use osis_base::format::{MAX_BLOB, MAX_MESSAGE, MAX_PATH_THINGS, MAX_VALUE_DEPTH};
use osis_base::{CreationRecord, Limits, Value, cbor};
use osis_proto::Msg;
use osis_proto::examples::messages;

const REPLY_BUDGET: u64 = (MAX_MESSAGE - 64 * 1024) as u64;
const SMALL_REPLY: u64 = 16 * 1024;
/// A unit's name (spec/wire.md §8): a kind byte, then an address.
const UNIT: usize = 33;
const TOP: u64 = 1 << 31;

type R = Result<(), &'static str>;

fn ok(c: bool, why: &'static str) -> R {
    if c { Ok(()) } else { Err(why) }
}

fn uint(v: &Value) -> Option<u64> {
    match v {
        Value::Int(i) if *i >= 0 => Some(*i as u64),
        _ => None,
    }
}

fn u(v: &Value) -> R {
    ok(uint(v).is_some(), "uint")
}

fn b(v: &Value, n: usize) -> R {
    ok(matches!(v, Value::Bytes(x) if x.len() == n), "fixed bytes")
}

/// A unit's name: its kind byte 0 or 1, then an address (spec/wire.md §8).
fn unit(v: &Value) -> R {
    b(v, UNIT)?;
    ok(matches!(v, Value::Bytes(x) if x.first().is_some_and(|k| *k <= 2)), "unit kind")
}

fn bmax(v: &Value, n: usize) -> R {
    ok(matches!(v, Value::Bytes(x) if x.len() <= n), "bytes")
}

fn boolean(v: &Value) -> R {
    ok(matches!(v, Value::Bool(_)), "bool")
}

fn arr(v: &Value) -> Result<&[Value], &'static str> {
    match v {
        Value::List(x) => Ok(x),
        _ => Err("array"),
    }
}

fn tuple(v: &Value, n: usize) -> Result<&[Value], &'static str> {
    let a = arr(v)?;
    ok(a.len() == n, "arity")?;
    Ok(a)
}

fn list(v: &Value, min: usize, max: usize, f: impl Fn(&Value) -> R) -> R {
    let a = arr(v)?;
    ok(a.len() >= min && a.len() <= max, "count")?;
    a.iter().try_for_each(f)
}

/// `Opt(X) := [] | [X]`; `Some(x)` when present.
fn opt(v: &Value) -> Result<Option<&Value>, &'static str> {
    match arr(v)? {
        [] => Ok(None),
        [x] => Ok(Some(x)),
        _ => Err("opt"),
    }
}

fn opt_of(v: &Value, f: impl Fn(&Value) -> R) -> R {
    opt(v)?.map_or(Ok(()), f)
}

fn val(v: &Value) -> R {
    ok(!v.deeper_than(MAX_VALUE_DEPTH), "value depth")
}

fn max_reply(v: &Value) -> R {
    ok(uint(v).is_some_and(|m| (SMALL_REPLY..=REPLY_BUDGET).contains(&m)), "max_reply")
}

fn sub_id(v: &Value) -> R {
    ok(uint(v).is_some_and(|i| i != 0 && i < 1 << 32), "sub id")
}

fn cursor(v: &Value) -> R {
    bmax(v, 256)
}

fn join(v: &Value) -> R {
    let a = tuple(v, 2)?;
    unit(&a[0])?;
    opt_of(&a[1], cursor)
}

/// Spec/wire.md §5 Wrap.
fn wrap(v: &Value) -> R {
    ok(matches!(v, Value::Bytes(x) if x.len() == 57 || x.len() == 41), "wrap")
}

/// A stamp or delete `[author, path, sig]` (spec/wire.md §9): the author a tid or `[tid, key actor]`,
/// the path of purge-author index 0, as osis-commit reads one.
fn signed(v: &Value) -> R {
    let a = tuple(v, 3)?;
    let author = match &a[0] {
        Value::List(x) if x.len() == 2 => b(&x[1], 32).map(|()| &x[0])?,
        x => x,
    };
    b(author, 15)?;
    let Value::Bytes(t) = author else { return Err("author") };
    let author = osis_base::Tid::from_bytes(t.as_slice().try_into().map_err(|_| "author")?);
    ok(osis_commit::Path::from_value(&a[1], &author).is_ok_and(|p| p.purge == 0), "path")?;
    b(&a[2], 64)
}

/// `[blob_id, Opt(salt), delete]`.
fn ditem(v: &Value) -> R {
    let a = tuple(v, 3)?;
    b(&a[0], 32)?;
    opt_of(&a[1], |x| b(x, 16))?;
    signed(&a[2])
}

/// A record position: `[incarnation (16 bytes), count]`.
fn record_at(v: &Value) -> R {
    let a = tuple(v, 2)?;
    b(&a[0], 16)?;
    u(&a[1])
}

fn event(v: &Value, cursorless: bool) -> R {
    let a = arr(v)?;
    match (a.first().and_then(uint), a.len()) {
        (Some(0), 5) => {
            b(&a[1], 32)?;
            opt_of(&a[2], |x| bmax(x, MAX_BLOB))?;
            wrap(&a[3])?;
            opt_of(&a[4], signed)
        }
        (Some(1), 2) => ok(!cursorless, "deleted in a cursorless stream").and(b(&a[1], 32)),
        (Some(2), 2) => ok(cursorless, "full outside a cursorless stream").and(boolean(&a[1])),
        // "for anything but room": not 0 (taken) and not 12 (room is told by Full)
        (Some(4), 3) => ok(cursorless, "refused outside a cursorless stream").and(b(&a[1], 32)).and(ok(uint(&a[2]).is_some_and(|c| c != 0 && c != 12), "refused code")),
        (Some(6), 1) => ok(!cursorless, "began in a cursorless stream"),
        _ => Err("event"),
    }
}

fn events(v: &Value, cursorless: bool) -> R {
    list(v, 0, usize::MAX, |e| {
        let a = tuple(e, 2)?;
        unit(&a[0])?;
        event(&a[1], cursorless)
    })
}

fn records(v: &Value) -> R {
    let a = arr(v)?;
    let mut tids = Vec::new();
    for r in a {
        tids.push(CreationRecord::from_value(r).ok_or("record")?.tid());
    }
    ok(tids.windows(2).all(|w| w[0] < w[1]), "records order")
}

/// `None` when the kind is unknown (answered 11): a separate outcome from malformed.
fn spec_decode(body: &[u8]) -> Result<(), &'static str> {
    let v = cbor::decode(body, &Limits::new(512, MAX_MESSAGE)).map_err(|_| "cbor")?;
    let mut items = 0usize;
    cbor::visit_items(body, &Limits::new(512, MAX_MESSAGE), &mut |_, _, _| items += 1).map_err(|_| "cbor")?;
    ok(items <= 1 << 20, "items")?;
    let all = arr(&v)?;
    ok(all.len() >= 2, "head")?;
    let kind = uint(&all[0]).ok_or("kind")?;
    let id = uint(&all[1]).filter(|i| *i < 1 << 32).ok_or("id")?;
    let a = &all[2..];
    // spec/wire.md §11.1, §11.2: pushes 0; requests and replies nonzero but an Error; the shared
    // set's and the stream's requests and answers (every Fetch, Want) top-bit; NoRecord 2^31
    let push = matches!(kind, 29 | 36 | 43 | 44 | 52..=54);
    let id_ok = match kind {
        0 => true,
        _ if push => id == 0,
        19 | 20 | 37 | 39..=42 | 47 | 48 => id & TOP != 0 && (kind != 40 || id == TOP),
        _ => id != 0,
    };
    let n = |k: usize| ok(a.len() == k, "arity");
    let r: R = match kind {
        0 => n(1).and_then(|_| u(&a[0])),
        1 | 40 => n(0),
        2 | 3 => n(1).and_then(|_| u(&a[0])),
        11 => n(1).and_then(|_| list(&a[0], 1, 1024, u)),
        14 => n(2).and_then(|_| unit(&a[0])).and_then(|_| list(&a[1], 1, 1024, ditem)),
        19 => n(2).and_then(|_| max_reply(&a[0])).and_then(|_| {
            // groups of a unit and its blob IDs, 1024 IDs in all
            let ids = std::cell::RefCell::new(std::collections::BTreeSet::new());
            list(&a[1], 1, 1024, |g| {
                let p = tuple(g, 2)?;
                unit(&p[0])?;
                list(&p[1], 1, 1024, |x| b(x, 32))?;
                let mut seen = ids.borrow_mut();
                let n = seen.len() + arr(&p[1])?.len();
                ok(n <= 1024, "fetch ids")?;
                for x in arr(&p[1])? {
                    ok(seen.insert(format!("{x:?}")), "a blob ID twice")?;
                }
                Ok(())
            })
        }),
        // FetchReply and Wanted: one shape
        20 | 48 => n(1).and_then(|_| {
            list(&a[0], 0, 1024, |x| {
                let p = tuple(x, 2)?;
                b(&p[0], 32)?;
                opt_of(&p[1], |e| {
                    let e = tuple(e, 3)?;
                    bmax(&e[0], MAX_BLOB)?;
                    wrap(&e[1])?;
                    opt_of(&e[2], signed)
                })
            })
        }),
        24 => n(2).and_then(|_| opt_of(&a[0], |s| b(s, 32))).and_then(|_| b(&a[1], 16)),
        25 => n(3).and_then(|_| max_reply(&a[0])).and_then(|_| u(&a[1])).and_then(|_| list(&a[2], 0, usize::MAX, val)),
        26 => n(1).and_then(|_| {
            let o = arr(&a[0])?;
            match (o.first().and_then(uint), o.len()) {
                (Some(0), 2) => val(&o[1]),
                (Some(1), l) if l >= 2 => u(&o[1]).and_then(|_| o[2..].iter().try_for_each(val)),
                _ => Err("outcome"),
            }
        }),
        27 => n(2).and_then(|_| max_reply(&a[0])).and_then(|_| val(&a[1])),
        28 => n(1).and_then(|_| sub_id(&a[0])),
        29 => n(2).and_then(|_| sub_id(&a[0])).and_then(|_| {
            let p = arr(&a[1])?;
            match (p.first().and_then(uint), p.len()) {
                (Some(0), 2) | (Some(2), 2) => val(&p[1]),
                (Some(1), 1) => Ok(()),
                _ => Err("payload"),
            }
        }),
        32 | 33 => {
            let proofs = |v: &Value| {
                list(v, 0, 256, |p| {
                    let p = tuple(p, 4)?;
                    ok(osis_base::ActorKeys::from_value(&p[0]).is_some(), "key actor")?;
                    b(&p[1], 64)?;
                    let me = opt(&p[2])?.map(|r| CreationRecord::from_value(r).ok_or("record").map(|r| r.tid())).transpose()?;
                    list(&p[3], 0, MAX_PATH_THINGS, |t| b(t, 15))?;
                    let path = arr(&p[3])?;
                    let tids: std::collections::BTreeSet<&Value> = path.iter().collect();
                    ok(tids.len() == path.len() && (me.is_some() || path.is_empty()) && !path.iter().any(|t| matches!((t, &me), (Value::Bytes(t), Some(me)) if t.as_slice() == me.as_bytes())), "path")
                })
            };
            n(3).and_then(|_| proofs(&a[0])).and_then(|_| list(&a[1], 0, 256, |c| arr(c).map(|_| ()))).and_then(|_| records(&a[2]))
        }
        34 => n(2).and_then(|_| b(&a[0], 32)).and_then(|_| {
            list(&a[1], 0, (MAX_MESSAGE - 64) / 63, |t| {
                let t = tuple(t, 2)?;
                b(&t[0], 32)?;
                opt_of(&t[1], record_at)
            })
        }),
        35 => n(3).and_then(|_| b(&a[0], 32)).and_then(|_| opt_of(&a[1], |t| b(t, 32))).and_then(|_| opt_of(&a[2], record_at)),
        36 => n(1).and_then(|_| list(&a[0], 0, 4096, |x| b(x, 32))),
        37 => n(2).and_then(|_| b(&a[0], 32)).and_then(|_| {
            list(&a[1], 1, usize::MAX, |set| {
                list(set, 1, usize::MAX, |k| {
                    let k = tuple(k, 2)?;
                    b(&k[0], 32)?;
                    ok(matches!(k[1], Value::Enum(..)), "sealed")
                })?;
                let ids: Vec<&Value> = arr(set)?.iter().filter_map(|k| arr(k).ok()?.first()).collect();
                ok(ids.windows(2).all(|w| w[0] < w[1]), "keys ascending")
            })
        }),
        39 => n(1).and_then(|_| {
            opt_of(&a[0], |x| {
                let x = tuple(x, 2)?;
                u(&x[0])?;
                b(&x[1], 32)
            })
        }),
        41 => n(7).and_then(|_| opt_of(&a[0], cursor)).and_then(|_| list(&a[1], 0, usize::MAX, join)).and_then(|_| u(&a[2])).and_then(|_| max_reply(&a[3])).and_then(|_| boolean(&a[4])).and_then(|_| boolean(&a[5])).and_then(|_| opt_of(&a[6], cursor)),
        42 => n(7).and_then(|_| events(&a[0], false)).and_then(|_| opt_of(&a[1], cursor)).and_then(|_| a[2..6].iter().try_for_each(boolean)).and_then(|_| list(&a[6], 0, usize::MAX, join)),
        43 => n(4).and_then(|_| {
            let c = opt(&a[1])?;
            c.map_or(Ok(()), cursor)?;
            events(&a[0], c.is_none())?;
            boolean(&a[2])?;
            let seq = uint(&a[3]).ok_or("seq")?;
            // a Stream with no cursor has seq 0, and nothing to report
            ok(c.is_some() || (seq == 0 && a[2] == Value::Bool(false)), "cursorless stream")
        }),
        44 => n(3).and_then(|_| cursor(&a[0])).and_then(|_| boolean(&a[1])).and_then(|_| opt_of(&a[2], cursor)),
        // Units: a size carries `n`, a round from 1 and no units; a list a round; only a name a gone
        // class; a store's is a kept unit, a wanted one a thing unit, a follower's a log unit with what it is for; only a list `more`; a size no
        // record position
        52 => n(6).and_then(|_| {
            let kind = uint(&a[0]).filter(|k| *k <= 3).ok_or("units kind")?;
            let n = uint(&a[1]).ok_or("n")?;
            let round = uint(&a[2]).ok_or("round")?;
            list(&a[3], 0, 4096, |x| {
                let log = arr(x)?.len() == 3;
                let x = tuple(x, if log { 3 } else { 2 })?;
                unit(&x[0])?;
                let at = match &x[0] {
                    Value::Bytes(b) => b.first().copied(),
                    _ => None,
                };
                ok(match uint(&x[1]) {
                    Some(0) => at != Some(2),
                    Some(1) => at == Some(1),
                    Some(2) => at == Some(0),
                    Some(3) => at == Some(2),
                    Some(255) => kind == 2,
                    _ => false,
                } && log == (uint(&x[1]) == Some(3)), "units class")?;
                if log {
                    list(&x[2], 1, usize::MAX, |a| b(a, 32))?;
                    let fors: Vec<_> = arr(&x[2])?.iter().map(Value::as_bytes).collect();
                    ok(fors.is_sorted_by(|a, b| a < b), "log for")?;
                }
                Ok(())
            })?;
            let more = match &a[4] {
                Value::Bool(m) => *m,
                _ => return Err("more"),
            };
            let empty = arr(&a[3])?.is_empty();
            opt_of(&a[5], record_at)?;
            ok(kind != 0 || opt(&a[5])?.is_none(), "units record position")?;
            ok(match kind {
                0 => round > 0 && empty && !more,
                1 => n == 0 && round > 0,
                _ => n == 0 && round == 0 && !more,
            }, "units")
        }),
        47 => n(2).and_then(|_| max_reply(&a[0])).and_then(|_| {
            // groups of a unit and the bodies asked of it (a commit ID, its expiry), each once per
            // unit, 1024 in all
            let seen = std::cell::RefCell::new(std::collections::BTreeSet::new());
            list(&a[1], 1, 1024, |g| {
                let p = tuple(g, 2)?;
                unit(&p[0])?;
                list(&p[1], 1, 1024, |x| {
                    let x = tuple(x, 2)?;
                    b(&x[0], 32)?;
                    opt_of(&x[1], u)
                })?;
                let mut seen = seen.borrow_mut();
                for x in arr(&p[1])? {
                    ok(seen.insert(format!("{g:?} {x:?}", g = p[0])), "a body twice")?;
                }
                ok(seen.len() <= 1024, "want ids")
            })
        }),
        // Ended, Show: an address, a commit or more, records
        53 | 54 => n(3).and_then(|_| b(&a[0], 32)).and_then(|_| list(&a[1], 1, usize::MAX, |c| arr(c).map(|_| ()))).and_then(|_| records(&a[2])),
        _ => return Err("unknown kind"),
    };
    ok(id_ok, "id")?;
    r
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn leaf(r: &mut Rng) -> Value {
    const INTS: [u64; 24] = [0, 1, 2, 3, 4, 7, 8, 9, 12, 13, 14, 16, 30, 31, 256, 16_383, 16_384, 1 << 30, 1 << 31, (1 << 31) + 1, 1 << 32, REPLY_BUDGET, REPLY_BUDGET + 1, i64::MAX as u64];
    const LENS: [usize; 20] = [0, 1, 14, 15, 16, 17, 31, 32, 33, 56, 57, 58, 63, 64, 65, 256, 257, 323, 324, 1024];
    match r.below(9) {
        0..=2 => Value::uint(INTS[r.below(INTS.len())]),
        3..=5 => Value::Bytes(vec![r.next() as u8; LENS[r.below(LENS.len())]]),
        6 => Value::Bool(r.next() & 1 == 1),
        7 => Value::Str(["t:reg.0", "x", ""][r.below(3)].into()),
        _ => Value::List(vec![]),
    }
}

/// Applies one mutation at the `at`-th node (preorder); returns whether it was reached.
fn mutate(v: &mut Value, at: &mut usize, r: &mut Rng) -> bool {
    if *at == 0 {
        match (r.below(7), &mut *v) {
            (1, Value::List(l)) if !l.is_empty() => {
                let i = r.below(l.len());
                l.remove(i);
            }
            (2, Value::List(l)) if !l.is_empty() => {
                let i = r.below(l.len());
                let x = l[i].clone();
                l.insert(i, x);
            }
            (3, _) => *v = Value::List(vec![v.clone()]),
            (4, Value::List(l)) if l.len() == 1 => *v = l[0].clone(),
            (5, Value::Int(i)) => *i = if r.next() & 1 == 1 { i.saturating_add(1) } else { i.saturating_sub(1) },
            (6, Value::Bytes(x)) if !x.is_empty() => match r.below(3) {
                0 => {
                    let i = r.below(x.len());
                    x[i] ^= 1 << r.below(8);
                }
                1 => {
                    x.pop();
                }
                _ => x.push(r.next() as u8),
            },
            _ => *v = leaf(r),
        }
        return true;
    }
    *at -= 1;
    match v {
        Value::List(l) => l.iter_mut().any(|x| mutate(x, at, r)),
        _ => false,
    }
}

fn nodes(v: &Value) -> usize {
    1 + match v {
        Value::List(l) => l.iter().map(nodes).sum(),
        _ => 0,
    }
}

// spec/wire.md §11.2, §12: an independent decoder written from the layouts accepts exactly
// what `Msg::decode` accepts, on every example and its mutations, and an accepted body
// re-encodes to its bytes
#[test]
fn decoder_agrees_with_the_spec_layouts() {
    let ms = messages();
    let cases = osis_base::testenv::large_n(200_000);
    let mut r = Rng(0x9e37_79b9_7f4a_7c15);
    let mut diffs = Vec::new();
    let (mut accepted, mut total) = (0usize, 0usize);
    for case in 0..cases {
        let (name, m) = &ms[case as usize % ms.len()];
        let mut v = m.to_value();
        let body = match r.below(4) {
            0 => {
                let mut body = cbor::encode(&v);
                let i = r.below(body.len());
                if r.next() & 1 == 1 { body[i] = r.next() as u8 } else { body.truncate(i.max(1)) }
                body
            }
            _ => {
                for _ in 0..1 + r.below(3) {
                    let mut k = r.below(nodes(&v));
                    mutate(&mut v, &mut k, &mut r);
                }
                cbor::encode(&v)
            }
        };
        total += 1;
        let ours = Msg::decode(&body);
        let spec = spec_decode(&body);
        if let Ok(m) = &ours {
            accepted += 1;
            assert_eq!(m.encode(), body, "{name}: accepted but not canonical");
        }
        if ours.is_ok() != spec.is_ok() && diffs.len() < 20 {
            diffs.push(format!("{name}: crate {:?}, spec {:?}, body {}", ours.as_ref().map(|_| ()).map_err(|e| &e.error), spec, osis_base::hex::encode(&body)));
        }
    }
    assert!(diffs.is_empty(), "{} differences:\n{}", diffs.len(), diffs.join("\n"));
    // the mutations reach both sides of the line
    assert!(accepted * 20 > total && accepted * 2 < total, "{accepted} of {total} accepted");
}

