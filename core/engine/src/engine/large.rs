//! Large atomic values (spec/data-model.md §6): before an op's value is resolved, every
//! position that must be chunked (blobs, register strings, set elements and map keys above
//! `CHUNK_THRESHOLD`, in `set`/`replace`/`add` values and list `insert` and `edit` items) becomes a link to
//! a chunk tree written as blob ciphertexts in the store, framed like the delta's pages. A
//! position holding a large value now reuses that tree (spec/sync-store.md §1): unchanged chunks keep
//! their blob and key and are not introduced again, so an edit writes and logs O(change).
//! Links compare by content hash, so an unchanged large value diffs as equal. Reads return the
//! link; `Engine::read_large` materializes it.

use super::blobs::TxBlobs;
use super::{Engine, Tx};
use crate::error::{Error, Result};
use osis_base::{Ak, BlobId, ChunkParams, CommitId, Link, Tid, Value};
use osis_crdt::{Fragment, Op, PathOp, PathSeg};
use osis_crypto::Secret32;
use osis_blob::{BlobFetch, BlobReader, BlobWriter, Framing, HashSink, LargeParams, Reuse};
use osis_schema::{Large, Path, Schema, Step, Type, large_positions, type_at};
use osis_schema::core_types::is_role_class;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

/// Upper bound on a large value read back whole (local policy; streams read beyond it).
pub const MAX_READ: usize = 1 << 30;

/// Largest current value a write indexes for reuse (local policy: one link of memory per chunk);
/// past it the rest of the new value is written afresh.
const MAX_REUSE: u64 = 16 << 30;

fn at<'v>(v: &'v mut Value, steps: &[Step]) -> Option<&'v mut Value> {
    let Some((s, rest)) = steps.split_first() else { return Some(v) };
    let next = match (s, v) {
        (Step::Field(id), Value::Map(m)) => m.get_mut(&Value::Int(i64::try_from(*id).ok()?)),
        (Step::Key(k), Value::Map(m)) => m.get_mut(k),
        (Step::Case(c), Value::Enum(x, Some(p))) => (*x == *c).then_some(p.as_mut()),
        (Step::Index(i), Value::List(l)) => l.get_mut(*i),
        _ => None,
    }?;
    at(next, rest)
}

/// Writes one value's chunk tree, reusing the tree its position holds now (if any); returns
/// what takes its place (itself when small, else its root link).
pub(crate) type Put<'a> = dyn FnMut(&Value, Option<&Link>) -> Result<Value> + 'a;

/// Replaces one position by its chunked form.
fn chunk_one(v: &mut Value, l: &Large, base: Option<&Link>, put: &mut Put<'_>) -> Result<()> {
    let steps = &l.path.0;
    let Some((last, parent)) = steps.split_last() else {
        let old = std::mem::replace(v, Value::Bool(false));
        *v = put(&old, base)?;
        return Ok(());
    };
    let p = at(v, parent).ok_or(Error::Misuse("large position"))?;
    match (last, p) {
        (Step::Elem(e), Value::Set(s)) => {
            if s.remove(e) {
                s.insert(put(e, None)?);
            }
        }
        (Step::Key(k), Value::Map(m)) if l.map_key => {
            if let Some(x) = m.remove(k) {
                m.insert(put(k, None)?, x);
            }
        }
        (s, p) => {
            let x = at(p, std::slice::from_ref(s)).ok_or(Error::Misuse("large position"))?;
            let old = std::mem::replace(x, Value::Bool(false));
            *x = put(&old, base)?;
        }
    }
    Ok(())
}

/// `l`'s path as op path segments; `None` for a set element or a map key.
fn segs(l: &Large) -> Option<Vec<PathSeg>> {
    if l.map_key {
        return None;
    }
    l.path.0.iter().map(|s| match s {
        Step::Field(i) => Some(PathSeg::Field(*i)),
        Step::Key(k) => Some(PathSeg::Key(k.clone())),
        Step::Case(c) => Some(PathSeg::Case(*c)),
        Step::Index(i) => Some(PathSeg::Index(*i)),
        Step::Elem(_) => None,
    }).collect()
}

/// The root link the state holds at `prefix` + `l`'s path now.
fn base_at(state: &Fragment, prefix: &[PathSeg], l: &Large) -> Option<Link> {
    let path = [prefix.to_vec(), segs(l)?].concat();
    match state.at(&path).filter(Fragment::present)?.read()? {
        Value::Link(k) => Some(*k),
        _ => None,
    }
}

/// `base`: the op's path and the aspect's state, when `v` replaces what the state holds there.
fn chunk_value(v: &mut Value, schema: &Schema, ty: &Type, base: Option<(&[PathSeg], &Fragment)>, put: &mut Put<'_>) -> Result<()> {
    let mut ls = large_positions(schema, v, ty);
    // deepest first, a map key after the value at it: its path goes with it
    ls.sort_by_key(|l| (std::cmp::Reverse(l.path.0.len()), l.map_key));
    for l in &ls {
        let b = base.and_then(|(p, f)| base_at(f, p, l));
        chunk_one(v, l, b.as_ref(), put)?;
    }
    Ok(())
}

fn schema_path(p: &[PathSeg]) -> Path {
    Path(
        p.iter()
            .map(|s| match s {
                PathSeg::Field(i) => Step::Field(*i),
                PathSeg::Key(k) => Step::Key(k.clone()),
                PathSeg::Case(c) => Step::Case(*c),
                PathSeg::Index(i) => Step::Index(*i),
            })
            .collect(),
    )
}

/// The root links the state holds under `path`, by content hash.
fn held_links(state: Option<&Fragment>, path: &[PathSeg]) -> HashMap<[u8; 32], Link> {
    by_hash(state.and_then(|f| f.at(path)).filter(|f| f.present()).and_then(|f| f.read()).as_slice())
}

/// The links inside `vs`, by content hash.
fn by_hash(vs: &[Value]) -> HashMap<[u8; 32], Link> {
    let mut out = Vec::new();
    vs.iter().for_each(|v| links_in(v, &mut out));
    out.into_iter().map(|l| (l.hash, l)).collect()
}

/// The schema, type and whether it is a text, of what `path` of aspect `ak` holds (untyped:
/// `any`).
fn op_type<'s>(schema: Option<&'s Schema>, ak: &str, path: &[PathSeg]) -> (&'s Schema, Type, bool) {
    let (s, root): (&Schema, Type) = match schema.and_then(|s| s.aspects.get(ak).map(|a| (s, a.ty.clone()))) {
        Some(x) => x,
        None => (osis_schema::core_schema(), Type::Any),
    };
    let ty = if path.is_empty() { root } else { type_at(s, &root, &schema_path(path)).map(|x| x.0).unwrap_or(Type::Any) };
    let text = matches!(s.expand(&ty).as_deref(), Ok(Type::Text));
    (s, ty, text)
}

/// A list `edit` before its items are chunked (`list_edits`): base's items with their large
/// parts as links by content hash (no blob written), whether chunking changes base or new, and
/// where the edit resolves at base's own indices by those forms (`osis_crdt::edit_window`).
/// The links the list lends the edit are those its read holds there (`window_links`), so a node
/// holding the list in part resolves it from the pages there; else every link the list holds.
#[derive(Clone, Debug)]
pub(crate) struct ListEdit {
    base: Vec<Value>,
    pub(crate) large: bool,
    pub(crate) win: Option<osis_crdt::EditWindow>,
}

impl ListEdit {
    /// Base's length.
    pub(crate) fn base_len(&self) -> usize {
        self.base.len()
    }
}

/// `v` chunked without writing blobs: a large value as the link (content hash) a write gives it.
fn hashed(v: &Value, dedup: &Secret32) -> Result<Value> {
    Ok(osis_blob::chunk_value(&mut HashSink::new(dedup.clone()), LargeParams::FORMAT, v)?)
}

/// The `ListEdit` of each op that is a list `edit` (others `None`), large parts hashed under
/// `dedup`.
pub(crate) fn list_edits(ops: &[PathOp], schema: Option<&Schema>, ak: &str, dedup: &Secret32) -> Result<Vec<Option<ListEdit>>> {
    let mut hash = |v: &Value, _: Option<&Link>| hashed(v, dedup);
    let mut out = Vec::with_capacity(ops.len());
    for op in ops {
        let Op::Edit { base, new: new @ Value::List(_) } = &op.op else {
            out.push(None);
            continue;
        };
        let (s, ty, text) = op_type(schema, ak, &op.path);
        if text {
            out.push(None);
            continue;
        }
        let (mut b, mut n) = (base.clone(), new.clone());
        chunk_value(&mut b, s, &ty, None, &mut hash)?;
        chunk_value(&mut n, s, &ty, None, &mut hash)?;
        let large = b != *base || n != *new;
        let (Value::List(b), Value::List(n)) = (b, n) else {
            out.push(None);
            continue;
        };
        let win = osis_crdt::edit_window(&b, &n);
        out.push(Some(ListEdit { base: b, large, win }));
    }
    Ok(out)
}

/// `v` with every link reduced to its content hash.
fn hash_only(v: &Value) -> Value {
    map_links(v, &|l| Value::link(Link { hash: l.hash, blob: BlobId([0; 32]), suite: 0, key: [0; 32], salt: [0; 16] }))
}

/// `v` with every link replaced by `f`'s value for it.
pub(crate) fn map_links(v: &Value, f: &dyn Fn(&Link) -> Value) -> Value {
    match v {
        Value::Link(l) => f(l),
        Value::List(x) => Value::List(x.iter().map(|v| map_links(v, f)).collect()),
        Value::Set(x) => Value::Set(x.iter().map(|v| map_links(v, f)).collect()),
        Value::Map(x) => Value::Map(x.iter().map(|(k, v)| (map_links(k, f), map_links(v, f))).collect()),
        Value::Enum(c, Some(p)) => Value::Enum(*c, Some(Box::new(map_links(p, f)))),
        v => v.clone(),
    }
}

/// The links list `list` lends edit `e` by content hash: those of its elements at the edit's
/// window when it has base's length and reads there as base does by content hash; `None` else
/// (then every link it holds), or where something there is not loaded.
pub(crate) fn window_links(list: &Fragment, e: &ListEdit) -> Option<HashMap<[u8; 32], Link>> {
    let w = e.win?;
    if list.visible_len()? != e.base.len() {
        return None;
    }
    let dots = list.visible_range(w.lo..w.hi)?;
    let Value::List(vals) = list.read_elems(&dots)? else { return None };
    let base = e.base.get(w.lo..w.hi)?;
    if vals.len() != base.len() || vals.iter().zip(base).any(|(v, b)| hash_only(v) != hash_only(b)) {
        return None;
    }
    Some(by_hash(&vals))
}

/// Chunks the large positions of an op's value (untyped writes are classified as `any`);
/// large values `state` holds at the positions a `set`/`replace` overwrites are reused. A list
/// `edit` (`edit`: its `ListEdit`) chunks `new`'s items as an insert's, except that an item the
/// list lends it (by content hash, `window_links`) keeps its link, and `base`'s items become
/// links by content hash (`hash`: the value's place without writing blobs) so they match the
/// list's read; at its window, base's and new's common items outside it take base's form.
pub(crate) fn chunk_op(op: &mut PathOp, schema: Option<&Schema>, ak: &str, state: Option<&Fragment>, edit: Option<&ListEdit>, put: &mut Put<'_>, hash: &mut dyn FnMut(&Value) -> Result<Value>) -> Result<()> {
    let PathOp { path, op } = op;
    // large map keys on the path: the link the state holds for the key, else a new tree
    for i in 0..path.len() {
        let (before, rest) = path.split_at_mut(i);
        let Some(PathSeg::Key(k)) = rest.first_mut() else { continue };
        if !atomic_large(k) {
            continue;
        }
        let Value::Link(h) = hash(k)? else { continue };
        let key_of = |f: &Fragment| match f {
            Fragment::Map(m) => m.live(&Value::Link(h)).first().and_then(|(id, _)| id.key()).cloned(),
            _ => None,
        };
        // (`at` copies the position: the root is read in place)
        let held = match before {
            [] => state.and_then(key_of),
            _ => state.and_then(|f| f.at(before)).as_ref().and_then(key_of),
        };
        *k = match held {
            Some(x) => x,
            None => put(k, None)?,
        };
    }
    let (s, ty, text) = op_type(schema, ak, path);
    match op {
        Op::Set(v) | Op::Replace(v) | Op::Put(v) => chunk_value(v, s, &ty, state.map(|f| (&path[..], f)), put),
        // a set element or map key is chunked whole (spec/data-model.md §6); removal matches
        // the held link by content hash
        Op::Add(v) if atomic_large(v) => {
            *v = put(v, None)?;
            Ok(())
        }
        Op::Remove(v) if atomic_large(v) => {
            *v = hash(v)?;
            Ok(())
        }
        Op::Add(v) => chunk_value(v, s, &ty, None, put),
        // a list's (a text's edit holds strings)
        Op::Edit { base, new } if !text && matches!(new, Value::List(_)) => {
            if edit.is_some_and(|e| !e.large) {
                return Ok(());
            }
            let at_win = edit.and_then(|e| Some((e.win?, window_links(&state?.at(path)?, e)?)));
            let held = match &at_win {
                Some((_, h)) => h.clone(),
                None => held_links(state, path),
            };
            chunk_value(base, s, &ty, None, &mut |v, _| match hash(v)? {
                Value::Link(l) => Ok(Value::link(held.get(&l.hash).copied().unwrap_or(*l))),
                small => Ok(small),
            })?;
            // the common items outside the window as base's (what the list there lends, or the
            // content hash: never written, only matched)
            if let (Some((w, _)), Value::List(b), Value::List(n)) = (&at_win, &*base, &mut *new) {
                let (bl, nl) = (b.len(), n.len());
                for (j, x) in n.iter_mut().enumerate() {
                    let i = if j < w.pre {
                        j
                    } else if j + w.suf >= nl {
                        j + bl - nl
                    } else {
                        continue;
                    };
                    if !(w.lo..w.hi).contains(&i)
                        && let Some(v) = b.get(i)
                    {
                        *x = v.clone();
                    }
                }
            }
            // an item twice in `new` gets one tree; hashing first costs one more pass over the
            // items not held, and spares writing the (usually many) unchanged ones
            let mut made: HashMap<[u8; 32], Value> = HashMap::new();
            chunk_value(new, s, &ty, None, &mut |v, _| match hash(v)? {
                Value::Link(l) => match held.get(&l.hash) {
                    Some(x) => Ok(Value::link(*x)),
                    None => {
                        if let Some(x) = made.get(&l.hash) {
                            return Ok(x.clone());
                        }
                        let x = put(v, None)?;
                        made.insert(l.hash, x.clone());
                        Ok(x)
                    }
                },
                small => Ok(small),
            })
        }
        // list items (a text's are characters: never chunked)
        Op::Insert { items, .. } if !text => {
            let mut list = Value::List(std::mem::take(items));
            let r = chunk_value(&mut list, s, &ty, None, put);
            if let Value::List(x) = list {
                *items = x;
            }
            r
        }
        _ => Ok(()),
    }
}

/// Whether `v`, held atomically (a set element, a map key), is held as a link
/// (spec/data-model.md §6: above `CHUNK_THRESHOLD`).
fn atomic_large(v: &Value) -> bool {
    !matches!(v, Value::Link(_)) && v.above_chunk_threshold()
}

/// What an index lookup finds an atomic value by: a large one by its link (content hash only,
/// no blob written), as the state holds it.
pub(crate) fn lookup_form(v: &Value, dedup: &Secret32) -> Result<Value> {
    if !atomic_large(v) {
        return Ok(v.clone());
    }
    hashed(v, dedup)
}

/// Chunks the large positions of `ops` on `(tid, ak)` under `framing`, reusing the tree each
/// position holds now (spec/sync-store.md §1: a reused chunk keeps its blob unless the re-encryption
/// rule says otherwise, judged by each old link's blind; one this node no longer holds is
/// written afresh). Returns the blobs written (reused ones are not). `fresh`: blobs never
/// reused.
#[allow(clippy::too_many_arguments)]
pub(crate) fn chunk_ops(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, ops: &mut [PathOp], edits: &[Option<ListEdit>], schema: Option<&Schema>, framing: &Framing, fresh: &BTreeSet<BlobId>) -> Result<Vec<BlobId>> {
    // what the ops address is loaded (`commit_in`)
    tx.load_lazy(tid, ak)?;
    let state = tx.core.states.get(&(*tid, ak.clone())).and_then(Option::as_ref);
    let mut blobs = TxBlobs::new(&mut tx.blobs, tx.txn.is_memory());
    let rng = &mut *tx.rng;
    let max = usize::try_from(MAX_REUSE).unwrap_or(usize::MAX);
    let mut written = Vec::new();
    let mut put = |v: &Value, base: Option<&Link>| -> Result<Value> {
        let reuse = match base {
            Some(b) => {
                let mut r = Reuse::index(b, framing.clone(), &mut blobs, ChunkParams::FORMAT, max)?;
                fresh.iter().for_each(|x| r.exclude(x));
                Some(r)
            }
            None => None,
        };
        let mut bw = match &reuse {
            Some(r) => BlobWriter::reusing(r, &mut blobs, rng),
            None => BlobWriter::new(framing, &mut blobs, rng),
        };
        let out = osis_blob::chunk_value(&mut bw, LargeParams::FORMAT, v)?;
        written.extend_from_slice(bw.written());
        Ok(out)
    };
    let mut hash = |v: &Value| hashed(v, &framing.dedup);
    for (i, op) in ops.iter_mut().enumerate() {
        chunk_op(op, schema, ak.as_str(), state, edits.get(i).and_then(Option::as_ref), &mut put, &mut hash)?;
    }
    Ok(written)
}

/// The links a delta's canonical bytes reach (its values' trees, its pages), through the held
/// node and page blobs, one per blob.
pub(crate) fn delta_links(tx: &mut Tx<'_>, dedup: &Secret32, delta: &[u8]) -> Result<Vec<Link>> {
    let mut out = Trees::default();
    let mut links = Vec::new();
    walk_trees(tx, dedup, &delta_roots(delta), &mut out, &mut |l| links.push(*l))?;
    Ok(links)
}

/// The root links in a delta's canonical bytes (none if they do not decode): its values' tree
/// roots and its pages.
pub(crate) fn delta_roots(delta: &[u8]) -> Vec<Link> {
    let mut roots = Vec::new();
    // by heads alone: a snapshot's frontiers and facts are no values
    let _ = osis_base::visit_links(delta, &osis_base::Limits::new(osis_base::format::MAX_OBJECT_DEPTH, delta.len()), &mut |l| roots.push(l));
    roots
}

/// Every link inside `v` (the root links of its large values).
pub(crate) fn links_in(v: &Value, out: &mut Vec<Link>) {
    match v {
        Value::Link(l) => out.push(**l),
        Value::List(l) => l.iter().for_each(|x| links_in(x, out)),
        Value::Set(s) => s.iter().for_each(|x| links_in(x, out)),
        Value::Map(m) => m.iter().for_each(|(k, x)| {
            links_in(k, out);
            links_in(x, out);
        }),
        Value::Enum(_, Some(p)) => links_in(p, out),
        _ => {}
    }
}

/// The references the large value link `l` of `tid` holds (spec/data-model.md §8 What
/// counts): those at any depth of its content (`Value::each_reference_or_link`), a link inside
/// it read likewise, each distinct one once however often it is named. `Err` names a blob of its
/// trees not held: none count until it is. A link that cannot be read otherwise reads as absent,
/// holding none; a byte or text string holds none, told by its first chunk (the rest unread).
pub(crate) fn link_references(tx: &mut Tx<'_>, tid: &Tid, l: &Link) -> Result<std::result::Result<Vec<Value>, BlobId>> {
    let Some(dedup) = tx.core.dedup(tid) else { return Ok(Ok(Vec::new())) };
    let mut blobs = TxBlobs::new(&mut tx.blobs, tx.txn.is_memory());
    let mut read = HashMap::new();
    Ok(references_below(&mut blobs, &dedup, l, osis_base::format::MAX_VALUE_DEPTH, &mut read))
}

/// `link_references` of `l` read within `room` levels, `read` the links done.
fn references_below(blobs: &mut TxBlobs<'_, '_>, dedup: &Secret32, l: &Link, room: usize, read: &mut HashMap<[u8; 32], Vec<Value>>) -> std::result::Result<Vec<Value>, BlobId> {
    if let Some(refs) = read.get(&l.hash) {
        return Ok(refs.clone());
    }
    osis_base::costs::count("refs: large value read", 1);
    let mut src = Asked { r: BlobReader::new(dedup, blobs), last: l.blob };
    let v = match large_content(l, dedup, &mut src, room) {
        Ok(v) => v,
        Err(osis_commit::Error::Missing) => return Err(src.last),
        // unreadable: absent
        Err(_) => None,
    };
    let (mut refs, mut inner) = (Vec::new(), Vec::new());
    if let Some(v) = v {
        v.each_reference_or_link(&mut |r| match r {
            Value::Link(x) => inner.push(**x),
            r => refs.push(r.clone()),
        });
    }
    // a link inside counts as the value it reads as, a level down at least
    for x in inner.iter().filter(|_| room > 1) {
        refs.extend(references_below(blobs, dedup, x, room - 1, read)?);
    }
    read.insert(l.hash, refs.clone());
    Ok(refs)
}

/// The value large value `l` reads as within `room` levels; `None` for a byte or text string,
/// told by its first chunk.
fn large_content(l: &Link, dedup: &Secret32, src: &mut dyn osis_blob::LinkSource, room: usize) -> std::result::Result<Option<Value>, osis_commit::Error> {
    let mut tree = osis_blob::TreeReader::new(*l, ChunkParams::FORMAT.min);
    if let Some(c) = tree.next_chunk(dedup, src)?
        && matches!(osis_blob::string_head(&c), Ok(Some(_)))
    {
        return Ok(None);
    }
    Ok(Some(osis_blob::read_value(*l, dedup, src, LargeParams::FORMAT, MAX_READ, room)?.0))
}

/// A `LinkSource` that notes the last blob asked for: the one a `Missing` names.
struct Asked<'a> {
    r: BlobReader<'a>,
    last: BlobId,
}

impl osis_blob::LinkSource for Asked<'_> {
    fn plaintext(&mut self, link: &Link) -> std::result::Result<Vec<u8>, osis_commit::Error> {
        self.last = link.blob;
        osis_blob::LinkSource::plaintext(&mut self.r, link)
    }
}

/// What a link reaches one step down: a tree node's children (with whether they are chunks),
/// or the links inside a page or link page; `Ok(None)` for anything else (a chunk);
/// `Err(Missing)` when the blob is not held.
pub(crate) fn below(blobs: &mut TxBlobs<'_, '_>, dedup: &Secret32, o: &Opens) -> Result<Option<(bool, Vec<Link>)>> {
    let blob = blobs.fetch(&o.0)?;
    Ok(kids_of(Some(dedup), o, &blob))
}

/// What a read of a link one step down depends on: its blob, its content hash and its key (not
/// its salt).
pub(crate) type Opens = (BlobId, [u8; 32], [u8; 32]);

pub(crate) fn opens(l: &Link) -> Opens {
    (l.blob, l.hash, l.key)
}

/// `below` of the held bytes `blob` of the link `o` opens: `None` for a chunk, or bytes that are
/// not the node or page the link names (its content hash under `dedup`, unchecked without one: a
/// thing forgotten here, whose pieces are only deleted).
pub(crate) fn kids_of(dedup: Option<&Secret32>, o: &Opens, blob: &[u8]) -> Option<(bool, Vec<Link>)> {
    let (id, hash, key) = o;
    if osis_blob::blob_id(blob) != *id {
        return None;
    }
    let (_, pt) = osis_blob::open(blob, &Secret32::from_bytes(*key)).ok()?;
    if let Ok((level, kids)) = osis_blob::tree::parse_node(&pt)
        && dedup.is_none_or(|d| osis_blob::tree::node_hash(d, level, &kids) == *hash)
    {
        return Some((level <= 1, kids.into_iter().map(|(l, _)| l).collect()));
    }
    if dedup.is_some_and(|d| osis_crypto::link_hash(d, &pt) != *hash) {
        return None;
    }
    let v = osis_base::decode(&pt, &osis_base::Limits::new(osis_base::format::MAX_OBJECT_DEPTH, pt.len())).ok()?;
    let mut out = Vec::new();
    links_in(&v, &mut out);
    Some((false, out))
}

/// Blob IDs of the trees under some roots (`Engine::live_trees`, `Engine::tree_refs`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trees {
    /// Nodes and chunks reached through the node blobs held, and the roots.
    pub blobs: BTreeSet<BlobId>,
    /// Node blobs linked and not held: what lies below them is unknown until they are fetched.
    pub missing: BTreeSet<BlobId>,
}

/// The trees (and pages) under `roots`, through the node and page blobs this node holds,
/// added to `out`.
pub(crate) fn tree_blobs(tx: &mut Tx<'_>, dedup: &Secret32, roots: &[Link], out: &mut Trees) -> Result<()> {
    walk_trees(tx, dedup, roots, out, &mut |_| {})
}

/// `tree_blobs`, calling `seen` once per blob added to `out` with the link it was reached by.
fn walk_trees(tx: &mut Tx<'_>, dedup: &Secret32, roots: &[Link], out: &mut Trees, seen: &mut dyn FnMut(&Link)) -> Result<()> {
    // (link, whether it is known to be a chunk)
    let mut stack: Vec<(Link, bool)> = roots.iter().map(|l| (*l, false)).collect();
    let mut blobs = TxBlobs::new(&mut tx.blobs, tx.txn.is_memory());
    while let Some((l, leaf)) = stack.pop() {
        if !out.blobs.insert(l.blob) {
            continue;
        }
        seen(&l);
        if leaf {
            continue;
        }
        match below(&mut blobs, dedup, &opens(&l)) {
            // children of a level-1 node are chunks: not fetched
            Ok(Some((chunks, kids))) => stack.extend(kids.into_iter().map(|k| (k, chunks))),
            Ok(None) => {}
            Err(Error::Data(osis_commit::Error::Missing)) => {
                out.missing.insert(l.blob);
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Whether a commit pending here (not parked) writes `(tid, ak)`. A rare path's scan (repair):
/// the pending commits are bounded by the peers' budgets.
fn pending_on(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak) -> Result<bool> {
    let ids: Vec<CommitId> = tx.core.ix.pending.iter().filter(|(_, r)| !matches!(r, crate::apply::Reason::Parked)).map(|(c, _)| *c).collect();
    for c in ids {
        let Some(p) = tx.txn.get_pending(&c)? else { continue };
        let Ok(b) = osis_commit::CommitBlob::decode_stored(&p.bytes) else { continue };
        if b.header.aspects.iter().any(|a| a.tid == *tid && a.ak == *ak) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the trees under `roots`, as far as the held node blobs go, hold one of `blobs`.
fn tree_hits(tx: &mut Tx<'_>, dedup: &Secret32, roots: &[Link], blobs: &BTreeSet<BlobId>) -> Result<bool> {
    let mut out = Trees::default();
    tree_blobs(tx, dedup, roots, &mut out)?;
    Ok(!out.blobs.is_disjoint(blobs))
}

impl Engine {
    /// Reads a chunked large value of thing `tid` back whole.
    pub fn read_large(&mut self, tid: &Tid, link: &Link) -> Result<Value> {
        Ok(self.read_large_max(tid, link, MAX_READ, osis_base::format::MAX_VALUE_DEPTH)?.0)
    }

    /// The chunk trees the live states of `tid`'s aspects link. Complete when no node blob is
    /// `missing`. Counted as the states move (`tree_refs`), not walked whole.
    pub fn live_trees(&mut self, tid: &Tid) -> Result<Trees> {
        let tid = *tid;
        self.read(|tx| crate::engine::tree_refs::live_trees_in(tx, &tid))
    }

    /// Chunks or tree nodes `lost`, gone from every peer holding a unit, that this node's own
    /// commit links (spec/sync-store.md §1: a purger that had not seen this node's reuse judged them
    /// dead), looked for among `things` (the unit's closure: those whose live states link a
    /// held one). For each aspect whose newest own commit linking one is held: every large position
    /// of the current value whose tree holds one is written again (`Op::Put` at that position:
    /// no reset, so every other write stays), with the lost blobs re-encrypted and the own
    /// commit's purge-by and expiry. Needs write on the thing and the aspect's schema registered
    /// here. One commit, if any. Partway through an input, at its end (`engine::own`).
    pub fn relink(&mut self, lost: &BTreeSet<BlobId>, things: &BTreeSet<Tid>) -> Result<Option<CommitId>> {
        if self.partway() {
            self.core.own_owed.relinks.push((lost.clone(), things.clone()));
            return Ok(None);
        }
        let held: BTreeSet<BlobId> = self.read(|tx| {
            let mut out = BTreeSet::new();
            for b in lost {
                if tx.blobs.held(b)? {
                    out.insert(*b);
                }
            }
            Ok(out)
        })?;
        if held.is_empty() {
            return Ok(None);
        }
        let me = self.core.tid();
        // reuse links within one position of one aspect: the aspects of the things whose live
        // states link one (the tree memo; a rare path, so every thing of the closure is asked)
        let mut cands: BTreeSet<(Tid, Ak)> = BTreeSet::new();
        for t in things {
            if self.read(|tx| crate::engine::tree_refs::state_refs_in(tx, t, &held))?.blobs.is_empty() {
                continue;
            }
            cands.extend(self.aspects(t)?.into_iter().map(|ak| (*t, ak)));
        }
        let now = self.core.now().0;
        let mut m = super::Mutation::new();
        m.fresh.clone_from(&held);
        for (tid, ak) in cands {
            if is_role_class(ak.as_str()) || self.role_on(&tid)? < Some(crate::engine::write::required_role(ak.as_str())) {
                continue;
            }
            // judged with no commit pending on the aspect (spec/sync-store.md §1), and only
            // while a snapshot of it would not wait (`snapshot_waits`: every write it would carry
            // may go under this node's epoch, spec/keys.md §17 Passing on). It writes the live value alone,
            // where that value's tree reaches a lost blob (`relink_field`): current state, so
            // the floor clause binds it not; a blob only replaced versions reach is never written
            // (`a_repair_after_a_grant_without_history_passes_on_live_state_alone`)
            let k = (tid, ak.clone());
            if self.read(|tx| Ok(pending_on(tx, &k.0, &k.1)? || crate::retention::snapshot::snapshot_waits(tx, &k.0, &k.1)? != crate::engine::write::MayWrite::Yes))? {
                continue;
            }
            // one field failing (a blob not held, a value too large) leaves the others
            let e = match self.relink_field(&tid, &ak, &held, me, now) {
                Ok(Some(e)) => e,
                Ok(None) => continue,
                Err(e @ Error::Store(_)) => return Err(e),
                Err(_) => continue,
            };
            m.aspects.insert((tid, ak), e);
        }
        if m.aspects.is_empty() {
            return Ok(None);
        }
        // what it encrypts afresh: the blobs its things' live trees reach after it and not before
        // (every other chunk is reused from the tree it rewrites)
        let written: BTreeSet<Tid> = m.aspects.keys().map(|(t, _)| *t).collect();
        let mut before = BTreeSet::new();
        for t in &written {
            before.extend(self.live_trees(t)?.blobs);
        }
        let Some(id) = self.commit(m)? else { return Ok(None) };
        let mut fresh = BTreeSet::new();
        for t in &written {
            fresh.extend(self.live_trees(t)?.blobs.into_iter().filter(|b| !before.contains(b)));
        }
        // marked a repair with what it wrote afresh: that is never repaired by way of it, the
        // chunks it reused are (spec/sync-store.md §1)
        let fresh = Arc::new(fresh);
        self.run(|tx| {
            let Some(mut meta) = tx.core.ix.commits.get(&id).cloned() else { return Ok(()) };
            meta.set_repair(Some(fresh.clone()));
            tx.put_meta_record(&id, meta)
        })?;
        Ok(Some(id))
    }

    /// `relink` of one field: its ops, with the purge-by, expiry and schema of the newest held
    /// commit or snapshot whose valid delta links a `held` blob (the value rewritten; a snapshot
    /// gives the field's default purge-by, and no expiry: it carries no expiring value), if one of
    /// `me` links one too; `None` when there is nothing to do here.
    fn relink_field(&mut self, tid: &Tid, ak: &Ak, held: &BTreeSet<BlobId>, me: Tid, now: u64) -> Result<Option<super::write::AspectMut>> {
        // a compaction snapshot links too: the reusing commit may have dropped under it and been
        // forgotten (spec/history.md §12 Forgetting), the snapshot then the only own linker
        let commits: Vec<CommitId> = self.core.ix.by_aspect.get(&(*tid, ak.clone())).map(|s| s.iter().rev().map(|x| x.1).filter(|c| self.core.ix.commits.get(c).is_some_and(|m| matches!(m.header.kind, osis_commit::Kind::Content | osis_commit::Kind::ContentSnapshot))).collect()).unwrap_or_default();
        let (k, held2) = ((*tid, ak.clone()), held.clone());
        // (newest linking commit and its part index, whether an own commit links one)
        let found = self.read(|tx| {
            let Some(dedup) = tx.core.dedup(&k.0) else { return Ok((None, false)) };
            let mut newest = None;
            for c in commits {
                // a commit counts through its part valid here: an invalid one's purge-by and
                // expiry are no one's to copy
                let Some((ai, mine)) = tx.core.ix.commits.get(&c).and_then(|m| Some((m.aspect(&k.0, &k.1).filter(|ai| m.valid_at(*ai))?, m.header.author == me))) else { continue };
                if newest.is_some() && !mine {
                    continue;
                }
                let mut roots = Vec::new();
                // the delta's values, not its read: a write into another's entry reads as
                // nothing alone (spec/crdt.md §5.6 Live)
                if let Some(d) = crate::apply::held_part(tx, &c, ai)? {
                    d.fragment().values(&mut |v| links_in(v, &mut roots));
                }
                if !tree_hits(tx, &dedup, &roots, &held2)? {
                    continue;
                }
                newest = newest.or(Some((c, ai)));
                if mine {
                    return Ok((newest, true));
                }
            }
            Ok((newest, false))
        })?;
        let (Some((c, ai)), true) = found else { return Ok(None) };
        let Some((a, expires, snapshot)) = self.core.ix.commits.get(&c).and_then(|m| Some((m.header.aspects.get(ai).cloned()?, m.header.expires, m.header.kind.is_compaction()))) else { return Ok(None) };
        if expires.is_some_and(|t| t <= now) {
            return Ok(None);
        }
        // the local schema of the AK, if any (none writes back untyped)
        let schema: Option<Arc<Schema>> = self.core.schemas.get(ak.as_str()).cloned().or_else(|| osis_schema::core_types::is_core_key(ak.as_str()).then(|| Arc::new(osis_schema::core_schema().clone())));
        let Some(state) = self.state(tid, ak)? else { return Ok(None) };
        let Some(v) = state.read() else { return Ok(None) };
        let (sc, ty, _) = op_type(schema.as_deref(), ak.as_str(), &[]);
        let mut ops = Vec::new();
        for l in osis_schema::link_positions(sc, &v, &ty) {
            // set elements and map keys have no register position to write
            let Some(path) = segs(&l) else { continue };
            let Some(link) = base_at(&state, &[], &l) else { continue };
            let t = *tid;
            let hit = self.read(|tx| {
                let Some(dedup) = tx.core.dedup(&t) else { return Ok(false) };
                tree_hits(tx, &dedup, &[link], held)
            })?;
            if hit {
                let raw = self.read_large(tid, &link)?;
                // written whole without a reset: other writes at and around it stay
                ops.push(PathOp { path, op: Op::Put(raw) });
            }
        }
        if ops.is_empty() {
            return Ok(None);
        }
        // a snapshot's purge-by is its own (`snapshot_purge_by`): the field's default then
        let purge_by = (!snapshot).then_some(a.purge_by);
        Ok(Some(super::write::AspectMut { ops, schema, purge_by, expires, ..Default::default() }))
    }

    /// The blobs the deltas of a body (`plaintext`: its commit blob plaintext) link, through
    /// held node and page blobs: the trees of its values and the pages of its fragments, listed
    /// by its commit or not (spec/sync-set.md §2 closure). Complete when nothing is `missing`.
    pub fn body_links(&mut self, plaintext: &[u8]) -> Result<Trees> {
        let Ok(cb) = osis_commit::CommitBlob::decode(plaintext) else { return Ok(Trees::default()) };
        self.body_links_of(&cb)
    }

    /// `body_links` of a decoded body.
    pub(crate) fn body_links_of(&mut self, cb: &osis_commit::CommitBlob) -> Result<Trees> {
        let Some(h) = self.header(&cb.id()) else { return Ok(Trees::default()) };
        self.read(|tx| {
            let mut out = Trees::default();
            for p in &cb.parts {
                let Some(dedup) = h.aspects.get(p.ai).and_then(|a| tx.core.dedup(&a.tid)) else { continue };
                tree_blobs(tx, &dedup, &delta_roots(&p.delta), &mut out)?;
            }
            Ok(out)
        })
    }

    /// `read_large` failing with `PastBound` past `max_len` canonical bytes or bytes decoded (the
    /// API's materialization bound), with the bytes decoded; a value nesting
    /// deeper than `room` (the levels left where the link sits) is bad input
    /// (`osis_blob::read_value`).
    pub fn read_large_max(&self, tid: &Tid, link: &Link, max_len: usize, room: usize) -> Result<(Value, usize)> {
        self.view()?.read_large_max(tid, link, max_len, room)
    }

    /// One step of a streaming read of a large value of `tid` (the API's `stream`): the next
    /// plaintext chunk of the canonical bytes `r` walks (`TreeReader::new(link, CHUNK_MIN)`),
    /// `None` at the end. Memory: one chunk plus the tree path.
    pub fn next_chunk(&mut self, tid: &Tid, r: &mut osis_blob::TreeReader) -> Result<Option<Vec<u8>>> {
        let tid = *tid;
        self.read(|tx| {
            let dedup = tx.core.dedup(&tid).ok_or(Error::UnknownThing(tid))?;
            let mut blobs = TxBlobs::new(&mut tx.blobs, tx.txn.is_memory());
            let mut src = BlobReader::new(&dedup, &mut blobs);
            Ok(r.next_chunk(&dedup, &mut src)?)
        })
    }

    /// `get` with every link materialized (large values read whole).
    pub fn get_full(&mut self, tid: &Tid, ak: &Ak) -> Result<Option<Value>> {
        let Some(v) = self.get(tid, ak)? else { return Ok(None) };
        Ok(Some(self.materialize(tid, v, 0)?))
    }

    /// `v`, read at depth `at`, with its links replaced (each within the levels left there).
    fn materialize(&mut self, tid: &Tid, v: Value, at: usize) -> Result<Value> {
        Ok(match v {
            Value::Link(l) => self.read_large_max(tid, &l, MAX_READ, osis_base::format::MAX_VALUE_DEPTH.saturating_sub(at))?.0,
            Value::List(l) => Value::List(l.into_iter().map(|x| self.materialize(tid, x, at + 1)).collect::<Result<_>>()?),
            Value::Set(s) => Value::Set(s.into_iter().map(|x| self.materialize(tid, x, at + 2)).collect::<Result<_>>()?),
            Value::Map(m) => Value::Map(m.into_iter().map(|(k, x)| Ok((self.materialize(tid, k, at + 1)?, self.materialize(tid, x, at + 1)?))).collect::<Result<_>>()?),
            Value::Enum(c, Some(p)) => Value::Enum(c, Some(Box::new(self.materialize(tid, *p, at + 2)?))),
            v => v,
        })
    }
}

/// `Engine::read_large_max` through a judge.
pub(crate) fn read_value(j: &mut crate::engine::judge::Judge<'_, '_>, tid: &Tid, link: &Link, max_len: usize, room: usize) -> Result<(Value, usize)> {
    let dedup = j.st().dedup(tid).ok_or(Error::UnknownThing(*tid))?;
    let mut blobs = j.blobs();
    let mut r = BlobReader::new(&dedup, &mut blobs);
    // a stored tree too large is past what this read may hold: the bound is the reader's
    osis_blob::read_value(*link, &dedup, &mut r, LargeParams::FORMAT, max_len, room).map_err(|e| match e {
        osis_commit::Error::TooLarge(_) => Error::PastBound { bound: max_len },
        e => e.into(),
    })
}
