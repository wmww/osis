//! The rows of a paged sequence's stored placement (`osis_crdt::SeqPlace`), by key under its set's ID, as bytes: what each
//! holds alone, never which are read or written when (`super`). A row that does not read is damaged: `None`.
//!
//! - top (`set ‖ 0`): `[cap, map entries, [waiting dot*], [broken-cycle dot*], [stretch*],
//!   newest]`, the stretches by first block ID in order, newest `[ts, dot]` a stamp at or above
//!   every position write's, or `[]`;
//! - stretch (`set ‖ 0 ‖ u64 first block ID`): `[[block ID, rows, shown, least depth, shift
//!   step]*]`, the blocks in order from the first and from each block whose ID is a multiple of
//!   `STRETCH` (so a block added or removed changes its own stretch's row alone), a block's depth
//!   shift the sum of its and every earlier block's steps (so a subtree moving by depth changes
//!   the rows at its ends alone);
//! - block (`set ‖ 1 ‖ u64 ID`): `[[source*], [row*]]`, a row `[source, ctr, span or n, flags,
//!   parent, depth]` (flags: 1 created, 2 parent is HEAD, 4 shown, 8 a chain of `n` creations
//!   each the only child of the one before; parent `[]` or `[source, ctr]`);
//! - chunk list (`set ‖ 2`): `[[source*], [[source, ctr]*]]`, the first dots of the dot map's
//!   chunks after the first;
//! - chunk (`set ‖ 3 ‖ 0` the first, `set ‖ 3 ‖ 1 ‖ dot key` the others): `[[source*], [[source,
//!   ctr, n, block ID]*]]` (`n` consecutive counters in one block).

use super::{dot_of, dot_value};
use osis_base::Value;
use osis_crdt::{Dot, PlaceBlock, PlaceRow, PlaceTop};
use std::collections::{BTreeMap, BTreeSet};

/// Blocks per stretch row of the block list, on average: a stretch starts at each block whose ID is
/// a multiple of it.
const STRETCH: usize = 32;

/// The sources of a row, written once each.
#[derive(Default)]
struct Srcs {
    list: Vec<Value>,
    at: std::collections::HashMap<osis_crdt::Source, usize>,
}

impl Srcs {
    fn of(&mut self, s: &osis_crdt::Source) -> Value {
        if let Some(i) = self.at.get(s) {
            return Value::uint(*i as u64);
        }
        let i = self.list.len();
        let v = match dot_value(&Dot::new(s.clone(), 0)) {
            Value::List(mut x) if !x.is_empty() => x.swap_remove(0),
            v => v,
        };
        self.list.push(v);
        self.at.insert(s.clone(), i);
        Value::uint(i as u64)
    }
    fn dot(&mut self, d: &Dot) -> Value {
        Value::List(vec![self.of(&d.src), Value::uint(d.ctr)])
    }
    fn row(self, items: Vec<Value>) -> Vec<u8> {
        osis_base::encode(&Value::List(vec![Value::List(self.list), Value::List(items)]))
    }
}

/// A row's sources and items (`None`: damaged).
fn parse_srcs(b: &[u8]) -> Option<(Vec<osis_crdt::Source>, Vec<Value>)> {
    let [Value::List(srcs), Value::List(items)] = <[Value; 2]>::try_from(decode_row(b)?).ok()? else { return None };
    let srcs = srcs.into_iter().map(|s| dot_of(&Value::List(vec![s, Value::Int(0)])).ok().map(|d| d.src)).collect::<Option<Vec<_>>>()?;
    Some((srcs, items))
}

fn src_at(srcs: &[osis_crdt::Source], v: &Value) -> Option<osis_crdt::Source> {
    let Value::Int(i) = v else { return None };
    srcs.get(usize::try_from(*i).ok()?).cloned()
}

fn dot_at(srcs: &[osis_crdt::Source], v: &Value) -> Option<Dot> {
    let Value::List(x) = v else { return None };
    let [s, Value::Int(c)] = x.as_slice() else { return None };
    Some(Dot::new(src_at(srcs, s)?, u64::try_from(*c).ok()?))
}

fn decode_row(b: &[u8]) -> Option<Vec<Value>> {
    let lim = osis_base::Limits::new(osis_base::format::MAX_OBJECT_DEPTH, b.len());
    match osis_base::decode(b, &lim).ok()? {
        Value::List(x) => Some(x),
        _ => None,
    }
}

fn int(v: &Value) -> Option<i64> {
    match v {
        Value::Int(x) => Some(*x),
        _ => None,
    }
}

pub(super) fn block_row(rows: &[PlaceRow]) -> Vec<u8> {
    let mut t = Srcs::default();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(r) = rows.get(i) {
        // a chain: each next row a creation, the only child of the one before
        let mut n = 1;
        if r.span == 1 && r.created {
            while let (Some(x), Some(p)) = (rows.get(i + n), rows.get(i + n - 1)) {
                let next = x.span == 1 && x.created && !x.head && x.shown == r.shown && x.dot.src == p.dot.src && p.dot.ctr.checked_add(1) == Some(x.dot.ctr) && x.parent.as_ref() == Some(&p.dot) && x.depth == p.depth + 1;
                if !next {
                    break;
                }
                n += 1;
            }
        }
        let flags = u64::from(r.created) | (u64::from(r.head) << 1) | (u64::from(r.shown) << 2) | (u64::from(n > 1) << 3);
        let parent = r.parent.as_ref().map_or(Value::List(Vec::new()), |p| t.dot(p));
        out.push(Value::List(vec![t.of(&r.dot.src), Value::uint(r.dot.ctr), Value::uint(if n > 1 { n as u64 } else { r.span }), Value::uint(flags), parent, Value::Int(r.depth)]));
        i += n;
    }
    t.row(out)
}

pub(super) fn parse_block(b: &[u8]) -> Option<Vec<PlaceRow>> {
    let (srcs, items) = parse_srcs(b)?;
    let mut out = Vec::new();
    for it in items {
        let Value::List(x) = it else { return None };
        let [s, Value::Int(ctr), Value::Int(n), Value::Int(flags), parent, Value::Int(depth)] = x.as_slice() else { return None };
        let (ctr, n, flags) = (u64::try_from(*ctr).ok()?, u64::try_from(*n).ok().filter(|n| *n >= 1)?, u64::try_from(*flags).ok().filter(|f| *f < 16)?);
        let dot = Dot::new(src_at(&srcs, s)?, ctr);
        ctr.checked_add(n)?;
        let parent = match parent {
            Value::List(p) if p.is_empty() => None,
            p => Some(dot_at(&srcs, p)?),
        };
        let (created, head, shown) = (flags & 1 != 0, flags & 2 != 0, flags & 4 != 0);
        if flags & 8 == 0 {
            out.push(PlaceRow { dot, span: n, created, parent, head, shown, depth: *depth });
            continue;
        }
        if !created || out.len() as u64 + n > 1 << 20 {
            return None;
        }
        let mut prev: Option<Dot> = None;
        for k in 0..n {
            let d = Dot::new(dot.src.clone(), ctr + k);
            let parent = if k == 0 { parent.clone() } else { prev.clone() };
            out.push(PlaceRow { dot: d.clone(), span: 1, created, parent, head: head && k == 0, shown, depth: depth.checked_add(i64::try_from(k).ok()?)? });
            prev = Some(d);
        }
    }
    Some(out)
}

pub(super) fn chunk_row(e: &[(Dot, usize)]) -> Vec<u8> {
    let mut t = Srcs::default();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some((d, b)) = e.get(i) {
        let mut n = 1;
        while let Some((x, c)) = e.get(i + n) {
            if c != b || x.src != d.src || d.ctr.checked_add(n as u64) != Some(x.ctr) {
                break;
            }
            n += 1;
        }
        out.push(Value::List(vec![t.of(&d.src), Value::uint(d.ctr), Value::uint(n as u64), Value::uint(*b as u64)]));
        i += n;
    }
    t.row(out)
}

pub(super) fn parse_chunk(b: &[u8]) -> Option<Vec<(Dot, usize)>> {
    let (srcs, items) = parse_srcs(b)?;
    let mut out = Vec::new();
    for it in items {
        let Value::List(x) = it else { return None };
        let [s, Value::Int(ctr), Value::Int(n), Value::Int(b)] = x.as_slice() else { return None };
        let (src, ctr, n, b) = (src_at(&srcs, s)?, u64::try_from(*ctr).ok()?, u64::try_from(*n).ok().filter(|n| *n >= 1)?, usize::try_from(*b).ok()?);
        ctr.checked_add(n)?;
        if out.len() as u64 + n > 1 << 20 {
            return None;
        }
        out.extend((0..n).map(|k| (Dot::new(src.clone(), ctr + k), b)));
    }
    Some(out)
}

pub(super) fn top_row(t: &PlaceTop, stretches: &[(u64, Vec<u8>)]) -> Vec<u8> {
    let dots = |x: &[Dot]| Value::List(x.iter().map(dot_value).collect());
    let newest = t.newest.as_ref().map_or(Value::List(Vec::new()), |s| Value::List(vec![Value::uint(s.ts.to_u64()), dot_value(&s.dot)]));
    osis_base::encode(&Value::List(vec![Value::uint(t.cap as u64), Value::uint(t.map_len as u64), dots(&t.waiting), dots(&t.cyc), Value::List(stretches.iter().map(|g| Value::uint(g.0)).collect()), newest]))
}

/// The stretch rows of `t` in order, by first block ID.
pub(super) fn stretch_rows(t: &PlaceTop) -> Vec<(u64, Vec<u8>)> {
    let mut stretches: Vec<(u64, Vec<Value>)> = Vec::new();
    let mut prev = 0i64;
    for b in &t.blocks {
        let step = b.shift.wrapping_sub(prev);
        prev = b.shift;
        let v = Value::List(vec![Value::uint(b.id as u64), Value::uint(b.len as u64), Value::uint(b.shown as u64), Value::Int(b.min), Value::Int(step)]);
        match stretches.last_mut() {
            Some(g) if b.id % STRETCH != 0 => g.1.push(v),
            _ => stretches.push((b.id as u64, vec![v])),
        }
    }
    stretches.into_iter().map(|(k, g)| (k, osis_base::encode(&Value::List(g)))).collect()
}

pub(super) fn chunks_row(t: &PlaceTop) -> Vec<u8> {
    let mut s = Srcs::default();
    let items = t.chunks.iter().map(|d| s.dot(d)).collect();
    s.row(items)
}

/// The top and chunk list of a stored placement (`None`: damaged).
pub(super) fn parse_top(top: &[u8], stretches: &BTreeMap<u64, Vec<u8>>, chunks: &[u8]) -> Option<PlaceTop> {
    let row = decode_row(top)?;
    let [cap, map_len, Value::List(waiting), Value::List(cyc), Value::List(keys), Value::List(newest)] = <[Value; 6]>::try_from(row).ok()? else { return None };
    // the newest position write's stamp
    let newest = match newest.as_slice() {
        [] => None,
        [Value::Int(ts), d] => Some(osis_crdt::Stamp { ts: osis_base::Ts::from_u64(u64::try_from(*ts).ok()?)?, dot: dot_of(d).ok()? }),
        _ => return None,
    };
    let n = |v: &Value| int(v).and_then(|x| usize::try_from(x).ok());
    let dots = |x: &[Value]| x.iter().map(|d| dot_of(d).ok()).collect::<Option<Vec<_>>>();
    // the stretches the top lists, each once, no other
    if keys.len() != stretches.len() || keys.iter().collect::<BTreeSet<_>>().len() != keys.len() {
        return None;
    }
    let mut all = Vec::new();
    for k in &keys {
        all.extend(decode_row(stretches.get(&u64::try_from(int(k)?).ok()?)?)?);
    }
    let mut prev = 0i64;
    let blocks = all
        .iter()
        .map(|b| match b {
            Value::List(x) => match x.as_slice() {
                [id, len, shown, Value::Int(min), Value::Int(d)] => {
                    prev = prev.wrapping_add(*d);
                    Some(PlaceBlock { id: n(id)?, len: n(len)?, shown: n(shown)?, min: *min, shift: prev })
                }
                _ => None,
            },
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    let (srcs, items) = parse_srcs(chunks)?;
    let chunks = items.iter().map(|d| dot_at(&srcs, d)).collect::<Option<Vec<_>>>()?;
    Some(PlaceTop { cap: n(&cap)?, map_len: n(&map_len)?, waiting: dots(&waiting)?, cyc: dots(&cyc)?, blocks, chunks, newest })
}
