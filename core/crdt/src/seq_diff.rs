//! Sequence diff (spec/crdt.md §9 list, text) and the sequence part of `edit(base, new)`
//! (notes/api.md): Myers over chars or element views, list leftovers paired in order.

use crate::delta::DeltaBuilder;
use crate::error::Error;
use crate::fragment::Fragment;
use crate::ops::{Op, PathOp, PathSeg, Writer};
use crate::seq::{Anchor, Seq, SeqContent, SeqElem, visible};
use crate::stamp::Dot;
use crate::view::View;
use osis_base::Value;
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

/// Edits beyond which Myers gives up and treats the rest as replaced (any script is valid, §9).
const MAX_D: usize = 512;

/// The common prefix and suffix lengths of `a` and `b` (the suffix within what the prefix
/// leaves).
fn trim<A, B>(a: &[A], b: &[B], eq: &impl Fn(&A, &B) -> bool) -> (usize, usize) {
    let mut pre = 0;
    while let (Some(x), Some(y)) = (a.get(pre), b.get(pre)) {
        if !eq(x, y) {
            break;
        }
        pre += 1;
    }
    let mut suf = 0;
    while pre + suf < a.len().min(b.len()) {
        let (Some(x), Some(y)) = (a.get(a.len() - 1 - suf), b.get(b.len() - 1 - suf)) else { break };
        if !eq(x, y) {
            break;
        }
        suf += 1;
    }
    (pre, suf)
}

/// Matched index pairs of a longest common subsequence (Myers, after trimming the common prefix
/// and suffix), ascending in both.
pub(crate) fn lcs<A, B>(a: &[A], b: &[B], eq: impl Fn(&A, &B) -> bool) -> Vec<(usize, usize)> {
    let (pre, suf) = trim(a, b, &eq);
    let mut out: Vec<(usize, usize)> = (0..pre).map(|i| (i, i)).collect();
    let (am, bm) = (a.get(pre..a.len() - suf).unwrap_or_default(), b.get(pre..b.len() - suf).unwrap_or_default());
    out.extend(myers(am, bm, &eq).into_iter().map(|(i, j)| (i + pre, j + pre)));
    out.extend((0..suf).map(|k| (a.len() - suf + k, b.len() - suf + k)));
    out
}

/// The changed stretches of `a → b` (the gaps of a longest common subsequence), ascending:
/// each a range of `a` replaced by a range of `b`.
pub fn changes<T: PartialEq>(a: &[T], b: &[T]) -> Vec<(Range<usize>, Range<usize>)> {
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    for (ki, kj) in lcs(a, b, |x: &T, y: &T| x == y).into_iter().chain([(a.len(), b.len())]) {
        if ki > i || kj > j {
            out.push((i..ki, j..kj));
        }
        (i, j) = (ki + 1, kj + 1);
    }
    out
}

/// The script `a → b` without its `Keep`s outside the changed middle (what `script` over `lcs`
/// gives there: the common prefix and suffix are kept), and the middle's bounds in `a`.
fn mid_script<A, B>(a: &[A], b: &[B], eq: impl Fn(&A, &B) -> bool, pair: bool) -> (Vec<Step>, Range<usize>) {
    let (pre, suf) = trim(a, b, &eq);
    let (am, bm) = (a.get(pre..a.len() - suf).unwrap_or_default(), b.get(pre..b.len() - suf).unwrap_or_default());
    let keep = myers(am, bm, &eq);
    let before = pre.checked_sub(1);
    let steps = script(am.len(), bm.len(), &keep, pair)
        .into_iter()
        .map(|s| match s {
            Step::Keep(i, j) => Step::Keep(i + pre, j + pre),
            Step::Pair(i, j) => Step::Pair(i + pre, j + pre),
            Step::Del(i) => Step::Del(i + pre),
            Step::Ins(a, j) => Step::Ins(a.map(|a| a + pre).or(before), j + pre),
        })
        .collect();
    (steps, pre..a.len() - suf)
}

/// Myers' greedy forward search with a trace; `[]` past `MAX_D`.
fn myers<A, B>(a: &[A], b: &[B], eq: &impl Fn(&A, &B) -> bool) -> Vec<(usize, usize)> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    if n == 0 || m == 0 {
        return Vec::new();
    }
    let max = (n + m).min(MAX_D as isize);
    let off = max + 1;
    let at = |k: isize| (k + off) as usize;
    let mut v = vec![0isize; (2 * off + 1) as usize];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut found = None;
    'd: for d in 0..=max {
        trace.push(v.clone());
        let mut k = -d;
        while k <= d {
            let down = k == -d || (k != d && v.get(at(k - 1)) < v.get(at(k + 1)));
            let mut x = if down { v.get(at(k + 1)).copied().unwrap_or(0) } else { v.get(at(k - 1)).copied().unwrap_or(0) + 1 };
            let mut y = x - k;
            while x < n && y < m && matches!((a.get(x as usize), b.get(y as usize)), (Some(p), Some(q)) if eq(p, q)) {
                x += 1;
                y += 1;
            }
            if let Some(s) = v.get_mut(at(k)) {
                *s = x;
            }
            if x >= n && y >= m {
                found = Some(d);
                break 'd;
            }
            k += 2;
        }
    }
    let Some(dmax) = found else { return Vec::new() };
    // walk back through the trace collecting diagonals
    let mut out = Vec::new();
    let (mut x, mut y) = (n, m);
    for d in (1..=dmax).rev() {
        let Some(v) = trace.get(d as usize) else { break };
        let k = x - y;
        let down = k == -d || (k != d && v.get(at(k - 1)) < v.get(at(k + 1)));
        let pk = if down { k + 1 } else { k - 1 };
        let px = v.get(at(pk)).copied().unwrap_or(0);
        let py = px - pk;
        let (sx, sy) = if down { (px, py + 1) } else { (px + 1, py) };
        while x > sx && y > sy {
            x -= 1;
            y -= 1;
            out.push((x as usize, y as usize));
        }
        x = px;
        y = py;
    }
    while x > 0 && y > 0 {
        x -= 1;
        y -= 1;
        out.push((x as usize, y as usize));
    }
    out.reverse();
    out
}

/// One step of an edit script over old indices `i` and new indices `j`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Keep(usize, usize),
    /// Changed in place (lists): unmatched old and new paired in order within a gap.
    Pair(usize, usize),
    Del(usize),
    /// Insert new `j` after old index (`None`: HEAD).
    Ins(Option<usize>, usize),
}

/// The script from matched pairs; with `pair`, leftovers in each gap are paired in order (§9).
fn script(n_old: usize, n_new: usize, keep: &[(usize, usize)], pair: bool) -> Vec<Step> {
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    let mut prev: Option<usize> = None;
    for &(ki, kj) in keep.iter().chain(std::iter::once(&(n_old, n_new))) {
        let olds: Vec<usize> = (i..ki).collect();
        let news: Vec<usize> = (j..kj).collect();
        let paired = if pair { olds.len().min(news.len()) } else { 0 };
        let mut anchor = prev;
        for t in 0..paired {
            if let (Some(o), Some(nw)) = (olds.get(t), news.get(t)) {
                out.push(Step::Pair(*o, *nw));
                anchor = Some(*o);
            }
        }
        out.extend(olds.iter().skip(paired).map(|o| Step::Del(*o)));
        out.extend(news.iter().skip(paired).map(|nw| Step::Ins(anchor, *nw)));
        if ki < n_old {
            out.push(Step::Keep(ki, kj));
            prev = Some(ki);
        }
        i = ki + 1;
        j = kj + 1;
    }
    out
}

fn chars(v: &Value) -> Result<Vec<char>, Error> {
    match v {
        Value::Str(s) => Ok(s.chars().collect()),
        _ => Err(Error::Mismatch("text value is not a string")),
    }
}

fn items(v: &Value) -> Result<&[Value], Error> {
    match v {
        Value::List(l) => Ok(l),
        _ => Err(Error::Mismatch("list value is not a list")),
    }
}

/// Visible text elements and their chars.
fn text_view(s: &Seq) -> (Vec<Dot>, Vec<char>) {
    let vis = visible(s);
    vis.chars(s).map(|(d, c)| (d.clone(), c)).unzip()
}

/// Visible list elements: dot, content and projected read (`None`: opaque, §9).
fn list_view<V: View>(s: &Seq, ev: &V) -> Vec<(Dot, Option<Fragment>, Option<Value>)> {
    visible(s)
        .iter()
        .map(|d| {
            let f = s.rec(d).and_then(|e| if let SeqContent::Frag(f) = &e.content { Some((**f).clone()) } else { None });
            let p = f.as_ref().and_then(Fragment::read).and_then(|v| ev.project(&v).map(|c| c.into_owned()));
            (d.clone(), f, p)
        })
        .collect()
}

/// The content inserted for new index `j`: its char.
fn char_at(n: &[char]) -> impl FnMut(&mut Writer, usize) -> Result<SeqContent, Error> + '_ {
    |_, j| Ok(n.get(j).map_or(SeqContent::None, |c| SeqContent::Char(*c)))
}

/// The content inserted for new index `j`: its list item, created under element view `ev`.
fn item_at<'a, V: View>(ev: &'a V, n: &'a [Value]) -> impl FnMut(&mut Writer, usize) -> Result<SeqContent, Error> + 'a {
    move |w, j| {
        let item = n.get(j).ok_or(Error::Mismatch("index"))?;
        Ok(SeqContent::Frag(Box::new(crate::ops::create(w, ev, item)?)))
    }
}

/// A pair's nested write, from the element's content and its old and new index.
type PairFn<'a> = &'a mut dyn FnMut(&mut Writer, Option<&Fragment>, usize, usize) -> Result<Option<Fragment>, Error>;

/// The delta of `steps`, old indices found through `rb`: a delete flags, a pair writes what
/// `pair` gives, the inserts become creation runs of `content`; `None` when it writes nothing.
fn apply(w: &mut Writer, text: bool, steps: &[Step], rb: &Rebase, pair: PairFn, content: &mut dyn FnMut(&mut Writer, usize) -> Result<SeqContent, Error>) -> Result<Option<Seq>, Error> {
    let mut out = Seq::empty(text);
    for st in steps {
        match st {
            Step::Pair(i, j) => {
                let Some((d, f)) = rb.paired(*i) else { continue };
                if let Some(c) = pair(w, f.as_ref(), *i, *j)? {
                    out.elems_mut().insert(d.clone(), SeqElem { content: SeqContent::Frag(Box::new(c)), ..SeqElem::bare() });
                }
            }
            Step::Del(i) => {
                if let Some((d, _)) = rb.get(*i) {
                    out.elems_mut().insert(d.clone(), SeqElem { deleted: Some((w.delta_stamp(), true)), ..SeqElem::bare() });
                }
            }
            _ => {}
        }
    }
    // the inserts: creation runs, one per gap
    let mut runs: Vec<(Option<usize>, Vec<usize>)> = Vec::new();
    for s in steps {
        if let Step::Ins(a, j) = s {
            match runs.last_mut() {
                Some((ga, js)) if ga == a => js.push(*j),
                _ => runs.push((*a, vec![*j])),
            }
        }
    }
    for (a, js) in runs {
        let mut cs = Vec::with_capacity(js.len());
        for j in js {
            cs.push(content(w, j)?);
        }
        crate::seq_ops::insert_run(w, &mut out, rb.anchor(a), cs);
    }
    Ok((!out.elems().is_empty()).then_some(out))
}

/// Structural diff of present state `s` against `v` (§9 list, text); `None` when nothing changes.
pub(crate) fn diff<V: View>(w: &mut Writer, s: &Seq, view: &V, v: &Value) -> Result<Option<Seq>, Error> {
    if s.text {
        let (vis, old) = text_view(s);
        let new = chars(v)?;
        // the write that shows each char: one that ends before the delta is written again (`Writer::renewing`)
        let by: Vec<Dot> = vis.iter().map(|d| s.rec(d).and_then(SeqElem::char_by).and_then(|(_, by)| by).map_or_else(|| d.clone(), |f| f.dot.clone())).collect();
        let old: Vec<_> = by.iter().zip(old).map(|(d, c)| (!w.ends(d)).then_some(c)).collect();
        let steps = script(old.len(), new.len(), &lcs(&old, &new, |a, b| a.as_ref() == Some(b)), false);
        let rb = Rebase::read(vis.into_iter().map(|d| (d, None)).collect());
        apply(w, true, &steps, &rb, &mut |_, _, _, _| Ok(None), &mut char_at(&new))
    } else {
        let ev = view.element().ok_or(Error::Mismatch("list without element type"))?;
        let new = items(v)?;
        // what did not read keeps its place and is never touched (§9)
        let named: BTreeSet<&Value> = new.iter().filter(|v| crate::ops::link_of(v).is_some()).collect();
        let read = |w: &mut Writer, p: &Value| named.contains(p) || !w.spares(p);
        let read: Vec<((Dot, Option<Fragment>), Value)> = list_view(s, &ev).into_iter().filter_map(|(d, f, p)| Some(((d, f), p.filter(|p| read(w, p))?))).collect();
        // an item whose creation ends before the delta goes, and is written beside those that last (`Writer::renewing`)
        let (going, read): (Vec<_>, Vec<_>) = read.into_iter().partition(|((d, _), _)| w.ends(d));
        let (cur, old): (Vec<_>, Vec<Value>) = read.into_iter().unzip();
        let mut steps = script(old.len(), new.len(), &lcs(&old, new, |a, b| a == b), true);
        for x in &mut steps {
            // (one kept is left as it is, but for what in it ends)
            if let Step::Keep(i, j) = *x
                && cur.get(i).and_then(|x| x.1.as_ref()).is_some_and(|f| w.ends_in(f))
            {
                *x = Step::Pair(i, j);
            }
        }
        let mut pair = |w: &mut Writer, f: Option<&Fragment>, _, j: usize| match new.get(j) {
            Some(item) => crate::ops::diff(w, f, &ev, item),
            None => Ok(None),
        };
        let out = apply(w, false, &steps, &Rebase::read(cur), &mut pair, &mut item_at(&ev, new))?;
        if going.is_empty() {
            return Ok(out);
        }
        let mut out = out.unwrap_or_else(|| Seq::empty(false));
        for ((d, _), _) in going {
            out.elems_mut().insert(d, SeqElem { deleted: Some((w.delta_stamp(), true)), ..SeqElem::bare() });
        }
        Ok(Some(out))
    }
}

/// The ops turning sequence value `base` into `new` at `path` (notes/api.md `edit`): one
/// `Op::Edit`, rebased onto the current sequence when applied.
pub(crate) fn diff_values(base: &Value, new: &Value, path: &[PathSeg]) -> PathOp {
    let op = match (base, new) {
        (Value::Str(_), Value::Str(_)) | (Value::List(_), Value::List(_)) => Op::Edit { base: base.clone(), new: new.clone() },
        _ => Op::Set(new.clone()),
    };
    PathOp { path: path.to_vec(), op }
}

/// Context the current read must match on each side of an edit's changed region for the edit
/// to apply at base's own indices (`edit`).
const CTX: usize = 32;

#[cfg(test)]
thread_local! {
    /// Tests: `edit` always matches whole (the reference the window is compared with).
    pub(crate) static WHOLE_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Tests: edits resolved at their window.
    pub(crate) static WINDOWED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Where a script's old indices find their current elements: the read itself (`diff`), or
/// base's elements in the current read (`edit`).
struct Rebase {
    /// Current elements: dot and list content.
    cur: Vec<(Dot, Option<Fragment>)>,
    /// Base index → index into `cur` (exact matches); `None`: base index less `lo` (the read
    /// matched base around the change).
    to_cur: Option<HashMap<usize, usize>>,
    lo: usize,
    /// List base elements changed concurrently, paired for nested edits only.
    changed: HashMap<usize, usize>,
}

impl Rebase {
    /// Old index `i` is element `i` of the read (`diff`).
    fn read(cur: Vec<(Dot, Option<Fragment>)>) -> Rebase {
        Rebase { cur, to_cur: None, lo: 0, changed: HashMap::new() }
    }
    fn exact(&self, i: usize) -> Option<usize> {
        match &self.to_cur {
            None => i.checked_sub(self.lo).filter(|k| *k < self.cur.len()),
            Some(m) => m.get(&i).copied(),
        }
    }
    fn get(&self, i: usize) -> Option<&(Dot, Option<Fragment>)> {
        self.cur.get(self.exact(i)?)
    }
    fn paired(&self, i: usize) -> Option<&(Dot, Option<Fragment>)> {
        self.cur.get(self.exact(i).or_else(|| self.changed.get(&i).copied())?)
    }
    /// The anchor after base index `a` (`None`: HEAD): the nearest base element at or before it
    /// that is still current.
    fn anchor(&self, a: Option<usize>) -> Anchor {
        let mut i = a;
        while let Some(k) = i {
            if let Some((d, _)) = self.get(k) {
                return Anchor::Dot(d.clone());
            }
            i = k.checked_sub(1);
        }
        Anchor::Head
    }
}

/// Base's changed middle `mid` widened by `CTX` each side, unless that stretch of base occurs
/// elsewhere in base.
fn widen<T: PartialEq>(base: &[T], mid: &Range<usize>) -> Option<Range<usize>> {
    let lo = mid.start.saturating_sub(CTX);
    let hi = mid.end.saturating_add(CTX).min(base.len());
    let at = base.get(lo..hi).unwrap_or_default();
    if !at.is_empty() && base.windows(at.len()).enumerate().any(|(k, x)| k != lo && x == at) {
        return None;
    }
    Some(lo..hi)
}

/// What `window` found.
enum Window {
    Here(Rebase),
    Differs,
    /// A row or record not loaded (the placement held in part noted it).
    Missed,
}

/// The current elements around the changed region `mid` of `base` when the read has base's
/// length and equals it over `mid` widened by `CTX` (`eq`: a base element and a current
/// record), and that stretch of base occurs nowhere else in base: else a concurrent shift (a
/// delete before it, an insert after it) could put other elements of the same content there,
/// and matching whole aligns differently (periodic text, runs of one char).
fn window<T: PartialEq>(s: &Seq, vis: &crate::seq::Vis, base: &[T], mid: &Range<usize>, eq: impl Fn(&T, &SeqElem) -> bool) -> Window {
    if vis.len() != base.len() {
        return Window::Differs;
    }
    let Some(Range { start: lo, end: hi }) = widen(base, mid) else { return Window::Differs };
    #[cfg(test)]
    if WHOLE_ONLY.get() {
        return Window::Differs;
    }
    let rows = vis.0.p.vis_range(lo..hi);
    let (mut missed, mut differs) = (rows.len() != hi - lo, false);
    let mut cur = Vec::with_capacity(rows.len());
    for (r, b) in rows.iter().zip(base.get(lo..hi).unwrap_or_default()) {
        // every record looked up, so one run notes every miss
        let Some(e) = s.rec(&r.dot) else {
            missed = true;
            continue;
        };
        differs |= !eq(b, e);
        let f = match &e.content {
            SeqContent::Frag(f) => Some((**f).clone()),
            _ => None,
        };
        cur.push((r.dot.clone(), f));
    }
    match (missed, differs) {
        (true, _) => Window::Missed,
        (false, true) => Window::Differs,
        (false, false) => {
            #[cfg(test)]
            WINDOWED.set(WINDOWED.get() + 1);
            Window::Here(Rebase { cur, to_cur: None, lo, changed: HashMap::new() })
        }
    }
}

/// `edit(base, new)` against current state `s`: the script `base → new`, rebased onto the
/// current read. When the read has base's length and equals it over the changed region and
/// `CTX` elements on each side, at base's own indices (all a sequence held in part needs: the
/// elements there); else by matching `base` to the whole read exactly (LCS; held in part, a miss
/// of every record). Deletes and insert anchors use exact matches only, so a base element changed
/// or removed concurrently is never deleted and anchors nothing; a list element changed on both
/// sides is edited in place when it is the one unmatched element of its gap on each side.
pub(crate) fn edit<V: View>(w: &mut Writer, s: &Seq, view: &V, base: &Value, new: &Value) -> Result<Option<Seq>, Error> {
    let vis = visible(s);
    let part = s.held_in_part();
    // the read did not match base near the change: void on a sequence held in part (a miss, or
    // a look at every record), else matched whole (`Err`)
    let settle = |found: Window| -> Result<Option<Rebase>, ()> {
        match (found, &part) {
            (Window::Here(r), _) => Ok(Some(r)),
            (Window::Missed, Some(_)) => Ok(None),
            (Window::Differs, Some(_)) => {
                s.every();
                Ok(None)
            }
            (_, None) => Err(()),
        }
    };
    if s.text {
        let (b, n) = (chars(base)?, chars(new)?);
        let (steps, mid) = mid_script(&b, &n, |x, y| x == y, false);
        let rb = match settle(window(s, &vis, &b, &mid, |c, e| e.char() == Some(*c))) {
            Ok(Some(r)) => r,
            Ok(None) => return Ok(None),
            Err(_) => {
                let (dots, cur) = text_view(s);
                let to_cur = lcs(&b, &cur, |x, y| x == y).into_iter().collect();
                Rebase { cur: dots.into_iter().map(|d| (d, None)).collect(), to_cur: Some(to_cur), lo: 0, changed: HashMap::new() }
            }
        };
        apply(w, true, &steps, &rb, &mut |_, _, _, _| Ok(None), &mut char_at(&n))
    } else {
        let ev = view.element().ok_or(Error::Mismatch("list without element type"))?;
        let (b, n) = (items(base)?, items(new)?);
        let (steps, mid) = mid_script(b, n, |x, y| x == y, true);
        let projected = |e: &SeqElem| match &e.content {
            SeqContent::Frag(f) => f.read().and_then(|v| ev.project(&v).map(|c| c.into_owned())),
            _ => None,
        };
        let rb = match settle(window(s, &vis, b, &mid, |x, e| projected(e).as_ref() == Some(x))) {
            Ok(Some(r)) => r,
            Ok(None) => return Ok(None),
            Err(_) => {
                let cur = list_view(s, &ev);
                // base to current by exact match; a base element changed concurrently is paired,
                // for nested edits only, when it is the one unmatched element of its gap on both
                // sides
                let keep = lcs(b, &cur, |x, y| y.2.as_ref() == Some(x));
                let mut changed: HashMap<usize, usize> = HashMap::new();
                let mut prev: Option<(usize, usize)> = None;
                for &(ki, kc) in keep.iter().chain(std::iter::once(&(b.len(), cur.len()))) {
                    let (i0, c0) = prev.map_or((0, 0), |(i, c)| (i + 1, c + 1));
                    if ki == i0 + 1 && kc == c0 + 1 {
                        changed.insert(i0, c0);
                    }
                    prev = Some((ki, kc));
                }
                Rebase { cur: cur.into_iter().map(|(d, f, _)| (d, f)).collect(), to_cur: Some(keep.into_iter().collect()), lo: 0, changed }
            }
        };
        let mut pair = |w: &mut Writer, f: Option<&Fragment>, i: usize, j: usize| match (b.get(i), n.get(j)) {
            (Some(bv), Some(nv)) => nested_edit(w, f, &ev, bv, nv),
            _ => Ok(None),
        };
        apply(w, false, &steps, &rb, &mut pair, &mut item_at(&ev, n))
    }
}

/// `edit(base, new)` of one list element, resolved against its current content.
fn nested_edit<V: View>(w: &mut Writer, cur: Option<&Fragment>, ev: &V, base: &Value, new: &Value) -> Result<Option<Fragment>, Error> {
    let ops = crate::ops::diff_values(Some(base), new, ev)?;
    let empty = Fragment::default();
    let mut b = DeltaBuilder::new(cur.unwrap_or(&empty), w.clone());
    for op in &ops {
        b.apply(op, ev)?;
    }
    let (delta, back) = b.into_parts();
    *w = back;
    Ok(delta)
}
