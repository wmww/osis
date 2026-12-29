//! Whom a node dials and where (spec/sync-opens.md §1 Where to dial, Whom to dial): `dial_peers`
//! per unit, from the `dial.0` list of S's thing held here (spec/sync-set.md §1), and this
//! node's own entries (`publish_dial`). For dialing only, never proof.

use crate::sync::Unit;
use super::Holding;
use crate::engine::{Engine, State};
use crate::error::Result;
use crate::Mutation;
use osis_base::{ActorId, Role, Tid, Value, Weak, memo, peer_url};
use osis_blob::DialHint;
use osis_crdt::{Op, PathOp, PathSeg};
use osis_schema::core_types as ct;
use std::collections::BTreeSet;
use std::sync::Arc;

/// `Engine::refresh_dial`'s owed writes: this node's last published entry and the named things
/// lacking it (none before its first listen or with nothing named).
pub(crate) type DialOwed = Option<Arc<(ct::Dial, Vec<Tid>)>>;

impl State {
    /// This node's name for `actor`, one of its own (spec/sync-opens.md §2 Node name).
    pub(crate) fn name_as(&self, actor: &ActorId) -> [u8; 32] {
        osis_crypto::kdf::node_name(self.id.key().seed(), actor)
    }

    /// Its name for the actor it writes `t` as: none where it may not write `t` now, or as the public alone, whom nobody is found as.
    pub(crate) fn dial_name(&self, t: &Tid) -> Option<[u8; 32]> {
        // (one whose key has not come, or that nothing holds yet, is written once it is)
        let may = *t == self.root() || self.ix.closure.holds(t) && self.write_key(t).is_some() && self.exists(t) && self.usable(t, self.node_role(t)) >= Some(Role::Write);
        may.then(|| self.writer(&[(*t, Role::Write)], None)).flatten().filter(|a| !a.is_public()).map(|a| self.name_as(&a))
    }
}

impl Engine {
    /// See `Engine::dial_peers`.
    pub(crate) fn dial_peers_now(&mut self, s: &Unit) -> Result<Arc<Vec<DialHint>>> {
        let Some(holding) = self.sync_held(s)? else { return Ok(Arc::default()) };
        if holding != Holding::Read {
            return Ok(Arc::default());
        }
        // every entry, though two name one key: whoever writes the list may name another node's
        let list = self.get_typed(&s.tid().unwrap_or(self.core.root()), &ct::DIAL)?.unwrap_or_default();
        Ok(Arc::new(list.into_iter().filter(|x| !x.1.urls.is_empty()).filter_map(|(n, d)| Some(DialHint { dialable: d.key.as_slice().try_into().ok()?, name: n, urls: d.urls })).collect()))
    }

    /// Publishes where this node is dialed (spec/sync-transport.md §3, §5 Key change;
    /// spec/sync-set.md §1): its own entry, keyed by its name for the actor it writes there as, dialable key `dialable` to
    /// the `peer://` URL of the items it listens at, in the `dial.0` of each of `on` it may write
    /// (its account and the account's profile); other nodes' entries stay. Its node root's
    /// `dial.0` (read by nobody else) keeps its own entry, the record of what it published last. Only where it changed.
    pub fn publish_dial(&mut self, dialable: [u8; 32], items: Vec<String>, on: &[Tid]) -> Result<()> {
        self.write_dial(ct::Dial { key: dialable.to_vec(), urls: vec![peer_url(&items)] }, on)
    }

    /// Keeps this node's dial entry on `things` (its node root's `dial_on^.0`, in place of the
    /// things named before), written now on each it may write (`republish_dial`): the osis
    /// library's `publish_dial_on`.
    pub fn publish_dial_on(&mut self, things: &[Tid]) -> Result<()> {
        let n = self.core.root();
        let set: BTreeSet<Weak> = things.iter().copied().map(Weak).collect();
        if self.get_typed(&n, &ct::DIAL_ON)?.unwrap_or_default() != set {
            let mut m = Mutation::new();
            m.set(n, &ct::DIAL_ON, &set)?;
            self.commit(m)?;
        }
        self.republish_dial(things)
    }

    /// `publish_dial` again with what this node published last (its node root's entry), on
    /// `on`: where the things it keeps its entry on changed. Nothing before its first listen.
    pub fn republish_dial(&mut self, on: &[Tid]) -> Result<()> {
        let Some(last) = self.own_dial()? else { return Ok(()) };
        self.write_dial(last, on)
    }

    /// `republish_dial` the things its node root's `dial_on^.0` names: each such thing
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
        let n = self.core.root();
        let on: Vec<Tid> = self.get_typed(&n, &ct::DIAL_ON)?.unwrap_or_default().into_iter().map(|w| w.0).collect();
        if on.is_empty() {
            return Ok(None);
        }
        let Some(last) = self.own_dial()? else { return Ok(None) };
        let lacking = self.dial_lacking(&last, &on)?;
        Ok(Some(Arc::new((last, lacking))))
    }

    /// What this node published last: its node root's own entry.
    fn own_dial(&mut self) -> Result<Option<ct::Dial>> {
        let n = self.core.root();
        Ok(self.get_typed(&n, &ct::DIAL)?.unwrap_or_default().remove(&self.core.name_as(&self.core.me())))
    }

    /// `publish_dial`'s writes: this node's entry `d`.
    fn write_dial(&mut self, d: ct::Dial, on: &[Tid]) -> Result<()> {
        let lacking = self.dial_lacking(&d, on)?;
        self.write_entry(&d, &lacking)
    }

    /// Of its node root and `on`, those whose `dial.0` lacks entry `d` and that it may write
    /// now: a node writes only what it holds, so a thing not here yet (an account just paired
    /// into) gets the entry at a later pass's end or listen.
    fn dial_lacking(&mut self, d: &ct::Dial, on: &[Tid]) -> Result<Vec<Tid>> {
        let n = self.core.root();
        let mut out = Vec::new();
        for t in std::iter::once(n).chain(on.iter().copied()) {
            let Some(name) = self.judged(|st| st.dial_name(&t)) else { continue };
            if self.get_typed(&t, &ct::DIAL)?.unwrap_or_default().get(&name) != Some(d) {
                out.push(t);
            }
        }
        Ok(out)
    }

    /// Writes this node's entry `d` into the `dial.0` of each of `on`.
    fn write_entry(&mut self, d: &ct::Dial, on: &[Tid]) -> Result<()> {
        // each its own commit: they may be written as different actors
        for t in on {
            let Some(name) = self.judged(|st| st.dial_name(t)) else { continue };
            let mut m = Mutation::new();
            m.op(*t, &ct::DIAL, PathOp { path: vec![PathSeg::Key(Value::bytes(&name))], op: Op::Set(osis_schema::Codec::to_value(d)) })?;
            self.commit(m)?;
        }
        Ok(())
    }
}
