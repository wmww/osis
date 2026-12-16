//! Commits a writer signs that no honest one would: an ID in one put for another, parts of one in another.

// osis-sync's harness has it too, and each uses what it needs
#![allow(dead_code)]

use osis_base::{Actor, CommitId, KeyActorId, Tid, Value};
use osis_commit::{AspectWrite, CommitBlob, CommitBuilder, Path, Paths, PurgeItem};
use osis_engine::Engine;
use osis_schema::core_types as ct;
use osis_schema::RawKey;
use std::collections::{BTreeMap, BTreeSet};

/// `v` with `y` put for `x` wherever it is.
pub fn swap(v: &Value, x: &[u8], y: &[u8]) -> Value {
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

/// `b` signed again by `e`, its author, with `y` put for `x` wherever it names it; none where it names it nowhere.
pub fn swapped(e: &mut Engine, b: &CommitBlob, x: &[u8], y: &[u8]) -> Option<CommitBlob> {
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
    cb.puts = puts(b).into_iter().map(|(a, g)| (actor(a), g)).collect();
    signed(e, cb).filter(|b2| b2.id() != b.id())
}

/// The grants role commit `b` puts, each with its secret.
fn puts(b: &CommitBlob) -> Vec<(Actor, [u8; 32])> {
    let roles = b.parts.iter().filter(|p| b.header.aspects[p.ai].ak.as_str() == "roles.0").filter_map(|p| super::ear::read(b, p.ai));
    roles.flat_map(|v| ct::ROLES.decode(&v).unwrap_or_default()).filter_map(|(a, g)| Some((a, g.secret?))).collect()
}

/// `cb` signed by `e`; none where it lacks the record of a thing in it, or it cannot be made.
pub fn signed(e: &mut Engine, cb: CommitBuilder) -> Option<CommitBlob> {
    if cb.aspects.iter().any(|a| !e.closure_reads(&a.tid)) {
        return None;
    }
    let records: BTreeMap<Tid, osis_base::CreationRecord> = cb.aspects.iter().map(|a| Some((a.tid, e.get_typed(&a.tid, &ct::CREATED).ok()??))).collect::<Option<_>>()?;
    let dedup = |t: &Tid| records.get(t).map(|r| osis_crypto::dedup_secret(r.nonce()));
    let seed = osis_base::encode(&Value::List(cb.aspects.iter().map(|a| Value::bytes(&a.delta)).collect()));
    let seed = u64::from_le_bytes(osis_base::hash::hash(&seed)[..8].try_into().unwrap());
    Some(cb.build(e.identity().actor().sign(), &dedup, &mut osis_commit::MemoryBlobs::default(), &mut osis_crypto::SeededRng::from_u64(seed)).ok()?.commit)
}

/// `own`, a role commit of `e`'s, signed again with the parts of `from`, another's, in place of its own.
pub fn grafted(e: &mut Engine, own: &CommitBlob, from: &CommitBlob) -> Option<CommitBlob> {
    let (h, f) = (&own.header, &from.header);
    let (Paths::One(path), on) = (&h.path, h.aspects.first()?.tid) else { return None };
    let mut cb = CommitBuilder::new(h.kind, h.ts, h.author, path.clone(), h.form);
    (cb.role, cb.frontier) = (h.role.clone(), h.frontier.clone());
    cb.role.iter_mut().for_each(|r| r.marks.clear());
    cb.puts = puts(from);
    for p in &from.parts {
        let a = f.aspects.get(p.ai)?;
        cb.aspects.push(AspectWrite::new(on, a.ak.clone(), a.lo, a.hi, p.delta.to_vec()));
    }
    signed(e, cb)
}
