//! Whom a node dials and where (spec/sync-opens.md §1 Where to dial, Whom to dial): `dial_peers`
//! per unit, from the `dial.0` list of S's thing held here (spec/sync-set.md §1), and this
//! node's own entries (`publish_dial`). For dialing only, never proof.

use crate::sync::Unit;
use super::Holding;
use crate::engine::Engine;
use crate::error::Result;
use crate::Mutation;
use osis_base::{Address, Tid, Value, Weak, memo, peer_url};
use osis_crdt::{Op, PathOp, PathSeg};
use osis_schema::core_types as ct;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// `Engine::refresh_dial`'s owed writes: this node's last published entry and the named things
/// lacking it (none before its first listen or with nothing named).
pub(crate) type DialOwed = Option<Arc<(ct::Dial, Vec<Tid>)>>;

/// The address a dial record gives: its key at its first URL (none: not dialable).
fn address(key: &[u8], urls: &[String]) -> Option<Address> {
    Some(Address { url: urls.first()?.clone(), key: key.try_into().ok()? })
}

impl Engine {
    /// See `Engine::dial_peers`.
    pub(crate) fn dial_peers_now(&mut self, s: &Unit) -> Result<Arc<Vec<(Tid, Address)>>> {
        let Some(holding) = self.synced_holding(s)? else { return Ok(Arc::default()) };
        let mut out: BTreeMap<[u8; 32], (Tid, Address)> = BTreeMap::new();
        if holding != Holding::Unread {
            for (n, d) in self.get_typed(&s.tid, &ct::DIAL)?.unwrap_or_default() {
                if let Some(x) = address(&d.key, &d.urls) {
                    out.entry(x.key).or_insert((n.0, x));
                }
            }
        }
        Ok(Arc::new(out.into_values().collect()))
    }

    /// How this node holds S; a unit left that sync still syncs: as read while its thing's read
    /// secrets are held.
    pub(crate) fn synced_holding(&mut self, s: &Unit) -> Result<Option<Holding>> {
        Ok(match self.sync_holder(s)? {
            Some(h) => Some(h),
            None => self.opening_thing(s)?.map(|_| Holding::Read),
        })
    }

    /// Publishes where this node is dialed (spec/sync-transport.md §3, §5 Key change;
    /// spec/sync-set.md §1): its own entry, keyed by its node thing, dialable key `dialable` to
    /// the `peer://` URL of the items it listens at, in the `dial.0` of each of `on` it may write
    /// (its account and the account's profile); other nodes' entries stay. Its node thing's
    /// `dial.0` (read by nobody else) keeps its own entry, the record of what it published last. Only where it changed.
    pub fn publish_dial(&mut self, dialable: [u8; 32], items: Vec<String>, on: &[Tid]) -> Result<()> {
        self.write_dial(ct::Dial { key: dialable.to_vec(), urls: vec![peer_url(&items)] }, on)
    }

    /// Keeps this node's dial entry on `things` (its node thing's `dial_on^.0`, in place of the
    /// things named before), written now on each it may write (`republish_dial`): the osis
    /// library's `publish_dial_on`.
    pub fn publish_dial_on(&mut self, things: &[Tid]) -> Result<()> {
        let n = self.core.tid();
        let set: BTreeSet<Weak> = things.iter().copied().map(Weak).collect();
        if self.get_typed(&n, &ct::DIAL_ON)?.unwrap_or_default() != set {
            let mut m = Mutation::new();
            m.set(n, &ct::DIAL_ON, &set)?;
            self.commit(m)?;
        }
        self.republish_dial(things)
    }

    /// `publish_dial` again with what this node published last (its node thing's entry), on
    /// `on`: where the things it keeps its entry on changed. Nothing before its first listen.
    pub fn republish_dial(&mut self, on: &[Tid]) -> Result<()> {
        let Some(last) = self.own_dial()? else { return Ok(()) };
        self.write_dial(last, on)
    }

    /// `republish_dial` the things its node thing's `dial_on^.0` names: each such thing
    /// writable here since (an account's, arriving after its pairing) gets the entry it lacks.
    /// Which things lack it is a memo (`dial_owed`), so a pass end that moved none of what
    /// decides it costs nothing.
    pub fn refresh_dial(&mut self) -> Result<()> {
        let owed = memo::Memo::get_in(self, |e| &e.core.facade.dial_owed, &(), |e| e.dial_owed_now())?;
        match owed.as_deref() {
            Some((d, on)) if !on.is_empty() => self.write_entry(d, on),
            _ => Ok(()),
        }
    }

    /// This node's last published entry and the things `dial_on^.0` names that lack it and it
    /// may write (`dial_lacking`).
    fn dial_owed_now(&mut self) -> Result<DialOwed> {
        let n = self.core.tid();
        let on: Vec<Tid> = self.get_typed(&n, &ct::DIAL_ON)?.unwrap_or_default().into_iter().map(|w| w.0).collect();
        if on.is_empty() {
            return Ok(None);
        }
        let Some(last) = self.own_dial()? else { return Ok(None) };
        let lacking = self.dial_lacking(&last, &on)?;
        Ok(Some(Arc::new((last, lacking))))
    }

    /// What this node published last: its node thing's own entry.
    fn own_dial(&mut self) -> Result<Option<ct::Dial>> {
        let n = self.core.tid();
        Ok(self.get_typed(&n, &ct::DIAL)?.unwrap_or_default().remove(&Weak(n)))
    }

    /// `publish_dial`'s writes: this node's entry `d`.
    fn write_dial(&mut self, d: ct::Dial, on: &[Tid]) -> Result<()> {
        let lacking = self.dial_lacking(&d, on)?;
        self.write_entry(&d, &lacking)
    }

    /// Of its node thing and `on`, those whose `dial.0` lacks entry `d` and that it may write
    /// now: a node writes only what it holds, so a thing not here yet (an account just paired
    /// into) gets the entry at a later pass's end or listen.
    fn dial_lacking(&mut self, d: &ct::Dial, on: &[Tid]) -> Result<Vec<Tid>> {
        let n = self.core.tid();
        let me = Weak(n);
        let mut out = Vec::new();
        for t in std::iter::once(n).chain(on.iter().copied()) {
            if t != n && (self.role_on(&t)? < Some(osis_base::Role::Write) || !self.core.writable(&t)) {
                continue;
            }
            if self.get_typed(&t, &ct::DIAL)?.unwrap_or_default().get(&me) != Some(d) {
                out.push(t);
            }
        }
        Ok(out)
    }

    /// Writes this node's entry `d` into the `dial.0` of each of `on`.
    fn write_entry(&mut self, d: &ct::Dial, on: &[Tid]) -> Result<()> {
        let me = Weak(self.core.tid());
        let mut m = Mutation::new();
        for t in on {
            m.op(*t, &ct::DIAL, PathOp { path: vec![PathSeg::Key(Value::Weak(me.0))], op: Op::Set(osis_schema::Codec::to_value(d)) })?;
        }
        if !m.is_empty() {
            self.commit(m)?;
        }
        Ok(())
    }
}
