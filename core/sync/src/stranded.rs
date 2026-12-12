//! Stranded reports (spec/sync-status.md §4 Stranded,
//! spec/wire.md §11.2 Stranded): this node's own out, and peers' in.
//!
//! Status says where this node is stranded (`Status::strandings`: a read S heard out with no
//! current read secret held, and what the report names). Per such S this part sends a Stranded
//! message, naming the holder with its holder keys, to each connected peer that proved a
//! thing whose proven role on S's thing is read or above (`Engine::resealer_of`: any of them
//! may re-seal it, spec/keys.md §4 Reader boxes). Each once per
//! peer's proven re-sealer for each report key: the step's sync key, the holder's current
//! key commits and the read epochs lacked, so a report goes
//! again when the node reaches a newer step, its holder's keys move or a rotation strands it again. A peer counts as told on
//! its Ok answer: one closed first, or answering otherwise (a store failure there), is told again
//! at the next proof of a connection.
//!
//! A node keeping S in a blind store sends none: it judges no peer's role and holds no roster of S's
//! thing, so it knows no recipient (spec/sync-status.md §4 Stranded "as the node judges it"); its way
//! back is a grant's boxes (spec/sync-judgement.md §6).
//!
//! Work follows change: status's strandings are read whole through one `Effects` key (moved
//! only when one is added, changes or goes); the connections proven are told by `proved` and
//! `closed`. A send pass runs only on such a move, over the strandings (normally none) and the
//! connections. Durable: per S reported, the latest report key and whom it went to (store rows
//! `S/`), so neither a restart nor a source reconnecting sends it again. A row's owner is S
//! being read here (`Engine::read_credentials`, followed per S): it goes when that ends, a new
//! key replacing it; not on S merely judged not stranded, which is also status not having judged
//! it yet (a restart, a source reconnecting), and the report goes once per key.

use crate::types::FromEngine;
use crate::opens::Opens;
use crate::types::Unit;
use crate::session::{Incoming, RequestId, Sessions, To};
use crate::types::{ConnId, Cx, Here, Result};
use osis_base::memo::Effects;
use osis_base::Tid;
use osis_engine::sync::Stranding;
use osis_proto::{Code, Msg};
use osis_store::Shred;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const ROWS: &[u8] = b"S/";

/// The reports sent for one S, at one report key: to each connected peer, by the thing it proved
/// holding read or above.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Sent {
    key: [u8; 32],
    to: BTreeSet<Tid>,
}

impl Sent {
    fn encode(&self) -> Vec<u8> {
        let mut v = self.key.to_vec();
        for x in &self.to {
            v.extend_from_slice(x.as_bytes());
        }
        v
    }
    fn decode(v: &[u8]) -> Option<Sent> {
        let key = v.get(..32)?.try_into().ok()?;
        let mut to = BTreeSet::new();
        for c in v.get(32..)?.chunks(15) {
            to.insert(Tid::from_bytes(c.try_into().ok()?));
        }
        Some(Sent { key, to })
    }
}

/// A report's key: the step reached, the holder's current keys and the read epochs lacked
/// (spec/sync-status.md §4 Stranded: once per sync key of the newest step, the holder's current
/// key commits and the thing's current read epochs).
fn report_key(st: &Stranding) -> [u8; 32] {
    let mut h = osis_base::hash::Hasher::new();
    h.update(&st.step).update(st.holder.as_bytes());
    for k in &st.keys {
        h.update(&k.0);
    }
    for e in &st.lacks {
        h.update(&e.n().to_be_bytes()).update(e.nonce());
    }
    h.finalize()
}

#[derive(Clone)]
pub struct Reports {
    started: bool,
    seen: Effects<(), Arc<BTreeMap<Unit, Arc<Stranding>>>>,
    /// Whether each S of `sent` is read here: its row's owner.
    read: Effects<Unit, bool>,
    now: Arc<BTreeMap<Unit, Arc<Stranding>>>,
    sent: BTreeMap<Unit, Sent>,
    /// Stranded messages awaiting their answer: S, the report key, the account told.
    out: BTreeMap<(ConnId, RequestId), (Unit, [u8; 32], Tid)>,
    /// S whose `sent` an answer moved, written at the next settle.
    unsaved: BTreeSet<Unit>,
    /// Per S of `now`, at its report key, the place (`Engine::begin_pass`) taken once no
    /// Stranded message of it was owed or awaited (`reported_from`).
    answered: BTreeMap<Unit, ([u8; 32], u64)>,
    conns: BTreeSet<ConnId>,
    dirty: bool,
}

impl Default for Reports {
    fn default() -> Self {
        let mut seen = Effects::new("stranded: strandings");
        seen.want(());
        Reports { started: false, seen, read: Effects::new("stranded: read"), now: Arc::default(), sent: BTreeMap::new(), out: BTreeMap::new(), unsaved: BTreeSet::new(), answered: BTreeMap::new(), conns: BTreeSet::new(), dirty: false }
    }
}

impl Reports {
    /// A start: whom each report went to before it. Whether it started now.
    pub fn start(&mut self, cx: &mut Cx) -> Result<bool> {
        self.begin(&mut Here::of(cx, None))
    }

    fn begin(&mut self, h: &mut Here<'_>) -> Result<bool> {
        if self.started {
            return Ok(false);
        }
        self.load(h)?;
        self.started = true;
        Ok(true)
    }

    fn load(&mut self, h: &mut Here<'_>) -> Result<()> {
        for (row, v) in h.store.with_tx(|t| t.scan_local(ROWS, b"", usize::MAX))? {
            let (Some(s), Some(sent)) = (row.get(ROWS.len()..).and_then(Unit::from_bytes), Sent::decode(&v)) else { continue };
            self.read.want(s);
            self.sent.insert(s, sent);
        }
        Ok(())
    }

    /// Drops what each S's report was sent to once S is no longer read here.
    fn forget_unread(&mut self, h: &mut Here<'_>) -> Result<()> {
        for s in self.read.due() {
            let Some((_, false)) = self.read.try_settle(&s, || h.engine.read_credentials(&s).map(|c| c.is_some()).local())? else { continue };
            self.read.unwant(&s);
            self.sent.remove(&s);
            h.store.with_tx(|t| t.remove_local(&[ROWS, &s.to_bytes()[..]].concat(), Shred::No))?;
        }
        Ok(())
    }

    /// A connection's proofs are done: it may be told.
    pub fn proved(&mut self, conn: ConnId) {
        self.conns.insert(conn);
        self.dirty |= !self.now.is_empty();
    }

    /// A connection ended.
    pub fn closed(&mut self, conn: ConnId) {
        self.conns.remove(&conn);
        self.out.retain(|(c, _), _| *c != conn);
    }

    /// Stranded requests from peers; answers to this node's.
    pub fn on_message(&mut self, cx: &mut Cx, sessions: &mut Sessions, conn: ConnId, m: Incoming) {
        match m {
            Incoming::Request(id, Msg::Stranded { unit_tid, holder, keys, .. }) => {
                // judged by this node alone (`Engine::take_stranded`: only a current holder of a
                // thing it may re-seal, keys only along the holder's chain, one ask per holder and
                // keys); answered Ok whatever it judges (spec/wire.md §11.2). A store failure
                // answers refused: the reporter counts this peer told only on Ok and sends again
                // at its next connection.
                let reply = match cx.engine.take_stranded(&Unit::thing(unit_tid), &holder, &keys) {
                    Ok(_) => Msg::Ok { id },
                    Err(_) => Msg::Error { id, code: Code::REFUSED },
                };
                if let Some(s) = sessions.get_mut(conn) {
                    s.answer(id, reply);
                }
            }
            Incoming::Request(id, _) => {
                if let Some(s) = sessions.get_mut(conn) {
                    s.answer(id, Msg::Error { id, code: Code::UNSUPPORTED });
                }
            }
            Incoming::Reply(_, id, m) => {
                self.answered(conn, id, &m);
            }
            Incoming::Proved | Incoming::Push(_) => {}
        }
    }

    /// An answer to a Stranded message: an Ok tells its account at that report key. Whether it
    /// was one of ours.
    fn answered(&mut self, conn: ConnId, id: RequestId, m: &Msg) -> bool {
        let Some((s, key, acct)) = self.out.remove(&(conn, id)) else { return false };
        if matches!(m, Msg::Ok { .. })
            && let Some(sent) = self.sent.get_mut(&s).filter(|x| x.key == key)
            && sent.to.insert(acct)
        {
            self.unsaved.insert(s);
        }
        true
    }

    /// Whether anything acted.
    pub fn settle(&mut self, cx: &mut Cx, sessions: &mut Sessions, opens: &Opens, status: &crate::status::Status) -> Result<bool> {
        let h = &mut Here::of(cx, Some(status));
        let started = self.begin(h)?;
        Ok(self.step(h, sessions, opens)? | started)
    }

    fn step(&mut self, h: &mut Here<'_>, sessions: &mut Sessions, opens: &Opens) -> Result<bool> {
        if let Some(status) = h.status
            && !self.seen.due().is_empty()
            && let Some((_, now)) = self.seen.settle(&(), || Arc::new(status.strandings().iter().map(|(s, x)| (*s, x.clone())).collect()))
        {
            self.now = now;
            self.dirty = true;
        }
        self.forget_unread(h)?;
        let mut acted = false;
        for s in std::mem::take(&mut self.unsaved) {
            if let Some(sent) = self.sent.get(&s) {
                h.store.with_tx(|t| t.put_local(&[ROWS, &s.to_bytes()[..]].concat(), &sent.encode(), Shred::No))?;
                acted = true;
            }
        }
        if std::mem::take(&mut self.dirty) {
            for (s, st) in self.now.clone().iter() {
                acted |= self.report(h, sessions, opens, *s, st)?;
            }
        }
        // after `report`, so a stranding's messages are sent before it counts as answered
        self.answered.retain(|s, _| self.now.contains_key(s));
        for (s, st) in self.now.iter() {
            let key = report_key(st);
            if self.answered.get(s).is_some_and(|x| x.0 == key) || self.out.values().any(|o| o.0 == *s && o.1 == key) {
                continue;
            }
            self.answered.insert(*s, (key, h.engine.begin_pass()));
            acted = true;
        }
        Ok(acted)
    }

    /// The place taken once stranding `st` of S was reported to each connected re-sealer not
    /// told before, and each answered or closed: a re-sealer writes its asked re-seal as it takes
    /// the message, before it answers (spec/keys.md §14 Re-seal), so a complete pass begun after
    /// it brings that re-seal (spec/sync-status.md §4 Settled). None while one is owed or awaited.
    pub fn reported_from(&self, s: &Unit, st: &Stranding) -> Option<u64> {
        self.answered.get(s).filter(|x| x.0 == report_key(st)).map(|x| x.1)
    }

    /// Sends what is owed of S's report: a Stranded message to each connected re-sealer's account
    /// not told at this key.
    fn report(&mut self, h: &mut Here<'_>, sessions: &mut Sessions, opens: &Opens, s: Unit, st: &Stranding) -> Result<bool> {
        let key = report_key(st);
        let was = self.sent.get(&s).cloned();
        let sent = was.clone().filter(|x| x.key == key).unwrap_or(Sent { key, to: BTreeSet::new() });
        let mut keys = None;
        for conn in self.conns.clone() {
            // the peer's claims: a refusal proves nothing there
            let Some(proven) = h.engine.proven(&opens.named(conn).claims, &osis_blob::Certificates::default()).isolate()? else { continue };
            let Some(acct) = h.engine.resealer_of(&s, &proven).local()? else { continue };
            if sent.to.contains(&acct) || self.out.values().any(|o| *o == (s, key, acct)) {
                continue;
            }
            let k = match &keys {
                Some(k) => k,
                None => keys.insert(h.engine.holder_keys(&st.holder).local()?),
            };
            if let Some(id) = sessions.get_mut(conn).map(|x| x.request(To::Stranded, Msg::Stranded { id: 0, unit_tid: s.tid, holder: st.holder, keys: k.clone() })) {
                osis_base::costs::count("stranded: sent", 1);
                self.out.insert((conn, id), (s, key, acct));
            }
        }
        if was.as_ref() == Some(&sent) {
            return Ok(false);
        }
        h.store.with_tx(|t| t.put_local(&[ROWS, &s.to_bytes()[..]].concat(), &sent.encode(), Shred::No))?;
        self.read.want(s);
        self.sent.insert(s, sent);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec/sync-status.md §4 (stranded), spec/wire.md §11.2: a peer counts as told only on its Ok
    // answer; one answering otherwise (a store failure there) or closed first is told again.
    #[test]
    fn a_peer_is_told_only_on_its_ok() {
        let (s, key, acct) = (Unit::thing(Tid::from_bytes([1; 15])), [2; 32], Tid::from_bytes([3; 15]));
        let mut r = Reports::default();
        r.sent.insert(s, Sent { key, to: BTreeSet::new() });
        let told = |r: &Reports| r.sent[&s].to.contains(&acct);
        r.out.insert((ConnId(1), 5), (s, key, acct));
        assert!(r.answered(ConnId(1), 5, &Msg::Error { id: 5, code: Code::REFUSED }));
        assert!(!told(&r) && r.unsaved.is_empty(), "refused: untold");
        r.out.insert((ConnId(1), 6), (s, key, acct));
        r.closed(ConnId(1));
        assert!(!r.answered(ConnId(1), 6, &Msg::Ok { id: 6 }), "closed first: no longer awaited");
        assert!(!told(&r));
        r.out.insert((ConnId(2), 7), (s, key, acct));
        assert!(r.answered(ConnId(2), 7, &Msg::Ok { id: 7 }));
        assert!(told(&r) && r.unsaved.contains(&s), "Ok: told, written at the next settle");
    }
}
