//! Debug-build diagnostics for tests (notes/test-harnesses.md, Why kept and row dumps): why a
//! thing is still held (`Engine::why_kept`, read from the retention rule's own needs) and a
//! row-level dump of the store's local rows (`Engine::rows`), and the node's role on a thing and
//! its secrets (`Engine::why_role`, read from `rotation::role_here` and `rotation::lost`'s clauses).

use super::testing::family;
use super::{Core, Engine};
use crate::error::Result;
use crate::retention::needed::{self, Need, Root};
use osis_base::{CommitId, Role, Tid};
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fmt::Write;

/// One store row as `Engine::rows` describes it.
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct Row {
    /// Its family: the key up to its first `/`, else 3 bytes (as `Engine::local_census`).
    pub family: String,
    /// The key decoded: past the family, known tids as `t:<tid>`, held commit IDs as `c:<hex>`,
    /// printable runs as text, other bytes as hex.
    pub key: String,
    /// The tids the key names, directly or by a held commit it names (that commit's things).
    pub tids: BTreeSet<Tid>,
    /// Key plus value bytes.
    pub bytes: usize,
    /// The raw key.
    pub raw: Vec<u8>,
}

/// `t` with what it is to this node, if anything.
fn label(core: &Core, t: &Tid) -> String {
    let what = if core.tid() == *t {
        " (node thing)"
    } else {
        ""
    };
    format!("{t}{what}")
}

fn short(c: &CommitId) -> String {
    c.0.iter().take(6).map(|b| format!("{b:02x}")).collect()
}

/// The node closure's path to `t`, one strong per step with the context it is taken in.
fn path(core: &Core, t: &Tid) -> String {
    let Some(p) = core.ix.closure.path(t) else { return "no path".into() };
    let mut out = String::new();
    for (i, x) in p.iter().enumerate() {
        let _ = write!(out, "{}{}", if i == 0 { "" } else { " -> " }, label(core, x));
    }
    out
}

fn root(core: &Core, x: &Tid, r: &Root) -> String {
    match r {
        Root::Held if core.ix.closure.holds(x) => format!("in the node closure: {}", path(core, x)),
        Root::Held => "leaving the node closure, not released yet".into(),
        Root::Copy => "a retained copy".into(),
        Root::SelfRemoval(c) => format!("an own self-removal from it (c:{}) waits to be sealed", short(c)),
        Root::Redeemed => "followed for a link being redeemed".into(),
        Root::Awaited => "a pending part awaits its record or its entry into the node closure".into(),
    }
}

fn need(core: &Core, x: &Tid, n: &Need) -> String {
    let x = label(core, x);
    match n {
        Need::Holder => format!("{x} has a held grant write naming it holder"),
        Need::Pending(c) => format!("pending commit c:{} on {x} is signed by it or awaits its record", short(c)),
        Need::Acting(c) => format!("held commit c:{} on {x} acts as it", short(c)),
        Need::Missing(c) => format!("held commit c:{} on it has a part missing on {x}", short(c)),
        Need::Strong(ak) => format!("{x}'s {ak} holds a strong to it"),
    }
}

/// What is held of `t` (`needed::holds_any`'s parts).
fn held_of(core: &Core, t: &Tid) -> String {
    let mut out = vec![if core.created(t).is_some() { "record".to_owned() } else { "no record".to_owned() }];
    let on: Vec<String> = core.on_thing(t).map(|c| format!("c:{}", short(&c))).collect();
    match on.len() {
        0 => {}
        n @ 1..=6 => out.push(format!("{n} commits on it {}", on.join(" "))),
        n => out.push(format!("{n} commits on it {} ...", on.get(..6).unwrap_or_default().join(" "))),
    }
    if core.holds_key(t) {
        out.push("a key".into());
    }
    if crate::apply::awaited(core, t) {
        out.push("a pending part awaits its record or its entry".into());
    }
    out.join(", ")
}


/// `t`'s roster as keys read it, its keys and what this node opens of them.
fn key_lines(core: &Core, t: &Tid, out: &mut String) {
    let _ = write!(out, "\n  readers for keys: {:?}", core.key_readers(t));
    let keys = core.thing_keys(t);
    for k in keys.known() {
        let state = if keys.current().contains(&k) { "current" } else if keys.tips().contains(&k) { "tip" } else { "earlier" };
        let _ = write!(out, "\n  key {k:?}: {state}, {}, record {:?}, boxes {:?}, carries {:?}", if core.read_key(t, &k).is_some() { "opened" } else { "not opened" }, keys.records.get(&k).map(|r| (r.n, r.floor, short(&r.commit))), keys.boxes.get(&k), keys.carries.get(&k));
    }
    let _ = write!(out, "\n  derives from {:?}; rotation due: {:?}; boxes missing: {:?}; void: {:?}; gap: {}", core.derives_from(t), core.rotation_why(t), core.boxes_missing(t), core.role_reading(t).void(), core.role_reading(t).gap());
}

/// `why_role`'s kept-copy line for `t` (`retention::forget`'s retain decision): whether it is
/// held as a kept copy, whether a held path reads it (which keeps it whole instead), and the
/// holders its kept mark (`Core::ix.kept`) hangs on.
fn kept_lines(core: &Core, t: &Tid, out: &mut String) {
    let copy = if crate::retention::forget::is_copy(core, t) { "yes" } else { "no" };
    let marks = core.ix.kept.get(t).map_or("none".to_owned(), |hs| hs.iter().map(|h| format!("{h:?}")).collect::<Vec<_>>().join(", "));
    let _ = write!(out, "\n  kept copy: {copy}; hanging on: {marks}");
}

impl Engine {
    /// Debug builds: what node-held commit `c` is, for naming a trace's `C..`: its kind, its
    /// author and the thing it acts for (`View::purge_author`), each thing and aspect it writes
    /// with that part's validity and hold here, and its rotation, re-seal, undo or expiry if any.
    /// `None` when this node holds no record of it.
    #[doc(hidden)]
    pub fn describe_commit(&self, c: &CommitId) -> Option<String> {
        let core = &self.core;
        let m = core.ix.commits.get(c)?;
        let v = &m.view;
        let mut out = format!("c:{} {:?} by {} as {}", short(c), v.kind, label(core, &v.author), label(core, &v.purge_author));
        let parts: Vec<String> = v.aspects.iter().enumerate().map(|(ai, a)| {
            let valid = if m.valid_at(ai) { "" } else { " invalid" };
            let hold = m.hold(ai).map_or("no hold".to_owned(), |h| format!("{h:?}"));
            let ends = m.header.ends(ai).map_or(String::new(), |x| format!(" expires {x}"));
            format!("{} {}{valid} {hold}{ends}", label(core, &a.tid), a.ak)
        }).collect();
        let _ = write!(out, " on [{}]", parts.join(", "));
        if let Some(u) = &m.header.undoes {
            let _ = write!(out, ", undoes c:{}", short(u));
        }
        if v.memory {
            out.push_str(", a memory commit");
        }
        Some(out)
    }

    /// Debug builds: why `t` is still held, from the retention rule's own needs
    /// (`retention::needed::search`): rooted (in the node closure, by its path of strongs from
    /// the node thing and their contexts, or otherwise), the chain of needs to the first rooted
    /// thing, or that nothing rooted needs it and which judgement it waits for.
    #[doc(hidden)]
    pub fn why_kept(&mut self, t: &Tid) -> String {
        let t = *t;
        let r = osis_base::costs::paused(|| {
            osis_base::memo::unrecorded(|| {
                self.read(|tx| {
                    let core = &*tx.core;
                    let name = format!("{} [{}]", label(core, &t), held_of(core, &t));
                    if !needed::holds_any(core, &t) {
                        return Ok(format!("{name}: nothing of it is held"));
                    }
                    let mut reached = needed::Reached::new();
                    let Some((r, why)) = needed::search(&mut crate::engine::judge::Judge::of(tx), &t, &mut reached)? else {
                        let core = &*tx.core;
                        let others: Vec<String> = reached.keys().filter(|x| **x != t).map(|x| label(core, x)).collect();
                        // which judgement it waits for (`retention::needed`): none is a missed note
                        let when = match core.ix.needed.since(&t) {
                            Some(s) => format!("it waits to be judged ({s:?}, `retention::needed::Since`)"),
                            None => "no wait noted: the needed table notes one at the next transaction's end".to_string(),
                        };
                        return Ok(format!("{name}: nothing rooted needs it: {when}{}", if others.is_empty() { String::new() } else { format!(" (with {})", others.join(", ")) }));
                    };
                    let core = &*tx.core;
                    let mut chain = vec![];
                    let mut x = r;
                    while let Some(Some((y, n))) = reached.get(&x) {
                        chain.push(format!("{} is needed: {}", label(core, y), need(core, &x, n)));
                        x = *y;
                    }
                    chain.reverse();
                    let mut out = format!("{name}:");
                    for l in chain {
                        let _ = write!(out, "\n  {l}");
                    }
                    let _ = write!(out, "\n  {} is rooted: {}", label(core, &r), root(core, &r, &why));
                    Ok(out)
                })
            })
        });
        r.unwrap_or_else(|e| format!("{t}: why_kept failed: {e:?}"))
    }

    /// Debug builds: the node's role on `t`, each actor's, its keys as the node reads them, and whether
    /// it is lost.
    #[doc(hidden)]
    pub fn why_role(&mut self, t: &Tid) -> String {
        let t = *t;
        let r = osis_base::costs::paused(|| {
            osis_base::memo::unrecorded(|| {
                self.read(|tx| {
                    let mut out = String::new();
                    let core = &*tx.core;
                    let _ = write!(out, "{}: role {:?}, usable {:?}", label(core, &t), core.role_here(&t), core.node_role(&t));
                    let _ = write!(out, "\n  roles now: {:?}", core.roles_in(core.timelines(), &t));
                    key_lines(core, &t, &mut out);
                    let _ = write!(out, "\n  loss: {:?}", core.loss(&t));
                    let cl = &tx.core.ix.closure;
                    let _ = write!(out, "\n  node closure: class {:?}, left {:?}, reads {}, content held {}, record held {}", cl.class(&t), cl.left().get(&t), crate::closure::reads(tx.core, &t), crate::retention::needed::holds_content(tx.core, &t), tx.core.created(&t).is_some());
                    kept_lines(tx.core, &t, &mut out);
                    Ok(out)
                })
            })
        });
        r.unwrap_or_else(|e| format!("{t}: why_role failed: {e:?}"))
    }

    /// Debug builds: the store's local rows whose family starts with `prefix` and, with `tid`,
    /// that name it (`Row::tids`), each described (`describe_rows`).
    #[doc(hidden)]
    pub fn rows(&mut self, prefix: &[u8], tid: Option<&Tid>) -> Result<Vec<Row>> {
        let rows = osis_base::costs::paused(|| self.read(|tx| Ok(tx.txn.scan_local(b"", b"", usize::MAX)?)))?;
        Ok(self.describe_rows(rows, prefix, tid))
    }

    /// Debug builds: `rows` (any store's local rows, e.g. node sync's) described as `Row`s, by the
    /// tids and commits this engine knows, kept where the family starts with `prefix` and, with
    /// `tid`, the row names it.
    #[doc(hidden)]
    pub fn describe_rows(&self, rows: Vec<(Vec<u8>, Vec<u8>)>, prefix: &[u8], tid: Option<&Tid>) -> Vec<Row> {
        let ix = &self.core.ix;
        let mut known: BTreeSet<Tid> = ix.commits.values().flat_map(|m| m.view.aspects.iter().map(|a| a.tid)).collect();
        known.extend(ix.closure.things().copied().chain(ix.closure.left().keys().copied()).chain(ix.held.things().copied()).chain(ix.kept.keys().copied()));
        known.insert(self.core.tid());
        let mut out = Vec::new();
        for (k, v) in rows {
            let fam = family(&k);
            if !fam.starts_with(prefix) {
                continue;
            }
            let rest = k.get(fam.len()..).unwrap_or_default();
            let (mut key, mut tids, mut i, mut run) = (String::new(), BTreeSet::new(), 0, Vec::new());
            let flush = |key: &mut String, run: &mut Vec<u8>| {
                if run.is_empty() {
                    return;
                }
                match run.iter().all(|b| b.is_ascii_graphic() || *b == b' ') && run.len() >= 2 {
                    true => key.push_str(&String::from_utf8_lossy(run)),
                    false => key.extend(run.iter().map(|b| format!("{b:02x}"))),
                }
                key.push(' ');
                run.clear();
            };
            while i < rest.len() {
                let c = rest.get(i..i + 32).and_then(|b| <[u8; 32]>::try_from(b).ok()).map(CommitId).filter(|c| ix.commits.contains_key(c));
                if let Some(c) = c {
                    flush(&mut key, &mut run);
                    let _ = write!(key, "c:{} ", short(&c));
                    tids.extend(ix.commits.get(&c).into_iter().flat_map(|m| m.view.aspects.iter().map(|a| a.tid)));
                    i += 32;
                    continue;
                }
                let t = rest.get(i..i + 15).and_then(|b| <[u8; 15]>::try_from(b).ok()).map(Tid::from_bytes).filter(|t| known.contains(t));
                if let Some(t) = t {
                    flush(&mut key, &mut run);
                    let _ = write!(key, "t:{t} ");
                    tids.insert(t);
                    i += 15;
                    continue;
                }
                run.extend(rest.get(i).copied());
                i += 1;
            }
            flush(&mut key, &mut run);
            if tid.is_some_and(|t| !tids.contains(t)) {
                continue;
            }
            out.push(Row { family: String::from_utf8_lossy(fam).into_owned(), key: key.trim_end().to_owned(), tids, bytes: k.len() + v.len(), raw: k });
        }
        out
    }
}
